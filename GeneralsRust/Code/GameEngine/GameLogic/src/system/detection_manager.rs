//! Detection Manager System
//!
//! Manages detection capabilities and rules for detecting stealth objects:
//! - Per-object detection strength (how good at detecting stealth)
//! - Detection modifiers (distance, unit type, special abilities)
//! - Detection vs stealth comparison logic
//! - Per-player detection capability tracking
//!
//! Works with StealthManager to determine if stealthed objects can be detected.
//!
//! The manager implementation now lives in `generals-sim`; this module keeps
//! the original import surface plus the per-instance singleton accessor.

pub use generals_sim::detection::*;

/// Get the per-instance DetectionManager singleton.
pub fn get_detection_manager() -> std::sync::Arc<std::sync::Mutex<DetectionManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .detection,
    )
}
