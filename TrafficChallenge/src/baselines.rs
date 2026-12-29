//! Two independent controls for the Wasm track. No lane reservations.
use crate::{Agent, Command, DT, Grid};
use glam::Vec2;
use std::collections::{BTreeMap, VecDeque};

#[derive(Default)]
pub struct Solver {
    revision: u32,
    fields: BTreeMap<u16, Field>,
}

impl Solver {
    pub fn plan(&mut self, _: u32, grid: &Grid, agents: &[Agent], commands: &mut [Command]) {
        self.route(grid, agents, commands, cfg!(feature = "flow"));
    }

    pub(crate) fn route(
        &mut self,
        grid: &Grid,
        agents: &[Agent],
        commands: &mut [Command],
        use_field: bool,
    ) {
        if use_field {
            if self.revision != grid.revision {
                self.fields.clear();
                self.revision = grid.revision;
            }
            // The middle of the destination footprint is independent of actor order.
            let mut bounds = BTreeMap::new();
            for a in agents {
                if let Some(g) = a.goal {
                    let (lo, hi) = bounds.entry(a.group).or_insert((g, g));
                    *lo = lo.min(g);
                    *hi = hi.max(g);
                }
            }
            for (id, (lo, hi)) in bounds {
                let anchor = (lo + hi) * 0.5;
                if self
                    .fields
                    .get(&id)
                    .is_none_or(|field| field.anchor != anchor)
                {
                    self.fields.insert(id, Field::new(grid, anchor));
                }
            }
        }
        for (a, c) in agents.iter().zip(commands) {
            let Some(goal) = a.goal else { continue };
            let target = if use_field {
                let field = &self.fields[&a.group];
                if goal.distance(a.pos) < grid.cell * 6.
                    || a.pos.distance(field.anchor) < grid.cell * 10.
                {
                    goal
                } else {
                    field.waypoint(grid, a.pos).unwrap_or(goal)
                }
            } else {
                goal
            };
            let delta = target - a.pos;
            let range = delta.length();
            if range > 0.65 * a.tolerance() {
                let braking = (2. * grid.accel(a.kind) * (range - 0.35 * a.tolerance())).sqrt();
                c.velocity = delta / range
                    * (braking - grid.accel(a.kind) * DT).clamp(0., grid.speed(a.kind));
            }
        }
    }
}

// Reverse breadth-first search from one representative post in each formation.
// Every actor can follow the same field until it reaches the destination area.
struct Field {
    anchor: Vec2,
    next: Vec<usize>,
}
impl Field {
    fn new(grid: &Grid, anchor: Vec2) -> Self {
        let mut next = vec![usize::MAX; grid.blocked.len()];
        let (x, y) = grid.tile(anchor);
        let start = y as usize * grid.width + x as usize;
        next[start] = start;
        let mut queue = VecDeque::from([start]);
        while let Some(i) = queue.pop_front() {
            let x = (i % grid.width) as i32;
            let y = (i / grid.width) as i32;
            for (u, v) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if grid.solid(u, v) {
                    continue;
                }
                let j = v as usize * grid.width + u as usize;
                if next[j] == usize::MAX {
                    next[j] = i;
                    queue.push_back(j);
                }
            }
        }
        Self { anchor, next }
    }
    fn waypoint(&self, grid: &Grid, pos: Vec2) -> Option<Vec2> {
        let (x, y) = grid.tile(pos);
        let mut i = y as usize * grid.width + x as usize;
        for _ in 0..6 {
            i = *self.next.get(i)?;
            if i == usize::MAX {
                return None;
            }
        }
        Some(grid.center((i % grid.width) as i32, (i / grid.width) as i32))
    }
}
