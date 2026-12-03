//! PointDefenseLaserUpdate continuation: one state per module on each Object.
//! C++ PointDefenseLaserUpdate.cpp:363-386 writes target, range and both timers.
//!
//! Schema 86 stores those rows as typed state. Current v3 writers store
//! countdown timers directly, matching C++ xfer. Rust-native v1/v2 stored an
//! absolute `next_ready_frame`; that legacy-only value is converted at the
//! migration boundary with the receiving world's/snapshot's frame using the
//! same saturating subtraction previously performed in `apply`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_point_defense::PointDefenseState;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const PDLS_MAGIC: &[u8; 4] = b"PDLS";
pub(super) const PDLS_VERSION: u32 = 3;

/// Schema-86 typed point-defense row for one Object. Positional bincode
/// framing is not state; module countdowns are relative frame counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointDefenseRecordSnapshot {
    pub object_id: ObjectId,
    pub states: Vec<PointDefenseStateSnapshot>,
}

/// Typed state of one authored PointDefenseLaserUpdate module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PointDefenseStateSnapshot {
    pub target: Option<ObjectId>,
    pub in_range: bool,
    pub next_scan: u32,
    pub next_shot: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PointDefenseLegacyRecord {
    object_id: u32,
    states: Vec<PointDefenseLegacyState>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct PointDefenseLegacyState {
    target: Option<ObjectId>,
    in_range: bool,
    next_scan: u32,
    next_shot: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct LegacyEntry {
    object_id: u32,
    next_ready_frame: u32,
}
#[derive(Debug, Serialize, Deserialize)]
struct LegacyV1 {
    ready: Vec<LegacyEntry>,
}
#[derive(Debug, Serialize, Deserialize)]
struct LegacyV2 {
    ready: Vec<LegacyEntry>,
    ready_1: Vec<LegacyEntry>,
}

impl From<PointDefenseStateSnapshot> for PointDefenseState {
    fn from(value: PointDefenseStateSnapshot) -> Self {
        Self {
            target: value.target,
            in_range: value.in_range,
            next_scan: value.next_scan,
            next_shot: value.next_shot,
        }
    }
}

impl From<PointDefenseState> for PointDefenseStateSnapshot {
    fn from(value: PointDefenseState) -> Self {
        Self {
            target: value.target,
            in_range: value.in_range,
            next_scan: value.next_scan,
            next_shot: value.next_shot,
        }
    }
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let rows = capture(game_logic);
    if rows.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&rows)?;
    Ok(Some(super::LifecycleRecordSnapshot::point_defense_rows(
        PDLS_VERSION,
        rows,
    )))
}

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, world: &GameLogic) {
    let rows = capture(world);
    if rows.is_empty() {
        return;
    }
    let Ok(payload) = encode_typed_payload(&rows) else {
        return;
    };
    bytes.extend_from_slice(PDLS_MAGIC);
    bytes.extend_from_slice(&PDLS_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&payload);
}

fn capture(world: &GameLogic) -> Vec<PointDefenseRecordSnapshot> {
    let mut rows: Vec<_> = world
        .objects
        .registered()
        .filter_map(|(&id, object)| {
            (!object.point_defense_states.is_empty()).then(|| PointDefenseRecordSnapshot {
                object_id: id,
                states: object
                    .point_defense_states
                    .iter()
                    .cloned()
                    .map(PointDefenseStateSnapshot::from)
                    .collect(),
            })
        })
        .collect();
    rows.sort_by_key(|row| row.object_id);
    rows
}

pub(super) fn apply(records: &LifecycleRecords<'_>, world: &mut GameLogic) -> SaveLoadResult<()> {
    let Some(record) = records.get(PDLS_MAGIC) else {
        for object in world.objects.registered_values_mut() {
            object.point_defense_states.clear();
        }
        return Ok(());
    };
    let frame = world.frame;
    let rows = match record.typed_payload() {
        Some(LifecycleRecordPayload::PointDefenseRows(rows)) => {
            if record.version() != PDLS_VERSION {
                return Err(corrupted("invalid typed point-defense version"));
            }
            rows.clone()
        }
        Some(_) => return Err(corrupted("invalid typed point-defense representation")),
        None => decode_legacy_payload(record.version(), record.payload(), frame)?,
    };
    validate_typed_payload(&rows)?;
    for row in &rows {
        if world.objects.get(&row.object_id).is_none() {
            return Err(corrupted("point-defense row references a missing object"));
        }
    }
    // Validation and existence staging are complete before any receiving
    // object is cleared or overwritten.
    for object in world.objects.registered_values_mut() {
        object.point_defense_states.clear();
    }
    for row in rows {
        let object = world
            .objects
            .get_mut(&row.object_id)
            .expect("validated point-defense owner");
        object.point_defense_states = row
            .states
            .into_iter()
            .map(PointDefenseState::from)
            .collect();
    }
    Ok(())
}

/// Decode exact legacy bytes into typed rows. `receiving_frame` is semantic
/// only for Rust-native v1/v2 absolute `next_ready_frame` migration; v3
/// countdowns pass through unchanged.
pub(super) fn decode_legacy_payload(
    version: u32,
    payload: &[u8],
    receiving_frame: u32,
) -> SaveLoadResult<Vec<PointDefenseRecordSnapshot>> {
    match version {
        1 | 2 => decode_legacy_absolute_rows(version, payload, receiving_frame),
        PDLS_VERSION => {
            let (decoded, used): (Vec<PointDefenseLegacyRecord>, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            if used != payload.len() {
                return Err(corrupted("trailing payload bytes"));
            }
            let rows = decoded
                .into_iter()
                .map(|row| PointDefenseRecordSnapshot {
                    object_id: ObjectId(row.object_id),
                    states: row
                        .states
                        .into_iter()
                        .map(|state| PointDefenseStateSnapshot {
                            target: state.target,
                            in_range: state.in_range,
                            next_scan: state.next_scan,
                            next_shot: state.next_shot,
                        })
                        .collect(),
                })
                .collect::<Vec<_>>();
            validate_typed_payload(&rows)?;
            Ok(rows)
        }
        _ => Err(corrupted(format!("unknown PDLS suffix version {version}"))),
    }
}

fn decode_legacy_absolute_rows(
    version: u32,
    payload: &[u8],
    receiving_frame: u32,
) -> SaveLoadResult<Vec<PointDefenseRecordSnapshot>> {
    let (first, second) = if version == 1 {
        let (old, used): (LegacyV1, usize) =
            bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                .map_err(corrupted)?;
        if used != payload.len() {
            return Err(corrupted("trailing v1 payload bytes"));
        }
        (old.ready, Vec::new())
    } else {
        let (old, used): (LegacyV2, usize) =
            bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                .map_err(corrupted)?;
        if used != payload.len() {
            return Err(corrupted("trailing v2 payload bytes"));
        }
        (old.ready, old.ready_1)
    };
    let mut rows: BTreeMap<ObjectId, Vec<PointDefenseStateSnapshot>> = BTreeMap::new();
    let mut slots = HashSet::new();
    for (index, entries) in [(0usize, first), (1usize, second)] {
        for entry in entries {
            let object_id = ObjectId(entry.object_id);
            if object_id.0 == 0 || !slots.insert((object_id, index)) {
                return Err(corrupted("invalid or duplicate legacy point-defense row"));
            }
            let states = rows.entry(object_id).or_default();
            states.resize_with(index + 1, PointDefenseStateSnapshot::default);
            states[index].next_shot = entry.next_ready_frame.saturating_sub(receiving_frame);
        }
    }
    let rows = rows
        .into_iter()
        .map(|(object_id, states)| PointDefenseRecordSnapshot { object_id, states })
        .collect::<Vec<_>>();
    validate_typed_payload(&rows)?;
    Ok(rows)
}

/// Re-encode typed rows in the exact current v3 legacy bincode body.
pub(super) fn encode_typed_payload(
    rows: &[PointDefenseRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(rows)?;
    let legacy = rows
        .iter()
        .map(|row| PointDefenseLegacyRecord {
            object_id: row.object_id.0,
            states: row
                .states
                .iter()
                .map(|state| PointDefenseLegacyState {
                    target: state.target,
                    in_range: state.in_range,
                    next_scan: state.next_scan,
                    next_shot: state.next_shot,
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

pub(super) fn validate_typed_payload(rows: &[PointDefenseRecordSnapshot]) -> SaveLoadResult<()> {
    let mut owners = HashSet::with_capacity(rows.len());
    for row in rows {
        if row.object_id.0 == 0 || !owners.insert(row.object_id) {
            return Err(corrupted("invalid or duplicate point-defense object"));
        }
        for state in &row.states {
            if state.target == Some(ObjectId(0)) {
                return Err(corrupted("invalid point-defense target"));
            }
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("point-defense continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};
    use glam::Vec3;

    fn world() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        world
            .templates
            .insert("DefenseSnapshot".into(), ThingTemplate::new("DefenseSnapshot"));
        let id = world
            .create_object("DefenseSnapshot", Team::USA, Vec3::ZERO)
            .unwrap();
        (world, id)
    }

    fn sample_rows(object_id: ObjectId) -> Vec<PointDefenseRecordSnapshot> {
        vec![PointDefenseRecordSnapshot {
            object_id,
            states: vec![
                PointDefenseStateSnapshot {
                    target: Some(ObjectId(99)),
                    in_range: true,
                    next_scan: 4,
                    next_shot: 17,
                },
                PointDefenseStateSnapshot {
                    next_shot: 31,
                    ..Default::default()
                },
            ],
        }]
    }

    #[test]
    fn typed_v3_round_trips_exact_legacy_bytes_and_rejects_trailing() {
        let rows = sample_rows(ObjectId(7));
        let bytes = encode_typed_payload(&rows).unwrap();
        assert_eq!(decode_legacy_payload(3, &bytes, 0).unwrap(), rows);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(3, &trailing, 0).is_err());
    }

    #[test]
    fn legacy_absolute_frames_convert_at_receiving_frame() {
        let old = LegacyV2 {
            ready: vec![LegacyEntry {
                object_id: 7,
                next_ready_frame: 130,
            }],
            ready_1: vec![LegacyEntry {
                object_id: 7,
                next_ready_frame: 90,
            }],
        };
        let bytes = bincode_legacy::serialize(&old).unwrap();
        let rows = decode_legacy_payload(2, &bytes, 100).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].states[0].next_shot, 30);
        assert_eq!(rows[0].states[1].next_shot, 0);
    }

    #[test]
    fn duplicate_or_zero_rows_are_rejected() {
        let mut rows = sample_rows(ObjectId(7));
        rows.push(rows[0].clone());
        assert!(validate_typed_payload(&rows).is_err());
        rows[1].object_id = ObjectId(0);
        assert!(validate_typed_payload(&rows).is_err());
        let mut target_zero = sample_rows(ObjectId(7));
        target_zero[0].states[0].target = Some(ObjectId(0));
        assert!(validate_typed_payload(&target_zero).is_err());
    }

    #[test]
    fn malformed_payload_rejects_before_receiver_mutation() {
        let (mut source, id) = world();
        source.host_object_mut(id).unwrap().point_defense_states = vec![PointDefenseState {
            next_shot: 17,
            ..Default::default()
        }];
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source);
        // Rewrite the only row owner to an object absent from the receiver.
        let row_offset = 8 + 8 + 4;
        bytes[row_offset..row_offset + 4].copy_from_slice(&9999u32.to_le_bytes());
        let (mut restored, other_id) = world();
        restored.host_object_mut(other_id).unwrap().point_defense_states = vec![PointDefenseState {
            next_shot: 55,
            ..Default::default()
        }];
        assert!(apply(&LifecycleRecords::parse(&bytes).unwrap(), &mut restored).is_err());
        assert_eq!(
            restored.host_object(other_id).unwrap().point_defense_states[0].next_shot,
            55
        );
    }

    #[test]
    fn snapshot_restores_each_module_and_clears_absent_state() {
        let (mut source, id) = world();
        source.host_object_mut(id).unwrap().point_defense_states = vec![
            PointDefenseState {
                next_shot: 17,
                next_scan: 4,
                target: Some(ObjectId(99)),
                in_range: true,
            },
            PointDefenseState {
                next_shot: 31,
                ..Default::default()
            },
        ];
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source);
        let (mut restored, other_id) = world();
        assert_eq!(id, other_id);
        apply(&LifecycleRecords::parse(&bytes).unwrap(), &mut restored).unwrap();
        let states = &restored.host_object(id).unwrap().point_defense_states;
        assert_eq!(
            (states[0].next_shot, states[0].next_scan, states[0].target, states[0].in_range),
            (17, 4, Some(ObjectId(99)), true)
        );
        assert_eq!(states[1].next_shot, 31);
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut restored).unwrap();
        assert!(restored
            .host_object(id)
            .unwrap()
            .point_defense_states
            .is_empty());
        assert_eq!(
            source.host_object(id).unwrap().point_defense_states[1].next_shot,
            31
        );
    }

    #[test]
    fn pdls_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot.lifecycle_records.combat_projectile.as_mut().unwrap().payload =
            LifecycleRecordPayload::PointDefenseRows(sample_rows(ObjectId(7)));
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag PDLS payload must be rejected"),
        };
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }

}
