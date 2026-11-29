//! Detection Events System
//!
//! Manages detection events for stealth detection mechanics, including:
//! - RADAR_EVENT_STEALTH_DISCOVERED event generation
//! - Eva messages (enemy detection, own unit detection)
//! - Sound events (quiet ping, loud ping)
//! - Particle system triggers (IR beacon, IR ping, IR grid, IR bright)
//! - Detection feedback per detector type
//! - Audio and UI coordination
//!
//! Faithful to C++ implementation in StealthDetectorUpdate
//!
//! EVA Message Events (matching C++ StealthUpdate.h):
//! - m_enemyDetectionEvaEvent: Fires when YOUR stealthed unit is detected by ENEMY
//! - m_ownDetectionEvaEvent: Fires when YOUR UNIT detects ENEMY stealth
//!
//! This system ensures players receive audio/visual feedback when stealth is involved
//! in detection scenarios, coordinating between game logic, rendering, and audio systems.
//!
//! The implementation now lives in `generals-sim`; this module keeps the
//! original import surface plus the per-instance singleton accessor.

pub use generals_sim::detection_events::*;

/// Get the per-instance DetectionEventManager singleton.
pub fn get_detection_events_manager() -> std::sync::Arc<std::sync::Mutex<DetectionEventManager>> {
    std::sync::Arc::clone(
        &crate::system::engine_stores::active_services()
            .logic_managers()
            .detection_events,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_singleton_access() {
        let manager1 = get_detection_events_manager();
        let manager2 = get_detection_events_manager();

        // Should be the same singleton
        assert!(
            std::sync::Arc::ptr_eq(&manager1, &manager2),
            "Should return the same singleton instance"
        );
    }
}
