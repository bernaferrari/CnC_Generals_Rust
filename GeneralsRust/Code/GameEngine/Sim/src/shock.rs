//! C++ `PhysicsBehavior` shockwave rotation, stun, and authored shock tuning.
//!
//! The host object owns one value of this state. RNG draws, terrain height,
//! orientation matrices, model-condition bits, audio, and damage callbacks stay
//! with the host; this module owns the scalar continuation and the exact
//! arithmetic/guards from `PhysicsUpdate.cpp`.

use serde::{Deserialize, Serialize};

/// C++ `DEFAULT_SHOCK_YAW` (`PhysicsUpdate.cpp:27`).
pub const DEFAULT_SHOCK_MAX_YAW: f32 = 0.05;
/// C++ `DEFAULT_SHOCK_PITCH` (`PhysicsUpdate.cpp:28`).
pub const DEFAULT_SHOCK_MAX_PITCH: f32 = 0.025;
/// C++ `DEFAULT_SHOCK_ROLL` (`PhysicsUpdate.cpp:29`).
pub const DEFAULT_SHOCK_MAX_ROLL: f32 = 0.025;
/// C++ `STUN_RELIEF_EPSILON` (`PhysicsUpdate.cpp:42`).
pub const STUN_RELIEF_EPSILON: f32 = 0.5;
/// C++ `handleBounce` pitch/roll/yaw damping (`PhysicsUpdate.cpp:502-503`).
pub const BOUNCE_YPR_DAMPING: f32 = 0.7;

/// One scaled random-rotation increment produced by `apply_random_rotation`.
/// The host needs the increment (rather than the accumulated rate) for its
/// immediate pitch/roll transform kick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShockRotationImpulse {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
}

/// Positional archive continuation written by C++ `PhysicsBehavior::xfer`.
///
/// This wire record deliberately excludes authored module data (`resistance`
/// and the maximum rotation rates): those values belong to the receiving
/// template and are not overwritten by a load. Its zero defaults are archive
/// defaults; unlike live shock state, a default wire `up_z` is `0.0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShockPhysicsContinuation {
    /// C++ `IS_STUNNED` residual (`u32::MAX` = armed with no duration, 0 = clear).
    pub stun_frames: u32,
    /// C++ `PhysicsBehavior::m_yawRate`.
    pub yaw_rate: f32,
    /// C++ `PhysicsBehavior::m_pitchRate`.
    pub pitch_rate: f32,
    /// C++ `PhysicsBehavior::m_rollRate`.
    pub roll_rate: f32,
    /// C++ `ALLOW_BOUNCE` physics flag residual.
    pub allow_bounce: bool,
    /// Shock-contact airborne latch used while the host splits the C++ update
    /// into force, motion, and stun-contact phases.
    pub was_airborne: bool,
    /// First ground contact while stunned (`STUNNED_FLAILING` → `STUNNED`).
    pub grounded_once: bool,
    /// C++ transform Z-up residual (1 upright, negative inverted).
    pub up_z: f32,
}

/// Shock physics state owned by one object.
///
/// `stun_frames` is the host representation of C++ `IS_STUNNED`: the original
/// `setStunned(true)` arms no countdown, so Main uses `u32::MAX` as the
/// no-duration sentinel and zero as clear. `was_airborne` and `grounded_once`
/// continue the same contact phase across Main's split motion/stun callbacks.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShockPhysicsState {
    /// C++ `IS_STUNNED` residual (`u32::MAX` = armed with no duration, 0 = clear).
    #[serde(default)]
    pub stun_frames: u32,
    /// C++ `PhysicsBehavior::m_yawRate`.
    #[serde(default)]
    pub yaw_rate: f32,
    /// C++ `PhysicsBehavior::m_pitchRate`.
    #[serde(default)]
    pub pitch_rate: f32,
    /// C++ `PhysicsBehavior::m_rollRate`.
    #[serde(default)]
    pub roll_rate: f32,
    /// C++ `ALLOW_BOUNCE` physics flag residual.
    #[serde(default)]
    pub allow_bounce: bool,
    /// Shock-contact airborne latch used while the host splits the C++ update
    /// into force, motion, and stun-contact phases.
    #[serde(default)]
    pub was_airborne: bool,
    /// First ground contact while stunned (`STUNNED_FLAILING` → `STUNNED`).
    #[serde(default)]
    pub grounded_once: bool,
    /// C++ transform Z-up residual (1 upright, negative inverted). Main's host
    /// transform is Y-up and writes the mapped world-up component here.
    #[serde(default = "ShockPhysicsState::default_up_z")]
    pub up_z: f32,
    /// C++ `PhysicsBehaviorModuleData::m_shockResistance`.
    #[serde(default)]
    pub resistance: f32,
    /// C++ `PhysicsBehaviorModuleData::m_shockMaxYaw`.
    #[serde(default = "ShockPhysicsState::default_max_yaw")]
    pub max_yaw: f32,
    /// C++ `PhysicsBehaviorModuleData::m_shockMaxPitch`.
    #[serde(default = "ShockPhysicsState::default_max_pitch")]
    pub max_pitch: f32,
    /// C++ `PhysicsBehaviorModuleData::m_shockMaxRoll`.
    #[serde(default = "ShockPhysicsState::default_max_roll")]
    pub max_roll: f32,
}

impl Default for ShockPhysicsState {
    fn default() -> Self {
        Self {
            stun_frames: 0,
            yaw_rate: 0.0,
            pitch_rate: 0.0,
            roll_rate: 0.0,
            allow_bounce: false,
            was_airborne: false,
            grounded_once: false,
            up_z: Self::default_up_z(),
            resistance: 0.0,
            max_yaw: Self::default_max_yaw(),
            max_pitch: Self::default_max_pitch(),
            max_roll: Self::default_max_roll(),
        }
    }
}

impl ShockPhysicsState {
    pub(crate) const fn default_up_z() -> f32 {
        1.0
    }

    pub(crate) const fn default_max_yaw() -> f32 {
        DEFAULT_SHOCK_MAX_YAW
    }

    pub(crate) const fn default_max_pitch() -> f32 {
        DEFAULT_SHOCK_MAX_PITCH
    }

    pub(crate) const fn default_max_roll() -> f32 {
        DEFAULT_SHOCK_MAX_ROLL
    }

    /// Construct the per-object copy of the authored physics module values.
    /// Positive-nonzero INI validation and Main's nonnegative mass/resistance
    /// normalization remain template/construction policy; the values are
    /// stored exactly as supplied here, as in the C++ module-data copy.
    pub fn from_module_data(
        resistance: f32,
        max_yaw: f32,
        max_pitch: f32,
        max_roll: f32,
        allow_bounce: bool,
    ) -> Self {
        Self {
            resistance,
            max_yaw,
            max_pitch,
            max_roll,
            allow_bounce,
            ..Self::default()
        }
    }

    /// Capture only the continuation fields written by C++ `PhysicsBehavior::xfer`.
    pub fn continuation(&self) -> ShockPhysicsContinuation {
        ShockPhysicsContinuation {
            stun_frames: self.stun_frames,
            yaw_rate: self.yaw_rate,
            pitch_rate: self.pitch_rate,
            roll_rate: self.roll_rate,
            allow_bounce: self.allow_bounce,
            was_airborne: self.was_airborne,
            grounded_once: self.grounded_once,
            up_z: self.up_z,
        }
    }

    /// Restore the positional continuation without overwriting authored module
    /// data already seeded on the receiving object (`resistance`, `max_yaw`,
    /// `max_pitch`, and `max_roll`).
    pub fn apply_continuation(&mut self, continuation: ShockPhysicsContinuation) {
        self.stun_frames = continuation.stun_frames;
        self.yaw_rate = continuation.yaw_rate;
        self.pitch_rate = continuation.pitch_rate;
        self.roll_rate = continuation.roll_rate;
        self.allow_bounce = continuation.allow_bounce;
        self.was_airborne = continuation.was_airborne;
        self.grounded_once = continuation.grounded_once;
        self.up_z = continuation.up_z;
    }

    /// C++ `PhysicsBehavior::applyShock` (`PhysicsUpdate.cpp:342-349`):
    /// resistance is clamped to `[0, 1]` before scaling the incoming force.
    /// Division by mass and admission into pending acceleration remain the
    /// caller's `applyForce` operation.
    pub fn resisted_force(&self, force: glam::Vec3) -> glam::Vec3 {
        force * (1.0 - self.resistance.clamp(0.0, 1.0))
    }

    /// C++ `PhysicsBehavior::applyRandomRotation` (`PhysicsUpdate.cpp:355-372`).
    ///
    /// The caller supplies the three `GameLogicRandomValue(-1, 1)` draws in
    /// yaw/pitch/roll order. Rates accumulate rather than replace, and the
    /// stick-to-ground guard returns before bounce is enabled. Returns whether
    /// the rotation was applied.
    pub fn apply_random_rotation(
        &mut self,
        stick_to_ground: bool,
        yaw_modifier: f32,
        pitch_modifier: f32,
        roll_modifier: f32,
    ) -> Option<ShockRotationImpulse> {
        if stick_to_ground {
            return None;
        }
        self.allow_bounce = true;
        let impulse = ShockRotationImpulse {
            yaw: self.max_yaw * yaw_modifier,
            pitch: self.max_pitch * pitch_modifier,
            roll: self.max_roll * roll_modifier,
        };
        self.yaw_rate += impulse.yaw;
        self.pitch_rate += impulse.pitch;
        self.roll_rate += impulse.roll;
        Some(impulse)
    }

    /// C++ `PhysicsBehavior::applyYPRDamping` (`PhysicsUpdate.cpp:568-574`).
    /// The original scales pitch, roll, then yaw; multiplication is exact and
    /// no epsilon zeroing or clamping is applied here.
    pub fn apply_ypr_damping(&mut self, factor: f32) {
        self.pitch_rate *= factor;
        self.roll_rate *= factor;
        self.yaw_rate *= factor;
    }

    /// C++ `handleBounce` rotational damping (`PhysicsUpdate.cpp:502-503`).
    pub fn apply_bounce_ypr_damping(&mut self) {
        self.apply_ypr_damping(BOUNCE_YPR_DAMPING);
    }

    /// Main's no-longer-stunned contact cleanup: apply the ground-friction
    /// rotational decay (`1 - DEFAULT_LATERAL_FRICTION` = 0.85) and then clear
    /// only a tiny yaw residue. The yaw-only epsilon is a host split-update
    /// compatibility quirk and deliberately does not clear pitch or roll.
    pub fn damp_unstunned_rotation(&mut self) {
        self.apply_ypr_damping(0.85);
        if self.yaw_rate.abs() < 1e-4 {
            self.yaw_rate = 0.0;
        }
    }

    /// C++ `resetDynamicPhysics` rotation-rate reset (`PhysicsUpdate.cpp:403-413`).
    /// Velocity, acceleration, turning, and other physics flags remain owned by
    /// the enclosing physics state.
    pub fn clear_rotation_rates(&mut self) {
        self.yaw_rate = 0.0;
        self.pitch_rate = 0.0;
        self.roll_rate = 0.0;
    }

    /// Arm Main's no-duration representation of C++ `setStunned(true)`.
    /// A new shock also restarts the host's first-ground-contact latch so the
    /// flailing-to-stunned transition is observable for the new toss.
    pub fn arm_no_duration_stun(&mut self) {
        self.stun_frames = u32::MAX;
        self.grounded_once = false;
    }

    /// Clear the stunned flag residual.
    pub fn clear_stun(&mut self) {
        self.stun_frames = 0;
    }

    /// Main's split-update form of the C++ stun relief test
    /// (`PhysicsUpdate.cpp:671-682`): clear when every velocity component is
    /// below `STUN_RELIEF_EPSILON`, or when terrain contact is no longer
    /// significant. The host vertical axis is Y for C++ Z.
    ///
    /// `already_on_ground` and `was_significantly_airborne` preserve the
    /// landing-frame deferral caused by Main splitting the original single
    /// physics update into contact phases: once first ground contact has been
    /// observed, a still-fast tumbling body keeps stun instead of clearing in
    /// the shallow height band. Returns true exactly when this call cleared
    /// the stun residual.
    pub fn clear_stun_for_relief(
        &mut self,
        velocity: glam::Vec3,
        already_on_ground: bool,
        was_significantly_airborne: bool,
        significantly_above_terrain: bool,
    ) -> bool {
        if self.stun_frames == 0 {
            return false;
        }
        let vel_settled = velocity.x.abs() < STUN_RELIEF_EPSILON
            && velocity.y.abs() < STUN_RELIEF_EPSILON
            && velocity.z.abs() < STUN_RELIEF_EPSILON;
        if self.grounded_once
            && !vel_settled
            && (already_on_ground || was_significantly_airborne)
        {
            return false;
        }
        if vel_settled
            || (!significantly_above_terrain && velocity.y.abs() < STUN_RELIEF_EPSILON)
        {
            self.clear_stun();
            return true;
        }
        false
    }

    /// Store the host-transform world-up component. Main clamps the sampled
    /// matrix axis to the representable unit-vector range before using it as
    /// the C++ upside-down splat witness.
    pub fn sync_up_z_from_host_up(&mut self, host_up_y: f32) {
        self.up_z = host_up_y.clamp(-1.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_data_defaults_match_cpp_ctor() {
        let state = ShockPhysicsState::default();
        assert_eq!(state.resistance, 0.0);
        assert_eq!(state.max_yaw, 0.05, "PhysicsUpdate.cpp:27,93");
        assert_eq!(state.max_pitch, 0.025, "PhysicsUpdate.cpp:28,94");
        assert_eq!(state.max_roll, 0.025, "PhysicsUpdate.cpp:29,95");
        assert_eq!(state.stun_frames, 0);
        assert_eq!(state.yaw_rate, 0.0);
        assert_eq!(state.pitch_rate, 0.0);
        assert_eq!(state.roll_rate, 0.0);
        assert!(!state.allow_bounce);
        assert_eq!(state.up_z, 1.0);
    }

    #[test]
    fn continuation_wire_default_is_zero_not_live_upright_default() {
        let continuation = ShockPhysicsContinuation::default();
        assert_eq!(continuation.stun_frames, 0);
        assert_eq!(continuation.yaw_rate, 0.0);
        assert_eq!(continuation.pitch_rate, 0.0);
        assert_eq!(continuation.roll_rate, 0.0);
        assert!(!continuation.allow_bounce);
        assert!(!continuation.was_airborne);
        assert!(!continuation.grounded_once);
        assert_eq!(continuation.up_z, 0.0);
        assert_eq!(ShockPhysicsState::default().up_z, 1.0);
    }

    #[test]
    fn apply_continuation_preserves_authored_module_data() {
        let mut state = ShockPhysicsState::from_module_data(0.5, 0.4, 0.3, 0.2, false);
        let continuation = ShockPhysicsContinuation {
            stun_frames: 24,
            yaw_rate: 0.4,
            pitch_rate: -0.2,
            roll_rate: 0.1,
            allow_bounce: true,
            was_airborne: false,
            grounded_once: true,
            up_z: -0.75,
        };

        state.apply_continuation(continuation);

        assert_eq!(state.continuation(), continuation);
        assert_eq!(state.resistance, 0.5);
        assert_eq!(state.max_yaw, 0.4);
        assert_eq!(state.max_pitch, 0.3);
        assert_eq!(state.max_roll, 0.2);
    }

    #[test]
    fn shock_resistance_is_clamped_before_scaling_force() {
        let force = glam::Vec3::new(100.0, 50.0, -20.0);
        let mut state = ShockPhysicsState::default();

        state.resistance = 0.25;
        assert_eq!(state.resisted_force(force), force * 0.75);

        state.resistance = -0.5;
        assert_eq!(state.resisted_force(force), force);

        state.resistance = 1.5;
        assert_eq!(state.resisted_force(force), glam::Vec3::ZERO);
    }

    #[test]
    fn random_rotation_accumulates_authored_scale_and_enables_bounce() {
        let mut state = ShockPhysicsState::from_module_data(0.0, 0.4, 0.2, 0.1, false);
        state.yaw_rate = 0.05;
        state.pitch_rate = -0.03;
        state.roll_rate = 0.02;

        let impulse = state.apply_random_rotation(false, 0.5, -0.25, 1.0).expect("unstuck rotation applies");
        assert_eq!(impulse.yaw, 0.4 * 0.5);
        assert_eq!(impulse.pitch, 0.2 * -0.25);
        assert_eq!(impulse.roll, 0.1);
        assert_eq!(state.yaw_rate, 0.05 + 0.4 * 0.5);
        assert_eq!(state.pitch_rate, -0.03 + 0.2 * -0.25);
        assert_eq!(state.roll_rate, 0.02 + 0.1);
        assert!(state.allow_bounce);
    }

    #[test]
    fn stick_to_ground_random_rotation_returns_before_all_writes() {
        let mut state = ShockPhysicsState::from_module_data(0.0, 0.4, 0.2, 0.1, false);
        assert!(state.apply_random_rotation(true, 1.0, 1.0, 1.0).is_none());
        assert_eq!(state.yaw_rate, 0.0);
        assert_eq!(state.pitch_rate, 0.0);
        assert_eq!(state.roll_rate, 0.0);
        assert!(!state.allow_bounce);
    }

    #[test]
    fn ypr_damping_scales_every_rate_without_zeroing() {
        let mut state = ShockPhysicsState::default();
        state.yaw_rate = 0.5;
        state.pitch_rate = -0.25;
        state.roll_rate = 0.125;
        state.apply_ypr_damping(0.7);
        assert_eq!(state.yaw_rate, 0.35);
        assert_eq!(state.pitch_rate, -0.175);
        assert_eq!(state.roll_rate, 0.0875);

        state.apply_bounce_ypr_damping();
        assert!((state.yaw_rate - 0.245).abs() < 1e-7);
        assert!((state.pitch_rate + 0.1225).abs() < 1e-7);
        assert!((state.roll_rate - 0.06125).abs() < 1e-7);
    }

    #[test]
    fn unstunned_rotation_decay_zeroes_only_tiny_yaw() {
        let mut state = ShockPhysicsState::default();
        state.yaw_rate = 0.00009;
        state.pitch_rate = 0.00009;
        state.roll_rate = -0.00009;
        state.damp_unstunned_rotation();
        assert_eq!(state.yaw_rate, 0.0);
        assert_ne!(state.pitch_rate, 0.0);
        assert_ne!(state.roll_rate, 0.0);

        state.yaw_rate = 0.001;
        state.damp_unstunned_rotation();
        assert!((state.yaw_rate - 0.00085f32).abs() < 1e-7);
    }

    #[test]
    fn reset_dynamic_rotation_clears_rates_only() {
        let mut state = ShockPhysicsState::default();
        state.yaw_rate = 1.0;
        state.pitch_rate = 2.0;
        state.roll_rate = 3.0;
        state.stun_frames = u32::MAX;
        state.allow_bounce = true;
        state.clear_rotation_rates();
        assert_eq!(state.yaw_rate, 0.0);
        assert_eq!(state.pitch_rate, 0.0);
        assert_eq!(state.roll_rate, 0.0);
        assert_eq!(state.stun_frames, u32::MAX);
        assert!(state.allow_bounce);
    }

    #[test]
    fn no_duration_stun_uses_sentinel_and_rearms_first_contact() {
        let mut state = ShockPhysicsState::default();
        state.grounded_once = true;
        state.arm_no_duration_stun();
        assert_eq!(state.stun_frames, u32::MAX);
        assert!(!state.grounded_once);
    }

    #[test]
    fn stun_relief_requires_strict_epsilon_on_every_axis() {
        let mut state = ShockPhysicsState::default();
        state.arm_no_duration_stun();
        assert!(state.clear_stun_for_relief(
            glam::Vec3::new(0.49, -0.49, 0.49),
            false,
            true,
            true,
        ));

        state.arm_no_duration_stun();
        assert!(!state.clear_stun_for_relief(
            glam::Vec3::new(0.5, 0.0, 0.0),
            false,
            true,
            true,
        ));
        assert_eq!(state.stun_frames, u32::MAX);
    }

    #[test]
    fn stun_relief_terrain_clause_still_requires_vertical_settle() {
        let mut state = ShockPhysicsState::default();
        state.arm_no_duration_stun();
        // In the shallow height band but still falling fast: no relief.
        assert!(!state.clear_stun_for_relief(
            glam::Vec3::new(2.0, -2.0, 0.0),
            false,
            true,
            false,
        ));
        // The same horizontal speed clears through the terrain clause once
        // the vertical component is under the strict epsilon.
        assert!(state.clear_stun_for_relief(
            glam::Vec3::new(2.0, -0.49, 0.0),
            false,
            true,
            false,
        ));
    }

    #[test]
    fn grounded_fast_tumble_defers_relief_after_first_contact() {
        let mut state = ShockPhysicsState::default();
        state.arm_no_duration_stun();
        state.grounded_once = true;
        assert!(!state.clear_stun_for_relief(
            glam::Vec3::new(1.0, -0.49, 0.0),
            true,
            true,
            false,
        ));
        assert_eq!(state.stun_frames, u32::MAX);
    }

    #[test]
    fn transform_up_witness_is_clamped_to_unit_range() {
        let mut state = ShockPhysicsState::default();
        state.sync_up_z_from_host_up(2.0);
        assert_eq!(state.up_z, 1.0);
        state.sync_up_z_from_host_up(-2.0);
        assert_eq!(state.up_z, -1.0);
        state.sync_up_z_from_host_up(0.25);
        assert_eq!(state.up_z, 0.25);
    }
}
