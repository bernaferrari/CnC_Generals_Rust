use generals_game_domain::math::PortableMath as _;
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

use super::arrival::Arrival;

/// Fixed at the start of the march, including the traffic speed cap.
#[derive(Clone, Copy)]
struct DriveRates {
    grip: f32,
    braking: f32,
    /// Enhanced split grip: heading bias toward the weak side at full speed.
    pull: f32,
    /// Enhanced split grip: share of the drive the hull still puts down.
    traction: f32,
}

struct Approach {
    rates: DriveRates,
    speed: f32,
    desired_angle: f32,
    on_path_dist: f32,
    was_braking: bool,
}

impl MarchGoal {
    fn requested_speed(&self, obj: &mut Object, outcome: &mut MarchOutcome) -> f32 {
        let Self {
            angle_position_goal,
            ground_y,
            deck_drop,
            ..
        } = *self;
        let current_pos = obj.get_position();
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
        if outcome.blocked {
            let air = (obj.locomotor_surfaces & generals_sim::pathfinding::SURFACE_AIR) != 0;
            let airborne =
                air && obj.height_treats_as_airborne(current_pos.y - ground_y - deck_drop);
            // AIUpdate.cpp:2270 clamps whenever this frame's
            // blocked out-param is false, including the
            // desiredSpeed > velocity clear at Locomotor.cpp:1018.
            if speed > obj.movement.velocity.length() || airborne {
                outcome.blocked = false;
                if obj.num_frames_blocked > 1 {
                    obj.num_frames_blocked = 1;
                }
            }
        }

        speed
    }

    fn approach(
        &self,
        obj: &mut Object,
        mut speed: f32,
        mut desired_angle: f32,
        dist: f32,
        departure: Option<HoverDeparture>,
        rates: DriveRates,
    ) -> Approach {
        let Self {
            target_pos,
            climber_ahead_y,
            angle_position_goal,
            ..
        } = *self;
        let current_pos = obj.get_position();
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
            rates.braking,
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

        Approach {
            rates,
            speed,
            desired_angle,
            on_path_dist,
            was_braking,
        }
    }
}

impl GameLogic {
    // A height callback can retire the mover. Only reset its speed cap if
    // that same mover made it through the height pass to contact.
    fn stamp_stopped_motion(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let z_goal = goal.angle_position_goal.map(|g| g.position.y);
        if self.apply_owned_locomotor_z_with_effects(id, z_goal, goal.pose_frame, effects)?
            && self.objects.contains_key(&id)
        {
            self.drive_owned_contact_with_effects(
                id,
                crate::game_logic::object::StampContact::Start(goal.ground_y),
                Object::step_stamp_contact_with_effects,
                effects,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    fn hold_blocked(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        flat_target: Vec3,
        speed: f32,
        outcome: &mut MarchOutcome,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let MarchGoal { dt, pose_frame, .. } = *goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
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

        if self.stamp_stopped_motion(id, goal, effects)?
            && let Some(obj) = self.objects.get_mut(&id)
        {
            obj.cur_max_blocked_speed = 999_999.0;
        }
        Ok(false)
    }

    fn maintain_coincident_goal(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        outcome: &mut MarchOutcome,
        travel_pass: &mut super::super::motion_sweep::TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let MarchGoal {
            dt,
            pose_frame,
            target_pos,
            angle_position_goal,
            ..
        } = *goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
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
        let _ = obj;
        if !self.maintain_owned_locomotor_appearance_with_effects(
            id, dt, pose_frame, travel_pass, effects,
        ) {
            return Ok(false);
        }
        obj = match self.objects.get_mut(&id) {
            Some(object) => object,
            None => return Ok(false),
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
                explicit_position_goal: obj.locomotor_goal_type == LocoGoalType::PositionExplicit,
                move_state: matches!(obj.ai_state(), AIState::Moving),
                attack_move_state: matches!(obj.ai_state(), AIState::AttackMoving),
                temporary_move: obj.has_temporary_ai_move(),
                has_next_path_node: obj.movement.has_next_path_node(),
            },
        ) {
            return Ok(self.arrive_at_goal(id, goal, Arrival::Coincident, outcome, travel_pass, effects));
        }
        Ok(true)
    }

    fn advance_chassis(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        current_pos: Vec3,
        was_braking: bool,
        travel_pass: &mut super::super::motion_sweep::TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let MarchGoal {
            dt,
            pose_frame,
            target_pos,
            ground_y,
            allow_2d_motive,
            ..
        } = *goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return false;
        };
        // A released brake already has a velocity step below. Applying
        // last tick's direct-to-target step as well produces a sideways hop.
        let rolling = obj.rolling_chassis();
        let enhanced_drive = self.motion_rules.enhanced()
            && (allow_2d_motive || rolling)
            && !obj.is_kind_of(KindOf::Projectile)
            && obj.object_type != crate::game_logic::ObjectType::Projectile;
        if was_braking && (!enhanced_drive || (obj.is_braking && allow_2d_motive)) {
            // C++ :981 dx/dy/dz are not recomputed. :1096 reads
            // the post-handleBehaviorZ position and adds that
            // same entry delta (Locomotor.cpp:1102-1135).
            let posed = obj.get_position();
            let entry_target = posed + (target_pos - current_pos);
            let cheated = if self.motion_rules.enhanced() && obj.pathfind_layer == PathfindLayerEnum::Ground as u8 && !obj.is_kind_of(KindOf::Projectile) {
                creep_step(posed, entry_target, obj.forward_speed_2d().abs(), dt)
            } else { obj.braking_cheat_step(posed, entry_target, dt) };
            let _ = obj;
            let cheated = self.sweep_locomotor_step(id, cheated, true, travel_pass);
            if !self.publish_travel_position(id, cheated, pose_frame, effects) {
                return false;
            }
            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return false,
            };
            if obj.is_kind_of(KindOf::Projectile)
                || obj.object_type == crate::game_logic::ObjectType::Projectile
            {
                obj.is_braking = true;
            }
        }
        // Steering needs traction, inertia does not. The contact
        // pass owns Y and deliberately skips XZ for path followers.
        if allow_2d_motive || rolling {
            // C++ PhysicsUpdate.cpp:649 after setStatus. One step.
            let posed = obj.get_position();
            // Existing horizontal marching remains here;
            // vertical velocity is integrated only by the
            // actual Physics contact owner below.
            let mut stepped = posed;
            // Enhanced: the brakes come on while the machine moves. The original
            // skips a whole step then, and it stands still for one tick.
            if !obj.is_braking || !allow_2d_motive || (self.motion_rules.enhanced() && !was_braking) {
                obj.horizontal_stepped_frame = Some(pose_frame);
                let v = obj.physical_velocity();
                let travel = Vec3::new(v.x * dt, 0., v.z * dt);
                stepped += travel;
                if obj.checks_ground_path(pose_frame)
                    && let Some((stop, along)) = self.pathfinding_system.grid.march_contact(
                        obj,
                        posed,
                        stepped,
                        self.motion_rules,
                    )
                {
                    stepped = stop;
                    obj.set_physical_velocity(along.with_y(v.y));
                    obj.is_blocked = true;
                } else if rolling
                    && self.motion_rules.enhanced()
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
                            obj.jump_gravity_per_tick_squared(),
                        );
                        if lift > 0.0 {
                            obj.set_physical_velocity(v.with_y(lift * generals_sim::time::LOGIC_FRAMES_PER_SECOND));
                        }
                    }
                }
            }
            let _ = obj;
            stepped = self.sweep_locomotor_step(id, stepped, false, travel_pass);
            if !self.publish_travel_position(id, stepped, pose_frame, effects) {
                return false;
            }
            obj = match self.objects.get_mut(&id) {
                Some(object) => object,
                None => return false,
            };
        }
        if matches!(obj.loco_appearance, LocomotorAppearance::Hover) {
            // C++ moveTowardsPositionHover checks water after the
            // 2D step (Locomotor.cpp:1869), not the pre-move cell.
            let p = obj.get_position();
            let terrain = crate::read_or_recover(self.world_services.terrain());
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

        true
    }

    fn steer_chassis(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        approach: Approach,
        aim: MarchAim,
        travel_pass: &mut super::super::motion_sweep::TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Step> {
        let MarchAim {
            current_pos,
            flat_target,
            direction,
            dist,
            departure,
        } = aim;
        let MarchGoal {
            dt,
            pose_frame,
            allow_2d_motive,
            ..
        } = *goal;
        let Some(mut obj) = self.objects.get_mut(&id) else {
            return Ok(Step::Interrupted);
        };

        let DriveRates {
            grip,
            braking,
            pull,
            traction,
        } = approach.rates;
        let Steering::Drive {
            speed,
            desired_angle,
            current_angle,
            legs_forward_speed,
            back_into_post,
            wheeled,
            reverse_aim,
            move_backwards,
            slide_goal_speed,
        } = aim.steering(
            obj,
            goal,
            approach,
            &self.pathfinding_system.grid,
            self.game_mode,
            self.motion_rules,
            self.frame,
        )
        else {
            // C++ rotateTowardsPosition (full maxTurnRate,
            // no wheeled turnFactor) + applyMotiveForce(0).
            let max_turn = obj.effective_turn_rate() * dt;
            let _ = obj;
            if self
                .rotate_owned_pivot_with_effects(id, flat_target, max_turn, pose_frame, effects)
                .is_none()
            {
                return Ok(Step::Interrupted);
            }

            if self.objects.contains_key(&id) {
                self.stamp_stopped_motion(id, goal, effects)?;
            }
            return Ok(Step::Interrupted);
        };
        // C++ Locomotor.cpp:2344-2361 ULTRA_ACCURATE slide-into-place.
        // Appearance 2D (rotate + motive Euler) is skipped when
        // treatAsAirborne && !AllowAirborneMotiveForce.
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
                        current_pos.x + desired_angle.p_cos() * 1000.0,
                        current_pos.y,
                        current_pos.z + (-desired_angle.p_sin()) * 1000.0,
                    )
                };
                let rotate_goal = side_drag_aim(obj, rotate_goal, current_pos, pull, move_backwards);
                let turn_dt = if obj.loco_appearance == LocomotorAppearance::Treads {
                    let bearing = (-(rotate_goal.z - current_pos.z)).p_atan2(rotate_goal.x - current_pos.x);
                    let left = (bearing - current_angle + std::f32::consts::PI)
                        .rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    // All tracked hulls build up yaw at the same rate, including
                    // scripted battles. Only this tick's rotation uses the ramp.
                    dt * obj.swing(self.motion_rules, left)
                        * obj.wind_up(self.motion_rules, left, self.frame, dt)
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
                    return Ok(Step::Interrupted);
                }

                obj = match self.objects.get_mut(&id) {
                    Some(object) => object,
                    None => return Ok(Step::Interrupted),
                };

                let now = obj.get_orientation();
                if dt > 0. {
                    let turned = (now - current_angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    obj.spin = (self.frame, turned / dt);
                }
                now
            };

            let signed_speed = if move_backwards { -speed } else { speed };
            let accel = obj.heft(self.motion_rules).0 * grip * traction;
            let rates = generals_sim::object::locomotor_motion::LocomotorForceFacts {
                appearance: obj.loco_appearance,
                signed_goal_speed: signed_speed,
                forward_speed: 0.,
                acceleration: accel,
                braking,
                braking_factor: obj.braking_factor,
                move_backwards,
                dt,
            };
            let force = |forward_speed| generals_sim::object::locomotor_motion::LocomotorForceFacts {
                forward_speed,
                ..rates
            };
            let mut velocity = obj.physical_velocity();
            if let Some(forward) = legs_forward_speed
                && !sliding && !back_into_post
            {
                let impulse = travel_pass.walking_impulse(new_angle, force(forward));
                if impulse != Vec3::ZERO {
                    velocity += impulse;
                }
            } else {
                let heading = if sliding {
                    glam::Vec3::new(direction.x, 0.0, direction.z)
                } else {
                    glam::Vec3::new(new_angle.p_cos(), 0.0, -new_angle.p_sin())
                };
                // Resolve acceleration and braking along travel, keeping
                // the hull and its turret frame facing forwards.
                let heading = if back_into_post { -heading } else { heading };
                if wheeled && self.motion_rules.enhanced() && !sliding
                    && !obj.is_significantly_above_terrain() && new_angle != current_angle
                {
                    // Turn the rolling component with the tyres. Leave collision
                    // impulses and gravity in world space. Loose ground permits slip.
                    let old = Vec3::new(current_angle.p_cos(), 0., -current_angle.p_sin());
                    let v = velocity;
                    let rolling = v.dot(old);
                    let turned = (heading - old) * (rolling * grip.clamp(0., 1.));
                    let candidate = v + turned;
                    let speed2 = v.with_y(0.).length_squared();
                    let next2 = candidate.with_y(0.).length_squared();
                    let scale = if next2 > speed2 { (speed2 / next2).sqrt() } else { 1. };
                    velocity = (candidate * scale).with_y(v.y);
                }
                let forward = legs_forward_speed.or(other_forward_speed)
                    .unwrap_or_else(|| velocity.dot(heading));
                let applied = generals_sim::object::locomotor_motion::evaluate_locomotor_force_step(force(forward));
                if applied != 0.0 {
                    velocity += other_force_direction.unwrap_or(heading) * applied;
                }
            }
            obj.set_physical_velocity(velocity);

            // Keep the rotated pose. Physics integrates once,
            // after the cheat and the projectile force-on.
            new_position = obj.get_position();
        }
        let reached_target = goal.reached(obj, current_pos);

        if !self.publish_travel_position(id, new_position, pose_frame, effects) {
            return Ok(Step::Interrupted);
        }

        if !self.objects.contains_key(&id) {
            return Ok(Step::Interrupted);
        }
        let z_goal = goal.angle_position_goal.map(|g| g.position.y);
        if !self.apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)? {
            return Ok(Step::Interrupted);
        }
        Ok(if reached_target {
            Step::Reached
        } else {
            Step::Travelling
        })
    }
}

enum Steering {
    Pivot,
    Drive {
        speed: f32,
        desired_angle: f32,
        current_angle: f32,
        legs_forward_speed: Option<f32>,
        back_into_post: bool,
        wheeled: bool,
        reverse_aim: Option<Vec3>,
        move_backwards: bool,
        slide_goal_speed: f32,
    },
}

enum Step {
    Interrupted,
    Travelling,
    Reached,
}

impl MarchAim {
    fn steering(
        &self,
        obj: &mut Object,
        goal: &MarchGoal,
        approach: Approach,
        grid: &crate::game_logic::PathfindingGrid,
        mode: GameMode,
        rules: generals_sim::world_rules::MotionRules,
        frame: u32,
    ) -> Steering {
        let Self {
            current_pos,
            flat_target,
            dist,
            departure,
            ..
        } = *self;
        let MarchGoal {
            dt,
            allow_2d_motive,
            ..
        } = *goal;
        let Approach {
            rates: DriveRates { braking, .. },
            mut speed,
            mut desired_angle,
            on_path_dist,
            was_braking,
        } = approach;
        // Sample the signed speed along the original heading before
        // an infantry wander or turn changes the forward axis.
        let legs_forward_speed = (allow_2d_motive
            && matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo))
        .then(|| obj.forward_speed_2d());
        // C++ moveTowardsPositionLegs (Locomotor.cpp:1596-1633):
        // wander runs only for admitted two-leg motive movement,
        // after the blocked, airborne and downhill gates. Preserve
        // phase on skipped frames, including its direction flag.
        if let Some(forward_speed) = legs_forward_speed
            && obj.wander_width_factor != 0.0
        {
            // Wander advances with distance travelled this tick.
            let actual = forward_speed * dt;
            desired_angle += obj.tick_wander_angle_offset(actual);
        }
        let current_angle = obj.get_orientation();
        // The final braking step already moves toward the exact goal.
        // Turning the hull around that point also changes its contact
        // normal and can chase a neighbour's correction in a tight circle.
        if rules.enhanced()
            && was_braking
            && obj.loco_appearance == LocomotorAppearance::Treads
            && goal.angle_position_goal.is_none()
            && !obj.movement.has_next_path_node()
            && obj.movement.velocity.length_squared() <= 1.
            && dist < obj.geometry_info().minor_radius
        {
            desired_angle = current_angle;
        }
        let mut delta = desired_angle - current_angle;
        while delta > std::f32::consts::PI {
            delta -= std::f32::consts::TAU;
        }
        while delta < -std::f32::consts::PI {
            delta += std::f32::consts::TAU;
        }
        // Back up for short corrections behind the vehicle. Only the
        // local drive direction changes, never the route.
        let back_into_post = (mode == GameMode::Shell || rules.enhanced())
            && obj.loco_appearance == LocomotorAppearance::Treads
            && obj.turn_pivot_offset == 0.0
            && !obj.ultra_accurate
            && dist <= 2.0 * obj.geometry_info().major_radius
                .max(if rules.enhanced() && on_path_dist <= backing_reach(obj, rules, delta) { on_path_dist } else { 0. })
            && {
                // A residual drift that can stop in one tick should not
                // force a U-turn when the next parking goal is behind us.
                let stop_speed = if rules.enhanced() { (braking * dt).max(0.01) } else { 0.01 };
                if obj.movement.velocity.x.p_hypot(obj.movement.velocity.z) < stop_speed {
                    delta.abs() > 2.0 * std::f32::consts::FRAC_PI_3
                } else {
                    obj.forward_speed_2d() < 0.0 && delta.abs() > std::f32::consts::FRAC_PI_2
                }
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
        let curving = rules.enhanced() && obj.loco_appearance == LocomotorAppearance::Treads
            && !obj.ultra_accurate && goal.angle_position_goal.is_none();
        if curving && back_into_post { speed *= BACKING; }
        speed = if curving {
            // Plan the arc with the sustained turn rate. Using the first
            // tick of angular acceleration here brakes a convoy on each
            // small correction and bunches it against oncoming traffic.
            let turn = obj.effective_turn_rate() * obj.swing(rules, scaled_delta);
            curve_speed(speed, scaled_delta, scaled_dist, turn)
        } else { generals_sim::object::locomotor_motion::evaluate_turn_scaled_speed(
            obj.loco_appearance,
            speed,
            scaled_delta,
            scaled_dist,
            if back_into_post {
                -obj.forward_speed_2d()
            } else {
                obj.forward_speed_2d()
            },
        ) };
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
            // Nose against a wall there is no room to roll through the turn, and
            // without rolling wheels do not turn: come round on the spot. Who
            // merely waits his turn in traffic would swing into his neighbor.
            let jammed = if obj.on_supply_run { 60 } else { 300 };
            if rules.enhanced() && allow_2d_motive && delta.abs() > 0.2 && obj.standstill.1 > jammed {
                return Steering::Pivot;
            }
            // C++ Locomotor.cpp:1316-1323 SMALL_TURN cap on
            // desiredSpeed BEFORE approach-brake (:1393-1430).
            // Once IS_BRAKING latches, goalSpeed is actual-braking
            // and must not recap to turnSpeed.
            let turn_speed = obj.wheeled_turn_speed_floor_for(rules);
            speed = if rules.enhanced() {
                // Ease out of a bend without switching between cruise and
                // minimum speed on either side of a single angle threshold.
                let t = (delta.abs() / std::f32::consts::FRAC_PI_4).min(1.);
                speed - (speed - turn_speed).max(0.) * t * t * (3. - 2. * t)
            } else {
                generals_sim::object::locomotor_motion::evaluate_wheeled_turn_speed_cap(
                    speed, turn_speed, delta,
                )
            };
            // C++ Locomotor.cpp:1340-1389 — 15° half-second
            // validMovementTerrain probe. Rotate-only + zero
            // motive when the projected arc is impassable.
            let frames = game_engine::common::game_common::LOGICFRAMES_PER_SECOND as f32;
            let mut actual = obj.forward_speed_2d();
            if move_backwards {
                actual = -actual;
            }
            let loco_pos = Vec3::new(current_pos.x, -current_pos.z, current_pos.y);
            let surfaces = obj.ground_surfaces();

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
                return Steering::Pivot;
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
            speed = obj.approach_brake_at_rate(on_path_dist, actual_speed, speed, frame, braking);
        }

        Steering::Drive {
            speed,
            desired_angle,
            current_angle,
            legs_forward_speed,
            back_into_post,
            wheeled,
            reverse_aim,
            move_backwards,
            slide_goal_speed,
        }
    }
}

/// Share of its speed a tracked hull reaches in reverse.
const BACKING: f32 = 0.6;

/// Up to this far a tracked hull is there sooner in reverse than after
/// turning round. Zero if the way does not lead backwards.
fn backing_reach(obj: &Object, rules: generals_sim::world_rules::MotionRules, delta: f32) -> f32 {
    let turn = obj.effective_turn_rate() * obj.swing(rules, delta);
    if turn <= 0. || delta.abs() < std::f32::consts::FRAC_PI_2 { return 0. }
    (BACKING / (1. - BACKING) * obj.effective_max_speed() * delta.abs() / turn).min(60.)
}

/// The last few steps onto the goal: slower and slower instead of at a steady
/// crawl that ends in a jolt.
fn creep_step(at: Vec3, goal: Vec3, speed: f32, dt: f32) -> Vec3 {
    let left = (goal - at).with_y(0.);
    let dist = left.length();
    if dist <= 0.001 { return Vec3::new(goal.x, at.y, goal.z); }
    at + left * (speed.max((5. * dist).clamp(2.5, 10.)) * dt / dist).min(1.)
}

/// A tracked hull takes a bend in an arc: it slows with the angle, and never
/// goes so fast that its turning circle leaves the goal inside.
fn curve_speed(speed: f32, delta: f32, dist: f32, turn: f32) -> f32 {
    let left = delta.abs();
    let t = ((left - 0.25) / 1.25).clamp(0., 1.);
    let eased = speed * (1. - t * t * (3. - 2. * t));
    let sine = left.min(std::f32::consts::FRAC_PI_2).p_sin();
    if sine < 0.05 { eased } else { eased.min(turn * dist / (2. * sine)) }
}

/// Enhanced split grip: the dragging side yaws the hull toward it. Bias the
/// steering point by the side pull, faded with forward speed so a hull
/// creeping onto its goal steers true and still arrives. Even ground
/// (`pull == 0`, always in Classic) returns the point unchanged.
fn side_drag_aim(obj: &Object, aim: Vec3, from: Vec3, pull: f32, reverse: bool) -> Vec3 {
    if pull == 0. || reverse {
        return aim;
    }
    let max_speed = obj.effective_max_speed();
    if !(max_speed > 0.) {
        return aim;
    }
    let heading = obj.unit_direction_vector_2d();
    let forward = obj.movement.velocity.x * heading.x + obj.movement.velocity.z * heading.y;
    let bias = pull * (forward / max_speed).clamp(0., 1.);
    if bias == 0. {
        return aim;
    }
    // Orientation angle a faces (cos a, -sin a); raise it by `bias`.
    let (sin, cos) = bias.p_sin_cos();
    let (x, z) = (aim.x - from.x, aim.z - from.z);
    Vec3::new(from.x + x * cos + z * sin, aim.y, from.z - x * sin + z * cos)
}

struct MarchAim {
    current_pos: Vec3,
    flat_target: Vec3,
    direction: Vec3,
    dist: f32,
    departure: Option<HoverDeparture>,
}

impl Object {
    pub(in crate::game_logic) fn needs_turning_room(&self) -> bool {
        self.standstill.1 >= 10 && self.ignored_obstacle_id.is_none()
    }
}

struct RankDrive {
    direction: Vec3,
    course: Vec3,
    dist: f32,
    grip: f32,
    footing: f32,
}

impl GameLogic {
    // A point route may turn closer to a building than a hull can follow.
    // Only stalled drivers pay for a sweep. At a blocked corner return to
    // the normal steering search, which checks all candidate headings.
    fn rank_lane_clear(&self, obj: &Object, direction: Vec3, distance: f32) -> bool {
        if !obj.needs_turning_room() || obj.is_kind_of(KindOf::Infantry) {
            return true;
        }
        let from = obj.get_position();
        let reach = obj.geometry_info().minor_radius.max(1.).min(distance);
        self.pathfinding_system.grid.ground_step_clear(obj, from, from + direction * reach)
    }

    fn advance_rank(
        &mut self,
        id: ObjectId,
        goal: &MarchGoal,
        drive: RankDrive,
        outcome: &mut MarchOutcome,
        travel_pass: &mut super::super::motion_sweep::TravelPass,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(obj) = self.objects.get(&id) else { return Ok(false) };
        let current_pos = obj.get_position();
        let pose_frame = goal.pose_frame;
        let RankDrive { direction, course, dist, grip, footing } = drive;
        let final_leg = !obj.movement.has_next_path_node();
        let stop = if obj.is_kind_of(KindOf::Infantry) { 1.6 } else { 3. };
        let arrived = if final_leg {
            obj.movement.path.last().is_some_and(|end| horiz(*end, current_pos) <= stop)
        } else { dist < 4. };
        let speed = obj.effective_max_speed().min(obj.desired_speed).max(0.) * footing;
        let pace = (dist / goal.dt.max(0.001)).min(speed);
        // A blocked column must not orbit its next corner. As
        // progress slows, give the planned lane priority over drift.
        let recover = (obj.standstill.1 as f32 / 15.).min(0.95);
        let mut velocity = course.lerp(direction, recover) * pace;
        if final_leg && dist < 18. {
            velocity = (direction * pace).lerp(velocity, dist / 18.);
        }
        let step = (velocity - obj.movement.velocity.with_y(0.))
            .clamp_length_max(goal.dt * (obj.heft(self.motion_rules).0 * grip).max(speed * 2.5));
        let v = obj.movement.velocity.with_y(0.) + step;
        // Brake before a tight turn. Passing a corner at cruise
        // velocity otherwise sends the driver back around it in a loop.
        let v = if !final_leg && dist < 20. {
            v.lerp(direction * pace, 1. - dist / 20.)
        } else { v }.clamp_length_max(pace);
        let v = if final_leg && dist < 10. { direction * pace }
            else { travel_pass.crowd.rank_stride(obj, v, goal.dt) };
        // Face down the lane, with small lateral corrections absorbed
        // by the suspension instead of steering left and right each tick.
        let facing = direction * 0.75 + v.normalize_or_zero() * 0.25;
        let mut aim = current_pos + facing * 80.;
        // Back into the last parking space without circling the post.
        if final_leg && dist < 25. && !obj.is_kind_of(KindOf::Infantry)
            && obj.unit_direction_vector_2d().dot(glam::Vec2::new(direction.x, direction.z)) < 0. {
            aim = current_pos - facing * 80.;
        }
        if !arrived && v.length_squared() > 4. && obj.standstill.1 < 12
            && self.rotate_owned_towards_position_with_effects(id, aim, goal.dt, pose_frame, effects).is_none()
        {
            return Ok(false);
        }
        let Some(unit) = self.objects.get_mut(&id) else { return Ok(false) };
        unit.is_braking = false;
        unit.maintain_pos_valid = false;
        unit.set_physical_velocity(v.with_y(unit.physical_velocity().y));
        outcome.blocked = false;
        if !self.apply_owned_locomotor_z_with_effects(id, None, pose_frame, effects)?
            || !self.advance_chassis(id, goal, current_pos, false, travel_pass, effects)
        {
            return Ok(false);
        }
        Ok(!arrived || self.arrive_at_goal(id, goal, Arrival::Travel, outcome, travel_pass, effects))
    }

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
            pose_frame,
            ..
        } = goal;
        let Some(obj) = self.objects.get(&id) else {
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
        let departure = if angle_position_goal.is_none() && self.motion_rules.enhanced() {
            hover_departure(obj, current_pos, target_pos.y, self.frame)
        } else {
            None
        };
        if let Some(slide) = departure {
            flat_target = slide.goal;
        }
        let (direction, dist, angle) = travel_pass.leg_geometry(flat_target - current_pos);

        if !(direction.length() > 0.) {
            return self.maintain_coincident_goal(id, &goal, outcome, travel_pass, effects);
        }
        let grip = obj.ground_grip(self.motion_rules, self.ground_surface.as_ref(), goal.ground_y);
        let footing =
            obj.ground_footing(self.motion_rules, self.ground_surface.as_ref(), goal.ground_y);
        // A field of ranks shares one snapshot. Use a bounded, continuous
        // local correction instead of solving fifteen independent sweeps
        // for every pair. Static terrain and hostile contacts still go
        // through the ordinary chassis and physics steps.
        if angle_position_goal.is_none() && goal.allow_2d_motive && self.motion_rules.enhanced()
            && obj.pathfind_layer == PathfindLayerEnum::Ground as u8
            && !obj.waiting_for_path && self.fieldcraft.room.marching(obj)
            && self.rank_lane_clear(obj, direction, dist)
            && let Some(course) = travel_pass.crowd.rank_course(obj, direction)
        {
            return self.advance_rank(
                id, &goal, RankDrive { direction, course, dist, grip, footing },
                outcome, travel_pass, effects,
            );
        }
        let tracked = obj.loco_appearance == LocomotorAppearance::Treads;
        let braking = obj.heft(self.motion_rules).1 * crate::game_logic::ground_surface::braking_bite(grip, tracked);
        let sides = obj.side_grip(self.motion_rules, self.ground_surface.as_ref(), goal.ground_y);
        let rates = DriveRates {
            grip,
            braking,
            pull: sides.pull(),
            traction: sides.traction(),
        };
        let traffic = if angle_position_goal.is_none() {
            let left = if obj.movement.has_next_path_node() { f32::INFINITY } else { dist };
            self.find_way(&mut travel_pass.crowd, obj, direction, left)
        } else {
            None
        };
        let footing = if obj.road_chassis() && self.motion_rules.enhanced() && !self.landscape.ground.is_empty() {
            let pace = obj.effective_max_speed();
            let end = obj.movement.current_path_position().unwrap_or(target_pos);
            footing.min(super::super::street_traffic::approach_limit(
                &self.landscape.ground, current_pos, end, pace, rates.braking,
            ) / pace.max(1.))
        } else { footing };
        let (direction, angle) = traffic.as_ref().map_or((direction, angle), |plan| {
            (plan.heading, (-plan.heading.z).p_atan2(plan.heading.x))
        });
        // Under fire a man runs from one spot to the next.
        let dash = if self.fieldcraft.dashing(id) { 1.35 } else { 1. };
        let mut obj = self.objects.get_mut(&id).expect("checked above");
        // C++ locoUpdate_moveTowardsPosition clears this first
        // (Locomotor.cpp:932). Maintain-hover is the zero-delta arm.
        obj.maintain_pos_valid = false;

        // Every man has his own pace.
        let pace = if self.motion_rules.enhanced() && obj.loco_appearance == LocomotorAppearance::LegsTwo {
            dash * (0.95 + 0.1 * crate::game_logic::gunnery::noise(id.0, 32))
        } else { 1. };
        // Not everybody in a group is off on the same beat.
        let pace = if self.fieldcraft.room.lingers(id, self.frame) { 0. } else { pace };
        let speed = goal.requested_speed(obj, outcome) * footing * pace;
        if outcome.blocked {
            return self.hold_blocked(id, &goal, flat_target, speed, outcome, effects);
        }
        let speed = traffic.as_ref().map_or(speed, |way| speed.min(way.speed_limit));
        let approach = goal.approach(obj, speed, angle, dist, departure, rates);
        // C++ moveTowardsPositionLegs returns without scrubbing
        // velocity. Wheels, treads, and other do not check this.
        let goal_y = raw_goal_y.unwrap_or(target_pos.y);
        if matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo)
            && obj.downhill_only_blocks_goal(current_pos.y, goal_y)
        {
            self.stamp_stopped_motion(id, &goal, effects)?;
            return Ok(false);
        }
        // C++ locoUpdate_moveTowardsPosition LOCO_THRUST
        // → moveTowardsPositionThrust (Locomotor.cpp:1104-1107).
        // Live `move_towards_thrust` already ports the 3D mover;
        // production march must dispatch it.
        if matches!(obj.loco_appearance, LocomotorAppearance::Thrust) {
            let Approach {
                on_path_dist,
                speed,
                was_braking,
                ..
            } = approach;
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
                self.arrive_at_goal(id, &goal, Arrival::Thrust, outcome, travel_pass, effects);
            }
            return Ok(false);
        }
        let aim = MarchAim {
            current_pos,
            // Wheels pivot toward a point. Treads use the heading directly.
            flat_target: traffic.map_or(flat_target, |_| current_pos + direction * dist),
            direction,
            dist,
            departure,
        };
        let was_braking = approach.was_braking;
        let reached = match self.steer_chassis(id, &goal, approach, aim, travel_pass, effects)? {
            Step::Interrupted => return Ok(false),
            Step::Reached => true,
            Step::Travelling => false,
        };
        if !self.advance_chassis(id, &goal, current_pos, was_braking, travel_pass, effects) {
            return Ok(false);
        }
        Ok(!reached || self.arrive_at_goal(id, &goal, Arrival::Travel, outcome, travel_pass, effects))
    }
}

#[test]
fn stalled_rank_rechecks_the_hull_only_at_a_blocked_bend() {
    let mut world = GameLogic::new();
    let grid = &mut world.pathfinding_system.grid;
    *grid = PathfindingGrid::new(400., 400., 10.);
    let cell = grid.world_to_grid(Vec3::new(105., 0., 105.));
    grid.set_blocked(cell, true);

    let mut template = ThingTemplate::new("RankProbe");
    template.add_kind_of(KindOf::Vehicle);
    template.geometry_info.authored = true;
    template.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
    template.geometry_info.major_radius = 8.;
    template.geometry_info.minor_radius = 4.;
    template.geometry_info.height = 10.;
    let mut tank = Object::new(template, ObjectId(1), Team::USA);
    tank.loco_appearance = LocomotorAppearance::Treads;
    tank.set_position(Vec3::new(91., 0., 105.));
    assert!(world.rank_lane_clear(&tank, Vec3::X, 20.));
    tank.standstill.1 = 10;
    assert!(!world.rank_lane_clear(&tank, Vec3::X, 20.));
    assert!(world.rank_lane_clear(&tank, -Vec3::X, 20.));
    assert!(world.rank_lane_clear(&tank, Vec3::X, 0.25));
}
