//! Persist live Helix / HistoricBonus Firestorm DoT geometry.
//!
//! C++ `FirestormDynamicGeometryInfoUpdate::xfer` writes countdown/started,
//! radii/direction, particle ids, `m_effectsFired`, `m_scorchPlaced`, and
//! `m_lastDamageFrame`. Restore replaces the live registry and never re-drops.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry;
use crate::game_logic::{GameLogic, ObjectId, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const FSGM_MAGIC: &[u8; 4] = b"FSGM";
const FSGM_VERSION: u32 = 1;
const FIRESTORM_SYSTEMS: usize = gamelogic::object::behavior::MAX_FIRESTORM_SYSTEMS;

/// Schema-80 typed Helix napalm registry state. Floats retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelixNapalmRecordSnapshot {
    pub next_id: u32,
    pub active: Vec<HelixFirestormSnapshot>,
    pub drops: u32,
    pub projectile_spawns: u32,
    pub blast_hits: u32,
    pub blast_damage_dealt_bits: u32,
    pub zones_spawned: u32,
    pub expirations: u32,
    pub total_fire_damage_applied_bits: u32,
    pub fire_damage_applications: u32,
    pub objects_destroyed: u32,
    pub black_napalm_drops: u32,
}

/// One typed Helix Firestorm zone row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelixFirestormSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position_bits: [u32; 3],
    pub radius_bits: u32,
    pub damage_per_tick_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub black_napalm: bool,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
    pub switched_directions: bool,
    pub scorch_placed: bool,
    pub leftover_particle_system_ids: [u32; FIRESTORM_SYSTEMS],
    pub leftover_effects_fired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HelixNapalmPersistPayload {
    registry: HostHelixNapalmRegistry,
}

// Exact serde-order mirror of the private registry owner. Bincode carries no
// field names, so this is the legacy byte shape used for conversion.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct HelixNapalmLegacyPayload {
    registry: HelixNapalmLegacyRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HelixNapalmLegacyRegistry {
    next_id: u32,
    active: Vec<HelixFirestormLegacyZone>,
    drops: u32,
    projectile_spawns: u32,
    blast_hits: u32,
    blast_damage_dealt: f32,
    zones_spawned: u32,
    expirations: u32,
    total_fire_damage_applied: f32,
    fire_damage_applications: u32,
    objects_destroyed: u32,
    black_napalm_drops: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct HelixFirestormLegacyZone {
    id: u32,
    source_object: ObjectId,
    source_team: Team,
    position: Vec3,
    radius: f32,
    damage_per_tick: f32,
    activate_frame: u32,
    expires_frame: u32,
    next_tick_frame: u32,
    black_napalm: bool,
    total_damage_applied: f32,
    damage_applications: u32,
    objects_destroyed: u32,
    #[serde(default)]
    switched_directions: bool,
    #[serde(default)]
    scorch_placed: bool,
    #[serde(default)]
    leftover_particle_system_ids: [u32; FIRESTORM_SYSTEMS],
    #[serde(default)]
    leftover_effects_fired: bool,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.active.is_empty() && payload.drops == 0 && payload.zones_spawned == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(FSGM_MAGIC);
    append_u32(bytes, FSGM_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    game_logic.helix_napalm.clear();
    let Some(record) = records.get(FSGM_MAGIC) else {
        return Ok(());
    };
    if record.version() != FSGM_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown FSGM suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::HelixNapalm(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed helix-napalm representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (HelixNapalmPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    game_logic.helix_napalm = payload.registry;
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Option<HelixNapalmRecordSnapshot> {
    let legacy = HelixNapalmPersistPayload {
        registry: game_logic.helix_napalm.clone(),
    };
    let encoded = bincode_legacy::serialize(&legacy).ok()?;
    decode_legacy_payload(&encoded).ok()
}

/// Re-encode typed state in the exact legacy bincode body used by positional
/// migration and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(payload: &HelixNapalmRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    let legacy = HelixNapalmLegacyPayload {
        registry: HelixNapalmLegacyRegistry {
            next_id: payload.next_id,
            active: payload.active.iter().map(legacy_zone).collect(),
            drops: payload.drops,
            projectile_spawns: payload.projectile_spawns,
            blast_hits: payload.blast_hits,
            blast_damage_dealt: f32::from_bits(payload.blast_damage_dealt_bits),
            zones_spawned: payload.zones_spawned,
            expirations: payload.expirations,
            total_fire_damage_applied: f32::from_bits(payload.total_fire_damage_applied_bits),
            fire_damage_applications: payload.fire_damage_applications,
            objects_destroyed: payload.objects_destroyed,
            black_napalm_drops: payload.black_napalm_drops,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the registry.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<HelixNapalmRecordSnapshot> {
    let (decoded, used): (HelixNapalmLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(HelixNapalmRecordSnapshot {
        next_id: decoded.registry.next_id,
        active: decoded
            .registry
            .active
            .into_iter()
            .map(typed_zone)
            .collect(),
        drops: decoded.registry.drops,
        projectile_spawns: decoded.registry.projectile_spawns,
        blast_hits: decoded.registry.blast_hits,
        blast_damage_dealt_bits: decoded.registry.blast_damage_dealt.to_bits(),
        zones_spawned: decoded.registry.zones_spawned,
        expirations: decoded.registry.expirations,
        total_fire_damage_applied_bits: decoded.registry.total_fire_damage_applied.to_bits(),
        fire_damage_applications: decoded.registry.fire_damage_applications,
        objects_destroyed: decoded.registry.objects_destroyed,
        black_napalm_drops: decoded.registry.black_napalm_drops,
    })
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &HelixNapalmRecordSnapshot) -> SaveLoadResult<()> {
    if !f32::from_bits(payload.blast_damage_dealt_bits).is_finite()
        || f32::from_bits(payload.blast_damage_dealt_bits) < 0.0
        || !f32::from_bits(payload.total_fire_damage_applied_bits).is_finite()
        || f32::from_bits(payload.total_fire_damage_applied_bits) < 0.0
    {
        return Err(corrupted("invalid helix-napalm damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for zone in &payload.active {
        if zone.source_object.0 == 0 || !seen.insert(zone.id) {
            return Err(corrupted("invalid or duplicate helix-napalm row"));
        }
        let position = vec3(zone.position_bits);
        let radius = f32::from_bits(zone.radius_bits);
        let damage_per_tick = f32::from_bits(zone.damage_per_tick_bits);
        let total_damage = f32::from_bits(zone.total_damage_applied_bits);
        if !position.is_finite()
            || !radius.is_finite()
            || radius < 0.0
            || !damage_per_tick.is_finite()
            || damage_per_tick < 0.0
            || !total_damage.is_finite()
            || total_damage < 0.0
            || zone.expires_frame < zone.activate_frame
        {
            return Err(corrupted("invalid helix-napalm row state"));
        }
    }
    Ok(())
}

fn vec3(bits: [u32; 3]) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

fn bits(v: Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

fn legacy_zone(zone: &HelixFirestormSnapshot) -> HelixFirestormLegacyZone {
    HelixFirestormLegacyZone {
        id: zone.id,
        source_object: zone.source_object,
        source_team: zone.source_team,
        position: vec3(zone.position_bits),
        radius: f32::from_bits(zone.radius_bits),
        damage_per_tick: f32::from_bits(zone.damage_per_tick_bits),
        activate_frame: zone.activate_frame,
        expires_frame: zone.expires_frame,
        next_tick_frame: zone.next_tick_frame,
        black_napalm: zone.black_napalm,
        total_damage_applied: f32::from_bits(zone.total_damage_applied_bits),
        damage_applications: zone.damage_applications,
        objects_destroyed: zone.objects_destroyed,
        switched_directions: zone.switched_directions,
        scorch_placed: zone.scorch_placed,
        leftover_particle_system_ids: zone.leftover_particle_system_ids,
        leftover_effects_fired: zone.leftover_effects_fired,
    }
}

fn typed_zone(zone: HelixFirestormLegacyZone) -> HelixFirestormSnapshot {
    HelixFirestormSnapshot {
        id: zone.id,
        source_object: zone.source_object,
        source_team: zone.source_team,
        position_bits: bits(zone.position),
        radius_bits: zone.radius.to_bits(),
        damage_per_tick_bits: zone.damage_per_tick.to_bits(),
        activate_frame: zone.activate_frame,
        expires_frame: zone.expires_frame,
        next_tick_frame: zone.next_tick_frame,
        black_napalm: zone.black_napalm,
        total_damage_applied_bits: zone.total_damage_applied.to_bits(),
        damage_applications: zone.damage_applications,
        objects_destroyed: zone.objects_destroyed,
        switched_directions: zone.switched_directions,
        scorch_placed: zone.scorch_placed,
        leftover_particle_system_ids: zone.leftover_particle_system_ids,
        leftover_effects_fired: zone.leftover_effects_fired,
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("helix-napalm continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_payload() -> HelixNapalmRecordSnapshot {
        HelixNapalmRecordSnapshot {
            next_id: 1,
            active: vec![HelixFirestormSnapshot {
                id: 0,
                source_object: ObjectId(7),
                source_team: Team::China,
                position_bits: bits(Vec3::new(120.0, 0.0, 40.0)),
                radius_bits: 45.0f32.to_bits(),
                damage_per_tick_bits: 100.0f32.to_bits(),
                activate_frame: 30,
                expires_frame: 210,
                next_tick_frame: 60,
                black_napalm: false,
                total_damage_applied_bits: 25.0f32.to_bits(),
                damage_applications: 1,
                objects_destroyed: 0,
                switched_directions: true,
                scorch_placed: false,
                leftover_particle_system_ids: [0; FIRESTORM_SYSTEMS],
                leftover_effects_fired: true,
            }],
            drops: 1,
            projectile_spawns: 1,
            blast_hits: 2,
            blast_damage_dealt_bits: 150.0f32.to_bits(),
            zones_spawned: 1,
            expirations: 0,
            total_fire_damage_applied_bits: 25.0f32.to_bits(),
            fire_damage_applications: 1,
            objects_destroyed: 0,
            black_napalm_drops: 0,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        source.helix_napalm.record_drop_and_spawn_firestorm(
            ObjectId(7),
            Team::China,
            Vec3::new(120.0, 0.0, 40.0),
            30,
            false,
            2,
            150.0,
        );
        let zone = &mut source.helix_napalm.active_zones_mut()[0];
        zone.radius = 45.0;
        zone.next_tick_frame = 60;
        zone.switched_directions = true;
        zone.total_damage_applied = 25.0;
        zone.damage_applications = 1;
        source
    }

    #[test]
    fn snapshot_round_trips_firestorm_dot_geometry() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(FSGM_MAGIC)
                .is_some()
        );
        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let zone = &restored.helix_napalm.active_zones()[0];
        assert_eq!(zone.radius.to_bits(), 45.0f32.to_bits());
        assert_eq!(zone.next_tick_frame, 60);
        assert!(zone.switched_directions);
        assert_eq!(zone.total_damage_applied.to_bits(), 25.0f32.to_bits());
    }

    #[test]
    fn absent_suffix_clears_stale_firestorm() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.helix_napalm.active_count(), 0);
    }

    #[test]
    fn typed_helix_napalm_payload_round_trips_exact_legacy_bits() {
        let typed = sample_payload();
        let expected = encode_typed_payload(&typed).unwrap();
        assert_eq!(decode_legacy_payload(&expected).unwrap(), typed);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::helix_napalm(FSGM_VERSION, typed);
        let mut legacy_body = FSGM_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_helix_napalm_payload_rejects_trailing_bytes() {
        let mut trailing = encode_typed_payload(&sample_payload()).unwrap();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_helix_napalm_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::HelixNapalm(payload) = &mut snapshot
            .lifecycle_records
            .helix_napalm
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-80 FSGM payload must be typed state");
        };
        payload.active[0].position_bits[0] = f32::NAN.to_bits();
        let mut receiving = seed_source();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid helix-napalm row state"),
            "{error}"
        );
        assert_eq!(receiving.helix_napalm.active_count(), 1);
    }

    #[test]
    fn duplicate_typed_helix_napalm_ids_are_rejected() {
        let mut payload = sample_payload();
        let duplicate = payload.active[0].clone();
        payload.active.push(duplicate);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn helix_napalm_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::HelixNapalm(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic FSGM payload on CPRJ must be rejected"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
