//! Host integration for spy drone reveals.

pub use generals_sim::shroud::spy_drone::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    #[test]
    fn template_duration_and_growth_helpers_match_retail() {
        assert!(is_spy_drone_template("AmericaVehicleSpyDrone"));
        assert!(is_spy_drone_template("USA_SpyDrone"));
        assert!(!is_spy_drone_template("AmericaVehicleScoutDrone"));
        assert!(!is_spy_drone_template("AmericaVehicleSentryDrone"));
        assert_eq!(
            spy_drone_duration_ms_to_frames(SPY_DRONE_RELOAD_MS),
            SPY_DRONE_RELOAD_FRAMES
        );
        // DynamicShroudClearingRangeUpdate applies the object range through
        // the grow-interval gate after mutating the current range. With
        // GrowInterval=1 the final grown value becomes visible one update
        // after the thirtieth growth step.
        assert!(!spy_drone_grow_is_final(SPY_DRONE_GROW_UPDATES_TO_FINAL - 1));
        assert!(spy_drone_grow_is_final(SPY_DRONE_GROW_UPDATES_TO_FINAL));
        assert!((SPY_DRONE_RADIUS_GROW_RATE - SPY_DRONE_VISION_RANGE / 30.0).abs() < 0.001);
    }

    #[test]
    fn registry_activation_and_spawn_counters() {
        let mut reg = HostSpyDroneRegistry::new();
        assert_eq!(reg.activations(), 0);
        assert_eq!(reg.spawns(), 0);
        let id = reg.alloc_id();
        reg.record_activation(HostSpyDrone {
            id,
            player_id: 0,
            player_mask: 1,
            location: Vec3::ZERO,
            radius: SPY_DRONE_RADIUS,
            activate_frame: 0,
            expires_frame: 120,
            caster_id: None,
            spawned_id: Some(ObjectId(7)),
            fow_reveal_ok: true,
            spawn_ok: true,
            dynamic_shroud_applied: true,
            stealth_detector_applied: true,
            grow_index: 0,
            growing: true,
        });
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.spawns(), 1);
    }
}
