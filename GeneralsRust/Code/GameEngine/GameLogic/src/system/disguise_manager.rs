//! Disguise Manager System
//!
//! Manages disguise state for game objects, including:
//! - Unit disguise as other templates (appearance/rendering)
//! - Per-player disguise opacity (invisible to team, visible to enemies)
//! - Disguise transitions (animation frames during swap)
//! - Reveal transitions (animation frames during reveal)
//! - Team-wide disguise (all friendly units appear as disguised unit)
//! - Distance-based reveal (detect when within range of target)
//!
//! Works in conjunction with StealthManager for complete invisibility system.
//! Disguise affects rendering, StealthManager affects detection.
//!
//! The manager implementation now lives in `generals-sim`; this module keeps
//! the original import surface plus the per-instance singleton accessor.

pub use generals_sim::disguise::*;

/// Get the per-instance DisguiseManager singleton.
pub fn get_disguise_manager() -> std::sync::Arc<std::sync::Mutex<DisguiseManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .disguise,
    )
}
