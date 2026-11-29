//! Stealth Special Power Manager System
//!
//! Manages temporary stealth grants, area-effect stealth effects, and spy vision effects.
//! Provides the special power system with methods to:
//! - Grant temporary stealth to individual units
//! - Grant permanent stealth to units
//! - Create expanding area-effect stealth zones
//! - Grant spy vision capabilities with optional KindOf filtering
//! - Track and expire stealth grants over time
//!
//! Faithful to C++ implementation (GrantStealthBehavior and SpyVisionSpecialPower)
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface plus the per-instance singleton accessor.

pub use generals_sim::stealth_special_power::*;

/// Get the per-instance StealthSpecialPowerManager singleton.
pub fn get_stealth_special_power_manager() -> std::sync::Arc<std::sync::Mutex<StealthSpecialPowerManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .stealth_special_power,
    )
}
