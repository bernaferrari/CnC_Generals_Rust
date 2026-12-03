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
use std::collections::HashSet;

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
    if record.version() != PDLS_VERSION {
        return Err(corrupted("invalid typed point-defense version"));
    }
    let Some(LifecycleRecordPayload::PointDefenseRows(rows)) = record.typed_payload() else {
        return Err(corrupted("invalid typed point-defense representation"));
    };
    validate_typed_payload(rows)?;
    for row in rows {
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
            .iter()
            .copied()
            .map(PointDefenseState::from)
            .collect();
    }
    Ok(())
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
        world.templates.insert(
            "DefenseSnapshot".into(),
            ThingTemplate::new("DefenseSnapshot"),
        );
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
        let mut snapshot = super::super::WorldSnapshot::default();
        let mut record = capture_record(&source).unwrap().unwrap();
        let LifecycleRecordPayload::PointDefenseRows(rows) = &mut record.payload else {
            panic!("expected typed point-defense rows");
        };
        rows[0].object_id = ObjectId(9999);
        snapshot.lifecycle_records.point_defense = Some(record);
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        let (mut restored, other_id) = world();
        restored
            .host_object_mut(other_id)
            .unwrap()
            .point_defense_states = vec![PointDefenseState {
            next_shot: 55,
            ..Default::default()
        }];
        assert!(apply(&records, &mut restored).is_err());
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
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.point_defense = capture_record(&source).unwrap();
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        let (mut restored, other_id) = world();
        assert_eq!(id, other_id);
        apply(&records, &mut restored).unwrap();
        let states = &restored.host_object(id).unwrap().point_defense_states;
        assert_eq!(
            (
                states[0].next_shot,
                states[0].next_scan,
                states[0].target,
                states[0].in_range
            ),
            (17, 4, Some(ObjectId(99)), true)
        );
        assert_eq!(states[1].next_shot, 31);
        apply(&LifecycleRecords::default(), &mut restored).unwrap();
        assert!(
            restored
                .host_object(id)
                .unwrap()
                .point_defense_states
                .is_empty()
        );
        assert_eq!(
            source.host_object(id).unwrap().point_defense_states[1].next_shot,
            31
        );
    }

    #[test]
    fn pdls_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::PointDefenseRows(sample_rows(ObjectId(7)));
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag PDLS payload must be rejected"),
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
