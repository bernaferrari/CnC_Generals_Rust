//! Object-owned path request admission and execution.
//! C++ AIUpdateInterface::requestAttackPath, doPathfind and deferred requeue.
use super::*;

impl GameLogic {
    /// C++ AIUpdateInterface::doPathfind (378–452): consume an existing
    /// request, never initialize a new move while resolving attack fallback.
    pub(in crate::game_logic) fn resolve_initialized_path_request(
        &mut self,
        mut req: crate::game_logic::pathfinding::PendingHostPath,
    ) -> generals_sim::GameLogicResult<bool> {
        let (
            start,
            can_move,
            is_aircraft,
            surfaces,
            is_crusher,
            safe,
            mut approach,
            attack,
            victim,
        ) = match self.objects.get(&req.unit_id) {
            Some(unit) if unit.is_alive() && unit.motion.navigation.waiting_for_path => (
                unit.get_position(),
                unit.can_move(),
                (unit.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                    && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
                    && (unit.is_kind_of(crate::game_logic::KindOf::Aircraft)
                        || unit.identity.object_type == crate::game_logic::ObjectType::Aircraft)
                    && !unit.is_kind_of(crate::game_logic::KindOf::Projectile),
                unit.motion.locomotor.locomotor_surfaces,
                unit.motion.collision.crusher_level > 0,
                unit.motion.navigation.is_safe_path,
                unit.motion.navigation.is_approach_path,
                unit.motion.navigation.is_attack_path,
                unit.motion.navigation.requested_victim_id,
            ),
            _ => return Ok(false),
        };
        if let Some(unit) = self.objects.get_mut(&req.unit_id) {
            req.destination = unit.motion.navigation.requested_destination.unwrap_or(req.destination);
            unit.motion.navigation.waiting_for_path = false;
            if approach && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
            {
                unit.motion.navigation.is_approach_path = false;
                approach = false;
            }
        }
        if !can_move {
            return Ok(false);
        }
        // C++ queueForPath stores the object id; doPathfind reads the
        // current ignored obstacle from this same world's object.
        let ignore = self
            .objects
            .get(&req.unit_id)
            .map(|unit| unit.motion.blocking.ignored_obstacle_id)
            .unwrap_or(req.ignore_obstacle);
        self.pathfinding_system.set_ignore_obstacle(ignore);
        if safe {
            if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                unit.movement.path.clear();
                unit.movement.path_cursor = unit.movement.path.cursor_start();
                unit.motion.navigation.is_attack_path = false;
                unit.set_locomotor_goal_none();
                unit.motion.navigation.waiting_for_path = false;
            }
            let (p1, p2, radius, is_human) = {
                let unit = self.objects.get(&req.unit_id);
                let r1 = unit.and_then(|u| u.motion.navigation.requested_victim_id);
                let r2 = unit.and_then(|u| u.motion.navigation.safe_path_repulsor2);
                let vision = unit.map(|u| u.sensors.vision.vision_range).unwrap_or(0.0);
                let repulsed = self.pathfind_ai_rules().repulsed_distance;
                let radius = vision + repulsed;
                let missing = glam::Vec3::new(-1000.0, -1000.0, 0.0);
                let is_human = unit
                    .and_then(|u| u.owner_player_id)
                    .and_then(|pid| self.get_player(pid))
                    .map(|player| player.is_human)
                    .unwrap_or(true);
                let p1 = r1
                    .and_then(|i| self.objects.get(&i).map(|o| o.get_position()))
                    .unwrap_or(missing);
                let p2 = r2
                    .and_then(|i| self.objects.get(&i).map(|o| o.get_position()))
                    .unwrap_or(p1);
                (p1, p2, radius, is_human)
            };
            if let Some(path) = ({
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = crate::read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system.find_safe_path_from(
                    start,
                    p1,
                    p2,
                    radius,
                    surfaces,
                    is_crusher,
                    is_human,
                    &ground_source,
                    self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
                    req.unit_id,
                )
            }) {
                let _ =
                    self.apply_computed_unit_path(req.unit_id, start, req.destination, path, false);
            }
            self.pathfinding_system.set_ignore_obstacle(None);
            return Ok(self
                .objects
                .get(&req.unit_id)
                .is_some_and(|unit| !unit.movement.path.is_empty()));
        }
        if approach {
            if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                unit.movement.path.clear();
                unit.movement.path_cursor = unit.movement.path.cursor_start();
                unit.motion.navigation.is_attack_path = false;
                unit.set_locomotor_goal_none();
                unit.motion.navigation.waiting_for_path = false;
            }
            let is_human = self
                .objects
                .get(&req.unit_id)
                .and_then(|unit| unit.owner_player_id)
                .and_then(|pid| self.get_player(pid))
                .map(|player| player.is_human)
                .unwrap_or(true);
            self.use_path_width_of(req.unit_id, is_crusher);
            if let Some(path) = ({
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = crate::read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system.find_closest_path(
                    start,
                    req.destination,
                    surfaces,
                    is_crusher,
                    is_human,
                    0.2,
                    &ground_source,
                    self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
                    req.unit_id,
                )
            }) {
                let last = path.last().copied();
                // The nearest spot may be the foot of the cliff the dock stands
                // on. If a road leads up, take the road.
                let falls_short = self.rules.motion_rules.enhanced()
                    && last.is_none_or(|end| {
                        let ground = |at| self.terrain_height_at(at).unwrap_or(0.);
                        (end.x - req.destination.x).hypot(end.z - req.destination.z) > 60.
                            || (ground(end) - ground(req.destination)).abs() > 15.
                    });
                // The dock names a point at the height of whoever asks.
                let dock = req.destination.with_y(self.terrain_ground_height_at(req.destination).unwrap_or(req.destination.y));
                let beside = falls_short.then(|| self.ground_beside(start, dock, surfaces)).flatten();
                let path = beside.and_then(|goal| self.compute_assigned_unit_path(
                    req.unit_id, start, goal, &[], false, surfaces, is_crusher, Some(true),
                )).map_or(path, |(road, _)| road);
                let last = path.last().copied().or(last);
                let _ =
                    self.apply_computed_unit_path(req.unit_id, start, req.destination, path, false);
                if let Some(last) = last {
                    if self.objects.get(&req.unit_id).is_some_and(|unit| {
                        crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
                    }) {
                        self.register_path_goal(req.unit_id, last);
                    }
                }
            }
            self.pathfinding_system.set_ignore_obstacle(None);
            return Ok(self
                .objects
                .get(&req.unit_id)
                .is_some_and(|unit| !unit.movement.path.is_empty()));
        }
        let mut goal = self
            .objects
            .get(&req.unit_id)
            .and_then(|unit| unit.motion.navigation.requested_destination)
            .unwrap_or(req.destination);
        if attack {
            let live_victim = victim.filter(|id| self.objects.contains_key(id));
            let search_position = live_victim
                .and_then(|id| self.objects.get(&id).map(|victim| victim.get_position()))
                .unwrap_or(goal);
            if self.assign_unit_attack_path_fallback(
                req.unit_id,
                live_victim,
                search_position,
                false,
            ) {
                if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                    // computeAttackPath may clear this flag while installing.
                    // C++ doPathfind restores it only on attack-search success.
                    unit.motion.navigation.is_attack_path = true;
                }
                self.pathfinding_system.set_ignore_obstacle(None);
                return Ok(true);
            }
            if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                unit.motion.navigation.is_attack_path = false;
            }
            if let Some((vid, position)) =
                victim.and_then(|vid| self.objects.get(&vid).map(|v| (vid, v.get_position())))
            {
                goal = position;
                self.adjust_to_possible_destination(req.unit_id, &mut goal);
                if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                    unit.motion.blocking.ignored_obstacle_id = Some(vid);
                    unit.motion.navigation.requested_destination = Some(goal);
                }
                self.pathfinding_system.set_ignore_obstacle(Some(vid));
            }
        }
        if self.try_install_flying_quick_path(req.unit_id, goal) {
            if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                unit.motion.blocking.retry_path = false;
            }
            self.settle_try_one_more_repath(req.unit_id);
            self.pathfinding_system.set_ignore_obstacle(None);
            return Ok(self
                .objects
                .get(&req.unit_id)
                .is_some_and(|unit| !unit.movement.path.is_empty()));
        }
        match self.compute_assigned_unit_path(
            req.unit_id,
            start,
            goal,
            &req.waypoints,
            is_aircraft,
            surfaces,
            is_crusher,
            Some(req.adjust_destinations),
        ) {
            Some((path, ground_search)) => {
                if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                    unit.motion.blocking.retry_path = false;
                }
                let installed =
                    self.apply_computed_unit_path(req.unit_id, start, goal, path, ground_search);
                if installed {
                    if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                        unit.motion.blocking.num_frames_blocked = 0;
                        unit.motion.blocking.is_blocked_and_stuck = false;
                    }
                    self.on_waited_path_arrived(req.unit_id);
                } else {
                    self.on_waited_path_failed(req.unit_id)?;
                }
            }
            None => {
                if Self::route_is_already_there(start, goal, &req.waypoints) {
                    self.clear_compute_path_blocked(req.unit_id);
                    self.on_waited_path_failed(req.unit_id)?;
                } else if self.try_closest_path_when_none(
                    req.unit_id,
                    start,
                    goal,
                    surfaces,
                    is_crusher,
                ) {
                    if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                        unit.motion.blocking.num_frames_blocked = 0;
                        unit.motion.blocking.is_blocked_and_stuck = false;
                    }
                    self.on_waited_path_arrived(req.unit_id);
                } else {
                    let closest_ran = self
                        .objects
                        .get(&req.unit_id)
                        .is_some_and(|unit| unit.movement.path.is_empty());
                    self.note_compute_path_failed(req.unit_id);
                    if closest_ran {
                        if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                            unit.motion.blocking.retry_path = true;
                        }
                    }
                    if self
                        .objects
                        .get(&req.unit_id)
                        .is_some_and(|unit| unit.motion.navigation.queue_for_path_frame > 0)
                    {
                        if let Some(unit) = self.objects.get_mut(&req.unit_id) {
                            unit.motion.navigation.waiting_for_path = true;
                        }
                    } else {
                        self.on_waited_path_failed(req.unit_id)?;
                    }
                }
            }
        }
        self.pathfinding_system.set_ignore_obstacle(None);
        Ok(self
            .objects
            .get(&req.unit_id)
            .is_some_and(|unit| !unit.movement.path.is_empty()))
    }

    /// C++ AIUpdate when `now >= m_queueForPathFrame`: queueForPath and clear the timer.
    pub(in crate::game_logic) fn requeue_expired_path_request(&mut self, id: ObjectId) {
        if let Some(request) = self.initialized_path_request(id) {
            self.pathfinding_system.queue_path_retry(request);
        }
    }

    /// Queue only the object-owned request metadata; no order/state/audio effects.
    pub(in crate::game_logic) fn queue_initialized_path_request(&mut self, id: ObjectId) -> bool {
        let Some(req) = self.initialized_path_request(id) else {
            return false;
        };
        self.pathfinding_system.queue_path(req)
    }

    pub(in crate::game_logic) fn initialized_path_request(
        &self,
        id: ObjectId,
    ) -> Option<crate::game_logic::pathfinding::PendingHostPath> {
        let Some(unit) = self.objects.get(&id) else {
            return None;
        };
        // C++ initializes this coordinate to zero and queues IDs even if a
        // later order has cleared the waiting flag.
        let dest = unit.motion.navigation.requested_destination.unwrap_or(glam::Vec3::ZERO);
        let surfaces = unit.motion.locomotor.locomotor_surfaces;
        let quick = (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
            && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit);
        let aircraft = quick
            && (unit.is_kind_of(crate::game_logic::KindOf::Aircraft)
                || unit.identity.object_type == crate::game_logic::ObjectType::Aircraft)
            && !unit.is_kind_of(crate::game_logic::KindOf::Projectile);
        let req = crate::game_logic::pathfinding::PendingHostPath {
            unit_id: id,
            start: unit.get_position(),
            destination: dest,
            waypoints: Vec::new(),
            follow_path_appends: Vec::new(),
            aircraft,
            surfaces,
            is_crusher: unit.motion.collision.crusher_level > 0,
            ignore_obstacle: unit.motion.blocking.ignored_obstacle_id,
            adjust_destinations: unit.adjust_destinations(),
        };
        Some(req)
    }
}

#[cfg(test)]
#[path = "attack_path_request_tests.rs"]
mod tests;
