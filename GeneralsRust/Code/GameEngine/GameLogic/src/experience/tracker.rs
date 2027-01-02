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

