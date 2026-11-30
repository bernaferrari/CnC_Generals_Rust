//! Persist C++ `ActiveBody::m_currentSubdualDamage` and
//! `SubdualDamageHelper::m_healingStepCountdown` on the existing v9
//! `lifecycle_tail` blob.
//!
//! C++ `ActiveBody::xfer` (`ActiveBody.cpp:1523`) writes the running
//! subdual pool; `SubdualDamageHelper::xfer` (`SubdualDamageHelper.cpp:91`)
//! writes the heal-step countdown. Live host already accumulates and heals
//! those fields, but `ObjectSnapshot` only stored `disabled_subdued`. After
//! load the bit stayed set forever because heal had no pool/countdown to
//! drain. Leftover ActiveBody / SubdualDamageHelper xfer already matches;
//! this suffix wires the same two values onto the live host path.
//!
//! Restore writes the subdual pool/countdown only; it never re-runs damage or
//! healing. Schema 83 stores the rows as typed state.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const SUBD_MAGIC: &[u8; 4] = b"SUBD";
const SUBD_VERSION: u32 = 1;
const SUBD_MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
const SUBD_ROW_BYTES: usize = 12;

/// Schema-83 typed subdual row. Positional bincode framing and byte order are
/// not typed state; the residual damage pool retains exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubdualRecordSnapshot {
    pub object_id: ObjectId,
    /// Exact IEEE bits of C++ `ActiveBody::m_currentSubdualDamage`.
    pub current_subdual_damage_bits: u32,
    /// C++ `SubdualDamageHelper::m_healingStepCountdown`.
    pub healing_step_countdown: u32,
}

impl SubdualRecordSnapshot {
    fn current_subdual_damage(self) -> f32 {
        f32::from_bits(self.current_subdual_damage_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(super) struct SubdualPersistPayload {
    objects: Vec<ObjectSubdualPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectSubdualPersist {
    object_id: u32,
    /// C++ `ActiveBody::m_currentSubdualDamage`.
    current_subdual_damage: f32,
    /// C++ `SubdualDamageHelper::m_healingStepCountdown`.
    healing_step_countdown: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let rows = capture(game_logic);
    if rows.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&rows) else {
        return;
    };
    bytes.extend_from_slice(SUBD_MAGIC);
    append_u32(bytes, SUBD_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

fn decode(records: &LifecycleRecords<'_>) -> SaveLoadResult<Option<Vec<SubdualRecordSnapshot>>> {
    let Some(record) = records.get(SUBD_MAGIC) else {
        return Ok(None);
    };
    if record.version() != SUBD_VERSION {
        return Err(SaveLoadError::Corrupted(
            "invalid SUBD version/length".into(),
        ));
    }
    let rows = match record.typed_payload() {
        Some(LifecycleRecordPayload::SubdualRows(rows)) => rows.clone(),
        Some(_) => return Err(corrupted("invalid typed subdual representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&rows)?;
    Ok(Some(rows))
}

pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<Vec<SubdualRecordSnapshot>>> {
    let payload = decode(records)?;
    if payload.as_ref().is_some_and(|payload| {
        payload
            .iter()
            .any(|entry| !snapshot.objects.contains_key(&entry.object_id))
    }) {
        return Err(SaveLoadError::Corrupted(
            "SUBD references no saved receiving actor".into(),
        ));
    }
    Ok(payload)
}

pub(super) fn apply(
    payload: Option<Vec<SubdualRecordSnapshot>>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(payload) = payload else {
        reset_subdual(game_logic);
        return Ok(());
    };
    validate_typed_payload(&payload)?;
    // Complete owner validation before assigning or clearing any pool/countdown.
    if payload
        .iter()
        .any(|entry| game_logic.host_object(entry.object_id).is_none())
    {
        return Err(SaveLoadError::Corrupted(
            "SUBD references no receiving actor".into(),
        ));
    }
    reset_subdual(game_logic);
    apply_payload(game_logic, payload);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<SubdualRecordSnapshot> {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        if object.subdual_damage == 0.0 && object.subdual_heal_countdown == 0 {
            continue;
        }
        objects.push(SubdualRecordSnapshot {
            object_id: id,
            current_subdual_damage_bits: object.subdual_damage.to_bits(),
            healing_step_countdown: object.subdual_heal_countdown,
        });
    }
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(records: &[SubdualRecordSnapshot]) -> SaveLoadResult<Vec<u8>> {
    let legacy = SubdualPersistPayload {
        objects: records
            .iter()
            .map(|record| ObjectSubdualPersist {
                object_id: record.object_id.0,
                current_subdual_damage: record.current_subdual_damage(),
                healing_step_countdown: record.healing_step_countdown,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode the exact legacy bincode payload. The fixed-int wire is one Vec
/// length (u64), then three four-byte fields per entry; validate that count
/// before serde can reserve memory. Trailing bytes cannot belong to SUBD.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<Vec<SubdualRecordSnapshot>> {
    if payload.len() > SUBD_MAX_PAYLOAD_BYTES {
        return Err(SaveLoadError::Corrupted(
            "invalid SUBD version/length".into(),
        ));
    }
    let count = payload
        .get(..8)
        .ok_or_else(|| SaveLoadError::Corrupted("SUBD missing object count".into()))?;
    let count = usize::try_from(u64::from_le_bytes(count.try_into().unwrap()))
        .map_err(|_| SaveLoadError::Corrupted("SUBD object count overflow".into()))?;
    if count
        .checked_mul(SUBD_ROW_BYTES)
        .and_then(|length| length.checked_add(8))
        != Some(payload.len())
    {
        return Err(SaveLoadError::Corrupted(
            "SUBD object count/length mismatch".into(),
        ));
    }
    let (decoded, used): (SubdualPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let rows = decoded
        .objects
        .into_iter()
        .map(|record| SubdualRecordSnapshot {
            object_id: ObjectId(record.object_id),
            current_subdual_damage_bits: record.current_subdual_damage.to_bits(),
            healing_step_countdown: record.healing_step_countdown,
        })
        .collect::<Vec<_>>();
    validate_typed_payload(&rows)?;
    Ok(rows)
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Original internalAddSubdualDamage clamps only the upper cap;
/// finite negative residual pools and every unsigned countdown remain valid.
pub(super) fn validate_typed_payload(records: &[SubdualRecordSnapshot]) -> SaveLoadResult<()> {
    if records.len() > (SUBD_MAX_PAYLOAD_BYTES - 8) / SUBD_ROW_BYTES {
        return Err(corrupted("subdual row count exceeds legacy payload bound"));
    }
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0
            || !record.current_subdual_damage().is_finite()
            || !seen.insert(record.object_id)
        {
            return Err(corrupted("invalid, nonfinite or duplicate SUBD owner"));
        }
    }
    Ok(())
}

fn reset_subdual(game_logic: &mut GameLogic) {
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        if let Some(object) = game_logic.host_object_mut(id) {
            object.subdual_damage = 0.0;
            object.subdual_heal_countdown = 0;
        }
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: Vec<SubdualRecordSnapshot>) {
    for entry in payload {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.subdual_damage = entry.current_subdual_damage();
        object.subdual_heal_countdown = entry.healing_step_countdown;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("subdual continuation: {error}"))
}

#[cfg(test)]
fn decode_from_lifecycle_tail(bytes: &[u8]) -> SaveLoadResult<Option<Vec<SubdualRecordSnapshot>>> {
    decode(&LifecycleRecords::parse(bytes)?)
}

#[cfg(test)]
fn apply_from_lifecycle_tail(bytes: &[u8], game_logic: &mut GameLogic) -> SaveLoadResult<()> {
    apply(decode_from_lifecycle_tail(bytes)?, game_logic)
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    fn framed_payload(payload: &SubdualPersistPayload) -> Vec<u8> {
        let encoded = bincode_legacy::serialize(payload).unwrap();
        let mut bytes = SUBD_MAGIC.to_vec();
        append_u32(&mut bytes, SUBD_VERSION);
        append_u32(&mut bytes, encoded.len() as u32);
        bytes.extend_from_slice(&encoded);
        bytes
    }
    #[test]
    fn subd_magic_inside_framed_timer_name_is_not_an_owner() {
        let mut bytes = b"SPCD".to_vec();
        append_u32(&mut bytes, 2); // supported legacy SPCD with three tables
        append_u32(&mut bytes, 1);
        append_u32(&mut bytes, 1);
        append_u32(&mut bytes, 1);
        append_u32(&mut bytes, 4);
        bytes.extend_from_slice(b"SUBD");
        bytes.extend_from_slice(&1.0f32.to_le_bytes());
        append_u32(&mut bytes, 0);
        append_u32(&mut bytes, 0);
        assert!(decode_from_lifecycle_tail(&bytes).unwrap().is_none());
        let actual = framed_payload(&SubdualPersistPayload {
            objects: vec![ObjectSubdualPersist {
                object_id: 9,
                current_subdual_damage: -3.5,
                healing_step_countdown: u32::MAX,
            }],
        });
        bytes.extend_from_slice(&actual);
        let decoded = decode_from_lifecycle_tail(&bytes).unwrap().unwrap();
        assert_eq!(decoded[0].current_subdual_damage(), -3.5);
        assert_eq!(decoded[0].healing_step_countdown, u32::MAX);
        bytes.extend_from_slice(&actual);
        assert!(
            decode_from_lifecycle_tail(&bytes).is_err(),
            "duplicate actual owner rejects"
        );
    }
    #[test]
    fn malformed_subd_rejects_duplicates_and_nonfinite_but_not_negative_history() {
        let entry = || ObjectSubdualPersist {
            object_id: 7,
            current_subdual_damage: -2.0,
            healing_step_countdown: 0,
        };
        assert!(
            decode_from_lifecycle_tail(&framed_payload(&SubdualPersistPayload {
                objects: vec![entry()],
            }))
            .unwrap()
            .is_some()
        );
        assert!(
            decode_from_lifecycle_tail(&framed_payload(&SubdualPersistPayload {
                objects: vec![entry(), entry()],
            }))
            .is_err()
        );
        let mut bad = entry();
        bad.current_subdual_damage = f32::NAN;
        assert!(
            decode_from_lifecycle_tail(&framed_payload(&SubdualPersistPayload {
                objects: vec![bad],
            }))
            .is_err()
        );
    }

    #[test]
    fn foreign_subdual_actor_rejects_before_changing_the_receiving_pool() {
        let mut world = GameLogic::new();
        world.templates.insert(
            "ReceivingSubdual".into(),
            ThingTemplate::new("ReceivingSubdual"),
        );
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        let id = world
            .create_object("ReceivingSubdual", Team::USA, Vec3::ZERO)
            .unwrap();
        {
            let actor = world.host_object_mut(id).unwrap();
            actor.subdual_damage = 12.0;
            actor.subdual_heal_countdown = 3;
        }
        let snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let payload = SubdualPersistPayload {
            objects: vec![
                ObjectSubdualPersist {
                    object_id: id.0,
                    current_subdual_damage: 99.0,
                    healing_step_countdown: 7,
                },
                ObjectSubdualPersist {
                    object_id: u32::MAX,
                    current_subdual_damage: -2.0,
                    healing_step_countdown: u32::MAX,
                },
            ],
        };
        let bytes = framed_payload(&payload);
        assert!(prepare(&LifecycleRecords::parse(&bytes).unwrap(), &snapshot).is_err());
        assert!(apply_from_lifecycle_tail(&bytes, &mut world).is_err());
        let actor = world.host_object(id).unwrap();
        assert_eq!(
            (actor.subdual_damage, actor.subdual_heal_countdown),
            (12.0, 3)
        );
        // The advertised table count must never drive an unbounded allocation.
        let mut forged = framed_payload(&SubdualPersistPayload::default());
        forged[12..20].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(decode_from_lifecycle_tail(&forged).is_err());
    }

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(decode_from_lifecycle_tail(&[]).unwrap().is_none());
    }

    #[test]
    fn snapshot_round_trips_subdual_pool_and_heal_countdown() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaWarFactory".to_string(),
            ThingTemplate::new("AmericaWarFactory"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let factory_id = source
            .create_object("AmericaWarFactory", Team::USA, Vec3::new(20.0, 0.0, 16.0))
            .expect("factory");
        {
            let (factory, health_events) = source
                .host_object_and_health_events_mut(factory_id)
                .expect("factory");
            factory.health.maximum = 2000.0;
            factory.health.current = 2000.0;
            factory.subdual_damage_cap = 2000.0;
            factory.subdual_heal_rate_frames = 15;
            factory.subdual_heal_amount = 50.0;
            factory.subdual_damage = 2000.0;
            factory.subdual_heal_countdown = 11;
            factory.set_disabled_subdued(
                true,
                health_events,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            assert!(factory.is_subdued_disabled());
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            decode(&LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap())
                .unwrap()
                .is_some(),
            "SUBD typed record must be present"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(factory_id).expect("restored factory");
        assert!(
            (loaded.subdual_damage - 2000.0).abs() < 1e-3,
            "m_currentSubdualDamage must survive load, got {}",
            loaded.subdual_damage
        );
        assert_eq!(
            loaded.subdual_heal_countdown, 11,
            "m_healingStepCountdown must survive load"
        );
        assert!(
            loaded.is_subdued_disabled(),
            "DISABLED_SUBDUED bit still restored from ObjectSnapshot"
        );
    }

    fn sample_subdual_rows() -> Vec<SubdualRecordSnapshot> {
        vec![SubdualRecordSnapshot {
            object_id: ObjectId(7),
            current_subdual_damage_bits: (-3.5f32).to_bits(),
            healing_step_countdown: u32::MAX,
        }]
    }

    #[test]
    fn typed_subdual_payload_round_trips_exact_legacy_bits() {
        let rows = sample_subdual_rows();
        let legacy = SubdualPersistPayload {
            objects: vec![ObjectSubdualPersist {
                object_id: 7,
                current_subdual_damage: -3.5,
                healing_step_countdown: u32::MAX,
            }],
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::subdual_rows(SUBD_VERSION, rows);
        let mut legacy_body = SUBD_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_subdual_payload_rejects_trailing_bytes() {
        let mut trailing = encode_typed_payload(&sample_subdual_rows()).unwrap();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_subdual_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source
            .templates
            .insert("SubdualOwner".into(), ThingTemplate::new("SubdualOwner"));
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let id = source
            .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        source.host_object_mut(id).unwrap().subdual_damage = 20.0;
        source.host_object_mut(id).unwrap().subdual_heal_countdown = 8;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::SubdualRows(rows) =
            &mut snapshot.lifecycle_records.subdual.as_mut().unwrap().payload
        else {
            panic!("schema-83 SUBD payload must be typed rows");
        };
        rows[0].current_subdual_damage_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving.templates = source.templates.clone();
        receiving.add_player(Player::new(0, Team::USA, "USA", true));
        let receiving_id = receiving
            .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .subdual_damage = 12.0;
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .subdual_heal_countdown = 3;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("nonfinite"), "{error}");
        let actor = receiving.host_object(receiving_id).unwrap();
        assert_eq!(
            (actor.subdual_damage, actor.subdual_heal_countdown),
            (12.0, 3)
        );
    }

    #[test]
    fn duplicate_typed_subdual_rows_are_rejected() {
        let mut rows = sample_subdual_rows();
        rows.push(rows[0]);
        assert!(validate_typed_payload(&rows)
            .unwrap_err()
            .to_string()
            .contains("duplicate"));
    }

    #[test]
    fn absent_subdual_record_clears_receiving_state() {
        let mut world = GameLogic::new();
        world
            .templates
            .insert("SubdualOwner".into(), ThingTemplate::new("SubdualOwner"));
        let id = world
            .create_object("SubdualOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        world.host_object_mut(id).unwrap().subdual_damage = 12.0;
        world.host_object_mut(id).unwrap().subdual_heal_countdown = 3;
        apply(None, &mut world).unwrap();
        let actor = world.host_object(id).unwrap();
        assert_eq!(
            (actor.subdual_damage, actor.subdual_heal_countdown),
            (0.0, 0)
        );
    }

    #[test]
    fn subdual_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::SubdualRows(sample_subdual_rows());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag SUBD payload must be rejected"),
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
