//! Road manners that do not depend on others: braking before bad ground,
//! rejoining the route after a swerve, and leaving a parking place cleanly.
use super::super::*;
use super::contact_geometry::Hull;
use super::contact_policy::GroundRole;
use crate::game_logic::pathfinding::LineProbe;
use generals_game_domain::math::PortableMath as _;

pub(super) fn steering_role(o: &Object) -> Option<GroundRole> {
    if o.motion.locomotor.moving_backwards {
        None
    } else {
        GroundRole::active(o)
    }
}

/// Plan the approach on the existing traffic speed envelope. Slow down
/// before loose, flooded or frozen ground. Crews already inside fire or
/// gas keep going at full requested speed to get clear.
pub(super) fn approach_limit(
    ground: &generals_sim::environment::landscape::Ground,
    start: Vec3,
    end: Vec3,
    speed: f32,
    braking: f32,
) -> f32 {
    use generals_sim::environment::landscape::SPAN;
    use glam::Vec3Swizzles;
    if ground.is_empty() || speed <= 0. || braking <= 0. {
        return f32::INFINITY;
    }
    let here = ground.sample(start.xz());
    if here.heat > 0.38 || here.gas + here.concentration() + here.fallout > 0.1 {
        return f32::INFINITY;
    }
    let delta = (end - start).xz();
    let length = delta.length();
    let brake = braking * here.traction().0;
    let horizon = length
        .min(speed * speed / (2. * brake) + SPAN)
        .min(6. * SPAN);
    if horizon < 1. {
        return f32::INFINITY;
    }
    let axis = delta / length;
    let mut limit = f32::INFINITY;
    let mut distance = 0.;
    loop {
        let cell = ground.sample(start.xz() + axis * distance);
        let grip = cell.traction().0;
        if grip < 0.85 {
            let crossing = speed * grip.sqrt();
            let room = (distance - 0.5 * SPAN).max(0.);
            limit = limit.min((crossing * crossing + 2. * brake * room).sqrt());
        }
        if distance >= horizon {
            break;
        }
        distance = (distance + SPAN * 0.75).min(horizon);
    }
    limit
}

impl GameLogic {
    /// Recover locally after a swerve instead of rotating a whole straight
    /// around its far endpoint. The order ribbon uses this same intercept.
    pub(crate) fn route_intercept(&self, o: &Object) -> Option<Vec3> {
        if !self.rules.motion_rules.enhanced() || steering_role(o)? != GroundRole::Vehicle {
            return None;
        }
        let m = &o.movement;
        let a = m.path.node(m.path_cursor.previous()?)?;
        let b = m.path.node(m.path_cursor.current()?)?;
        if a.layer != b.layer || a.layer != Some(generals_sim::pathfinding::PathfindLayerEnum::Ground as u8) {
            return None;
        }
        let pos = o.get_position();
        let segment = b.position - a.position;
        let flat = segment.with_y(0.);
        let axis = flat.try_normalize()?;
        let along = (pos - a.position).dot(axis);
        let offset = (pos - a.position).dot(axis.cross(Vec3::Y)).abs();
        if offset < 0.15 || along < 0. { return None; }
        let hull = Hull::of(o);
        let radii = glam::Vec2::new(hull.half.x, hull.half.z);
        let look = (3. * radii.length()).max(2. * offset).max(o.effective_max_speed() * 0.8);
        let length = flat.length();
        if along + look + radii.x >= length { return None; }
        let target = a.position + segment * ((along + look) / length);
        let axis = glam::Vec2::new(target.x - pos.x, target.z - pos.z).try_normalize()?;
        let grid = &self.pathfinding_system.grid;
        let crush = o.motion.collision.crusher_level > 0;
        (grid.ground_leg_clear(pos, target, o.ground_surfaces(), crush)
            && grid.steering_contact(pos, target, axis, radii, crush).is_none()).then_some(target)
    }

    /// Aircraft can require a precise 3D docking point. Ground traffic
    /// already checked the goal during routing, including any fallback.
    pub(in crate::game_logic) fn precise_endpoint_layer(&self, unit: &Object, goal: Vec3) -> Option<u8> {
        if !unit.motion.locomotor.ultra_accurate || !goal.is_finite()
            || (self.rules.motion_rules.enhanced() && GroundRole::of(unit).is_some())
        {
            return None;
        }
        Some(self.path_layer_for_point(goal))
    }

    /// Keep the intended parking spot within the cell the search admitted.
    /// A neighboring cell may be a deliberate fallback around a building.
    /// Direct orders, queued orders and retries must all honor that decision.
    pub(in crate::game_logic) fn refine_ground_goal(
        &self,
        id: ObjectId,
        route: &mut crate::game_logic::pathfinding::PathRoute,
        goal: Vec3,
        surfaces: u32,
    ) {
        use generals_sim::pathfinding::PathfindLayerEnum;
        if !self.rules.motion_rules.enhanced() || !goal.is_finite() || route.is_empty() {
            return;
        }
        let Some(unit) = self.objects.get(&id) else { return };
        // A repair pad or factory can issue the departure before the
        // locomotor resumes. Eligibility here must match the installer.
        if GroundRole::of(unit).is_none() {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        // A start at the center of the destination cell produces a single
        // node. Keep the start distinct from the point to walk toward.
        if route.len() == 1 {
            let layer = route.optimized_layer(0);
            let end = route[0];
            route.set_node_position(0, unit.get_position());
            route.push(end);
            route.set_node_layer(1, layer);
        }
        let index = route.nodes().len() - 1;
        let endpoint = &route.nodes()[index];
        let ground = PathfindLayerEnum::Ground;
        let (_, centered) = crate::game_logic::PathfindingGrid::radius_and_center(
            unit.geometry_info().bounding_circle_radius(), grid.grid_size(),
        );
        let cell = grid.cell_for_unit_position(goal, centered);
        if cell != grid.cell_for_unit_position(endpoint.position, centered)
            || endpoint.layer.is_some_and(|layer| layer != ground as u8)
            || self.path_layer_for_point(goal) != ground as u8
        {
            return;
        }

        // Walk the centerline once. Only the parking maneuver needs the
        // full hull sweep, whose bounding box can span a whole map.
        let from = route[route.len() - 2];
        let target = goal.with_y(endpoint.position.y);
        let crush = unit.motion.collision.crusher_level > 0;
        if !grid.ground_leg_clear(from, target, surfaces, crush) {
            return;
        }
        let offset = glam::Vec2::new(target.x - from.x, target.z - from.z);
        if let Some(axis) = offset.try_normalize() {
            let hull = Hull::of(unit);
            let radii = glam::Vec2::new(hull.half.x, hull.half.z);
            let approach = offset.length().min(2. * grid.grid_size() + radii.x);
            let parking = target - Vec3::new(axis.x, 0., axis.y) * approach;
            if grid.steering_contact(parking, target, axis, radii, crush).is_some() {
                return;
            }
        }
        route.set_node_position(index, target);
    }

    /// A grid detour around a pinched start can point behind the vehicle.
    /// Only remove it if both the live occupancy and the swept chassis fit.
    pub(in crate::game_logic) fn plan_departure(
        &self,
        id: ObjectId,
        route: &mut crate::game_logic::pathfinding::PathRoute,
        surfaces: u32,
    ) {
        use crate::game_logic::pathfinding::LineReceiver;
        use generals_sim::pathfinding::PathfindLayerEnum;
        if !self.rules.motion_rules.enhanced() || route.len() < 3 { return; }
        let objects = self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory);
        let Some(mover) = objects.lookup(&id).filter(|o| steering_role(o) == Some(GroundRole::Vehicle)) else { return };
        let grid = &self.pathfinding_system.grid;
        let hull = Hull::of(mover);
        let radii = glam::Vec2::new(hull.half.x, hull.half.z);
        let crush = mover.motion.collision.crusher_level > 0;
        let clear = |from: Vec3, to: Vec3| {
            let Some(forward) = glam::Vec2::new(to.x - from.x, to.z - from.z).try_normalize() else {
                return false;
            };
            grid.line_passable_for_receiver_on_layer(
                grid.world_to_grid(from),
                grid.world_to_grid(to),
                LineProbe {
                    surfaces,
                    is_crusher: crush,
                    ignore_obstacle: mover.motion.blocking.ignored_obstacle_id.map(|i| i.0),
                    receiver: Some(LineReceiver { mover, objects }),
                },
                PathfindLayerEnum::Ground,
            ) && grid
                .steering_contact(from, to, forward, radii, crush)
                .is_none()
        };
        route.straighten_departure(grid.grid_size(), clear);
        let rate = mover.effective_turn_rate();
        if rate > 0. {
            let radius = (0.72 * mover.effective_max_speed() / rate)
                .max(mover.calc_min_turn_radius()).max(radii.length());
            route.ease_ground_turns(radius, clear);
        }
    }
}

#[test]
fn interactive_approach_brakes_before_a_slick_but_never_slows_escape_from_fire() {
    use generals_sim::environment::landscape::{Deposit, Ground};
    let mut g = Ground::default();
    let from = Vec3::new(8., 0., 8.);
    let to = Vec3::new(88., 0., 8.);
    let drive = |g: &Ground| approach_limit(g, from, to, 55., 12.);
    assert!(drive(&g).is_infinite());
    g.deposit(glam::Vec2::new(40., 8.), Deposit::Fuel, 1.);
    let limit = drive(&g);
    assert!(limit > 0. && limit < 55.);
    assert!(approach_limit(&g, from, from + Vec3::X * 10., 55., 12.).is_infinite());
    g.deposit(glam::Vec2::splat(8.), Deposit::Heat, 1.);
    assert!(drive(&g).is_infinite());
}
