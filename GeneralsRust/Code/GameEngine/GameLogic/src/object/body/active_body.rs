//! Ordinary health changes from ActiveBody.cpp. The receiving object supplies
//! the frame and source facts. No body operation needs an object registry.

use super::*;
pub use generals_sim::object::active_body::*;

// Life floors differ in where they apply. Highlander clamps incoming raw
// amounts, whereas Immortal clamps every health delta after modifiers.
trait HasActiveBody: Send + Sync {
}

impl<T: HasActiveBody> BodyModuleInterface for T {
}
