//! Persist live PowerPlant rod extend state.
//!
//! C++ `PowerPlantUpdate::xfer` v1 (`PowerPlantUpdate.cpp:117-131`) writes
//! UpdateModule base plus `m_extended`. Leftover `PowerPlantUpdate::xfer`
//! writes the same `extended` bool. Live stores the continuation in the
//! receiving roster's sparse `PowerPlantRods` component; the idle pair
//! (extended false, done frame 0) is the canonical absent slot exactly
//! where the legacy flat Object fields skipped capture.
//! Overcharge persist restores only `overcharge_enabled` and must not
//! re-fire the enable path (power_provided already includes the bonus).
//! Rods were never snapshotted — a mid-overcharge save dropped
//! POWER_PLANT_UPGRADED / in-flight extend.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore writes the sparse continuation only; it never calls
//! `begin_power_plant_rods_extend` or `enable_overcharge`.

use super::ObjectSnapshot;

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

/// Schema-73 typed PowerPlant rod row. Positional bincode framing and byte
/// order are not typed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerPlantRodsRecordSnapshot {
    pub object_id: ObjectId,
    pub rods_extended: bool,
    pub done_frame: u32,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<Vec<PowerPlantRodsRecordSnapshot>>> {
    let plants = capture(game_logic);
    if plants.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&plants)?;
    Ok(Some(plants))
}

pub(super) fn prepare<'a>(
    rows: Option<&'a [PowerPlantRodsRecordSnapshot]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<&'a [PowerPlantRodsRecordSnapshot]> {
    let plants = rows.unwrap_or_default();
    let mut seen = HashSet::with_capacity(plants.len());
    if plants.iter().any(|plant| {
        let id = plant.object_id;
        !objects.contains_key(&id) || !seen.insert(id)
    }) {
        return Err(SaveLoadError::Corrupted(
            "PPRD contains an unknown or duplicate object".into(),
        ));
    }
    Ok(plants)
}

fn capture(game_logic: &GameLogic) -> Vec<PowerPlantRodsRecordSnapshot> {
    let mut plants = Vec::new();
    let objects = game_logic.host_objects();
    for (id, _) in objects.registered() {
        // Sparse slots are never idle, so every retained continuation emits
        // exactly the row the legacy flat fields captured.
        let Some(rods) = objects.power_plant_rods(*id) else {
            continue;
        };
        plants.push(PowerPlantRodsRecordSnapshot {
            object_id: *id,
            rods_extended: rods.extended,
            done_frame: rods.done_frame,
        });
    }
    plants.sort_unstable_by_key(|entry| entry.object_id.0);
    plants
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Snapshot object existence remains the stricter `prepare` check.
pub(super) fn validate_typed_payload(
    plants: &[PowerPlantRodsRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(plants.len());
    if plants
        .iter()
        .any(|plant| plant.object_id.0 == 0 || !seen.insert(plant.object_id))
    {
        return Err(corrupted("PPRD invalid or duplicate power-plant Object"));
    }
    Ok(())
}

pub(super) fn apply(plants: &[PowerPlantRodsRecordSnapshot], game_logic: &mut GameLogic) {
    // The legacy flat-field reset loop cleared every live object; clearing
    // the sparse component is the same reset because slots only ever hold
    // non-idle continuations.
    game_logic.host_objects_mut().clear_power_plant_rods();
    for entry in plants {
        if game_logic.host_object(entry.object_id).is_none() {
            continue;
        }
        // C++ loadPostProcess does not re-run extendRods. Live overcharge
        // persist already stamps the module flag without re-firing enable.
        // An idle row writes the canonical absent slot, matching the legacy
        // flat fields bit-for-bit.
        game_logic.host_objects_mut().replace_power_plant_rods(
            entry.object_id,
            Some(generals_sim::object::PowerPlantRods {
                extended: entry.rods_extended,
                done_frame: entry.done_frame,
            }),
        );
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("power-plant-rods continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_power_plant_rods() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaPowerPlant".to_string(),
            ThingTemplate::new("AmericaPowerPlant"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let plant = source
            .create_object("AmericaPowerPlant", Team::USA, Vec3::new(20.0, 0.0, 16.0))
            .expect("plant");
        {
            let object = source.host_object_mut(plant).expect("plant obj");
            object.set_overcharge_enabled(true);
        }
        source.host_objects_mut().replace_power_plant_rods(
            plant,
            Some(generals_sim::object::PowerPlantRods {
                extended: true,
                done_frame: 120,
            }),
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.power_plant_rods.is_some(),
            "power_plant_rods rows must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let rods = restored
            .host_objects()
            .power_plant_rods(plant)
            .expect("restored rods continuation");
        assert!(rods.extended);
        assert_eq!(rods.done_frame, 120);
        let loaded = restored.host_object(plant).expect("restored plant");
        assert!(
            loaded.overcharge_enabled,
            "overcharge flag stays; enable path is not re-fired"
        );
    }

    fn world_with_plant() -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        world
            .admit_object_ini_sources([(
                "rods-save.ini".into(),
                "Object FramingTestPlant\n KindOf = STRUCTURE\n Body = StructureBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = PowerPlantUpdate Rods\n RodsExtendTime = 1000\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        let plant = world
            .create_object_for_player("FramingTestPlant", 0, Vec3::ZERO)
            .unwrap();
        (world, plant)
    }

    #[test]
    fn power_plant_rods_save_restores_deadline_that_equals_record_marker() {
        let (mut source, plant) = world_with_plant();
        let deadline = u32::from_le_bytes(*b"PPRD");
        source.frame = deadline - 30;
        assert!(source.begin_power_plant_rods_extend(plant));
        assert_eq!(
            source
                .host_objects()
                .power_plant_rods(plant)
                .unwrap()
                .done_frame,
            deadline
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
        let (mut restored, _) = world_with_plant();
        builder
            .restore_from_snapshot(&decoded, &mut restored)
            .unwrap();
        let upgrading =
            crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                "POWER_PLANT_UPGRADING",
            )
            .unwrap();
        let upgraded = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
            "POWER_PLANT_UPGRADED",
        )
        .unwrap();

        for world in [&mut source, &mut restored] {
            world.frame = deadline - 1;
            world.update_power_plant_rods();
            let rods = world.host_objects().power_plant_rods(plant).unwrap();
            assert_eq!(rods.done_frame, deadline);
            let object = world.host_object(plant).unwrap();
            assert_ne!(object.model_condition_bits & (1 << upgrading), 0);
            world.frame = deadline;
            world.update_power_plant_rods();
            let rods = world.host_objects().power_plant_rods(plant).unwrap();
            assert!(rods.extended);
            assert_eq!(rods.done_frame, 0);
            let object = world.host_object(plant).unwrap();
            assert_eq!(object.model_condition_bits & (1 << upgrading), 0);
            assert_ne!(object.model_condition_bits & (1 << upgraded), 0);
        }
    }

    #[test]
    fn power_plant_rods_save_ignores_marker_in_unrelated_timer() {
        let (mut source, plant) = world_with_plant();
        let timer = u32::from_le_bytes(*b"PPRD");
        source
            .host_object_mut(plant)
            .unwrap()
            .stealth_update.frames_granted = timer;
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let (mut restored, _) = world_with_plant();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        let object = restored.host_object(plant).unwrap();
        assert_eq!(object.stealth_update.frames_granted, timer);
        assert!(
            restored.host_objects().power_plant_rods(plant).is_none(),
            "an unrelated timer never manufactures a rods continuation"
        );
    }

    #[test]
    fn power_plant_rods_save_rejects_duplicate_object_before_restore() {
        let (mut source, plant) = world_with_plant();
        assert!(source.begin_power_plant_rods_extend(plant));
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();

        let mut rows = snapshot.lifecycle_records.power_plant_rods.clone().unwrap();
        rows.push(rows[0]);
        let mut duplicate_object = snapshot;
        duplicate_object.lifecycle_records.power_plant_rods = Some(rows);

        let (mut restored, _) = world_with_plant();
        restored.frame = 60;
        assert!(restored.begin_power_plant_rods_extend(plant));
        let error = builder
            .restore_from_snapshot(&duplicate_object, &mut restored)
            .unwrap_err();
        assert!(
            matches!(error, SaveLoadError::Corrupted(message) if message.contains("PPRD") && message.contains("duplicate"))
        );
        assert_eq!(restored.frame, 60);
        assert_eq!(
            restored
                .host_objects()
                .power_plant_rods(plant)
                .unwrap()
                .done_frame,
            90
        );
    }

    #[test]
    fn typed_power_plant_rods_payload_round_trips_exactly() {
        let rows = vec![PowerPlantRodsRecordSnapshot {
            object_id: ObjectId(7),
            rods_extended: true,
            done_frame: 120,
        }];
        let encoded = generals_save::codec::encode(&rows).unwrap();
        let restored: Vec<PowerPlantRodsRecordSnapshot> = generals_save::codec::decode_exact(&encoded).unwrap();
        assert_eq!(restored, rows);
    }

    #[test]
    fn malformed_typed_power_plant_rods_rejects_before_receiver_mutation() {
        let (mut source, plant) = world_with_plant();
        assert!(source.begin_power_plant_rods_extend(plant));
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let rows = snapshot
            .lifecycle_records
            .power_plant_rods
            .as_mut()
            .unwrap();
        rows[0].object_id = ObjectId(0);
        let (mut receiving, receiving_plant) = world_with_plant();
        receiving.frame = 60;
        assert!(receiving.begin_power_plant_rods_extend(receiving_plant));
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid or duplicate power-plant Object"),
            "{error}"
        );
        assert_eq!(receiving.frame, 60);
        assert_eq!(
            receiving
                .host_objects()
                .power_plant_rods(receiving_plant)
                .unwrap()
                .done_frame,
            90
        );
    }

    #[test]
    fn absent_suffix_clears_stale_rods() {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "AmericaPowerPlant".to_string(),
            ThingTemplate::new("AmericaPowerPlant"),
        );
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let plant = logic
            .create_object("AmericaPowerPlant", Team::USA, Vec3::ZERO)
            .expect("plant");
        logic.host_objects_mut().replace_power_plant_rods(
            plant,
            Some(generals_sim::object::PowerPlantRods {
                extended: true,
                done_frame: 44,
            }),
        );
        apply(&[], &mut logic);
        assert!(
            logic.host_objects().power_plant_rods(plant).is_none(),
            "an absent suffix clears every live rods continuation"
        );
    }
}
