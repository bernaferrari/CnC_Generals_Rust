//! Backtrack from a destination between two walls to its open aisle.
//! Approach along the aisle before pivoting into the reserved post.
use super::*;
use glam::Vec2;

pub(super) struct Approach {
    aisle: Vec2,
    entry: Vec2,
    phase: u8,
    depart: u32,
}

fn approach(grid: &Grid, a: &Agent) -> Option<Approach> {
    let goal = a.goal?;
    for axis in [Vec2::X, Vec2::Y] {
        let step = axis * grid.cell;
        let side = step.perp();
        let wall = |p: Vec2| {
            let (x, y) = grid.tile(p);
            grid.solid(x, y)
        };
        let clear = |p: Vec2| (-4..=4).all(|i| !wall(p + i as f32 * side));
        if ![-1., 1.]
            .iter()
            .all(|&sign| (1..=4).any(|i| wall(goal + sign * i as f32 * side)))
        {
            continue;
        }
        for direction in [-step, step] {
            for i in 1..=16 {
                let p = goal + direction * i as f32;
                if wall(p) {
                    break;
                }
                if !clear(p) {
                    continue;
                }
                let entry = p + direction * 3.;
                if !clear(entry) {
                    break;
                }
                let mut aisle = a.pos + axis * axis.dot(entry - a.pos);
                let delta = entry - aisle;
                aisle += delta.normalize_or_zero() * delta.length().min(9. * grid.cell);
                return Some(Approach {
                    aisle,
                    entry,
                    phase: 0,
                    depart: 0,
                });
            }
        }
    }
    None
}

pub(super) fn schedule(grid: &Grid, agents: &[Agent]) -> Option<Vec<Approach>> {
    let mut routes: Vec<_> = agents
        .iter()
        .map(|a| approach(grid, a))
        .collect::<Option<_>>()?;
    let mut queue: Vec<_> = (0..agents.len()).collect();
    // Fill the far end first, leaving a gap between turns into adjacent bays.
    queue.sort_by(|&a, &b| {
        let dist = |i: usize| routes[i].entry.distance_squared(routes[i].aisle);
        agents[a]
            .group
            .cmp(&agents[b].group)
            .then_with(|| dist(b).total_cmp(&dist(a)))
    });
    let mut current = None;
    let mut next = 0;
    for i in queue {
        if current != Some(agents[i].group) {
            current = Some(agents[i].group);
            next = 0;
        }
        routes[i].depart = next;
        next += HZ;
    }
    Some(routes)
}

impl Approach {
    pub(super) fn update(&mut self, tick: u32, a: &mut Agent) {
        if tick < self.depart {
            a.goal = None;
            return;
        }
        for (phase, p) in [self.aisle, self.entry].into_iter().enumerate() {
            if self.phase as usize != phase {
                continue;
            }
            if a.pos.distance(p) > a.tolerance() * 0.75 || a.velocity.length() > 6. {
                a.goal = Some(p);
                return;
            }
            self.phase += 1;
        }
    }
}
