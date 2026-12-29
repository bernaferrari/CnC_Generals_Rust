use generals_game_domain::math::PortableMath as _;
use generals_sim::object::locomotor::FinalPosition;
use super::*;
mod overlap_crush;
pub(in crate::game_logic) use overlap_crush::{
    OverlapCrushDamage, OverlapCrushResume, OverlapCrushStep,
};

impl Object {
    /// C++ AIUpdateInterface::privateMoveAwayFromUnit.
    ///
    /// Yield callers install a getMoveAwayFromPath result via
    /// `apply_move_away_path`. This setter keeps the 10s window for
    /// repulsor/findSafePath (crates.rs) and the already-yielding cheat.
    pub fn ai_move_away_from_unit(&mut self, threat_id: ObjectId, threat_pos: glam::Vec3) {
        if self.status.destroyed || !self.is_alive() || !self.can_move() {
            return;
        }
        if self.is_kind_of(crate::game_logic::KindOf::Immobile)
            || self.is_kind_of(crate::game_logic::KindOf::Structure)
        {
            return;
        }
        if self.motion.movement_yield.move_away_frames > 0
            && (self.motion.movement_yield.move_away_from == Some(threat_id) || self.motion.movement_yield.move_away_from_2 == Some(threat_id))
        {
            if self.motion.blocking.is_blocked {
                self.motion.collision.ignore_collisions_until_frame = self.motion.collision.ignore_collisions_until_frame.max(60);
                self.motion.collision.collision_interaction
                    .set_ignore_collisions_with(Some(threat_id));
            }
            return;
        }
        let us = self.get_position();
        let mut dx = us.x - threat_pos.x;
        let mut dz = us.z - threat_pos.z;
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1.0e-3 {
            let d = self.unit_direction_vector_2d();
            dx = d.x;
            dz = d.y;
        } else {
            dx /= len;
            dz /= len;
        }
        let step = PATHFIND_CELL_SIZE_F_RESIDUAL * 2.0;
        let dest = glam::Vec3::new(us.x + dx * step, us.y, us.z + dz * step);
        self.motion.movement_yield
            .arm_move_away(threat_id, Some(dest), 10 * 30);
    }

    /// C++ privateMoveAwayFromUnit after getMoveAwayFromPath succeeds.
    pub fn apply_move_away_path(
        &mut self,
        threat_id: ObjectId,
        path: &crate::game_logic::pathfinding::PathRoute,
        frame: u32,
    ) -> bool {
        if self.status.destroyed || !self.is_alive() || !self.can_move() {
            return false;
        }
        if self.is_kind_of(crate::game_logic::KindOf::Immobile)
            || self.is_kind_of(crate::game_logic::KindOf::Structure)
        {
            return false;
        }
        if self.motion.movement_yield.move_away_frames > 0
            && (self.motion.movement_yield.move_away_from == Some(threat_id) || self.motion.movement_yield.move_away_from_2 == Some(threat_id))
        {
            if self.motion.blocking.is_blocked {
                self.motion.collision.ignore_collisions_until_frame = self.motion.collision.ignore_collisions_until_frame.max(60);
                self.motion.collision.collision_interaction
                    .set_ignore_collisions_with(Some(threat_id));
            }
            return false;
        }
        if path.len() < 2 {
            return false;
        }
        // C++ AIMoveOutOfTheWayState::onEnter forces adjust true only when
        // getPath() is already non-null (AIStates.cpp:2127-2133).
        self.set_adjust_destinations(true);
        self.movement.path = path.clone();
        self.movement.path_cursor = self.movement.path.cursor_at_ordinal(1);
        self.movement.target_position = path.last().copied();
        self.motion.navigation.is_attack_path = false;
        self.motion.navigation.is_exact_path = false;
        self.refresh_follow_path_extra_distance();
        self.start_move_at_frame(frame);
        self.set_status_moving(true);
        self.motion.blocking.num_frames_blocked = 0;
        self.motion.blocking.is_blocked_and_stuck = false;
        self.motion.blocking.try_one_more_repath = true;
        self.motion.locomotor.locomotor_goal_type = super::LocoGoalType::PositionOnPath;
        if self.motion.locomotor.ultra_accurate {
            self.set_adjust_destinations(false);
        }
        self.motion.movement_yield
            .arm_move_away(threat_id, path.last().copied(), 10 * 30);

        true
    }

    /// Still under an order to be somewhere else than the spot he stepped to.
    fn has_errand(&self) -> bool {
        matches!(self.ai_state(), super::AIState::Moving | super::AIState::AttackMoving)
            && self.motion.navigation.requested_destination.is_some_and(|goal| {
                (goal - self.get_position()).with_y(0.).length_squared() > 400.
            })
    }

    /// Having stepped aside for someone, take up the order again. Leaving the
    /// unit moving without a path makes the next tick look for a new one.
    pub(crate) fn resume_after_yield(&mut self) -> bool {
        if !self.motion.movement_yield.is_moving_away() || !self.has_errand() {
            return false;
        }
        self.motion.movement_yield.finish_move_away();
        self.motion.collision.can_path_through_units = false;
        self.movement.clear_path();
        self.movement.target_position = None;
        self.set_status_moving(true);
        true
    }

    /// Tick move-away temporary state.
    pub(crate) fn tick_move_away_state(
        &mut self,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        if !self.is_alive() && self.motion.movement_yield.move_away_frames > 0 {
            self.motion.movement_yield.move_away_frames = 1;
        }
        if self.motion.movement_yield.move_away_frames > 0 {
            self.motion.movement_yield.move_away_frames -= 1;
            if self.motion.movement_yield.move_away_frames == 0 {
                let still_on_yield = self.motion.movement_yield.move_away_destination.is_some()
                    && (self.movement.target_position
                        == self.motion.movement_yield.move_away_destination
                        || self.movement.path.last().copied()
                            == self.motion.movement_yield.move_away_destination);
                if self.motion.locomotor.ultra_accurate
                    && let Some(goal) = self.motion.movement_yield.move_away_destination
                        && crate::game_logic::pathfinding::PathfindingGrid::is_doing_ground_movement_full(
                            self,
                        ) {
                            let us = self.get_position();
                            let dx = goal.x - us.x;
                            let dz = goal.z - us.z;
                            let cell = PATHFIND_CELL_SIZE_F_RESIDUAL;
                            if dx * dx + dz * dz < cell * cell {
                                self.motion.navigation.final_position = FinalPosition::new(goal, true);
                            }
                        }
                self.motion.movement_yield.finish_move_away();
                self.motion.collision.can_path_through_units = false;
                if still_on_yield && self.has_errand() {
                    self.movement.clear_path();
                    self.movement.target_position = None;
                } else if still_on_yield {
                    self.movement.clear_path();
                    self.movement.target_position = None;
                    self.motion.navigation.waiting_for_path = false;
                    self.motion.navigation.is_attack_path = false;
                    self.motion.locomotor.locomotor_goal_type = super::LocoGoalType::None;
                    self.set_status_moving(false);
                }
                if self.orders.is_panicking {
                    crate::game_logic::host_upgrade_module::apply_choose_locomotor_set_in(
                        self,
                        crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Normal,
                        false,
                        locomotors,
                    );
                }
            }
        }
    }

    /// Leftover `desired_locomotor_set` / Chinook landed install of SET_TAXIING.
    pub(super) fn apply_leftover_taxiing_locomotor_set(
        &mut self,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        let chinook_landed = self.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landed
        });
        let jet_ground_taxi = (self.is_kind_of(crate::game_logic::KindOf::Aircraft)
            || self.identity.object_type == ObjectType::Aircraft)
            && !self.jet_allows_air_loco();
        if !chinook_landed && !jet_ground_taxi {
            return;
        }
        if self
            .get_cur_locomotor_set_token()
            .is_some_and(|set| set.eq_ignore_ascii_case("SET_TAXIING"))
        {
            return;
        }
        if chinook_landed {
            let _ = crate::game_logic::host_upgrade_module::apply_locomotor_set_kind_for_surfaces_in(
                self,
                crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Taxiing,
                0,
                locomotors,
            );
        } else {
            self.apply_taxiing_locomotor_set_for_surfaces_in(0, locomotors);
        }
    }

    const UNBLOCKED_SPEED: f32 = 999_999.0;

    /// A stationary body may still owe a collision reset, a yield timer,
    /// a temporary order update or an infantry animation sample.
    pub(in crate::game_logic) fn needs_physics_bookkeeping(&self) -> bool {
        self.motion.blocking.is_blocked
            || self.motion.blocking.cur_max_blocked_speed != Self::UNBLOCKED_SPEED
            || self.motion.movement_yield.request_other_move_away.is_some()
            || self.motion.movement_yield.request_self_yield_from.is_some()
            || self.motion.movement_yield.move_away_frames > 0
            || self.has_temporary_ai_move()
            || self.is_kind_of(crate::game_logic::KindOf::Infantry)
    }

    /// Collision pass reset. Frame counters increment in doLocomotor (update_movement).
    pub fn clear_blocked_frame_state(&mut self) {
        self.motion.blocking.is_blocked = false;
        self.motion.blocking.cur_max_blocked_speed = Self::UNBLOCKED_SPEED;
        self.motion.movement_yield.request_other_move_away = None;
        self.motion.movement_yield.request_self_yield_from = None;
    }
    pub fn set_ignore_collisions_with(&mut self, id: Option<ObjectId>) {
        self.motion.collision.collision_interaction.set_ignore_collisions_with(id);
    }

    /// C++ PhysicsBehavior::isIgnoringCollisionsWith.
    pub fn is_ignoring_collisions_with(&self, id: ObjectId) -> bool {
        self.motion.collision.collision_interaction.is_ignoring_collisions_with(id)
    }

    /// C++ PhysicsBehavior::isCurrentlyOverlapped.
    pub fn is_currently_overlapped(&self, id: ObjectId) -> bool {
        self.motion.collision.collision_interaction.is_currently_overlapped(id)
    }

    /// C++ PhysicsBehavior::wasPreviouslyOverlapped.
    pub fn was_previously_overlapped(&self, id: ObjectId) -> bool {
        self.motion.collision.collision_interaction.was_previously_overlapped(id)
    }

    /// C++ PhysicsBehavior::addOverlap.
    pub fn add_physics_overlap(&mut self, id: ObjectId) {
        self.motion.collision.collision_interaction.add_overlap(id);
    }

    fn ensure_crush_levels(&mut self) {
        // C++ Object.cpp:1156-1164 reads ThingTemplate CrusherLevel/CrushableLevel.
        // Do not invent KindOf vehicle=1 / infantry=0 — that left cars/props at
        // CrushableLevel 255 and collapsed Overlord==tank. INI is stamped at
        // Object::new from the parsed template.
    }

    // Ownership survives a missing player record and takes precedence over
    // temporary team overrides, disguises and weapon friendly-fire settings.
    fn protected_from_crushing(&self, other: &Object, is_ally: bool) -> bool {
        is_ally || (self.owner_player_id.is_some() && self.owner_player_id == other.owner_player_id)
    }

    /// C++ Object::canCrushOrSquish TEST_CRUSH_ONLY.
    pub fn can_crush_only(&self, other: &Object, is_ally: bool) -> bool {
        use crate::game_logic::host_partition_collision_physics_residual::can_crush_only_residual;
        can_crush_only_residual(
            self.motion.collision.crusher_level,
            other.motion.collision.crushable_level,
            self.protected_from_crushing(other, is_ally),
            self.status.disabled.unmanned,
        )
    }

    /// C++ Object::canCrushOrSquish default TEST_CRUSH_OR_SQUISH
    /// (Object.cpp:1109-1137): SquishCollide module OR crusherLevel > crushableLevel.
    pub fn can_crush_or_squish(&self, other: &Object, is_ally: bool) -> bool {
        if self.motion.collision.crusher_level == 0 || self.status.disabled.unmanned
            || self.protected_from_crushing(other, is_ally)
        {
            return false;
        }
        if other.motion.collision.has_squish_collide && !other.is_kind_of(KindOf::Vehicle) {
            return true;
        }
        self.motion.collision.crusher_level > other.motion.collision.crushable_level
    }

    /// Unit direction 2D residual from orientation (host XZ plane).
    pub fn unit_direction_xz(&self) -> (f32, f32) {
        let yaw = self.get_orientation();
        // Orientation 0 faces +X; desired heading uses (-dz).p_atan2(dx),
        // so +Z is yaw = -PI/2 → dir (0, +1).
        (yaw.p_cos(), -yaw.p_sin())
    }

    /// C++ PhysicsBehavior::checkForOverlapCollision.
    ///
    /// Returns true if this is an overlap/crush interaction (skip normal bounce).
    /// On first crush pass of target point, applies HUGE crush damage.
    #[cfg(test)]
    pub fn check_for_overlap_collision(
        &mut self,
        frame: u32,
        other: &mut Object,
        is_ally: bool,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let mut ignored = |_| {};
        let repulsors = false;
        let sources = super::PhysicsDamageSources::default();
        let mut services = super::PhysicsDamageServices {
            sources: &sources,
            frame,
            health_events,
            repulsors: &repulsors,
            player_effects: &mut ignored,
            body_fx: &mut Object::standalone_body_fx,
        };
        // Test shorthand: symmetric alliance feeds both crush directions.
        self.check_for_overlap_collision_with_services(other, is_ally, is_ally, &mut services)
    }

    /// Standalone/tool adapter drives the same caller phases, but cannot run
    /// world score/onDie. Native callers drive each yielded request on GameLogic.
    #[cfg(test)]
    pub(in crate::game_logic) fn check_for_overlap_collision_with_services(
        &mut self,
        other: &mut Object,
        is_ally: bool,
        other_sees_self_as_ally: bool,
        services: &mut super::PhysicsDamageServices<'_>,
    ) -> bool {
        let mut resume = OverlapCrushResume::Start;
        loop {
            match self.step_overlap_crush(other, is_ally, other_sees_self_as_ally, resume) {
                OverlapCrushStep::Complete(result) => return result,
                OverlapCrushStep::Damage {
                    request,
                    resume: next,
                } => {
                    let killed = services.apply(
                        other,
                        request.amount,
                        request.source,
                        request.damage_type,
                        request.death_type,
                    );
                    if killed {
                        other.finish_standalone_crush_damage(next);
                    }
                    resume = next;
                }
            }
        }
    }

    /// End-of-frame overlap: previous = current, clear current.
    pub fn advance_physics_overlap_frame(&mut self) {
        self.motion.collision.collision_interaction.advance_overlap_frame();
    }

    pub fn scrub_velocity_2d(&mut self, desired_velocity: f32) {
        if !desired_velocity.is_finite() {
            return;
        }
        let velocity = self.physical_velocity();
        if desired_velocity < 0.001 {
            self.set_physical_velocity(glam::Vec3::new(0., velocity.y, 0.));
            return;
        }
        let vx = velocity.x;
        let vz = velocity.z;
        let cur = (vx * vx + vz * vz).sqrt();
        if desired_velocity > cur || cur < 1e-6 {
            return;
        }
        let s = desired_velocity / cur;
        self.set_physical_velocity(glam::Vec3::new(vx * s, velocity.y, vz * s));
    }

    /// C++ PhysicsBehavior::scrubVelocityZ (host Y-up vertical).
    pub fn scrub_velocity_vertical(&mut self, desired_velocity: f32) {
        let velocity = self.physical_velocity();
        if desired_velocity.abs() < 0.001 {
            self.set_physical_velocity(velocity.with_y(0.));
        } else if (desired_velocity < 0. && velocity.y < desired_velocity)
            || (desired_velocity > 0. && velocity.y > desired_velocity)
        {
            self.set_physical_velocity(velocity.with_y(desired_velocity));
        }
    }

    /// C++ parachute vs building jam: push out + scrub lateral.
    pub fn apply_parachute_building_bounce_out(
        &mut self,
        other_center: glam::Vec3,
        us_radius: f32,
    ) {
        let pos = self.parachute_bounce_position(other_center, us_radius);
        self.set_position_with_effects(pos, 0, &mut Default::default());
        self.scrub_velocity_2d(0.0);
    }

    pub(in crate::game_logic) fn parachute_bounce_position(
        &self,
        other_center: glam::Vec3,
        us_radius: f32,
    ) -> glam::Vec3 {
        use crate::game_logic::host_partition_collision_physics_residual::parachute_bounce_out_distance;
        let us = self.get_position();
        let mut dx = other_center.x - us.x;
        let mut dz = other_center.z - us.z;
        let mut dist = (dx * dx + dz * dz).sqrt();
        if dist < 1.0 {
            dist = 1.0;
            dx = 1.0;
            dz = 0.0;
        }
        let bounce = parachute_bounce_out_distance(us_radius);
        let mut pos = us;
        pos.x -= bounce * dx / dist;
        pos.z -= bounce * dz / dist;
        pos
    }

    /// C++ immobile collide stiffness bounce.
    ///
    /// Zeroes current velocity, then admits the bounce force through the same
    /// pending-acceleration boundary as `PhysicsBehavior::applyForce`. Velocity
    /// changes only when the next physics phase integrates gravity/friction plus
    /// this accumulated force. Returns the raw force vector residual (for tests).
    pub fn apply_structure_stiffness_bounce(
        &mut self,
        other_center: glam::Vec3,
        frame: u32,
    ) -> glam::Vec3 {
        use crate::game_logic::host_partition_collision_physics_residual::structure_immobile_bounce_factor;
        let g = self.geometry_info();
        let lift = match g.geom_type {
            crate::game_logic::thing::HostGeometryType::Sphere => 0.0,
            crate::game_logic::thing::HostGeometryType::Box
            | crate::game_logic::thing::HostGeometryType::Cylinder => g.height * 0.5,
        };
        let us = self.get_position();
        let us_y = us.y + lift;
        let dx = other_center.x - us.x;
        let mut dy = other_center.y - us_y;
        let dz = other_center.z - us.z;
        // C++ grounded branch sets delta.z = 0 (PhysicsUpdate.cpp:1292).
        if !self.is_above_terrain() {
            dy = 0.0;
        }
        let mut dist = (dx * dx + dy * dy + dz * dz).sqrt();
        if dist < 1.0 {
            dist = 1.0;
        }
        let mag = self.velocity_magnitude();
        let stiffness = self.physics_structure_stiffness();
        let mass = self.physics_get_mass();
        let factor = structure_immobile_bounce_factor(mag, mass, stiffness);
        let dir = glam::Vec3::new(dx / dist, dy / dist, dz / dist);
        let force = dir * factor;
        self.set_physical_velocity(glam::Vec3::ZERO);
        // PhysicsUpdate.cpp:1377-1398: current velocity is nuked, but the
        // stiffness impulse itself is only applyForce input. Motive lateral
        // filtering and F/m conversion belong to the pending-acceleration API.
        self.apply_physics_force(force, frame);

        force
    }

    pub fn evaluate_vehicle_crash_into(
        &self,
        other: &Object,
    ) -> crate::game_logic::host_partition_collision_physics_residual::VehicleCrashImmobileOutcome
    {
        use crate::game_logic::host_partition_collision_physics_residual::{
            vehicle_crash_into_immobile_outcome, PHYSICS_DEFAULT_STRUCTURE_RUBBLE_HEIGHT,
        };
        let is_vehicle = self.is_kind_of(KindOf::Vehicle);
        let other_structure = other.is_kind_of(KindOf::Structure);
        // C++ otherImmobile = isKindOf(KINDOF_IMMOBILE); crash is inside that gate.
        let other_immobile = other.is_kind_of(KindOf::Immobile);
        let center_y = |obj: &Object| {
            let g = obj.geometry_info();
            let lift = match g.geom_type {
                crate::game_logic::thing::HostGeometryType::Sphere => 0.0,
                crate::game_logic::thing::HostGeometryType::Box
                | crate::game_logic::thing::HostGeometryType::Cylinder => g.height * 0.5,
            };
            obj.get_position().y + lift
        };
        let above = self.is_above_terrain();
        let falling = above && (center_y(other) - center_y(self)) < 0.0;
        vehicle_crash_into_immobile_outcome(
            is_vehicle,
            other_structure,
            other_immobile,
            falling,
            self.get_position().y,
            PHYSICS_DEFAULT_STRUCTURE_RUBBLE_HEIGHT,
        )
    }

    pub fn record_bounce_land(&mut self, prev_y: f32) {
        let dy = (prev_y - self.get_position().y).abs();
        self.motion.collision.landing_bounce.fall_dy = dy;
        self.motion.collision.landing_bounce.volume = bounce_sound_volume(dy, Self::SHOCK_MASS);
        self.motion.collision.landing_bounce.events = self.motion.collision.landing_bounce.events.saturating_add(1);
        // C++ doBounceSound returns immediately unless m_bounceSound was authored.
        if !self.motion.collision.landing_bounce.sound_name.is_empty() {
            self.motion.collision.landing_bounce.audio_pending = self.motion.collision.landing_bounce.audio_pending.saturating_add(1);
        }
    }

    /// Drain one pending bounce audio emit for GameLogic → TheAudio queue.
    pub fn take_bounce_audio_pending(&mut self) -> Option<(String, f32)> {
        if self.motion.collision.landing_bounce.audio_pending == 0 || self.motion.collision.landing_bounce.sound_name.is_empty() {
            if let Some(bounce) = self.motion.collision.landing_bounce.present_mut() {
                bounce.audio_pending = 0;
            }
            return None;
        }
        self.motion.collision.landing_bounce.audio_pending = self.motion.collision.landing_bounce.audio_pending.saturating_sub(1);
        Some((self.motion.collision.landing_bounce.sound_name.clone(), self.motion.collision.landing_bounce.volume))
    }

    /// C++ Get_Z_Vector().Z remapped to host Y-up: world-Y of local up.
    pub fn physics_transform_up_y(&self) -> f32 {
        self.get_transform_matrix().y_axis.y
    }

    pub(super) fn sync_shock_up_from_transform(&mut self) {
        self.motion.shock
            .sync_up_z_from_host_up(self.physics_transform_up_y());
    }

    /// C++ PhysicsBehavior::update CenterOfMassOffset * sin(remainingAngle).
    pub(super) fn center_of_mass_pitch_scale(&self) -> f32 {
        if self.motion.physics.center_of_mass_offset == 0.0 {
            return 1.0;
        }
        let fwd = self.get_transform_matrix().x_axis;
        let xz = (fwd.x * fwd.x + fwd.z * fwd.z).sqrt();
        let pitch_angle = fwd.y.p_atan2(xz);
        let remaining = if self.motion.physics.center_of_mass_offset > 0.0 {
            std::f32::consts::FRAC_PI_2 - pitch_angle
        } else {
            -std::f32::consts::FRAC_PI_2 + pitch_angle
        };
        remaining.p_sin()
    }

    /// C++ HAS_PITCHROLLYAW incremental Rotate_X/Y/Z remapped to host Y-up.
    /// C++ X=forward, Y=right, Z=up → host X=forward, Z=right, Y=up.
    pub fn apply_physics_ypr(&mut self, yaw_rate: f32, pitch_rate: f32, roll_rate: f32) {
        self.apply_physics_ypr_with_effects(
            yaw_rate,
            pitch_rate,
            roll_rate,
            0,
            &mut Default::default(),
        );
    }

    pub(crate) fn apply_physics_ypr_with_effects(
        &mut self,
        yaw_rate: f32,
        pitch_rate: f32,
        roll_rate: f32,
        frame: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if yaw_rate.abs() <= 1e-8 && pitch_rate.abs() <= 1e-8 && roll_rate.abs() <= 1e-8 {
            self.sync_shock_up_from_transform();
            return;
        }
        let mut mtx = self.get_transform_matrix();
        mtx *= glam::Mat4::from_rotation_x(roll_rate);
        mtx *= glam::Mat4::from_rotation_z(pitch_rate);
        mtx *= glam::Mat4::from_rotation_y(yaw_rate);
        self.set_transform_matrix_with_effects(mtx, frame, effects);
        self.sync_shock_up_from_transform();
    }

    pub(super) fn right_physics_pitch_keep_flip_with_operation(
        &mut self,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let pos = self.get_position();
        let yaw = self.get_orientation();
        let roll = if self.physics_transform_up_y() > 0.0 {
            0.0
        } else {
            std::f32::consts::PI
        };
        self.set_transform_matrix_with_effects(
            glam::Mat4::from_translation(pos)
                * glam::Mat4::from_rotation_y(yaw)
                * glam::Mat4::from_rotation_x(roll),
            operation_frame,
            operation_effects,
        );
        self.sync_shock_up_from_transform();
    }

    /// C++ killWhenRestingOnGround.
    ///
    /// When settled on ground with near-zero velocity, kill non-drone (or
    /// unmanned/dead drones). Airborne is C++ isAboveTerrain (height > 0).
    pub fn apply_ypr_damping(&mut self, factor: f32) {
        self.motion.shock.apply_ypr_damping(factor);
    }

    /// C++ setAllowBouncing.
    pub fn set_allow_bouncing(&mut self, allow: bool) {
        self.motion.shock.allow_bounce = allow;
    }

    /// C++ handleBounce force (does not mutate velocity; returns force).
    ///
    /// Callers apply via `apply_physics_force` when ALLOW_BOUNCE remains set.
    pub fn compute_ground_bounce_force(
        &mut self,
        old_y: f32,
        new_y: f32,
        ground_y: f32,
    ) -> Option<glam::Vec3> {
        self.compute_ground_bounce_force_with_operation(
            old_y,
            new_y,
            ground_y,
            0,
            &mut Default::default(),
        )
    }

    pub fn compute_ground_bounce_force_with_operation(
        &mut self,
        old_y: f32,
        new_y: f32,
        ground_y: f32,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<glam::Vec3> {
        if !self.motion.shock.allow_bounce || new_y > ground_y {
            return None;
        }
        let vy = self.movement.velocity.y;
        let mut desired_accel_y = 0.0;
        if old_y > ground_y && vy < 0.0 {
            let stiffness = self.physics_ground_rebound();
            desired_accel_y = vy.abs() * stiffness;
        }
        self.apply_ypr_damping(Self::BOUNCE_YPR_DAMPING);
        if vy < 0.0 {
            // Leftover handle_bounce vz<0: pitch=0, roll=0 or PI from up.
            // Rates stay 0.7-damped (C++ applyYPRDamping only).
            self.right_physics_pitch_keep_flip_with_operation(operation_frame, operation_effects);
        }
        if desired_accel_y > 0.0 {
            // C++ bounceForce.z = mass * desiredAccelZ
            let force_y = self.physics_get_mass() * desired_accel_y;
            Some(glam::Vec3::new(0.0, force_y, 0.0))
        } else {
            // Restore original allow bounce.
            self.motion.shock.allow_bounce = self.motion.physics_motion.original_allow_bounce;
            None
        }
    }

    /// C++ `AIUpdate.cpp:2276-2279` reads `m_curLocomotor`'s template after
    /// movement; `Locomotor.h:255` reads that selected template rather than a
    /// name-independent object scalar. The selected binding is therefore
    /// authoritative when this host has one. The serialized/cached scalar is
    /// only the compatibility fallback for detached legacy host objects that
    /// never received a locomotor instance.
    pub fn stamp_airborne_target_from_locomotor(&mut self) {
        let height = self.get_position().y - self.motion.surface.ground_height;
        let targeting_height = self
            .motion.locomotor.selected_locomotor_definition
            .as_ref()
            .map_or(self.sensors.vision.airborne_targeting_height, |definition| {
                definition.airborne_targeting_height
            });
        self.status.airborne_target = height > targeting_height as f32;
    }

    /// C++ PhysicsBehavior position integrate + ground clamp (one frame).
    /// `ground_y` is terrain height at object XZ. Returns true if a bounce force was applied.
    #[cfg(test)]
    pub fn tick_physics_motion_step(
        &mut self,
        frame: u32,
        ground_y: f32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let mut ignored = |_| {};
        let repulsors = false;
        let sources = super::PhysicsDamageSources::default();
        let mut services = super::PhysicsDamageServices {
            sources: &sources,
            frame,
            health_events,
            repulsors: &repulsors,
            player_effects: &mut ignored,
            body_fx: &mut Object::standalone_body_fx,
        };
        self.tick_physics_motion_step_with_services(ground_y, &mut services)
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn tick_physics_motion_step_with_services(
        &mut self,
        ground_y: f32,
        services: &mut super::PhysicsDamageServices<'_>,
    ) -> bool {
        self.integrate_physics_force_phase(services.frame);
        self.drive_standalone_contact(
            super::MotionContact::Start(ground_y),
            services,
            Object::step_motion_contact,
        )
    }

    /// C++ landing peel that still runs when HELD skips Euler.
    pub fn default_locomotor_surfaces_for_template(template: &ThingTemplate) -> u32 {
        if template.is_kind_of(KindOf::Aircraft) {
            LOCO_SURFACE_AIR | LOCO_SURFACE_GROUND
        } else if template.name.to_ascii_lowercase().contains("hover")
            || template.name.to_ascii_lowercase().contains("amphib")
            || template.name.to_ascii_lowercase().contains("ship")
        {
            LOCO_SURFACE_GROUND | LOCO_SURFACE_WATER
        } else if template.is_kind_of(KindOf::Structure) {
            LOCO_SURFACE_GROUND
        } else {
            LOCO_SURFACE_GROUND
        }
    }

    pub(super) fn ensure_locomotor_surfaces(&mut self) {
        if self.motion.locomotor.locomotor_surfaces == 0 {
            self.motion.locomotor.locomotor_surfaces =
                Self::default_locomotor_surfaces_for_template(&self.thing.template);
        }
    }

    pub fn has_locomotor_for_surface(&self, surface: u32) -> bool {
        (self.motion.locomotor.locomotor_surfaces & surface) != 0
    }

    /// CPP Object.cpp3336 reads the installed AI's actual selected template,
    /// independently of altitude/targeting flags and object KindOf.
    pub(crate) fn selected_locomotor_is_airborne(&self) -> bool {
        self.thing.template.authored_ai_update_interface() == Some(true)
            && self
                .motion.locomotor.cur_locomotor_name
                .as_deref()
                .is_some_and(|name| !name.is_empty())
            && self
                .motion.locomotor.selected_locomotor_definition
                .as_ref()
                .is_some_and(|definition| (definition.locomotor_surfaces & LOCO_SURFACE_AIR) != 0)
    }

    /// C++ `Object::getAI() != NULL`.
    ///
    /// Leftover thing-factory AIUpdate module when the template is loaded;
    /// else combat/mobile heuristic so infantry/vehicles still gate without INI.
    pub fn has_ai_update_interface(&self) -> bool {
        // Object.cpp419 caches the admitted module interface. Another
        // world's factory must not override a proven template definition.
        if let Some(presence) = self.thing.template.authored_ai_update_interface() {
            return presence;
        }
        // Synthesized test/tool templates have no authored module inventory.
        // Their local fallback must not discover another session's definitions.
        if self.is_kind_of(KindOf::Mine)
            || self.is_kind_of(KindOf::Projectile)
            || self.is_kind_of(KindOf::Crate)
        {
            return false;
        }
        if self.is_kind_of(KindOf::Structure) || self.is_kind_of(KindOf::Immobile) {
            return self.can_attack() || self.armament.weapon.is_some();
        }
        self.is_mobile()
    }

    /// Exercise a complete toss tick on a detached body through the same
    /// motion and contact path as the registered world.
    #[cfg(test)]
    pub fn tick_shock_stun(
        &mut self,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        self.tick_physics_motion_step(frame, self.motion.surface.ground_height, health_events);
        self.finish_shock_motion();
    }

    /// C++ STUN_RELIEF_EPSILON / !isSignificantlyAboveTerrain.
    pub(super) fn maybe_clear_shock_stun_relief(
        &mut self,
        already_on_ground: bool,
        was_significantly_airborne: bool,
    ) {
        // C++ PhysicsUpdate.cpp:671-682 relief logic lives in the shock state;
        // the host still owns the FREEFALL disabled side effect.
        if self.motion.shock.clear_stun_for_relief(
            self.velocity_per_tick(),
            already_on_ground,
            was_significantly_airborne,
            self.is_significantly_above_terrain(),
        ) {
            self.set_status_disabled_freefall(false);
        }
    }

    /// C++ PhysicsBehavior::getIsStunned.
    pub fn is_shock_stunned(&self) -> bool {
        self.motion.shock.stun_frames > 0
    }

    /// C++ `getIsDownhillOnly` legs-only refusal (Locomotor.cpp:1596-1598).
    /// Host Y is C++ Z.
    pub fn downhill_only_blocks_goal(&self, current_y: f32, goal_y: f32) -> bool {
        generals_sim::object::locomotor_motion::evaluate_downhill_only_blocks(
            self.motion.locomotor.downhill_only,
            current_y,
            goal_y,
        )
    }

    /// C++ `moveTowardsPositionClimb` FLAG_CLIMBING + backward-on-descent.
    /// `ground_ahead_y` is terrain height 1 unit toward the goal.
    /// Returns whether the unit should walk backwards (downhill climb).
    pub fn update_climber_flags(
        &mut self,
        current: glam::Vec3,
        goal: glam::Vec3,
        ground_ahead_y: f32,
    ) -> bool {
        let decision = generals_sim::object::locomotor_motion::evaluate_climber_continuation(
            current,
            goal,
            ground_ahead_y,
            self.motion.locomotor.is_climbing,
        );
        self.motion.locomotor.is_climbing = decision.is_climbing;
        self.motion.locomotor.moving_backwards = decision.moving_backwards;
        decision.moving_backwards
    }

    /// C++ climb slope divisor: `desiredSpeed /= groundSlope*4` when slope>1.
    pub fn climber_slope_speed_scale(&self, current_y: f32, ground_ahead_y: f32) -> f32 {
        generals_sim::object::locomotor_motion::evaluate_climber_slope_speed_scale(
            self.motion.locomotor.is_climbing,
            current_y,
            ground_ahead_y,
        )
    }

    /// C++ appearance-specific approach brake (not dest=0 `dist/dt` snap).
    ///
    /// - Wings: clear IS_BRAKING then floor to minSpeed via Other
    ///   (`Locomotor.cpp:1046-1050`, `:1859-1860`, `:2368-2374`).
    /// - Legs/climber/other/hover: `calcSlowDownDist` → minSpeed, no new IS_BRAKING
    ///   (`Locomotor.cpp:1648-1653`, `:2368-2374`). Only treads/wheels set the pose cheat.
    /// - Treads: `(actual/1.5)*(actual/braking)` + squared `braking_factor`.
    /// - Wheels: +1 frame, donut timer (40 units / 2.5s), then `braking_factor=1`.
    ///
    /// Inputs/outputs use host seconds; the original arithmetic uses frames.
    /// Reconstruct frame inputs in the order below, retaining host scalars on
    /// copy branches. This cannot recover rounding lost in the host binding.
    /// The live caller owns the 2D-motive gate and dispatches Thrust separately.
    pub fn apply_cpp_approach_brake(
        &mut self,
        on_path_dist: f32,
        actual_speed: f32,
        desired_speed: f32,
        logic_frame: u32,
    ) -> f32 {
        self.approach_brake_at_rate(on_path_dist, actual_speed, desired_speed, logic_frame, self.motion.locomotor.braking)
    }

    pub(in crate::game_logic) fn approach_brake_at_rate(
        &mut self,
        on_path_dist: f32,
        actual_speed: f32,
        desired_speed: f32,
        logic_frame: u32,
        braking: f32,
    ) -> f32 {
        let decision = generals_sim::object::locomotor_motion::evaluate_approach_brake(
            generals_sim::object::locomotor_motion::ApproachBrakeFacts {
                appearance: self.motion.locomotor.loco_appearance,
                on_path_dist,
                actual_speed,
                desired_speed,
                logic_frame,
                is_braking: self.motion.locomotor.is_braking,
                braking_factor: self.motion.locomotor.braking_factor,
                donut_timer: self.motion.locomotor.donut_timer,
                no_slow_down_as_approaching_dest: self.motion.locomotor.no_slow_down_as_approaching_dest,
                min_speed: self.motion.locomotor.min_speed,
                braking,
            },
        );
        self.motion.locomotor.is_braking = decision.is_braking;
        self.motion.locomotor.braking_factor = decision.braking_factor;
        self.motion.locomotor.donut_timer = decision.donut_timer;
        decision.goal_speed
    }

    /// C++ `locoUpdate_moveTowardsPosition` (Locomotor.cpp:980-992): one raise.
    /// Latch `IS_BRAKING` when Euclidean 2D exceeds 2× remaining path, then raise.
    pub fn raise_on_path_dist_to_goal(&mut self, dist_2d: f32, on_path_dist: f32) -> f32 {
        let projectile =
            self.is_kind_of(KindOf::Projectile) || self.identity.object_type == ObjectType::Projectile;
        let decision = generals_sim::object::locomotor::evaluate_on_path_distance(
            dist_2d,
            on_path_dist,
            projectile,
        );
        if decision.latch_braking {
            self.motion.locomotor.is_braking = true;
        }
        decision.distance
    }

    /// C++ `moveTowardsPositionWheels` (Locomotor.cpp:1283-1286): floor is
    /// damage-condition `maxSpeed/4`, not the already-reduced desiredSpeed.
    pub fn wheeled_turn_speed_floor(&self) -> f32 {
        self.wheeled_turn_speed_floor_for(generals_sim::world_rules::MotionRules::default())
    }

    pub(crate) fn wheeled_turn_speed_floor_for(
        &self,
        rules: generals_sim::world_rules::MotionRules,
    ) -> f32 {
        // Locomotor.cpp initializes an omitted MinTurnSpeed to BIGNUM.
        // Keep the archived value intact. Enhanced steering and its arc
        // prediction both use the normal quarter-speed floor in this case.
        let minimum = if rules.enhanced()
            && self.motion.locomotor.min_turn_speed == generals_sim::object::locomotor_definition::DEFAULT_MIN_TURN_SPEED
        {
            0.
        } else {
            self.motion.locomotor.min_turn_speed
        };
        generals_sim::object::locomotor::evaluate_wheeled_turn_speed_floor(
            minimum,
            self.march_speed(rules),
        )
    }

    /// C++ braking pose cheat (`Locomotor.cpp:1092-1138`): snap XY (3D for
    /// projectiles) while OBJECT_STATUS_BRAKING. Host vel is units/sec.
    pub fn braking_cheat_step(
        &self,
        current: glam::Vec3,
        target: glam::Vec3,
        dt: f32,
    ) -> glam::Vec3 {
        let projectile =
            self.is_kind_of(KindOf::Projectile) || self.identity.object_type == ObjectType::Projectile;
        generals_sim::object::locomotor::evaluate_braking_cheat_step(
            current,
            target,
            dt,
            projectile,
            self.movement.velocity.length(),
            self.forward_speed_2d(),
        )
    }
}
