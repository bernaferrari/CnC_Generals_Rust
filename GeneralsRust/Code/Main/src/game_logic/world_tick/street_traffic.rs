//! Crossing reservations for ground traffic and steering for road vehicles. Keep the route and its arrival
//! distance intact, and let the locomotor own acceleration and turning.
use super::super::*;
use super::contact_geometry::Hull;
use super::contact_policy::{collidable, road_vehicle, separate_traffic, solid_pair};

fn can_steer(o: &Object) -> bool {
    !o.allow_invalid_position
        && !o.moving_backwards
        && o.is_alive()
        && !o.is_disabled()
        && !o.is_physics_held()
}

fn driver(o: &Object) -> bool {
    o.road_chassis() && road_vehicle(o) && can_steer(o)
}

fn pedestrian(o: &Object) -> bool {
    matches!(o.loco_appearance, LocomotorAppearance::LegsTwo)
        && o.is_kind_of(KindOf::Infantry)
        && !o.is_kind_of(KindOf::Immobile)
        && !o.is_parachuting()
        && can_steer(o)
}

pub(super) fn participant(o: &Object) -> bool {
    driver(o) || pedestrian(o)
}

// Use the route tangent instead of the temporary steering angle, so drivers
// do not mistake each other's first avoidance turn for an all-clear.
fn course(o: &Object) -> Option<Vec3> {
    let m = &o.movement;
    let start = m
        .path_cursor
        .previous()
        .and_then(|i| m.path.node(i))
        .map_or(o.get_position(), |n| n.position);
    let end = m.current_path_position().or(m.target_position)?;
    (end - start).with_y(0.).try_normalize()
}

// Reserve only the conflict interval on this leg. Derive it from the live
// route so cancellation, removal and save/restore need no booking lifecycle.
#[derive(Clone, Copy)]
struct Approach {
    id: u32,
    hull: Hull,
    axis: Vec3,
    remaining: f32,
    speed: f32,
}

impl Approach {
    fn new(o: &Object, hull: Hull, axis: Vec3) -> Self {
        let m = &o.movement;
        let remaining = m
            .current_path_position()
            .or(m.target_position)
            .map_or(0., |p| (p - hull.center).dot(axis));
        Self {
            id: o.id.0,
            hull,
            axis,
            remaining,
            speed: m.velocity.dot(axis).max(0.),
        }
    }

    // Signed distances until the nose enters and tail leaves the other
    // lane. Project both oriented hulls onto its lateral axis.
    fn interval(self, other: Self) -> (f32, f32) {
        let normal = other.axis.cross(Vec3::Y);
        let rate = self.axis.dot(normal);
        let center = (other.hull.center - self.hull.center).dot(normal) / rate;
        let extent = (self.hull.span(normal) + other.hull.span(normal)) / rate.abs();
        (center - extent, center + extent)
    }

    fn yield_distance(self, peer: Self) -> Option<f32> {
        if peer.speed <= 0.1 {
            return None;
        }
        let (enter, exit) = self.interval(peer);
        let (arrival, clear) = peer.interval(self);
        if enter <= 0. || clear <= 0. || enter > self.remaining || arrival > peer.remaining {
            return None;
        }
        // A driver already committed clears first. Otherwise grant the
        // nearer nose priority, with the same ID tie break as narrow gates.
        if (arrival, self.id) > (enter, peer.id) {
            return None;
        }
        // A waiting driver must not release the reservation just because
        // braking reduced its own speed to zero.
        let speed = self.speed.max(peer.speed * 0.5);
        if arrival / peer.speed > exit / speed + 0.25 || enter / speed > clear / peer.speed + 0.25 {
            return None;
        }
        Some((enter - self.hull.half.z * 0.35).max(0.))
    }
}

// Capture route intent once after repathing. Keep the index local to
// this march pass so it cannot survive cancellation, restore or a new tick.
// The final contact sweep still uses the actual committed motion.
#[derive(Default)]
pub(super) struct TrafficFrame(Vec<Lane>);

struct Lane {
    approach: Approach,
    walking: bool,
    layer: u8,
}

impl TrafficFrame {
    pub(super) fn capture(world: &GameLogic) -> Self {
        if !world.motion_rules.enhanced() {
            return Self::default();
        }
        let mut lanes = Vec::new();
        for (_, o) in world.objects.registered() {
            if !participant(o)
                || !collidable(o, world.frame)
                || !world.partition_manager.is_registered(o.id.0)
            {
                continue;
            }
            let Some(axis) = course(o) else { continue };
            lanes.push(Lane {
                approach: Approach::new(o, Hull::of(o), axis),
                walking: pedestrian(o),
                layer: o.pathfind_layer,
            });
        }
        lanes.sort_unstable_by(|a, b| {
            a.approach
                .hull
                .center
                .x
                .total_cmp(&b.approach.hull.center.x)
                .then(a.approach.id.cmp(&b.approach.id))
        });
        Self(lanes)
    }

    fn visit(&self, lo: Vec3, hi: Vec3, mut visit: impl FnMut(&Lane)) {
        let start = self
            .0
            .partition_point(|lane| lane.approach.hull.center.x < lo.x);
        for lane in &self.0[start..] {
            let p = lane.approach.hull.center;
            if p.x > hi.x {
                break;
            }
            if p.z >= lo.z && p.z <= hi.z {
                visit(lane);
            }
        }
    }
}

struct Oncoming {
    along: f32,
    key: u32,
    peer_radii: glam::Vec2,
    peer_crush: bool,
    width: f32,
    side: f32,
    clearance: f32,
}

#[derive(Debug)]
pub(super) struct TrafficPlan {
    pub(super) heading: Vec3,
    pub(super) speed_limit: f32,
}

fn stopping_speed(braking: f32, distance: f32) -> f32 {
    // Include a short headway so the final approach does not alternate
    // between full throttle and braking near a stationary bumper.
    if distance.is_infinite() {
        return f32::INFINITY;
    }
    (2. * braking * distance).sqrt().min(distance / 0.25)
}

impl GameLogic {
    /// A grid detour around a pinched start can point behind the vehicle.
    /// Only remove it if both the live occupancy and the swept chassis fit.
    pub(in crate::game_logic) fn plan_departure(
        &self, id: ObjectId, route: &mut crate::game_logic::pathfinding::PathRoute, surfaces: u32,
    ) {
        use crate::game_logic::pathfinding::LineReceiver;
        use generals_sim::pathfinding::PathfindLayerEnum;
        if !self.motion_rules.enhanced() || route.len() < 3 { return; }
        let objects = self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory);
        let Some(mover) = objects.lookup(&id).filter(|o| driver(o)) else { return };
        let grid = &self.pathfinding_system.grid;
        let hull = Hull::of(mover);
        let radii = glam::Vec2::new(hull.half.x, hull.half.z);
        let crush = mover.crusher_level > 0;
        route.straighten_departure(grid.grid_size(), |from, to| {
            let Some(forward) = glam::Vec2::new(to.x - from.x, to.z - from.z).try_normalize() else {
                return false;
            };
            grid.line_passable_for_receiver_on_layer(
                grid.world_to_grid(from), grid.world_to_grid(to), surfaces, crush,
                mover.ignored_obstacle_id.map(|i| i.0), Some(LineReceiver { mover, objects }),
                PathfindLayerEnum::Ground,
            ) && grid.steering_contact(from, to, forward, radii, crush).is_none()
        });
    }

    fn traffic_clearance(
        &self,
        lanes: &TrafficFrame,
        o: &Object,
        body: Hull,
        forward: Vec3,
        walking: bool,
    ) -> (Option<Oncoming>, f32) {
        let right = forward.cross(Vec3::Y);
        let pos = o.get_position();
        let length = body.span(forward);
        // Passing on a shoulder needs a long runway. A walker only
        // brakes at crossings and needs no passing maneuver.
        let reach = if walking {
            (o.movement.max_speed * 1.5 + length).clamp(32., 200.)
        } else {
            (o.movement.max_speed * 6.5).max(length * 9.).min(200.)
        };
        let end = pos + forward * reach;
        // Include side approaches within roughly one braking distance.
        // Keep the query local even for unusually fast scripted vehicles.
        let lateral = (o.movement.max_speed * 0.75).min(40.);
        let margin = Vec3::splat(length + body.span(right) + lateral);
        let approach = Approach::new(o, body, forward);
        let mut nearest = None;
        let mut room = f32::INFINITY;
        lanes.visit(
            pos.min(end) - margin,
            pos.max(end) + margin,
            |lane| {
                let incoming = lane.approach;
                let key = incoming.id;
                if key == o.id.0 || lane.layer != o.pathfind_layer || (walking && lane.walking) {
                    return;
                }
                // Crossing intent stays stable for a tick. Close following
                // and passing need the pose the earlier driver committed,
                // particularly when that driver just cleared a narrow gate.
                let mixed = walking || lane.walking;
                let incoming = if !mixed && incoming.hull.center.distance_squared(body.center)
                    < (length + incoming.hull.half.x + 40.).powi(2)
                {
                    let Some(peer) = self.objects.get(&ObjectId(key)) else { return };
                    let Some(axis) = course(peer) else { return };
                    Approach::new(peer, Hull::of(peer), axis)
                } else {
                    incoming
                };
                let alignment = forward.dot(incoming.axis);
                if mixed && alignment.abs() >= 0.85 {
                    return;
                }
                let other = incoming.hull;
                let offset = other.center - pos;
                let along = offset.dot(forward);
                if along > reach {
                    return;
                }
                let clearance = length + other.span(forward);
                let width = body.half.z + other.half.z;
                let side = offset.dot(right);
                let crossing = alignment.abs() < 0.85;
                if along < -clearance
                    || (!crossing && side.abs() > width * 1.6)
                    || (other.center.y - body.center.y).abs() >= body.half.y + other.half.y
                {
                    return;
                }
                let gap = if crossing {
                    let Some(gap) = approach.yield_distance(incoming) else { return };
                    Some(gap)
                } else {
                    None
                };
                let Some(peer) = self.objects.get(&ObjectId(key)) else { return };
                if !solid_pair(o, peer, self.frame) || !separate_traffic(self, o, peer)
                {
                    return;
                }
                if let Some(gap) = gap {
                    log::trace!(target: "world::traffic", "tick={} driver={} yields_to={} gap={}", self.frame, o.id.0, key, gap);
                    room = room.min(gap);
                    return;
                }
                if alignment > 0.85
                    && along > 0.
                    && side.abs() < body.span(right) + other.span(right)
                {
                    // A queue can stop while traffic is still passing. Reserve
                    // space for the leading hull and brake before contact.
                    // Credit only the short distance the leader is already
                    // travelling, bounded by the current free space. A
                    // stopped queue immediately returns to the static gap.
                    let free = (along - clearance - width * 0.35).max(0.);
                    let lead = peer.movement.velocity.dot(forward).max(0.);
                    let gap = free + (lead * 0.15).min(free * 0.5);
                    room = room.min(gap);
                    return;
                }
                if alignment >= -0.85 {
                    return;
                }
                if nearest
                    .as_ref()
                    .is_none_or(|car: &Oncoming| (along, key) < (car.along, car.key))
                {
                    nearest = Some(Oncoming {
                        along,
                        key,
                        peer_radii: glam::Vec2::new(other.half.x, other.half.z),
                        peer_crush: peer.crusher_level > 0,
                        width,
                        side,
                        clearance,
                    });
                }
            },
        );
        (nearest, room)
    }

    pub(super) fn traffic_plan(
        &self,
        lanes: &TrafficFrame,
        o: &Object,
        goal: Vec3,
        braking: f32,
    ) -> Option<TrafficPlan> {
        if !self.motion_rules.enhanced() || !participant(o) || !collidable(o, self.frame) {
            return None;
        }
        let plan = self.plan_ground_motion(lanes, o, goal, braking)?;
        debug_assert!(plan.heading.is_normalized() && plan.speed_limit >= 0.,
            "frame {} driver {:?} invalid steering {:?}", self.frame, o.id, plan);
        log::trace!(target: "world::traffic",
            "tick={} id={} layer={} pos={:?} velocity={:?} target={:?} braking={} {:?}",
            self.frame, o.id.0, o.pathfind_layer, o.get_position(), o.movement.velocity,
            o.movement.current_path_position().or(o.movement.target_position), braking, plan);
        Some(plan)
    }

    fn plan_ground_motion(
        &self,
        lanes: &TrafficFrame,
        o: &Object,
        goal: Vec3,
        braking: f32,
    ) -> Option<TrafficPlan> {
        let forward = course(o)?;
        if goal.dot(forward) < 0.85 {
            return None;
        }
        let right = forward.cross(Vec3::Y);
        let body = Hull::of(o);
        let pos = o.get_position();
        let length = body.span(forward);
        let walking = pedestrian(o);
        let (nearest, mut room) = self.traffic_clearance(lanes, o, body, forward, walking);
        let mut speed_limit = stopping_speed(braking, room);
        if walking {
            return speed_limit.is_finite().then_some(TrafficPlan { heading: goal, speed_limit });
        }
        let grid = &self.pathfinding_system.grid;
        let radii = glam::Vec2::new(body.half.x, body.half.z);
        let turn_contact = |start, heading: Vec3, distance| {
            let axis = glam::Vec2::new(heading.x, heading.z);
            grid.steering_contact(
                start,
                start + heading * distance,
                axis,
                radii,
                o.crusher_level > 0,
            )
        };
        // Check the space both vehicles would need at their meeting point.
        // Measure from the route, not the current swerve, so the decision
        // stays stable while a driver pulls over.
        let route = o
            .movement
            .current_path_position()
            .or(o.movement.target_position)?;
        let center = pos + right * (route - pos).dot(right);
        // After yielding, aim back at the route before the next narrow
        // opening. A distant goal alone would cut across its corner.
        let offset = (center - pos).dot(right);
        let Some(Oncoming {
            along,
            key,
            peer_radii,
            peer_crush,
            width,
            side,
            clearance,
        }) = nearest
        else {
            let rejoin = if offset.abs() >= body.half.z * 0.4 {
                turn_contact(pos, forward, length * 5.).map(|stop| {
                    let run = (stop - pos).dot(forward).max(length);
                    let slope = (offset / (run * 0.6)).clamp(-0.55, 0.55);
                    (forward + right * slope).normalize()
                })
            } else {
                None
            };
            return (rejoin.is_some() || speed_limit < o.effective_max_speed()).then_some(
                TrafficPlan {
                    heading: rejoin.unwrap_or(goal),
                    speed_limit,
                },
            );
        };
        let passing_width = width * 1.35;
        let shoulder = center + right * (passing_width * 0.5);
        let pinch = grid.passing_lane_end(
            shoulder,
            shoulder + forward * along.max(length * 4.),
            glam::Vec2::new(forward.x, forward.z),
            radii,
            o.crusher_level > 0,
        );
        // Look far enough to reserve a long passage, but don't start
        // steering across an open approach until the turn is within reach.
        let horizon = (o.movement.max_speed * 4.5).max(length * 9.).min(160.);
        if along > horizon && pinch.is_none_or(|stop| (stop - center).dot(forward) > length * 6.) {
            return Some(TrafficPlan {
                heading: goal,
                speed_limit,
            });
        }
        let inside = pinch == Some(shoulder);
        let peer_inside = if pinch.is_some() {
            let far_side = center + forward * along - right * (passing_width * 0.5);
            grid.passing_lane_end(
                far_side,
                far_side - forward * peer_radii.x,
                glam::Vec2::new(-forward.x, -forward.z),
                peer_radii,
                peer_crush,
            ) == Some(far_side)
        } else {
            false
        };
        if inside && peer_inside && along > 0. && side.abs() < width {
            // No passing room for either driver. Split the usable gap
            // and reserve space to steer when the road opens again.
            let spare = (along - clearance - 4. * width).max(0.);
            return Some(TrafficPlan {
                heading: goal,
                speed_limit: stopping_speed(braking, room.min(spare * 0.5)),
            });
        }
        // A driver already in the passage has priority. Once the last
        // wall is behind the nose the tail sweep governs the exit turn.
        let obstruction = if inside {
            turn_contact(shoulder, forward, along.max(length * 4.))
        } else {
            pinch
        };
        let (sign, slope) = if let Some(stop) = obstruction {
            if inside || (!peer_inside && o.id.0 > key) {
                return Some(TrafficPlan {
                    heading: goal,
                    speed_limit,
                });
            }
            // Aim for the back of the queue when it is closer than the
            // entrance. Otherwise the last driver runs out of room to turn.
            room = room.min(((stop - pos).dot(forward) - 3. * body.half.x).max(0.));
            speed_limit = stopping_speed(braking, room);
            let gap = (width * 1.22 + offset).max(0.);
            (1., (gap / (room * 0.7).max(width)).min(0.48))
        } else {
            // Widen an existing gap instead of crossing the other driver's path.
            let sign = if side > width * 0.45 { -1. } else { 1. };
            let gap = (passing_width + side * sign).max(0.);
            (
                sign,
                (gap / ((along - clearance) * 0.4).max(width)).min(0.45),
            )
        };
        let mut heading = (forward + right * (sign * slope)).normalize();
        // A near-stationary pivot must not alternate between clearing and
        // hitting the same corner as yaw changes. When the driver can stop
        // in one tick, probe the intended pose. Otherwise allow for the
        // moving tail's current projection through a narrow opening.
        let can_stop = braking * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
        let probe = 2. * if o.movement.velocity.with_y(0.).length_squared() <= can_stop * can_stop {
            body.half.x
        } else {
            length
        };
        if turn_contact(pos - forward * probe, heading, probe).is_some()
            || turn_contact(pos, heading, probe).is_some()
        {
            heading = goal;
        }
        Some(TrafficPlan {
            heading,
            speed_limit,
        })
    }
}
