//! C++ `PhysicsBehavior` friction modifiers and airborne/contact flags.
//!
//! The authored forward/lateral/Z/aerodynamic friction values remain module
//! data in the host. This state owns only the per-object runtime continuation:
//! OCL/locomotor friction and bounciness modifiers, the mutable physics flags
//! that airborne and ground-contact behavior rereads, and Main's split-update
//! ground-collision latches.

use serde::{Deserialize, Serialize};

/// C++ `MIN_AERO_FRICTION` (`PhysicsUpdate.cpp:38`).
pub const MIN_AERO_FRICTION: f32 = 0.0;
/// C++ `MIN_NON_AERO_FRICTION` (`PhysicsUpdate.cpp:39`).
pub const MIN_NON_AERO_FRICTION: f32 = 0.01;
/// C++ `MAX_FRICTION` (`PhysicsUpdate.cpp:40`).
pub const MAX_FRICTION: f32 = 0.99;
/// C++ ultra-accurate locomotor `EXTRA_FRIC` (`Locomotor.cpp:921`).
pub const ULTRA_ACCURATE_EXTRA_FRICTION: f32 = 0.5;

/// Physics friction/contact state owned by one object.
///
/// Default state is the C++ `PhysicsBehavior` constructor's zero/clear state
/// for the friction modifiers and physics flags. `original_allow_bounce` also
/// defaults clear here; Main seeds it from the authored allow-bounce bit when
/// constructing an object, preserving the existing Rust initialization.
/// `pending_ground_collide` and `landing_splat_done` are host split-update
/// continuations of the original synchronous landing callback; both start
/// clear as well.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PhysicsMotionState {
    /// C++ `PhysicsBehavior::m_extraFriction`.
    #[serde(default)]
    pub extra_friction: f32,
    /// C++ `PhysicsBehavior::m_extraBounciness`.
    #[serde(default)]
    pub extra_bounciness: f32,
    /// C++ `PhysicsBehavior::m_originalAllowBounce` backup consulted when a
    /// bounce produces no positive rebound force.
    #[serde(default)]
    pub original_allow_bounce: bool,
    /// C++ `APPLY_FRICTION2D_WHEN_AIRBORNE` physics flag.
    #[serde(default)]
    pub apply_friction_2d_when_airborne: bool,
    /// C++ `STICK_TO_GROUND` physics flag.
    #[serde(default)]
    pub stick_to_ground: bool,
    /// C++ `ALLOW_TO_FALL` physics flag.
    #[serde(default)]
    pub allow_to_fall: bool,
    /// C++ `IS_IN_FREEFALL` physics flag.
    #[serde(default)]
    pub is_in_freefall: bool,
    /// C++ `WAS_AIRBORNE_LAST_FRAME` physics flag.
    #[serde(default)]
    pub was_airborne_last_frame: bool,
    /// Host continuation for the synchronous C++ ground `onCollide(NULL)` call.
    #[serde(default)]
    pub pending_ground_collide: bool,
    /// Host split-frame latch preventing a second landing splat in one frame.
    #[serde(default)]
    pub landing_splat_done: bool,
}

impl PhysicsMotionState {
    /// C++ `PhysicsBehavior::getAerodynamicFriction`. The original uses two
    /// ordinary floating-point comparisons; preserving that order (rather than
    /// a clamp helper) also preserves its NaN pass-through behavior.
    pub fn effective_aerodynamic_friction(&self, module_friction: f32) -> f32 {
        let mut friction = module_friction + self.extra_friction;
        if friction < MIN_AERO_FRICTION {
            friction = MIN_AERO_FRICTION;
        }
        if friction > MAX_FRICTION {
            friction = MAX_FRICTION;
        }
        friction
    }

    /// C++ `PhysicsBehavior::getForwardFriction`.
    pub fn effective_forward_friction(&self, module_friction: f32) -> f32 {
        self.effective_non_aero_friction(module_friction)
    }

    /// C++ `PhysicsBehavior::getLateralFriction`.
    pub fn effective_lateral_friction(&self, module_friction: f32) -> f32 {
        self.effective_non_aero_friction(module_friction)
    }

    /// C++ `PhysicsBehavior::getZFriction`.
    pub fn effective_z_friction(&self, module_friction: f32) -> f32 {
        self.effective_non_aero_friction(module_friction)
    }

    fn effective_non_aero_friction(&self, module_friction: f32) -> f32 {
        let mut friction = module_friction + self.extra_friction;
        if friction < MIN_NON_AERO_FRICTION {
            friction = MIN_NON_AERO_FRICTION;
        }
        if friction > MAX_FRICTION {
            friction = MAX_FRICTION;
        }
        friction
    }

    /// C++ `Locomotor::setPhysicsOptions`: the locomotor's authored extra 2D
    /// friction plus the ultra-accurate bonus replaces `m_extraFriction`.
    pub fn locomotor_extra_friction(extra_2d_friction: f32, ultra_accurate: bool) -> f32 {
        extra_2d_friction
            + if ultra_accurate {
                ULTRA_ACCURATE_EXTRA_FRICTION
            } else {
                0.0
            }
    }

    /// C++ ground-contact transition: `ALLOW_TO_FALL` is always cleared once
    /// the object reaches the ground (`PhysicsUpdate.cpp:762-763`).
    pub fn clear_allow_to_fall_on_ground(&mut self) {
        self.allow_to_fall = false;
    }

    /// C++ end-of-update airborne latch. Grounded objects always leave
    /// freefall (`PhysicsUpdate.cpp:872-879`); the previous-frame airborne
    /// witness is then overwritten even when the object never left the ground
    /// (`PhysicsUpdate.cpp:895-896`).
    pub fn finish_frame_airborne(&mut self, airborne_at_end: bool) {
        if !airborne_at_end {
            self.is_in_freefall = false;
        }
        self.was_airborne_last_frame = airborne_at_end;
    }

    /// Arm the host continuation for C++'s synchronous ground collision.
    pub fn mark_pending_ground_collide(&mut self) {
        self.pending_ground_collide = true;
    }

    /// Consume the host ground-collision continuation exactly once.
    pub fn take_pending_ground_collide(&mut self) -> bool {
        std::mem::take(&mut self.pending_ground_collide)
    }

    /// Mark that this frame's landing splat continuation has already run.
    pub fn mark_landing_splat_done(&mut self) {
        self.landing_splat_done = true;
    }

    /// Main clears the split-frame splat latch before the next collision pass.
    pub fn clear_frame_landing_splat(&mut self) {
        self.landing_splat_done = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_defaults_match_cpp_physics_behavior() {
        let state = PhysicsMotionState::default();
        assert_eq!(state.extra_friction, 0.0);
        assert_eq!(state.extra_bounciness, 0.0);
        assert!(!state.apply_friction_2d_when_airborne);
        assert!(!state.stick_to_ground);
        assert!(!state.allow_to_fall);
        assert!(!state.is_in_freefall);
        assert!(!state.was_airborne_last_frame);
        assert!(!state.pending_ground_collide);
        assert!(!state.landing_splat_done);
    }

    #[test]
    fn bounce_backup_defaults_clear_until_main_seeds_authored_value() {
        // C++ declares m_originalAllowBounce but never initializes or Xfers it.
        // The zero Rust default is only a safe pre-seeding representation; Main
        // object construction installs the authored allow-bounce value.
        assert!(!PhysicsMotionState::default().original_allow_bounce);
    }

    #[test]
    fn non_aero_friction_adds_extra_then_applies_cpp_bounds() {
        let mut state = PhysicsMotionState::default();
        assert_eq!(state.effective_forward_friction(0.15), 0.15);
        assert_eq!(state.effective_lateral_friction(0.15), 0.15);
        assert_eq!(state.effective_z_friction(0.8), 0.8);

        state.extra_friction = -1.0;
        assert_eq!(state.effective_forward_friction(0.15), MIN_NON_AERO_FRICTION);
        assert_eq!(state.effective_lateral_friction(0.0), MIN_NON_AERO_FRICTION);
        assert_eq!(state.effective_z_friction(0.8), MIN_NON_AERO_FRICTION);

        state.extra_friction = 1.0;
        assert_eq!(state.effective_forward_friction(0.15), MAX_FRICTION);
    }

    #[test]
    fn aerodynamic_friction_has_zero_floor_and_same_upper_bound() {
        let mut state = PhysicsMotionState::default();
        state.extra_friction = -0.25;
        assert_eq!(state.effective_aerodynamic_friction(0.2), MIN_AERO_FRICTION);
        state.extra_friction = 2.0;
        assert_eq!(state.effective_aerodynamic_friction(0.0), MAX_FRICTION);
        state.extra_friction = 0.05;
        assert_eq!(state.effective_aerodynamic_friction(0.2), 0.25);
    }

    #[test]
    fn friction_comparison_order_preserves_nan_like_cpp() {
        let mut state = PhysicsMotionState::default();
        state.extra_friction = f32::NAN;
        assert!(state.effective_forward_friction(0.15).is_nan());
        assert!(state.effective_aerodynamic_friction(0.0).is_nan());
    }

    #[test]
    fn locomotor_extra_friction_replaces_rather_than_accumulates() {
        assert_eq!(PhysicsMotionState::locomotor_extra_friction(0.2, false), 0.2);
        assert_eq!(
            PhysicsMotionState::locomotor_extra_friction(0.2, true),
            0.2 + ULTRA_ACCURATE_EXTRA_FRICTION
        );
        assert_eq!(PhysicsMotionState::locomotor_extra_friction(0.0, true), 0.5);
    }

    #[test]
    fn ground_contact_clears_only_allow_to_fall() {
        let mut state = PhysicsMotionState::default();
        state.allow_to_fall = true;
        state.stick_to_ground = true;
        state.is_in_freefall = true;
        state.clear_allow_to_fall_on_ground();
        assert!(!state.allow_to_fall);
        assert!(state.stick_to_ground);
        assert!(state.is_in_freefall);
    }

    #[test]
    fn finish_frame_ground_clears_freefall_and_latches_not_airborne() {
        let mut state = PhysicsMotionState::default();
        state.allow_to_fall = true;
        state.is_in_freefall = true;
        state.was_airborne_last_frame = true;
        state.finish_frame_airborne(false);
        assert!(!state.is_in_freefall);
        assert!(!state.was_airborne_last_frame);
        assert!(state.allow_to_fall, "ALLOW_TO_FALL clears at ground contact earlier in the update");
    }

    #[test]
    fn finish_frame_airborne_preserves_freefall_and_latches_airborne() {
        let mut state = PhysicsMotionState::default();
        state.is_in_freefall = true;
        state.finish_frame_airborne(true);
        assert!(state.is_in_freefall);
        assert!(state.was_airborne_last_frame);
    }

    #[test]
    fn pending_ground_collide_is_consumed_exactly_once() {
        let mut state = PhysicsMotionState::default();
        assert!(!state.take_pending_ground_collide());
        state.mark_pending_ground_collide();
        assert!(state.take_pending_ground_collide());
        assert!(!state.pending_ground_collide);
        assert!(!state.take_pending_ground_collide());
    }

    #[test]
    fn landing_splat_latch_marks_and_clears_per_frame() {
        let mut state = PhysicsMotionState::default();
        state.mark_landing_splat_done();
        assert!(state.landing_splat_done);
        state.clear_frame_landing_splat();
        assert!(!state.landing_splat_done);
    }
}
