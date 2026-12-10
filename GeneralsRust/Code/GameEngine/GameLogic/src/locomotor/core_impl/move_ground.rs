impl Locomotor {
    /// Move towards position - Treads locomotor (tanks) with full physics
    /// Matches C++ Locomotor.cpp:1144-1255 moveTowardsPositionTreads
    pub fn move_towards_position_treads_physics(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        pivot_radius: Real,
    ) -> (Coord3D, Real, Real) {
        let max_speed = self.get_max_speed_for_condition(condition);
        let desired_speed = desired_speed.min(max_speed);
        let max_acceleration = self.get_max_acceleration(condition);

        // C++ Locomotor.cpp:1164-1192: rotate around the turn pivot FIRST, then
        // compute relAngle and near-goal dx/dy from the post-rotation center.
        let desired_angle = self.desired_angle_with_pivot(
            current_pos,
            current_angle,
            goal_pos,
            self.is_braking(),
            pivot_radius,
        );
        let raw_diff = Self::std_angle_diff(desired_angle, current_angle);
        let max_turn = self.get_max_turn_rate(condition).max(0.0);
        let applied_turn = if max_turn > 0.0 {
            raw_diff.clamp(-max_turn, max_turn)
        } else {
            0.0
        };
        let post_rot_angle = current_angle + applied_turn;
        let post_rot_pos = if pivot_radius.abs() > 1e-6 && applied_turn.abs() > 1e-6 {
            Coord3D::new(
                current_pos.x + (current_angle.cos() - post_rot_angle.cos()) * pivot_radius,
                current_pos.y + (current_angle.sin() - post_rot_angle.sin()) * pivot_radius,
                current_pos.z,
            )
        } else {
            current_pos
        };
        let rel_angle = Self::std_angle_diff(desired_angle, post_rot_angle);

        // Modulate speed according to turning
        // C++ Locomotor.cpp:1170-1173
        const QUARTER_PI: Real = std::f32::consts::PI / 4.0;
        let mut angle_coeff = rel_angle.abs() / QUARTER_PI;
        if angle_coeff > 1.0 {
            angle_coeff = 1.0;
        }

        let mut goal_speed = (1.0 - angle_coeff) * desired_speed;

        // Check if close to target and turning - slow down for precision
        // C++ Locomotor.cpp:1190-1192 uses post-rotation center position.
        let dx = post_rot_pos.x - goal_pos.x;
        let dy = post_rot_pos.y - goal_pos.y;
        if (dx * dx + dy * dy) < (2.0 * PATHFIND_CELL_SIZE_F) * (2.0 * PATHFIND_CELL_SIZE_F)
            && angle_coeff > 0.05
        {
            goal_speed = current_speed * 0.6;
        }

        // Braking logic - matches C++ Locomotor.cpp:1187-1221
        // C++ uses actualSpeed / getBraking() for time and actualSpeed/1.50f * time for dist
        let braking = self.get_braking();
        let slow_down_time = if braking > 0.0 {
            current_speed / braking
        } else {
            0.0
        };
        let slow_down_dist = (current_speed / 1.5) * slow_down_time;

        // Start braking if close enough and not already braking
        // C++ Locomotor.cpp:1194-1198
        if on_path_dist_to_goal < slow_down_dist
            && !self.is_braking()
            && !self.no_slow_down_approaching_dest()
        {
            self.set_flag(FLAG_IS_BRAKING, true);
            self.braking_factor = 1.1;
        }

        // Stop braking if far enough from goal
        // C++ Locomotor.cpp:1200-1203
        if on_path_dist_to_goal > PATHFIND_CELL_SIZE_F
            && on_path_dist_to_goal > 2.0 * slow_down_dist
        {
            self.set_flag(FLAG_IS_BRAKING, false);
        }

        // Apply braking factor and reduce speed
        // C++ Locomotor.cpp:1205-1221
        if self.is_braking() {
            if on_path_dist_to_goal > 0.0 {
                self.braking_factor = slow_down_dist / on_path_dist_to_goal;
            }
            self.braking_factor *= self.braking_factor;
            if self.braking_factor > MAX_BRAKING_FACTOR {
                self.braking_factor = MAX_BRAKING_FACTOR;
            }

            if slow_down_dist > on_path_dist_to_goal {
                goal_speed = current_speed - braking;
                if goal_speed < 0.0 {
                    goal_speed = 0.0;
                }
            } else if slow_down_dist > on_path_dist_to_goal * 0.75 {
                goal_speed = current_speed - braking / 2.0;
                if goal_speed < 0.0 {
                    goal_speed = 0.0;
                }
            } else {
                goal_speed = current_speed;
            }
        }

        // Locomotor.cpp:1230–1252 caps the force at the amount needed to
        // attain goal speed. Mass is applied by the caller.
        let speed_delta = goal_speed - current_speed;
        let acceleration = if speed_delta == 0.0 {
            0.0
        } else if speed_delta > 0.0 {
            max_acceleration
        } else {
            -self.braking_factor * braking
        };
        let acceleration = if acceleration.abs() > speed_delta.abs() {
            speed_delta
        } else {
            acceleration
        };

        (post_rot_pos, desired_angle, acceleration)
    }

    /// Move towards position - Wheels locomotor (trucks, vehicles) with full physics
    /// Matches C++ Locomotor.cpp:1258-1498 moveTowardsPositionWheels
    pub fn move_towards_position_wheels_physics(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        major_radius: Real,
        current_frame: u32,
        layer: crate::common::PathfindLayerEnum,
        pivot_radius: Real,
    ) -> (Coord3D, Real, Real, bool) {
        let max_speed = self.get_max_speed_for_condition(condition);
        let max_acceleration = self.get_max_acceleration(condition);
        let mut desired_speed = desired_speed.min(max_speed);

        let mut turn_speed = self.template.min_turn_speed;
        // C++ Locomotor.cpp:1277 center atan2. Pivot aim is applied at the
        // return so it cannot decide the > π/2 reverse test.
        let mut desired_angle = (goal_pos.y - current_pos.y).atan2(goal_pos.x - current_pos.x);
        let mut rel_angle = Self::std_angle_diff(desired_angle, current_angle);

        let mut move_backwards = false;

        // Wheeled vehicles can only turn while moving, so make sure the turn speed is reasonable.
        // C++ Locomotor.cpp:1283-1286
        if turn_speed < max_speed / 4.0 {
            turn_speed = max_speed / 4.0;
        }

        let mut actual_speed = current_speed;
        let mut _do3point_turn = false;

        // 3-point turn logic - C++ Locomotor.cpp:1292-1313
        if actual_speed == 0.0 {
            self.set_flag(FLAG_MOVING_BACKWARDS, false);
            if self.template.can_move_backward && rel_angle.abs() > std::f32::consts::PI / 2.0 {
                self.set_flag(FLAG_MOVING_BACKWARDS, true);
                self.set_flag(
                    FLAG_DOING_THREE_POINT_TURN,
                    on_path_dist_to_goal > 5.0 * major_radius,
                );
            }
        }
        if self.is_moving_backwards() {
            if rel_angle.abs() < std::f32::consts::PI / 2.0 {
                move_backwards = false;
                self.set_flag(FLAG_MOVING_BACKWARDS, false);
            } else {
                move_backwards = true;
                self.set_flag(
                    FLAG_DOING_THREE_POINT_TURN,
                    on_path_dist_to_goal > 5.0 * major_radius,
                );
                _do3point_turn = self.get_flag(FLAG_DOING_THREE_POINT_TURN);
                if !_do3point_turn {
                    desired_angle = Self::normalize_angle(desired_angle + std::f32::consts::PI);
                    rel_angle = Self::std_angle_diff(desired_angle, current_angle);
                }
            }
        }

        // Reduce speed when turning sharply - C++ Locomotor.cpp:1316-1323
        const SMALL_TURN: Real = std::f32::consts::PI / 20.0;
        if rel_angle.abs() > SMALL_TURN && desired_speed > turn_speed {
            desired_speed = turn_speed;
        }

        let mut goal_speed = desired_speed;
        if move_backwards {
            actual_speed = -actual_speed;
        }

        // Braking distance calculation - C++ Locomotor.cpp:1332-1337
        let braking = self.get_braking();
        let slow_down_time = if braking > 0.0 {
            actual_speed / braking + 1.0
        } else {
            0.0
        };
        let slow_down_dist = (actual_speed / 1.5) * slow_down_time + actual_speed;
        let mut effective_slow_down_dist = slow_down_dist;
        if effective_slow_down_dist < 1.0 * PATHFIND_CELL_SIZE_F {
            effective_slow_down_dist = 1.0 * PATHFIND_CELL_SIZE_F;
        }

        // C++ Locomotor.cpp:1340-1389 — sharp-turn look-ahead validMovementTerrain.
        const FIFTEEN_DEGREES: Real = std::f32::consts::PI / 12.0;
        if rel_angle.abs() > FIFTEEN_DEGREES {
            let max_turn_rate = self.get_max_turn_rate(condition);
            if Self::wheels_look_ahead_blocked(
                current_pos,
                current_angle,
                rel_angle,
                goal_speed,
                actual_speed,
                turn_speed,
                max_turn_rate,
                |pos| self.valid_movement_terrain_at(layer, *pos),
            ) {
                // C++ rotateTowardsPosition(goal) at full maxTurnRate, then return.
                self.wheeled_turn_factor = 1.0;
                let yaw = self.desired_angle_with_pivot(
                    current_pos,
                    current_angle,
                    goal_pos,
                    self.is_braking(),
                    pivot_radius,
                );
                return (current_pos, yaw, 0.0, move_backwards);
            }
        }

        // Start braking if close enough - C++ Locomotor.cpp:1393-1403
        if on_path_dist_to_goal < effective_slow_down_dist
            && !self.is_braking()
            && !self.no_slow_down_approaching_dest()
        {
            self.set_flag(FLAG_IS_BRAKING, true);
            self.braking_factor = 1.1;
        }

        if on_path_dist_to_goal > PATHFIND_CELL_SIZE_F
            && on_path_dist_to_goal > 2.0 * slow_down_dist
        {
            self.set_flag(FLAG_IS_BRAKING, false);
        }

        // Donut timer - stop near destination for precise positioning
        // C++ Locomotor.cpp:1405-1411
        if on_path_dist_to_goal > DONUT_DISTANCE {
            self.donut_timer =
                current_frame + (DONUT_TIME_DELAY_SECONDS * LOGICFRAMES_PER_SECOND as Real) as u32;
        } else if current_frame > self.donut_timer {
            self.set_flag(FLAG_IS_BRAKING, true);
        }

        // Apply braking factor - C++ Locomotor.cpp:1413-1430
        if self.is_braking() {
            if on_path_dist_to_goal > 0.0 {
                self.braking_factor = slow_down_dist / on_path_dist_to_goal;
            }
            self.braking_factor *= self.braking_factor;
            if self.braking_factor > MAX_BRAKING_FACTOR {
                self.braking_factor = MAX_BRAKING_FACTOR;
            }
            // C++ sets m_brakingFactor = 1.0f after the clamp above (line 1420)
            // This means the braking factor calculation is effectively unused for wheels
            // and the code below uses the raw braking values.
            self.braking_factor = 1.0;

            if slow_down_dist > on_path_dist_to_goal {
                goal_speed = actual_speed - braking;
                if goal_speed < 0.0 {
                    goal_speed = 0.0;
                }
            } else if slow_down_dist > on_path_dist_to_goal * 0.75 {
                goal_speed = actual_speed - braking / 2.0;
                if goal_speed < 0.0 {
                    goal_speed = 0.0;
                }
            } else {
                goal_speed = actual_speed;
            }
        }

        // Wheeled can only turn while moving. C++ Locomotor.cpp:1437-1454
        // turnAmount = turnFactor * maxTurnRate is the per-frame rotateObjAroundLocoPivot cap.
        let turn_factor = if turn_speed > 0.0 {
            (actual_speed / turn_speed).abs().min(1.0)
        } else {
            0.0
        };
        self.wheeled_turn_factor = turn_factor;

        // Acceleration force - C++ Locomotor.cpp:1458-1496
        let mut speed_delta = goal_speed - actual_speed;
        if move_backwards {
            speed_delta = -goal_speed + actual_speed;
        }
        let acceleration = if speed_delta == 0.0 {
            0.0
        } else if move_backwards {
            if speed_delta < 0.0 {
                -max_acceleration
            } else {
                self.braking_factor * braking
            }
        } else {
            if speed_delta > 0.0 {
                max_acceleration
            } else {
                -self.braking_factor * braking
            }
        };

        let aim = if move_backwards && !_do3point_turn {
            Coord3D::new(
                current_pos.x - (goal_pos.x - current_pos.x),
                current_pos.y - (goal_pos.y - current_pos.y),
                current_pos.z,
            )
        } else {
            goal_pos
        };
        desired_angle = self.desired_angle_with_pivot(
            current_pos,
            current_angle,
            aim,
            self.is_braking(),
            pivot_radius,
        );
        (current_pos, desired_angle, acceleration, move_backwards)
    }

    /// C++ `moveTowardsPositionWheels` look-ahead (Locomotor.cpp:1340-1389).
    /// True if the projected half/full point is invalid movement terrain.
    pub fn wheels_look_ahead_blocked(
        current_pos: Coord3D,
        orientation: Real,
        rel_angle: Real,
        goal_speed: Real,
        actual_speed: Real,
        turn_speed: Real,
        max_turn_rate: Real,
        is_valid: impl Fn(&Coord3D) -> bool,
    ) -> bool {
        const FIFTEEN_DEGREES: Real = std::f32::consts::PI / 12.0;
        if rel_angle.abs() <= FIFTEEN_DEGREES {
            return false;
        }
        let project_frames = (LOGICFRAMES_PER_SECOND as Real) / 2.0;
        let distance = project_frames * (goal_speed + actual_speed) / 2.0;
        let mut turn_factor = if turn_speed > 0.0 {
            ((goal_speed + actual_speed) / 2.0) / turn_speed
        } else {
            1.0
        };
        if turn_factor > 1.0 {
            turn_factor = 1.0;
        }
        let turn_amount = project_frames * turn_factor * max_turn_rate / 4.0;
        let mut target_angle = orientation;
        if rel_angle < 0.0 {
            target_angle -= turn_amount;
        } else {
            target_angle += turn_amount;
        }
        let offset_x = target_angle.cos() * distance;
        let offset_y = target_angle.sin() * distance;
        let next_pos = Coord3D::new(
            current_pos.x + offset_x,
            current_pos.y + offset_y,
            current_pos.z,
        );
        let half_pos = Coord3D::new(
            current_pos.x + offset_x / 2.0,
            current_pos.y + offset_y / 2.0,
            current_pos.z,
        );
        !is_valid(&half_pos) || !is_valid(&next_pos)
    }

    /// Move towards position - Legs locomotor (infantry) with full physics
    /// Matches C++ Locomotor.cpp:1594-1687 moveTowardsPositionLegs
    pub fn move_towards_position_legs_physics(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        pivot_radius: Real,
    ) -> (Coord3D, Real, Real) {
        self.move_towards_position_legs_with_penalty(
            current_pos,
            current_angle,
            goal_pos,
            on_path_dist_to_goal,
            desired_speed,
            current_speed,
            condition,
            pivot_radius,
            movement_penalty_damage_state(),
        )
    }

    fn move_towards_position_legs_with_penalty(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        _pivot_radius: Real,
        penalty: BodyDamageType,
    ) -> (Coord3D, Real, Real) {
        // C++ Locomotor.cpp:1596-1598 - downhill only check for legs
        if self.template.downhill_only && current_pos.z < goal_pos.z {
            return (current_pos, current_angle, 0.0);
        }

        let max_speed = self.get_max_speed_with_penalty(condition, penalty);
        let mut desired_speed = desired_speed.min(max_speed);
        let max_acceleration = self.get_max_acceleration_with_penalty(condition, penalty);

        // C++ Locomotor.cpp:1616: infantry aims from its actual center,
        // independently of the turning pivot used by object rotation.
        let mut desired_angle = (goal_pos.y - current_pos.y).atan2(goal_pos.x - current_pos.x);

        // Wander logic for infantry - C++ Locomotor.cpp:1618-1633
        if self.template.wander_width_factor != 0.0 {
            let angle_limit = std::f32::consts::PI / 8.0 * self.template.wander_width_factor;
            if self.is_offset_increasing() {
                self.angle_offset += self.offset_increment * current_speed;
                if self.angle_offset > angle_limit {
                    self.set_flag(FLAG_OFFSET_INCREASING, false);
                }
            } else {
                self.angle_offset -= self.offset_increment * current_speed;
                if self.angle_offset < -angle_limit {
                    self.set_flag(FLAG_OFFSET_INCREASING, true);
                }
            }
            desired_angle = Self::normalize_angle(desired_angle + self.angle_offset);
        }

        let rel_angle = Self::std_angle_diff(desired_angle, current_angle);

        // Modulate speed according to turning - C++ Locomotor.cpp:1641-1646
        const QUARTER_PI: Real = std::f32::consts::PI / 4.0;
        let mut angle_coeff = rel_angle.abs() / QUARTER_PI;
        if angle_coeff > 1.0 {
            angle_coeff = 1.0;
        }

        let mut goal_speed = (1.0 - angle_coeff) * desired_speed;

        // Slow down as approaching destination - C++ Locomotor.cpp:1649-1653
        let braking = self.get_braking();
        let slow_down_dist =
            Self::calc_slow_down_dist(current_speed, self.template.min_speed, braking);
        if on_path_dist_to_goal < slow_down_dist && !self.no_slow_down_approaching_dest() {
            goal_speed = self.template.min_speed;
        }

        // Calculate acceleration - C++ Locomotor.cpp:1660-1686
        // C++ applies mass * acceleration as force, clamped to mass * speedDelta
        // We return the acceleration directly.
        let speed_delta = goal_speed - current_speed;
        let acceleration = if speed_delta == 0.0 {
            0.0
        } else if speed_delta > 0.0 {
            max_acceleration
        } else {
            -braking
        };
        // C++ caps mass * acceleration at mass * speedDelta.
        let acceleration = if acceleration.abs() > speed_delta.abs() {
            speed_delta
        } else {
            acceleration
        };

        (current_pos, desired_angle, acceleration)
    }

    /// Move towards position - Hover locomotor with full physics
    /// Matches C++ Locomotor.cpp:1863-1888 moveTowardsPositionHover
    pub fn move_towards_position_hover_physics(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        pivot_radius: Real,
    ) -> (Coord3D, Real, Real) {
        let result = self.move_towards_position_other_physics(
            current_pos,
            current_angle,
            goal_pos,
            on_path_dist_to_goal,
            desired_speed,
            current_speed,
            condition,
            pivot_radius,
        );
        self.update_hover_over_water(current_pos);
        result
    }

    /// C++ moveTowardsPositionHover OVER_WATER model + flag (Locomotor.cpp:1868-1887).
    fn update_hover_over_water(&mut self, pos: Coord3D) {
        let underwater = TheTerrainLogic::get()
            .map(|terrain| terrain.is_underwater(pos.x, pos.y, None, None))
            .unwrap_or(false);
        if underwater {
            if !self.get_flag(FLAG_OVER_WATER) {
                self.set_flag(FLAG_OVER_WATER, true);
            }
        } else if self.get_flag(FLAG_OVER_WATER) {
            self.set_flag(FLAG_OVER_WATER, false);
        }
    }

    /// Apply MODELCONDITION_OVER_WATER to a live object (C++ obj->set/clearModelConditionState).
    pub fn apply_hover_over_water_model_condition(&self, object: &mut crate::object::Object) {
        if self.get_flag(FLAG_OVER_WATER) {
            object.set_model_condition_state(crate::common::MODELCONDITION_OVER_WATER);
        } else {
            object.clear_model_condition_state(crate::common::MODELCONDITION_OVER_WATER);
        }
    }

    /// Move towards position - Other/generic locomotor with full physics
    /// Matches C++ Locomotor.cpp:2326-2404 moveTowardsPositionOther
    ///
    /// Returns (current_pos, desired_angle, acceleration).
    /// When ULTRA_ACCURATE is set and close enough, desired_angle is overridden
    /// to point directly at the goal (C++ slides without rotating the model).
    pub fn move_towards_position_other_physics(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        pivot_radius: Real,
    ) -> (Coord3D, Real, Real) {
        self.move_towards_position_other_with_penalty(
            current_pos,
            current_angle,
            goal_pos,
            on_path_dist_to_goal,
            desired_speed,
            current_speed,
            condition,
            pivot_radius,
            movement_penalty_damage_state(),
        )
    }

    pub(crate) fn move_towards_position_other_with_penalty(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
        pivot_radius: Real,
        penalty: BodyDamageType,
    ) -> (Coord3D, Real, Real) {
        let max_speed = self.get_max_speed_with_penalty(condition, penalty);
        let desired_speed = desired_speed.min(max_speed);
        let max_acceleration = self.get_max_acceleration_with_penalty(condition, penalty);

        // C++ Locomotor.cpp:2344-2366: ULTRA_ACCURATE slide-into-place logic
        // When close enough, don't turn -- just slide in the right direction.
        // C++ uses dirToApplyForce directly toward goal instead of unit direction vector.
        // C++ moveTowardsPositionWings / moveTowardsPositionHover delegate directly
        // to moveTowardsPositionOther with no rudder/elevator/circling heading bend.
        let mut goal_speed = desired_speed;
        let mut desired_angle = self.desired_angle_with_pivot(
            current_pos,
            current_angle,
            goal_pos,
            self.is_braking(),
            pivot_radius,
        );

        self.set_flag(FLAG_SLIDING_INTO_PLACE, false);
        if self.is_ultra_accurate() {
            let slide_threshold = desired_speed * self.template.ultra_accurate_slide_factor;
            if (goal_pos.x - current_pos.x).abs() <= slide_threshold
                && (goal_pos.y - current_pos.y).abs() <= slide_threshold
            {
                // C++ Locomotor.cpp:2356-2360: override force direction toward goal,
                // don't turn (TURN_NONE). We return desired_angle pointing at goal
                // so the caller advances toward it, and set sliding flag so
                // step_angle skips rotation.
                let dx = goal_pos.x - current_pos.x;
                let dy = goal_pos.y - current_pos.y;
                let len = (dx * dx + dy * dy).sqrt();
                if len > 0.001 {
                    desired_angle = dy.atan2(dx);
                }
                self.set_flag(FLAG_SLIDING_INTO_PLACE, true);
            }
        }

        // C++ Locomotor.cpp:2363-2366: rotateTowardsPosition only if not sliding
        // (handled by step_angle in the caller via sliding_into_place concept;
        // we encode it by returning the angle diff = 0 for ultra_accurate slides)

        // C++ OTHER retains desiredSpeed while turning; unlike LEGS_TWO,
        // it has no angle coefficient. Its force direction was copied before
        // rotateTowardsPosition, except when an ultra-accurate slide replaces it.
        // C++ Locomotor.cpp:2368-2374: uses minSpeed, not 0.0
        if !self.no_slow_down_approaching_dest() {
            let slow_down_dist = Self::calc_slow_down_dist(
                current_speed,
                self.template.min_speed,
                self.get_braking(),
            );
            if on_path_dist_to_goal < slow_down_dist {
                goal_speed = self.template.min_speed;
            }
        }

        // C++ Locomotor.cpp:2380-2401: maintain goal speed
        // C++ clamps accelForce to mass * speedDelta to avoid overshooting.
        let speed_delta = goal_speed - current_speed;
        let acceleration = if speed_delta == 0.0 {
            0.0
        } else if speed_delta > 0.0 {
            max_acceleration
        } else {
            -self.get_braking()
        };
        // C++ compares mass * acceleration with mass * speedDelta before
        // applying the force. Cap the equivalent acceleration here so even
        // the default LOCO_BIGNUM braking cannot reverse the velocity.
        let acceleration = if acceleration.abs() > speed_delta.abs() {
            speed_delta
        } else {
            acceleration
        };

        (current_pos, desired_angle, acceleration)
    }
}

#[cfg(test)]
mod owned_infantry_wander_tests {
    use super::*;

    fn locomotor(offset: Real, increasing: bool) -> Locomotor {
        let mut template = LocomotorTemplate::new_infantry("OwnedWander".into());
        template.max_speed = 3.0;
        template.acceleration = 0.1;
        template.wander_width_factor = 1.0;
        // No constructor RNG/clock publication: these are decoded state fields.
        Locomotor::new_with_initial_conditions(Arc::new(template), offset, 0.1, increasing, 0)
    }

    fn step(loco: &mut Locomotor, speed: Real) -> (Coord3D, Real, Real) {
        loco.move_towards_position_legs_with_penalty(
            Coord3D::ZERO,
            0.0,
            Coord3D::new(100.0, 0.0, 0.0),
            100.0,
            3.0,
            speed,
            BodyDamageType::Pristine,
            99.0,
            BodyDamageType::ReallyDamaged,
        )
    }

    #[test]
    fn wander_reverses_after_crossing_limit_without_clamping_offset() {
        let limit = std::f32::consts::PI / 8.0;
        let mut loco = locomotor(limit - 0.01, true);
        let (_, angle, _) = step(&mut loco, 1.0);
        assert!((angle - (limit + 0.09)).abs() < 0.00001);
        assert!(!loco.is_offset_increasing());
        let (_, angle, _) = step(&mut loco, 1.0);
        assert!((angle - (limit - 0.01)).abs() < 0.00001);
        assert!(!loco.is_offset_increasing());
        // The negative boundary also flips only after exceeding the limit.
        loco.angle_offset = -limit + 0.01;
        let (_, angle, _) = step(&mut loco, 1.0);
        assert!((angle - (-limit - 0.09)).abs() < 0.00001);
        assert!(loco.is_offset_increasing());
    }

    #[test]
    fn decoded_wander_continues_independently_and_does_not_advance_at_rest() {
        let mut a = locomotor(0.2, true);
        let mut b = locomotor(-0.3, false);
        let mut expected = a.clone();
        step(&mut b, 2.0);
        assert_eq!(step(&mut a, 1.0), step(&mut expected, 1.0));
        let before = a.angle_offset;
        let direction = a.is_offset_increasing();
        step(&mut a, 0.0);
        assert_eq!(a.angle_offset, before);
        assert_eq!(a.is_offset_increasing(), direction);
    }

    #[test]
    fn infantry_aims_from_center_even_with_authored_pivot() {
        let mut loco = locomotor(0.0, true);
        Arc::make_mut(&mut loco.template).wander_width_factor = 0.0;
        Arc::make_mut(&mut loco.template).turn_pivot_offset = 1.0;
        let (_, angle, _) = loco.move_towards_position_legs_with_penalty(
            Coord3D::ZERO,
            0.0,
            Coord3D::new(100.0, 100.0, 0.0),
            100.0,
            3.0,
            0.0,
            BodyDamageType::Pristine,
            99.0,
            BodyDamageType::ReallyDamaged,
        );
        assert!((angle - std::f32::consts::FRAC_PI_4).abs() < 0.00001);
    }
    #[test]
    fn pivot_rotates_complete_transform_about_geometry_radius() {
        let mut loco = locomotor(0.0, false);
        Arc::make_mut(&mut loco.template).turn_pivot_offset = 0.5;
        let matrix = glam::Mat4::from_translation(glam::Vec3::new(10.0, 20.0, 3.0))
            * glam::Mat4::from_rotation_x(0.3)
            * glam::Mat4::from_scale(glam::Vec3::new(2.0, 3.0, 4.0));
        let (actual, turning) =
            loco.owned_pivot_rotation(matrix, 8.0, 0.0, Coord3D::new(14.0, 100.0, 3.0), 0.1);
        let pivot = glam::Vec3::new(14.0, 20.0, 0.0);
        let expected = glam::Mat4::from_translation(pivot)
            * glam::Mat4::from_rotation_z(0.1)
            * glam::Mat4::from_translation(-pivot)
            * matrix;
        assert!(actual.abs_diff_eq(expected, 0.00001));
        assert_eq!(turning, 1);
        assert_ne!(actual.w_axis.x, matrix.w_axis.x);
        assert_ne!(actual.w_axis.y, matrix.w_axis.y);
        assert_eq!(actual.w_axis.z, 3.0);
        assert!((actual.x_axis.length() - 2.0).abs() < 0.00001);
        assert!((actual.y_axis.length() - 3.0).abs() < 0.00001);
        assert!((actual.z_axis.length() - 4.0).abs() < 0.00001);
    }

    #[test]
    fn pivot_twitch_threshold_keeps_transform_and_small_turn_reports_none() {
        let mut loco = locomotor(0.0, false);
        Arc::make_mut(&mut loco.template).turn_pivot_offset = -0.5;
        let matrix = glam::Mat4::from_translation(glam::Vec3::new(10.0, 20.0, 3.0));
        assert_eq!(
            loco.owned_pivot_rotation(matrix, 8.0, 0.0, Coord3D::new(6.05, 20.05, 3.0), 0.1),
            (matrix, 0)
        );
        let goal = Coord3D::new(
            6.0 + 100.0 * 0.05_f32.cos(),
            20.0 + 100.0 * 0.05_f32.sin(),
            3.0,
        );
        let (actual, turning) = loco.owned_pivot_rotation(matrix, 8.0, 0.0, goal, 0.1);
        assert_eq!(turning, 0);
        assert!(actual.abs_diff_eq(
            glam::Mat4::from_translation(glam::Vec3::new(6.0, 20.0, 0.0))
                * glam::Mat4::from_rotation_z(0.05)
                * glam::Mat4::from_translation(glam::Vec3::new(-6.0, -20.0, 0.0))
                * matrix,
            0.00001
        ));
    }
}
