//! Independent point-to-point controller. Only the referee integrates motion.
use super::passage::Queue;
use glam::Vec2;
use rts_motion_kit::corridor::{Router, Trip, departure_delays};
use rts_traffic::fleet::{Fleet, Settings, Unit};
use traffic_challenge::{Agent as Actor, Command, DT, Grid, HZ, Kind};

#[derive(Default)]
pub struct Coordinated {
    routes: super::routes::Routes,
    march: Option<super::straight::March>,
    queue: Option<Queue>,
    router: Option<Router>,
    fleet: Fleet,
    trips: Vec<Trip>,
    units: Vec<Unit>,
    stalled: Vec<u32>,
    backing: Vec<Option<Retreat>>,
    revision: u32,
    delays: Vec<f32>,
    issued: u32,
    orders: Vec<(u16, Kind, Option<[f32; 2]>)>,
}

fn blocked(grid: &Grid, [x, y]: [f32; 2], radius: f32) -> bool {
    let tile = |v: f32| (v / grid.cell).floor() as i32;
    (tile(y - radius)..=tile(y + radius))
        .any(|j| (tile(x - radius)..=tile(x + radius)).any(|i| grid.solid(i, j)))
}

struct Retreat {
    start: Vec2,
    tick: u32,
}

// A chassis pressed nose-first against a wall can have a valid detour
// but no room to rotate onto it. Retreat along its axis before trying
// the turn again. The referee still checks every swept displacement.
fn make_room(
    state: &mut Option<Retreat>,
    stalled: &mut u32,
    tick: u32,
    grid: &Grid,
    u: &Unit,
) -> Option<Command> {
    let p = Vec2::from_array(u.position);
    let f = Vec2::from_array(u.forward);
    if state.is_none()
        && u.stalled >= 2 * HZ
        && u.direction != [0.; 2]
        && blocked(grid, (p + f * u.half_length).to_array(), u.half_width)
        && !blocked(
            grid,
            (p - f * (u.half_length + u.half_width)).to_array(),
            u.half_width,
        )
    {
        *state = Some(Retreat { start: p, tick });
    }
    let retreat = state.as_ref()?;
    if tick - retreat.tick >= HZ
        || p.distance_squared(retreat.start) >= (1.2 * u.half_length).powi(2)
        || u.direction == [0.; 2]
    {
        *state = None;
        *stalled = 0;
        return None;
    }
    Some(Command {
        velocity: -f * u.speed * 0.6,
        reverse: true,
    })
}

impl Coordinated {
    pub fn plan(&mut self, tick: u32, grid: &Grid, actors: &[Actor], out: &mut [Command]) {
        if tick == 0 || self.revision != grid.revision {
            self.orders.clear();
            self.march = super::straight::March::new(grid, actors);
            self.queue = Queue::new(grid, actors);
            self.router = None;
            self.revision = grid.revision;
            self.stalled.clear();
        }
        if let Some(m) = &self.march {
            if m.plan(actors, out) {
                return;
            }
            out.fill(Command::default());
            self.march = None;
        }
        if let Some(q) = &mut self.queue {
            if q.plan(grid, actors, out) {
                return;
            }
            out.fill(Command::default());
            self.queue = None;
        }
        let router = self
            .router
            .get_or_insert_with(|| Router::new(grid.width, grid.height, grid.cell, &grid.blocked));
        self.trips.clear();
        self.trips.extend(actors.iter().map(|a| {
            let half = grid.half(a.kind);
            Trip {
                position: a.pos.to_array(),
                goal: a.goal.unwrap_or(a.pos).to_array(),
                half_length: half.x,
                half_width: half.y,
                speed: grid.speed(a.kind),
                group: a.group.into(),
            }
        }));
        let lanes = router.multiple_openings();
        let orders = || {
            actors
                .iter()
                .map(|a| (a.group, a.kind, a.goal.map(|p| p.to_array())))
        };
        if !self.orders.iter().copied().eq(orders()) {
            self.orders.clear();
            self.orders.extend(orders());
            self.routes.assign(grid, actors);
            self.backing.clear();
            self.issued = tick;
            self.stalled.clear();
            self.delays = if lanes && !self.routes.formation() {
                departure_delays(&self.trips)
            } else {
                vec![0.; actors.len()]
            };
            // On approach, let the column follow its lane. Stronger
            // local turns are useful on open ground with crossing traffic.
            self.fleet = Fleet::with_settings(Settings {
                steering: self.routes.steering(lanes),
                ..Settings::default()
            });
        }
        let targets = if self.routes.formation() {
            Vec::new()
        } else {
            router.guide(&self.trips)
        };
        self.units.clear();
        let mut searches = 0;
        self.stalled.resize(actors.len(), 0);
        for (id, a) in actors.iter().enumerate().filter(|(_, a)| a.active()) {
            let trip = self.trips[id];
            // Limit bursts when an entire front stalls at once.
            if searches < 2 && self.routes.request_if_needed(grid, id, a, self.stalled[id]) {
                searches += 1;
            }
            let recovering = self.routes.active(id);
            let target = if recovering {
                self.routes
                    .guide(id, a.pos, grid.cell)
                    .unwrap_or_else(|| Vec2::from_array(trip.goal))
            } else {
                Vec2::from_array(targets[id])
            };
            let to = target - a.pos;
            let left = if target.to_array() == trip.goal {
                to.length()
            } else {
                f32::INFINITY
            };
            let limits = grid.limits(a.kind, a.pos);
            let speed = (1.75 * limits.acceleration * (left - 0.2 * a.tolerance()).max(0.))
                .sqrt()
                .min(limits.speed);
            let (s, c) = a.heading.sin_cos();
            let mobile = (tick - self.issued) as f32 * DT >= self.delays[id]
                && a.goal.is_some()
                && left > 0.55 * a.tolerance();
            self.stalled[id] = if mobile && a.velocity.length() < 0.15 * limits.speed {
                self.stalled[id].saturating_add(1)
            } else {
                0
            };
            // Same-bank ranks need no per-neighbor search on a clear bank.
            // Their velocity follows the kit waypoint and the same braking curve.
            if lanes && a.kind == Kind::Infantry && left.is_finite() {
                out[id] = Command {
                    velocity: if mobile {
                        to.normalize_or_zero() * speed
                    } else {
                        Default::default()
                    },
                    reverse: false,
                };
                continue;
            }
            self.units.push(Unit {
                id: id as u32,
                position: trip.position,
                velocity: a.velocity.to_array(),
                direction: if mobile {
                    to.normalize_or_zero().to_array()
                } else {
                    [0.; 2]
                },
                distance: left,
                speed,
                forward: [c, s],
                half_length: trip.half_length,
                half_width: trip.half_width,
                walker: a.kind == Kind::Infantry,
                layer: 0,
                stalled: self.stalled[id],
            });
        }
        let advice = self.fleet.plan(&self.units, DT, |p, r| blocked(grid, p, r));
        for (u, cmd) in self.units.iter().zip(advice) {
            let id = u.id as usize;
            let recovering = self.routes.active(id);
            // Keep coordinated turns on their assigned formation paths.
            if recovering && !u.walker && !self.routes.formation() {
                if self.backing.is_empty() {
                    self.backing.resize_with(actors.len(), || None);
                }
                if let Some(command) =
                    make_room(&mut self.backing[id], &mut self.stalled[id], tick, grid, u)
                {
                    out[id] = command;
                    continue;
                }
            }
            out[id] = Command {
                velocity: cmd.velocity.into(),
                reverse: (lanes || recovering)
                    && !u.walker
                    && (u.distance < 100. || (recovering && u.stalled >= 15))
                    && (u.direction[0] * u.forward[0] + u.direction[1] * u.forward[1]) < -0.5,
            };
        }
    }
}
