//! Stealth Manager System
//!
//! Manages stealth state for game objects, including:
//! - Per-object stealth status (hidden, invisible, revealed)
//! - Per-player stealth visibility (different players see different stealth states)
//! - Stealth strength values for detection calculations
//! - Stealth reveal tracking (what broke stealth, who revealed it)
//!
//! Faithful to C++ implementation where stealth affects visibility independent
//! of fog-of-war (can be stealthed even in visible area, or revealed despite FOW)
//!
//! The manager implementation now lives in `generals-sim`; this module keeps
//! the original import surface plus the per-instance singleton accessor.

pub use generals_sim::stealth::*;

/// Get the per-instance StealthManager singleton.
pub fn get_stealth_manager() -> std::sync::Arc<std::sync::Mutex<StealthManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .stealth,
    )
}
