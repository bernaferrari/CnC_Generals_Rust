use generals_game_domain::math::PortableMath as _;
use super::*;
use generals_sim::world_rules::MotionRules;

struct GroundDrive {
    pace: f32,
    acceleration: f32,
    braking: f32,
}

impl Object {
    /// Until the locomotor is bound, a ground order has ordinary land access.
    pub(in crate::game_logic) fn ground_surfaces(&self) -> u32 {
        match self.motion.locomotor.locomotor_surfaces {
            0 => generals_sim::pathfinding::SURFACE_GROUND,
            surfaces => surfaces,
        }
    }


    /// Turning about an axle and driving both move the chassis center.
    pub(in crate::game_logic) fn checks_ground_path(&self, frame: u32) -> bool {
        self.motion.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            && !self.motion.navigation.allow_invalid_position
            && frame >= self.motion.collision.ignore_collisions_until_frame
            && (self.road_chassis() || self.motion.locomotor.loco_appearance == LocomotorAppearance::LegsTwo)
    }

    /// C++ rotateObjAroundLocoPivot / rotateTowardsPosition.
    pub fn rotate_towards_position(
        &mut self,
        goal: glam::Vec3,
        dt: f32,
    ) -> (PhysicsTurningType, f32) {
        self.rotate_obj_around_loco_pivot_with_effects(
            goal,
            self.maximum_towards_turn(dt, MotionRules::default()),
            0,
            &mut Default::default(),
        )
    }

    /// Tune straight and angular speed together to preserve turning radius.
    /// Reserve enough force for both pickup and braking within the traffic
    /// reaction window. Preserve the authored pace for less responsive
    /// vehicles and never write a derived rate back into the saved stats.
    fn ground_drive(&self, rules: MotionRules) -> GroundDrive {
        const MAX_PACE: f32 = 2.;
        let authored = GroundDrive {
            pace: 1.,
            acceleration: self.effective_acceleration(),
            braking: self.braking_rate(),
        };
        let top = self.movement.max_speed;
        if !rules.enhanced()
            || self.motion.locomotor.ultra_accurate
            || self.transit.contained_by.is_some()
            || top.is_nan()
            || top <= 0.
        {
            return authored;
        }
        let size = (self.geometry_info().major_radius / 14.).clamp(0.7, 1.5);
        let (start, stop) = match self.motion.locomotor.loco_appearance {
            LocomotorAppearance::Treads => (0.75 * size, 0.38 * size),
            LocomotorAppearance::WheelsFour => (0.6 * size, 0.4 * size),
            LocomotorAppearance::Motorcycle => (0.5, 0.35),
            LocomotorAppearance::LegsTwo => (
                0.22 + 0.28 * crate::game_logic::gunnery::noise(self.id.0, 31),
                0.22,
            ),
            _ => return authored,
        };
        const RESPONSE_SECONDS: f32 = 0.4;
        let available = authored.acceleration.min(authored.braking) * RESPONSE_SECONDS;
        let pace = (available / top).clamp(1., MAX_PACE);
        // Required force grows with v² for a given stopping distance.
        let force_scale = pace * pace;
        GroundDrive {
            pace,
            acceleration: authored.acceleration.min(top * force_scale / start),
            braking: authored.braking.min(top * force_scale / stop),
        }
    }

    pub(in crate::game_logic) fn drive_limits(&self, rules: MotionRules) -> (f32, f32, f32) {
        let drive = self.ground_drive(rules);
        (self.effective_max_speed() * drive.pace, drive.acceleration, drive.braking)
    }

    pub(in crate::game_logic) fn march_speed(&self, rules: MotionRules) -> f32 {
        self.effective_max_speed() * self.ground_drive(rules).pace
    }

    pub(in crate::game_logic) fn march_turn_rate(&self, rules: MotionRules) -> f32 {
        self.effective_turn_rate() * self.ground_drive(rules).pace
    }

    fn maximum_towards_turn(&self, dt: f32, rules: MotionRules) -> f32 {
        let mut max_turn = self.march_turn_rate(rules) * dt;
        if matches!(
            self.motion.locomotor.loco_appearance,
            LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
        ) {
            max_turn *= self.wheeled_turn_factor_for(rules);
        }
        max_turn
    }

    /// Magnitude in world units per second squared. Keep the authored sign
    /// for loading and saving. The speed gap determines the force direction.
    pub(in crate::game_logic) fn braking_rate(&self) -> f32 {
        self.motion.locomotor.braking.abs()
    }

    /// Acceleration and braking magnitudes in world units per second squared.
    pub(in crate::game_logic) fn heft(&self, rules: MotionRules) -> (f32, f32) {
        let rates = self.ground_drive(rules);
        (rates.acceleration, rates.braking)
    }

    /// Share of the authored turn rate for a turn of `left` radians: a tracked
    /// hull swings slower than its tracks could and settles onto its heading.
    pub(in crate::game_logic) fn swing(&self, rules: MotionRules, left: f32) -> f32 {
        let rate = self.effective_turn_rate();
        if !rules.enhanced() || self.motion.locomotor.ultra_accurate || rate <= 0. || self.motion.locomotor.loco_appearance != LocomotorAppearance::Treads {
            return 1.;
        }
        let limit = 2.5f32.min((9. * left.abs()).max(0.6));
        (limit / rate).min(1.)
    }

    /// Tracks need a moment to bring a hull round: share of the turn rate
    /// for the next tick, from how fast it turned in the last one.
    pub(in crate::game_logic) fn wind_up(&self, rules: MotionRules, left: f32, frame: u32, dt: f32) -> f32 {
        const GAIN: f32 = 7.;
        let pace = self.ground_drive(rules).pace;
        let rate = self.effective_turn_rate() * pace * self.swing(rules, left);
        if !rules.enhanced() || self.motion.locomotor.ultra_accurate || rate <= 0. || self.motion.locomotor.loco_appearance != LocomotorAppearance::Treads {
            return 1.;
        }
        let was = if frame <= self.motion.blocking.spin.0 + 1 { self.motion.blocking.spin.1 * left.signum() } else { 0. };
        let gain = GAIN * pace * pace;
        ((was + gain * dt).max(0.3) / rate).min(1.)
    }

    /// C++ `Locomotor::setUltraAccurate` + `setPhysicsOptions`.
    pub fn set_ultra_accurate(&mut self, ultra: bool) {
        if self.motion.locomotor.ultra_accurate == ultra {
            return;
        }
        self.motion.locomotor.ultra_accurate = ultra;
        self.set_locomotor_physics_options();
    }

    /// C++ `Locomotor::setUsePreciseZPos` (PRECISE_Z_POS).
    pub fn set_precise_z_pos(&mut self, precise: bool) {
        if self.motion.locomotor.precise_z_pos == precise {
            return;
        }
        self.motion.locomotor.precise_z_pos = precise;
    }

    /// C++ `Locomotor::setAllowInvalidPosition` (ALLOW_INVALID_POSITION).
    pub fn set_allow_invalid_position(&mut self, allow: bool) {
        if self.motion.navigation.allow_invalid_position == allow {
            return;
        }
        self.motion.navigation.allow_invalid_position = allow;
    }

    /// C++ JetTaxi / JetTakeoffOrLanding / HeliTakeoffOrLanding /
    /// ChinookTakeoffOrLanding pair: `setUsePreciseZPos` + `setUltraAccurate`.
    pub fn set_precise_z_and_ultra_accurate(&mut self, enable: bool) {
        self.set_precise_z_pos(enable);
        self.set_ultra_accurate(enable);
    }

    fn wheeled_turn_factor_for(&self, rules: MotionRules) -> f32 {
        let turn_speed = self.wheeled_turn_speed_floor_for(rules);
        if turn_speed > 0.0 {
            (self.forward_speed_2d().abs() / turn_speed).min(1.0)
        } else {
            0.0
        }
    }

    /// C++ Locomotor::rotateObjAroundLocoPivot.
    pub fn rotate_obj_around_loco_pivot(
        &mut self,
        goal: glam::Vec3,
        max_turn_rate: f32,
    ) -> (PhysicsTurningType, f32) {
        self.rotate_obj_around_loco_pivot_with_effects(
            goal,
            max_turn_rate,
            0,
            &mut Default::default(),
        )
    }
    pub(crate) fn rotate_obj_around_loco_pivot_with_effects(
        &mut self,
        goal: glam::Vec3,
        max_turn_rate: f32,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> (PhysicsTurningType, f32) {
        let plan = self.plan_loco_pivot(goal, max_turn_rate);
        if let Some(transform) = plan.transform {
            self.set_transform_matrix_with_effects(transform, frame, effects);
        }
        if let Some(angle) = plan.orientation {
            self.set_orientation_with_effects(angle, effects);
        }
        self.motion.physics.physics_turning = plan.turning;
        (plan.turning, plan.relative)
    }
    /// C++ moveTowardsPositionTreads rotate-first facts (Locomotor.cpp:1164-1180):
    /// the pivot rotation runs BEFORE the speed modulation, so relAngle is
    /// measured from the turn pivot and dx/dy are sampled from the POST-rotation
    /// center. Returns (pivot-measured relAngle, post-rotation center XZ) for the
    /// rotation this frame's `max_turn_rate` would apply, without moving the object.
    /// With zero TurnPivotOffset (or while braking) the center never moves and the
    /// angle is center-measured, exactly the C++ zero-offset arm.
    pub(crate) fn plan_treads_rotate_first_facts(
        &self,
        goal: glam::Vec3,
        max_turn_rate: f32,
    ) -> (f32, glam::Vec2) {
        let plan = self.plan_loco_pivot(goal, max_turn_rate);
        let center = match plan.transform {
            // The product matrix translation is the rotated center: after
            // set_transform_matrix, get_position reads this same w_axis XZ.
            Some(transform) => glam::Vec2::new(transform.w_axis.x, transform.w_axis.z),
            None => {
                let pos = self.get_position();
                glam::Vec2::new(pos.x, pos.z)
            }
        };
        (plan.relative, center)
    }
    fn chassis_pivot_arm(&self) -> f32 {
        if self.motion.locomotor.is_braking || self.motion.locomotor.turn_pivot_offset == 0. {
            return 0.;
        }
        let shape = self.geometry_info();
        let radius = if shape.authored {
            shape.bounding_circle_radius()
        } else {
            self.display.selection_radius.max(1.)
        };
        self.motion.locomotor.turn_pivot_offset * radius
    }

    fn plan_loco_pivot(&self, goal: glam::Vec3, max_turn_rate: f32) -> PivotTurn {
        let angle = self.get_orientation();
        let turn_point = self.chassis_pivot_arm();
        let us = self.get_position();
        let (dx, dz, turn_pos) = if turn_point != 0. {
            let dir = self.unit_direction_vector_2d();
            let turn_pos =
                glam::Vec3::new(us.x + dir.x * turn_point, us.y, us.z + dir.y * turn_point);
            let dx = goal.x - turn_pos.x;
            let dz = goal.z - turn_pos.z;
            if dx.abs() < 0.1 && dz.abs() < 0.1 {
                return PivotTurn::unchanged();
            }
            (dx, dz, Some(turn_pos))
        } else {
            let dx = goal.x - us.x;
            let dz = goal.z - us.z;
            (dx, dz, None)
        };
        let desired = (-dz).p_atan2(dx);
        let mut amount = desired - angle;
        while amount > std::f32::consts::PI {
            amount -= std::f32::consts::TAU;
        }
        while amount < -std::f32::consts::PI {
            amount += std::f32::consts::TAU;
        }
        let rel = amount;
        let (amount, turning) = if amount > max_turn_rate {
            (max_turn_rate, PhysicsTurningType::TurnPositive)
        } else if amount < -max_turn_rate {
            (-max_turn_rate, PhysicsTurningType::TurnNegative)
        } else {
            (amount, PhysicsTurningType::TurnNone)
        };
        let (transform, orientation) = if let Some(tp) = turn_pos {
            // Preserve the existing validated Main Y-up handedness. C++
            // T(pivot)*Rz(amount)*T(-pivot)*oldMatrix maps to this Ry product.
            (
                Some(
                    glam::Mat4::from_translation(tp)
                        * glam::Mat4::from_rotation_y(amount)
                        * glam::Mat4::from_translation(-tp)
                        * self.get_transform_matrix(),
                ),
                None,
            )
        } else {
            (None, Some(angle + amount))
        };
        PivotTurn {
            transform,
            orientation,
            turning,
            relative: rel,
        }
    }

    /// Advance wander angle offset (legs).
    pub fn tick_wander_angle_offset(&mut self, actual_speed: f32) -> f32 {
        let decision = generals_sim::object::locomotor::evaluate_wander_angle_tick(
            generals_sim::object::locomotor::WanderAngleFacts {
                width_factor: self.motion.locomotor.wander_width_factor,
                angle_offset: self.motion.locomotor.wander_angle_offset,
                offset_increment: self.motion.locomotor.wander_offset_increment,
                offset_increasing: self.motion.locomotor.wander_offset_increasing,
            },
            actual_speed,
        );
        self.motion.locomotor.wander_angle_offset = decision.angle_offset;
        self.motion.locomotor.wander_offset_increment = decision.offset_increment;
        self.motion.locomotor.wander_offset_increasing = decision.offset_increasing;
        decision.applied_offset
    }

    /// C++ `Locomotor::handleBehaviorZ` (`Locomotor.cpp:2196-2323`).
    ///
    /// `ground_y` is surface height at object XZ (water when underwater).
    /// Returns true if needs constant calling.
    /// Explicit component surface input. Live controllers use the receiving
    /// World observation/continuation below; this method never selects terrain.
    pub fn handle_behavior_z(&mut self, surface_y: f32, goal_y: Option<f32>, frame: u32) -> bool {
        self.handle_behavior_z_with_highest_surface(surface_y, goal_y, surface_y, frame)
    }
    pub(crate) fn handle_behavior_z_with_highest_surface(
        &mut self,
        surface_y: f32,
        goal_y: Option<f32>,
        highest_surface: f32,
        frame: u32,
    ) -> bool {
        self.handle_behavior_z_with_highest_surface_and_effects(
            surface_y,
            goal_y,
            highest_surface,
            frame,
            &mut Default::default(),
        )
    }
    pub(crate) fn handle_behavior_z_with_highest_surface_and_effects(
        &mut self,
        surface_y: f32,
        goal_y: Option<f32>,
        highest_surface: f32,
        frame: u32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        let step = self.prepare_behavior_z(surface_y, goal_y, highest_surface, frame);
        if let Some(position) = step.position {
            self.set_position_with_effects(position, frame, effects)
        }
        step.requires_constant_calling
    }
    /// Original Locomotor::handleBehaviorZ. Kinematic branches return one
    /// owned position continuation; motive branches only admit source force.
    pub(in crate::game_logic) fn prepare_behavior_z(
        &mut self,
        surface_y: f32,
        goal_y: Option<f32>,
        highest_surface: f32,
        frame: u32,
    ) -> ZBehaviorStep {
        let mut position = None;
        let requires_constant_calling = match self.motion.locomotor.loco_behavior_z {
            LocomotorBehaviorZ::NoZMotiveForce => false,
            LocomotorBehaviorZ::SeaLevel => {
                if !self.is_held_disabled() {
                    let mut p = self.get_position();
                    p.y = surface_y;
                    position = Some(p)
                }
                true
            }
            LocomotorBehaviorZ::FixedSurfaceRelativeHeight
            | LocomotorBehaviorZ::RelativeToGroundAndBuildings => {
                let mut p = self.get_position();
                p.y = self.motion.locomotor.loco_preferred_height + surface_y;
                position = Some(p);
                true
            }
            LocomotorBehaviorZ::FixedAbsoluteHeight => {
                let mut p = self.get_position();
                p.y = self.motion.locomotor.loco_preferred_height;
                position = Some(p);
                true
            }
            LocomotorBehaviorZ::SurfaceRelativeHeight => {
                self.apply_surface_relative_lift(surface_y, goal_y, frame)
            }
            LocomotorBehaviorZ::SmoothRelativeToHighestLayer => {
                self.apply_surface_relative_lift(highest_surface, goal_y, frame)
            }
            LocomotorBehaviorZ::AbsoluteHeight => {
                self.apply_surface_relative_lift(0., goal_y, frame)
            }
        };
        ZBehaviorStep {
            requires_constant_calling,
            position,
        }
    }

    /// C++ `Z_SURFACE_RELATIVE_HEIGHT` / `Z_SMOOTH_RELATIVE_TO_HIGHEST_LAYER`
    /// lift residual (`Locomotor.cpp:2288-2317` / `:2248-2285`).
    fn apply_surface_relative_lift(
        &mut self,
        surface_y: f32,
        goal_y: Option<f32>,
        frame: u32,
    ) -> bool {
        // A source AI with no current locomotor has no motive controller.
        // Physics still admits gravity through its ordinary receiving owner.
        if self.motion.locomotor.selected_locomotor_definition.is_none() {
            return false;
        }

        if self.motion.locomotor.loco_preferred_height == 0.0 && !self.motion.locomotor.precise_z_pos {
            return true;
        }
        let p = self.get_position();
        // C++ Locomotor.cpp:2296-2300 / :2265-2267 — goal Z only when PRECISE_Z_POS.
        let mut preferred_raw = self.motion.locomotor.loco_preferred_height + surface_y;
        if self.motion.locomotor.precise_z_pos
            && let Some(gy) = goal_y
        {
            preferred_raw = gy;
        }
        let mut delta = preferred_raw - p.y;
        delta *= self.motion.locomotor.loco_preferred_height_damping;
        let preferred = p.y + delta;
        let lift = self.lift_per_tick_squared(p.y, preferred);
        if lift != 0.0 {
            let force = glam::Vec3::Y * (lift * self.physics_get_mass());
            self.apply_tick_motive_force(force, frame);
        }
        true
    }

    /// Appearance half of C++ maintainCurrentPosition. The driving locomotor
    /// applies altitude once, after this operation, using its current goal.
    pub(crate) fn loco_maintain_appearance(&mut self, dt: f32, frame: u32) -> bool {
        self.loco_maintain_appearance_with_effects(
            dt,
            frame,
            self.motion.surface.ground_height,
            &mut Default::default(),
        )
    }
    pub(in crate::game_logic) fn begin_loco_maintain_appearance(&mut self, frame: u32) {
        if !self.motion.locomotor.maintain_pos_valid {
            self.motion.locomotor.maintain_pos = Some(self.get_position());

            self.motion.locomotor.maintain_pos_valid = true;
        }
        // C++ Locomotor.cpp:2420-2421 — reset donut window and clear IS_BRAKING.
        self.start_move_at_frame(frame);
        self.motion.locomotor.is_braking = false;
        self.motion.physics.physics_turning = PhysicsTurningType::TurnNone;
    }
    pub(crate) fn loco_maintain_appearance_with_effects(
        &mut self,
        dt: f32,
        frame: u32,
        surface_y: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        self.begin_loco_maintain_appearance(frame);

        // Appearance-specific maintain.
        match self.motion.locomotor.loco_appearance {
            LocomotorAppearance::Wings => {
                // 2D circle only. C++ handleBehaviorZ runs after with
                // getSurfaceHtAtPt — not own altitude.
                self.maintain_position_wings_with_effects(dt.max(1.0 / 30.0), frame, effects);
                return true;
            }
            LocomotorAppearance::Thrust => {
                if let Some(m) = self.motion.locomotor.maintain_pos {
                    let spd = self.motion.locomotor.min_speed;
                    self.move_towards_thrust_with_status_and_effects(
                        ThrustGoal {
                            position: m,
                            path_distance: 0.0,
                            speed: spd,
                        },
                        frame,
                        self.motion.locomotor.is_braking,
                        surface_y,
                        effects,
                    );
                }
                return true;
            }
            LocomotorAppearance::Hover => {
                self.motion.physics.physics_turning = PhysicsTurningType::TurnNone;
                if self.is_motive(frame) {
                    // C++ maintainCurrentPositionHover (Locomotor.cpp:2527-2576):
                    // motive force along heading toward minSpeed. No vel scrub.
                    self.apply_hover_maintain_brake(frame);
                }
                return true;
            }
            _ => {}
        }

        // C++ Locomotor.cpp:2440-2470 & 2579-2588:
        // Legs/Climber/Wheels/Motorcycle/Treads/Other all forward to
        // maintainCurrentPositionOther, which scrubs horizontal velocity
        // regardless of BehaviorZ or Aircraft KindOf.
        // handleBehaviorZ runs afterwards and handles Z requiresConstantCalling.
        self.scrub_velocity_2d(0.0);

        matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Other)
    }

    /// C++ Locomotor.cpp:2420-2474: appearance, then altitude at maintainPos.
    pub fn loco_maintain_current_position(&mut self, ground_y: f32, dt: f32, frame: u32) -> bool {
        let appearance_needs_update = self.loco_maintain_appearance(dt, frame);
        let maintain_y = self.motion.locomotor.maintain_pos.map(|p| p.y);
        let needs_z = self.handle_behavior_z(ground_y, maintain_y, frame);
        appearance_needs_update || needs_z
    }

    /// C++ `AIUpdateInterface::chooseGoodLocomotorFromCurrentSet` (AIUpdate.cpp:833-872).
    pub(crate) fn choose_good_locomotor_from_current_set(
        &mut self,
        cell_type: generals_sim::pathfinding::PathfindCellType,
        store: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        if self.motion.locomotor.locomotor_set_names.iter().all(|name| name.is_empty())
            && self.thing.template.locomotion.authored_locomotor_sets.is_none()
        {
            let fallback = crate::game_logic::locomotor_bootstrap::locomotor_set_names_for_unit(
                &self.thing.template.name,
            );
            if fallback.iter().any(|name| !name.is_empty()) {
                self.motion.locomotor.locomotor_set_names = fallback;
            }
        }
        let acceptable =
            crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type(
                cell_type,
            );
        // Fast path: the active locomotor is already the first usable entry in
        // this set and supports `acceptable`, so `select_good_locomotor_name`
        // would select it and return unchanged without touching `LocomotorStore`.
        if self.motion.locomotor.selected_locomotor_definition.is_some()
            && (self.motion.locomotor.locomotor_surfaces & acceptable) != 0
            && let Some(cur) = self.motion.locomotor.cur_locomotor_name.as_deref()
            && !cur.is_empty()
            && self
                .motion.locomotor.locomotor_set_names
                .iter()
                .map(|raw| raw.trim())
                .find(|name| !name.is_empty() && !name.eq_ignore_ascii_case("none"))
                .is_some_and(|first| first.eq_ignore_ascii_case(cur))
        {
            return;
        }
        let Some(selection) = generals_sim::object::locomotor::select_good_locomotor_name(
            &self.motion.locomotor.locomotor_set_names,
            acceptable,
            self.motion.locomotor.cur_locomotor_name.as_deref(),
            crate::game_logic::object::LOCO_SURFACE_GROUND,
            |name| {
                crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(
                    store, name,
                )
                .map(|binding| binding.locomotor_surfaces)
            },
        ) else {
            return;
        };
        let name = selection.name;
        if self
            .motion.locomotor.cur_locomotor_name
            .as_deref()
            .is_some_and(|cur| cur.eq_ignore_ascii_case(&name))
            && self.motion.locomotor.selected_locomotor_definition.is_some()
        {
            return;
        }
        let Some(binding) =
            crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(store, &name)
        else {
            return;
        };
        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(self, &binding);
        self.motion.locomotor.cur_locomotor_name = Some(name);
        self.motion.locomotor.precise_z_pos = false;
        self.motion.locomotor.no_slow_down_as_approaching_dest = false;
        self.motion.locomotor.ultra_accurate = false;
        // C++ setUltraAccurate(FALSE) only clears the flag (Locomotor.h:333).
        // The owning doLocomotor applies physics options after blocked-frame
        // bookkeeping, and only if this selection left a current member.
    }

    /// C++ `Locomotor::moveTowardsPositionHover` OVER_WATER (Locomotor.cpp:1868-1886).
    pub fn apply_hover_over_water(&mut self, underwater: bool) {
        if !matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Hover) {
            if self.motion.surface.over_water {
                self.motion.surface.over_water = false;
                self.refresh_model_condition_bits();
            }
            return;
        }
        if self.motion.surface.over_water == underwater {
            return;
        }
        self.motion.surface.over_water = underwater;
        self.refresh_model_condition_bits();
    }

    /// C++ `AIUpdateInterface::needToRotate` (AIUpdate.cpp:1380-1403).
    pub fn need_to_rotate(&self) -> bool {
        generals_sim::object::locomotor::evaluate_need_to_rotate(
            self.motion.navigation.waiting_for_path,
            self.motion.locomotor.wander_width_factor,
            self.get_position(),
            self.movement.target_position,
            self.get_orientation(),
        )
    }

    /// C++ doLocomotor blocked-frame bookkeeping (AIUpdate.cpp:2116-2127).
    pub fn tick_do_locomotor_blocked_frames(&mut self) {
        // C++ doLocomotor (AIUpdate.cpp:2116-2125) only increments or zeroes.
        // The rotate reset to 1 lives in the collision scan, not here.
        let decision = generals_sim::object::locomotor::evaluate_blocked_frames(
            self.motion.blocking.is_blocked,
            self.motion.blocking.num_frames_blocked,
        );
        self.motion.blocking.num_frames_blocked = decision.blocked_frames;
        if decision.clear_blocked {
            self.motion.blocking.is_blocked = false;
        }
    }

    /// C++ doLocomotor desiredSpeed then bumpSpeedLimit cap
    /// (`AIUpdate.cpp:2144-2217`). Formation/team/column stamp
    /// `group_speed_factor` from AIGroup::getSpeed / FAST_AS_POSSIBLE.
    pub(crate) fn decide_do_locomotor_blocked_speed(
        &mut self,
        speed: f32,
    ) -> generals_sim::object::locomotor::BlockedSpeedDecision {
        let decision = generals_sim::object::locomotor::evaluate_do_locomotor_blocked_speed(
            generals_sim::object::locomotor::BlockedSpeedFacts {
                speed,
                group_speed_factor: self.motion.locomotor.group_speed_factor,
                blocked_frames: self.motion.blocking.num_frames_blocked,
                cur_max_blocked_speed: self.motion.blocking.cur_max_blocked_speed,
                bump_speed_limit: self.motion.blocking.bump_speed_limit,
            },
        );
        self.motion.blocking.bump_speed_limit = decision.bump_speed_limit;
        decision
    }

    pub fn apply_do_locomotor_blocked_speed(&mut self, speed: f32) -> f32 {
        self.decide_do_locomotor_blocked_speed(speed).speed
    }

    /// Wings/thrust hold the last waypoint by circling instead of `stop_moving`.
    pub fn holds_air_position_when_idle(&self) -> bool {
        matches!(
            self.motion.locomotor.loco_appearance,
            LocomotorAppearance::Wings | LocomotorAppearance::Thrust
        )
    }

    pub fn locomotor_definition(
        &self,
    ) -> Option<&generals_sim::object::locomotor_definition::LocomotorDefinition> {
        self.motion
            .locomotor
            .selected_locomotor_definition
            .as_deref()
    }

    pub fn allows_airborne_motive_force(&self) -> bool {
        self.locomotor_definition()
            .is_some_and(|definition| definition.allow_motive_force_while_airborne)
    }

    pub(crate) fn can_move_backward(&self) -> bool {
        self.locomotor_definition()
            .is_some_and(|definition| definition.can_move_backward)
    }

    pub fn ultra_accurate_slide_factor(&self) -> f32 {
        self.locomotor_definition()
            .map_or(0.0, |definition| definition.ultra_accurate_slide_factor)
    }

    /// C++ Locomotor::setPhysicsOptions.
    pub fn set_locomotor_physics_options(&mut self) {
        // C++ EXTRA_FRIC 0.5 when ULTRA_ACCURATE. Last-writer vs OCL/SlowDeath:
        // loco update overwrites extraFriction; debris/disabled skip this path
        // so authored ExtraFriction sticks (C++ those objects have no loco tick).
        if self.can_move()
            && self
                .life.slow_death
                .as_ref()
                .map(|s| !s.is_active())
                .unwrap_or(true)
        {
            let extra_2d_friction = self
                .locomotor_definition()
                .map_or(0.0, |definition| definition.extra_2d_friction);
            self.motion.physics_motion.extra_friction =
                generals_sim::physics_motion::PhysicsMotionState::locomotor_extra_friction(
                    extra_2d_friction,
                    self.motion.locomotor.ultra_accurate,
                );
        }
        self.motion.physics_motion.apply_friction_2d_when_airborne = self
            .locomotor_definition()
            .is_some_and(|definition| definition.apply_2d_friction_when_airborne);
        // C++ setStickToGround(getStickToGround()). The binding already wrote
        // the template flag. Do not force every infantry unit on.
        if self.is_kind_of(crate::game_logic::KindOf::Infantry) {
            if matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Other) {
                self.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
            }
        } else if self.is_kind_of(crate::game_logic::KindOf::Aircraft) {
            if matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Other) {
                self.motion.locomotor.loco_appearance = LocomotorAppearance::Wings;
            }
        } else if self.is_kind_of(crate::game_logic::KindOf::Vehicle)
            && matches!(
                self.motion.locomotor.loco_appearance,
                LocomotorAppearance::Other
            )
        {
            // Fail-closed: vehicles default treads-like (tanks common in host).
            self.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        }
    }

    pub(in crate::game_logic) fn prepare_wings_maintain(
        &mut self,
        frame: u32,
    ) -> Option<(glam::Vec3, f32)> {
        self.motion.physics.physics_turning = PhysicsTurningType::TurnNone;
        let course = self.wings_maintain_course(frame, self.is_above_terrain())?;
        self.movement.target_position = Some(course.0);
        Some(course)
    }

    /// Locomotor.cpp:2488–2524 projects the next circle point in the
    /// original horizontal plane. Host yaw is opposite that plane's angle.
    pub(in crate::game_logic) fn wings_maintain_course(
        &self,
        frame: u32,
        above_terrain: bool,
    ) -> Option<(glam::Vec3, f32)> {
        if !self.is_motive(frame) || !above_terrain {
            return None;
        }
        let maintain = self.motion.locomotor.maintain_pos?;
        let mut radius = self.motion.locomotor.circling_radius;
        if radius == 0.0 {
            radius = self.calc_min_turn_radius();
        }
        let us = self.get_position();
        let dx = maintain.x - us.x;
        let dz = maintain.z - us.z;
        let mut angle = if dx.abs() < 0.001 && dz.abs() < 0.001 {
            -self.get_orientation()
        } else {
            dz.p_atan2(dx)
        };
        let aim = std::f32::consts::PI - std::f32::consts::PI / 8.0;
        angle += aim.copysign(radius);
        let desired = maintain + glam::Vec3::new(angle.p_cos(), 0.0, angle.p_sin()) * radius.abs();
        Some((desired, self.motion.locomotor.min_speed))
    }

    /// C++ maintainCurrentPositionWings residual — circle around maintain pos.
    pub fn maintain_position_wings(&mut self, dt: f32, frame: u32) {
        self.maintain_position_wings_with_effects(dt, frame, &mut Default::default())
    }
    pub(crate) fn maintain_position_wings_with_effects(
        &mut self,
        dt: f32,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some((desired, spd)) = self.prepare_wings_maintain(frame) else {
            return;
        };
        self.rotate_obj_around_loco_pivot_with_effects(
            desired,
            self.maximum_towards_turn(dt, MotionRules::default()),
            frame,
            effects,
        );
        self.apply_forward_speed_force(spd, dt, frame);
        let mut p = self.get_position();
        p.x += self.movement.velocity.x * dt;
        p.z += self.movement.velocity.z * dt;
        self.set_position_with_effects(p, frame, effects);
        self.movement.target_position = None;
        // C++ maintainCurrentPositionWings is 2D circling only
        // (Locomotor.cpp:2488-2524). handleBehaviorZ uses terrain.
    }

    /// C++ `Locomotor::moveTowardsPositionThrust` (`Locomotor.cpp:1891-2004`).
    ///
    /// Leftover GameLogic `move_towards_position_thrust_physics` already has
    /// gravity-aware aim, MaxThrustAngle, and surface PreferredHeight; this
    /// live-host path ports those leftovers onto host Y-up + 3D motive force.
    pub fn move_towards_thrust(
        &mut self,
        goal: glam::Vec3,
        on_path_dist: f32,
        desired_speed: f32,
        _dt: f32,
        frame: u32,
    ) {
        self.move_towards_thrust_with_status_and_effects(
            ThrustGoal {
                position: goal,
                path_distance: on_path_dist,
                speed: desired_speed,
            },
            frame,
            self.motion.locomotor.is_braking,
            self.motion.surface.ground_height,
            &mut Default::default(),
        );
    }
    pub(crate) fn move_towards_thrust_with_status_and_effects(
        &mut self,
        target: ThrustGoal,
        frame: u32,
        braking_status: bool,
        surface_y: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let step =
            self.prepare_thrust_step(target, frame, braking_status, surface_y, None, effects);
        if let Some(reaction) = step.reaction {
            assert!(
                !reaction.has_tree_fx(),
                "registered Thrust orientation requires its receiving World"
            );
            self.finish_position_reaction_with_triggers(reaction, effects.pose_triggers);
        }
        self.finish_thrust_force(step.force, frame);
    }
    pub(in crate::game_logic) fn prepare_thrust_step(
        &mut self,
        target: ThrustGoal,
        frame: u32,
        braking_status: bool,
        surface_y: f32,
        trigger_position: Option<(i32, i32)>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> ThrustStep {
        let ThrustGoal {
            position: goal,
            path_distance: on_path_dist,
            speed: desired_speed,
        } = target;
        let mut reaction = None;
        // Main admits movement rates in seconds; source locomotor/Physics
        // arithmetic operates in 30Hz frames. Common MinSpeed is already raw
        // seconds (unlike Common Speed/Acceleration), so divide every actual
        // admitted host rate here, not in the shared profile binding.
        use generals_sim::time::LOGIC_FRAMES_PER_SECOND as FPS;
        let mut max_speed_frame = self.effective_max_speed() / FPS;
        let min_speed_frame = self.motion.locomotor.min_speed / FPS;
        let desired_speed_frame =
            (desired_speed / FPS).clamp(min_speed_frame, max_speed_frame.max(min_speed_frame));
        let mut desired_speed_frame = desired_speed_frame;
        let velocity_frame = self.velocity_per_tick();
        let forward = self.get_transform_matrix().x_axis.truncate();
        let actual_frame = velocity_frame.dot(forward);
        let braking_frame = self.braking_rate() / (FPS * FPS);
        if braking_frame > 0.0 && !self.motion.locomotor.no_slow_down_as_approaching_dest {
            let slow = calc_slow_down_dist(actual_frame, min_speed_frame, braking_frame);
            // AIUpdate already admitted getPathExtraDistance into this argument.
            if on_path_dist < slow {
                desired_speed_frame = min_speed_frame;
            }
        }
        let us = self.get_position();
        let mut local_goal = goal;
        if self.motion.locomotor.loco_preferred_height != 0.0 && !self.motion.locomotor.precise_z_pos {
            let preferred = self.motion.locomotor.loco_preferred_height + surface_y;
            local_goal.y = us.y + (preferred - us.y) * self.motion.locomotor.loco_preferred_height_damping;
        }
        let speed_delta_frame = desired_speed_frame - actual_frame;
        let max_accel_frame = if speed_delta_frame > 0.0 || braking_frame == 0.0 {
            self.effective_acceleration() / (FPS * FPS)
        } else {
            -braking_frame
        };
        let mut max_turn_frame = self.effective_turn_rate() / FPS;
        let desired_thrust = leftover_calc_direction_to_apply_thrust(
            us,
            velocity_frame,
            local_goal,
            max_accel_frame,
            forward,
            self.gravity_per_tick_squared(),
        );
        let max_thrust_angle = if max_turn_frame > 0.0 {
            self.motion.locomotor.max_thrust_angle
        } else {
            0.0
        };
        let (thrust_dir, thrust_angle) =
            leftover_try_to_rotate_vector3d(max_thrust_angle, forward, desired_thrust);
        if !thrust_vel_nearly_zero(velocity_frame.length()) {
            let mut desired = velocity_frame;
            let mut adjust = true;
            if braking_status {
                desired = goal - us;
                if thrust_vel_nearly_zero(desired.length_squared()) {
                    adjust = false;
                }
                max_turn_frame *= 3.0;
            }
            if adjust {
                let (actual, relative) =
                    leftover_try_to_rotate_vector3d(max_turn_frame, forward, desired);
                if relative != 0.0 {
                    // Reuse the source Matrix3D kernel. This involution is the
                    // existing source XYZ <-> Main XZY basis (no yaw-only path).
                    let basis = glam::Mat4::from_cols(
                        glam::Vec4::X,
                        glam::Vec4::Z,
                        glam::Vec4::Y,
                        glam::Vec4::W,
                    );
                    let source = generals_sim::combat::projectile_flight::build_transform_matrix(
                        basis.transform_point3(us),
                        basis.transform_vector3(actual),
                    );
                    let transform = basis * source * basis;
                    reaction = Some(if let Some(trigger_position) = trigger_position {
                        self.prepare_owned_transform_tree_reaction(
                            transform,
                            frame,
                            effects,
                            trigger_position,
                        )
                    } else {
                        self.prepare_transform_tree_reaction(transform, frame, effects)
                    });
                    self.sync_shock_up_from_transform();
                }
            }
        }
        let force = if speed_delta_frame != 0.0 || thrust_angle != 0.0 {
            if max_speed_frame <= 0.0 {
                max_speed_frame = 0.01;
            }
            Some((thrust_dir, max_accel_frame, max_speed_frame))
        } else {
            None
        };
        ThrustStep { reaction, force }
    }
    pub(in crate::game_logic) fn finish_owned_thrust_step(&mut self, step: ThrustStep, frame: u32) {
        self.finish_thrust_force(step.force, frame);
    }
    fn finish_thrust_force(&mut self, force: Option<(glam::Vec3, f32, f32)>, frame: u32) {
        if let Some((thrust_dir, max_accel_frame, max_speed_frame)) = force {
            let damping = (max_accel_frame / max_speed_frame).clamp(0., 1.);
            // Locomotor.cpp1989 rereads current velocity AFTER orientation.
            let accel_frame = thrust_dir * max_accel_frame - self.velocity_per_tick() * damping;
            let mass = self.physics_get_mass();
            // Multiply scalars first to preserve the missile steering trajectory.
            self.apply_motive_force(accel_frame * (generals_sim::time::LOGIC_FRAMES_PER_SECOND * mass), frame);
        }
    }

    /// C++ `Locomotor::maintainCurrentPositionHover` (Locomotor.cpp:2527-2576).
    /// Apply motive force along heading to close speedDelta; do not teleport vel.
    fn apply_hover_maintain_brake(&mut self, frame: u32) {
        use generals_sim::time::LOGIC_FRAMES_PER_SECOND as FPS;
        let min_speed = self.motion.locomotor.min_speed.max(1.0e-10);
        let actual = self.forward_speed_2d();
        let speed_delta = min_speed - actual;
        if speed_delta.abs() <= min_speed {
            return;
        }
        let mass = self.physics_get_mass();
        // C++ Locomotor.cpp:2534-2546: damage-conditioned maxAcceleration when speeding up,
        // -getBraking() when slowing down. Velocity is in units/sec and accel/braking are
        // in units/sec², so one 30Hz logic frame changes velocity by accel / FPS.
        let acceleration = if speed_delta > 0.0 {
            self.effective_acceleration()
        } else {
            -self.braking_rate()
        };
        let mut accel_force = mass * (acceleration / FPS);
        let max_force_needed = mass * speed_delta;
        if accel_force.abs() > max_force_needed.abs() {
            accel_force = max_force_needed;
        }
        let dir = self.unit_direction_vector_2d();
        self.apply_motive_force(
            glam::Vec3::new(accel_force * dir.x, 0.0, accel_force * dir.y),
            frame,
        );
        self.apply_horizontal_velocity_change();
    }

    /// Apply forward motive force to close speedDelta (C++ legs/other residual).
    pub(in crate::game_logic) fn apply_forward_speed_force(
        &mut self,
        goal_speed: f32,
        dt: f32,
        frame: u32,
    ) {
        let actual = self.forward_speed_2d();
        // When moving backwards residual, treat signed speed.
        let actual = if self.motion.locomotor.moving_backwards {
            -actual.abs()
        } else {
            actual
        };
        let speed_delta = goal_speed - actual;
        if speed_delta.abs() < 1.0e-5 {
            return;
        }
        let mass = self.physics_get_mass();
        // C++ Locomotor.cpp:1660-1673 & :2380-2393: damage-conditioned maxAcceleration
        // when speed_delta > 0, -getBraking() otherwise (no artificial acceleration floor).
        // Multiply units/sec² by frame_dt (seconds per logic frame) to get delta velocity.
        let frame_dt = (dt * 30.0).clamp(0.5, 2.0) / 30.0;
        let acceleration = if speed_delta > 0.0 {
            self.effective_acceleration()
        } else {
            -self.braking_rate()
        };
        let mut accel_force = mass * acceleration * frame_dt;
        let max_force_needed = mass * speed_delta;
        if accel_force.abs() > max_force_needed.abs() {
            accel_force = max_force_needed;
        }
        let dir = self.unit_direction_vector_2d();
        let sign = if self.motion.locomotor.moving_backwards { -1.0 } else { 1.0 };
        self.apply_motive_force(
            glam::Vec3::new(accel_force * dir.x * sign, 0.0, accel_force * dir.y * sign),
            frame,
        );
        // C++ Locomotor.cpp:1660-1673 & :2380-2393 + PhysicsUpdate.cpp:634-636:
        // integrate m_accel into m_vel once per frame without a second velocity blend.
        self.apply_horizontal_velocity_change();
    }
}

fn thrust_vel_nearly_zero(v: f32) -> bool {
    v.abs() < 0.001
}

/// Leftover `calc_direction_to_apply_thrust` / C++ `Locomotor.cpp:175-250`.
/// Host Y-up: gravity is added to velocity.y (C++ velocity.z).
fn leftover_calc_direction_to_apply_thrust(
    obj_pos: glam::Vec3,
    cur_vel: glam::Vec3,
    goal_pos: glam::Vec3,
    max_accel: f32,
    forward: glam::Vec3,
    gravity: f32,
) -> glam::Vec3 {
    let vec_to_goal = goal_pos - obj_pos;
    if thrust_vel_nearly_zero(vec_to_goal.length_squared()) {
        let len = forward.length();
        return if len > 1.0e-8 {
            forward / len
        } else {
            glam::Vec3::X
        };
    }

    let mut cur_vel = cur_vel;
    cur_vel.y += gravity;

    let dist_to_goal = vec_to_goal.length();
    let cur_vel_mag_sqr = cur_vel.length_squared();
    let cur_vel_mag = cur_vel_mag_sqr.sqrt();
    let max_accel_sqr = max_accel * max_accel;
    let denom = cur_vel_mag_sqr - max_accel_sqr;

    if !thrust_vel_nearly_zero(denom) {
        let t = (dist_to_goal * (cur_vel_mag + max_accel)) / denom;
        let t2 = (dist_to_goal * (cur_vel_mag - max_accel)) / denom;
        if t >= 0.0 || t2 >= 0.0 {
            let t = if t < 0.0 || (t2 >= 0.0 && t2 < t) {
                t2
            } else {
                t
            };
            if !thrust_vel_nearly_zero(t) {
                let mut dir = glam::Vec3::new(
                    vec_to_goal.x / t - cur_vel.x,
                    vec_to_goal.y / t - cur_vel.y,
                    vec_to_goal.z / t - cur_vel.z,
                );
                let len = dir.length();
                if len > 1.0e-8 {
                    dir /= len;
                    return dir;
                }
            }
        }
    }

    let len = vec_to_goal.length();
    if len > 1.0e-8 {
        vec_to_goal / len
    } else {
        glam::Vec3::X
    }
}

/// Leftover `try_to_rotate_vector3d` / C++ `tryToRotateVector3D` (`Locomotor.cpp:91-149`).
fn leftover_try_to_rotate_vector3d(
    max_angle: f32,
    start: glam::Vec3,
    end: glam::Vec3,
) -> (glam::Vec3, f32) {
    if thrust_vel_nearly_zero(max_angle) {
        return (start, 0.0);
    }
    let start_len = start.length();
    let end_len = end.length();
    if start_len < 1.0e-6 || end_len < 1.0e-6 {
        return (end, 0.0);
    }
    let start_n = start / start_len;
    let end_n = end / end_len;
    let cosine = start_n.dot(end_n).clamp(-1.0, 1.0);
    let angle_between = cosine.p_acos();
    if angle_between.abs() <= max_angle {
        return (end_n, angle_between);
    }
    let axis = start_n.cross(end_n);
    let axis_len = axis.length();
    if axis_len < 1.0e-6 {
        return (end_n, angle_between);
    }
    let axis_n = axis / axis_len;
    let (sin_a, cos_a) = max_angle.p_sin_cos();
    let rotated = start_n * cos_a
        + axis_n.cross(start_n) * sin_a
        + axis_n * axis_n.dot(start_n) * (1.0 - cos_a);
    let rot_len = rotated.length();
    if rot_len < 1.0e-6 {
        (end_n, max_angle)
    } else {
        (rotated / rot_len, max_angle)
    }
}

/// Only C++ scalar locals and one new transform; no canonical Object clone.
struct PivotTurn {
    transform: Option<glam::Mat4>,
    orientation: Option<f32>,
    turning: PhysicsTurningType,
    relative: f32,
}
impl PivotTurn {
    fn unchanged() -> Self {
        Self {
            transform: None,
            orientation: None,
            turning: PhysicsTurningType::TurnNone,
            relative: 0.0,
        }
    }
}

impl crate::game_logic::GameLogic {
    fn ground_pivot(
        &self, object: &Object, goal: glam::Vec3, max_turn: f32, frame: u32,
    ) -> PivotTurn {
        let plan = object.plan_loco_pivot(goal, max_turn);
        let angle = plan.relative.abs().min(max_turn);
        let shape = object.geometry_info();
        if angle < 1e-5 || !self.rules.motion_rules.enhanced() || !object.checks_ground_path(frame)
            || !shape.authored || shape.geom_type != crate::game_logic::HostGeometryType::Box
        {
            return plan;
        }

        let grid = &self.pathfinding_system.grid;
        let arm = object.chassis_pivot_arm();
        let sign = plan.relative.signum();
        let clear = |lo: f32, hi: f32| {
            grid.pivot_arc_clear(object, arm, sign * (lo + hi) * 0.5, (hi - lo) * 0.5)
        };
        if clear(0., angle) {
            return plan;
        }
        // A blocked spawn still needs to be able to leave its footprint.
        if !clear(0., 0.) {
            return plan;
        }
        // The conservative arc enclosure can touch a wall while the hull
        // is turning away. Bracket the first actual contact in arc order.
        // Near walls sample at most a quarter unit of corner travel per step.
        let radius = shape.major_radius.p_hypot(shape.minor_radius) + arm.abs();
        let samples = (angle * radius / 0.25).ceil().clamp(1., 256.) as u32;
        let mut free = 0.;
        for step in 1..=samples {
            let mut trial = angle * (step as f32 / samples as f32);
            if clear(trial, trial) {
                free = trial;
                continue;
            }
            for _ in 0..6 {
                let middle = (free + trial) * 0.5;
                if clear(middle, middle) {
                    free = middle;
                } else {
                    trial = middle;
                }
            }
            break;
        }
        object.plan_loco_pivot(goal, free)
    }

    pub(crate) fn rotate_owned_pivot_with_effects(
        &mut self,
        id: ObjectId,
        goal: glam::Vec3,
        max_turn: f32,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<(PhysicsTurningType, f32)> {
        let object = self.objects.get(&id)?;
        let plan = self.ground_pivot(object, goal, max_turn, frame);
        if let Some(mut transform) = plan.transform {
            // A rear axle can swing the center into a wall before the march
            // begins. Retain the yaw even when there's no room to translate.
            if object.checks_ground_path(frame)
                && let Some((stop, _)) = self.pathfinding_system.grid.march_contact(
                    object, object.get_position(), transform.w_axis.truncate(), self.rules.motion_rules,
                )
            {
                transform.w_axis.x = stop.x;
                transform.w_axis.z = stop.z;
            }
            let trigger_position = crate::lock_or_recover(&self.host_trigger_world)
                .object_integer_position(id.0);
            let reaction = self
                .objects
                .get_mut(&id)?
                .prepare_owned_transform_tree_reaction(
                    transform,
                    frame,
                    &mut effects.reborrow_for_world(
                        &mut self.partition_manager,
                        &self.host_trigger_world,
                        &self.team_factory,
                    ),
                    trigger_position,
                );
            if !self.complete_owned_position_reaction(id, reaction, effects) {
                return None;
            }
        }
        let object = self.objects.get_mut(&id)?;
        if let Some(angle) = plan.orientation {
            object.set_orientation_with_partition_and_observer(
                angle,
                &mut self.partition_manager,
                |_object| {
                    #[cfg(feature = "game_client")]
                    Self::observe_owned_track_transform(
                        effects,
                        self.services.world_services.terrain().as_ref(),
                        || {
                            Some((
                                _object,
                                Self::live_draw_playback_identity_in_world(
                                    &self.view.live_draw_playback_world,
                                    self.view.visual_world_epoch,
                                    _object,
                                ),
                            ))
                        },
                    );
                },
            );
        }
        object.motion.physics.physics_turning = plan.turning;
        Some((plan.turning, plan.relative))
    }
    pub(in crate::game_logic) fn rotate_owned_towards_position_with_effects(
        &mut self,
        id: ObjectId,
        goal: glam::Vec3,
        dt: f32,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<(PhysicsTurningType, f32)> {
        let max_turn = self.objects.get(&id)?.maximum_towards_turn(dt, self.rules.motion_rules);
        self.rotate_owned_pivot_with_effects(id, goal, max_turn, frame, effects)
    }
}

#[test]
fn turning_in_place_stops_a_corner_at_the_wall_and_allows_a_return_turn() {
    use crate::game_logic::{GameLogic, HostGeometryType, PathfindingGrid};
    let mut world = GameLogic::new();
    world.rules.motion_rules = MotionRules::Enhanced;
    let grid = &mut world.pathfinding_system.grid;
    *grid = PathfindingGrid::new(300., 300., 10.);
    grid.set_blocked(grid.world_to_grid(glam::Vec3::new(115., 0., 115.)), true);
    let mut template = ThingTemplate::new("TurningHull");
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = HostGeometryType::Box;
    template.geometry.geometry_info.major_radius = 13.;
    template.geometry.geometry_info.minor_radius = 5.;
    let mut actor = Object::new(template, ObjectId(71), Team::USA);
    actor.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    let at = glam::Vec3::new(105., 0., 103.);
    actor.set_position(at);
    let blocked = world.ground_pivot(&actor, at + glam::Vec3::Z * 50., 0.5, 30);
    let angle = blocked.orientation.unwrap();
    assert!(angle < -0.01 && angle > -0.5, "{angle}");
    actor.set_orientation(angle);
    let grid = &world.pathfinding_system.grid;
    assert!(grid.pivot_arc_clear(&actor, 0., 0., 0.));
    let away = world.ground_pivot(&actor, at + glam::Vec3::X * 50., 0.5, 31);
    assert!(away.orientation.unwrap().abs() < 0.01);

    // A corner can sweep through the cell even when both end poses fit.
    actor.set_orientation(0.);
    let at = glam::Vec3::new(96.1, 0., 115.);
    actor.set_position(at);
    assert!(grid.pivot_arc_clear(&actor, 0., 0., 0.));
    assert!(grid.pivot_arc_clear(&actor, 0., -0.5, 0.));
    assert!(!grid.pivot_arc_clear(&actor, 0., -0.367, 0.));
    let turn = world.ground_pivot(&actor, at + glam::Vec3::Z * 50., 0.5, 32);
    assert!(turn.orientation.unwrap().abs() < 0.367);
}

#[test]
fn ground_cruise_requires_both_engine_and_braking_headroom() {
    let mut body = Object::new(ThingTemplate::new("GroundDrive"), ObjectId(91), Team::USA);
    body.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    body.movement.max_speed = 30.;
    body.movement.turn_rate = 2.;
    for (engine, brake, expected) in [(60., 60., 30.), (5., 1000., 30.), (1000., -1000., 60.)] {
        body.movement.acceleration = engine;
        body.motion.locomotor.braking = brake;
        assert_eq!(body.march_speed(MotionRules::Classic), 30.);
        assert_eq!(body.march_speed(MotionRules::Enhanced), expected);
        assert_eq!(body.march_turn_rate(MotionRules::Enhanced), expected / 15.);
        let (accel, decel) = body.heft(MotionRules::Enhanced);
        assert!(accel <= engine && decel <= brake.abs());
    }
}

#[test]
fn signed_braking_respects_chassis_and_walker_stopping_limits() {
    let mut body = Object::new(ThingTemplate::new("BrakeProbe"), ObjectId(92), Team::USA);
    body.movement.max_speed = 60.;
    for appearance in [
        LocomotorAppearance::Treads,
        LocomotorAppearance::WheelsFour,
        LocomotorAppearance::Motorcycle,
        LocomotorAppearance::LegsTwo,
    ] {
        body.motion.locomotor.loco_appearance = appearance;
        body.motion.locomotor.braking = 1800.;
        let limit = body.heft(MotionRules::Enhanced).1;
        assert!(limit > 0. && limit < 1800.);
        body.motion.locomotor.braking = -1800.;
        assert_eq!(body.heft(MotionRules::Enhanced).1, limit);
        assert_eq!(body.motion.locomotor.braking, -1800., "preserve the authored value");
        body.motion.locomotor.braking = -15.;
        assert_eq!(body.heft(MotionRules::Enhanced).1, 15.);
    }
}

#[test]
fn hover_forward_and_thrust_brake_for_either_authored_sign() {
    for rate in [-450., 450.] {
        let mut body = Object::new(ThingTemplate::new("FlightBrake"), ObjectId(93), Team::USA);
        body.movement.max_speed = 120.;
        body.motion.locomotor.min_speed = 0.;
        body.motion.locomotor.braking = rate;
        let start = glam::Vec3::X * 90.;

        body.set_physical_velocity(start);
        body.apply_hover_maintain_brake(1);
        assert_eq!(body.forward_speed_2d(), 75.);

        body.set_physical_velocity(start);
        body.apply_forward_speed_force(60., 1. / 30., 2);
        assert_eq!(body.forward_speed_2d(), 75.);

        body.set_physical_velocity(start);
        let step = body.prepare_thrust_step(
            ThrustGoal {
                position: glam::Vec3::X * 200.,
                path_distance: 200.,
                speed: 60.,
            },
            3,
            false,
            0.,
            None,
            &mut Default::default(),
        );
        let (_, acceleration_per_tick, _) = step.force.expect("above target speed");
        assert_eq!(acceleration_per_tick, -0.5);
        assert_eq!(body.motion.locomotor.braking, rate);
    }
}
