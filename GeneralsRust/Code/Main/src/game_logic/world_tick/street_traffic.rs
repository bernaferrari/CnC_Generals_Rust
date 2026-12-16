//! Local steering for opposing road traffic. Keep the route and its arrival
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

impl GameLogic {
    pub(super) fn passing_heading(&self, o: &Object, goal: Vec3) -> Option<Vec3> {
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
        let reach = (o.movement.max_speed * 2.5).max(length * 5.).min(120.);
        let end = pos + forward * reach;
        let margin =
            Vec3::splat(length + body.span(right) + self.partition_manager.sweep_cell_margin());
        let mut nearest = None;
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
                    || !course(peer).is_some_and(|heading| forward.dot(heading) < -0.85)
                {
                    return;
                }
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
                if nearest.is_none_or(|(d, id, _)| (along, key) < (d, id)) {
                    // Keep right on a centerline. If already passing on opposite
                    // sides, open that gap instead of steering across the peer.
                    let sign = if side > width * 0.45 { -1. } else { 1. };
                    let gap = (width * 1.35 + side * sign).max(0.);
                    let slope = (gap / ((along - clearance) * 0.4).max(width)).min(0.45);
                    nearest = Some((along, key, (forward + right * (sign * slope)).normalize()));
                }
            },
        );
        let (_, _, heading) = nearest?;
        let radii = glam::Vec2::new(body.half.x, body.half.z);
        let axis = glam::Vec2::new(heading.x, heading.z);
        let probe = pos + heading * length * 2.;
        self.pathfinding_system
            .grid
            .passing_lane_clear(pos, probe, axis, radii, o.crusher_level > 0)
            .then_some(heading)
    }
}
