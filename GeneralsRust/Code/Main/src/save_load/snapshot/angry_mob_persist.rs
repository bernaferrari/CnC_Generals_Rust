//! Persist residual Angry Mob combat cadence. SpawnBehavior children and
//! replacement deadlines are persisted by the canonical lifecycle roster.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_angry_mob::HostAngryMobRegistry;
use crate::game_logic::{GameLogic, ObjectId, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const AMOB_MAGIC: &[u8; 4] = b"AMOB";
const AMOB_VERSION: u32 = 2;

/// Schema-78 typed Angry Mob registry state. Positional bincode framing is not
/// typed state; positions and damage totals retain exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AngryMobRecordSnapshot {
    pub active: Vec<AngryMobSnapshot>,
    pub members_spawned: u32,
    pub fire_ticks: u32,
    pub damage_applications: u32,
    pub total_damage_applied_bits: u32,
    pub objects_destroyed: u32,
}

impl AngryMobRecordSnapshot {
    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

/// One typed Angry Mob nexus combat-cadence row. The runtime birth generation
/// is deliberately absent: the legacy serde representation skips it and the
/// first receiving-world sync rebinds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AngryMobSnapshot {
    pub object_id: ObjectId,
    pub team: Team,
    pub next_tick_frame: u32,
    pub position_bits: [u32; 3],
    pub total_damage_applied_bits: u32,
    pub damage_applications: u32,
}

impl AngryMobSnapshot {
    fn position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        )
    }

    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AngryMobPersistPayload {
    registry: HostAngryMobRegistry,
}

// Mirror of the registry's serde field order. Bincode encodes no field names,
// so this is the exact legacy byte shape while allowing conversion without
// reaching across the owner's private fields. `HostAngryMobState::birth` is
// serde-skipped in the owner and therefore absent here as well.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct AngryMobLegacyPayload {
    registry: AngryMobLegacyRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AngryMobLegacyRegistry {
    active: Vec<AngryMobLegacyState>,
    members_spawned: u32,
    fire_ticks: u32,
    damage_applications: u32,
    total_damage_applied: f32,
    objects_destroyed: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AngryMobLegacyState {
    object_id: ObjectId,
    team: Team,
    next_tick_frame: u32,
    position: Vec3,
    total_damage_applied: f32,
    damage_applications: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.active.is_empty() && payload.members_spawned == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(AMOB_MAGIC);
    append_u32(bytes, AMOB_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep the previous roster.
    game_logic.angry_mobs.clear();
    let Some(record) = records.get(AMOB_MAGIC) else {
        return Ok(());
    };
    if record.version() != AMOB_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown AMOB suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::AngryMobs(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed angry-mob representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    // Serde can construct the registry owner's private fields. Encoding the
    // validated typed state first keeps one conversion path for typed and
    // detached-legacy input while preserving the exact legacy byte shape.
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (AngryMobPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    game_logic.angry_mobs = payload.registry;
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Option<AngryMobRecordSnapshot> {
    // The registry owns its active vector privately. Round-tripping the small
    // registry through its existing serde representation captures the exact
    // same state without weakening that ownership boundary.
    let legacy = AngryMobPersistPayload {
        registry: game_logic.angry_mobs.clone(),
    };
    let encoded = bincode_legacy::serialize(&legacy).ok()?;
    decode_legacy_payload(&encoded).ok()
}

/// Re-encode typed state in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(payload: &AngryMobRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    let legacy = AngryMobLegacyPayload {
        registry: AngryMobLegacyRegistry {
            active: payload
                .active
                .iter()
                .map(|mob| AngryMobLegacyState {
                    object_id: mob.object_id,
                    team: mob.team,
                    next_tick_frame: mob.next_tick_frame,
                    position: mob.position(),
                    total_damage_applied: mob.total_damage_applied(),
                    damage_applications: mob.damage_applications,
                })
                .collect(),
            members_spawned: payload.members_spawned,
            fire_ticks: payload.fire_ticks,
            damage_applications: payload.damage_applications,
            total_damage_applied: payload.total_damage_applied(),
            objects_destroyed: payload.objects_destroyed,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the registry.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<AngryMobRecordSnapshot> {
    let (decoded, used): (AngryMobLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(AngryMobRecordSnapshot {
        active: decoded
            .registry
            .active
            .into_iter()
            .map(|mob| AngryMobSnapshot {
                object_id: mob.object_id,
                team: mob.team,
                next_tick_frame: mob.next_tick_frame,
                position_bits: [
                    mob.position.x.to_bits(),
                    mob.position.y.to_bits(),
                    mob.position.z.to_bits(),
                ],
                total_damage_applied_bits: mob.total_damage_applied.to_bits(),
                damage_applications: mob.damage_applications,
            })
            .collect(),
        members_spawned: decoded.registry.members_spawned,
        fire_ticks: decoded.registry.fire_ticks,
        damage_applications: decoded.registry.damage_applications,
        total_damage_applied_bits: decoded.registry.total_damage_applied.to_bits(),
        objects_destroyed: decoded.registry.objects_destroyed,
    })
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &AngryMobRecordSnapshot) -> SaveLoadResult<()> {
    if !payload.total_damage_applied().is_finite() || payload.total_damage_applied() < 0.0 {
        return Err(corrupted("invalid angry-mob damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for mob in &payload.active {
        if mob.object_id.0 == 0 || !seen.insert(mob.object_id) {
            return Err(corrupted("invalid or duplicate angry-mob row"));
        }
        if !mob.position().is_finite()
            || !mob.total_damage_applied().is_finite()
            || mob.total_damage_applied() < 0.0
        {
            return Err(corrupted("invalid angry-mob row state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("angry-mob continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mob(object_id: ObjectId) -> AngryMobSnapshot {
        AngryMobSnapshot {
            object_id,
            team: Team::GLA,
            next_tick_frame: 42,
            position_bits: [40.0f32.to_bits(), 0.0f32.to_bits(), 12.0f32.to_bits()],
            total_damage_applied_bits: 17.0f32.to_bits(),
            damage_applications: 2,
        }
    }

    fn sample_payload() -> AngryMobRecordSnapshot {
        AngryMobRecordSnapshot {
            active: vec![sample_mob(ObjectId(7))],
            members_spawned: 5,
            fire_ticks: 3,
            damage_applications: 2,
            total_damage_applied_bits: 17.0f32.to_bits(),
            objects_destroyed: 1,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        let nexus = ObjectId(7);
        source
            .angry_mobs
            .sync_mobs(&[(nexus, Team::GLA, Vec3::new(40.0, 0.0, 12.0), 1)], 30);
        {
            let mob = &mut source.angry_mobs.active_mobs_mut()[0];
            mob.next_tick_frame = 42;
            mob.total_damage_applied = 17.0;
            mob.damage_applications = 2;
        }
        source.angry_mobs.members_spawned = 5;
        source.angry_mobs.fire_ticks = 3;
        source.angry_mobs.damage_applications = 2;
        source.angry_mobs.total_damage_applied = 17.0;
        source.angry_mobs.objects_destroyed = 1;
        source
    }

    #[test]
    fn snapshot_round_trips_angry_mob_combat_cadence() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(AMOB_MAGIC)
                .is_some(),
            "AMOB suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored
            .angry_mobs
            .sync_mobs(&[(ObjectId(99), Team::USA, Vec3::ZERO, 1)], 1);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let reg = restored.angry_mobs();
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.members_spawned, 5);
        let mob = &reg.active_mobs()[0];
        assert_eq!(mob.object_id, ObjectId(7));
        assert_eq!(mob.team, Team::GLA);
        assert_eq!(mob.next_tick_frame, 42);
        assert_eq!(mob.total_damage_applied.to_bits(), 17.0f32.to_bits());
        assert_eq!(mob.damage_applications, 2);
        assert_eq!(mob.position.x.to_bits(), 40.0f32.to_bits());
        assert_eq!(mob.position.z.to_bits(), 12.0f32.to_bits());
        // Runtime generations are rebound on the first receiving-world sync.
        restored.angry_mobs.sync_mobs(
            &[(ObjectId(7), Team::GLA, Vec3::new(40.0, 0.0, 12.0), 2)],
            31,
        );
        let mob = &restored.angry_mobs().active_mobs()[0];
        assert_eq!(mob.next_tick_frame, 42);
        assert_eq!(mob.total_damage_applied.to_bits(), 17.0f32.to_bits());
    }

    #[test]
    fn absent_suffix_clears_stale_angry_mobs() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.angry_mobs.active_count(), 0);
    }

    #[test]
    fn pre_cutover_registry_payload_is_rejected() {
        let mut legacy = b"AMOB".to_vec();
        append_u32(&mut legacy, 1);
        append_u32(&mut legacy, 0);
        let error = apply(
            &LifecycleRecords::parse(&legacy).unwrap(),
            &mut GameLogic::new(),
        )
        .unwrap_err();
        assert!(error.to_string().contains("unknown AMOB suffix version 1"));
    }

    #[test]
    fn typed_angry_mob_payload_round_trips_exact_legacy_bits() {
        let typed = sample_payload();
        let legacy = AngryMobLegacyPayload {
            registry: AngryMobLegacyRegistry {
                active: vec![AngryMobLegacyState {
                    object_id: ObjectId(7),
                    team: Team::GLA,
                    next_tick_frame: 42,
                    position: Vec3::new(40.0, 0.0, 12.0),
                    total_damage_applied: 17.0,
                    damage_applications: 2,
                }],
                members_spawned: 5,
                fire_ticks: 3,
                damage_applications: 2,
                total_damage_applied: 17.0,
                objects_destroyed: 1,
            },
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&typed).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), typed);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::angry_mobs(AMOB_VERSION, typed);
        let mut legacy_body = AMOB_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_angry_mob_payload_rejects_trailing_bytes() {
        let mut trailing = encode_typed_payload(&sample_payload()).unwrap();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_angry_mob_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::AngryMobs(payload) = &mut snapshot
            .lifecycle_records
            .angry_mob
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-78 AMOB payload must be typed state");
        };
        payload.active[0].position_bits[0] = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving
            .angry_mobs
            .sync_mobs(&[(ObjectId(99), Team::USA, Vec3::ZERO, 1)], 1);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid angry-mob row state"),
            "{error}"
        );
        assert_eq!(receiving.angry_mobs.active_count(), 1);
        assert_eq!(
            receiving.angry_mobs.active_mobs()[0].object_id,
            ObjectId(99)
        );
    }

    #[test]
    fn duplicate_typed_angry_mob_object_ids_are_rejected() {
        let mut payload = sample_payload();
        payload.active.push(sample_mob(ObjectId(7)));
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn angry_mob_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::AngryMobs(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic AMOB payload on CPRJ must be rejected"),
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
