//! Host integration for radar van scans.

pub use generals_sim::shroud::radar_scan::{
    RevealScan as HostRadarScan, RevealScanRegistry as HostRadarScanRegistry, *,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    #[test]
    fn registry_records_activation_and_expiry() {
        let mut reg = HostRadarScanRegistry::new();
        assert_eq!(reg.activations(), 0);
        assert_eq!(reg.fow_reveals(), 0);
        let id = reg.alloc_id();
        reg.record_activation(HostRadarScan {
            id,
            player_id: 0,
            player_mask: 1,
            location: Vec3::new(100.0, 0.0, 100.0),
            radius: RADAR_SCAN_RADIUS,
            activate_frame: 0,
            expires_frame: RADAR_SCAN_DURATION_FRAMES,
            caster_id: Some(ObjectId(1)),
            fow_reveal_ok: true,
            dynamic_shroud_applied: false,
            stealth_detector_applied: false,
            last_applied_radius: RADAR_SCAN_RADIUS,
        });
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.fow_reveals(), 1);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.dynamic_shroud_applications(), 1);
        assert_eq!(reg.stealth_detector_applications(), 1);
        assert!(reg.is_position_in_active_scan(0, Vec3::new(100.0, 0.0, 100.0)));
        assert!(!reg.is_position_in_active_scan(0, Vec3::new(500.0, 0.0, 500.0)));

        reg.prune_expired(RADAR_SCAN_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations(), 1);
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.fow_reveals(), 1);
    }

    #[test]
    fn radar_scan_dynamic_shroud_constants_match_retail() {
        assert_eq!(RADAR_VAN_PING_TEMPLATE, "RadarVanPing");
        assert_eq!(RADAR_SCAN_VISION_RANGE, 150.0);
        assert_eq!(RADAR_SCAN_SHRINK_DELAY_FRAMES, 225);
        assert_eq!(RADAR_SCAN_SHRINK_TIME_FRAMES, 75);
        assert_eq!(RADAR_SCAN_CHANGE_INTERVAL_FRAMES, 2);
        assert_eq!(RADAR_SCAN_STEALTH_DETECTION_RATE_FRAMES, 15);
    }

    #[test]
    fn radar_scan_dynamic_shroud_shrink_curve() {
        // Instant full range (no grow).
        assert!((radar_scan_dynamic_shroud_radius_at_elapsed(0) - 150.0).abs() < 0.01);
        assert_eq!(
            radar_scan_dynamic_shroud_state_at_elapsed(0),
            RadarScanShroudState::Sustaining
        );
        assert!((radar_scan_dynamic_shroud_radius_at_elapsed(100) - 150.0).abs() < 0.01);

        // C++ countdown classification enters Shrinking on update 226.
        assert_eq!(
            radar_scan_dynamic_shroud_state_at_elapsed(226),
            RadarScanShroudState::Shrinking
        );
        let mid = radar_scan_dynamic_shroud_radius_at_elapsed(225 + 37); // ~half of 75
        assert!((mid - 75.0).abs() < 3.0, "mid-shrink ~75, got {mid}");

        // Done after shrink.
        assert_eq!(
            radar_scan_dynamic_shroud_state_at_elapsed(301),
            RadarScanShroudState::Done
        );
        assert!((radar_scan_dynamic_shroud_radius_at_elapsed(301) - 0.0).abs() < 0.01);

        // Deletion lifetime aligns with end of shrink window.
        assert_eq!(RADAR_SCAN_DURATION_FRAMES, 300);
    }
}
