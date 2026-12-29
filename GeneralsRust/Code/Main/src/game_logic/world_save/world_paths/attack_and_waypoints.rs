//! Destination adjustment, attack paths, terrain/view LOS checks, approach states, and waypoint appending.
use super::*;

impl GameLogic {
    /// Pathfind to goal then set AI state. Falls back to set_destination if A* fails.
    /// C++ Pathfinder::isAttackViewBlockedByObstacle residual for host combat.
    /// Units with AttackNeedsLineOfSight cannot fire through static obstacles.
    /// Aircraft / non-LOS kinds always clear. Fail-closed: not full weapon terrain LOS.
    /// C++ `Pathfinder::adjustToPossibleDestination` for a live unit.
    pub fn adjust_to_possible_destination(&self, unit_id: ObjectId, dest: &mut Vec3) -> bool {
        let Some(obj) = self.objects.lookup(&unit_id) else {
            return false;
        };
        ({
            let ground_owner = self.services.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.adjust_to_possible_destination_for(
                obj,
                self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory),
                dest,
                &ground_source,
            )
        })
    }

    /// Path toward a firing position with LOS (C++ findAttackPath residual).
    /// Falls back to path-to-target if no in-range LOS cell is found.
    pub fn assign_unit_attack_path(
        &mut self,
        unit_id: ObjectId,
        target_id: Option<ObjectId>,
        target_pos: Vec3,
    ) -> bool {
        self.assign_unit_attack_path_fallback(unit_id, target_id, target_pos, true)
    }

    pub(crate) fn assign_unit_attack_path_fallback(
        &mut self,
        unit_id: ObjectId,
        target_id: Option<ObjectId>,
        target_pos: Vec3,
        compute_fallback: bool,
    ) -> bool {
        // C++ computeAttackPath (AIUpdate.cpp:1803–1809) cannot search
        // without a current weapon. doPathfind then computes ordinary fallback.
        if !compute_fallback
            && self.objects.lookup(&unit_id).is_none_or(|unit| {
                unit.armament.selected_slot()
                    .and_then(|slot| unit.armament.slot(slot))
                    .is_none()
            })
        {
            return false;
        }
        let (from, range, can_move, contact, is_crusher) = match self.objects.lookup(&unit_id) {
            Some(u) => {
                let slot = u.armament.selected_slot();
                let weapon = slot.and_then(|s| u.armament.slot(s));
                let range = weapon
                    .map(|w| {
                        u.attack_range_with_solo_set(w.range, &self.rules.combat_rules.solo_weapon_bonus_set)
                    })
                    .unwrap_or(50.0);
                let raw_range = weapon.map(|w| w.range).unwrap_or(0.0);
                // C++ Weapon.cpp:531 isContactWeapon: authored range only.
                let contact = generals_sim::weapon::is_contact_weapon(raw_range);
                (
                    u.get_position(),
                    range,
                    u.can_move() && u.is_alive(),
                    contact,
                    u.motion.collision.crusher_level > 0,
                )
            }
            None => return false,
        };
        if !can_move {
            return false;
        }
        // Contact residual: path onto the target cell (C++ approach = victim pos).
        // Non-contact: path to in-range firing cell via find_attack_firing_position.
        // Callers should pass approach-adjusted goal for non-contact when known.
        let path_range = if contact { range.max(1.0) } else { range };
        let _ = contact;
        // C++ AIAttackApproachTargetState: contact weapons ignoreObstacle(victim)
        // before requestAttackPath, so the search runs into the target.
        if contact {
            if let Some(tid) = target_id {
                self.pathfinding_system.set_ignore_obstacle(Some(tid));
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    unit.motion.blocking.ignored_obstacle_id = Some(tid);
                }
            }
        } else {
            // A leftover contact ignore would open that object for this scan.
            self.pathfinding_system.set_ignore_obstacle(None);
        }
        let owner = self
            .objects
            .lookup(&unit_id)
            .and_then(|unit| unit.owner_player_id);
        let surfaces = self
            .objects
            .lookup(&unit_id)
            .map(|unit| unit.motion.locomotor.locomotor_surfaces)
            .unwrap_or(0);
        let is_human = owner
            .and_then(|pid| self.get_player(pid))
            .map(|player| player.is_human)
            .unwrap_or(true);
        self.use_path_width_of(unit_id, is_crusher);
        let path = if contact {
            ({
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system.find_closest_path(
                    from,
                    target_pos,
                    surfaces,
                    is_crusher,
                    is_human,
                    0.2,
                    &ground_source,
                    self.objects
                        .read()
                        .with_players(&self.roster.players)
                        .with_team_factory(&self.team_factory),
                    unit_id,
                )
            })
        } else {
            ({
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system.find_attack_firing_position_for_target(
                    from,
                    target_pos,
                    target_id,
                    path_range,
                    self.objects
                        .read()
                        .with_players(&self.roster.players)
                        .with_team_factory(&self.team_factory),
                    is_crusher,
                    Some(unit_id),
                    &ground_source,
                )
            })
        };
        if contact {
            self.pathfinding_system.set_ignore_obstacle(None);
        }
        if let Some(mut full_path) = path {
            if full_path.len() >= 2 {
                if contact {
                    let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
                    let three = (cell * 3.0) * (cell * 3.0);
                    let jam = full_path.last().is_some_and(|last| {
                        let dx = last.x - target_pos.x;
                        let dz = last.z - target_pos.z;
                        dx * dx + dz * dz < three
                    });
                    if jam {
                        if let Some(index) = full_path.nodes().len().checked_sub(1) {
                            full_path.set_node_position(index, target_pos);
                            full_path
                                .set_node_layer(index, Some(self.path_layer_for_point(target_pos)));
                        }
                    }
                    let too_short = full_path.last().is_some_and(|last| {
                        let dx = last.x - from.x;
                        let dz = last.z - from.z;
                        dx * dx + dz * dz < cell * cell
                    });
                    if too_short {
                        if let Some(unit) = self.objects.get_mut(&unit_id) {
                            unit.movement.path.clear();
                            unit.movement.target_position = None;
                            unit.movement.path_cursor = unit.movement.path.cursor_start();
                            unit.set_status_moving(false);
                        }
                        return false;
                    }
                }
                let last_node = full_path.last().copied();
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    unit.movement.path = full_path;
                    // AIUpdate.cpp:1985 timestamps a computed attack path.
                    unit.motion.navigation.path_timestamp = self.timing.frame;
                    unit.motion.blocking.num_frames_blocked = 0;
                    unit.motion.blocking.is_blocked_and_stuck = false;

                    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);

                    unit.movement.target_position = Some(unit.movement.path[1]);
                    if contact {
                        unit.motion.navigation.is_attack_path = true;
                        unit.motion.navigation.path_extra_distance =
                            10.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
                    } else {
                        unit.motion.navigation.is_attack_path = false;
                        // Ranged AIAttackApproachTargetState installs its path
                        // without entering AIFollowPathState. C++ keeps the
                        // attack-approach value (0) until a follow-path state
                        // takes over and computes a waypoint-link offset.
                        unit.motion.navigation.path_extra_distance = 0.0;
                    }
                    unit.set_status_moving(true);
                    if !matches!(unit.ai_state(), AIState::AttackMoving | AIState::Patrolling) {
                        unit.set_ai_state(
                            AIState::Attacking,
                            self.timing.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                        if !unit.movement.path.is_empty() {
                            unit.set_status_moving(true);
                        }
                    }
                    unit.set_status_attacking(true);
                    {
                        if let Some(tid) = target_id {
                            unit.targeting.target = Some(tid);
                        }
                    }
                    self.feedback.movement_events.record(
                        self.timing.frame,
                        unit_id,
                        Some([target_pos.x, target_pos.y, target_pos.z]),
                    );
                }
                {}
                if let Some(last) = last_node {
                    self.register_path_goal(unit_id, last);
                }
                return true;
            }
        }
        if !compute_fallback {
            return false;
        }
        let mut dest = target_pos;
        if !contact {
            self.adjust_to_possible_destination(unit_id, &mut dest);
        }
        if let Some(tid) = target_id {
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.motion.blocking.ignored_obstacle_id = Some(tid);
            }
        }
        if self.assign_unit_path_ignoring(unit_id, dest, &[], target_id) {
            {}
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                if contact {
                    unit.motion.navigation.is_attack_path = true;
                    unit.motion.navigation.path_extra_distance =
                        10.0 * crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
                }
                if !matches!(unit.ai_state(), AIState::AttackMoving | AIState::Patrolling) {
                    unit.set_ai_state(
                        AIState::Attacking,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    if !unit.movement.path.is_empty() {
                        unit.set_status_moving(true);
                    }
                }
                unit.set_status_attacking(true);
                {
                    if let Some(tid) = target_id {
                        unit.targeting.target = Some(tid);
                    }
                }
            }
            {}
            return true;
        }
        false
    }

    #[cfg(test)]
    pub fn assign_unit_attack_path_for_test(
        &mut self,
        unit_id: ObjectId,
        target_id: Option<ObjectId>,
        target_pos: Vec3,
    ) -> bool {
        self.assign_unit_attack_path(unit_id, target_id, target_pos)
    }

    /// C++ TerrainLogic/PartitionManager isClearLineOfSightTerrain.
    /// Samples ground height along the XZ segment; blocked when terrain rises above
    /// the eye-line + clearance. Uses `terrain_height_at` / pathfinding height cache.
    /// Fail-closed: returns true (clear) when no height data is available.
    pub fn is_clear_line_of_sight_terrain(&self, from: Vec3, to: Vec3) -> bool {
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let dist_xz = (dx * dx + dz * dz).sqrt();
        if dist_xz <= 0.001 {
            return true;
        }
        // Eye height: geometry top ~ selection_radius*0.5 fallback + 5.
        // Callers should pass elevated from/to; default add small eye fudge here.
        let from_y = from.y;
        let to_y = to.y;
        let step_len = 10.0_f32;
        let steps = (dist_xz / step_len).ceil().clamp(2.0, 512.0) as u32;
        const CLEARANCE: f32 = 5.0;
        let mut any_sample = false;
        for i in 1..steps {
            let tfrac = i as f32 / steps as f32;
            let x = from.x + dx * tfrac;
            let z = from.z + dz * tfrac;
            let expected_y = from_y + (to_y - from_y) * tfrac;
            let Some(ground) = self.terrain_height_at(Vec3::new(x, 0.0, z)) else {
                continue;
            };
            any_sample = true;
            if ground > expected_y + CLEARANCE {
                return false;
            }
        }
        // No height data along segment → fail-open clear (flat/synthetic maps).
        let _ = any_sample;
        true
    }

    pub fn attack_view_blocked(
        &self,
        attacker_id: ObjectId,
        target_id: Option<ObjectId>,
        target_pos: Vec3,
    ) -> bool {
        let Some(attacker) = self.objects.lookup(&attacker_id) else {
            return false;
        };
        // Use the same authored sight rules as the firing-cell search. Otherwise
        // indirect units keep rejecting the very position the pathfinder chose.
        let victim = target_id.and_then(|id| self.objects.lookup(&id));
        let ground_owner = self.services.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        self.pathfinding_system.is_attack_view_blocked_for(
            attacker.get_position(),
            target_pos,
            Some(attacker),
            victim,
            &ground_source,
        )
    }

    pub(crate) fn path_approach_with_state(
        &mut self,
        object_id: ObjectId,
        goal: Vec3,
        state: AIState,
    ) -> bool {
        self.path_approach_with_state_ignoring(object_id, goal, state, None)
    }

    pub(crate) fn path_approach_with_state_ignoring(
        &mut self,
        object_id: ObjectId,
        goal: Vec3,
        state: AIState,
        ignore_obstacle: Option<ObjectId>,
    ) -> bool {
        self.path_with_state_ignoring(object_id, goal, state, ignore_obstacle, false)
    }

    /// C++ `AIUpdateInterface::requestApproachPath` behavior for a dock's
    /// computed approach point. The generic path helper above is also used for
    /// rallies, attacks, and other destinations that must remain ordinary
    /// paths, so only the explicit dock request opts into approach mode.
    pub(crate) fn dock_approach_with_state(
        &mut self,
        object_id: ObjectId,
        goal: Vec3,
        state: AIState,
    ) -> bool {
        // The dock asks on every tick. A new request would restart the wait for
        // the route of the last one, and the collector would never set off.
        let on_his_way = self.objects.lookup(&object_id).is_some_and(|unit| {
            unit.ai_state() == state
                && (unit.motion.navigation.waiting_for_path || unit.movement.path_cursor.current().is_some())
                && unit.motion.navigation.requested_destination.is_some_and(|to| {
                    (to.x - goal.x).hypot(to.z - goal.z) < crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL
                })
        });
        if on_his_way {
            return true;
        }
        self.path_with_state_ignoring(object_id, goal, state, None, true)
    }

    fn path_with_state_ignoring(
        &mut self,
        object_id: ObjectId,
        goal: Vec3,
        state: AIState,
        ignore_obstacle: Option<ObjectId>,
        approach_path: bool,
    ) -> bool {
        let state = self.mood_adjusted_move_state(object_id, state);

        let ordinal = state.to_ordinal();
        let attack_moving = matches!(state, AIState::AttackMoving);
        let already = self
            .objects
            .lookup(&object_id)
            .is_some_and(|obj| obj.ai_state() == state);
        let mut assigned = false;
        if self.assign_unit_path_ignoring(object_id, goal, &[], ignore_obstacle) {
            if approach_path {
                if let Some(obj) = self.objects.get_mut(&object_id) {
                    // C++ AIUpdateInterface::requestApproachPath selects the
                    // queued findClosestPath(..., 0.2) branch, not a normal
                    // final-goal path. `begin_request_move_path` resets these
                    // fields for requestPath, so write them after enqueueing.
                    obj.motion.navigation.is_final_goal = true;
                    obj.motion.navigation.is_approach_path = true;
                    obj.motion.navigation.is_attack_path = false;
                    obj.motion.navigation.is_safe_path = false;
                    obj.motion.navigation.requested_victim_id = None;
                }
            }
            let already = self
                .objects
                .lookup(&object_id)
                .is_some_and(|obj| obj.ai_state() == state);
            {}
            if let Some(obj) = self.objects.get_mut(&object_id) {
                if !already {
                    obj.set_ai_state(
                        state.clone(),
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
                if !obj.movement.path.is_empty() {
                    obj.set_status_moving(true);
                }
                if let Some(id) = ignore_obstacle {
                    obj.motion.blocking.ignored_obstacle_id = Some(id);
                }
            }
            assigned = true;
        } else if let Some(obj) = self.objects.get_mut(&object_id) {
            if !already {
                obj.set_ai_state(
                    state,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            if obj.is_alive() && !obj.can_move() {
                obj.motion.navigation.pending_move = Some(goal);
                obj.movement.target_position = None;
                obj.movement.clear_path();
            }
        }
        if attack_moving {
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.motion.navigation.requested_destination = Some(goal);
            }
        }
        assigned
    }

    #[cfg(test)]
    pub fn path_approach_with_state_for_test(
        &mut self,
        object_id: ObjectId,
        goal: Vec3,
        state: AIState,
    ) {
        self.path_approach_with_state(object_id, goal, state);
    }

    pub fn append_unit_waypoint(&mut self, unit_id: ObjectId, waypoint: Vec3) -> bool {
        self.append_unit_waypoint_impl(unit_id, waypoint, false)
    }

    pub(super) fn append_unit_waypoint_impl(
        &mut self,
        unit_id: ObjectId,
        waypoint: Vec3,
        handoff: bool,
    ) -> bool {
        if !waypoint.is_finite() {
            return false;
        }
        let (unit_pos, mut current_path, current_target, can_move, waiting_for_path) =
            match self.objects.lookup(&unit_id) {
                Some(unit) => (
                    unit.get_position(),
                    unit.movement.path.clone(),
                    unit.movement.target_position,
                    unit.can_move(),
                    unit.motion.navigation.waiting_for_path,
                ),
                None => return false,
            };
        if !can_move {
            return false;
        }

        if waiting_for_path
            && self
                .pathfinding_system
                .append_to_pending_follow_path(unit_id, waypoint)
        {
            let unit = self.objects.get_mut(&unit_id).expect("checked above");
            Self::prepare_appended_waypoint(
                unit,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            if !matches!(unit.ai_state(), AIState::Moving | AIState::Panic) {
                unit.set_ai_state(
                    AIState::Moving,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            unit.set_status_moving(true);
            self.feedback.movement_events.record(
                self.timing.frame,
                unit_id,
                Some([waypoint.x, waypoint.y, waypoint.z]),
            );
            return true;
        }

        let had_no_path = current_path.is_empty();
        if had_no_path {
            if let Some(target) = current_target {
                // Preserve an in-flight move even if its route has not been installed.
                current_path = self.route_for_points(vec![unit_pos, target]);
            }
        }
        let last_goal = current_path.last().copied().unwrap_or(unit_pos);

        let segment = ({
            let ground_owner = self.services.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.find_path_ex(
                last_goal,
                waypoint,
                self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory),
                false,
                Some(unit_id),
                &ground_source,
            )
        });

        let mut appended = current_path;
        // Appending makes the previous destination an intermediate stop.
        // An exact cell-center click may still carry A*'s optimizable flag.
        if self.rules.motion_rules.enhanced() && !appended.is_empty() {
            appended.set_node_can_optimize(appended.nodes().len() - 1, false);
        }
        match segment {
            Some(mut segment_path) => {
                if !segment_path.is_empty() {
                    segment_path.set_node_position(0, last_goal);
                }
                // C++ Path::appendGoal: the queued waypoint is the real final
                // node. A* ends at the goal cell center; retain the requested
                // position as the terminal node.
                if segment_path
                    .last()
                    .is_none_or(|last| last.distance(waypoint) >= 0.01)
                {
                    segment_path.append_route(self.route_for_points(vec![waypoint]));
                }
                appended.append_route(segment_path);
            }
            None => {
                log::debug!(
                    "No path found for unit {:?} from {:?} to {:?}; falling back to direct segment",
                    unit_id,
                    last_goal,
                    waypoint
                );
                if appended.is_empty() {
                    appended.append_route(self.route_for_points(vec![last_goal]));
                }
                appended.append_route(self.route_for_points(vec![waypoint]));
            }
        }

        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        if !handoff {
            Self::prepare_appended_waypoint(
                unit,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        unit.movement.path = appended;
        if self.rules.motion_rules.enhanced() {
            // Both name the last stop, or he plans anew and skips the others.
            unit.motion.navigation.requested_destination = Some(waypoint);
            unit.motion.navigation.path_goal_position = Some(waypoint);
        }
        if had_no_path {
            unit.movement.path_cursor = unit
                .movement
                .path
                .cursor_at_ordinal(usize::from(unit.movement.path.len() > 1));
        } else if unit.movement.path_cursor.current().is_none() {
            unit.movement.path_cursor.advance(&unit.movement.path);
        }
        let last_node = unit.movement.path.last().copied();
        unit.refresh_follow_path_extra_distance();
        // Appending a goal must not replace the path segment already being
        // traversed. An idle unit starts toward its new goal instead.
        if unit.movement.target_position.is_none() {
            unit.movement.target_position = unit
                .movement
                .path_cursor
                .current()
                .and_then(|index| unit.movement.path.node(index))
                .map(|node| node.position)
                .or(Some(waypoint));
        }
        if !handoff {
            self.feedback.movement_events.record(
                self.timing.frame,
                unit_id,
                Some([waypoint.x, waypoint.y, waypoint.z]),
            );
        }
        let entered_move = !matches!(unit.ai_state(), AIState::Moving | AIState::Panic);
        if entered_move {
            unit.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        {}
        unit.set_status_moving(true);
        let _ = unit;
        if let Some(last) = last_node {
            self.register_path_goal(unit_id, last);
        }
        true
    }

    fn prepare_appended_waypoint(
        unit: &mut Object,
        frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        // privateFollowPath clears the old Attack/Guard state before entering FollowPath.
        unit.set_guard_position(None, frame, audio);
        unit.set_guard_target(None, frame, audio);
        unit.end_guard_retaliate(audio);
        unit.set_hunting(false);
        unit.stop_attack(audio);
        unit.motion.navigation.is_attack_path = false;
        unit.motion.navigation.is_exact_path = false;
    }

    #[cfg(test)]
    pub fn append_unit_waypoint_for_test(&mut self, unit_id: ObjectId, waypoint: Vec3) -> bool {
        self.append_unit_waypoint(unit_id, waypoint)
    }
}
