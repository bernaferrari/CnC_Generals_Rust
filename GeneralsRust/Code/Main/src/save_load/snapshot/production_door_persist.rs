//! Persist C++ `ProductionUpdate` door + construction-complete residuals.
//!
//! C++ `ProductionUpdate::xfer` (`ProductionUpdate.cpp:1203-1376`) writes
//! `m_constructionCompleteFrame` and the raw `m_doors[DOOR_COUNT_MAX]`
//! `DoorInfo` array (`m_doorOpenedFrame` / `m_doorWaitOpenFrame` /
//! `m_doorClosedFrame` / `m_holdOpen`). After load a mid-open War Factory
//! door finishes opening and the waiting unit exits.
//!
//! Both save entry points preserve the receiving per-door phases, deadlines
//! and hold flags together with the active exit and construction deadline.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::production::ProductionDoorState;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const PDRP_MAGIC: &[u8; 4] = b"PDRP";
pub(super) const PDRP_VERSION: u32 = 3;

/// Typed continuation of the four ProductionUpdate doors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductionDoorRecordSnapshot {
    pub object_id: ObjectId,
    pub doors: ProductionDoorState,
    /// Absolute frame when CONSTRUCTION_COMPLETE should clear (0 = inactive).
    pub construction_complete_clear_frame: u32,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let objects = capture(game_logic);
    if objects.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&objects)?;
    Ok(Some(super::LifecycleRecordSnapshot::production_doors(
        PDRP_VERSION,
        objects,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(PDRP_MAGIC) else {
        return Ok(());
    };
    let Some(LifecycleRecordPayload::ProductionDoors(rows)) = record.typed_payload() else {
        return Err(corrupted("invalid typed production-door representation"));
    };
    validate_typed_payload(rows)?;
    apply_payload(game_logic, rows);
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
        let has_doors = object.production_doors.phases.iter().any(|&phase| phase != 0)
            || object.production_doors.hold_opens.iter().any(|&held| held)
            || object.production_doors.active_index != 0
            || object.construction_complete_clear_frame != 0;
        if !has_doors {
            continue;
        }
        objects.push(ProductionDoorRecordSnapshot {
            object_id: id,
            doors: object.production_doors,
            construction_complete_clear_frame: object.construction_complete_clear_frame,
        });
    }
    objects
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
        if entry.doors.active_index >= 4 {
            return Err(corrupted("invalid production-door active index"));
        }
        if entry
            .doors
            .phases
            .iter()
            .any(|phase| !matches!(*phase, 0 | 1 | 2 | 4))
        {
            return Err(corrupted("invalid production-door phase"));
        }
    }
    Ok(())
}

fn apply_payload(game_logic: &mut GameLogic, objects: &[ProductionDoorRecordSnapshot]) {
    for entry in objects {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.production_doors = entry.doors;
        object.construction_complete_clear_frame = entry.construction_complete_clear_frame;
        let active = usize::from(entry.doors.active_index);
        let phase = entry.doors.phases[active];
        object.apply_production_door_phase_residual(phase);
        if entry.construction_complete_clear_frame > 0 {
            use crate::game_logic::host_enum_table_residual::construction_complete_model_bit;
            object.model_condition_bits |= 1u128 << construction_complete_model_bit();
        }
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("production-door continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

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
            factory.production_doors.phases = [1, 0, 0, 0];
            factory.production_doors.phase_end_frames = [140, 0, 0, 0];
            factory.production_doors.active_index = 0;
            factory.production_doors.hold_opens[0] = true;
            factory.construction_complete_clear_frame = 90;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(PDRP_MAGIC)
                .is_some(),
            "the snapshot must carry the receiving door schedule"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(factory_id).expect("restored factory");
        assert_eq!(loaded.production_doors.phases, [1, 0, 0, 0]);
        assert_eq!(loaded.production_doors.phase_end_frames, [140, 0, 0, 0]);
        assert_eq!(loaded.production_doors.active_index, 0);
        assert!(loaded.production_doors.hold_opens[0]);
        assert_eq!(loaded.construction_complete_clear_frame, 90);

        let mut factory = restored.host_object_mut(factory_id).expect("tick factory");
        // C++ ProductionUpdate.cpp:528 uses elapsed > DoorOpeningTime.
        // Xfer preserves the opening marker; post-load does not advance it.
        assert!(!factory.tick_production_door(140));
        assert_eq!(factory.production_doors.phases[0], 1);
        assert_eq!(factory.production_doors.phase_end_frames[0], 140);
        assert!(!factory.tick_production_door(141));
        assert_eq!(factory.production_doors.phases[0], 2);
        // The saved hold keeps WAITING_OPEN after its wait duration expires.
        assert!(!factory.tick_production_door(10_141));
        assert_eq!(factory.production_doors.phases[0], 2);
        assert!(factory.production_doors.hold_opens[0]);
    }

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
            doors: ProductionDoorState {
                phases: [1, 0, 2, 4],
                phase_end_frames: [140, 0, 220, 320],
                active_index: 2,
                hold_opens: [true, false, true, false],
            },
            construction_complete_clear_frame: 90,
        }
    }

    #[test]
    fn hold_on_a_nonprimary_door_survives_direct_xfer_with_no_active_phase() {
        use crate::save_load::{Snapshot, WorldSnapshot, XferLoad, XferSave};
        use std::io::Cursor;

        let (mut source, factory) = world_with_factory();
        source.host_object_mut(factory).unwrap().production_doors.hold_opens[2] = true;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut encoded = Cursor::new(Vec::new());
        snapshot.xfer(&mut XferSave::new(&mut encoded)).unwrap();
        let mut snapshot = WorldSnapshot::default();
        snapshot
            .xfer(&mut XferLoad::new(Cursor::new(encoded.into_inner())))
            .unwrap();

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
        let object = restored.host_object(factory).unwrap();
        assert_eq!(object.production_doors.phases, [0; 4]);
        assert_eq!(object.production_doors.hold_opens, [false, false, true, false]);
    }

    #[test]
    fn malformed_typed_production_door_rejects_before_receiver_mutation() {
        let (mut source, factory) = world_with_factory();
        {
            let object = source.host_object_mut(factory).unwrap();
            object.production_doors.phases = [1, 0, 0, 0];
            object.production_doors.phase_end_frames = [140, 0, 0, 0];
            object.production_doors.hold_opens[0] = true;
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
            panic!("production-door payload must be typed rows");
        };
        rows[0].object_id = ObjectId(0);

        let (mut receiving, receiving_factory) = world_with_factory();
        {
            let object = receiving.host_object_mut(receiving_factory).unwrap();
            object.production_doors.phases = [4, 0, 0, 0];
            object.production_doors.phase_end_frames = [300, 0, 0, 0];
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
        assert_eq!(object.production_doors.phases, [4, 0, 0, 0]);
        assert_eq!(object.production_doors.phase_end_frames, [300, 0, 0, 0]);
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
