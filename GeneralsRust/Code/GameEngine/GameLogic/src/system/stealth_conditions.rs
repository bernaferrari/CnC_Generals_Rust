//! Stealth Conditions System
//!
//! Manages conditions that break or prevent stealth for game objects.
//!
//! This module tracks per-object conditions that affect stealth capability:
//! - Whether object is attacking
//! - Whether object is moving
//! - Whether object is using abilities
//! - Whether object is firing weapons (primary, secondary, tertiary)
//! - Whether object is taking damage
//! - Whether object's riders are attacking
//! - Whether black market is available for stealth
//!
//! Each condition is represented as a bit in a bitmask. Objects can have
//! multiple conditions active simultaneously. The stealth manager can query
//! whether stealth is allowed based on the current condition flags.
//!
//! Faithful to C++ implementation (StealthUpdate.h)
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface plus the per-instance singleton accessor.

pub use generals_sim::stealth_conditions::*;

/// Get the per-instance StealthConditionsManager singleton.
pub fn get_stealth_conditions_manager() -> std::sync::Arc<std::sync::Mutex<StealthConditionsManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .stealth_conditions,
    )
}
