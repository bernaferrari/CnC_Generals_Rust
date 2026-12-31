//! Use the kit for a one-lane crossing. On complex maps the benchmark's
//! Starter still routes vehicles and handles detours around terrain.
use super::passage::Queue;
use rts_traffic::{Agent, Planner};
use traffic_challenge::{Agent as Actor, Command, DT, Grid, Kind, solver};

#[derive(Default)]
pub struct Coordinated {
    queue: Option<Queue>,
    route: solver::Solver,
    planner: Planner,
    agents: Vec<Agent>,
    commands: Vec<Option<Command>>,
    orders: Vec<(u16, Kind, Option<[f32; 2]>)>,
    revision: u32,
    refresh: u32,
}

fn blocked(grid: &Grid, [x, y]: [f32; 2], radius: f32) -> bool {
    let tile = |v: f32| (v / grid.cell).floor() as i32;
    (tile(y - radius)..=tile(y + radius))
        .any(|j| (tile(x - radius)..=tile(x + radius)).any(|i| grid.solid(i, j)))
}

// A clear bounding rectangle is conservative on diagonal trips. An
// obstructed rectangle keeps the route follower's original waypoints.
fn clear_trip(grid: &Grid, a: &Actor) -> bool {
    let Some(goal) = a.goal else { return false };
    let half = grid.half(a.kind);
    let (x0, y0) = grid.tile(a.pos.min(goal) - half);
    let (x1, y1) = grid.tile(a.pos.max(goal) + half);
    (y0..=y1).all(|y| (x0..=x1).all(|x| !grid.solid(x, y)))
}

impl Coordinated {
    pub fn plan(&mut self, tick: u32, grid: &Grid, actors: &[Actor], out: &mut [Command]) {
        if tick == 0 {
            self.queue = Queue::new(grid, actors);
        }
        if let Some(q) = &mut self.queue {
            if q.plan(grid, actors, out) {
                return;
            }
            self.queue = None;
        }
        self.route.plan(tick, grid, actors, out);
        if grid.objective != Default::default()
            || !actors
                .iter()
                .any(|a| a.active() && a.kind == Kind::Infantry && a.goal.is_some())
        {
            self.refresh = 0;
            return;
        }
        // The host integrates acceleration every tick. Reconsider the local
        // heading after a walker can change its speed by a full cruise speed.
        // Route changes invalidate all old advice, including a neighbor's.
        let orders = || {
            actors
                .iter()
                .map(|a| (a.group, a.kind, a.goal.map(|v| v.to_array())))
        };
        if tick > 0
            && tick < self.refresh
            && grid.revision == self.revision
            && self.orders.iter().copied().eq(orders())
        {
            for (o, cmd) in out.iter_mut().zip(&self.commands) {
                if let Some(c) = cmd {
                    *o = *c;
                }
            }
            return;
        }
        self.orders.clear();
        self.orders.extend(orders());
        self.revision = grid.revision;
        let response = grid.speed(Kind::Infantry) / grid.accel(Kind::Infantry);
        self.refresh = tick.saturating_add((response / DT).clamp(1., 10.) as u32);
        self.commands.clear();
        self.commands.resize(actors.len(), None);
        self.agents.clear();
        for (id, a) in actors.iter().enumerate().filter(|(_, a)| a.active()) {
            let mobile = a.kind == Kind::Infantry && clear_trip(grid, a);
            let half = grid.half(a.kind);
            let mut agent = Agent {
                id: id as u32,
                position: a.pos.to_array(),
                velocity: a.velocity.to_array(),
                radius: if a.kind == Kind::Infantry {
                    half.x
                } else {
                    half.length()
                },
                mobile,
                ..Agent::default()
            };
            if let Some(goal) = a.goal.filter(|_| mobile) {
                let d = goal - a.pos;
                let limits = grid.limits(a.kind, a.pos);
                let left = (d.length() - 0.2 * a.tolerance()).max(0.);
                let speed = (1.75 * limits.acceleration * left).sqrt().min(limits.speed);
                agent.preferred = (d.normalize_or_zero() * speed).to_array();
            }
            self.agents.push(agent);
        }
        let advice = self
            .planner
            .plan(&self.agents, DT, |pos, r| blocked(grid, pos, r));
        for (a, proposal) in self.agents.iter().zip(advice) {
            if a.mobile {
                let cmd = &mut out[a.id as usize];
                cmd.reverse = false;
                cmd.velocity = a.preferred.into();
                cmd.velocity = cmd.velocity.lerp(proposal.velocity.into(), 0.25);
                self.commands[a.id as usize] = Some(*cmd);
            }
        }
    }
}
