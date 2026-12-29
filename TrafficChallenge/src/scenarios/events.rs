//! Optional rules for changing roads and ongoing assignments. All coordinates are
//! authored on the original grid, then transformed alongside the scene.
use super::*;
use serde::Serialize;

/// Offsets from each unit's eventual post. Equal endpoints are a point order.
/// Different endpoints track a moving position at the simulation rate.
#[derive(Clone, Debug, Serialize)]
pub struct OrderLeg {
    pub group: u16,
    pub start: u32,
    pub end: u32,
    pub from: Vec2,
    pub to: Vec2,
}

impl OrderLeg {
    pub fn offset(&self, tick: u32) -> Vec2 {
        // Avoid microscopic changes to constant posts. Any change restarts
        // the settling clock and can invalidate an entrant's route cache.
        if self.from == self.to {
            return self.from;
        }
        self.from.lerp(
            self.to,
            (tick - self.start) as f32 / (self.end - self.start) as f32,
        )
    }

    pub fn sampled(&self, tick: u32) -> bool {
        if self.end - self.start < HZ {
            return false;
        }
        if self.from == self.to {
            tick + 2 * HZ >= self.end
        } else {
            tick >= self.start + HZ
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Rules {
    pub trace_orders: Vec<(u32, usize, Vec2)>,
    pub lifetimes: Vec<Lifetime>,
    pub leave_wrecks: bool,
    pub ground_changes: Vec<GroundChange>,
    pub rally_radius: Option<f32>,
    pub facility: Option<crate::Facility>,
    pub orders: Vec<OrderLeg>,
    pub capture: Option<crate::Capture>,
    pub independent: Option<u16>,
    /// After settling, each mover returns to its original bay and repeats.
    pub shuttle: bool,
    pub changes: Vec<TerrainChange>,
    /// Groups whose orders start later than tick zero.
    pub releases: Vec<(u16, u32)>,
    pub priority: Option<u16>,
    /// Escort group, protected group and maximum acceptable separation.
    pub escort: Option<(u16, u16, f32)>,
    pub deadline: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Lifetime {
    pub group: u16,
    pub spawn: u32,
    pub remove: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct GroundChange {
    pub tick: u32,
    pub cells: Vec<usize>,
    pub ground: crate::Ground,
}

#[derive(Clone, Debug, Serialize)]
pub struct TerrainChange {
    pub tick: u32,
    pub cells: Vec<usize>,
    pub blocked: bool,
}

impl Rules {
    /// A change addresses row-major cells. Reflection happens before the
    /// transpose, so the new row stride may differ from the original width.
    pub(super) fn transform(&mut self, grid: &Grid, seed: u64) {
        for order in &mut self.orders {
            for p in [&mut order.from, &mut order.to] {
                if seed & 1 != 0 {
                    p.x = -p.x;
                }
                if seed & 2 != 0 {
                    p.y = -p.y;
                }
                if seed & 4 != 0 {
                    *p = vec2(p.y, p.x);
                }
            }
        }
        if let Some(link) = &mut self.facility {
            for p in [&mut link.entry, &mut link.exit] {
                if seed & 1 != 0 {
                    p.x = grid.width as f32 * grid.cell - p.x;
                }
                if seed & 2 != 0 {
                    p.y = grid.height as f32 * grid.cell - p.y;
                }
                if seed & 4 != 0 {
                    *p = vec2(p.y, p.x);
                }
            }
        }
        for cells in self
            .changes
            .iter_mut()
            .map(|e| &mut e.cells)
            .chain(self.ground_changes.iter_mut().map(|e| &mut e.cells))
        {
            for index in cells {
                let mut x = *index % grid.width;
                let mut y = *index / grid.width;
                if seed & 1 != 0 {
                    x = grid.width - 1 - x;
                }
                if seed & 2 != 0 {
                    y = grid.height - 1 - y;
                }
                *index = if seed & 4 != 0 {
                    x * grid.height + y
                } else {
                    y * grid.width + x
                };
            }
        }
    }

    pub(super) fn change(
        &mut self,
        grid: &Grid,
        seconds: u32,
        columns: Range<usize>,
        rows: Range<usize>,
        blocked: bool,
    ) {
        assert!(columns.end <= grid.width && rows.end <= grid.height);
        let cells = rows
            .flat_map(|y| columns.clone().map(move |x| y * grid.width + x))
            .collect();
        self.changes.push(TerrainChange {
            tick: seconds * HZ,
            cells,
            blocked,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_phase_keeps_a_passage_and_changes_only_the_intended_cells() {
        for name in ["collapse", "reversal", "construction"] {
            for seed in 0..64 {
                let scene = build(name, seed).unwrap();
                let mut grid = scene.grid.clone();
                let mut previous = 0;
                assert!(!scene.rules.changes.is_empty());
                for event in &scene.rules.changes {
                    assert!(previous < event.tick && event.tick < scene.ticks);
                    previous = event.tick;
                    assert!(!event.cells.is_empty());
                    for &i in &event.cells {
                        assert_ne!(grid.blocked[i], event.blocked, "{name}, {seed}, cell {i}");
                        grid.blocked[i] = event.blocked;
                    }
                    // All these courses have a cross-map river. A straight,
                    // unobstructed 3-cell-wide strip allows any assigned hull
                    // through. The lane may run vertically after transpose.
                    let (width, height) = if seed & 4 == 0 {
                        (grid.width, grid.height)
                    } else {
                        (grid.height, grid.width)
                    };
                    let open = (0..height)
                        .map(|row| {
                            (0..width).all(|x| {
                                let i = if seed & 4 == 0 {
                                    row * width + x
                                } else {
                                    x * height + row
                                };
                                !grid.blocked[i]
                            })
                        })
                        .collect::<Vec<_>>();
                    assert!(
                        open.windows(3).any(|w| w == [true; 3]),
                        "{name}, {seed}, tick {previous}"
                    );
                    for agent in &scene.agents {
                        for pos in [agent.pos, agent.goal.unwrap()] {
                            assert!(!crate::physics::hits_wall(&grid, &Agent { pos, ..*agent }));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn new_goals_and_late_releases_leave_room_for_travel() {
        for name in all() {
            let scene = build(name, 137).unwrap();
            let deadline = scene.rules.deadline.unwrap_or(scene.ticks);
            assert!(deadline <= scene.ticks);
            for &(group, tick) in &scene.rules.releases {
                assert!(tick > 0 && tick < deadline);
                assert!(scene.agents.iter().any(|a| a.group == group));
            }
            for actor in &scene.agents {
                let Some(goal) = actor.goal else { continue };
                let start = scene
                    .rules
                    .releases
                    .iter()
                    .find(|&&(g, _)| g == actor.group)
                    .map_or(0, |&(_, tick)| tick);
                let free_flow = actor.pos.distance(goal) / scene.grid.speed(actor.kind);
                assert!(
                    free_flow + 0.5 < (deadline - start) as f32 / HZ as f32,
                    "{name} group {}",
                    actor.group
                );
            }
        }
    }
}
