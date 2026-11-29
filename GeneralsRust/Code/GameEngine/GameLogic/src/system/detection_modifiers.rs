//! Detection Modifier Calculator System
//!
//! Calculates advanced dynamic modifiers matching C++ detection system:
//! - Distance-based modifiers (0.0 at max range, 1.0 at close range)
//! - Movement velocity-based detection (faster = easier to detect)
//! - Unit type-based detection difficulty (some units harder to detect)
//! - Ride/contained unit detection rules (riders affect detection)
//! - Visibility quality modifiers (line-of-sight, weather)
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface plus the per-instance singleton accessor.

pub use generals_sim::detection_modifiers::*;

/// Get the per-instance DetectionModifierCalculator singleton.
pub fn get_detection_modifier_calculator() -> std::sync::Arc<std::sync::Mutex<DetectionModifierCalculator>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .detection_modifiers,
    )
}
