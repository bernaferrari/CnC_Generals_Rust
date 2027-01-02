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

/// Core experience tracker (matches C++ ExperienceTracker class)
///
/// Each object has one of these to track its experience and veterancy level.
/// This is a direct port of the C++ ExperienceTracker class.
#[derive(Debug, Clone)]
pub(crate) struct ExperienceTracker {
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
    pub(crate) const INVALID_ID: ObjectID = 0;

    /// Create a new experience tracker for an object
    pub(crate) fn new(owner_id: ObjectID) -> Self {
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
    pub(crate) fn get_veterancy_level(&self) -> VeterancyLevel {
        self.current_level
    }
}

impl Default for ExperienceTracker {
    fn default() -> Self {
        Self::new(0)
    }
}
