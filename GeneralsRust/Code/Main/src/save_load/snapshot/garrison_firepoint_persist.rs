//! Typed live garrison FIREPOINT / STATION slot assignments.
//!
//! Schema 91 promotes the former opaque GFPT payload. Typed state preserves
//! initialized flags, occupants, cached bone positions, and gun effect clocks;
//! positional bincode framing, byte order, and f32 representations are
//! representation details. Every cached position retains exact IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::buildings::{BuildingData, BuildingType};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const GFPT_MAGIC: &[u8; 4] = b"GFPT";
const GFPT_VERSION: u32 = 1;

/// Schema-91 typed garrison firepoint rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GarrisonFirepointRecordSnapshot {
    pub object_id: ObjectId,
    pub garrison_points_initialized: bool,
    pub garrison_points_condition: u8,
    pub occupants: Vec<Option<ObjectId>>,
    /// Exact IEEE-754 bits for cached FIREPOINT bone positions.
    pub fire_points_bits: Vec<[u32; 3]>,
    pub fire_points_damaged_bits: Vec<[u32; 3]>,
    pub fire_points_really_damaged_bits: Vec<[u32; 3]>,
    pub station_points_bits: Vec<[u32; 3]>,
    pub gun_last_effect_frames: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct GarrisonFirepointPersistPayload {
    objects: Vec<GarrisonFirepointPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GarrisonFirepointPersist {
    object_id: u32,
    garrison_points_initialized: bool,
    garrison_points_condition: u8,
    occupants: Vec<Option<u32>>,
    fire_points: Vec<[f32; 3]>,
    fire_points_damaged: Vec<[f32; 3]>,
    fire_points_really_damaged: Vec<[f32; 3]>,
    station_points: Vec<[f32; 3]>,
    gun_last_effect_frames: Vec<u32>,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(GFPT_MAGIC);
    append_u32(bytes, GFPT_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub fn encode_typed_payload(rows: &[GarrisonFirepointRecordSnapshot]) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(rows)?;
    bincode_legacy::serialize(&typed_to_legacy(rows))
        .map_err(|error| corrupted(format!("serialize typed payload: {error}")))
}

pub fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<Vec<GarrisonFirepointRecordSnapshot>> {
    let (legacy, consumed): (GarrisonFirepointPersistPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy())
            .map_err(|error| corrupted(format!("decode legacy payload: {error}")))?;
    if consumed != bytes.len() {
        return Err(corrupted("trailing bytes"));
    }
    let rows = legacy_to_typed(legacy);
    validate_typed_payload(&rows)?;
    Ok(rows)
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
            &row.fire_points_bits,
            &row.fire_points_damaged_bits,
            &row.fire_points_really_damaged_bits,
            &row.station_points_bits,
        ] {
            for point in points {
                if point.iter().any(|bits| !f32::from_bits(*bits).is_finite()) {
                    return Err(corrupted("non-finite cached point"));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(GFPT_MAGIC) else {
        clear_firepoint_state(game_logic);
        return Ok(());
    };
    if record.version() != GFPT_VERSION {
        return Err(corrupted(format!("unsupported version {}", record.version())));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::GarrisonFirepoints(typed)) => typed.clone(),
        Some(_) => return Err(corrupted("invalid typed garrison-firepoint representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    let encoded = encode_typed_payload(&typed)?;
    let (payload, consumed): (GarrisonFirepointPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(|error| corrupted(format!("decode live payload: {error}")))?;
    if consumed != encoded.len() {
        return Err(corrupted("trailing live payload bytes"));
    }
    clear_firepoint_state(game_logic);
    apply_payload(game_logic, payload);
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
            fire_points_bits: vec3s_to_bits(&bd.garrison_fire_points),
            fire_points_damaged_bits: vec3s_to_bits(&bd.garrison_fire_points_damaged),
            fire_points_really_damaged_bits: vec3s_to_bits(&bd.garrison_fire_points_really_damaged),
            station_points_bits: vec3s_to_bits(&bd.garrison_station_points),
            gun_last_effect_frames: bd
                .garrison_guns
                .iter()
                .map(|gun| gun.last_effect_frame)
                .collect(),
        });
    }
    objects
}

fn legacy_to_typed(payload: GarrisonFirepointPersistPayload) -> Vec<GarrisonFirepointRecordSnapshot> {
    payload
        .objects
        .into_iter()
        .map(|row| GarrisonFirepointRecordSnapshot {
            object_id: ObjectId(row.object_id),
            garrison_points_initialized: row.garrison_points_initialized,
            garrison_points_condition: row.garrison_points_condition,
            occupants: row
                .occupants
                .into_iter()
                .map(|slot| slot.map(ObjectId))
                .collect(),
            fire_points_bits: arr_to_bits(&row.fire_points),
            fire_points_damaged_bits: arr_to_bits(&row.fire_points_damaged),
            fire_points_really_damaged_bits: arr_to_bits(&row.fire_points_really_damaged),
            station_points_bits: arr_to_bits(&row.station_points),
            gun_last_effect_frames: row.gun_last_effect_frames,
        })
        .collect()
}

fn typed_to_legacy(rows: &[GarrisonFirepointRecordSnapshot]) -> GarrisonFirepointPersistPayload {
    GarrisonFirepointPersistPayload {
        objects: rows
            .iter()
            .map(|row| GarrisonFirepointPersist {
                object_id: row.object_id.0,
                garrison_points_initialized: row.garrison_points_initialized,
                garrison_points_condition: row.garrison_points_condition,
                occupants: row
                    .occupants
                    .iter()
                    .map(|slot| slot.map(|id| id.0))
                    .collect(),
                fire_points: bits_to_arr(&row.fire_points_bits),
                fire_points_damaged: bits_to_arr(&row.fire_points_damaged_bits),
                fire_points_really_damaged: bits_to_arr(&row.fire_points_really_damaged_bits),
                station_points: bits_to_arr(&row.station_points_bits),
                gun_last_effect_frames: row.gun_last_effect_frames.clone(),
            })
            .collect(),
    }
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

fn apply_payload(game_logic: &mut GameLogic, payload: GarrisonFirepointPersistPayload) {
    for entry in payload.objects {
        let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) else {
            continue;
        };
        if object.building_data.is_none() {
            object.building_data = Some(BuildingData::new(BuildingType::Bunker));
        }
        let Some(bd) = object.building_data.as_mut() else {
            continue;
        };
        bd.garrison_points_initialized = entry.garrison_points_initialized;
        bd.garrison_points_condition = entry.garrison_points_condition;
        bd.garrison_point_occupant = entry
            .occupants
            .into_iter()
            .map(|slot| slot.map(ObjectId))
            .collect();
        bd.garrison_fire_points = arr_to_vec3s(&entry.fire_points);
        bd.garrison_fire_points_damaged = arr_to_vec3s(&entry.fire_points_damaged);
        bd.garrison_fire_points_really_damaged = arr_to_vec3s(&entry.fire_points_really_damaged);
        bd.garrison_station_points = arr_to_vec3s(&entry.station_points);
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

fn vec3s_to_bits(points: &[Vec3]) -> Vec<[u32; 3]> {
    points
        .iter()
        .map(|p| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()])
        .collect()
}

fn arr_to_bits(points: &[[f32; 3]]) -> Vec<[u32; 3]> {
    points
        .iter()
        .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
        .collect()
}

fn bits_to_arr(points: &[[u32; 3]]) -> Vec<[f32; 3]> {
    points
        .iter()
        .map(|p| [f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2])])
        .collect()
}

fn arr_to_vec3s(points: &[[f32; 3]]) -> Vec<Vec3> {
    points.iter().map(|p| Vec3::new(p[0], p[1], p[2])).collect()
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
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
                bunker.building_data = Some(BuildingData::new(BuildingType::Bunker));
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
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(GFPT_MAGIC)
                .is_some(),
            "GFPT suffix must be appended to lifecycle tail"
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
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        let bunker = logic.host_object(bunker_id).expect("bunker");
        let slots = bunker
            .building_data
            .as_ref()
            .map(|bd| bd.garrison_point_occupant.clone())
            .unwrap_or_default();
        assert!(slots.is_empty(), "absent GFPT must fail closed by clearing stale slots");
    }

    fn sample_rows() -> Vec<GarrisonFirepointRecordSnapshot> {
        vec![GarrisonFirepointRecordSnapshot {
            object_id: ObjectId(9),
            garrison_points_initialized: true,
            garrison_points_condition: 2,
            occupants: vec![None, Some(ObjectId(7))],
            fire_points_bits: vec![[
                1.5f32.to_bits(),
                (-2.25f32).to_bits(),
                4.0f32.to_bits(),
            ]],
            fire_points_damaged_bits: vec![[
                5.5f32.to_bits(),
                6.0f32.to_bits(),
                7.0f32.to_bits(),
            ]],
            fire_points_really_damaged_bits: vec![[
                8.0f32.to_bits(),
                9.0f32.to_bits(),
                10.0f32.to_bits(),
            ]],
            station_points_bits: vec![[
                11.0f32.to_bits(),
                12.0f32.to_bits(),
                13.0f32.to_bits(),
            ]],
            gun_last_effect_frames: vec![0, 77],
        }]
    }

    #[test]
    fn typed_gfpt_payload_round_trips_exact_legacy_bits() {
        let rows = sample_rows();
        let bytes = encode_typed_payload(&rows).unwrap();
        for value in [1.5f32, -2.25f32, 13.0f32] {
            assert!(bytes
                .windows(4)
                .any(|window| window == value.to_bits().to_le_bytes()));
        }
        let decoded = decode_legacy_payload(&bytes).unwrap();
        assert_eq!(decoded, rows);
        assert_eq!(encode_typed_payload(&decoded).unwrap(), bytes);
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::garrison_firepoints(
            GFPT_VERSION,
            rows,
        );
        let mut legacy_body = GFPT_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&bytes);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_gfpt_payload_rejects_trailing_bytes() {
        let mut bytes = encode_typed_payload(&sample_rows()).unwrap();
        bytes.push(0);
        assert!(decode_legacy_payload(&bytes).is_err());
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
        rows[0].fire_points_bits[0][0] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&rows).is_err());
    }

    #[test]
    fn malformed_typed_gfpt_rejects_before_receiver_mutation() {
        let mut rows = sample_rows();
        rows.push(rows[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.garrison_firepoint = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::garrison_firepoints(
                GFPT_VERSION,
                rows,
            ),
        );
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("duplicate object row"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

    #[test]
    fn gfpt_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot.lifecycle_records.combat_projectile.as_mut().unwrap().payload =
            LifecycleRecordPayload::GarrisonFirepoints(sample_rows());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag GFPT payload must be rejected"),
        };
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }


}
