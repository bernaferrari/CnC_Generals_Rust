//! Persist live Inferno Cannon FireFieldSmall burn zones.
//!
//! C++ FireFieldSmall objects persist via `DeletionUpdate::xfer` `m_dieFrame`
//! and `FireWeaponUpdate::xfer` weapon/`m_initialDelayFrame`. Leftover
//! `deletion_update.rs` / `fire_weapon_update.rs` already match those tables.
//! Live stores expires/next_tick/BlackNapalm on `GameLogic.inferno_fire_zones`.
//! Those records were live-only — a mid-burn save dropped remaining DoT.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore replaces the live registry and never re-runs `spawn_zone`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry;
use crate::game_logic::{GameLogic, ObjectId, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const INFR_MAGIC: &[u8; 4] = b"INFR";
const INFR_VERSION: u32 = 1;

/// Schema-76 typed Inferno fire-zone registry state. Positional bincode
/// framing is not typed state; every f32 retains exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfernoFireRecordSnapshot {
    pub next_id: u32,
    pub zones: Vec<InfernoFireZoneSnapshot>,
    pub zones_spawned: u32,
    pub fire_field_objects_spawned: u32,
    pub expirations: u32,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

/// One typed Inferno Cannon fire-damage zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InfernoFireZoneSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position_bits: [u32; 3],
    pub radius_bits: u32,
    pub damage_per_tick_bits: u32,
    pub activate_frame: u32,
    pub expires_frame: u32,
    pub next_tick_frame: u32,
    pub upgraded: bool,
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
    pub objects_destroyed: u32,
}

impl InfernoFireRecordSnapshot {
    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

impl InfernoFireZoneSnapshot {
    fn position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        )
    }

    fn radius(&self) -> f32 {
        f32::from_bits(self.radius_bits)
    }

    fn damage_per_tick(&self) -> f32 {
        f32::from_bits(self.damage_per_tick_bits)
    }

    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct InfernoFirePersistPayload {
    registry: HostInfernoFireZoneRegistry,
}

// Mirror of the registry's serde field order. Bincode encodes no field names,
// so this is the exact legacy byte shape while allowing conversion without
// reaching across the owner's private fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct InfernoFireLegacyPayload {
    registry: InfernoFireLegacyRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InfernoFireLegacyRegistry {
    next_id: u32,
    active: Vec<InfernoFireLegacyZone>,
    zones_spawned: u32,
    fire_field_objects_spawned: u32,
    expirations: u32,
    total_damage_applied: f32,
    damage_applications: u32,
    objects_destroyed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InfernoFireLegacyZone {
    id: u32,
    source_object: ObjectId,
    source_team: Team,
    position: Vec3,
    radius: f32,
    damage_per_tick: f32,
    activate_frame: u32,
    expires_frame: u32,
    next_tick_frame: u32,
    upgraded: bool,
    total_damage_applied: f32,
    damage_applications: u32,
    objects_destroyed: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.zones.is_empty() && payload.zones_spawned == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(INFR_MAGIC);
    append_u32(bytes, INFR_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    game_logic.inferno_fire_zones.clear();
    let Some(record) = records.get(INFR_MAGIC) else {
        return Ok(());
    };
    if record.version() != INFR_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown INFR suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::InfernoFires(payload)) => payload.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed inferno-fire representation"));
        }
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    // Serde can construct the registry owner's private fields. Encoding the
    // validated typed state first keeps one conversion path for typed and
    // detached-legacy input while preserving the exact legacy byte shape.
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (InfernoFirePersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    game_logic.inferno_fire_zones = payload.registry;
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Option<InfernoFireRecordSnapshot> {
    // The registry owns its active vector and next id privately. Round-tripping
    // the small registry through its existing serde representation captures the
    // exact same state without weakening that ownership boundary.
    let legacy = InfernoFirePersistPayload {
        registry: game_logic.inferno_fire_zones.clone(),
    };
    let encoded = bincode_legacy::serialize(&legacy).ok()?;
    decode_legacy_payload(&encoded).ok()
}

/// Re-encode typed state in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(payload: &InfernoFireRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    let legacy = InfernoFireLegacyPayload {
        registry: InfernoFireLegacyRegistry {
            next_id: payload.next_id,
            active: payload
                .zones
                .iter()
                .map(|zone| InfernoFireLegacyZone {
                    id: zone.id,
                    source_object: zone.source_object,
                    source_team: zone.source_team,
                    position: zone.position(),
                    radius: zone.radius(),
                    damage_per_tick: zone.damage_per_tick(),
                    activate_frame: zone.activate_frame,
                    expires_frame: zone.expires_frame,
                    next_tick_frame: zone.next_tick_frame,
                    upgraded: zone.upgraded,
                    total_damage_applied: zone.total_damage_applied(),
                    damage_applications: zone.damage_applications,
                    objects_destroyed: zone.objects_destroyed,
                })
                .collect(),
            zones_spawned: payload.zones_spawned,
            fire_field_objects_spawned: payload.fire_field_objects_spawned,
            expirations: payload.expirations,
            total_damage_applied: payload.total_damage_applied(),
            damage_applications: payload.damage_applications,
            objects_destroyed: payload.objects_destroyed,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the registry.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<InfernoFireRecordSnapshot> {
    let (decoded, used): (InfernoFireLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(InfernoFireRecordSnapshot {
        next_id: decoded.registry.next_id,
        zones: decoded
            .registry
            .active
            .into_iter()
            .map(|zone| InfernoFireZoneSnapshot {
                id: zone.id,
                source_object: zone.source_object,
                source_team: zone.source_team,
                position_bits: [
                    zone.position.x.to_bits(),
                    zone.position.y.to_bits(),
                    zone.position.z.to_bits(),
                ],
                radius_bits: zone.radius.to_bits(),
                damage_per_tick_bits: zone.damage_per_tick.to_bits(),
                activate_frame: zone.activate_frame,
                expires_frame: zone.expires_frame,
                next_tick_frame: zone.next_tick_frame,
                upgraded: zone.upgraded,
                total_damage_applied_bits: zone.total_damage_applied.to_bits(),
                damage_applications: zone.damage_applications,
                objects_destroyed: zone.objects_destroyed,
            })
            .collect(),
        zones_spawned: decoded.registry.zones_spawned,
        fire_field_objects_spawned: decoded.registry.fire_field_objects_spawned,
        expirations: decoded.registry.expirations,
        total_damage_applied_bits: decoded.registry.total_damage_applied.to_bits(),
        damage_applications: decoded.registry.damage_applications,
        objects_destroyed: decoded.registry.objects_destroyed,
    })
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &InfernoFireRecordSnapshot) -> SaveLoadResult<()> {
    if !payload.total_damage_applied().is_finite() {
        return Err(corrupted("invalid inferno-fire damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.zones.len());
    for zone in &payload.zones {
        if zone.source_object.0 == 0 || !seen.insert(zone.id) {
            return Err(corrupted("invalid or duplicate inferno-fire zone"));
        }
        if !zone.position().is_finite()
            || !zone.radius().is_finite()
            || zone.radius() < 0.0
            || !zone.damage_per_tick().is_finite()
            || zone.damage_per_tick() < 0.0
            || !zone.total_damage_applied().is_finite()
            || zone.total_damage_applied() < 0.0
        {
            return Err(corrupted("invalid inferno-fire zone state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("inferno-fire continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};

    fn sample_zone(id: u32) -> InfernoFireZoneSnapshot {
        InfernoFireZoneSnapshot {
            id,
            source_object: ObjectId(7),
            source_team: Team::China,
            position_bits: [40.0f32.to_bits(), 0.0f32.to_bits(), 12.0f32.to_bits()],
            radius_bits: 30.0f32.to_bits(),
            damage_per_tick_bits: 7.5f32.to_bits(),
            activate_frame: 10,
            expires_frame: 85,
            next_tick_frame: 18,
            upgraded: true,
            total_damage_applied_bits: 15.0f32.to_bits(),
            damage_applications: 2,
            objects_destroyed: 1,
        }
    }

    fn sample_payload() -> InfernoFireRecordSnapshot {
        InfernoFireRecordSnapshot {
            next_id: 1,
            zones: vec![sample_zone(0)],
            zones_spawned: 1,
            fire_field_objects_spawned: 1,
            expirations: 0,
            total_damage_applied_bits: 15.0f32.to_bits(),
            damage_applications: 2,
            objects_destroyed: 1,
        }
    }

    #[test]
    fn snapshot_round_trips_inferno_zones() {
        let mut source = GameLogic::new();
        source.inferno_fire_zones.spawn_zone(
            ObjectId(1),
            Team::China,
            Vec3::new(40.0, 0.0, 12.0),
            10,
            true,
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(INFR_MAGIC)
                .is_some(),
            "INFR suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(restored.inferno_fire_zones.active_count(), 1);
        let zone = &restored.inferno_fire_zones.active_zones()[0];
        assert!(zone.upgraded);
        assert_eq!(
            zone.expires_frame,
            10 + crate::game_logic::INFERNO_FIRE_DURATION_FRAMES
        );
    }

    #[test]
    fn absent_suffix_clears_stale_inferno_zones() {
        let mut logic = GameLogic::new();
        logic
            .inferno_fire_zones
            .spawn_zone(ObjectId(1), Team::China, Vec3::ZERO, 0, false);
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.inferno_fire_zones.active_count(), 0);
    }

    #[test]
    fn typed_inferno_fire_payload_round_trips_exact_legacy_bits() {
        let typed = sample_payload();
        let legacy = InfernoFireLegacyPayload {
            registry: InfernoFireLegacyRegistry {
                next_id: 1,
                active: vec![InfernoFireLegacyZone {
                    id: 0,
                    source_object: ObjectId(7),
                    source_team: Team::China,
                    position: Vec3::new(40.0, 0.0, 12.0),
                    radius: 30.0,
                    damage_per_tick: 7.5,
                    activate_frame: 10,
                    expires_frame: 85,
                    next_tick_frame: 18,
                    upgraded: true,
                    total_damage_applied: 15.0,
                    damage_applications: 2,
                    objects_destroyed: 1,
                }],
                zones_spawned: 1,
                fire_field_objects_spawned: 1,
                expirations: 0,
                total_damage_applied: 15.0,
                damage_applications: 2,
                objects_destroyed: 1,
            },
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&typed).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), typed);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::inferno_fires(INFR_VERSION, typed);
        let mut legacy_body = INFR_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_inferno_fire_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&sample_payload()).unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_inferno_fire_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.inferno_fire_zones.spawn_zone(
            ObjectId(1),
            Team::China,
            Vec3::new(40.0, 0.0, 12.0),
            10,
            true,
        );
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::InfernoFires(payload) = &mut snapshot
            .lifecycle_records
            .inferno_fire
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-76 INFR payload must be typed state");
        };
        payload.zones[0].radius_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving
            .inferno_fire_zones
            .spawn_zone(ObjectId(2), Team::USA, Vec3::ZERO, 4, false);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid inferno-fire zone state"),
            "{error}"
        );
        assert_eq!(receiving.inferno_fire_zones.active_count(), 1);
        assert_eq!(
            receiving.inferno_fire_zones.active_zones()[0].source_object,
            ObjectId(2)
        );
    }

    #[test]
    fn duplicate_typed_inferno_fire_zone_ids_are_rejected() {
        let mut payload = sample_payload();
        payload.zones.push(sample_zone(0));
        payload.zones[1].source_object = ObjectId(8);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn inferno_fire_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::InfernoFires(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic INFR payload on CPRJ must be rejected"),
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
