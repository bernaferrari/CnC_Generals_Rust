//! Persist live RadarScan / SpySatellite / SpyDrone DynamicShroud curves.
//!
//! The three host registries retain the grow and shrink state from
//! `DynamicShroudClearingRangeUpdate.cpp:328-361`. Finite floating-point
//! values retain their exact IEEE bits.

use crate::game_logic::host_radar_scan::HostRadarScanRegistry;
use crate::game_logic::host_spy_drone::HostSpyDroneRegistry;
use crate::game_logic::host_spy_satellite::{
    HostSpySatelliteRegistry, SpySatelliteRegistrySnapshot,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::shroud::radar_scan::RadarScanRegistrySnapshot;
use generals_sim::shroud::spy_drone::SpyDroneRegistrySnapshot;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// World-owned radar, spy satellite, and spy drone shroud state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DynamicShroudRegistrySnapshot {
    pub radar: RadarScanRegistrySnapshot,
    pub satellites: SpySatelliteRegistrySnapshot,
    pub drones: SpyDroneRegistrySnapshot,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<DynamicShroudRegistrySnapshot>> {
    let payload = DynamicShroudRegistrySnapshot {
        radar: game_logic.special_ops.recon.radar_scans.snapshot(),
        satellites: game_logic.special_ops.recon.spy_satellites.snapshot(),
        drones: game_logic.special_ops.recon.spy_drones.snapshot(),
    };
    if payload.radar.active.is_empty()
        && payload.satellites.active.is_empty()
        && payload.drones.activations.is_empty()
        && payload.radar.activations == 0
        && payload.satellites.activations == 0
        && payload.drones.total_activations == 0
    {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&DynamicShroudRegistrySnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    if let Some(payload) = saved {
        validate_typed_payload(payload)?;
        game_logic.special_ops.recon.radar_scans = HostRadarScanRegistry::from_snapshot(&payload.radar);
        game_logic.special_ops.recon.spy_satellites = HostSpySatelliteRegistry::from_snapshot(&payload.satellites);
        game_logic.special_ops.recon.spy_drones = HostSpyDroneRegistry::from_snapshot(&payload.drones);
    } else {
        game_logic.special_ops.recon.radar_scans.clear();
        game_logic.special_ops.recon.spy_satellites.clear();
        game_logic.special_ops.recon.spy_drones.clear();
    }
    #[cfg(feature = "game_client")]
    {
        game_logic.special_ops.recon.spy_grid_decals = Default::default();
    }
    Ok(())
}

pub(super) fn validate_typed_payload(
    payload: &DynamicShroudRegistrySnapshot,
) -> SaveLoadResult<()> {
    for (family, records) in [
        ("radar", &payload.radar.active),
        ("spy-satellite", &payload.satellites.active),
    ] {
        validate_scans(
            records.iter().map(|s| {
                (
                    s.id,
                    s.location_bits,
                    s.radius_bits,
                    s.last_applied_radius_bits,
                    s.caster_id,
                    None,
                )
            }),
            family,
            0,
        )?;
    }
    validate_scans(
        payload.drones.activations.iter().map(|s| {
            (
                s.id,
                s.location_bits,
                s.radius_bits,
                0.0f32.to_bits(),
                s.caster_id,
                s.spawned_id,
            )
        }),
        "spy-drone",
        1,
    )
}

fn validate_scans(
    scans: impl Iterator<Item = (u32, [u32; 3], u32, u32, Option<ObjectId>, Option<ObjectId>)>,
    family: &str,
    first_id: u32,
) -> SaveLoadResult<()> {
    let mut ids = HashSet::new();
    for (id, location, radius, last_radius, caster, spawned) in scans {
        let radius = f32::from_bits(radius);
        let last_radius = f32::from_bits(last_radius);
        if id < first_id
            || !ids.insert(id)
            || !Vec3::from_array(location.map(f32::from_bits)).is_finite()
            || !radius.is_finite()
            || radius < 0.0
            || !last_radius.is_finite()
            || last_radius < 0.0
            || caster == Some(ObjectId(0))
            || spawned == Some(ObjectId(0))
        {
            return Err(corrupted(format!("invalid or duplicate {family} scan")));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("dynamic-shroud continuation: {error}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_spy_satellite::SpySatelliteSnapshot;
    use generals_sim::shroud::{radar_scan::RadarScanSnapshot, spy_drone::SpyDroneSnapshot};

    fn sample_payload() -> DynamicShroudRegistrySnapshot {
        DynamicShroudRegistrySnapshot {
            radar: RadarScanRegistrySnapshot {
                next_id: 1,
                active: vec![RadarScanSnapshot {
                    id: 1,
                    player_id: 1,
                    player_mask: 2,
                    location_bits: [10.0f32.to_bits(), 0.0f32.to_bits(), 20.0f32.to_bits()],
                    radius_bits: 150.0f32.to_bits(),
                    activate_frame: 50,
                    expires_frame: 350,
                    caster_id: Some(ObjectId(4)),
                    fow_reveal_ok: true,
                    dynamic_shroud_applied: true,
                    stealth_detector_applied: true,
                    last_applied_radius_bits: 150.0f32.to_bits(),
                }],
                activations: 1,
                fow_reveals: 1,
                expirations: 0,
                dynamic_shroud_applications: 1,
                stealth_detector_applications: 1,
                pings_spawned: 1,
            },
            satellites: SpySatelliteRegistrySnapshot {
                next_id: 2,
                active: vec![SpySatelliteSnapshot {
                    id: 2,
                    player_id: 3,
                    player_mask: 8,
                    location_bits: [30.0f32.to_bits(), 1.0f32.to_bits(), 40.0f32.to_bits()],
                    radius_bits: 300.0f32.to_bits(),
                    activate_frame: 60,
                    expires_frame: 450,
                    caster_id: Some(ObjectId(5)),
                    fow_reveal_ok: true,
                    dynamic_shroud_applied: true,
                    stealth_detector_applied: true,
                    last_applied_radius_bits: 250.0f32.to_bits(),
                }],
                activations: 1,
                fow_reveals: 1,
                expirations: 0,
                dynamic_shroud_applications: 1,
                stealth_detector_applications: 1,
                pings_spawned: 0,
            },
            drones: SpyDroneRegistrySnapshot {
                next_id: 3,
                activations: vec![SpyDroneSnapshot {
                    id: 3,
                    player_id: 4,
                    player_mask: 16,
                    location_bits: [50.0f32.to_bits(), 2.0f32.to_bits(), 60.0f32.to_bits()],
                    radius_bits: 125.0f32.to_bits(),
                    activate_frame: 70,
                    expires_frame: 520,
                    caster_id: Some(ObjectId(6)),
                    spawned_id: Some(ObjectId(8)),
                    fow_reveal_ok: true,
                    spawn_ok: true,
                    dynamic_shroud_applied: true,
                    stealth_detector_applied: true,
                    grow_index: 7,
                    growing: true,
                }],
                total_activations: 1,
                total_spawns: 1,
                grow_pulses: 7,
            },
        }
    }

    #[test]
    fn receiving_world_preserves_all_three_live_shroud_registries() {
        let mut save = super::super::WorldSnapshot::default();
        let snapshot = sample_payload();
        save.lifecycle_records.dynamic_shroud = Some(
            snapshot.clone(),
        );
        let mut receiving = GameLogic::new();
        apply(save.lifecycle_records.dynamic_shroud.as_ref(), &mut receiving).unwrap();
        assert_eq!(receiving.special_ops.recon.radar_scans.snapshot(), snapshot.radar);
        assert_eq!(receiving.special_ops.recon.spy_satellites.snapshot(), snapshot.satellites);
        assert_eq!(receiving.special_ops.recon.spy_drones.snapshot(), snapshot.drones);
    }

    #[test]
    fn first_live_radar_and_satellite_survive_the_typed_world_snapshot() {
        use crate::game_logic::{Player, Team};
        let mut source = GameLogic::new();
        source.add_player(Player::new(0, Team::USA, "ScanOwner", true));
        let location = Vec3::new(40.0, 0.0, 64.0);
        source.activate_radar_scan(0, Team::USA, location, None);
        source.activate_spy_satellite(0, Team::USA, location, None);
        assert_eq!(source.special_ops.recon.radar_scans.active_scans()[0].id, 0);
        assert_eq!(source.special_ops.recon.spy_satellites.active_scans()[0].id, 0);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let loaded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut receiving = GameLogic::new();
        builder
            .restore_from_snapshot(&loaded, &mut receiving)
            .unwrap();
        assert_eq!(
            receiving.special_ops.recon.radar_scans.snapshot(),
            source.special_ops.recon.radar_scans.snapshot()
        );
        assert_eq!(
            receiving.special_ops.recon.spy_satellites.snapshot(),
            source.special_ops.recon.spy_satellites.snapshot()
        );
        assert_eq!(receiving.special_ops.recon.radar_scans.alloc_id(), 1);
        assert_eq!(receiving.special_ops.recon.spy_satellites.alloc_id(), 1);
    }

    #[test]
    fn duplicate_invalid_drone_id_or_nonfinite_scans_are_rejected() {
        let mut payload = sample_payload();
        payload.radar.active.push(payload.radar.active[0].clone());
        assert!(validate_typed_payload(&payload).is_err());
        let mut bad = sample_payload();
        bad.radar.active[0].location_bits[0] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&bad).is_err());
        bad = sample_payload();
        bad.drones.activations[0].id = 0;
        assert!(validate_typed_payload(&bad).is_err());
    }

    #[test]
    fn absent_suffix_clears_stale_dynamic_shroud() {
        let mut logic = GameLogic::new();
        logic
            .special_ops.recon.radar_scans
            .record_activation(crate::game_logic::host_radar_scan::HostRadarScan {
                id: 1,
                player_id: 0,
                player_mask: 1,
                location: Vec3::ZERO,
                radius: 150.0,
                activate_frame: 0,
                expires_frame: 300,
                caster_id: None,
                fow_reveal_ok: true,
                dynamic_shroud_applied: true,
                stealth_detector_applied: true,
                last_applied_radius: 150.0,
            });
        apply(None, &mut logic).expect("apply");
        assert_eq!(logic.special_ops.recon.radar_scans.active_count(), 0);
        assert_eq!(logic.special_ops.recon.spy_satellites.active_count(), 0);
        assert!(logic.special_ops.recon.spy_drones.last().is_none());
    }

    #[test]
    fn malformed_typed_dscr_rejects_before_receiver_mutation() {
        let mut payload = sample_payload();
        payload.radar.active.push(payload.radar.active[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.dynamic_shroud =
            Some(payload);
        assert!(snapshot.lifecycle_records.validate().is_err());
    }
}
