//! Select a routing policy from live demand and geometry. Reserve bottlenecks
//! in spatial order, phase perpendicular traffic and queue turns into bays.
use crate::{Agent, Command, Grid, HZ, Kind, baselines, solver};
mod bays;

#[derive(Default)]
pub struct Solver {
    lanes: solver::Solver,
    fields: baselines::Solver,
    order: Vec<usize>,
    snapshot: Vec<Agent>,
    requests: Vec<Command>,
    approaches: Option<Vec<bays::Approach>>,
    uniform: bool,
    flow: bool,
    intersection: bool,
}

impl Solver {
    fn prepare(&mut self, grid: &Grid, agents: &[Agent]) {
        let clear = grid.blocked.iter().all(|&b| !b);
        let a = &agents[0];
        self.uniform = clear
            && a.goal.is_some_and(|goal| {
                agents.iter().all(|b| {
                    a.kind == b.kind
                        && b.goal
                            .is_some_and(|g| ((goal - a.pos) - (g - b.pos)).length_squared() < 0.01)
                })
            });
        // Crowd flow is most useful when many small actors share a channel,
        // or reserves are waiting for orders and invalidate lane schedules.
        self.flow = !clear
            && (agents.iter().all(|a| a.kind == Kind::Infantry)
                || agents.iter().any(|a| a.goal.is_none()));
        if self.uniform || self.flow {
            return;
        }
        self.intersection = agents.iter().all(|a| a.goal.is_some())
            && [0, 1].into_iter().all(|axis| {
                agents.iter().any(|a| {
                    let d = a.goal.unwrap() - a.pos;
                    d[axis].abs() > d[1 - axis].abs() * 3.
                })
            });
        self.approaches = bays::schedule(grid, agents);
        self.order = (0..agents.len()).collect();
        // Keep adjacent departures together. IDs can change without altering a booking.
        self.order.sort_unstable_by_key(|&i| {
            let a = agents[i];
            let d = a.goal.unwrap_or(a.pos) - a.pos;
            let axis = usize::from(d.y.abs() > d.x.abs());
            (
                Some(a.group) != grid.objective.priority,
                a.group,
                (-a.pos[axis] * d[axis].signum()) as i32,
                a.pos[1 - axis] as i32,
            )
        });
        self.requests.resize(agents.len(), Command::default());
    }

    pub fn plan(&mut self, tick: u32, grid: &Grid, agents: &[Agent], out: &mut [Command]) {
        if tick == 0 {
            self.prepare(grid, agents);
        }
        if self.uniform || self.flow {
            self.fields.route(grid, agents, out, self.flow);
            return;
        }
        self.snapshot.clear();
        for &i in &self.order {
            let mut a = agents[i];
            if let Some(approaches) = &mut self.approaches {
                approaches[i].update(tick, &mut a);
            } else if let Some(goal) = a.goal {
                let d = goal - a.pos;
                if self.intersection && d.y.abs() > d.x.abs() && tick < 5 * HZ {
                    a.goal = None;
                }
            }
            self.snapshot.push(a);
        }
        if self.approaches.is_some() {
            self.requests.fill(Command::default());
            self.fields
                .route(grid, &self.snapshot, &mut self.requests, false);
        } else {
            self.lanes
                .plan(tick, grid, &self.snapshot, &mut self.requests);
        }
        for (&i, &request) in self.order.iter().zip(&self.requests) {
            out[i] = request;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perpendicular_bays_work_in_every_orientation_and_order() {
        for seed in 136..144 {
            let s = crate::scenarios::build_ordered("parking", seed, 1).unwrap();
            let mut planner = Solver::default();
            let run = crate::evaluation::run(&s, seed, |t, g, a, c| planner.plan(t, g, a, c), None)
                .unwrap();
            assert_eq!(run.outcome.missed, 0, "seed {seed}");
            assert_eq!(run.outcome.wall_ticks, 0);
            assert_eq!(run.outcome.final_overlaps, 0);
        }
    }
}
