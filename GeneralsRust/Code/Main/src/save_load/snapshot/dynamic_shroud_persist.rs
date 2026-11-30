//! Persist live RadarScan / SpySatellite / SpyDrone DynamicShroud curves.
//!
//! C++ `DynamicShroudClearingRangeUpdate::xfer`
//! (`DynamicShroudClearingRangeUpdate.cpp:328-361`) writes grow/shrink
//! continuation. Schema 88 stores the three host registries as typed state;
//! positional bincode framing is not state and finite f32 values retain exact
//! IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_radar_scan::HostRadarScanRegistry;
use crate::game_logic::host_spy_drone::HostSpyDroneRegistry;
use crate::game_logic::host_spy_satellite::HostSpySatelliteRegistry;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const DSCR_MAGIC: &[u8; 4] = b"DSCR";
const DSCR_VERSION: u32 = 1;

/// Schema-88 typed DynamicShroud registries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DynamicShroudRegistrySnapshot {
    pub radar: RadarScanRegistrySnapshot,
    pub satellites: SpySatelliteRegistrySnapshot,
    pub drones: SpyDroneRegistrySnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct RadarScanRegistrySnapshot {
    pub next_id: u32,
    pub active: Vec<RadarScanSnapshot>,
    pub activations: u32,
    pub fow_reveals: u32,
    pub expirations: u32,
    pub dynamic_shroud_applications: u32,
    pub stealth_detector_applications: u32,
    pub pings_spawned: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SpySatelliteRegistrySnapshot {
    pub next_id: u32,
    pub active: Vec<SpySatelliteSnapshot>,
    pub activations: u32,
    pub fow_reveals: u32,
    pub expirations: u32,
    pub dynamic_shroud_applications: u32,
    pub stealth_detector_applications: u32,
    pub pings_spawned: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SpyDroneRegistrySnapshot {
    pub next_id: u32,
    pub activations: Vec<SpyDroneSnapshot>,
    pub total_activations: u32,
    pub total_spawns: u32,
    pub grow_pulses: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadarScanSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
    pub dynamic_shroud_applied: bool,
    pub stealth_detector_applied: bool,
    pub last_applied_radius_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpySatelliteSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
    pub dynamic_shroud_applied: bool,
    pub stealth_detector_applied: bool,
    pub last_applied_radius_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpyDroneSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub player_mask: u32,
    pub location_bits: [u32; 3],
    pub radius_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub caster_id: Option<ObjectId>,
    pub spawned_id: Option<ObjectId>,
    pub fow_reveal_ok: bool,
    pub spawn_ok: bool,
    pub dynamic_shroud_applied: bool,
    pub stealth_detector_applied: bool,
    pub grow_index: u32,
    pub growing: bool,
}

// Exact bincode wire mirrors. serde field names are not encoded, so these
// mirror structs preserve the legacy byte shape while making float bits and
// registry invariants explicit in typed state.
#[derive(Debug, Serialize, Deserialize)]
struct DynamicShroudLegacyPayload {
    radar: RadarLegacyRegistry,
    satellites: SatelliteLegacyRegistry,
    drones: DroneLegacyRegistry,
}
#[derive(Debug, Serialize, Deserialize)]
struct RadarLegacyRegistry {
    next_id: u32,
    active: Vec<RadarLegacyScan>,
    activations: u32,
    fow_reveals: u32,
    expirations: u32,
    dynamic_shroud_applications: u32,
    stealth_detector_applications: u32,
    pings_spawned: u32,
}
#[derive(Debug, Serialize, Deserialize)]
struct SatelliteLegacyRegistry {
    next_id: u32,
    active: Vec<SatelliteLegacyScan>,
    activations: u32,
    fow_reveals: u32,
    expirations: u32,
    dynamic_shroud_applications: u32,
    stealth_detector_applications: u32,
    pings_spawned: u32,
}
#[derive(Debug, Serialize, Deserialize)]
struct DroneLegacyRegistry {
    next_id: u32,
    activations: Vec<DroneLegacyScan>,
    total_activations: u32,
    total_spawns: u32,
    grow_pulses: u32,
}
#[derive(Debug, Serialize, Deserialize)]
struct RadarLegacyScan {
    id: u32,
    player_id: u32,
    player_mask: u32,
    location: Vec3,
    radius: f32,
    activate_frame: u32,
    expires_frame: u32,
    caster_id: Option<ObjectId>,
    fow_reveal_ok: bool,
    dynamic_shroud_applied: bool,
    stealth_detector_applied: bool,
    last_applied_radius: f32,
}
#[derive(Debug, Serialize, Deserialize)]
struct SatelliteLegacyScan {
    id: u32,
    player_id: u32,
    player_mask: u32,
    location: Vec3,
    radius: f32,
    activate_frame: u32,
    expires_frame: u32,
    caster_id: Option<ObjectId>,
    fow_reveal_ok: bool,
    dynamic_shroud_applied: bool,
    stealth_detector_applied: bool,
    last_applied_radius: f32,
}
#[derive(Debug, Serialize, Deserialize)]
struct DroneLegacyScan {
    id: u32,
    player_id: u32,
    player_mask: u32,
    location: Vec3,
    radius: f32,
    activate_frame: u32,
    expires_frame: u32,
    caster_id: Option<ObjectId>,
    spawned_id: Option<ObjectId>,
    fow_reveal_ok: bool,
    spawn_ok: bool,
    dynamic_shroud_applied: bool,
    stealth_detector_applied: bool,
    grow_index: u32,
    growing: bool,
}

#[derive(Serialize)]
struct RuntimePayloadRef<'a> {
    radar: &'a HostRadarScanRegistry,
    satellites: &'a HostSpySatelliteRegistry,
    drones: &'a HostSpyDroneRegistry,
}
#[derive(Serialize, Deserialize)]
struct RuntimePayload {
    radar: HostRadarScanRegistry,
    satellites: HostSpySatelliteRegistry,
    drones: HostSpyDroneRegistry,
}

fn bits(v: Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}
fn vec3(b: [u32; 3]) -> Vec3 {
    Vec3::new(f32::from_bits(b[0]), f32::from_bits(b[1]), f32::from_bits(b[2]))
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else { return };
    if payload.radar.active.is_empty()
        && payload.satellites.active.is_empty()
        && payload.drones.activations.is_empty()
        && payload.radar.activations == 0
        && payload.satellites.activations == 0
        && payload.drones.total_activations == 0
    {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else { return };
    bytes.extend_from_slice(DSCR_MAGIC);
    append_u32(bytes, DSCR_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

fn capture(game_logic: &GameLogic) -> Option<DynamicShroudRegistrySnapshot> {
    let encoded = bincode_legacy::serialize(&RuntimePayloadRef {
        radar: &game_logic.radar_scans,
        satellites: &game_logic.spy_satellites,
        drones: &game_logic.spy_drones,
    })
    .ok()?;
    decode_legacy_payload(&encoded).ok()
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(DSCR_MAGIC) else {
        game_logic.radar_scans.clear();
        game_logic.spy_satellites.clear();
        game_logic.spy_drones.clear();
        return Ok(());
    };
    if record.version() != DSCR_VERSION {
        return Err(corrupted(format!("unknown DSCR suffix version {}", record.version())));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::DynamicShroud(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed dynamic-shroud representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (RuntimePayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy()).map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    // Replacement happens only after the complete typed payload validated and
    // re-decoded successfully.
    game_logic.radar_scans = payload.radar;
    game_logic.spy_satellites = payload.satellites;
    game_logic.spy_drones = payload.drones;
    Ok(())
}

pub(super) fn encode_typed_payload(
    payload: &DynamicShroudRegistrySnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(payload)?;
    let legacy = DynamicShroudLegacyPayload {
        radar: RadarLegacyRegistry {
            next_id: payload.radar.next_id,
            active: payload.radar.active.iter().map(legacy_radar).collect(),
            activations: payload.radar.activations,
            fow_reveals: payload.radar.fow_reveals,
            expirations: payload.radar.expirations,
            dynamic_shroud_applications: payload.radar.dynamic_shroud_applications,
            stealth_detector_applications: payload.radar.stealth_detector_applications,
            pings_spawned: payload.radar.pings_spawned,
        },
        satellites: SatelliteLegacyRegistry {
            next_id: payload.satellites.next_id,
            active: payload.satellites.active.iter().map(legacy_satellite).collect(),
            activations: payload.satellites.activations,
            fow_reveals: payload.satellites.fow_reveals,
            expirations: payload.satellites.expirations,
            dynamic_shroud_applications: payload.satellites.dynamic_shroud_applications,
            stealth_detector_applications: payload.satellites.stealth_detector_applications,
            pings_spawned: payload.satellites.pings_spawned,
        },
        drones: DroneLegacyRegistry {
            next_id: payload.drones.next_id,
            activations: payload.drones.activations.iter().map(legacy_drone).collect(),
            total_activations: payload.drones.total_activations,
            total_spawns: payload.drones.total_spawns,
            grow_pulses: payload.drones.grow_pulses,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<DynamicShroudRegistrySnapshot> {
    let (decoded, used): (DynamicShroudLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload bytes"));
    }
    let typed = DynamicShroudRegistrySnapshot {
        radar: RadarScanRegistrySnapshot {
            next_id: decoded.radar.next_id,
            active: decoded.radar.active.into_iter().map(typed_radar).collect(),
            activations: decoded.radar.activations,
            fow_reveals: decoded.radar.fow_reveals,
            expirations: decoded.radar.expirations,
            dynamic_shroud_applications: decoded.radar.dynamic_shroud_applications,
            stealth_detector_applications: decoded.radar.stealth_detector_applications,
            pings_spawned: decoded.radar.pings_spawned,
        },
        satellites: SpySatelliteRegistrySnapshot {
            next_id: decoded.satellites.next_id,
            active: decoded.satellites.active.into_iter().map(typed_satellite).collect(),
            activations: decoded.satellites.activations,
            fow_reveals: decoded.satellites.fow_reveals,
            expirations: decoded.satellites.expirations,
            dynamic_shroud_applications: decoded.satellites.dynamic_shroud_applications,
            stealth_detector_applications: decoded.satellites.stealth_detector_applications,
            pings_spawned: decoded.satellites.pings_spawned,
        },
        drones: SpyDroneRegistrySnapshot {
            next_id: decoded.drones.next_id,
            activations: decoded.drones.activations.into_iter().map(typed_drone).collect(),
            total_activations: decoded.drones.total_activations,
            total_spawns: decoded.drones.total_spawns,
            grow_pulses: decoded.drones.grow_pulses,
        },
    };
    validate_typed_payload(&typed)?;
    Ok(typed)
}

fn typed_radar(x: RadarLegacyScan) -> RadarScanSnapshot {
    RadarScanSnapshot {
        id: x.id, player_id: x.player_id, player_mask: x.player_mask,
        location_bits: bits(x.location), radius_bits: x.radius.to_bits(),
        activate_frame: x.activate_frame, expires_frame: x.expires_frame,
        caster_id: x.caster_id, fow_reveal_ok: x.fow_reveal_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        last_applied_radius_bits: x.last_applied_radius.to_bits(),
    }
}
fn legacy_radar(x: &RadarScanSnapshot) -> RadarLegacyScan {
    RadarLegacyScan {
        id: x.id, player_id: x.player_id, player_mask: x.player_mask,
        location: vec3(x.location_bits), radius: f32::from_bits(x.radius_bits),
        activate_frame: x.activate_frame, expires_frame: x.expires_frame,
        caster_id: x.caster_id, fow_reveal_ok: x.fow_reveal_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        last_applied_radius: f32::from_bits(x.last_applied_radius_bits),
    }
}
fn typed_satellite(x: SatelliteLegacyScan) -> SpySatelliteSnapshot {
    SpySatelliteSnapshot {
        id: x.id, player_id: x.player_id, player_mask: x.player_mask,
        location_bits: bits(x.location), radius_bits: x.radius.to_bits(),
        activate_frame: x.activate_frame, expires_frame: x.expires_frame,
        caster_id: x.caster_id, fow_reveal_ok: x.fow_reveal_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        last_applied_radius_bits: x.last_applied_radius.to_bits(),
    }
}
fn legacy_satellite(x: &SpySatelliteSnapshot) -> SatelliteLegacyScan {
    SatelliteLegacyScan {
        id: x.id, player_id: x.player_id, player_mask: x.player_mask,
        location: vec3(x.location_bits), radius: f32::from_bits(x.radius_bits),
        activate_frame: x.activate_frame, expires_frame: x.expires_frame,
        caster_id: x.caster_id, fow_reveal_ok: x.fow_reveal_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        last_applied_radius: f32::from_bits(x.last_applied_radius_bits),
    }
}
fn typed_drone(x: DroneLegacyScan) -> SpyDroneSnapshot {
    SpyDroneSnapshot {
        id: x.id, player_id: x.player_id, player_mask: x.player_mask,
        location_bits: bits(x.location), radius_bits: x.radius.to_bits(),
        activate_frame: x.activate_frame, expires_frame: x.expires_frame,
        caster_id: x.caster_id, spawned_id: x.spawned_id,
        fow_reveal_ok: x.fow_reveal_ok, spawn_ok: x.spawn_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        grow_index: x.grow_index, growing: x.growing,
    }
}
fn legacy_drone(x: &SpyDroneSnapshot) -> DroneLegacyScan {
    DroneLegacyScan {
        id: x.id, player_id: x.player_id, player_mask: x.player_mask,
        location: vec3(x.location_bits), radius: f32::from_bits(x.radius_bits),
        activate_frame: x.activate_frame, expires_frame: x.expires_frame,
        caster_id: x.caster_id, spawned_id: x.spawned_id,
        fow_reveal_ok: x.fow_reveal_ok, spawn_ok: x.spawn_ok,
        dynamic_shroud_applied: x.dynamic_shroud_applied,
        stealth_detector_applied: x.stealth_detector_applied,
        grow_index: x.grow_index, growing: x.growing,
    }
}

pub(super) fn validate_typed_payload(payload: &DynamicShroudRegistrySnapshot) -> SaveLoadResult<()> {
    validate_scans(
        payload.radar.active.iter().map(|s| {
            (
                s.id,
                s.location_bits,
                s.radius_bits,
                s.last_applied_radius_bits,
                s.caster_id,
                None,
            )
        }),
        "radar",
    )?;
    validate_scans(
        payload.satellites.active.iter().map(|s| {
            (
                s.id,
                s.location_bits,
                s.radius_bits,
                s.last_applied_radius_bits,
                s.caster_id,
                None,
            )
        }),
        "spy-satellite",
    )?;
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
    )
}

fn validate_scans(
    scans: impl Iterator<Item = (u32, [u32; 3], u32, u32, Option<ObjectId>, Option<ObjectId>)>,
    family: &str,
) -> SaveLoadResult<()> {
    let mut ids = HashSet::new();
    for (id, location, radius, last_radius, caster, spawned) in scans {
        let radius = f32::from_bits(radius);
        let last_radius = f32::from_bits(last_radius);
        if id == 0
            || !ids.insert(id)
            || !vec3(location).is_finite()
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
fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn typed_dscr_round_trips_exact_legacy_bytes_and_rejects_trailing() {
        let payload = sample_payload();
        let bytes = encode_typed_payload(&payload).unwrap();
        assert_eq!(decode_legacy_payload(&bytes).unwrap(), payload);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn duplicate_zero_or_nonfinite_scans_are_rejected() {
        let mut payload = sample_payload();
        payload.radar.active.push(payload.radar.active[0].clone());
        assert!(validate_typed_payload(&payload).is_err());
        let mut bad = sample_payload();
        bad.radar.active[0].location_bits[0] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&bad).is_err());
        bad = sample_payload();
        bad.radar.active[0].id = 0;
        assert!(validate_typed_payload(&bad).is_err());
    }

    #[test]
    fn absent_suffix_clears_stale_dynamic_shroud() {
        let mut logic = GameLogic::new();
        logic.radar_scans.record_activation(crate::game_logic::host_radar_scan::HostRadarScan {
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
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert_eq!(logic.radar_scans.active_count(), 0);
        assert_eq!(logic.spy_satellites.active_count(), 0);
        assert!(logic.spy_drones.last().is_none());
    }

    #[test]
    fn malformed_typed_dscr_rejects_before_receiver_mutation() {
        let mut payload = sample_payload();
        payload.radar.active.push(payload.radar.active[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.dynamic_shroud = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::dynamic_shroud(1, payload),
        );
        assert!(LifecycleRecords::from_typed(&snapshot.lifecycle_records).is_err());
    }

    #[test]
    fn dscr_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot.lifecycle_records.combat_projectile.as_mut().unwrap().payload =
            LifecycleRecordPayload::DynamicShroud(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag DSCR payload must be rejected"),
        };
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }

}
