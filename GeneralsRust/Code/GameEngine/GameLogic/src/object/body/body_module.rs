//! Body Module base implementation for Zero Hour
//!
//! Provides the base functionality for object body modules, handling health,
//! damage, armor, and body states in a thread-safe manner.

use crate::object::behavior::behavior_module::BehaviorModuleData;

/// Configuration data for body modules
pub(crate) type BodyModuleData = BehaviorModuleData;

/// Interface for body module operations
pub(crate) trait BodyModuleInterface: Send + Sync {
}
