//! Native host `AI_PANIC` waypoint-path state.
use super::*;

use crate::read_or_recover;

/// Preserve getNextWaypoint's GameLogicRandomValue call even for zero links,
/// using the receiving simulation's random stream explicitly.
fn panic_waypoint_link_index(
    random: &game_engine::common::random_value::SessionRandom,
    link_count: usize,
) -> i32 {
    random.next_int(0, link_count as i32 - 1)
}

fn panic_waypoint_extra_distance(
    waypoints: &generals_sim::terrain::WaypointGraph<game_engine::common::ascii_string::AsciiString>,
    start_id: u32,
) -> f32 {
    let mut extra = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL / 10.0;
    let mut current_id = start_id;
    for _ in 0..5 {
        let Some(current) = waypoints.by_id(current_id) else {
            break;
        };
        let Some(next_id) = current.get_link(0) else {
            break;
        };
        let Some(next) = waypoints.by_id(next_id) else {
            break;
        };
        let a = current.get_location();
        let b = next.get_location();
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        extra += (dx * dx + dy * dy).sqrt();
        current_id = next_id;
    }
    extra
}

impl GameLogic {
    /// Complete the terminal `AIInternalMoveToState` exit before this frame's
    /// locomotor pass. C++ first exits the state, then consumes
    /// `m_movementComplete` in `AIUpdate::update`: it drops the path, clears
    /// the locomotor goal and ignored obstacle, and reconciles the pathfinder
    /// goal through the ordinary final-position snap.
    fn finish_host_panic_movement(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if !self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, effects)? {
            return Ok(());
        }
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.set_locomotor_goal_none();
        }

        // This is the same pathfinder goal reconciliation used by other
        // completed movement. Run it after the state exit while the stored
        // pathfind goal cell is still available.
        self.apply_arrival_goal_snap(id, None);

        if let Some(unit) = self.objects.get_mut(&id) {
            unit.movement.clear_path();
            unit.movement.target_position = None;
            unit.motion.navigation.waiting_for_path = false;
            unit.motion.navigation.queue_for_path_frame = 0;
            unit.motion.blocking.ignored_obstacle_id = None;
            unit.motion.navigation.is_attack_path = false;
            unit.set_status_moving(false);
            unit.set_locomotor_goal_none();
        }
        Ok(())
    }

    /// Resolve the entry waypoint and the C++ AIFollowWaypointPath lookahead
    /// distance before mutating the unit. Terrain waypoint coordinates use
    /// XY; host Object coordinates use XZ.
    pub(crate) fn host_panic_waypoint_from(
        &self,
        path_label: &str,
        from: glam::Vec3,
    ) -> Option<(u32, glam::Vec3, bool, f32)> {
        let from_terrain = glam::Vec3::new(from.x, from.z, from.y);
        let terrain_owner_handle = self.services.world_services.terrain();
        let terrain = read_or_recover(terrain_owner_handle);
        let start = terrain.waypoints().closest_on_path(&from_terrain, path_label)?;
        let waypoint_id = start.get_id();
        let mut current_id = waypoint_id;
        let mut extra = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL / 10.0;
        let mut has_links = false;
        for _ in 0..5 {
            let current = terrain.waypoints().by_id(current_id)?;
            if current.get_num_links() == 0 {
                break;
            }
            has_links = true;
            let next_id = current.get_link(0)?;
            let next = terrain.waypoints().by_id(next_id)?;
            let a = current.get_location();
            let b = next.get_location();
            let dx = b.x - a.x;
            let dy = b.y - a.y;
            extra += (dx * dx + dy * dy).sqrt();
            current_id = next_id;
        }
        let location = *start.get_location();
        drop(terrain);
        let goal = glam::Vec3::new(location.x, location.z, location.y);
        Some((waypoint_id, goal, has_links, extra))
    }

    /// C++ `ScriptActions::doTeamPanic` → `AIUpdateInterface::aiPanic`.
    pub(crate) fn host_start_panic(
        &mut self,
        id: ObjectId,
        waypoint_id: u32,
        goal: glam::Vec3,
        has_links: bool,
        extra_distance: f32,
    ) {
        // ScriptActions::doTeamPanic issues the order even when
        // chooseLocomotorSet(PANIC) keeps the existing locomotor.
        let _ = self.apply_unit_locomotor_set(id, "panic");
        if !self.objects.get(&id).is_some_and(|unit| {
            unit.is_alive() && !unit.is_kind_of(KindOf::Immobile) && !unit.is_disabled()
        }) {
            return;
        }
        let offset = self
            .objects
            .get(&id)
            .map(|unit| sample_wander_group_offset(unit.motion.locomotor.wander_width_factor, |lo, hi| self.timing.logic_random.next_int(lo, hi)))
            .unwrap_or(glam::Vec2::ZERO);
        let (goal, append_goal, goal_layer) = self.host_prepare_panic_goal(goal, offset);
        let actual_goal = goal;
        self.unit_command_waypoint_path_prep(id, false);
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.set_ai_state(
                AIState::Panic,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            if unit.ai_state() != AIState::Panic {
                return;
            }
            let mut panic = generals_sim::object::ai::PanicRuntime::new(waypoint_id, offset, id.0);
            panic.append_goal_position = append_goal;
            panic.goal_layer = goal_layer;
            unit.unit_ai_runtime.set_panic(Some(panic));
            unit.orders.is_panicking = true;
            unit.motion.navigation.path_extra_distance = extra_distance;
            unit.set_adjust_destinations(!append_goal && !has_links);
            if append_goal {
                unit.set_allow_invalid_position(true);
            }
        }
        let path_installed = self.assign_unit_path(id, goal, &[]);
        if let Some(unit) = self.objects.get_mut(&id) {
            // C++ computePath/requestPath queues the movement and returns
            // success even if A* later cannot produce a route. The panic
            // state remains active; InternalMoveTo failure is converted by
            // AIPanicState::update into CONTINUE.
            if !path_installed {
                unit.motion.blocking.retry_path = true;
            }
            // assign_unit_path installs the shared canonical Movement path;
            // its state transition preserves Panic as a native movement state.
            unit.motion.navigation.path_extra_distance = extra_distance;
            unit.set_adjust_destinations(!append_goal && !has_links);
            unit.motion.navigation.path_goal_position = Some(actual_goal);
            unit.motion.navigation.requested_destination = Some(actual_goal);
            if append_goal {
                unit.set_allow_invalid_position(true);
            }
        }
    }

    /// C++ AIFollowWaypointPathState::computeGoal clamps only an offset goal
    /// whose waypoint itself is on-map. A waypoint beyond the pathfind extent
    /// remains the final goal and is appended after the reachable path.
    fn host_prepare_panic_goal(
        &self,
        waypoint_goal: glam::Vec3,
        offset: glam::Vec2,
    ) -> (glam::Vec3, bool, u8) {
        let on_wall = self.pathfinding_system.is_point_on_wall(waypoint_goal);
        let mut base_goal = waypoint_goal;
        if on_wall {
            base_goal.y = self.pathfinding_system.wall_height();
        } else if let Some(height) =
            self.terrain_height_at(glam::Vec3::new(base_goal.x, 0.0, base_goal.z))
        {
            base_goal.y = height;
        }
        let mut goal = apply_wander_group_offset(base_goal, offset);
        if on_wall {
            if !self.pathfinding_system.is_point_on_wall(goal) {
                goal = base_goal;
            }
        } else if let Some(height) = self.terrain_height_at(glam::Vec3::new(goal.x, 0.0, goal.z)) {
            // C++ computes ground height after applying the group offset.
            goal.y = height;
        }
        let terrain_owner_handle = self.services.world_services.terrain();
        let extent = read_or_recover(terrain_owner_handle).get_maximum_pathfind_extent();
        let to_terrain =
            |point: glam::Vec3| glam::Vec3::new(point.x, point.z, point.y);
        if extent.is_in_region_no_z(&to_terrain(waypoint_goal))
            && !extent.is_in_region_no_z(&to_terrain(goal))
        {
            let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
            goal.x = goal.x.clamp(extent.lo.x + cell, extent.hi.x - cell);
            goal.z = goal.z.clamp(extent.lo.y + cell, extent.hi.y - cell);
        }
        let append_goal = !extent.is_in_region_no_z(&to_terrain(goal));
        (goal, append_goal, if on_wall { 15 } else { 1 })
    }

    #[cfg(test)]
    /// Update AIPanic before the host locomotor pass, matching C++
    /// AIUpdate::UPDATE before AIUpdate::doLocomotor. The path on Object is
    /// the single canonical path; this method only advances panic's waypoint
    /// continuation after the preceding locomotor pass completed it.
    pub(in super::super::super) fn tick_host_panic_states(
        &mut self,
        object_ids: &[ObjectId],
    ) -> generals_sim::GameLogicResult<()> {
        self.tick_host_panic_states_with_effects(
            object_ids,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn tick_host_panic_states_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &id in object_ids {
            let Some((mut panic, can_be_repulsed, vision)) =
                self.objects.get(&id).and_then(|unit| {
                    let panic = unit.unit_ai_runtime.panic().copied()?;
                    (unit.ai_state() == AIState::Panic
                        && unit.is_alive()
                        && !unit.status.destroyed
                        && !unit.is_disabled()
                        && !unit.is_kind_of(KindOf::Immobile))
                    .then_some((
                        panic,
                        unit.is_kind_of(KindOf::CanBeRepulsed),
                        unit.sensors.vision.vision_range,
                    ))
                })
            else {
                continue;
            };

            // C++ AIInternalMoveToState performs its blocked-path recompute
            // before AIPanicState decrements the repulsor timer. A failed
            // recompute suppresses arrival for this update, but must not skip
            // the timer check that follows it.
            let blocked_repath = self
                .objects
                .get(&id)
                .is_some_and(|unit| unit.motion.blocking.is_blocked_and_stuck || unit.motion.blocking.num_frames_blocked > 2 * 30);
            let mut blocked_repath_succeeded = None;
            if blocked_repath {
                panic.blocked_repath_timestamp = self.timing.frame;
                let destination = self
                    .objects
                    .get(&id)
                    .and_then(|unit| unit.motion.navigation.requested_destination.or(unit.motion.navigation.path_goal_position));
                blocked_repath_succeeded = Some(
                    destination
                        .is_some_and(|destination| self.assign_unit_path(id, destination, &[])),
                );
            }
            // Re-read after a possible path recompute, matching the C++
            // success test that follows computePath. A failed recompute is
            // FAILURE (which AIPanic converts to CONTINUE), not arrival.
            let finished = blocked_repath_succeeded != Some(false)
                && self
                    .objects
                    .get(&id)
                    .is_some_and(Self::host_internal_move_reached_goal);

            // AIInternalMoveTo clears the explicit locomotor goal on success
            // before AIPanicState's timer and waypoint selection.
            if finished {
                if let Some(unit) = self.objects.get_mut(&id) {
                    if super::super::movement_support::adjusts_destination_now(unit) {
                        unit.set_locomotor_goal_none();
                    }
                }
            }

            // AIPanicState::update runs the internal move update first, then
            // decrements/queries the repulsor timer, including after failure.
            let (timer, scan) = step_repulsor_timer(can_be_repulsed, panic.timer, panic.wait_frames);
            panic.timer = timer;
            if scan && wander_has_repulsor(self, id, vision) {
                let _ = self.host_wander_fail_to_repulse(id);
                continue;
            }
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.unit_ai_runtime.set_panic(Some(panic));
            }
            if panic.append_goal_position {
                let waiting = self
                    .objects
                    .get(&id)
                    .is_some_and(|unit| unit.motion.navigation.waiting_for_path);
                if waiting {
                    continue;
                }
                if self
                    .objects
                    .get(&id)
                    .is_some_and(|unit| unit.movement.path.is_empty())
                {
                    // An unavailable appended route makes the internal move
                    // fail, but AIPanic converts that result to CONTINUE.
                    // Keep the panic state and wait for its normal retry path.
                    continue;
                }
                let appended = if let Some(unit) = self.objects.get_mut(&id) {
                    if let Some(goal) = unit.motion.navigation.path_goal_position.or(unit.motion.navigation.requested_destination) {
                        if unit
                            .movement
                            .path
                            .last()
                            .is_some_and(|last| (*last - goal).length_squared() < 0.01)
                        {
                            true
                        } else {
                            unit.movement.path.push(goal);
                            if unit.movement.target_position.is_none() {
                                unit.movement.path_cursor =
                                    unit.movement.path.cursor_at_ordinal(unit.movement.path.len().saturating_sub(2));
                                unit.movement.target_position = Some(goal);
                                unit.set_status_moving(true);
                            }
                            true
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };
                self.resolve_installed_path_layers(id);
                if appended {
                    panic.append_goal_position = false;
                    if let Some(unit) = self.objects.get_mut(&id) {
                        unit.unit_ai_runtime.set_panic(Some(panic));
                    }
                    continue;
                }
            }
            if !finished {
                continue;
            }

            let next = (|| -> Option<Option<(u32, glam::Vec3, f32, bool)>> {
                let terrain_owner_handle = self.services.world_services.terrain();
                let terrain = read_or_recover(terrain_owner_handle);
                let Some(current) = terrain.waypoints().by_id(panic.current_waypoint_id) else {
                    return None;
                };
                let count = current.get_num_links();
                // C++ getNextWaypoint calls RandomValue(0, linkCount - 1)
                // even for zero links. The unsigned range wraps to zero and
                // returns -1 without consuming the stream.
                let index = panic_waypoint_link_index(&self.timing.logic_random, count) as usize;
                if count == 0 {
                    Some(None)
                } else {
                    let next_id = current.get_link(index)?;
                    let next = terrain.waypoints().by_id(next_id)?;
                    let loc = *next.get_location();
                    let pos = glam::Vec3::new(loc.x, loc.z, loc.y);
                    let extra = panic_waypoint_extra_distance(terrain.waypoints(), next_id);
                    Some(Some((next_id, pos, extra, next.get_num_links() > 0)))
                }
            })();

            let Some(next) = next else {
                continue;
            };
            let Some((next_id, goal, extra, has_links)) = next else {
                // C++ getNextWaypoint assigns prior=current before returning
                // null for the terminal waypoint.
                panic.prior_waypoint_id = Some(panic.current_waypoint_id);
                let terrain_owner_handle = self.services.world_services.terrain();
                let labels = {
                    let terrain = read_or_recover(terrain_owner_handle);
                    terrain
                        .waypoints()
                        .by_id(panic.current_waypoint_id)
                        .map(|waypoint| {
                            [
                                waypoint.get_path_label1().to_string(),
                                waypoint.get_path_label2().to_string(),
                                waypoint.get_path_label3().to_string(),
                            ]
                        })
                        .unwrap_or_default()
                };
                if let Some(unit) = self.objects.get_mut(&id) {
                    unit.stamp_pending_waypoint(panic.current_waypoint_id, labels);
                    unit.commit_completed_waypoint_labels();
                }
                self.finish_host_panic_movement(id, effects)?;
                continue;
            };

            panic.prior_waypoint_id = Some(panic.current_waypoint_id);
            panic.current_waypoint_id = next_id;
            if self
                .objects
                .get(&id)
                .is_some_and(|unit| unit.motion.locomotor.wander_width_factor > 0.0)
            {
                let width = self
                    .objects
                    .get(&id)
                    .map_or(0.0, |unit| unit.motion.locomotor.wander_width_factor);
                panic.group_offset = sample_wander_group_offset(width, |lo, hi| self.timing.logic_random.next_int(lo, hi));
            }
            let (goal, append_goal, goal_layer) =
                self.host_prepare_panic_goal(goal, panic.group_offset);
            let actual_goal = goal;
            panic.append_goal_position = append_goal;
            panic.goal_layer = goal_layer;
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.motion.navigation.path_extra_distance = extra;
                unit.set_adjust_destinations(!append_goal && !has_links);
                unit.unit_ai_runtime.set_panic(Some(panic));
                if append_goal {
                    unit.set_allow_invalid_position(true);
                }
            }
            let _ = self.assign_unit_path(id, goal, &[]);
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.set_ai_state(
                    AIState::Panic,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                unit.unit_ai_runtime.set_panic(Some(panic));
                unit.motion.navigation.path_extra_distance = extra;
                unit.set_adjust_destinations(!append_goal && !has_links);
                unit.motion.navigation.path_goal_position = Some(actual_goal);
                unit.motion.navigation.requested_destination = Some(actual_goal);
                unit.orders.is_panicking = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod panic_waypoint_random_owner_tests {
    use super::*;
    use game_engine::common::random_value::SessionRandom;

    #[test]
    fn zero_link_selection_returns_minus_one_without_advancing_owner() {
        let random = SessionRandom::default();
        random.seed_random(71);
        let before = random.seed_words();
        assert_eq!(panic_waypoint_link_index(&random, 0), -1);
        assert_eq!(random.seed_words(), before);
    }

    #[test]
    fn panic_waypoint_draws_interleave_only_on_their_own_sessions() {
        let first = SessionRandom::default();
        let peer = SessionRandom::default();
        let first_reference = SessionRandom::default();
        let peer_reference = SessionRandom::default();
        first.seed_random(71);
        first_reference.seed_random(71);
        peer.seed_random(908);
        peer_reference.seed_random(908);

        let expected_first = panic_waypoint_link_index(&first_reference, 7);
        let expected_peer = panic_waypoint_link_index(&peer_reference, 5);
        let expected_first_again = panic_waypoint_link_index(&first_reference, 9);
        assert_eq!(panic_waypoint_link_index(&first, 7), expected_first);
        assert_eq!(panic_waypoint_link_index(&peer, 5), expected_peer);
        assert_eq!(panic_waypoint_link_index(&first, 9), expected_first_again);
        assert_eq!(first.seed_words(), first_reference.seed_words());
        assert_eq!(peer.seed_words(), peer_reference.seed_words());
    }
}
