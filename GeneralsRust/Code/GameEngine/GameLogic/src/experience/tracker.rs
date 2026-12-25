//! ExperienceTracker - Core experience tracking (C++ ExperienceTracker.h/cpp)
//!
//! This is the lightweight tracker that each Object owns to track its
//! experience points and veterancy level. The state machine (gain, level
//! evaluation, sink forwarding, scalar, xfer layout) is a direct port of the
//! C++ ExperienceTracker class. Veterancy thresholds always come from the
//! owner template (C++ `getTemplate()->getExperienceRequired`,
//! ExperienceTracker.cpp:75, 91, 106, 152, 192); the degraded fail-closed
//! fallback used only when the owner template cannot be resolved is
//! documented on [`ExperienceTracker::DEFAULT_EXPERIENCE_REQUIRED`].

use crate::common::types::{ObjectID, VeterancyLevel};
use crate::helpers::TheGameLogic;

/// Wave 420: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// Core experience tracker (matches C++ ExperienceTracker class)
///
/// Each object has one of these to track its experience and veterancy level.
/// This is a direct port of the C++ ExperienceTracker class.
#[derive(Debug, Clone)]
pub struct ExperienceTracker {
    /// Object ID of the owner
    owner_id: ObjectID,

    /// Current veterancy level (LEVEL_REGULAR, LEVEL_VETERAN, LEVEL_ELITE, LEVEL_HEROIC)
    current_level: VeterancyLevel,

    /// Current experience points accumulated
    current_experience: i32,

    /// ID of object that receives our experience (for transferred experience)
    /// Set to INVALID_ID if we keep our own experience
    experience_sink: ObjectID,

    /// Scalar multiplier for experience gain (default 1.0)
    /// Modified by ExperienceScalarUpgrade and other effects
    experience_scalar: f32,
    /// Explicit IsTrainable override when the owner template is not registered.
    /// `None` looks up the owner template and defaults to false (C++ default).
    trainable_override: Option<bool>,
}

impl ExperienceTracker {
    /// Invalid object ID constant
    pub const INVALID_ID: ObjectID = 0;

    /// Rust-only degraded/test threshold table — NOT a C++ value.
    ///
    /// C++ always consults the owner template
    /// (`getTemplate()->getExperienceRequired`, ExperienceTracker.cpp:75, 91,
    /// 106, 152, 192) and has no global default table. This constant is the
    /// fail-closed stand-in used only where the owner template cannot be
    /// resolved (Wave-420 empty dual-world registry, missing template, or
    /// tests): promotions then fall back to one fixed conservative table
    /// instead of fabricating per-unit cost-scaled values. Production code
    /// should keep the owner template resolvable so this fallback never
    /// fires.
    pub const DEFAULT_EXPERIENCE_REQUIRED: [i32; 4] = [0, 100, 300, 600];

    /// Create a new experience tracker for an object
    pub fn new(owner_id: ObjectID) -> Self {
        Self {
            owner_id,
            current_level: VeterancyLevel::Regular,
            current_experience: 0,
            experience_sink: Self::INVALID_ID,
            experience_scalar: 1.0,
            trainable_override: None,
        }
    }

    /// Get current veterancy level (matches C++ getVeterancyLevel)
    pub fn get_veterancy_level(&self) -> VeterancyLevel {
        self.current_level
    }

    /// Get current experience points (matches C++ getCurrentExperience)
    pub fn get_current_experience(&self) -> i32 {
        self.current_experience
    }

    /// Get the experience scalar multiplier (matches C++ getExperienceScalar)
    pub fn get_experience_scalar(&self) -> f32 {
        self.experience_scalar
    }

    /// Set the experience scalar multiplier (matches C++ setExperienceScalar)
    pub fn set_experience_scalar(&mut self, scalar: f32) {
        self.experience_scalar = scalar;
    }

    /// Set experience sink - redirect experience to another object (matches C++ setExperienceSink)
    ///
    /// This is used when units should transfer their experience to another object,
    pub fn set_experience_sink(&mut self, sink: ObjectID) {
        self.experience_sink = sink;
    }

    fn level_from_index(level_index: usize) -> VeterancyLevel {
        match level_index {
            1 => VeterancyLevel::Veteran,
            2 => VeterancyLevel::Elite,
            3 => VeterancyLevel::Heroic,
            _ => VeterancyLevel::Regular,
        }
    }

    fn get_owner_template_experience_required(&self, level_index: usize) -> Option<i32> {
        // Wave 420: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let owner = TheGameLogic::find_object_by_id(self.owner_id)?;
        let owner_guard = owner.read().ok()?;
        Some(
            owner_guard
                .get_template()
                .get_experience_required(level_index),
        )
    }

    fn owner_is_trainable(&self) -> Option<bool> {
        // Wave 420: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let owner = TheGameLogic::find_object_by_id(self.owner_id)?;
        match owner.try_read() {
            Ok(owner_guard) => Some(owner_guard.get_template().is_trainable()),
            Err(std::sync::TryLockError::WouldBlock) => None,
            Err(_) => None,
        }
    }

    /// Fail-closed degraded threshold lookup: prefer the caller-supplied
    /// table, then the fixed degraded table, and never fabricate cost-scaled
    /// values (no C++ counterpart — see `DEFAULT_EXPERIENCE_REQUIRED`).
    fn fallback_experience_required(experience_required: &[i32], level_index: usize) -> i32 {
        experience_required
            .get(level_index)
            .copied()
            .or_else(|| Self::DEFAULT_EXPERIENCE_REQUIRED.get(level_index).copied())
            .unwrap_or(0)
    }

    fn experience_required_for_level(
        &self,
        level_index: usize,
        experience_required: &[i32],
    ) -> i32 {
        // Caller-supplied template thresholds win. Looking the owner up here
        // deadlocks: score_the_kill already holds that object's write lock,
        // and std::sync::RwLock is not reentrant.
        if let Some(value) = experience_required.get(level_index).copied() {
            return value;
        }
        self.get_owner_template_experience_required(level_index)
            .unwrap_or_else(|| Self::fallback_experience_required(&[], level_index))
    }

    /// Set veterancy level explicitly with custom experience requirements (matches C++ setVeterancyLevel)
    ///
    /// This is used for explicit setting (e.g., from crates or scripts).
    /// Returns the old level if it changed.
    pub fn set_veterancy_level_with_requirements(
        &mut self,
        new_level: VeterancyLevel,
        experience_required: &[i32],
    ) -> Option<VeterancyLevel> {
        if self.current_level != new_level {
            let old_level = self.current_level;
            self.current_level = new_level;

            // Set experience to minimum for this level
            self.current_experience =
                self.experience_required_for_level(new_level as usize, experience_required);

            Some(old_level)
        } else {
            None
        }
    }

    /// Set minimum veterancy level (matches C++ setMinVeterancyLevel)
    ///
    /// Sets level to AT LEAST this value. If already >= this level, does nothing.
    /// Returns the old level if it changed.
    pub fn set_min_veterancy_level(
        &mut self,
        new_level: VeterancyLevel,
        experience_required: &[i32],
    ) -> Option<VeterancyLevel> {
        if self.current_level < new_level {
            let old_level = self.current_level;
            self.current_level = new_level;

            // Set experience to minimum for this level
            self.current_experience =
                self.experience_required_for_level(new_level as usize, experience_required);

            Some(old_level)
        } else {
            None
        }
    }

    /// Check if we can gain levels without actually doing it (matches C++ canGainExpForLevel)
    pub fn can_gain_exp_for_level(&self, levels_to_gain: i32) -> bool {
        if levels_to_gain <= 0 {
            return false;
        }

        let max_level = VeterancyLevel::Heroic as i32;
        let mut new_level = (self.current_level as i32) + levels_to_gain;
        // C++: return true if we can gain levels, even if we can't gain ALL requested.
        if new_level > max_level {
            new_level = max_level;
        }
        new_level > self.current_level as i32
    }

    /// Check if this object can be trained (gain at least one level)
    ///
    /// This is a convenience method that checks if the object can gain one level.
    /// Returns true if the object is not yet at max veterancy level.
    pub fn is_trainable(&self) -> bool {
        if let Some(override_trainable) = self.trainable_override {
            return override_trainable;
        }
        self.owner_is_trainable().unwrap_or(false)
    }

}

impl Default for ExperienceTracker {
    fn default() -> Self {
        Self::new(0)
    }
}
