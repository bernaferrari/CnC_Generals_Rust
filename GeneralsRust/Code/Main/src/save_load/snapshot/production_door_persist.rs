//! Persist C++ `ProductionUpdate` door + construction-complete residuals.
//!
//! C++ `ProductionUpdate::xfer` (`ProductionUpdate.cpp:1203-1376`) writes
//! `m_constructionCompleteFrame` and the raw `m_doors[DOOR_COUNT_MAX]`
//! `DoorInfo` array (`m_doorOpenedFrame` / `m_doorWaitOpenFrame` /
//! `m_doorClosedFrame` / `m_holdOpen`). After load a mid-open War Factory
//! door finishes opening and the waiting unit exits.
//!
//! Live host stores that table on `Object` as `production_door_phases[4]`,
//! `production_door_phase_end_frames[4]`, `production_door_active_index`,
//! `production_door_hold_open`, and `construction_complete_clear_frame`.
//! `ProductionModuleSnapshot` only covers queue / quantity / exit delay, so
//! a mid-open save snapped the door idle and stalled the unit.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! (and after SPCD / BPPL / SUBD / HSQD / BTRY / CBPD) so older decoders
//! ignore the extra bytes. No world snapshot version bump.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const PDRP_MAGIC: &[u8; 4] = b"PDRP";
const PDRP_VERSION: u32 = 2;

/// Schema-74 typed ProductionUpdate door row. Positional bincode framing is
/// not typed state; the v1 single-hold shape lifts into the canonical v2
/// per-door hold array exactly as the historical restore did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductionDoorRecordSnapshot {
    pub object_id: ObjectId,
    /// C++ `DoorInfo` phase per hangar (0 idle, 1 opening, 2 wait, 4 closing).
    pub phases: [u8; 4],
    /// Absolute frame when each door's current residual phase ends.
    pub phase_end_frames: [u32; 4],
    /// Reserved `ExitDoorType` index (0=DOOR_1 .. 3=DOOR_4).
    pub active_index: u8,
    /// C++ door-0 `DoorInfo::m_holdOpen` scalar alias.
    pub hold_open: bool,
    /// C++ `DoorInfo::m_holdOpen` per hangar stall.
    pub hold_opens: [bool; 4],
    /// Absolute frame when CONSTRUCTION_COMPLETE should clear (0 = inactive).
    pub construction_complete_clear_frame: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ProductionDoorPersistPayload {
    objects: Vec<ObjectProductionDoorPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectProductionDoorPersist {
    object_id: u32,
    /// C++ `DoorInfo` phase per hangar (0 idle, 1 opening, 2 wait, 4 closing).
    phases: [u8; 4],
    /// Absolute frame when each door's current residual phase ends.
    phase_end_frames: [u32; 4],
    /// Reserved `ExitDoorType` index (0=DOOR_1 .. 3=DOOR_4).
    active_index: u8,
    /// C++ `DoorInfo::m_holdOpen`.
    hold_open: bool,
    /// C++ `DoorInfo::m_holdOpen` per hangar stall (v2; door 0 mirrors `hold_open`).
    #[serde(default)]
    hold_opens: [bool; 4],
    /// Absolute frame when CONSTRUCTION_COMPLETE should clear (0 = inactive).
    construction_complete_clear_frame: u32,
}

/// v1 tails predate the per-door hold array.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ProductionDoorPersistPayloadV1 {
    objects: Vec<ObjectProductionDoorPersistV1>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectProductionDoorPersistV1 {
    object_id: u32,
    phases: [u8; 4],
    phase_end_frames: [u32; 4],
    active_index: u8,
    hold_open: bool,
    construction_complete_clear_frame: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let objects = capture(game_logic);
    if objects.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(PDRP_VERSION, &objects) else {
        return;
    };
    bytes.extend_from_slice(PDRP_MAGIC);
    append_u32(bytes, PDRP_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(PDRP_MAGIC) else {
        return Ok(());
    };
    let version = record.version();
    if version > PDRP_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown PDRP suffix version {version}"
        )));
    }
    let objects = match record.typed_payload() {
        Some(LifecycleRecordPayload::ProductionDoors(rows)) => rows.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed production-door representation"));
        }
        None => decode_legacy_payload(version, record.payload())?,
    };
    validate_typed_payload(&objects)?;
    apply_payload(game_logic, objects);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<ProductionDoorRecordSnapshot> {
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
        let has_doors = object.production_door_phases.iter().any(|&p| p != 0)
            || object.production_door_phase != 0
            || object.production_door_hold_open
            || object.production_door_active_index != 0
            || object.construction_complete_clear_frame != 0;
        if !has_doors {
            continue;
        }
        let mut phases = object.production_door_phases;
        let mut ends = object.production_door_phase_end_frames;
        if phases[0] == 0 && object.production_door_phase != 0 {
            phases[0] = object.production_door_phase;
            ends[0] = object.production_door_phase_end_frame;
        }
        objects.push(ProductionDoorRecordSnapshot {
            object_id: id,
            phases,
            phase_end_frames: ends,
            active_index: object.production_door_active_index,
            hold_open: object.production_door_hold_open,
            hold_opens: {
                // C++ xfer writes the raw m_doors[i].m_holdOpen array; the
                // live scalar is the door-0 alias, so keep both coherent.
                let mut hold_opens = object.production_door_hold_opens;
                if object.production_door_hold_open {
                    hold_opens[0] = true;
                }
                hold_opens
            },
            construction_complete_clear_frame: object.construction_complete_clear_frame,
        });
    }
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror. Version 1 uses
/// its historical scalar-hold shape; version 2 uses the per-door hold array.
pub(super) fn encode_typed_payload(
    version: u32,
    objects: &[ProductionDoorRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    match version {
        1 => {
            let legacy = ProductionDoorPersistPayloadV1 {
                objects: objects
                    .iter()
                    .map(|entry| ObjectProductionDoorPersistV1 {
                        object_id: entry.object_id.0,
                        phases: entry.phases,
                        phase_end_frames: entry.phase_end_frames,
                        active_index: entry.active_index,
                        hold_open: entry.hold_open,
                        construction_complete_clear_frame: entry.construction_complete_clear_frame,
                    })
                    .collect(),
            };
            bincode_legacy::serialize(&legacy).map_err(corrupted)
        }
        PDRP_VERSION => {
            let legacy = ProductionDoorPersistPayload {
                objects: objects
                    .iter()
                    .map(|entry| ObjectProductionDoorPersist {
                        object_id: entry.object_id.0,
                        phases: entry.phases,
                        phase_end_frames: entry.phase_end_frames,
                        active_index: entry.active_index,
                        hold_open: entry.hold_open,
                        hold_opens: entry.hold_opens,
                        construction_complete_clear_frame: entry.construction_complete_clear_frame,
                    })
                    .collect(),
            };
            bincode_legacy::serialize(&legacy).map_err(corrupted)
        }
        _ => Err(corrupted(format!("unknown PDRP suffix version {version}"))),
    }
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the one counted
/// object vector. Version-1 rows lift into the canonical v2 semantic shape by
/// mirroring the scalar hold into door zero, exactly as the historical loader.
pub(super) fn decode_legacy_payload(
    version: u32,
    payload: &[u8],
) -> SaveLoadResult<Vec<ProductionDoorRecordSnapshot>> {
    match version {
        1 => {
            let (decoded, used): (ProductionDoorPersistPayloadV1, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            if used != payload.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            Ok(decoded
                .objects
                .into_iter()
                .map(|entry| ProductionDoorRecordSnapshot {
                    object_id: ObjectId(entry.object_id),
                    phases: entry.phases,
                    phase_end_frames: entry.phase_end_frames,
                    active_index: entry.active_index,
                    hold_open: entry.hold_open,
                    hold_opens: [entry.hold_open, false, false, false],
                    construction_complete_clear_frame: entry.construction_complete_clear_frame,
                })
                .collect())
        }
        PDRP_VERSION => {
            let (decoded, used): (ProductionDoorPersistPayload, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            if used != payload.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            Ok(decoded
                .objects
                .into_iter()
                .map(|entry| ProductionDoorRecordSnapshot {
                    object_id: ObjectId(entry.object_id),
                    phases: entry.phases,
                    phase_end_frames: entry.phase_end_frames,
                    active_index: entry.active_index,
                    hold_open: entry.hold_open,
                    hold_opens: entry.hold_opens,
                    construction_complete_clear_frame: entry.construction_complete_clear_frame,
                })
                .collect())
        }
        _ => Err(corrupted(format!("unknown PDRP suffix version {version}"))),
    }
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing objects remain the owner's historical skip behavior.
pub(super) fn validate_typed_payload(
    objects: &[ProductionDoorRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(objects.len());
    for entry in objects {
        if entry.object_id.0 == 0 || !seen.insert(entry.object_id) {
            return Err(corrupted("invalid or duplicate production-door Object"));
        }
        if entry.active_index >= 4 {
            return Err(corrupted("invalid production-door active index"));
        }
        if entry
            .phases
            .iter()
            .any(|phase| !matches!(*phase, 0 | 1 | 2 | 4))
        {
            return Err(corrupted("invalid production-door phase"));
        }
    }
    Ok(())
}

fn apply_payload(game_logic: &mut GameLogic, objects: Vec<ProductionDoorRecordSnapshot>) {
    for entry in objects {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.production_door_phases = entry.phases;
        object.production_door_phase_end_frames = entry.phase_end_frames;
        object.production_door_active_index = entry.active_index;
        object.production_door_hold_opens = entry.hold_opens;
        object.construction_complete_clear_frame = entry.construction_complete_clear_frame;
        let active = (entry.active_index as usize).min(3);
        let phase = entry.phases[active];
        let end = entry.phase_end_frames[active];
        object.apply_production_door_phase_residual(phase);
        object.production_door_phase = object.production_door_phases[0];
        object.production_door_phase_end_frame = object.production_door_phase_end_frames[0];
        // Xfer is last writer: the residual sync re-derives the door-0 alias
        // from the array, so re-assert the saved hold state afterwards.
        object.production_door_hold_open = entry.hold_open;
        if entry.construction_complete_clear_frame > 0 {
            use crate::game_logic::host_enum_table_residual::construction_complete_model_bit;
            object.model_condition_bits |= 1u128 << construction_complete_model_bit();
        }
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("production-door continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(LifecycleRecords::parse(&[])
            .unwrap()
            .get(PDRP_MAGIC)
            .is_none());
        let mut logic = GameLogic::new();
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
    }

    #[test]
    fn snapshot_round_trips_war_factory_door_phase() {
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
            let factory = source.host_object_mut(factory_id).expect("factory");
            factory.production_door_phases = [1, 0, 0, 0];
            factory.production_door_phase_end_frames = [140, 0, 0, 0];
            factory.production_door_active_index = 0;
            factory.production_door_hold_open = true;
            factory.production_door_phase = 1;
            factory.production_door_phase_end_frame = 140;
            factory.construction_complete_clear_frame = 90;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(PDRP_MAGIC)
                .is_some(),
            "PDRP suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(factory_id).expect("restored factory");
        assert_eq!(loaded.production_door_phases, [1, 0, 0, 0]);
        assert_eq!(loaded.production_door_phase_end_frames, [140, 0, 0, 0]);
        assert_eq!(loaded.production_door_active_index, 0);
        assert!(loaded.production_door_hold_open);
        assert_eq!(loaded.production_door_phase, 1);
        assert_eq!(loaded.production_door_phase_end_frame, 140);
        assert_eq!(loaded.construction_complete_clear_frame, 90);

        let mut factory = restored.host_object_mut(factory_id).expect("tick factory");
        // C++ ProductionUpdate.cpp:528 uses elapsed > DoorOpeningTime.
        // Xfer preserves the opening marker; post-load does not advance it.
        assert!(!factory.tick_production_door(140));
        assert_eq!(factory.production_door_phase, 1);
        assert_eq!(factory.production_door_phases[0], 1);
        assert_eq!(factory.production_door_phase_end_frame, 140);
        assert_eq!(factory.production_door_phase_end_frames[0], 140);
        assert!(!factory.tick_production_door(141));
        assert_eq!(factory.production_door_phase, 2);
        assert_eq!(factory.production_door_phases[0], 2);
        // The saved hold keeps WAITING_OPEN after its wait duration expires.
        assert!(!factory.tick_production_door(10_141));
        assert_eq!(factory.production_door_phase, 2);
        assert_eq!(factory.production_door_phases[0], 2);
        assert!(factory.production_door_hold_open);
        assert!(factory.production_door_hold_opens[0]);

        fn world_with_factory() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world.templates.insert(
                "AmericaWarFactory".to_string(),
                ThingTemplate::new("AmericaWarFactory"),
            );
            world.add_player(Player::new(0, Team::USA, "USA", true));
            let factory = world
                .create_object("AmericaWarFactory", Team::USA, Vec3::new(20.0, 0.0, 16.0))
                .expect("factory");
            (world, factory)
        }

        fn sample_row(object_id: ObjectId) -> ProductionDoorRecordSnapshot {
            ProductionDoorRecordSnapshot {
                object_id,
                phases: [1, 0, 2, 4],
                phase_end_frames: [140, 0, 220, 320],
                active_index: 2,
                hold_open: true,
                hold_opens: [true, false, true, false],
                construction_complete_clear_frame: 90,
            }
        }

        #[test]
        fn typed_production_door_payload_round_trips_exact_legacy_bits() {
            let rows = vec![sample_row(ObjectId(7))];
            let mut expected = 1u64.to_le_bytes().to_vec();
            expected.extend_from_slice(&7u32.to_le_bytes());
            expected.extend_from_slice(&[1, 0, 2, 4]);
            for frame in [140u32, 0, 220, 320] {
                expected.extend_from_slice(&frame.to_le_bytes());
            }
            expected.push(2);
            expected.push(1);
            expected.extend_from_slice(&[1, 0, 1, 0]);
            expected.extend_from_slice(&90u32.to_le_bytes());

            assert_eq!(encode_typed_payload(PDRP_VERSION, &rows).unwrap(), expected);
            assert_eq!(
                decode_legacy_payload(PDRP_VERSION, &expected).unwrap(),
                rows
            );
            assert!(decode_legacy_payload(PDRP_VERSION, &expected[..expected.len() - 1]).is_err());
            let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::production_doors(
                PDRP_VERSION,
                rows,
            );
            let mut legacy_body = PDRP_VERSION.to_le_bytes().to_vec();
            legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
            legacy_body.extend_from_slice(&expected);
            assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
        }

        #[test]
        fn production_door_v1_legacy_payload_lifts_and_reencodes_exactly() {
            let rows = vec![ProductionDoorRecordSnapshot {
                hold_opens: [true, false, false, false],
                ..sample_row(ObjectId(7))
            }];
            let mut expected = 1u64.to_le_bytes().to_vec();
            expected.extend_from_slice(&7u32.to_le_bytes());
            expected.extend_from_slice(&[1, 0, 2, 4]);
            for frame in [140u32, 0, 220, 320] {
                expected.extend_from_slice(&frame.to_le_bytes());
            }
            expected.push(2);
            expected.push(1);
            expected.extend_from_slice(&90u32.to_le_bytes());
            assert_eq!(decode_legacy_payload(1, &expected).unwrap(), rows);
            assert_eq!(encode_typed_payload(1, &rows).unwrap(), expected);
        }

        #[test]
        fn legacy_production_door_payload_rejects_trailing_bytes() {
            let valid = encode_typed_payload(PDRP_VERSION, &[sample_row(ObjectId(1))]).unwrap();
            let mut trailing = valid;
            trailing.push(0);
            assert!(decode_legacy_payload(PDRP_VERSION, &trailing).is_err());
        }

        #[test]
        fn malformed_typed_production_door_rejects_before_receiver_mutation() {
            let (mut source, factory) = world_with_factory();
            {
                let object = source.host_object_mut(factory).unwrap();
                object.production_door_phases = [1, 0, 0, 0];
                object.production_door_phase_end_frames = [140, 0, 0, 0];
                object.production_door_hold_open = true;
                object.construction_complete_clear_frame = 90;
            }
            let builder = super::super::SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            let record = snapshot
                .lifecycle_records
                .production_doors
                .as_mut()
                .unwrap();
            let LifecycleRecordPayload::ProductionDoors(rows) = &mut record.payload else {
                panic!("schema-74 PDRP payload must be typed rows");
            };
            rows[0].object_id = ObjectId(0);

            let (mut receiving, receiving_factory) = world_with_factory();
            {
                let object = receiving.host_object_mut(receiving_factory).unwrap();
                object.production_door_phases = [4, 0, 0, 0];
                object.production_door_phase_end_frames = [300, 0, 0, 0];
                object.construction_complete_clear_frame = 30;
            }
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("invalid or duplicate production-door Object"),
                "{error}"
            );
            let object = receiving.host_object(receiving_factory).unwrap();
            assert_eq!(object.production_door_phases, [4, 0, 0, 0]);
            assert_eq!(object.production_door_phase_end_frames, [300, 0, 0, 0]);
            assert_eq!(object.construction_complete_clear_frame, 30);
        }

        #[test]
        fn duplicate_typed_production_door_rows_are_rejected() {
            let rows = vec![sample_row(ObjectId(7)), sample_row(ObjectId(7))];
            let error = validate_typed_payload(&rows).unwrap_err();
            assert!(error.to_string().contains("duplicate"), "{error}");
        }

        #[test]
        fn production_door_payload_on_wrong_record_is_rejected() {
            let mut snapshot = super::super::WorldSnapshot::default();
            snapshot
                .lifecycle_records
                .combat_projectile
                .as_mut()
                .unwrap()
                .payload = LifecycleRecordPayload::ProductionDoors(vec![sample_row(ObjectId(7))]);
            let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
                Ok(_) => panic!("semantic PDRP payload on CPRJ must be rejected"),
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
}
