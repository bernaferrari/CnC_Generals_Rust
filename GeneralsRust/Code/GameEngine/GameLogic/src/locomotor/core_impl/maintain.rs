/// Result of C++ `Locomotor::fixInvalidPosition` (Locomotor.cpp:1528-1560).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InvalidPositionFix {
    pub correction: Coord3D,
    pub extra_push: Option<Coord3D>,
}

impl Locomotor {
    fn begin_maintenance_at(&mut self, current_pos: Coord3D, frame: u32) {
        if !self.get_flag(FLAG_MAINTAIN_POS_VALID) {
            self.maintain_pos = current_pos;
            self.set_flag(FLAG_MAINTAIN_POS_VALID, true);
        }
        self.donut_timer =
            frame.wrapping_add((DONUT_TIME_DELAY_SECONDS * LOGICFRAMES_PER_SECOND as Real) as u32);
        self.set_flag(FLAG_IS_BRAKING, false);
    }

    /// Locomotor.cpp:2412–2477 and 2579–2588 operate on actual Physics,
    /// not a desired-speed approximation. Ground appearances share this stop.
    pub(crate) fn maintain_ground_with_physics_at(
        &mut self,
        position: Coord3D,
        frame: u32,
        physics: &mut dyn crate::modules::PhysicsBehavior,
    ) -> Result<bool, String> {
        if !matches!(
            self.template.appearance,
            LocomotorAppearance::LegsTwo | LocomotorAppearance::Other
        ) || self.template.behavior_z != LocomotorBehaviorZ::NoZMotiveForce
        {
            return Err("ground maintenance requires TWO_LEGS/OTHER and NO_Z_MOTIVE_FORCE".into());
        }
        let motive = physics.is_motive_at(frame)?;
        self.begin_maintenance_at(position, frame);
        physics.set_turning(0);
        if motive {
            physics.scrub_velocity_2d(0.0);
        }
        Ok(self.template.appearance == LocomotorAppearance::Other)
    }
    // ========================================================================
    // MISSING METHODS — Ported from C++ Locomotor.cpp
    // ========================================================================

    /// Set physics options on leftover PhysicsState (signature kept for callers).
    /// Live path uses [`Self::apply_physics_options`].
    pub fn set_physics_options(&self, physics: &mut PhysicsState) {
        let extra = self.ultra_accurate_extra_friction();
        physics.friction = extra;
        physics.allow_motive_force_while_airborne = self.template.allow_motive_force_while_airborne;
        let _ = physics;
    }

    /// Matches C++ Locomotor::setPhysicsOptions (Locomotor.cpp:911-926).
    pub fn apply_physics_options(&self, physics: &mut dyn crate::modules::PhysicsBehavior) {
        physics.set_extra_friction(self.ultra_accurate_extra_friction());
        physics.set_allow_airborne_friction(self.template.apply_2d_friction_when_airborne);
        physics.set_stick_to_ground(self.template.stick_to_ground);
    }

    fn ultra_accurate_extra_friction(&self) -> Real {
        const EXTRA_FRIC: Real = 0.5;
        if self.is_ultra_accurate() {
            self.template.extra_2d_friction + EXTRA_FRIC
        } else {
            self.template.extra_2d_friction
        }
    }

    /// Rotate unit towards a desired angle without translating.
    /// Matches C++ Locomotor::locoUpdate_moveTowardsAngle (Locomotor.cpp:847-898)
    ///
    /// Returns `(desired_angle, accel_z)` where `desired_angle` is the new heading
    /// and `accel_z` is the Z-axis force to apply (for handleBehaviorZ parity).
    pub fn loco_update_move_towards_angle(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_angle: Real,
        current_speed: Real,
        condition: BodyDamageType,
        delta_time: Real,
    ) -> (Coord3D, Real, Real) {
        let (pos, angle, speed, _z_accel) = self.loco_update_move_towards_angle_with_pivot(
            current_pos,
            current_angle,
            goal_angle,
            current_speed,
            condition,
            delta_time,
            0.0,
        );
        (pos, angle, speed)
    }

    /// C++ `Locomotor::locoUpdate_moveTowardsAngle` (`Locomotor.cpp:866-896`):
    /// returns `(new_pos, new_angle, forward_speed, z_accel)` so the `minSpeed == 0`
    /// rotate-in-place branch applies pivot displacement (`rotateObjAroundLocoPivot`)
    /// and reports Z-lift separately from horizontal forward speed.
    pub fn loco_update_move_towards_angle_with_pivot(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_angle: Real,
        current_speed: Real,
        condition: BodyDamageType,
        delta_time: Real,
        pivot_radius: Real,
    ) -> (Coord3D, Real, Real, Real) {
        self.set_flag(FLAG_MAINTAIN_POS_VALID, false);
        // C++ rotateTowardsPosition uses full maxTurnRate when minSpeed==0 (Locomotor.cpp:887-895).
        self.wheeled_turn_factor = 1.0;

        let min_speed = self.template.min_speed;
        if min_speed > 0.0 {
            // Can't stay still — move at min_speed toward goal_angle
            let dist = min_speed * 2.0;
            let desired_pos = Coord3D::new(
                current_pos.x + goal_angle.cos() * dist,
                current_pos.y + goal_angle.sin() * dist,
                current_pos.z,
            );
            // C++ Locomotor.cpp:866-878: pass onPathDistToGoal = 99999.0 so the
            // near-destination slow-down / IS_BRAKING branch does not trigger.
            let (new_pos, new_angle, new_speed) = self.loco_update_move_towards_position(
                current_pos,
                current_angle,
                current_speed,
                desired_pos,
                99999.0,
                min_speed,
                condition,
                delta_time,
                false,
                None,
                None,
            );
            return (new_pos, new_angle, new_speed, 0.0);
        }

        // C++ Locomotor.cpp:887-896: rotate around loco pivot + handleBehaviorZ.
        // Forward speed is untouched; Z lift is returned separately.
        let new_angle = self.step_angle(current_angle, goal_angle, condition, delta_time);
        let new_pos = if self.template.turn_pivot_offset.abs() > 0.0001
            && !self.is_braking()
            && pivot_radius > 0.0
        {
            let arm = self.template.turn_pivot_offset * pivot_radius;
            let pivot_x = current_pos.x + current_angle.cos() * arm;
            let pivot_y = current_pos.y + current_angle.sin() * arm;
            Coord3D::new(
                pivot_x - new_angle.cos() * arm,
                pivot_y - new_angle.sin() * arm,
                current_pos.z,
            )
        } else {
            current_pos
        };
        let z_accel = self.compute_z_force(new_pos, new_pos, condition);
        (new_pos, new_angle, current_speed, z_accel)
    }

    /// Infantry wander variant of moveTowardsPosition.
    /// Matches C++ Locomotor::moveTowardsPositionLegsWander (Locomotor.cpp lines ~1594-1687
    /// with wander logic inlined).
    ///
    /// This is the same as `move_towards_position_legs_physics` but with explicit
    /// position/speed parameters for the wander use case.
    pub fn move_towards_position_legs_wander(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        on_path_dist_to_goal: Real,
        desired_speed: Real,
        current_speed: Real,
        condition: BodyDamageType,
    ) -> (Coord3D, Real, Real) {
        // Same as regular legs physics — wander is already integrated into
        // move_towards_position_legs_physics via the wander_width_factor check.
        self.move_towards_position_legs_physics(
            current_pos,
            current_angle,
            goal_pos,
            on_path_dist_to_goal,
            desired_speed,
            current_speed,
            condition,
            0.0,
        )
    }

    /// Fix units stuck in invalid terrain by applying a correction force.
    /// Returns the motive correction (and optional extra push) if applied.
    /// Matches C++ Locomotor::fixInvalidPosition (Locomotor.cpp:1500-1564).
    pub fn fix_invalid_position(
        &self,
        current_pos: Coord3D,
        velocity: Coord3D,
        mass: Real,
        is_dozer: bool,
        layer: crate::common::PathfindLayerEnum,
    ) -> Option<InvalidPositionFix> {
        self.fix_invalid_position_with(is_dozer, current_pos, velocity, mass, |pos| {
            self.valid_movement_terrain_at(layer, pos)
        })
    }

    /// C++ `fixInvalidPosition` core (Locomotor.cpp:1502-1562) with injected cell validity.
    pub fn fix_invalid_position_with(
        &self,
        is_dozer: bool,
        current_pos: Coord3D,
        velocity: Coord3D,
        mass: Real,
        is_valid: impl Fn(Coord3D) -> bool,
    ) -> Option<InvalidPositionFix> {
        // C++ Locomotor.cpp:1502-1504 — KINDOF_DOZER is never shoved.
        if is_dozer {
            return None;
        }

        let mut dx_acc: Real = 0.0;
        let mut dy_acc: Real = 0.0;
        for j in -1i32..=1 {
            for i in -1i32..=1 {
                let check = Coord3D::new(
                    current_pos.x + (i as Real) * PATHFIND_CELL_SIZE_F,
                    current_pos.y + (j as Real) * PATHFIND_CELL_SIZE_F,
                    current_pos.z,
                );
                if !is_valid(check) {
                    if i < 0 {
                        dx_acc += 1.0;
                    }
                    if i > 0 {
                        dx_acc -= 1.0;
                    }
                    if j < 0 {
                        dy_acc += 1.0;
                    }
                    if j > 0 {
                        dy_acc -= 1.0;
                    }
                }
            }
        }
        if dx_acc == 0.0 && dy_acc == 0.0 {
            return None;
        }

        let correction = Coord3D::new(dx_acc * mass / 5.0, dy_acc * mass / 5.0, 0.0);
        let mut correction_normalized = correction;
        let len = (correction_normalized.x * correction_normalized.x
            + correction_normalized.y * correction_normalized.y)
            .sqrt();
        if len > 0.0001 {
            correction_normalized.x /= len;
            correction_normalized.y /= len;
        }
        let dot = velocity.x * correction_normalized.x + velocity.y * correction_normalized.y;
        // C++ Locomotor.cpp:1542-1544 — already leaving the invalid cell.
        if dot > 0.25 {
            return None;
        }
        let extra_push = if dot < 0.0 {
            let mag = (-dot).sqrt();
            Some(Coord3D::new(
                correction_normalized.x * mag * mass,
                correction_normalized.y * mag * mass,
                0.0,
            ))
        } else {
            None
        };
        Some(InvalidPositionFix {
            correction,
            extra_push,
        })
    }

    /// C++ `Pathfinder::validMovementTerrain` for this locomotor's surfaces.
    /// Missing pathfinder fail-opens (treat as valid) so tests without a map still move.
    pub fn valid_movement_terrain_at(
        &self,
        layer: crate::common::PathfindLayerEnum,
        pos: Coord3D,
    ) -> bool {
        let ai_store = crate::ai::the_ai();
        let Some(ai) = ai_store.read().ok() else {
            return true;
        };
        let Some(pathfinder) = ai.pathfinder() else {
            return true;
        };
        let Ok(pf) = pathfinder.read() else {
            return true;
        };
        let set = LocomotorSet::from_surfaces(self.template.surfaces);
        let astar_layer = generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32);
        pf.valid_movement_terrain(astar_layer, &set, &pos)
    }

    /// Start a new move — reset only the donut timer.
    /// Matches C++ Locomotor::startMove (Locomotor.cpp:761-765).
    pub fn start_move(&mut self) {
        self.donut_timer = TheGameLogic::get_frame()
            + (DONUT_TIME_DELAY_SECONDS * LOGICFRAMES_PER_SECOND as Real) as u32;
    }

    /// Get terrain/water surface height at a 2D point.
    /// Matches C++ Locomotor::getSurfaceHtAtPt (Locomotor.cpp:2007-2019)
    pub fn get_surface_ht_at_pt(&self, x: Real, y: Real) -> Real {
        TheTerrainLogic::get()
            .map(|terrain| {
                let mut water_z = 0.0;
                let mut terrain_z = 0.0;
                if terrain.is_underwater(x, y, Some(&mut water_z), Some(&mut terrain_z)) {
                    water_z
                } else {
                    terrain_z
                }
            })
            .unwrap_or(0.0)
    }

    /// Calculate lift force to use at a given point for aircraft.
    /// Matches C++ Locomotor::calcLiftToUseAtPt (Locomotor.cpp:2022-2110)
    pub fn calc_lift_to_use_at_pt(
        &self,
        cur_z: Real,
        _surface_at_pt: Real,
        preferred_height: Real,
        vel_z: Real,
        condition: BodyDamageType,
        gravity: Real,
    ) -> Real {
        let max_gross_lift = self.get_max_lift(condition);
        let max_net_lift = (max_gross_lift + gravity).max(0.0);

        let max_accel = if self.is_ultra_accurate() {
            if vel_z < 0.0 {
                2.0 * max_net_lift
            } else {
                -2.0 * max_net_lift
            }
        } else if vel_z < 0.0 {
            max_net_lift
        } else {
            gravity
        };

        const TINY_ACCEL: Real = 0.001;
        let desired_accel = if max_accel.abs() > TINY_ACCEL {
            let delta_z = preferred_height - cur_z;
            let brake_dist = vel_z * vel_z / max_accel.abs();

            if brake_dist.abs() > delta_z.abs() {
                max_accel
            } else if vel_z.abs() > self.template.speed_limit_z {
                self.template.speed_limit_z - vel_z
            } else {
                2.0 * (delta_z - vel_z)
            }
        } else {
            0.0
        };

        let mut lift_to_use = desired_accel - gravity;

        if self.is_ultra_accurate() {
            const UP_FACTOR: Real = 3.0;
            if lift_to_use > UP_FACTOR * max_gross_lift {
                lift_to_use = UP_FACTOR * max_gross_lift;
            } else if lift_to_use < -max_gross_lift {
                lift_to_use = -max_gross_lift;
            }
        } else {
            if lift_to_use > max_gross_lift {
                lift_to_use = max_gross_lift;
            } else if lift_to_use < 0.0 {
                lift_to_use = 0.0;
            }
        }

        lift_to_use
    }

    /// Calculate minimum turn radius at a given speed.
    /// Matches C++ Locomotor::calcMinTurnRadius (Locomotor.cpp:1567-1590)
    /// C++ version: minTurnRadius = minSpeed / maxTurnRate
    pub fn calc_min_turn_radius_at_speed(&self, speed: Real, condition: BodyDamageType) -> Real {
        let max_turn_rate = self.get_max_turn_rate(condition);
        if max_turn_rate > 0.0 {
            speed / max_turn_rate
        } else {
            f32::INFINITY
        }
    }

    /// Rotate to face a target position — returns the relative angle turned.
    /// Matches C++ Locomotor::rotateTowardsPosition (Locomotor.cpp:901-908)
    pub fn rotate_towards_position(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        condition: BodyDamageType,
        bounding_circle_radius: Real,
    ) -> Real {
        let turn_rate = self.get_max_turn_rate(condition);
        self.rotate_obj_around_loco_pivot(
            current_pos,
            current_angle,
            goal_pos,
            turn_rate,
            bounding_circle_radius,
        )
    }

    /// Rotate object around its locomotor pivot point.
    /// Returns the relative angle difference.
    /// Matches C++ Locomotor::rotateObjAroundLocoPivot (Locomotor.cpp:2113-2189)
    pub fn rotate_obj_around_loco_pivot(
        &mut self,
        current_pos: Coord3D,
        current_angle: Real,
        goal_pos: Coord3D,
        max_turn_rate: Real,
        bounding_circle_radius: Real,
    ) -> Real {
        let mut offset = self.template.turn_pivot_offset;
        if self.is_braking() {
            offset = 0.0;
        }

        if offset.abs() > 0.0001 {
            let turn_point_offset = offset * bounding_circle_radius;
            let dir_x = current_angle.cos();
            let dir_y = current_angle.sin();
            let turn_x = current_pos.x + dir_x * turn_point_offset;
            let turn_y = current_pos.y + dir_y * turn_point_offset;
            let dx = goal_pos.x - turn_x;
            let dy = goal_pos.y - turn_y;

            if dx.abs() < 0.1 && dy.abs() < 0.1 {
                return 0.0;
            }

            let desired_angle = dy.atan2(dx);
            let amount = Self::std_angle_diff(desired_angle, current_angle);
            let clamped = amount.clamp(-max_turn_rate, max_turn_rate);
            clamped
        } else {
            let desired_angle = (goal_pos.y - current_pos.y).atan2(goal_pos.x - current_pos.x);
            let amount = Self::std_angle_diff(desired_angle, current_angle);
            amount.clamp(-max_turn_rate, max_turn_rate)
        }
    }

    /// Compute Z-axis force for a movement step using compute_z_target.
    /// Helper for move_towards_angle and other methods.

    /// Compute Z-axis force for a movement step using compute_z_target.
    /// Helper for move_towards_angle and other methods.
    fn compute_z_force(
        &self,
        current: Coord3D,
        target: Coord3D,
        _condition: BodyDamageType,
    ) -> Real {
        if let Some(z_target) = self.compute_z_target(current, target) {
            let delta = z_target - current.z;
            let max_z_speed = self.template.speed_limit_z.max(0.0);
            if max_z_speed > 0.0 {
                delta.signum() * max_z_speed.min(delta.abs())
            } else {
                delta
            }
        } else {
            0.0
        }
    }
}
