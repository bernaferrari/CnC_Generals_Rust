//! Typed live garrison FIREPOINT / STATION slot assignments.
//!
//! Schema 91 promotes the former opaque GFPT payload. Typed state preserves
//! initialized flags, occupants, cached bone positions, and gun effect clocks;
//! positional bincode framing, byte order, and f32 representations are
//! representation details. Every cached position retains exact IEEE bits.

use crate::game_logic::buildings::{BuildingData, BuildingType};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GarrisonFirepointRecordSnapshot {
    pub object_id: ObjectId,
    pub garrison_points_initialized: bool,
    pub garrison_points_condition: u8,
    pub occupants: Vec<Option<ObjectId>>,
    pub fire_points: Vec<Vec3>,
    pub fire_points_damaged: Vec<Vec3>,
    pub fire_points_really_damaged: Vec<Vec3>,
    pub station_points: Vec<Vec3>,
    pub gun_last_effect_frames: Vec<u32>,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<Vec<GarrisonFirepointRecordSnapshot>>> {
    let payload = capture(game_logic);
    if payload.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub fn validate_typed_payload(rows: &[GarrisonFirepointRecordSnapshot]) -> SaveLoadResult<()> {
    let mut objects = HashSet::new();
    for row in rows {
        if row.object_id.0 == 0 {
            return Err(corrupted("zero object id"));
        }
        if !objects.insert(row.object_id) {
            return Err(corrupted("duplicate object row"));
        }
        let mut occupants = HashSet::new();
        for occupant in row.occupants.iter().flatten() {
            if occupant.0 == 0 {
                return Err(corrupted("zero occupant id"));
            }
            if !occupants.insert(*occupant) {
                return Err(corrupted("duplicate occupant"));
            }
        }
        for points in [
            &row.fire_points,
            &row.fire_points_damaged,
            &row.fire_points_really_damaged,
            &row.station_points,
        ] {
            if points.iter().any(|point| !point.is_finite()) {
                return Err(corrupted("non-finite cached point"));
            }
        }
    }
    Ok(())
}

pub(super) fn apply(
    saved: Option<&[GarrisonFirepointRecordSnapshot]>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(rows) = saved else {
        clear_firepoint_state(game_logic);
        return Ok(());
    };
    validate_typed_payload(rows)?;
    clear_firepoint_state(game_logic);
    apply_payload(game_logic, rows);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<GarrisonFirepointRecordSnapshot> {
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
        let Some(bd) = object.building_data.as_ref() else {
            continue;
        };
        if !has_firepoint_state(bd) {
            continue;
        }
        objects.push(GarrisonFirepointRecordSnapshot {
            object_id: id,
            garrison_points_initialized: bd.garrison_points_initialized,
            garrison_points_condition: bd.garrison_points_condition,
            occupants: bd.garrison_point_occupant.clone(),
            fire_points: bd.garrison_fire_points.clone(),
            fire_points_damaged: bd.garrison_fire_points_damaged.clone(),
            fire_points_really_damaged: bd.garrison_fire_points_really_damaged.clone(),
            station_points: bd.garrison_station_points.clone(),
            gun_last_effect_frames: bd
                .garrison_guns
                .iter()
                .map(|gun| gun.last_effect_frame)
                .collect(),
        });
    }
    objects
}

fn clear_firepoint_state(game_logic: &mut GameLogic) {
    for object in game_logic.objects.registered_values_mut() {
        let Some(bd) = object.building_data.as_mut() else {
            continue;
        };
        bd.garrison_points_initialized = false;
        bd.garrison_points_condition = 0;
        bd.garrison_point_occupant.clear();
        bd.garrison_fire_points.clear();
        bd.garrison_fire_points_damaged.clear();
        bd.garrison_fire_points_really_damaged.clear();
        bd.garrison_station_points.clear();
        for gun in &mut bd.garrison_guns {
            gun.last_effect_frame = 0;
        }
    }
}

fn apply_payload(game_logic: &mut GameLogic, rows: &[GarrisonFirepointRecordSnapshot]) {
    for entry in rows {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        if object.building_data.is_none() {
            object.building_data = Some(Box::new(BuildingData::new(BuildingType::Bunker)));
        }
        let Some(bd) = object.building_data.as_mut() else {
            continue;
        };
        bd.garrison_points_initialized = entry.garrison_points_initialized;
        bd.garrison_points_condition = entry.garrison_points_condition;
        bd.garrison_point_occupant = entry.occupants.clone();
        bd.garrison_fire_points = entry.fire_points.clone();
        bd.garrison_fire_points_damaged = entry.fire_points_damaged.clone();
        bd.garrison_fire_points_really_damaged = entry.fire_points_really_damaged.clone();
        bd.garrison_station_points = entry.station_points.clone();
        if bd.garrison_guns.len() < entry.gun_last_effect_frames.len() {
            bd.garrison_guns
                .resize(entry.gun_last_effect_frames.len(), Default::default());
        }
        for (gun, frame) in bd
            .garrison_guns
            .iter_mut()
            .zip(entry.gun_last_effect_frames.iter())
        {
            gun.last_effect_frame = *frame;
        }
    }
}

fn has_firepoint_state(bd: &BuildingData) -> bool {
    bd.garrison_points_initialized
        || bd.garrison_point_occupant.iter().any(Option::is_some)
        || !bd.garrison_fire_points.is_empty()
        || !bd.garrison_fire_points_damaged.is_empty()
        || !bd.garrison_fire_points_really_damaged.is_empty()
        || !bd.garrison_station_points.is_empty()
        || bd
            .garrison_guns
            .iter()
            .any(|gun| gun.last_effect_frame != 0)
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("garrison-firepoint lifecycle record: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::buildings::GarrisonGunEffect;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_garrison_firepoint_slots() {
        let mut source = GameLogic::new();
        let mut bunker = ThingTemplate::new("TestBunker");
        bunker.add_kind_of(KindOf::Structure);
        source.templates.insert("TestBunker".to_string(), bunker);
        let mut ranger = ThingTemplate::new("TestRanger");
        ranger.add_kind_of(KindOf::Infantry);
        source.templates.insert("TestRanger".to_string(), ranger);
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let bunker_id = source
            .create_object("TestBunker", Team::USA, Vec3::ZERO)
            .expect("bunker");
        let ranger_id = source
            .create_object("TestRanger", Team::USA, Vec3::new(5.0, 0.0, 0.0))
            .expect("ranger");
        {
            let bunker = source.host_object_mut(bunker_id).expect("bunker obj");
            bunker.occupants.push(ranger_id);
            if bunker.building_data.is_none() {
                bunker.building_data = Some(Box::new(BuildingData::new(BuildingType::Bunker)));
            }
            let bd = bunker.building_data.as_mut().expect("building data");
            bd.garrisoned_units = vec![ranger_id];
            bd.garrison_points_initialized = true;
            bd.garrison_points_condition = 0;
            bd.garrison_fire_points = vec![Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 0.0, 4.0)];
            bd.garrison_point_occupant = vec![None, Some(ranger_id)];
            bd.garrison_guns = vec![
                GarrisonGunEffect {
                    last_effect_frame: 0,
                    ..Default::default()
                },
                GarrisonGunEffect {
                    last_effect_frame: 77,
                    ..Default::default()
                },
            ];
        }
        if let Some(ranger) = source.host_object_mut(ranger_id) {
            ranger.contained_by = Some(bunker_id);
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.garrison_firepoint.is_some(),
            "garrison firepoint continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(bunker_id).expect("restored bunker");
        let bd = loaded
            .building_data
            .as_ref()
            .expect("restored building data");
        assert!(bd.garrison_points_initialized);
        assert_eq!(bd.garrison_points_condition, 0);
        assert_eq!(bd.garrison_point_occupant, vec![None, Some(ranger_id)]);
        assert_eq!(
            bd.garrison_fire_points,
            vec![Vec3::new(-20.0, 0.0, 4.0), Vec3::new(20.0, 0.0, 4.0)]
        );
        assert_eq!(
            bd.garrison_guns.get(1).map(|gun| gun.last_effect_frame),
            Some(77)
        );
    }

    #[test]
    fn absent_suffix_clears_stale_firepoint_slots() {
        let mut logic = GameLogic::new();
        let mut bunker = ThingTemplate::new("TestBunker");
        bunker.add_kind_of(KindOf::Structure);
        logic.templates.insert("TestBunker".to_string(), bunker);
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let bunker_id = logic
            .create_object("TestBunker", Team::USA, Vec3::ZERO)
            .expect("bunker");
        {
            let bunker = logic.host_object_mut(bunker_id).expect("bunker");
            if let Some(bd) = bunker.building_data.as_mut() {
                bd.garrison_point_occupant = vec![Some(ObjectId(99))];
            }
        }
        apply(None, &mut logic).expect("apply");
        let bunker = logic.host_object(bunker_id).expect("bunker");
        let slots = bunker
            .building_data
            .as_ref()
            .map(|bd| bd.garrison_point_occupant.clone())
            .unwrap_or_default();
        assert!(
            slots.is_empty(),
            "absent GFPT must fail closed by clearing stale slots"
        );
    }

    fn sample_rows() -> Vec<GarrisonFirepointRecordSnapshot> {
        vec![GarrisonFirepointRecordSnapshot {
            object_id: ObjectId(9),
            garrison_points_initialized: true,
            garrison_points_condition: 2,
            occupants: vec![None, Some(ObjectId(7))],
            fire_points: vec![Vec3::new(1.5, -2.25, 4.0)],
            fire_points_damaged: vec![Vec3::new(5.5, 6.0, 7.0)],
            fire_points_really_damaged: vec![Vec3::new(8.0, 9.0, 10.0)],
            station_points: vec![Vec3::new(11.0, 12.0, 13.0)],
            gun_last_effect_frames: vec![0, 77],
        }]
    }

    #[test]
    fn duplicate_zero_or_nonfinite_gfpt_rows_are_rejected() {
        let mut rows = sample_rows();
        rows.push(rows[0].clone());
        assert!(validate_typed_payload(&rows).is_err());
        let mut rows = sample_rows();
        rows[0].object_id = ObjectId(0);
        assert!(validate_typed_payload(&rows).is_err());
        let mut rows = sample_rows();
        rows[0].fire_points[0].x = f32::NAN;
        assert!(validate_typed_payload(&rows).is_err());
    }

    #[test]
    fn malformed_typed_gfpt_rejects_before_receiver_mutation() {
        let mut rows = sample_rows();
        rows.push(rows[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.garrison_firepoint = Some(
            rows,
        );
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate object row"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
