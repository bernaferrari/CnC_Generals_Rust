//! Plan repairs against the pre-movement world. Only after the last search
//! may a new route move another unit aside (AIUpdate.cpp:1731-1754).
use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};
use crate::game_logic::pathfinding::{PathRoute, PathfindingGround, PathfindingSystem};
use crate::game_logic::{HostObjectRead, PathfindingGrid};
use crate::read_or_recover;

/// Each phase preserves the input order. The two kinds of failure differ
/// in whether the unit should stop and ask for a retry.
#[derive(Default)]
struct RouteRepairs {
    yield_stuck: Vec<ObjectId>,
    quick_misses: Vec<ObjectId>,
    failed: Vec<ObjectId>,
    replacements: Vec<(ObjectId, PathRoute)>,
    closest: Vec<ObjectId>,
    quick_retries: Vec<(ObjectId, bool)>,
    concessions: Vec<ObjectId>,
}

enum RouteRequest {
    Escape { first: Vec3, second: Vec3 },
    Destination(Vec3),
}

enum Repair {
    Keep,
    Direct { airborne: bool },
    Flight(Option<PathRoute>),
    Ground(PathRoute),
    Patched(PathRoute),
    Closest(Option<PathRoute>),
    Concede,
}

/// One terrain observation and one read view cover the primary search
/// and its fallback. Neither can outlive the synchronous search.
struct RouteSearch<'a> {
    finder: &'a mut PathfindingSystem,
    ground: PathfindingGround<'a>,
    objects: HostObjectRead<'a>,
    unit: &'a Object,
    human: bool,
}

impl RouteSearch<'_> {
    fn escape(&mut self, first: Vec3, second: Vec3) -> Option<PathRoute> {
        let unit = self.unit;
        self.finder.find_safe_path_from(
            first,
            second,
            unit.sensors.vision.vision_range.max(50.),
            Traversal::new(
                unit.ground_surfaces(),
                unit.motion.collision.crusher_level > 0,
            ),
            self.human,
            PathQuery::new(self.objects, unit.id, &self.ground),
        )
    }

    fn route_to(&mut self, goal: Vec3, aircraft: bool) -> Option<PathRoute> {
        let unit = self.unit;
        self.finder.find_path_ex_surfaces(
            unit.get_position(),
            goal,
            PathQuery::new(self.objects, Some(unit.id), &self.ground),
            aircraft,
            Traversal::new(unit.ground_surfaces(), unit.motion.collision.crusher_level > 0),
        )
    }

    fn closest(&mut self, goal: Vec3) -> Repair {
        let unit = self.unit;
        Repair::Closest(self.finder.find_closest_path(
            unit.get_position(),
            goal,
            Traversal::new(unit.ground_surfaces(), unit.motion.collision.crusher_level > 0),
            self.human,
            0.,
            PathQuery::new(self.objects, unit.id, &self.ground),
        ))
    }

    fn repair(&mut self, goal: Vec3) -> Repair {
        let unit = self.unit;
        let from = unit.get_position();
        let surfaces = unit.ground_surfaces();
        let aircraft = unit.is_kind_of(KindOf::Aircraft)
            || unit.identity.object_type == crate::game_logic::ObjectType::Aircraft;
        if surfaces & crate::game_logic::object::LOCO_SURFACE_AIR != 0
            && !PathfindingGrid::is_doing_ground_movement_full(unit)
        {
            if unit.motion.blocking.is_blocked_and_stuck
                && unit
                    .movement
                    .path
                    .last()
                    .is_some_and(|last| goal.distance_squared(*last) < 0.25)
            {
                return Repair::Keep;
            }
            if aircraft && !unit.is_kind_of(KindOf::Projectile) {
                return Repair::Flight(self.route_to(goal, true).filter(|path| path.len() >= 2));
            }
            return Repair::Direct { airborne: true };
        }

        let ignore = unit.motion.blocking.ignored_obstacle_id;
        if self
            .finder
            .leftover_should_force_direct_path_for_off_map_start(from, goal, &self.ground)
            || self
                .finder
                .leftover_should_use_direct_path_for_line_passable_non_final_goal(
                    unit.motion.navigation.is_final_goal,
                    from,
                    goal,
                    surfaces,
                    ignore,
                )
        {
            return Repair::Direct { airborne: false };
        }
        let grid = &self.finder.grid;
        let valid = grid.valid_movement_position(
            grid.world_to_grid(goal),
            grid.layer_for_destination(goal, &self.ground),
            surfaces,
            unit.motion.collision.crusher_level > 0,
            ignore.map_or(0, |id| id.0),
        );
        if unit.motion.blocking.is_blocked_and_stuck {
            // A failed patch of a real route concedes the lane. A unit
            // starting without a route can still try a nearby endpoint.
            if valid
                && let Some(path) = self.finder.patch_path(
                    from,
                    &unit.movement.path,
                    Traversal::new(surfaces, unit.motion.collision.crusher_level > 0),
                    PathQuery::new(self.objects, Some(unit.id), &self.ground),
                )
            {
                return Repair::Patched(path);
            }
            if !unit.movement.path.is_empty() {
                return Repair::Concede;
            }
        } else if valid && let Some(path) = self.route_to(goal, aircraft) {
            return Repair::Ground(path);
        }
        self.closest(goal)
    }
}

impl GameLogic {
    pub(super) fn refresh_movement_routes(&mut self, object_ids: &[ObjectId]) {
        if self.rules.motion_rules.enhanced() {
            for &id in object_ids {
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.note_progress();
                    // Pinned where no other way out exists: brush past for a second.
                    let held = obj.motion.blocking.standstill.1;
                    if held >= 420 && held % 150 == 120 {
                        obj.motion.collision.ignore_collisions_until_frame = self.timing.frame.saturating_add(30);
                    }
                    if obj.aimless() && obj.motion.blocking.standstill.1 > Object::IMPATIENT {
                        obj.motion.blocking.standstill.1 = 0;
                        self.logistics.field_operations.fieldcraft.halt.push(id);
                    }
                }
            }
        }
        let mut repairs = RouteRepairs::default();
        for &id in object_ids {
            self.plan_route_repair(id, &mut repairs);
        }
        self.apply_route_repairs(repairs);
    }

    fn plan_route_repair(&mut self, id: ObjectId, repairs: &mut RouteRepairs) {
        let Some(unit) = self.objects.get(&id) else {
            return;
        };
        if unit.is_disabled()
            || unit.host_skip_dead_locomotor()
            || !self.uses_march_controller(id, unit)
        {
            return;
        }
        let Some(request) = repairs.request_for(self, unit) else {
            return;
        };
        let human = unit
            .owner_player_id
            .and_then(|pid| self.get_player(pid))
            .is_none_or(|player| player.is_human);
        let (goal, result) = {
            let terrain = read_or_recover(self.services.world_services.terrain());
            let ground = PathfindingGround::for_terrain(
                terrain.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            let mut search = RouteSearch {
                unit,
                human,
                ground,
                finder: &mut self.pathfinding_system,
                objects: self
                    .objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory),
            };
            let goal = match request {
                RouteRequest::Escape { first, second } => {
                    if let Some(path) = search.escape(first, second) {
                        repairs.replacements.push((id, path));
                    }
                    return;
                }
                RouteRequest::Destination(goal) => goal,
            };
            search.finder.set_ignore_obstacle(unit.motion.blocking.ignored_obstacle_id);
            let result = search.repair(goal);
            search.finder.set_ignore_obstacle(None);
            (goal, result)
        };
        // Drop the terrain read before endpoint resolution. Both direct
        // paths and precise goals can take a new observation.
        repairs.record(self, unit, goal, result);
    }

    fn apply_route_repairs(&mut self, repairs: RouteRepairs) {
        for id in repairs.yield_stuck {
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.set_can_path_through_units(true);
            }
        }
        for id in repairs.quick_misses {
            if let Some(unit) = self.objects.get_mut(&id) {
                clear_failed_path(unit, self.timing.frame);
            }
        }
        for id in repairs.failed {
            if let Some(unit) = self.objects.get_mut(&id) {
                clear_failed_path(unit, self.timing.frame);
                unit.motion.blocking.retry_path = true;
                unit.set_status_moving(false);
            }
        }
        for (id, path) in repairs.replacements {
            self.install_repaired_path(id, path);
        }
        // Installing a path clears retry_path. Restore retry intentions
        // only once all routes have been installed and allies notified.
        for id in repairs.closest {
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.motion.blocking.retry_path = true;
            }
        }
        for (id, retry) in repairs.quick_retries {
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.motion.blocking.retry_path = retry;
            }
        }
        for id in repairs.concessions {
            self.concede_route(id);
        }
    }

    fn install_repaired_path(&mut self, id: ObjectId, mut path: PathRoute) {
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        if path.len() >= 3 {
            self.plan_departure(id, &mut path, obj.ground_surfaces());
        }
        if path.len() < 2 {
            return;
        }
        if let Some(dest) = obj.motion.navigation.requested_destination
            && let Some(layer) = self.precise_endpoint_layer(obj, dest)
        {
            let last = path.nodes().len() - 1;
            path.set_node_position(last, dest);
            path.set_node_layer(last, Some(layer));
        }
        let Some(obj) = self.objects.get_mut(&id) else {
            return;
        };
        let lead = path[1];
        obj.follow_replacement_route(path, lead, self.timing.frame);
        obj.motion.blocking.retry_path = false;
        if PathfindingGrid::is_doing_ground_movement_full(obj) {
            if obj.motion.navigation.is_final_goal
                && let Some(last) = obj.movement.path.last().copied()
            {
                self.register_path_goal(id, last);
            }
            self.scoot_allies_off_mover_path(id);
        }
    }

    // AIUpdate.cpp:1731-1748. A failed patch gives up its lane for
    // one second, unless another unit has since asked it to move away.
    fn concede_route(&mut self, id: ObjectId) {
        let Some(obj) = self.objects.get_mut(&id) else {
            return;
        };
        if obj.movement.path.is_empty() || obj.motion.movement_yield.move_away_frames > 0 {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        let (_, center) =
            PathfindingGrid::radius_and_center(obj.display.selection_radius, grid.grid_size());
        let goal_pos = {
            let terrain = read_or_recover(self.services.world_services.terrain());
            let ground = PathfindingGround::for_terrain(
                terrain.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                grid,
            );
            grid.snap_position(obj.get_position(), center, &ground)
        };
        obj.movement.clear_path();
        obj.movement.target_position = None;
        obj.motion.navigation.waiting_for_path = true;
        obj.motion.navigation.is_attack_path = false;
        obj.motion.navigation.final_position = FinalPosition::new(goal_pos, false);
        obj.set_locomotor_goal_none();
        obj.motion.navigation.queue_for_path_frame = self.timing.frame.wrapping_add(generals_sim::time::LOGIC_HZ);
        obj.motion.blocking.num_frames_blocked = 0;
        obj.motion.navigation.path_timestamp = self.timing.frame;
        obj.motion.blocking.is_blocked = false;
        obj.motion.blocking.is_blocked_and_stuck = false;
        obj.motion.blocking.retry_path = false;
        obj.set_status_moving(false);
    }
}

impl RouteRepairs {
    fn request_for(&mut self, world: &GameLogic, unit: &Object) -> Option<RouteRequest> {
        if unit.motion.navigation.is_safe_path {
            let threat = unit.motion.navigation.requested_victim_id?;
            let position = |id| world.objects.get(&id).map(|o| o.get_position());
            let first = position(threat)
                .or(unit.motion.movement_yield.move_away_destination)
                .unwrap_or_else(|| unit.get_position());
            let second = unit.motion.navigation.safe_path_repulsor2.and_then(position).unwrap_or(first);
            return Some(RouteRequest::Escape { first, second });
        }
        if unit.motion.movement_yield.move_away_frames > 0 {
            if unit.motion.blocking.is_blocked_and_stuck {
                self.yield_stuck.push(unit.id);
            }
            return None;
        }
        if unit.motion.navigation.queue_for_path_frame != 0 || unit.motion.navigation.waiting_for_path {
            return None;
        }
        let path = &unit.movement.path;
        let goal = if path.is_empty() && unit.status.moving {
            unit.motion.navigation.requested_destination
        } else if path.len() >= 2
            && (unit.motion.blocking.is_blocked_and_stuck || unit.motion.blocking.num_frames_blocked > 60 || unit.wants_another_way())
        {
            unit.motion.navigation.requested_destination.or_else(|| path.last().copied())
        } else {
            None
        };
        goal.map(RouteRequest::Destination)
    }

    fn record(&mut self, world: &GameLogic, unit: &Object, goal: Vec3, result: Repair) {
        let id = unit.id;
        let path = match result {
            Repair::Keep => return,
            Repair::Direct { airborne } => {
                if airborne {
                    self.quick_retries.push((id, unit.motion.blocking.retry_path));
                }
                let points =
                    PathfindingSystem::leftover_compute_quick_path_nodes(unit.get_position(), goal);
                world.route_for_points(points)
            }
            Repair::Flight(Some(path)) => {
                self.quick_retries.push((id, unit.motion.blocking.retry_path));
                path
            }
            Repair::Flight(None) => {
                self.quick_misses.push(id);
                return;
            }
            Repair::Ground(mut path) => {
                world.refine_ground_goal(id, &mut path, goal, unit.ground_surfaces());
                path
            }
            Repair::Patched(path) => path,
            Repair::Closest(Some(path)) => {
                self.closest.push(id);
                path
            }
            Repair::Closest(None) => {
                self.failed.push(id);
                return;
            }
            Repair::Concede => {
                self.concessions.push(id);
                return;
            }
        };
        self.replacements.push((id, path));
    }
}

fn clear_failed_path(obj: &mut Object, frame: u32) {
    obj.movement.clear_path();
    obj.movement.target_position = None;
    obj.motion.navigation.waiting_for_path = false;
    obj.motion.navigation.is_attack_path = false;
    obj.set_locomotor_goal_none();
    obj.motion.blocking.num_frames_blocked = 0;
    obj.motion.blocking.is_blocked_and_stuck = false;
    obj.motion.navigation.path_timestamp = frame;
}

#[cfg(test)]
mod tests;
