//! Host SpySatellite special-power.
//!
//! - `DoSpecialPower(SpySatellite)` at a world location temporarily reveals FOW
//!   in a radius (retail SpecialPowerSpySatellite / SpySatellitePing path).
//! - Reveal uses ShroudManager looker counters + queued undo so fog returns
//!   after duration (DeletionUpdate lifetime residual).
//! - OCL `SpySatellitePing` DynamicShroudClearingRangeUpdate grow/shrink
//!   constants + host radius curve (VisionRange **300**, GrowTime **1000**ms,
//!   ShrinkDelay **10000**ms, ShrinkTime **5000**ms).
//! - StealthDetectorUpdate residual (DetectionRate **500**ms; DetectionRange 0 →
//!   uses VisionRange **300**).
//!
//! - SpySatellitePing object spawn residual closed

pub use generals_sim::shroud::radar_scan::{
    RadarScanRegistrySnapshot as SpySatelliteRegistrySnapshot,
    RadarScanSnapshot as SpySatelliteSnapshot, RevealScan as HostSpySatellite,
    RevealScanRegistry as HostSpySatelliteRegistry,
};
use serde::{Deserialize, Serialize};

/// Retail OCL / System.ini object template.
pub const SPY_SATELLITE_PING_TEMPLATE: &str = "SpySatellitePing";

/// Retail `SpecialPowerSpySatellite` / `SpySatellitePing` shroud radius.
/// Matches SpecialPower.ini RadiusCursorRadius and System.ini VisionRange = 300.
pub const SPY_SATELLITE_RADIUS: f32 = 300.0;

/// Alias: native VisionRange / shroud clearing range residual for ping object.
pub const SPY_SATELLITE_VISION_RANGE: f32 = SPY_SATELLITE_RADIUS;

/// 13000 ms → 390 frames (ceil 13000*30/1000).
pub const SPY_SATELLITE_DURATION_FRAMES: u32 = 390;

/// Activate audio (SpecialPower.ini InitiateAtLocationSound).
pub const SPY_SATELLITE_ACTIVATE_AUDIO: &str = "SpySatellite";

// --- DynamicShroudClearingRangeUpdate residual (System.ini SpySatellitePing) ---

/// FinalVision residual after shrink completes.
pub const SPY_SATELLITE_FINAL_VISION: f32 = 0.0;

/// GrowTime frames (1000 ms → 30).
pub const SPY_SATELLITE_GROW_TIME_FRAMES: u32 = 30;
/// GrowDelay frames (0).
pub const SPY_SATELLITE_GROW_DELAY_FRAMES: u32 = 0;
/// GrowInterval frames (10 ms → 1).
pub const SPY_SATELLITE_GROW_INTERVAL_FRAMES: u32 = 1;
/// ShrinkDelay frames (10000 ms → 300).
pub const SPY_SATELLITE_SHRINK_DELAY_FRAMES: u32 = 300;
/// ShrinkTime frames (5000 ms → 150).
pub const SPY_SATELLITE_SHRINK_TIME_FRAMES: u32 = 150;
/// ChangeInterval frames (80 ms → 3).
pub const SPY_SATELLITE_CHANGE_INTERVAL_FRAMES: u32 = 3;

// --- StealthDetectorUpdate residual (SpySatellitePing ModuleTag_04) ---

/// DetectionRate frames (500 ms → 15).
pub const SPY_SATELLITE_STEALTH_DETECTION_RATE_FRAMES: u32 = 15;
/// DetectionRange residual: 0 in INI → uses VisionRange.
pub const SPY_SATELLITE_STEALTH_DETECTION_RANGE: f32 = SPY_SATELLITE_VISION_RANGE;

/// Dynamic shroud state (C++ DSCRU_*).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpySatelliteShroudState {
    Growing,
    Sustaining,
    Shrinking,
    Done,
}

/// Frame-based DynamicShroudClearingRangeUpdate config for SpySatellitePing.
/// Authored milliseconds are already converted to logic frames above.
pub fn spy_satellite_dynamic_shroud_config()
-> generals_sim::object::dynamic_shroud::DynamicShroudConfig {
    generals_sim::object::dynamic_shroud::DynamicShroudConfig {
        shrink_delay: SPY_SATELLITE_SHRINK_DELAY_FRAMES,
        shrink_time: SPY_SATELLITE_SHRINK_TIME_FRAMES,
        grow_delay: SPY_SATELLITE_GROW_DELAY_FRAMES,
        grow_time: SPY_SATELLITE_GROW_TIME_FRAMES,
        final_vision: SPY_SATELLITE_FINAL_VISION,
        change_interval: SPY_SATELLITE_CHANGE_INTERVAL_FRAMES,
        grow_interval: SPY_SATELLITE_GROW_INTERVAL_FRAMES,
    }
}

/// Residual DynamicShroudClearingRangeUpdate radius curve at elapsed logic frames.
///
/// Mirrors C++ countdown model for SpySatellitePing:
/// - total countdown = ShrinkDelay + ShrinkTime frames
/// - first GrowTime frames: linear ramp 0 → VisionRange
/// - then sustain until ShrinkDelay expires from end of grow window
/// - last ShrinkTime frames: linear ramp VisionRange → FinalVision
///
/// The interval gate is simulation-owned; host effects retain only explicit shroud writes.
pub fn spy_satellite_dynamic_shroud_radius_at_elapsed(elapsed_frames: u32) -> f32 {
    generals_sim::object::dynamic_shroud::applied_range_after_updates(
        spy_satellite_dynamic_shroud_config(),
        SPY_SATELLITE_VISION_RANGE,
        elapsed_frames,
    )
}

/// Residual state label at elapsed frames (matches radius curve phases).
#[cfg(test)]
pub fn spy_satellite_dynamic_shroud_state_at_elapsed(
    elapsed_frames: u32,
) -> SpySatelliteShroudState {
    use generals_sim::object::dynamic_shroud::DynamicShroudState;
    let replay = generals_sim::object::dynamic_shroud::replay_after_updates(
        spy_satellite_dynamic_shroud_config(),
        SPY_SATELLITE_VISION_RANGE,
        elapsed_frames,
    );
    match replay.runtime.state {
        DynamicShroudState::NotStartedYet | DynamicShroudState::Growing => {
            SpySatelliteShroudState::Growing
        }
        DynamicShroudState::Sustaining => SpySatelliteShroudState::Sustaining,
        DynamicShroudState::Shrinking => SpySatelliteShroudState::Shrinking,
        DynamicShroudState::DoneForever | DynamicShroudState::Sleeping => {
            SpySatelliteShroudState::Done
        }
    }
}

#[cfg(feature = "game_client")]
#[path = "host_spy_satellite/grid_decals.rs"]
mod grid_decals;
#[cfg(feature = "game_client")]
pub(crate) use grid_decals::SpyGridRoster;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    #[test]
    fn registry_records_activation_and_expiry() {
        let mut reg = HostSpySatelliteRegistry::new();
        assert_eq!(reg.activations(), 0);
        assert_eq!(reg.fow_reveals(), 0);
        let id = reg.alloc_id();
        reg.record_activation(HostSpySatellite {
            id,
            player_id: 0,
            player_mask: 1,
            location: Vec3::new(100.0, 0.0, 100.0),
            radius: SPY_SATELLITE_RADIUS,
            activate_frame: 0,
            expires_frame: SPY_SATELLITE_DURATION_FRAMES,
            caster_id: Some(ObjectId(1)),
            fow_reveal_ok: true,
            dynamic_shroud_applied: false,
            stealth_detector_applied: false,
            last_applied_radius: SPY_SATELLITE_RADIUS,
        });
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.dynamic_shroud_applications(), 1);
        assert_eq!(reg.stealth_detector_applications(), 1);
        assert!(reg.is_position_in_active_scan(0, Vec3::new(100.0, 0.0, 100.0)));
        // Radius 300 must cover a point 200 units away.
        assert!(reg.is_position_in_active_scan(0, Vec3::new(280.0, 0.0, 100.0)));
        assert!(!reg.is_position_in_active_scan(0, Vec3::new(500.0, 0.0, 500.0)));

        reg.prune_expired(SPY_SATELLITE_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations(), 1);
        // Activation history remains after expiry.
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.dynamic_shroud_applications(), 1);
        assert_eq!(reg.stealth_detector_applications(), 1);
    }

    #[test]
    fn spy_satellite_dynamic_shroud_grow_shrink_curve() {
        // t=0: start grow near 0.
        let r0 = spy_satellite_dynamic_shroud_radius_at_elapsed(0);
        assert!(r0 < 1.0, "grow start near 0, got {r0}");
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(0),
            SpySatelliteShroudState::Growing
        );

        // Mid-grow (~15/30): ~half radius.
        let r_mid = spy_satellite_dynamic_shroud_radius_at_elapsed(15);
        assert!(
            (r_mid - 150.0).abs() < 1.0,
            "mid-grow applied cadence ~150, got {r_mid}"
        );

        // End of grow / sustain: full vision.
        let r_full = spy_satellite_dynamic_shroud_radius_at_elapsed(30);
        assert!(
            (r_full - 290.0).abs() < 0.01,
            "C++ grow cadence has applied 290 after 30 updates, got {r_full}"
        );
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(30),
            SpySatelliteShroudState::Sustaining
        );
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(100),
            SpySatelliteShroudState::Sustaining
        );
        assert!((spy_satellite_dynamic_shroud_radius_at_elapsed(100) - 300.0).abs() < 0.01);

        // C++ countdown classification enters Shrinking on update 301.
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(301),
            SpySatelliteShroudState::Shrinking
        );
        let r_shrink_mid = spy_satellite_dynamic_shroud_radius_at_elapsed(375);
        assert!(
            r_shrink_mid < 300.0 && r_shrink_mid > 100.0,
            "shrink cadence contracts from full range, got {r_shrink_mid}"
        );

        // Done after shrink window.
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(451),
            SpySatelliteShroudState::Done
        );
        assert!((spy_satellite_dynamic_shroud_radius_at_elapsed(451) - 0.0).abs() < 0.01);

        // Deletion lifetime (390) is still in shrink phase.
        assert_eq!(
            spy_satellite_dynamic_shroud_state_at_elapsed(SPY_SATELLITE_DURATION_FRAMES),
            SpySatelliteShroudState::Shrinking
        );
    }

    #[test]
    fn spy_satellite_scan_dynamic_shroud_radius_tracks_elapsed() {
        let scan = HostSpySatellite {
            id: 0,
            player_id: 0,
            player_mask: 1,
            location: Vec3::ZERO,
            radius: SPY_SATELLITE_RADIUS,
            activate_frame: 10,
            expires_frame: 10 + SPY_SATELLITE_DURATION_FRAMES,
            caster_id: None,
            fow_reveal_ok: true,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            last_applied_radius: 0.0,
        };
        assert!(
            (scan.dynamic_shroud_radius(10, spy_satellite_dynamic_shroud_radius_at_elapsed)
                - spy_satellite_dynamic_shroud_radius_at_elapsed(0))
            .abs()
                < 0.01
        );
        assert!(
            (scan.dynamic_shroud_radius(40, spy_satellite_dynamic_shroud_radius_at_elapsed)
                - spy_satellite_dynamic_shroud_radius_at_elapsed(30))
            .abs()
                < 0.01
        );
    }
}
