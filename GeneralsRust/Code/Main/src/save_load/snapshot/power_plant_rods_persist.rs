//! Persist live PowerPlant rod extend state.
//!
//! C++ `PowerPlantUpdate::xfer` v1 (`PowerPlantUpdate.cpp:117-131`) writes
//! UpdateModule base plus `m_extended`. Leftover `PowerPlantUpdate::xfer`
//! writes the same `extended` bool. Live stores
//! `Object.power_plant_rods_extended` + `power_plant_rods_done_frame`.
//! Overcharge persist restores only `overcharge_enabled` and must not
//! re-fire the enable path (power_provided already includes the bonus).
//! Rods were never snapshotted — a mid-overcharge save dropped
//! POWER_PLANT_UPGRADED / in-flight extend.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore writes the two fields only; it never calls
//! `begin_power_plant_rods_extend` or `enable_overcharge`.

use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const PPRD_MAGIC: &[u8; 4] = b"PPRD";
const PPRD_VERSION: u32 = 1;

/// Schema-73 typed PowerPlant rod row. Positional bincode framing and byte
/// order are not typed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerPlantRodsRecordSnapshot {
    pub object_id: ObjectId,
    pub rods_extended: bool,
    pub done_frame: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PowerPlantRodsPersistPayload {
    plants: Vec<PowerPlantRodsPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PowerPlantRodsPersist {
    object_id: u32,
    rods_extended: bool,
    done_frame: u32,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let plants = capture(game_logic);
    if plants.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&plants)?;
    Ok(Some(super::LifecycleRecordSnapshot::power_plant_rods(
        PPRD_VERSION,
        plants,
    )))
}

pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<Vec<PowerPlantRodsRecordSnapshot>> {
    let Some(record) = records.get(PPRD_MAGIC) else {
        return Ok(Vec::new());
    };
    if record.version() != PPRD_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown PPRD suffix version {}",
            record.version()
        )));
    }
    let plants = match record.typed_payload() {
        Some(LifecycleRecordPayload::PowerPlantRods(rows)) => rows.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed power-plant-rods representation"));
        }
        None => decode_legacy_payload(record.payload())?,
    };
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
    for (id, object) in game_logic.host_objects().registered() {
        if !object.power_plant_rods_extended && object.power_plant_rods_done_frame == 0 {
            continue;
        }
        plants.push(PowerPlantRodsRecordSnapshot {
            object_id: *id,
            rods_extended: object.power_plant_rods_extended,
            done_frame: object.power_plant_rods_done_frame,
        });
    }
    plants.sort_unstable_by_key(|entry| entry.object_id.0);
    plants
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    plants: &[PowerPlantRodsRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = PowerPlantRodsPersistPayload {
        plants: plants
            .iter()
            .map(|plant| PowerPlantRodsPersist {
                object_id: plant.object_id.0,
                rods_extended: plant.rods_extended,
                done_frame: plant.done_frame,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the one counted
/// plant vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<PowerPlantRodsRecordSnapshot>> {
    let (decoded, used): (PowerPlantRodsPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .plants
        .into_iter()
        .map(|plant| PowerPlantRodsRecordSnapshot {
            object_id: ObjectId(plant.object_id),
            rods_extended: plant.rods_extended,
            done_frame: plant.done_frame,
        })
        .collect())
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

pub(super) fn apply(plants: Vec<PowerPlantRodsRecordSnapshot>, game_logic: &mut GameLogic) {
    for object in game_logic.host_objects_mut().registered_values_mut() {
        object.power_plant_rods_extended = false;
        object.power_plant_rods_done_frame = 0;
    }
    for entry in plants {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        // C++ loadPostProcess does not re-run extendRods. Live overcharge
        // persist already stamps the module flag without re-firing enable.
        object.power_plant_rods_extended = entry.rods_extended;
        object.power_plant_rods_done_frame = entry.done_frame;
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
            object.power_plant_rods_extended = true;
            object.power_plant_rods_done_frame = 120;
            object.set_overcharge_enabled(true);
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(PPRD_MAGIC)
                .is_some(),
            "PPRD suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(plant).expect("restored plant");
        assert!(loaded.power_plant_rods_extended);
        assert_eq!(loaded.power_plant_rods_done_frame, 120);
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
        let deadline = u32::from_le_bytes(*PPRD_MAGIC);
        source.frame = deadline - 30;
        assert!(source.begin_power_plant_rods_extend(plant));
        assert_eq!(
            source
                .host_object(plant)
                .unwrap()
                .power_plant_rods_done_frame,
            deadline
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = bincode_legacy::serialize(&snapshot).unwrap();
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
            let object = world.host_object(plant).unwrap();
            assert_eq!(object.power_plant_rods_done_frame, deadline);
            assert_ne!(object.model_condition_bits & (1 << upgrading), 0);
            world.frame = deadline;
            world.update_power_plant_rods();
            let object = world.host_object(plant).unwrap();
            assert!(object.power_plant_rods_extended);
            assert_eq!(object.power_plant_rods_done_frame, 0);
            assert_eq!(object.model_condition_bits & (1 << upgrading), 0);
            assert_ne!(object.model_condition_bits & (1 << upgraded), 0);
        }
    }

    #[test]
    fn power_plant_rods_save_ignores_marker_in_unrelated_timer() {
        let (mut source, plant) = world_with_plant();
        let timer = u32::from_le_bytes(*PPRD_MAGIC);
        source
            .host_object_mut(plant)
            .unwrap()
            .stealth_frames_granted = timer;
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let (mut restored, _) = world_with_plant();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        let object = restored.host_object(plant).unwrap();
        assert_eq!(object.stealth_frames_granted, timer);
        assert!(!object.power_plant_rods_extended);
        assert_eq!(object.power_plant_rods_done_frame, 0);
    }

    #[test]
    fn power_plant_rods_save_rejects_duplicate_record_or_object_before_restore() {
        let (mut source, plant) = world_with_plant();
        assert!(source.begin_power_plant_rods_extend(plant));
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();

        // Positional duplicate records are a legacy-container malformation. Keep
        // that malformed-input coverage at the explicit v60 conversion boundary;
        // schema 61's named field cannot represent a duplicate tag.
        let legacy = crate::save_load::snapshot::LifecycleRecordSnapshots {
            power_plant_rods: snapshot.lifecycle_records.power_plant_rods.clone(),
            ..Default::default()
        }
        .to_legacy_bytes()
        .unwrap();
        let legacy_records = LifecycleRecords::parse(&legacy).unwrap();
        let range = legacy_records.get(PPRD_MAGIC).unwrap().range();
        let mut duplicate_legacy = legacy.clone();
        duplicate_legacy.splice(range.end..range.end, legacy[range].iter().copied());
        assert!(
            crate::save_load::snapshot::LifecycleRecordSnapshots::from_legacy_bytes(
                &duplicate_legacy,
            )
            .is_err()
        );

        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        let mut rows = prepare(&records, &snapshot.objects).unwrap();
        rows.push(rows[0]);
        let mut duplicate_object = snapshot;
        duplicate_object
            .lifecycle_records
            .power_plant_rods
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::PowerPlantRods(rows);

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
                .host_object(plant)
                .unwrap()
                .power_plant_rods_done_frame,
            90
        );
    }

    #[test]
    fn typed_power_plant_rods_payload_round_trips_exact_legacy_bits() {
        let rows = vec![PowerPlantRodsRecordSnapshot {
            object_id: ObjectId(7),
            rods_extended: true,
            done_frame: 120,
        }];
        let mut expected = 1u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.push(1);
        expected.extend_from_slice(&120u32.to_le_bytes());
        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::power_plant_rods(
            PPRD_VERSION,
            rows,
        );
        let mut legacy_body = PPRD_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_power_plant_rods_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[PowerPlantRodsRecordSnapshot {
            object_id: ObjectId(1),
            rods_extended: false,
            done_frame: 4,
        }])
        .unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_power_plant_rods_rejects_before_receiver_mutation() {
        let (mut source, plant) = world_with_plant();
        assert!(source.begin_power_plant_rods_extend(plant));
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .power_plant_rods
            .as_mut()
            .unwrap();
        let LifecycleRecordPayload::PowerPlantRods(rows) = &mut record.payload else {
            panic!("schema-73 PPRD payload must be typed rows");
        };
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
                .host_object(receiving_plant)
                .unwrap()
                .power_plant_rods_done_frame,
            90
        );
    }

    #[test]
    fn power_plant_rods_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::PowerPlantRods(vec![
            PowerPlantRodsRecordSnapshot {
                object_id: ObjectId(7),
                rods_extended: true,
                done_frame: 120,
            },
        ]);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic PPRD payload on CPRJ must be rejected"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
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
        {
            let object = logic.host_object_mut(plant).expect("plant obj");
            object.power_plant_rods_extended = true;
            object.power_plant_rods_done_frame = 44;
        }
        apply(Vec::new(), &mut logic);
        let object = logic.host_object(plant).expect("plant");
        assert!(!object.power_plant_rods_extended);
        assert_eq!(object.power_plant_rods_done_frame, 0);
    }
}
