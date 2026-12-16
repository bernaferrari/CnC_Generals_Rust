//! Local steering and braking for road traffic. Keep the route and its arrival
//! distance intact, and let the locomotor own acceleration and turning.
use super::super::*;
use super::contact_geometry::Hull;
use super::contact_policy::{collidable, mobile, separate_traffic, solid_pair};

pub(super) fn driver(o: &Object) -> bool {
    o.is_kind_of(KindOf::Vehicle)
        && !o.is_kind_of(KindOf::Aircraft)
        && mobile(o)
        && o.is_alive()
        && !o.is_disabled()
        && !o.allow_invalid_position
        && !o.moving_backwards
        && !o.is_physics_held()
        && matches!(
            o.loco_appearance,
            LocomotorAppearance::Treads
                | LocomotorAppearance::WheelsFour
                | LocomotorAppearance::Motorcycle
        )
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

struct Oncoming {
    along: f32,
    key: u32,
    width: f32,
    side: f32,
    clearance: f32,
}

pub(super) struct TrafficPlan {
    pub(super) heading: Vec3,
    pub(super) speed_limit: f32,
}

fn stopping_speed(o: &Object, distance: f32) -> f32 {
    // Include a short headway so the final approach does not alternate
    // between full throttle and braking near a stationary bumper.
    if distance.is_infinite() {
        return f32::INFINITY;
    }
    (2. * o.braking * distance).sqrt().min(distance / 0.25)
}

impl GameLogic {
    // One partition query for both following distance and opposing traffic.
    // The minimum gap and the (distance, ID) tie-break do not depend on the
    // order in which the spatial index was rebuilt after a save.
    fn road_clearance(&self, o: &Object, body: Hull, forward: Vec3) -> (Option<Oncoming>, f32) {
        let right = forward.cross(Vec3::Y);
        let pos = o.get_position();
        let length = body.span(forward);
        let reach = (o.movement.max_speed * 4.5).max(length * 9.).min(160.);
        let end = pos + forward * reach;
        let margin =
            Vec3::splat(length + body.span(right) + self.partition_manager.sweep_cell_margin());
        let mut nearest = None;
        let mut room = f32::INFINITY;
        self.partition_manager.visit_sweep_candidates(
            pos.min(end) - margin,
            pos.max(end) + margin,
            |key| {
                if key == o.id.0 {
                    return;
                }
                let Some(peer) = self.objects.get(&ObjectId(key)) else {
                    return;
                };
                if !driver(peer)
                    || !solid_pair(o, peer, self.frame)
                    || !separate_traffic(self, o, peer)
                {
                    return;
                }
                let Some(heading) = course(peer) else { return };
                let alignment = forward.dot(heading);
                let other = Hull::of(peer);
                let offset = other.center - body.center;
                let along = offset.dot(forward);
                let clearance = length + other.span(forward);
                let width = body.half.z + other.half.z;
                let side = offset.dot(right);
                if offset.y.abs() >= body.half.y + other.half.y
                    || along < -clearance
                    || along > reach
                    || side.abs() > width * 1.6
                {
                    return;
                }
                if alignment > 0.85
                    && along > 0.
                    && side.abs() < body.span(right) + other.span(right)
                {
                    // A queue can stop while traffic is still passing. Reserve
                    // space for the leading hull and brake before contact.
                    let gap = (along - clearance - width * 0.35).max(0.);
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
                        width,
                        side,
                        clearance,
                    });
                }
            },
        );
        (nearest, room)
    }

    pub(super) fn traffic_plan(&self, o: &Object, goal: Vec3) -> Option<TrafficPlan> {
        if !self.motion_rules.enhanced() || !driver(o) || !collidable(o, self.frame) {
            return None;
        }
        let forward = course(o)?;
        if goal.dot(forward) < 0.85 {
            return None;
        }
        let right = forward.cross(Vec3::Y);
        let body = Hull::of(o);
        let pos = o.get_position();
        let length = body.span(forward);
        let (nearest, mut room) = self.road_clearance(o, body, forward);
        let mut speed_limit = stopping_speed(o, room);
        let grid = &self.pathfinding_system.grid;
        let radii = glam::Vec2::new(body.half.x, body.half.z);
        let lane_end = |start, heading: Vec3, distance| {
            let axis = glam::Vec2::new(heading.x, heading.z);
            grid.passing_lane_end(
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
            width,
            side,
            clearance,
        }) = nearest
        else {
            let rejoin = if offset.abs() >= body.half.z * 0.4 {
                lane_end(pos, forward, length * 5.).map(|stop| {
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
        let shoulder = center + right * width * 0.675;
        let pinch = lane_end(shoulder, forward, along.max(length * 4.));
        let (sign, slope) = if let Some(stop) = pinch {
            // Use the same priority as TravelPass. Leave a length of road
            // free for the other driver's exit, then resume the original route.
            if o.id.0 > key {
                return Some(TrafficPlan {
                    heading: goal,
                    speed_limit,
                });
            }
            // Aim for the back of the queue when it is closer than the
            // entrance. Otherwise the last driver runs out of room to turn.
            room = room.min(((stop - pos).dot(forward) - 3. * body.half.x).max(0.));
            speed_limit = stopping_speed(o, room);
            let gap = (width * 1.22 + offset).max(0.);
            (1., (gap / (room * 0.7).max(width)).min(0.48))
        } else {
            // Widen an existing gap instead of crossing the other driver's path.
            let sign = if side > width * 0.45 { -1. } else { 1. };
            let gap = (width * 1.35 + side * sign).max(0.);
            (
                sign,
                (gap / ((along - clearance) * 0.4).max(width)).min(0.45),
            )
        };
        let mut heading = (forward + right * (sign * slope)).normalize();
        // Check the tail as well as the nose before turning out of the opening.
        if lane_end(pos - forward * length * 2., heading, length * 2.).is_some()
            || lane_end(pos, heading, length * 2.).is_some()
        {
            heading = goal;
        }
        Some(TrafficPlan {
            heading,
            speed_limit,
        })
    }
}
