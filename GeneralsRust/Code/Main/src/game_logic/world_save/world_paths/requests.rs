//! Route/layer resolution, bridge indestructibility, and single-unit path request admission.
use super::*;

impl GameLogic {
    pub(in crate::game_logic) fn route_for_points(
        &self,
        points: Vec<Vec3>,
    ) -> crate::game_logic::pathfinding::PathRoute {
        let ground_owner = self.services.world_services.terrain();
        let ground = read_or_recover(ground_owner);
        let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        crate::game_logic::pathfinding::PathRoute::from_points_with_layer(points, |point| {
            self.pathfinding_system
                .grid
                .layer_for_destination(point, &source) as u8
        })
    }

    /// Resolve coordinate-only nodes installed by an object operation using
    /// this receiving world's terrain. Existing searched layers are untouched.
    pub(in crate::game_logic) fn resolve_installed_path_layers(&mut self, id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        if !unit
            .movement
            .path
            .nodes()
            .iter()
            .any(|node| node.layer.is_none())
        {
            return;
        }
        let ground_owner = self.services.world_services.terrain();
        let ground = read_or_recover(ground_owner);
        let grid = &self.pathfinding_system.grid;
        let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            grid,
        );
        for index in 0..unit.movement.path.nodes().len() {
            let node = &unit.movement.path.nodes()[index];
            if node.layer.is_none() {
                let layer = grid.layer_for_destination(node.position, &source) as u8;
                unit.movement.path.set_node_layer(index, Some(layer));
            }
        }
    }

    pub(in super::super::super) fn path_layer_for_point(&self, point: Vec3) -> u8 {
        let ground_owner = self.services.world_services.terrain();
        let ground = read_or_recover(ground_owner);
        let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system
            .grid
            .layer_for_destination(point, &source) as u8
    }
    /// C++ ActiveBody::setIndestructible + TerrainLogic.cpp:181 tower inherit.
    pub fn set_object_indestructible(&mut self, id: ObjectId, indestructible: bool) {
        let is_bridge = if let Some(obj) = self.objects.get_mut(&id) {
            obj.set_indestructible(indestructible);
            obj.is_kind_of(crate::game_logic::KindOf::Bridge)
                || generals_sim::bridge_behavior::is_bridge_span_template(&obj.identity.template_name)
        } else {
            return;
        };
        if is_bridge {
            self.mirror_indestructible_to_bridge_towers(id, indestructible);
        }
    }

    /// C++ ActiveBody.cpp:1355-1380 KINDOF_BRIDGE mirrors to tower bodies.
    pub fn mirror_indestructible_to_bridge_towers(
        &mut self,
        bridge_id: ObjectId,
        indestructible: bool,
    ) {
        let tower_ids = self
            .economy.infrastructure.bridge_behavior
            .span(bridge_id)
            .map(|span| span.tower_ids.map(|id| id.0))
            .unwrap_or([0; 4]);
        for tid in tower_ids {
            if tid == 0 {
                continue;
            }
            if let Some(tower) = self.objects.get_mut(&ObjectId(tid)) {
                tower.set_indestructible(indestructible);
            }
        }
    }

    /// C++ AIFollowWaypointPathExact residual — use waypoints as-is (no A* smoothing).
    pub fn assign_unit_path_exact(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> bool {
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            if unit.is_deployed() {
                unit.set_deployed(
                    false,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
        }
        let can_move = match self.objects.lookup(&unit_id) {
            Some(unit) => unit.is_alive() && unit.can_move(),
            None => return false,
        };
        if !can_move {
            return false;
        }
        let mut full_path: Vec<Vec3> = Vec::with_capacity(waypoints.len() + 1);
        for wp in waypoints {
            if !wp.x.is_finite() || !wp.z.is_finite() {
                continue;
            }
            if let Some(last) = full_path.last() {
                let dx = last.x - wp.x;
                let dz = last.z - wp.z;
                if dx * dx + dz * dz < 0.01 {
                    continue;
                }
            }
            full_path.push(*wp);
        }
        if let Some(last) = full_path.last() {
            let dx = last.x - destination.x;
            let dz = last.z - destination.z;
            if dx * dx + dz * dz >= 0.01 {
                full_path.push(destination);
            }
        } else {
            full_path.push(destination);
        }
        if full_path.is_empty() {
            return false;
        }
        let last_node = full_path.last().copied();
        let route = self.route_for_points(full_path);
        let (started, entered_move) = if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.navigation.waiting_for_path = false;
            unit.motion.navigation.queue_for_path_frame = 0;
            unit.movement.path = route;
            unit.movement.path_cursor = unit.movement.path.cursor_start();
            unit.movement.target_position = unit.movement.path.first().copied();
            unit.motion.navigation.is_exact_path = true;
            unit.motion.navigation.is_attack_path = false;
            unit.set_locomotor_goal_position_on_path();
            unit.motion.blocking.num_frames_blocked = 0;
            unit.motion.blocking.is_blocked_and_stuck = false;
            unit.motion.navigation.path_timestamp = self.timing.frame;
            unit.motion.navigation.path_extra_distance = unit.waypoint_link_extra_distance();
            unit.start_move_at_frame(self.timing.frame);
            let entered_move = !matches!(unit.ai_state(), AIState::Moving | AIState::Panic);
            if entered_move {
                unit.set_ai_state(
                    AIState::Moving,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            (true, entered_move)
        } else {
            (false, false)
        };
        {}
        if started {
            let stamp = self
                .objects
                .lookup(&unit_id)
                .is_some_and(|unit| unit.motion.navigation.is_final_goal);
            if stamp {
                if let Some(last) = last_node {
                    self.register_path_goal(unit_id, last);
                }
            }
            self.start_move_sound(unit_id);
        }
        started
    }

    pub fn assign_unit_path(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> bool {
        let ignore = self
            .objects
            .lookup(&unit_id)
            .and_then(|unit| unit.motion.blocking.ignored_obstacle_id);
        self.assign_unit_path_ignoring(unit_id, destination, waypoints, ignore)
    }

    /// A fresh ground order can interrupt an ordinary move. Keep internal
    /// retries, work states and authored waypoint sequences on their own paths.
    pub(in crate::game_logic) fn assign_player_move_path(
        &mut self,
        id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> bool {
        // Whoever was just stepping aside for somebody has better things to do.
        if self.rules.motion_rules.enhanced() && let Some(unit) = self.objects.get_mut(&id) && unit.motion.movement_yield.is_moving_away() {
            unit.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events));
            unit.motion.movement_yield.finish_move_away();
        }
        let Some(unit) = self.objects.lookup(&id) else { return false };
        let redirect = waypoints.is_empty()
            && self.scenario.map_load.map_loaded
            && matches!(unit.ai_state(), AIState::Moving)
            && unit.motion.navigation.requested_destination.is_some()
            && !unit.motion.navigation.is_attack_path && !unit.motion.navigation.is_approach_path && !unit.motion.navigation.is_safe_path
            && !unit.motion.blocking.is_blocked_and_stuck
            && !unit.movement.path.is_empty()
            && unit.movement.target_position.is_some()
            && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit);
        let kind = if redirect { PathRequestKind::PlayerRedirect } else { PathRequestKind::Move };
        self.assign_unit_path_ignoring_kind(id, destination, waypoints, unit.motion.blocking.ignored_obstacle_id, kind)
    }

    /// C++ `ignoreObstacle(goalObject)` then `aiMoveToPosition` (DozerAIUpdate.cpp:210-211).
    pub fn assign_unit_path_ignoring(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
        ignore_obstacle: Option<ObjectId>,
    ) -> bool {
        self.assign_unit_path_ignoring_kind(
            unit_id,
            destination,
            waypoints,
            ignore_obstacle,
            PathRequestKind::Move,
        )
    }

    pub(in crate::game_logic) fn assign_unit_approach_path(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
    ) -> bool {
        let ignore = self
            .objects
            .lookup(&unit_id)
            .and_then(|unit| unit.motion.blocking.ignored_obstacle_id);
        self.assign_unit_path_ignoring_kind(
            unit_id,
            destination,
            &[],
            ignore,
            PathRequestKind::Approach,
        )
    }

    pub(super) fn assign_unit_path_ignoring_kind(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
        ignore_obstacle: Option<ObjectId>,
        kind: PathRequestKind,
    ) -> bool {
        // C++ AIUpdateInterface::ignoreObstacle stores the ID on the unit.
        // Its deferred doPathfind reads that live field, not a temporary
        // Pathfinder flag restored before the queue is processed.
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.blocking.ignored_obstacle_id = ignore_obstacle;
        }
        let goal_object = self
            .objects
            .lookup(&unit_id)
            .and_then(Object::movement_goal_object);
        self.pathfinding_system.set_ignore_obstacle(ignore_obstacle);
        let ok = self.assign_unit_path_inner(unit_id, destination, waypoints, false, kind);
        // Clearing solver path bookkeeping is not a new AI parent command.
        // Keep the selected identity through queued search/repath admission.
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_movement_goal_object(goal_object);
        }
        self.pathfinding_system.set_ignore_obstacle(None);
        ok
    }

    #[cfg(test)]
    pub fn force_map_loaded_for_path_test(&mut self, loaded: bool) {
        self.scenario.map_load.map_loaded = loaded;
    }

    fn assign_unit_path_inner(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
        compute_now: bool,
        kind: PathRequestKind,
    ) -> bool {
        if kind == PathRequestKind::Move && self.try_install_flying_quick_path(unit_id, destination)
        {
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.motion.blocking.retry_path = false;
            }
            self.settle_try_one_more_repath(unit_id);
            return true;
        }
        // C++ DeployStyle: move order packs unit before pathing residual.
        // TurretsMustCenterBeforePacking stays ALIGNING (still DEPLOYED) until
        // the turret is natural; only UNDEPLOY clears OBJECT_STATUS_DEPLOYED.
        let mut started_undeploy = false;
        let mut block_path = false;
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            if unit.squad.deploy_style.is_some() {
                if !unit
                    .squad.deploy_style
                    .as_ref()
                    .is_some_and(|ds| ds.is_ready_to_move())
                {
                    let has_turret =
                        unit.turrets.turret_ai.turret_enabled || unit.turrets.turret_ai.turret_turn_rate_rad > 0.0;
                    let turret_natural = crate::game_logic::host_deploy_style::host_turret_is_in_natural_position(
                        unit.status.under_construction,
                        unit.turrets.turret_ai.turret_angle_deg,
                        unit.turrets.turret_ai.turret_pitch_deg,
                        unit.turrets.turret_ai.turret_natural_angle_deg,
                        unit.turrets.turret_ai.turret_natural_pitch_deg,
                    );
                    let outcome = unit.squad.deploy_style.as_mut().map(|ds| {
                        let started = ds.begin_undeploy_with_weapon_turret(
                            self.timing.frame,
                            has_turret,
                            turret_natural,
                        );
                        (started, ds.is_aligning_turrets())
                    });
                    if let Some((started, now_aligning)) = outcome {
                        if started && now_aligning {
                            unit.turrets.turret_ai.turret_substate =
                                crate::game_logic::object::TurretSubState::Recenter;
                            unit.turrets.turret_ai.turret_idle_recentering = true;
                            unit.turrets.turret_ai.turret_target_id = None;
                            unit.turrets.turret_runtime.target_pos = None;
                            unit.turrets.turret_runtime.victim_team = None;
                            unit.turrets.turret_ai.turret_holding = false;
                        } else if started && !now_aligning {
                            started_undeploy = true;
                            unit.set_deployed(
                                false,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                        } else if !now_aligning
                            && !unit
                                .squad.deploy_style
                                .as_ref()
                                .is_some_and(|d| d.is_ready_to_move())
                        {
                            unit.set_deployed(
                                false,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                        }
                    }
                    // Already Undeploying: begin_undeploy returns false and
                    // does not touch ready_frame. stop_moving only keeps the
                    // empty-path locomotor off while the pack is still running.
                    unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    block_path = true;
                }
            } else if unit.is_deployed() {
                unit.set_deployed(
                    false,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            unit.clear_pending_waypoint_labels();
        }
        if started_undeploy {
            self.behavior.behavior_modules.deploy_style_reg.record_undeploy();
            self.queue_resolved_per_unit_sound(
                unit_id,
                crate::game_logic::host_deploy_style::DEPLOY_STYLE_UNDEPLOY_AUDIO,
                true,
                false,
                None,
                150,
            );
        }
        if block_path {
            self.behavior.behavior_modules.deploy_style_reg.record_blocked_move();
            // Path blocked until pack completes; re-issue move after ReadyToMove.
            return false;
        }

        let delayed = if waypoints.is_empty() {
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.motion.navigation.pending_quick_path_goal = false;
                if kind == PathRequestKind::Approach {
                    !unit.begin_request_approach_path(destination, self.timing.frame)
                } else {
                    let keep_final = unit.motion.navigation.is_final_goal;
                    // AIUpdate.cpp throttles rapid automatic repaths for a second.
                    // A new player destination supersedes that retry immediately.
                    let redirected = kind == PathRequestKind::PlayerRedirect
                        && unit.motion.navigation.requested_destination != Some(destination);
                    let delayed = !unit.begin_request_move_path(destination, self.timing.frame) && !redirected;
                    unit.motion.navigation.is_final_goal = keep_final;
                    delayed
                }
            } else {
                return false;
            }
        } else {
            false
        };
        self.resolve_installed_path_layers(unit_id);
        if delayed {
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.motion.blocking.is_blocked = false;
                unit.motion.blocking.num_frames_blocked = 0;
                unit.motion.blocking.is_blocked_and_stuck = false;
                unit.motion.blocking.try_one_more_repath = true;
                unit.set_status_moving(true);
                unit.start_move_at_frame(self.timing.frame);
            }
            self.note_successful_move_path(unit_id);
            self.start_move_sound(unit_id);
            return true;
        }
        let quick_installed = self.objects.lookup(&unit_id).is_some_and(|unit| {
            // Only the empty-waypoint request above can install a quick path.
            // An explicit route may replace another order in this same frame;
            // its predecessor's timestamp does not validate the new route.
            kind == PathRequestKind::Move
                && waypoints.is_empty()
                && unit.motion.navigation.path_timestamp == self.timing.frame
                && !unit.motion.navigation.waiting_for_path
                && !unit.movement.path.is_empty()
        });
        if quick_installed {
            self.note_successful_move_path(unit_id);
            self.settle_try_one_more_repath(unit_id);
            self.start_move_sound(unit_id);
            return true;
        }
        let (start, can_move, quick_aircraft, surfaces, is_crusher) =
            match self.objects.lookup(&unit_id) {
                Some(unit) => {
                    let surfaces = unit.motion.locomotor.locomotor_surfaces;
                    let quick = (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                        && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit);
                    (
                        unit.get_position(),
                        unit.can_move(),
                        quick
                            && (unit.is_kind_of(crate::game_logic::KindOf::Aircraft)
                                || unit.identity.object_type == crate::game_logic::ObjectType::Aircraft)
                            && !unit.is_kind_of(crate::game_logic::KindOf::Projectile),
                        surfaces,
                        unit.motion.collision.crusher_level > 0,
                    )
                }
                None => return false,
            };
        if !can_move {
            return false;
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.blocking.try_one_more_repath = true;
            unit.motion.navigation.requested_destination = Some(destination);
            unit.set_status_moving(true);
        }

        let defer = self.scenario.map_load.map_loaded && !compute_now;
        if defer {
            let queued = self
                .pathfinding_system
                .queue_path(super::super::pathfinding::PendingHostPath {
                    unit_id,
                    start,
                    destination,
                    waypoints: waypoints.to_vec(),
                    follow_path_appends: Vec::new(),
                    aircraft: quick_aircraft,
                    surfaces,
                    is_crusher,
                    ignore_obstacle: self.pathfinding_system.ignore_obstacle(),
                    adjust_destinations: self
                        .objects
                        .lookup(&unit_id)
                        .is_some_and(|unit| unit.adjust_destinations()),
                });
            if !queued {
                return false;
            }
            let frame = self.timing.frame;
            let mut entered_move = false;
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.motion.navigation.waiting_for_path = true;
                unit.motion.navigation.pending_quick_path_goal = false;
                // Keep steering along the last solved segment until the new
                // route arrives. Never accelerate directly at an untested click.
                let velocity = unit.movement.velocity;
                let delta = destination - unit.get_position();
                let rolling = kind == PathRequestKind::PlayerRedirect
                    && velocity.x * delta.x + velocity.z * delta.z > 0.;
                if kind == PathRequestKind::PlayerRedirect {
                    unit.motion.navigation.queue_for_path_frame = 0;
                }
                if !rolling {
                    unit.movement.target_position = None;
                    unit.set_physical_velocity(glam::Vec3::ZERO);
                }
                unit.start_move_at_frame(frame);
                entered_move = !matches!(
                    unit.ai_state(),
                    AIState::Constructing
                        | AIState::Gathering
                        | AIState::ReturningResources
                        | AIState::Attacking
                        | AIState::AttackMoving
                        | AIState::Capturing
                        | AIState::Repairing
                        | AIState::SpecialAbility
                        | AIState::GuardingObject
                        | AIState::GuardingArea
                        | AIState::Entering
                        | AIState::SeekingRepair
                        | AIState::SeekingHealing
                        | AIState::Docking
                        | AIState::Docked
                        | AIState::Moving
                        | AIState::Panic
                );
                if entered_move {
                    unit.set_ai_state(
                        AIState::Moving,
                        frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
                unit.set_status_moving(true);
            }
            self.feedback.movement_events.record(
                frame,
                unit_id,
                Some([destination.x, destination.y, destination.z]),
            );
            {}
            self.start_move_sound(unit_id);
            return true;
        }

        if kind == PathRequestKind::Approach {
            let Some(request) = self.initialized_path_request(unit_id) else {
                return false;
            };
            return match self.resolve_initialized_path_request(request) {
                Ok(true) => {
                    self.note_successful_move_path(unit_id);
                    self.start_move_sound(unit_id);
                    true
                }
                Ok(false) => false,
                Err(error) => {
                    log::error!("approach path failed for {unit_id:?}: {error}");
                    false
                }
            };
        }

        let Some((full_path, ground_search)) = self.compute_assigned_unit_path(
            unit_id,
            start,
            destination,
            waypoints,
            quick_aircraft,
            surfaces,
            is_crusher,
            None,
        ) else {
            if Self::route_is_already_there(start, destination, waypoints) {
                self.clear_compute_path_blocked(unit_id);
                return false;
            }
            if self.try_closest_path_when_none(unit_id, start, destination, surfaces, is_crusher) {
                self.note_successful_move_path(unit_id);
                self.start_move_sound(unit_id);
                self.settle_try_one_more_repath(unit_id);
                return true;
            }
            let closest_ran = self
                .objects
                .lookup(&unit_id)
                .is_some_and(|unit| unit.movement.path.is_empty());
            self.note_compute_path_failed(unit_id);
            if closest_ran {
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    unit.motion.blocking.retry_path = true;
                }
            }
            return false;
        };
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.blocking.retry_path = false;
        }
        let ok =
            self.apply_computed_unit_path(unit_id, start, destination, full_path, ground_search);
        if ok {
            self.note_successful_move_path(unit_id);
            self.start_move_sound(unit_id);
            self.settle_try_one_more_repath(unit_id);
        }
        ok
    }

    #[cfg(test)]
    pub fn assign_unit_path_for_test(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> bool {
        self.assign_unit_path_inner(unit_id, destination, waypoints, true, PathRequestKind::Move)
    }
}
