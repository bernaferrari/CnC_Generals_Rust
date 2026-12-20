//! TempWeaponBonusHelper - Manages temporary weapon bonus effects
//!
//! This helper module manages temporary weapon bonuses applied to objects,
//! such as:
//!
//! - Frenzy (increased damage/rate of fire)
//! - Armor-piercing rounds
//! - Enhanced accuracy
//! - Other temporary combat bonuses
//!
//! When a bonus is applied:
//! 1. Helper wakes up and sets the bonus condition
//! 2. Visual effects are applied (tint, animations, etc.)
//! 3. Timer starts counting down
//! 4. When timer expires, bonus is cleared
//! 5. Visual effects are removed
//!
//! Re-applying the same bonus resets the timer. Applying a different bonus
//! clears the old one first.
//!
//! Original C++ Author: Graham Smallwood (June 2003)
//! Rust conversion: 2025

use super::{DisabledMaskType, ObjectHelperInterface, UpdateSleepTime};
use crate::common::*;
use crate::object::Object;
use crate::object::drawable::TintStatus;

/// Module data for TempWeaponBonusHelper
///
/// No configuration parameters needed for this helper
#[derive(Debug, Clone)]
pub struct TempWeaponBonusHelperModuleData {}

impl TempWeaponBonusHelperModuleData {
    pub fn new() -> Self {
        Self {}
    }
}

impl Default for TempWeaponBonusHelperModuleData {
    fn default() -> Self {
        Self::new()
    }
}

/// TempWeaponBonusHelper - Manages temporary weapon bonuses
///
/// This helper is sleep-driven. It wakes when a bonus needs to be cleared,
/// clears it, and goes back to sleep.
#[derive(Debug)]
pub struct TempWeaponBonusHelper {
    /// Module data
    #[allow(dead_code)]
    module_data: TempWeaponBonusHelperModuleData,

    /// Owning object id
    owner_id: ObjectID,

    /// The current weapon bonus condition
    current_bonus: Option<WeaponBonusConditionType>,

    /// Frame when the bonus should be removed
    frame_to_remove: u32,

    /// C++ UpdateModule base state: packed next-call frame and phase.
    next_call_frame_and_phase: u32,

    /// Next wake frame
    wake_frame: u32,

    /// Current tint status (for tracking visual effects)
    current_tint: TintStatus,
}

impl TempWeaponBonusHelper {
    /// Create a new TempWeaponBonusHelper
    pub fn new(owner_id: ObjectID, module_data: TempWeaponBonusHelperModuleData) -> Self {
        Self {
            module_data,
            owner_id,
            current_bonus: None,
            frame_to_remove: 0,
            next_call_frame_and_phase: 0,
            wake_frame: u32::MAX, // Sleep forever initially
            current_tint: TintStatus::NONE,
        }
    }

    /// Apply a temporary weapon bonus
    ///
    /// # Arguments
    /// * `bonus` - The bonus type to apply
    /// * `duration` - Duration in frames
    /// * `current_frame` - Current game frame
    ///
    /// # Returns
    /// The bonus that was cleared (if different from the new bonus)
    pub fn do_temp_weapon_bonus(
        &mut self,
        bonus: WeaponBonusConditionType,
        duration: u32,
        current_frame: u32,
    ) -> Option<WeaponBonusConditionType> {
        let owner_id = self.owner_id;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(owner_id, |owner_guard| {
            return self.transition_bonus(
                bonus,
                duration,
                current_frame,
                Some(&mut *owner_guard),
            );
            });
        // Preserve the standalone helper's historical behavior when the
        // owner cannot be resolved: helper state and timer still transition.
        self.transition_bonus(bonus, duration, current_frame, None)
    }

    /// Apply a bonus directly to the object that owns this helper. Object
    /// methods already hold the owner mutably, so a global registry lookup
    /// here would re-enter that same object.
    pub(crate) fn do_temp_weapon_bonus_in_owner(
        &mut self,
        bonus: WeaponBonusConditionType,
        duration: u32,
        current_frame: u32,
        owner: &mut Object,
    ) {
        let _ = self.transition_bonus(bonus, duration, current_frame, Some(owner));
    }

    /// Shared bonus transition used by both the global standalone adapter and
    /// Object's owner-explicit path. Owner effects stay interleaved with state
    /// updates in the same clear -> set -> timer -> tint order.
    fn transition_bonus(
        &mut self,
        bonus: WeaponBonusConditionType,
        duration: u32,
        current_frame: u32,
        mut owner: Option<&mut Object>,
    ) -> Option<WeaponBonusConditionType> {
        let cleared_bonus = if self.current_bonus.is_some_and(|current| current != bonus) {
            self.clear_bonus_with_owner(owner.as_deref_mut())
        } else {
            None
        };

        if let Some(owner) = owner.as_deref_mut() {
            owner.set_weapon_bonus_condition(bonus);
        }
        self.current_bonus = Some(bonus);
        self.frame_to_remove = current_frame + duration;
        if let Some(owner) = owner.as_deref_mut() {
            if let Some(drawable) = owner.get_drawable() {
                if let Ok(mut draw_guard) = drawable.write() {
                    draw_guard.set_tint_status(TintStatus::FRENZY);
                }
            }
        }
        self.current_tint = match bonus {
            WeaponBonusConditionType::FrenzyOne
            | WeaponBonusConditionType::FrenzyTwo
            | WeaponBonusConditionType::FrenzyThree => TintStatus::FRENZY,
            _ => TintStatus::NONE,
        };
        self.wake_frame = self.frame_to_remove;
        cleared_bonus
    }

    /// Clear the current weapon bonus
    pub fn clear_temp_weapon_bonus(&mut self) -> Option<WeaponBonusConditionType> {
        let owner_id = self.owner_id;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object_mut(owner_id, |owner_guard| {
            return self.clear_bonus_with_owner(Some(&mut *owner_guard));
            });
        self.clear_bonus_with_owner(None)
    }

    fn clear_bonus_with_owner(
        &mut self,
        mut owner: Option<&mut Object>,
    ) -> Option<WeaponBonusConditionType> {
        if let Some(cleared) = self.current_bonus.take() {
            if let Some(owner) = owner.as_deref_mut() {
                owner.clear_weapon_bonus_condition(cleared);
            }
            self.frame_to_remove = 0;
            self.current_tint = TintStatus::NONE;
            self.wake_frame = u32::MAX; // Sleep forever

            if let Some(owner) = owner.as_deref_mut() {
                if let Some(drawable) = owner.get_drawable() {
                    if let Ok(mut draw_guard) = drawable.write() {
                        draw_guard.clear_tint_status(TintStatus::FRENZY);
                    }
                }
            }

            Some(cleared)
        } else {
            None
        }
    }

    /// Get the current bonus being tracked
    pub fn get_current_bonus(&self) -> Option<WeaponBonusConditionType> {
        self.current_bonus
    }

    /// Get the frame when bonus should be removed
    pub fn get_frame_to_remove(&self) -> u32 {
        self.frame_to_remove
    }

    /// Check if a bonus is currently active
    pub fn has_active_bonus(&self) -> bool {
        self.current_bonus.is_some()
    }

    /// Get time remaining until bonus expires
    pub fn get_time_remaining(&self, current_frame: u32) -> u32 {
        if current_frame >= self.frame_to_remove {
            0
        } else {
            self.frame_to_remove - current_frame
        }
    }


    /// Owner-explicit variant of [`ObjectHelperInterface::update`].
    ///
    /// `Object::update` passes itself here instead of the helper re-finding its
    /// owner through `TheGameLogic::find_object_by_id(self.owner_id)` (the path
    /// `clear_temp_weapon_bonus` takes), which never returns in isolated/local-instance
    /// contexts. Logic mirrors the C++ TempWeaponBonusHelper update (Graham Smallwood,
    /// June 2003 — see file header) and matches the trait impl minus the global lookup.
    pub fn update_in_owner(&mut self, current_frame: u32, owner: &mut Object) -> UpdateSleepTime {
        // We are sleep-driven, so seeing an update means our timer is ready
        debug_assert!(
            self.frame_to_remove <= current_frame,
            "TempWeaponBonusHelper woke up too soon"
        );

        // Clear the weapon bonus directly on the owner (mirrors
        // clear_temp_weapon_bonus without the global owner lookup).
        if let Some(cleared) = self.current_bonus.take() {
            self.frame_to_remove = 0;
            self.current_tint = TintStatus::NONE;
            self.wake_frame = u32::MAX; // Sleep forever

            owner.clear_weapon_bonus_condition(cleared);
            if let Some(drawable) = owner.get_drawable() {
                if let Ok(mut draw_guard) = drawable.write() {
                    draw_guard.clear_tint_status(TintStatus::FRENZY);
                }
            }
        }

        // Sleep forever until next bonus is applied
        UpdateSleepTime::Forever
    }
}

impl ObjectHelperInterface for TempWeaponBonusHelper {
    fn update(&mut self, current_frame: u32) -> UpdateSleepTime {
        // We are sleep-driven, so seeing an update means our timer is ready
        debug_assert!(
            self.frame_to_remove <= current_frame,
            "TempWeaponBonusHelper woke up too soon"
        );

        // Clear the weapon bonus
        self.clear_temp_weapon_bonus();

        // Sleep forever until next bonus is applied
        UpdateSleepTime::Forever
    }

    fn get_module_name(&self) -> &str {
        "TempWeaponBonusHelper"
    }

    fn sleep_until(&mut self, wake_frame: u32) {
        self.wake_frame = wake_frame;
    }

    /// Temp weapon bonus helper must process all disabled types
    fn get_disabled_types_to_process(&self) -> DisabledMaskType {
        DisabledMaskType::All
    }
}

fn weapon_bonus_to_cpp_value(bonus: Option<WeaponBonusConditionType>) -> u32 {
    match bonus {
        None => u32::MAX,
        Some(WeaponBonusConditionType::Garrisoned) => 0,
        Some(WeaponBonusConditionType::Horde) => 1,
        Some(WeaponBonusConditionType::ContinuousFireMean) => 2,
        Some(WeaponBonusConditionType::ContinuousFireFast) => 3,
        Some(WeaponBonusConditionType::Nationalism) => 4,
        Some(WeaponBonusConditionType::PlayerUpgrade) => 5,
        Some(WeaponBonusConditionType::DroneSpotting) => 6,
        Some(WeaponBonusConditionType::Demoralized) => 7,
        Some(WeaponBonusConditionType::Enthusiastic) => 8,
        Some(WeaponBonusConditionType::Veteran) => 9,
        Some(WeaponBonusConditionType::Elite) => 10,
        Some(WeaponBonusConditionType::Hero) => 11,
        Some(WeaponBonusConditionType::BattleplanBombardment) => 12,
        Some(WeaponBonusConditionType::BattleplanHoldtheLine) => 13,
        Some(WeaponBonusConditionType::BattleplanSearchAndDestroy) => 14,
        Some(WeaponBonusConditionType::Subliminal) => 15,
        Some(WeaponBonusConditionType::SoloHumanEasy) => 16,
        Some(WeaponBonusConditionType::SoloHumanNormal) => 17,
        Some(WeaponBonusConditionType::SoloHumanHard) => 18,
        Some(WeaponBonusConditionType::SoloAiEasy) => 19,
        Some(WeaponBonusConditionType::SoloAiNormal) => 20,
        Some(WeaponBonusConditionType::SoloAiHard) => 21,
        Some(WeaponBonusConditionType::TargetFaerieFire) => 22,
        Some(WeaponBonusConditionType::Fanaticism) => 23,
        Some(WeaponBonusConditionType::FrenzyOne) => 24,
        Some(WeaponBonusConditionType::FrenzyTwo) => 25,
        Some(WeaponBonusConditionType::FrenzyThree) => 26,
    }
}

fn weapon_bonus_from_cpp_value(value: u32) -> Option<WeaponBonusConditionType> {
    match value {
        u32::MAX => None,
        0 => Some(WeaponBonusConditionType::Garrisoned),
        1 => Some(WeaponBonusConditionType::Horde),
        2 => Some(WeaponBonusConditionType::ContinuousFireMean),
        3 => Some(WeaponBonusConditionType::ContinuousFireFast),
        4 => Some(WeaponBonusConditionType::Nationalism),
        5 => Some(WeaponBonusConditionType::PlayerUpgrade),
        6 => Some(WeaponBonusConditionType::DroneSpotting),
        7 => Some(WeaponBonusConditionType::Demoralized),
        8 => Some(WeaponBonusConditionType::Enthusiastic),
        9 => Some(WeaponBonusConditionType::Veteran),
        10 => Some(WeaponBonusConditionType::Elite),
        11 => Some(WeaponBonusConditionType::Hero),
        12 => Some(WeaponBonusConditionType::BattleplanBombardment),
        13 => Some(WeaponBonusConditionType::BattleplanHoldtheLine),
        14 => Some(WeaponBonusConditionType::BattleplanSearchAndDestroy),
        15 => Some(WeaponBonusConditionType::Subliminal),
        16 => Some(WeaponBonusConditionType::SoloHumanEasy),
        17 => Some(WeaponBonusConditionType::SoloHumanNormal),
        18 => Some(WeaponBonusConditionType::SoloHumanHard),
        19 => Some(WeaponBonusConditionType::SoloAiEasy),
        20 => Some(WeaponBonusConditionType::SoloAiNormal),
        21 => Some(WeaponBonusConditionType::SoloAiHard),
        22 => Some(WeaponBonusConditionType::TargetFaerieFire),
        23 => Some(WeaponBonusConditionType::Fanaticism),
        24 => Some(WeaponBonusConditionType::FrenzyOne),
        25 => Some(WeaponBonusConditionType::FrenzyTwo),
        26 => Some(WeaponBonusConditionType::FrenzyThree),
        _ => None,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_temp_weapon_bonus_helper_creation() {
        let data = TempWeaponBonusHelperModuleData::new();
        let helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        assert_eq!(helper.current_bonus, None);
        assert_eq!(helper.frame_to_remove, 0);
        assert_eq!(helper.wake_frame, u32::MAX);
        assert_eq!(helper.current_tint, TintStatus::NONE);
        assert!(!helper.has_active_bonus());
    }

    #[test]
    fn test_apply_weapon_bonus() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        let current_frame = 100;
        let duration = 150; // 5 seconds at 30 FPS

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, duration, current_frame);

        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::FrenzyOne));
        assert_eq!(helper.frame_to_remove, current_frame + duration);
        assert_eq!(helper.wake_frame, current_frame + duration);
        assert_eq!(helper.current_tint, TintStatus::FRENZY);
        assert!(helper.has_active_bonus());
    }

    #[test]
    fn test_clear_weapon_bonus() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 150, 100);
        assert!(helper.has_active_bonus());

        let cleared = helper.clear_temp_weapon_bonus();

        assert_eq!(cleared, Some(WeaponBonusConditionType::FrenzyOne));
        assert!(!helper.has_active_bonus());
        assert_eq!(helper.current_bonus, None);
        assert_eq!(helper.frame_to_remove, 0);
        assert_eq!(helper.current_tint, TintStatus::NONE);
        assert_eq!(helper.wake_frame, u32::MAX);
    }

    #[test]
    fn test_reapply_same_bonus() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        // Apply frenzy for 150 frames
        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 150, 100);
        assert_eq!(helper.frame_to_remove, 250);

        // Reapply frenzy for 90 frames - should reset timer
        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 90, 120);
        assert_eq!(helper.frame_to_remove, 210); // 120 + 90
        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::FrenzyOne));
        assert_eq!(helper.current_tint, TintStatus::FRENZY);
    }

    #[test]
    fn test_apply_different_bonus() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        // Apply frenzy
        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 150, 100);
        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::FrenzyOne));

        // Apply fanaticism - should clear frenzy
        let cleared = helper.do_temp_weapon_bonus(WeaponBonusConditionType::Fanaticism, 90, 120);

        assert_eq!(cleared, Some(WeaponBonusConditionType::FrenzyOne));
        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::Fanaticism));
        assert_eq!(helper.frame_to_remove, 210);
    }

    #[test]
    fn test_time_remaining() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 300, 100);

        assert_eq!(helper.get_time_remaining(100), 300);
        assert_eq!(helper.get_time_remaining(250), 150);
        assert_eq!(helper.get_time_remaining(400), 0);
        assert_eq!(helper.get_time_remaining(500), 0);
    }

    #[test]
    fn test_update_clears_bonus() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 150, 100);

        let result = helper.update(250);

        assert_eq!(result, UpdateSleepTime::Forever);
        assert!(!helper.has_active_bonus());
        assert_eq!(helper.current_tint, TintStatus::NONE);
    }

    #[test]
    fn test_disabled_types_processing() {
        let data = TempWeaponBonusHelperModuleData::new();
        let helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        assert_eq!(
            helper.get_disabled_types_to_process(),
            DisabledMaskType::All
        );
    }

    #[test]
    fn test_multiple_bonus_types() {
        let data = TempWeaponBonusHelperModuleData::new();
        let mut helper = TempWeaponBonusHelper::new(INVALID_ID, data);

        // Test different bonus types
        helper.do_temp_weapon_bonus(WeaponBonusConditionType::FrenzyOne, 100, 0);
        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::FrenzyOne));

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::Fanaticism, 100, 100);
        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::Fanaticism));

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::TargetFaerieFire, 100, 200);
        assert_eq!(
            helper.current_bonus,
            Some(WeaponBonusConditionType::TargetFaerieFire)
        );

        helper.do_temp_weapon_bonus(WeaponBonusConditionType::SoloAiHard, 100, 300);
        assert_eq!(helper.current_bonus, Some(WeaponBonusConditionType::SoloAiHard));
    }


    #[test]
    fn weapon_bonus_cpp_wire_values_match_retail_order() {
        assert_eq!(weapon_bonus_to_cpp_value(None), u32::MAX);
        assert_eq!(
            weapon_bonus_to_cpp_value(Some(WeaponBonusConditionType::Garrisoned)),
            0
        );
        assert_eq!(
            weapon_bonus_to_cpp_value(Some(WeaponBonusConditionType::Demoralized)),
            7
        );
        assert_eq!(
            weapon_bonus_to_cpp_value(Some(WeaponBonusConditionType::FrenzyThree)),
            26
        );
        assert_eq!(weapon_bonus_from_cpp_value(u32::MAX), None);
        assert_eq!(
            weapon_bonus_from_cpp_value(7),
            Some(WeaponBonusConditionType::Demoralized)
        );
    }
}
