//! Reference planner. Replace this module to enter another approach.
//! Orders reserve lane capacity once per batch. Each tick only updates
//! traffic lights, local spacing, and a target velocity for the simulator.
use crate::{Agent, Command, DT, Grid, Kind};
use glam::Vec2;
mod roads;
use roads::{Crossing, Roads};

#[derive(Default)]
pub struct Solver {
    revision: u32,
    roads: Roads,
    routes: Vec<Route>,
    lights: Vec<Light>,
    neighbors: Neighbors,
}

/// Preserve the incoming formation as a simple baseline for an area order.
/// Freeze offsets when orders change. Deriving them again each tick would
/// keep moving the destination beneath each soldier.
struct Rally {
    center: Vec2,
    scale: f32,
}

impl Rally {
    fn fit(radius: f32, agents: &[Agent]) -> Option<Self> {
        let mut moving = agents.iter().filter(|a| a.active() && a.goal.is_some());
        let origin = moving.next()?.pos;
        let (min, max) = moving.fold((origin, origin), |(min, max), a| {
            (min.min(a.pos), max.max(a.pos))
        });
        let half = (max - min) * 0.5;
        let extent = half.length();
        Some(Self {
            center: min + half,
            scale: (radius * 0.96 / extent.max(1.)).min(1.),
        })
    }
}

struct Route {
    goal: Option<Vec2>,
    offset: Vec2,
    path: Vec<Crossing>,
    next: usize,
    start: f32,
    bay: Vec2,
}

#[derive(Default)]
struct Light {
    sign: f32,
    remaining: [usize; 2],
    since: u32,
}

impl Solver {
    fn route_batch(&mut self, grid: &Grid, agents: &[Agent]) {
        self.revision = grid.revision;
        self.roads = Roads::survey(grid, agents);
        self.lights = self.roads.lanes.iter().map(|_| Light::default()).collect();
        self.routes.clear();
        let rally = grid
            .objective
            .rally_radius
            .and_then(|radius| Rally::fit(radius, agents));
        for a in agents {
            let path = a
                .goal
                .map(|p| self.roads.reserve(grid, a, p))
                .unwrap_or_default();
            self.routes.push(Route {
                goal: a.goal,
                offset: rally
                    .as_ref()
                    .map_or(Vec2::ZERO, |r| (a.pos - r.center) * r.scale),
                path,
                next: 0,
                start: 0.,
                bay: a.pos,
            });
        }
        let axis = self.roads.axis;
        let span = [grid.width, grid.height][1 - axis] as f32 * grid.cell;
        for i in 0..self.roads.lanes.len() {
            if self.roads.lanes[i].single {
                for sign in [1., -1.] {
                    self.schedule_convoy(grid, i, sign, span, agents);
                }
            }
        }
    }

    /// Book headway at the first shared gate. Until their departures, waiting
    /// drivers hold position on green or make space for the convoy on red.
    fn schedule_convoy(
        &mut self,
        grid: &Grid,
        lane_id: usize,
        sign: f32,
        span: f32,
        agents: &[Agent],
    ) {
        let lane = self.roads.lanes[lane_id];
        let x = self.roads.axis;
        let y = 1 - x;
        let entry = if sign > 0. { lane.entry } else { lane.exit };
        let mut members = Vec::new();
        for (id, route) in self.routes.iter().enumerate() {
            let Some(first) = route.path.first() else {
                continue;
            };
            if first.lane != lane_id || first.sign != sign {
                continue;
            }
            let a = agents[id];
            let left = (entry - a.pos[x]).abs();
            let lateral = (a.pos[y] - lane.center).abs();
            // Penalize oblique approaches to allow for lining up.
            let eta = (left.hypot(lateral) + 0.4 * lateral) / grid.speed(a.kind);
            members.push((id, eta));
        }
        if members.is_empty() {
            return;
        }
        members.sort_by(|a, b| a.1.total_cmp(&b.1));
        let offsets = members
            .iter()
            .map(|&(id, _)| agents[id].pos[y] - lane.center);
        let shift = waiting_bay_shift(offsets, lane.center, span);
        let mut free = 0f32;
        for (id, eta) in members {
            let k = agents[id].kind;
            self.routes[id].bay[y] += shift;
            self.routes[id].start = (free - eta).max(0.);
            // A turn at a single-file gate sweeps the diagonal before the
            // rear corner clears. Walkers already have circular footprints.
            let half = grid.half(k);
            let reach = if k == Kind::Infantry {
                half.x
            } else {
                half.length()
            };
            free = free.max(eta) + (2. * reach + 16.) / grid.speed(k);
        }
    }

    /// A finite convoy keeps the right of way until its last bumper
    /// clears. The other entrance stays free of waiting vehicles.
    fn advance_lights(&mut self, grid: &Grid, tick: u32, agents: &[Agent]) {
        for light in &mut self.lights {
            light.remaining = [0; 2];
        }
        for (route, a) in self.routes.iter_mut().zip(agents) {
            while let Some(&Crossing { lane, sign }) = route.path.get(route.next) {
                let road = self.roads.lanes[lane];
                let out = if sign > 0. { road.exit } else { road.entry };
                if (a.pos[self.roads.axis] - out) * sign < grid.half(a.kind).length() + 2. {
                    self.lights[lane].remaining[usize::from(sign > 0.)] += 1;
                    break;
                }
                route.next += 1;
            }
        }
        for light in &mut self.lights {
            if light.sign == 0. || light.remaining[usize::from(light.sign > 0.)] == 0 {
                light.since = tick;
                light.sign = if light.remaining[1] >= light.remaining[0] {
                    1.
                } else {
                    -1.
                };
            }
        }
    }

    fn target(&self, grid: &Grid, tick: u32, id: usize, a: &Agent, goal: Vec2) -> (Vec2, bool) {
        let route = &self.routes[id];
        let Some(&Crossing { lane, sign }) = route.path.get(route.next) else {
            return (goal, false);
        };
        let x = self.roads.axis;
        let y = 1 - x;
        let road = self.roads.lanes[lane];
        let entry = if sign > 0. { road.entry } else { road.exit };
        let distance = sign * (entry - a.pos[x]);
        let margin = grid.half(a.kind).length();
        let mut aim = a.pos;
        if road.single && sign != self.lights[lane].sign {
            return (route.bay, true);
        }
        if (tick - self.lights[lane].since) as f32 * DT < route.start {
            return (a.pos, true);
        }
        let err = (a.pos[y] - road.center).abs();
        let lead = (margin * 3.5).max(16.);
        let entering = distance > lead * 0.65 && err > 2.;
        aim[x] = if entering {
            a.pos[x] + sign * (distance - lead).max(9.)
        } else {
            a.pos[x] + sign * (1.5 * margin).max(12.)
        };
        aim[y] = road.center;
        (aim, road.single || distance < lead * 1.5)
    }

    pub fn plan(&mut self, tick: u32, grid: &Grid, agents: &[Agent], commands: &mut [Command]) {
        if tick == 0
            || self.revision != grid.revision
            || self.routes.len() != agents.len()
            || self
                .routes
                .iter()
                .zip(agents)
                .any(|(r, a)| r.goal != a.goal)
        {
            self.route_batch(grid, agents);
        }
        self.advance_lights(grid, tick, agents);
        self.neighbors.rebuild(grid, agents);
        for (id, a) in agents.iter().enumerate() {
            commands[id].velocity = Vec2::ZERO;
            let Some(goal) = a.goal else { continue };
            let goal = goal + self.routes[id].offset;
            let (aim, aligned) = self.target(grid, tick, id, a, goal);
            let delta = aim - a.pos;
            let range = delta.length();
            if range <= 0.65 * a.tolerance() {
                continue;
            }
            let forward = delta / range;
            let braking = (2. * grid.accel(a.kind) * (range - 0.35 * a.tolerance())).sqrt();
            let speed = (braking - grid.accel(a.kind) * DT).clamp(0., grid.speed(a.kind));
            // Infantry on a direct formation leg already have distinct
            // posts. Avoid an all-neighbor sweep through dense ranks.
            let hold_rank = grid.objective.rally_radius.is_some() && a.kind == Kind::Infantry;
            commands[id].velocity = if aim == goal && (hold_rank || range < 2.5 * a.tolerance()) {
                forward * speed
            } else {
                self.neighbors
                    .steer(grid, agents, id, forward, speed, aligned)
            };
        }
    }
}

/// Move the whole waiting formation to its nearer shoulder. Keep the
/// outermost hull on the map and leave room opposite the gate to fan out.
fn waiting_bay_shift(offsets: impl Iterator<Item = f32> + Clone, center: f32, span: f32) -> f32 {
    let hand = offsets.clone().sum::<f32>().signum();
    let nearest = offsets
        .clone()
        .map(|off| off * hand)
        .fold(f32::INFINITY, f32::min);
    let limit = if hand > 0. { span - center } else { center };
    let last = offsets.map(|off| off * hand).fold(0., f32::max);
    let margin = Kind::Tank.half().length();
    hand * (margin * 5.5 - nearest).min(limit - last - margin).max(0.)
}

// A fixed-width linked grid. Bins are rebuilt once for the whole frame.
const CELL: f32 = 72.;
const END: usize = usize::MAX;

#[derive(Default)]
struct Neighbors {
    width: usize,
    heads: Vec<usize>,
    next: Vec<usize>,
    axes: Vec<Vec2>,
}

impl Neighbors {
    fn rebuild(&mut self, grid: &Grid, agents: &[Agent]) {
        self.width = (grid.width as f32 * grid.cell / CELL).ceil() as usize + 3;
        let height = (grid.height as f32 * grid.cell / CELL).ceil() as usize + 3;
        self.heads.resize(self.width * height, END);
        self.heads.fill(END);
        self.next.resize(agents.len(), END);
        // Infantry do not need a heading cache. Allocate only as far as
        // the last active chassis, even in very large mixed crowds.
        self.axes.clear();
        for (i, a) in agents.iter().enumerate() {
            if !a.active() {
                continue;
            }
            if a.kind != Kind::Infantry {
                self.axes.resize(i, Vec2::ZERO);
                self.axes.push(Vec2::from_angle(a.heading));
            }
            let cell = self.index(a.pos);
            self.next[i] = std::mem::replace(&mut self.heads[cell], i);
        }
    }

    fn index(&self, p: Vec2) -> usize {
        (1 + (p.y / CELL) as usize) * self.width + 1 + (p.x / CELL) as usize
    }

    // Half-extents in the intended lane frame. A turning chassis sweeps
    // its long corners across the lane even if its center stays on course.
    fn vehicle_span(&self, half: Vec2, id: usize, front: Vec2) -> Vec2 {
        let axis = self.axes[id];
        half * axis.dot(front).abs() + Vec2::new(half.y, half.x) * axis.perp_dot(front).abs()
    }

    fn steer(
        &self,
        grid: &Grid,
        agents: &[Agent],
        id: usize,
        front: Vec2,
        speed: f32,
        aligned: bool,
    ) -> Vec2 {
        let a = &agents[id];
        let side = front.perp();
        let center = self.index(a.pos);
        let mut limit = speed;
        let mut lateral = 0.;
        let base = grid.half(a.kind);
        let turning = if a.kind == Kind::Infantry {
            base
        } else {
            self.vehicle_span(base, id, front).max(base)
        };
        for row in [center - self.width, center, center + self.width] {
            for &head in &self.heads[row - 1..=row + 1] {
                let mut key = head;
                while key != END {
                    let j = key;
                    key = self.next[key];
                    if j == id {
                        continue;
                    }
                    let b = &agents[j];
                    let delta = b.pos - a.pos;
                    let ahead = delta.dot(front);
                    if ahead <= 0. || ahead > CELL {
                        continue;
                    }
                    // In a convoy the leader can brake and swing across the
                    // follower's path. Cross traffic instead needs room to
                    // pass without both drivers yielding to each other.
                    let convoy =
                        a.group == b.group && a.kind != Kind::Infantry && b.kind != Kind::Infantry;
                    let peer = grid.half(b.kind);
                    let (half, other, buffer) = if convoy {
                        let rotated = self.vehicle_span(peer, j, front);
                        let swinging = turning.y > base.y + 0.5 || rotated.y > peer.y + 0.5;
                        (turning, rotated, if swinging { 2.5 } else { 1. })
                    } else {
                        (base, peer, 1.)
                    };
                    let width = half.y + other.y + buffer;
                    let offset = delta.dot(side);
                    if offset.abs() >= width {
                        continue;
                    }
                    let gap = ahead - half.x - other.x;
                    let peer_speed = b.velocity.dot(front);
                    if !aligned
                        && (peer_speed < -2. || b.velocity.length_squared() < 4.)
                        && (a.group != b.group
                            || b.goal.is_none_or(|g| g.distance(b.pos) < b.tolerance()))
                    {
                        // Opposing vehicles pass to their own right. A parked
                        // hull instead favors the shoulder closer to the mover.
                        let hand = if peer_speed < -2. || offset >= 0. {
                            -1.
                        } else {
                            1.
                        };
                        let urgency = (1. - gap / (0.7 * speed).max(1.)).clamp(0., 1.);
                        lateral += hand * urgency;
                    }
                    let follow = peer_speed.max(0.) + (gap - buffer) * 2.;
                    let floor = if convoy && peer_speed > 1. {
                        0.
                    } else if aligned {
                        speed * 0.24
                    } else {
                        speed * 0.5
                    };
                    limit = limit.min(follow.max(floor));
                }
            }
        }
        (front * limit + side * lateral.clamp(-1., 1.) * speed * 0.8).clamp_length_max(speed)
    }
}

#[cfg(test)]
mod tests;
