//! Stealth Upgrade System
//!
//! Manages stealth capability upgrades for game objects, including:
//! - Stealth upgrade registration and configuration
//! - Per-unit upgrade tracking
//! - OBJECT_STATUS_CAN_STEALTH capability granting/revocation
//! - Spawned unit stealth inheritance
//! - Tech tree and black market integration
//! - KindOf filtering for upgrade applicability
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface plus the per-instance singleton accessor.

pub use generals_sim::stealth_upgrade::*;

/// Get the per-instance StealthUpgradeManager singleton.
pub fn get_stealth_upgrade_manager() -> std::sync::Arc<std::sync::Mutex<StealthUpgradeManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .stealth_upgrade,
    )
}
