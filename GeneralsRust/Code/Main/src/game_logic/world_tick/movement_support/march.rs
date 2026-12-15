use super::*;

impl MarchGoal {
    fn reached(&self, obj: &Object, from: Vec3) -> bool {
        let distance = obj.host_locomotor_distance_to_goal(from, self.target_pos);
        if self.angle_position_goal.is_some() || !(distance < self.close_enough) {
            return false;
        }
        if obj.movement.has_next_path_node() {
            return true;
        }
        obj.movement.path.last().is_none_or(|last| {
            generals_sim::object::path_progression::evaluate_final_path_arrival(
                distance,
                self.close_enough,
                horiz(from, *last),
                self.z_motive,
            )
        })
    }
}

impl GameLogic {
    pub(super) fn march_toward_goal(
        &mut self,
        id: ObjectId,
        goal: MarchGoal,
        outcome: &mut MarchOutcome,
        travel_pass: &mut super::super::motion_sweep::TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let MarchGoal {
            target_pos,
            angle_position_goal,
            raw_goal_y,
            keep_goal_y,
            advanced_index_this_frame,
            allow_2d_motive,
            ground_y,
            deck_drop,
            climber_ahead_y,
            dt,
            pose_frame,
            ..
        } = goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let current_pos = obj.get_position();
        // XZ heading only — do not dive to Y=0 path cells. Height is
        // handleBehaviorZ (preferredHeight + surface), not path Y.
        let mut flat_target = target_pos;
        flat_target.y = current_pos.y;
        if matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
            let dx = flat_target.x - current_pos.x;
            let dz = flat_target.z - current_pos.z;
            if dx * dx + dz * dz < 1.0e-4 {
                if let Some(node) = obj.movement.current_path_position() {
                    flat_target.x = node.x;
                    flat_target.z = node.z;
                }
            }
        }
        // Keep the precise vertical goal and let the ordinary
        // hover motor translate independently of fuselage yaw.
        let departure = if angle_position_goal.is_none() {
            hover_departure(obj, current_pos, target_pos.y, self.frame)
        } else {
            None
        };
        if let Some(slide) = departure {
            flat_target = slide.goal;
        }
        let direction = (flat_target - current_pos).normalize_or_zero();

        if direction.length() > 0.0 {
            // C++ locoUpdate_moveTowardsPosition clears this first
            // (Locomotor.cpp:932). Maintain-hover is the zero-delta arm.
            obj.maintain_pos_valid = false;
            let mut desired_angle = (-direction.z).atan2(direction.x);
            // C++ AIUpdate.cpp:2145-2148. FAST_AS_POSSIBLE stays at max.
            // Climb flags live in moveTowardsPositionClimb, after the blocked return.
            let mut speed =
                angle_position_goal.map_or_else(|| obj.effective_max_speed(), |goal| goal.speed);
            if angle_position_goal.is_none() && obj.desired_speed < speed {
                speed = obj.desired_speed.max(0.0);
            }
            // C++ POSITION_EXPLICIT skips only the bump-speed cap
            // (AIUpdate.cpp:2197). It still calls locoUpdate with
            // &blocked ( :2149 ), so the scrub and pivot run.
            if angle_position_goal.is_none()
                && obj.locomotor_goal_type != LocoGoalType::PositionExplicit
            {
                let speed_decision = obj.decide_do_locomotor_blocked_speed(speed);
                // AIUpdate.cpp:2208 else. Do not clear when the cap branch ran.
                if outcome.blocked && speed_decision.clear_blocked_out_parameter {
                    outcome.blocked = false;
                }
                speed = speed_decision.speed;
            }
            let mut loco_blocked = outcome.blocked;
            if loco_blocked {
                if speed > obj.movement.velocity.length() {
                    loco_blocked = false;
                }
                let air = (obj.locomotor_surfaces & generals_sim::pathfinding::SURFACE_AIR) != 0;
                if air && obj.height_treats_as_airborne(current_pos.y - ground_y - deck_drop) {
                    loco_blocked = false;
                }
                // AIUpdate.cpp:2270 clamps whenever this frame's
                // blocked out-param is false, including the
                // desiredSpeed > velocity clear at Locomotor.cpp:1018.
                if !loco_blocked {
                    outcome.blocked = false;
                    if obj.num_frames_blocked > 1 {
                        obj.num_frames_blocked = 1;
                    }
                }
            }
            if loco_blocked {
                obj.scrub_velocity_2d(speed);
                if obj.wander_width_factor == 0.0 {
                    // C++ Locomotor.cpp:1035: blocked stays set only
                    // while the pivot yaw is not TURN_NONE. AIUpdate.cpp:2270
                    // then clamps m_blockedFrames back to 1.
                    let max_turn = obj.effective_turn_rate() * dt;
                    let _ = obj;
                    let Some((turning, _)) = self.rotate_owned_pivot_with_effects(
                        id,
                        flat_target,
                        max_turn,
                        pose_frame,
                        effects,
                    ) else {
                        return Ok(false);
                    };

                    obj = match self.objects.get_mut(&id) {
                        Some(object) => object,
                        None => return Ok(false),
                    };

                    if turning == crate::game_logic::PhysicsTurningType::TurnNone {
                        outcome.blocked = false;
                        if obj.num_frames_blocked > 1 {
                            obj.num_frames_blocked = 1;
                        }
                    }
                }

                let z_goal = angle_position_goal.map(|goal| goal.position.y);
                let _ = obj;
                if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
                    return Ok(false);
                }
                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
                // Release both the object and borrowed terrain view before original Body callbacks.
                let _ = obj;
                self.drive_owned_contact_with_effects(
                    id,
                    crate::game_logic::object::StampContact::Start(ground_y),
                    Object::step_stamp_contact_with_effects,
                    effects,
                )?;
                let Some(mut obj) = self.objects.get_mut(&id) else {
                    return Ok(false);
                };
                obj.cur_max_blocked_speed = 999_999.0;
                return Ok(false);
            }
            // C++ moveTowardsPositionClimb (Locomotor.cpp:1704-1739) only if the blocked check did not return.
            if matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
                // A blocked line-check returns the segment start,
                // whose Y is the unit. C++ dz uses goalPos.z
                // (Locomotor.cpp:1710), the path node.
                let climb_goal = obj.movement.current_path_position().unwrap_or(target_pos);
                let backwards = obj.update_climber_flags(current_pos, climb_goal, climber_ahead_y);
                if backwards {
                    desired_angle += std::f32::consts::PI;
                }
                speed *= obj.climber_slope_speed_scale(current_pos.y, climber_ahead_y);
            }

            let dist = horiz(current_pos, flat_target);
            // C++ Path::computePointOnPath distAlongPath (AIPathfind.cpp:997)
            // then locoUpdate_moveTowardsPosition raise (Locomotor.cpp:980-992).
            // doLocomotor uses flight only when !isDoingGroundMovement
            // (AIUpdate.cpp:2173-2176). Hover stays on distAlongPath.
            let airborne = !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj);
            let mut on_path_dist = if angle_position_goal.is_some() {
                99999.0
            } else if obj.host_uses_close_enough_dist_3d() {
                // Leftover unused `get_locomotor_distance_to_goal`
                // FROM_CENTER_3D to last node (AIUpdate.cpp:2448-2456).
                let dest = obj.movement.path.last().copied().unwrap_or(target_pos);
                obj.host_locomotor_distance_to_goal(current_pos, dest)
            } else if obj
                .movement
                .path_cursor
                .previous()
                .or(obj.movement.path_cursor.current())
                .is_some()
            {
                Object::route_distance(
                    &obj.movement.path,
                    obj.movement
                        .path_cursor
                        .previous()
                        .or(obj.movement.path_cursor.current()),
                    current_pos,
                    airborne,
                )
            } else {
                dist
            };
            // C++ passes onPathDistToGoal + getPathExtraDistance()
            // into locoUpdate, so the clear and the 2× raise both
            // see it (AIUpdate.cpp:2219, Locomotor.cpp:941 and :985).
            if angle_position_goal.is_none() {
                on_path_dist += obj.path_extra_distance.max(0.0);
            }
            if obj.locomotor_goal_type == LocoGoalType::PositionExplicit {
                // C++ AIUpdate.cpp:2150. Explicit goals pass 0, not the path.
                on_path_dist = departure.map_or(0., |_| dist);
            }
            // C++ reads OBJECT_STATUS_BRAKING before setStatus.
            // Far-clear and the 2× raise update the locomotor flag
            // only; the pose cheat must keep this earlier value.
            let was_braking = obj.is_braking;
            // C++ Locomotor.cpp:941-946 — far-from-goal IS_BRAKING
            // clear is unconditional (NO_SLOW_DOWN only skips the
            // appearance approach-brake, not this un-latch).
            if generals_sim::object::locomotor_motion::evaluate_far_braking_clear(
                on_path_dist,
                obj.effective_max_speed(),
                obj.braking,
            ) {
                obj.is_braking = false;
                obj.braking_factor = 1.0;
            }
            on_path_dist = obj.raise_on_path_dist_to_goal(dist, on_path_dist);
            // C++ Locomotor.cpp:1047-1049 is after the :989 2× latch.
            // Wings clear wins, including when the unit is close.
            // was_braking already sampled the pose bit.
            if matches!(obj.loco_appearance, LocomotorAppearance::Wings) {
                obj.is_braking = false;
            }
            // C++ moveTowardsPositionLegs returns without scrubbing
            // velocity. Wheels, treads, and other do not check this.
            let goal_y = raw_goal_y.unwrap_or(target_pos.y);
            if matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo)
                && obj.downhill_only_blocks_goal(current_pos.y, goal_y)
            {
                let z_goal = angle_position_goal.map(|goal| goal.position.y);
                let _ = obj;
                if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
                    return Ok(false);
                }
                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
                // Release both the object and borrowed terrain view before original Body callbacks.
                let _ = obj;
                self.drive_owned_contact_with_effects(
                    id,
                    crate::game_logic::object::StampContact::Start(ground_y),
                    Object::step_stamp_contact_with_effects,
                    effects,
                )?;
                let Some(mut obj) = self.objects.get_mut(&id) else {
                    return Ok(false);
                };
                return Ok(false);
            }
            // C++ locoUpdate_moveTowardsPosition LOCO_THRUST
            // → moveTowardsPositionThrust (Locomotor.cpp:1104-1107).
            // Live `move_towards_thrust` already ports the 3D mover
            // (hq-sw06m); production march must dispatch it (hq-zx7lx).
            if matches!(obj.loco_appearance, LocomotorAppearance::Thrust) {
                let surface_y = movement_terrain(
                    &self.world_services,
                    &self.pathfinding_system.grid,
                    self.terrain.as_ref(),
                )
                .surface_at(obj.get_position(), obj.ground_height);
                let _ = obj;
                if !self.move_owned_thrust_with_effects(
                    id,
                    target_pos,
                    on_path_dist,
                    speed,
                    pose_frame,
                    was_braking,
                    surface_y,
                    effects,
                ) {
                    return Ok(false);
                }
                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
                let z_goal = angle_position_goal.map(|goal| goal.position.y);
                let _ = obj;
                if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
                    return Ok(false);
                }
                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
                // Source AIUpdate stamps targeting here; landing/body
                // callbacks occur later in actual PhysicsBehavior.
                obj.stamp_airborne_target_from_locomotor();
                let reached_target = goal.reached(obj, current_pos);
                if reached_target {
                    if !obj.movement.has_next_path_node() {
                        obj.note_waypoint_path_arrival();
                        if obj.needs_internal_move_arrival_observation() {
                            obj.finish_locomotor_path_leg(
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                            if obj.holds_air_position_when_idle() {
                                let surface_y = movement_terrain(
                                    &self.world_services,
                                    &self.pathfinding_system.grid,
                                    self.terrain.as_ref(),
                                )
                                .surface_at(obj.get_position(), obj.ground_height);
                                let _ = obj;
                                if !self.maintain_owned_locomotor_appearance_with_effects(
                                    id, dt, pose_frame, surface_y, effects,
                                ) {
                                    return Ok(false);
                                }
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => return Ok(false),
                                };
                            }
                        } else if obj.holds_air_position_when_idle() {
                            obj.movement.clear_path();
                            obj.movement.target_position = None;
                            obj.maintain_pos_valid = false;
                            obj.can_path_through_units = false;
                            obj.ignored_obstacle_id = None;
                            obj.queue_for_path_frame = 0;
                            obj.set_precise_z_pos(false);
                            obj.set_status_moving(false);
                            if adjusts_destination_now(obj) {
                                obj.set_locomotor_goal_none();
                            }
                            let surface_y = movement_terrain(
                                &self.world_services,
                                &self.pathfinding_system.grid,
                                self.terrain.as_ref(),
                            )
                            .surface_at(obj.get_position(), obj.ground_height);
                            let _ = obj;
                            if !self.maintain_owned_locomotor_appearance_with_effects(
                                id, dt, pose_frame, surface_y, effects,
                            ) {
                                return Ok(false);
                            }
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => return Ok(false),
                            };
                        } else {
                            outcome.plant_goal = obj.movement.path.last().copied();
                            if matches!(obj.ai_state(), AIState::AttackMoving) {
                                obj.movement.clear_path();
                                obj.movement.target_position = None;
                                let crate_leg = obj
                                    .requested_victim_id
                                    .is_some_and(|id| self.host_money_crates.get(id).is_some());
                                if crate_leg {
                                    obj.requested_victim_id = None;
                                }
                                let resume = if crate_leg {
                                    obj.requested_destination
                                } else {
                                    None
                                };
                                if let Some(dest) = resume {
                                    obj.movement.target_position = Some(dest);
                                    obj.set_status_moving(true);
                                } else {
                                    obj.set_status_moving(false);
                                    if adjusts_destination_now(obj) {
                                        obj.set_locomotor_goal_none();
                                    }
                                }
                            } else {
                                outcome.finish_move(obj, &mut self.queued_audio_events);
                            }
                        }
                    } else {
                        obj.movement.path_cursor.advance(&obj.movement.path);
                        obj.refresh_follow_path_extra_distance();
                        let mut next = obj
                            .movement
                            .current_path_position()
                            .expect("next path node");
                        if !keep_goal_y {
                            next.y = obj.get_position().y;
                        }
                        obj.movement.target_position = Some(next);
                    }
                }
                return Ok(false);
            }
            // C++ Legs keeps its signed component-product speed
            // from before wander/rotation for the later force
            // (Locomotor.cpp:1612,1660). Other appearances retain
            // their existing force sampling below.
            let legs_forward_speed = (allow_2d_motive
                && matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo))
            .then(|| obj.forward_speed_2d());
            // C++ moveTowardsPositionLegs (Locomotor.cpp:1596-1633):
            // wander runs only for admitted two-leg motive movement,
            // after the blocked, airborne and downhill gates. Preserve
            // phase on skipped frames, including its direction flag.
            if allow_2d_motive
                && matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo)
                && obj.wander_width_factor != 0.0
            {
                // The original signed component-product speed is in
                // distance/frame. This host helper returns distance/sec;
                // adapt the scalar, without changing its other callers.
                let actual = obj.forward_speed_2d()
                    * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
                desired_angle += obj.tick_wander_angle_offset(actual);
            }
            let current_angle = obj.get_orientation();
            let mut delta = desired_angle - current_angle;
            while delta > std::f32::consts::PI {
                delta -= std::f32::consts::TAU;
            }
            while delta < -std::f32::consts::PI {
                delta += std::f32::consts::TAU;
            }
            // In the ambient shell, back a tracked hull into a nearby
            // rear goal instead of turning around twice to adjust its post.
            // A short lead can be an intermediate route sample. Only
            // the local drive direction changes, never the route.
            // Playable orders retain Locomotor.cpp's forward-only treads.
            let back_into_post = self.game_mode == GameMode::Shell
                && obj.loco_appearance == LocomotorAppearance::Treads
                && obj.turn_pivot_offset == 0.0
                && !obj.ultra_accurate
                && dist <= 2.0 * obj.geometry_info().major_radius
                // Start in reverse only from rest. A vehicle driving forward
                // must not switch gears just because it crosses the threshold.
                && if obj.movement.velocity.x.hypot(obj.movement.velocity.z) < 0.01 {
                    delta.abs() > 2.0 * std::f32::consts::FRAC_PI_3
                } else {
                    obj.forward_speed_2d() < 0.0
                        && delta.abs() > std::f32::consts::FRAC_PI_2
                };
            if back_into_post {
                delta -= std::f32::consts::PI.copysign(delta);
                desired_angle = current_angle + delta;
            }
            // C++ moveTowardsPositionTreads rotates the pivot FIRST
            // (Locomotor.cpp:1164): relAngle is measured from the turn
            // pivot and the tight-turn dx/dy are sampled from the
            // POST-rotation center. Legs and climbers keep center-based
            // pre-rotation facts (Locomotor.cpp:1612-1631, 1753-1767).
            // Zero TurnPivotOffset (or braking) never moves the center
            // and measures from the center, so those units keep the
            // existing facts bit-for-bit.
            let pivot_moves_center = matches!(obj.loco_appearance, LocomotorAppearance::Treads)
                && obj.turn_pivot_offset != 0.0
                && !obj.is_braking;
            let (scaled_delta, scaled_dist) = if pivot_moves_center {
                let max_turn = obj.effective_turn_rate() * dt;
                let (rel_angle, post_center) =
                    obj.plan_treads_rotate_first_facts(flat_target, max_turn);
                let dx = post_center.x - flat_target.x;
                let dz = post_center.y - flat_target.z;
                (rel_angle, (dx * dx + dz * dz).sqrt())
            } else {
                (delta, dist)
            };
            // C++ moveTowardsPositionTreads/Legs/Climb angleCoeff
            // (Locomotor.cpp:1170-1180, 1638-1646, 1760-1767).
            speed = generals_sim::object::locomotor_motion::evaluate_turn_scaled_speed(
                obj.loco_appearance,
                speed,
                scaled_delta,
                scaled_dist,
                if back_into_post {
                    -obj.forward_speed_2d()
                } else {
                    obj.forward_speed_2d()
                },
            );
            let wheeled = matches!(
                obj.loco_appearance,
                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
            );
            // Climber descent already set obj.moving_backwards
            // (update_climber_flags). Leftover dir_sign=-1: face
            // away and drive reverse toward the goal.
            let mut reverse_aim: Option<Vec3> = None;
            let mut move_backwards =
                matches!(obj.loco_appearance, LocomotorAppearance::Climber) && obj.moving_backwards;
            if wheeled {
                // C++ Locomotor.cpp:1292-1323 reverse / 3pt + turn-speed cap.
                let actual_stopped =
                    obj.movement.velocity.x.abs() < 1e-4 && obj.movement.velocity.z.abs() < 1e-4;
                let major = if (*obj.geometry_info()).authored {
                    (*obj.geometry_info()).major_radius
                } else {
                    obj.selection_radius.max(1.0)
                };
                let reverse = generals_sim::object::locomotor_motion::evaluate_wheeled_reverse(
                    generals_sim::object::locomotor_motion::WheeledReverseFacts {
                        current_angle,
                        desired_angle,
                        angle_delta: delta,
                        on_path_dist,
                        major_radius: major,
                        can_move_backward: obj.can_move_backward(),
                        actual_stopped,
                        moving_backwards: obj.moving_backwards,
                        doing_three_point_turn: obj.doing_three_point_turn,
                    },
                );
                obj.moving_backwards = reverse.moving_backwards;
                obj.doing_three_point_turn = reverse.doing_three_point_turn;
                move_backwards = reverse.move_backwards;
                desired_angle = reverse.desired_angle;
                delta = reverse.angle_delta;
                if reverse.use_reverse_aim {
                    // Speed cap uses center heading + pi
                    // (Locomotor.cpp:1277, :1309). The reflected
                    // point is only the later pivot rotate.
                    reverse_aim = Some(Vec3::new(
                        current_pos.x - (flat_target.x - current_pos.x),
                        current_pos.y,
                        current_pos.z - (flat_target.z - current_pos.z),
                    ));
                }
                // C++ Locomotor.cpp:1316-1323 SMALL_TURN cap on
                // desiredSpeed BEFORE approach-brake (:1393-1430).
                // Once IS_BRAKING latches, goalSpeed is actual-braking
                // and must not recap to turnSpeed (hq-7soel).
                let turn_speed = obj.wheeled_turn_speed_floor();
                speed = generals_sim::object::locomotor_motion::evaluate_wheeled_turn_speed_cap(
                    speed, turn_speed, delta,
                );
                // C++ Locomotor.cpp:1340-1389 — 15° half-second
                // validMovementTerrain probe. Rotate-only + zero
                // motive when the projected arc is impassable.
                let frames = game_engine::common::game_common::LOGICFRAMES_PER_SECOND as f32;
                let mut actual = obj.forward_speed_2d();
                if move_backwards {
                    actual = -actual;
                }
                let loco_pos = Vec3::new(current_pos.x, -current_pos.z, current_pos.y);
                let surfaces = if obj.locomotor_surfaces != 0 {
                    obj.locomotor_surfaces
                } else {
                    generals_sim::pathfinding::SURFACE_GROUND
                };
                let grid = &self.pathfinding_system.grid;
                if generals_sim::object::locomotor_motion::wheels_look_ahead_blocked(
                    loco_pos,
                    current_angle,
                    delta,
                    speed / frames,
                    actual / frames,
                    turn_speed / frames,
                    obj.effective_turn_rate() / frames,
                    |pos| {
                        let host = Vec3::new(pos.x, pos.z, -pos.y);
                        valid_movement_terrain_at(grid, surfaces, host, obj.pathfind_layer)
                    },
                ) {
                    // C++ rotateTowardsPosition (full maxTurnRate,
                    // no wheeled turnFactor) + applyMotiveForce(0).
                    let max_turn = obj.effective_turn_rate() * dt;
                    let _ = obj;
                    if self
                        .rotate_owned_pivot_with_effects(
                            id,
                            flat_target,
                            max_turn,
                            pose_frame,
                            effects,
                        )
                        .is_none()
                    {
                        return Ok(false);
                    }

                    obj = match self.objects.get_mut(&id) {
                        Some(object) => object,
                        None => return Ok(false),
                    };

                    let z_goal = angle_position_goal.map(|goal| goal.position.y);
                    let _ = obj;
                    if !self
                        .apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)?
                    {
                        return Ok(false);
                    }
                    obj = match self.objects.get_mut(&id) {
                        Some(object) => object,
                        None => return Ok(false),
                    };
                    // Release both the object and borrowed terrain view before original Body callbacks.
                    let _ = obj;
                    self.drive_owned_contact_with_effects(
                        id,
                        crate::game_logic::object::StampContact::Start(ground_y),
                        Object::step_stamp_contact_with_effects,
                        effects,
                    )?;
                    let Some(mut obj) = self.objects.get_mut(&id) else {
                        return Ok(false);
                    };
                    return Ok(false);
                }
            }
            // C++ moveTowardsPositionOther tests the slide against
            // desiredSpeed before calcSlowDownDist lowers goalSpeed.
            if let Some(slide) = departure {
                // Ease into cross-flight after pad clearance. Cap
                // the last few meters so short hops stay local.
                speed = (speed * slide.speed_fraction).min(dist * 1.5);
            }
            let slide_goal_speed = speed;
            // Appearance braking shares the original 2D-motive gate.
            // NoSlowDown gates new choices inside the phase, not
            // inherited braking, local clears or wheel timers.
            if allow_2d_motive {
                // C++ getForwardSpeed2D stays signed. Wheels and climber
                // negate it when MOVING_BACKWARDS (Locomotor.cpp:1326, :1771).
                let mut actual_speed = obj.forward_speed_2d();
                if move_backwards || back_into_post {
                    actual_speed = -actual_speed;
                }
                speed = obj.apply_cpp_approach_brake(on_path_dist, actual_speed, speed, self.frame);
            }
            // C++ Locomotor.cpp:2344-2361 ULTRA_ACCURATE slide-into-place.
            // Appearance 2D (rotate + motive Euler) is skipped when
            // treatAsAirborne && !AllowAirborneMotiveForce (hq-hq4t8).
            let march_from = obj.get_position();
            let mut new_position = march_from;
            // C++ Locomotor.cpp:1054, before the airborne-motive gate at :1055.
            obj.physics_turning = crate::game_logic::PhysicsTurningType::TurnNone;
            if allow_2d_motive {
                // Leftover Other/Hover (move_ground.rs:511-531):
                // threshold = per-frame goalSpeed * parse_duration_real.
                // Sim keeps the C++ ground plane in XY; Main's
                // horizontal plane is XZ, so swizzle at the boundary.
                let slide_current = Vec3::new(current_pos.x, current_pos.z, current_pos.y);
                let slide_target = Vec3::new(flat_target.x, flat_target.z, flat_target.y);
                let sliding = departure.is_some()
                    || generals_sim::object::locomotor_motion::evaluate_ultra_accurate_slide(
                        obj.loco_appearance,
                        obj.ultra_accurate,
                        obj.ultra_accurate_slide_factor(),
                        slide_goal_speed,
                        slide_current,
                        slide_target,
                    );
                // C++ Other caches its force direction before rotation
                // (Locomotor.cpp:2346), except the close slide override.
                // The close slide retains its existing scalar sampling.
                let other_force_direction = (!sliding
                    && matches!(obj.loco_appearance, LocomotorAppearance::Other))
                .then(|| {
                    let entry = obj.unit_direction_vector_2d();
                    glam::Vec3::new(entry.x, 0.0, entry.y)
                });
                // Normal Other retains signed entry speed (C++ :2337).
                // The preceding approach phase changes goal speed only.
                let other_forward_speed = other_force_direction.map(|_| obj.forward_speed_2d());
                let new_angle = if sliding {
                    current_angle
                } else {
                    // Wheels pivot around flat_target, or the reflected
                    // point on a nearby reverse (Locomotor.cpp:1447-1454).
                    // Legs and climbers keep a far point on the biased
                    // heading so wander and the climb π flip survive.
                    let rotate_goal = if wheeled {
                        reverse_aim.unwrap_or(flat_target)
                    } else {
                        glam::Vec3::new(
                            current_pos.x + desired_angle.cos() * 1000.0,
                            current_pos.y,
                            current_pos.z + (-desired_angle.sin()) * 1000.0,
                        )
                    };
                    // When a path solver alternates leads inside the hull,
                    // limit the speed of the nose to the distance available.
                    // This damps close corrections without delaying route travel.
                    let turn_dt = if self.game_mode == GameMode::Shell
                        && obj.loco_appearance == LocomotorAppearance::Treads
                        && obj.movement.has_next_path_node()
                        && obj.turn_pivot_offset == 0.
                    {
                        let reach = obj.geometry_info().major_radius.max(1.);
                        dt * (dist / reach).clamp(0.25, 1.)
                    } else {
                        dt
                    };
                    let _ = obj;
                    if self
                        .rotate_owned_towards_position_with_effects(
                            id,
                            rotate_goal,
                            turn_dt,
                            pose_frame,
                            effects,
                        )
                        .is_none()
                    {
                        return Ok(false);
                    }

                    obj = match self.objects.get_mut(&id) {
                        Some(object) => object,
                        None => return Ok(false),
                    };

                    obj.get_orientation()
                };

                let signed_speed = if move_backwards { -speed } else { speed };
                let heading = if sliding {
                    glam::Vec3::new(direction.x, 0.0, direction.z)
                } else {
                    glam::Vec3::new(new_angle.cos(), 0.0, -new_angle.sin())
                };
                // Resolve acceleration and braking along travel, keeping
                // the hull and its turret frame facing forwards.
                let heading = if back_into_post { -heading } else { heading };
                let force_direction = other_force_direction.unwrap_or(heading);
                let accel = obj.effective_acceleration();
                // Host speed is dist/sec. C++ speedDelta is dist/frame
                // and m_vel += m_accel has no extra dt, so one host
                // frame adds min(A*dt, gap) along the force direction.
                let forward = legs_forward_speed
                    .or(other_forward_speed)
                    .unwrap_or_else(|| obj.movement.velocity.dot(heading));
                let applied = generals_sim::object::locomotor_motion::evaluate_locomotor_force_step(
                    generals_sim::object::locomotor_motion::LocomotorForceFacts {
                        appearance: obj.loco_appearance,
                        signed_goal_speed: signed_speed,
                        forward_speed: forward,
                        acceleration: accel,
                        braking: obj.braking,
                        braking_factor: obj.braking_factor,
                        move_backwards,
                        dt,
                    },
                );
                if applied != 0.0 {
                    obj.movement.velocity += force_direction * applied;
                }
                obj.invalidate_velocity_magnitude();

                // Keep the rotated pose. Physics integrates once,
                // after the cheat and the projectile force-on.
                new_position = obj.get_position();
            }
            let reached_target = goal.reached(obj, current_pos);

            if !self.publish_travel_position(id, new_position, pose_frame, effects) {
                return Ok(false);
            }
            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return Ok(false),
            };
            let z_goal = angle_position_goal.map(|goal| goal.position.y);
            let _ = obj;
            if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
                return Ok(false);
            }
            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return Ok(false),
            };
            if was_braking {
                // C++ :981 dx/dy/dz are not recomputed. :1096 reads
                // the post-handleBehaviorZ position and adds that
                // same entry delta (Locomotor.cpp:1102-1135).
                let posed = obj.get_position();
                let entry_target = posed + (target_pos - current_pos);
                let cheated = obj.braking_cheat_step(posed, entry_target, dt);
                let _ = obj;
                let cheated = self.sweep_locomotor_step(id, cheated, true, travel_pass);
                if !self.publish_travel_position(id, cheated, pose_frame, effects) {
                    return Ok(false);
                }
                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
                if obj.is_kind_of(KindOf::Projectile)
                    || obj.object_type == crate::game_logic::ObjectType::Projectile
                {
                    obj.is_braking = true;
                }
            }
            // Steering needs traction, inertia does not. The contact
            // pass owns Y and deliberately skips XZ for path followers.
            let rolling = obj.rolling_chassis();
            if allow_2d_motive || rolling {
                // C++ PhysicsUpdate.cpp:649 after setStatus. One step.
                let posed = obj.get_position();
                // Existing horizontal marching remains here;
                // vertical velocity is integrated only by the
                // actual Physics contact owner below.
                let mut stepped = posed;
                if !obj.is_braking || !allow_2d_motive {
                    obj.horizontal_stepped_frame = Some(pose_frame);
                    let v = obj.movement.velocity;
                    let travel = Vec3::new(v.x * dt, 0., v.z * dt);
                    stepped += travel;
                    if obj.pathfind_layer == PathfindLayerEnum::Ground as u8
                        && !obj.allow_invalid_position
                        && pose_frame >= obj.ignore_collisions_until_frame
                        && matches!(
                            obj.loco_appearance,
                            LocomotorAppearance::LegsTwo
                                | LocomotorAppearance::Motorcycle
                                | LocomotorAppearance::WheelsFour
                                | LocomotorAppearance::Treads
                        )
                        && let Some((stop, along)) = self.pathfinding_system.grid.ground_contact(
                            obj,
                            posed,
                            stepped,
                            !allow_2d_motive,
                        )
                    {
                        stepped = stop;
                        obj.movement.velocity.x = along.x;
                        obj.movement.velocity.z = along.z;
                        obj.is_blocked = true;
                        obj.invalidate_velocity_magnitude();
                    } else if rolling
                        && obj.pathfind_layer == PathfindLayerEnum::Ground as u8
                        && (posed.y - ground_y).abs() < 0.05
                        && v.y <= 0.0
                        && travel.length_squared() > 0.01
                    {
                        let rear = posed - travel;
                        let height = |p: Vec3| {
                            movement_terrain(
                                &self.world_services,
                                &self.pathfinding_system.grid,
                                self.terrain.as_ref(),
                            )
                            .terrain_height_if_present(p.x, p.z)
                        };
                        if let (Some(back), Some(front)) = (height(rear), height(stepped)) {
                            let lift = crest_velocity(
                                back,
                                ground_y,
                                front,
                                travel.length(),
                                obj.jump_gravity(),
                            );
                            if lift > 0.0 {
                                obj.movement.velocity.y = lift;
                                obj.invalidate_velocity_magnitude();
                            }
                        }
                    }
                }
                let _ = obj;
                stepped = self.sweep_locomotor_step(id, stepped, false, travel_pass);
                if !self.publish_travel_position(id, stepped, pose_frame, effects) {
                    return Ok(false);
                }
                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(false),
                };
            }
            if matches!(obj.loco_appearance, LocomotorAppearance::Hover) {
                // C++ moveTowardsPositionHover checks water after the
                // 2D step (Locomotor.cpp:1869), not the pre-move cell.
                let p = obj.get_position();
                let terrain = self
                    .world_services
                    .terrain()
                    .read()
                    .unwrap_or_else(|e| e.into_inner());
                let height_map = terrain.height_map();
                let under = match terrain.regions().water_column_at(p.x, p.z, height_map) {
                    Some(column) => column.submerged_height().is_some(),
                    None => {
                        !height_map.has_height_map()
                            && self
                                .terrain
                                .as_ref()
                                .is_some_and(|t| t.is_underwater_at_world(p))
                    }
                };
                obj.apply_hover_over_water(under);
            }
            if reached_target {
                // Only stop when there is no further path waypoint.
                // Mid-path "reached" is handled by index advance above.
                if !obj.movement.has_next_path_node() {
                    obj.note_waypoint_path_arrival();
                    if obj.needs_internal_move_arrival_observation() {
                        outcome.plant_goal = obj.movement.path.last().copied();
                        obj.finish_locomotor_path_leg(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                        if obj.holds_air_position_when_idle() {
                            let surface_y = movement_terrain(
                                &self.world_services,
                                &self.pathfinding_system.grid,
                                self.terrain.as_ref(),
                            )
                            .surface_at(obj.get_position(), obj.ground_height);
                            let _ = obj;
                            if !self.maintain_owned_locomotor_appearance_with_effects(
                                id, dt, pose_frame, surface_y, effects,
                            ) {
                                return Ok(false);
                            }
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => return Ok(false),
                            };
                        }
                    } else if obj.holds_air_position_when_idle() {
                        obj.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                        // C++ AIUpdate.cpp:1018-1045 — movementComplete
                        // consumption clears path, queue-for-path,
                        // MOVING, and the ignored obstacle for any
                        // appearance.
                        obj.maintain_pos_valid = false;
                        obj.movement.clear_path();
                        obj.movement.target_position = None;
                        obj.waiting_for_path = false;
                        obj.pending_quick_path_goal = false;
                        obj.queue_for_path_frame = 0;
                        obj.set_status_moving(false);
                        obj.can_path_through_units = false;
                        obj.ignored_obstacle_id = None;
                        obj.set_precise_z_pos(false);
                        obj.set_locomotor_goal_none();
                        let surface_y = movement_terrain(
                            &self.world_services,
                            &self.pathfinding_system.grid,
                            self.terrain.as_ref(),
                        )
                        .surface_at(obj.get_position(), obj.ground_height);
                        let _ = obj;
                        if !self.maintain_owned_locomotor_appearance_with_effects(
                            id, dt, pose_frame, surface_y, effects,
                        ) {
                            return Ok(false);
                        }
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => return Ok(false),
                        };
                    } else if obj.has_temporary_ai_move()
                        && !matches!(obj.ai_state(), AIState::Moving)
                    {
                        outcome.plant_goal = Some(obj.get_position());
                        obj.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                        obj.ignored_obstacle_id = None;
                        obj.set_locomotor_goal_none();
                    } else {
                        outcome.plant_goal = obj.movement.path.last().copied();
                        if matches!(obj.ai_state(), AIState::AttackMoving) {
                            obj.movement.clear_path();
                            obj.movement.target_position = None;
                            let crate_leg = obj
                                .requested_victim_id
                                .is_some_and(|id| self.host_money_crates.get(id).is_some());
                            if crate_leg {
                                obj.requested_victim_id = None;
                            }
                            let resume = if crate_leg {
                                obj.requested_destination
                            } else {
                                None
                            };
                            if let Some(dest) = resume {
                                obj.movement.target_position = Some(dest);
                                obj.set_status_moving(true);
                            } else {
                                obj.set_status_moving(false);
                                if adjusts_destination_now(obj) {
                                    obj.set_locomotor_goal_none();
                                }
                            }
                        } else {
                            outcome.finish_move(obj, &mut self.queued_audio_events);
                        }
                    }
                } else if !advanced_index_this_frame {
                    // Same projection advance as the
                    // top-of-loop; reaching the lead's vicinity
                    // counts as at least the current node.
                    let reached_pos = obj.get_position();
                    let before = obj.movement.path_cursor;
                    obj.movement.path_cursor = generals_sim::object::path_progression::advance_path_cursor_after_lead_reach(
                        &obj.movement.path,
                        before,
                        reached_pos,
                    );
                    obj.refresh_follow_path_extra_distance();
                    let mut next = obj
                        .movement
                        .current_path_position()
                        .expect("next path node");
                    if !keep_goal_y {
                        next.y = obj.get_position().y;
                    }
                    obj.movement.target_position = Some(next);
                }
            }
        } else {
            // Position goals still drive altitude when XZ is coincident.
            // C++ moveTowardsPosition invalidates maintainPos and
            // applies handleBehaviorZ(goal) once after appearance.
            let position_goal = angle_position_goal.is_some()
                || matches!(
                    obj.locomotor_goal_type,
                    LocoGoalType::PositionOnPath | LocoGoalType::PositionExplicit
                );
            if position_goal {
                obj.maintain_pos_valid = false;
            }
            let surface_y = movement_terrain(
                &self.world_services,
                &self.pathfinding_system.grid,
                self.terrain.as_ref(),
            )
            .surface_at(obj.get_position(), obj.ground_height);
            let _ = obj;
            if !self.maintain_owned_locomotor_appearance_with_effects(
                id, dt, pose_frame, surface_y, effects,
            ) {
                return Ok(false);
            }
            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return Ok(false),
            };
            let sy = if matches!(obj.loco_appearance, LocomotorAppearance::Wings) {
                if matches!(
                    obj.loco_behavior_z,
                    LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                ) {
                    movement_terrain(
                        &self.world_services,
                        &self.pathfinding_system.grid,
                        self.terrain.as_ref(),
                    )
                    .highest_surface(obj)
                } else {
                    surface_y
                }
            } else {
                surface_y
            };
            let goal_y = if position_goal {
                Some(target_pos.y)
            } else {
                obj.maintain_pos.map(|p| p.y)
            };
            let z_goal = goal_y;
            let _ = obj;
            if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
                return Ok(false);
            }
            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return Ok(false),
            };
            // C++ friend_endingMove only runs from the move state.
            // Idle maintain (goal still coincident) must not clear
            // the queue or the ignored obstacle.
            if generals_sim::object::friend_ending_move_ordered(
                generals_sim::object::MovementCompletionFacts {
                    angle_position_goal: angle_position_goal.is_some(),
                    explicit_position_goal: obj.locomotor_goal_type
                        == LocoGoalType::PositionExplicit,
                    move_state: matches!(obj.ai_state(), AIState::Moving),
                    attack_move_state: matches!(obj.ai_state(), AIState::AttackMoving),
                    temporary_move: obj.has_temporary_ai_move(),
                    has_next_path_node: obj.movement.has_next_path_node(),
                },
            ) {
                obj.note_waypoint_path_arrival();
                if obj.holds_air_position_when_idle() {
                    obj.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    // C++ AIUpdateInterface::update consumes
                    // m_movementComplete appearance-agnostically:
                    // setQueueForPathTime(0), destroyPath()
                    // (m_path NULL + m_waitingForPath FALSE +
                    // setLocomotorGoalNone), MOVING clear, and
                    // ignoreObstacle(NULL) (AIUpdate.cpp:1018-1045).
                    obj.movement.clear_path();
                    obj.movement.target_position = None;
                    obj.waiting_for_path = false;
                    obj.pending_quick_path_goal = false;
                    obj.queue_for_path_frame = 0;
                    obj.set_status_moving(false);
                    obj.can_path_through_units = false;
                    obj.ignored_obstacle_id = None;
                    obj.set_precise_z_pos(false);
                    obj.set_locomotor_goal_none();
                } else if obj.has_temporary_ai_move() && !matches!(obj.ai_state(), AIState::Moving)
                {
                    outcome.plant_goal = Some(obj.get_position());
                    obj.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    obj.ignored_obstacle_id = None;
                    obj.set_locomotor_goal_none();
                } else {
                    outcome.plant_goal = obj.movement.path.last().copied();
                    if matches!(obj.ai_state(), AIState::AttackMoving) {
                        obj.movement.clear_path();
                        obj.movement.target_position = None;
                        let crate_leg = obj
                            .requested_victim_id
                            .is_some_and(|id| self.host_money_crates.get(id).is_some());
                        if crate_leg {
                            obj.requested_victim_id = None;
                        }
                        let resume = if crate_leg {
                            obj.requested_destination
                        } else {
                            None
                        };
                        if let Some(dest) = resume {
                            obj.movement.target_position = Some(dest);
                            obj.set_status_moving(true);
                        } else {
                            obj.set_status_moving(false);
                            if adjusts_destination_now(obj) {
                                obj.set_locomotor_goal_none();
                            }
                        }
                    } else {
                        outcome.finish_move(obj, &mut self.queued_audio_events);
                    }
                }
            }
        }
        Ok(true)
    }
}
