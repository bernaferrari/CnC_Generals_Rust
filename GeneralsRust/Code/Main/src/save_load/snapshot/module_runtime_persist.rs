//! Persist Countermeasures / CheckpointUpdate / EnemyNearUpdate runtime.
//!
//! Leftover module xfer already matches C++:
//! - `CountermeasuresBehavior::xfer` v2 (`countermeasures_behavior.rs`)
//! - `CheckpointUpdate::xfer` (`checkpoint_update.rs`)
//! - `EnemyNearUpdate::xfer` (`enemy_near_update.rs`)
//!
//! Live snapshot/restore omitted those tables. `ensure()` rebuilt a full flare
//! load on first post-load use; checkpoint/enemy-near reconstruct as Default
//! (`open: false`, `enemy_near: false`) so an open gate snaps shut and a wall
//! drops ENEMYNEAR until the next scan.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload so
//! older decoders ignore the extra bytes. World schema 108 types this record.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_checkpoint_update::HostCheckpointUpdateData;
use crate::game_logic::host_countermeasures::{
    HostCountermeasuresState, PendingCountermeasureFlareSpawn,
};
use crate::game_logic::host_enemy_near::{ENEMY_NEAR_MODEL_CONDITION, HostEnemyNearData};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const MSRT_MAGIC: &[u8; 4] = b"MSRT";
const MSRT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ModuleRuntimePersistPayload {
    countermeasures: Vec<CountermeasuresPersist>,
    checkpoints: Vec<CheckpointPersist>,
    enemy_near: Vec<EnemyNearPersist>,
    pending_flares: Vec<PendingCountermeasureFlareSpawn>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CountermeasuresPersist {
    object_id: u32,
    state: HostCountermeasuresState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CheckpointPersist {
    object_id: u32,
    data: HostCheckpointUpdateData,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EnemyNearPersist {
    object_id: u32,
    data: HostEnemyNearData,
}


/// Schema-108 typed MSRT continuation. Row order is the owner's canonical
/// sorted order; finite f32 values retain exact IEEE bits, including -0.0 and
/// subnormals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ModuleRuntimeRecordSnapshot {
    pub countermeasures: Vec<CountermeasuresSnapshot>,
    pub checkpoints: Vec<CheckpointSnapshot>,
    pub enemy_near: Vec<EnemyNearSnapshot>,
    pub pending_flares: Vec<PendingFlareSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountermeasuresSnapshot {
    pub object_id: ObjectId,
    pub available: u32,
    pub active: u32,
    pub incoming_missiles: u32,
    pub diverted_missiles: u32,
    pub volleys_fired: u32,
    pub reaction_frame: u32,
    pub reaction_armed: bool,
    pub next_volley_frame: u32,
    pub number_of_volleys: u32,
    pub flare_ids: Vec<ObjectId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointSnapshot {
    pub object_id: ObjectId,
    pub enemy_near: bool,
    pub ally_near: bool,
    pub scan_delay: u32,
    pub scan_delay_time: u32,
    pub max_minor_radius_bits: u32,
    pub path_radius_bits: u32,
    pub door_anim: crate::game_logic::host_checkpoint_update::CheckpointDoorAnim,
    pub open: bool,
    pub vision_range_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnemyNearSnapshot {
    pub object_id: ObjectId,
    pub enemy_near: bool,
    pub scan_delay: u32,
    pub scan_delay_time: u32,
    pub model_enemy_near: bool,
    pub vision_range_bits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingFlareSnapshot {
    pub aircraft_id: ObjectId,
    pub frame: u32,
    pub volley_index: u32,
}

fn countermeasures_to_typed(entry: &CountermeasuresPersist) -> CountermeasuresSnapshot {
    let state = &entry.state;
    CountermeasuresSnapshot {
        object_id: ObjectId(entry.object_id),
        available: state.available,
        active: state.active,
        incoming_missiles: state.incoming_missiles,
        diverted_missiles: state.diverted_missiles,
        volleys_fired: state.volleys_fired,
        reaction_frame: state.reaction_frame,
        reaction_armed: state.reaction_armed,
        next_volley_frame: state.next_volley_frame,
        number_of_volleys: state.number_of_volleys,
        flare_ids: state.flare_ids.clone(),
    }
}

fn countermeasures_to_legacy(row: &CountermeasuresSnapshot) -> CountermeasuresPersist {
    CountermeasuresPersist {
        object_id: row.object_id.0,
        state: HostCountermeasuresState {
            available: row.available,
            active: row.active,
            incoming_missiles: row.incoming_missiles,
            diverted_missiles: row.diverted_missiles,
            volleys_fired: row.volleys_fired,
            reaction_frame: row.reaction_frame,
            reaction_armed: row.reaction_armed,
            next_volley_frame: row.next_volley_frame,
            number_of_volleys: row.number_of_volleys,
            flare_ids: row.flare_ids.clone(),
        },
    }
}

fn checkpoint_to_typed(entry: &CheckpointPersist) -> CheckpointSnapshot {
    let data = &entry.data;
    CheckpointSnapshot {
        object_id: ObjectId(entry.object_id),
        enemy_near: data.enemy_near,
        ally_near: data.ally_near,
        scan_delay: data.scan_delay,
        scan_delay_time: data.scan_delay_time,
        max_minor_radius_bits: data.max_minor_radius.to_bits(),
        path_radius_bits: data.path_radius.to_bits(),
        door_anim: data.door_anim,
        open: data.open,
        vision_range_bits: data.vision_range.to_bits(),
    }
}

fn checkpoint_to_legacy(row: &CheckpointSnapshot) -> CheckpointPersist {
    CheckpointPersist {
        object_id: row.object_id.0,
        data: HostCheckpointUpdateData {
            enemy_near: row.enemy_near,
            ally_near: row.ally_near,
            scan_delay: row.scan_delay,
            scan_delay_time: row.scan_delay_time,
            max_minor_radius: f32::from_bits(row.max_minor_radius_bits),
            path_radius: f32::from_bits(row.path_radius_bits),
            door_anim: row.door_anim,
            open: row.open,
            vision_range: f32::from_bits(row.vision_range_bits),
        },
    }
}

fn enemy_near_to_typed(entry: &EnemyNearPersist) -> EnemyNearSnapshot {
    let data = &entry.data;
    EnemyNearSnapshot {
        object_id: ObjectId(entry.object_id),
        enemy_near: data.enemy_near,
        scan_delay: data.scan_delay,
        scan_delay_time: data.scan_delay_time,
        model_enemy_near: data.model_enemy_near,
        vision_range_bits: data.vision_range.to_bits(),
    }
}

fn enemy_near_to_legacy(row: &EnemyNearSnapshot) -> EnemyNearPersist {
    EnemyNearPersist {
        object_id: row.object_id.0,
        data: HostEnemyNearData {
            enemy_near: row.enemy_near,
            scan_delay: row.scan_delay,
            scan_delay_time: row.scan_delay_time,
            model_enemy_near: row.model_enemy_near,
            vision_range: f32::from_bits(row.vision_range_bits),
        },
    }
}

fn flare_to_typed(row: &PendingCountermeasureFlareSpawn) -> PendingFlareSnapshot {
    PendingFlareSnapshot {
        aircraft_id: row.aircraft_id,
        frame: row.frame,
        volley_index: row.volley_index,
    }
}

fn flare_to_legacy(row: &PendingFlareSnapshot) -> PendingCountermeasureFlareSpawn {
    PendingCountermeasureFlareSpawn {
        aircraft_id: row.aircraft_id,
        frame: row.frame,
        volley_index: row.volley_index,
    }
}

fn legacy_to_typed(payload: ModuleRuntimePersistPayload) -> ModuleRuntimeRecordSnapshot {
    ModuleRuntimeRecordSnapshot {
        countermeasures: payload.countermeasures.iter().map(countermeasures_to_typed).collect(),
        checkpoints: payload.checkpoints.iter().map(checkpoint_to_typed).collect(),
        enemy_near: payload.enemy_near.iter().map(enemy_near_to_typed).collect(),
        pending_flares: payload.pending_flares.iter().map(flare_to_typed).collect(),
    }
}

fn typed_to_legacy(payload: &ModuleRuntimeRecordSnapshot) -> ModuleRuntimePersistPayload {
    ModuleRuntimePersistPayload {
        countermeasures: payload.countermeasures.iter().map(countermeasures_to_legacy).collect(),
        checkpoints: payload.checkpoints.iter().map(checkpoint_to_legacy).collect(),
        enemy_near: payload.enemy_near.iter().map(enemy_near_to_legacy).collect(),
        pending_flares: payload.pending_flares.iter().map(flare_to_legacy).collect(),
    }
}

/// Re-encode the exact legacy MSRT bincode payload.
pub(crate) fn encode_typed_payload(
    payload: &ModuleRuntimeRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_rows(payload)?;
    bincode_legacy::serialize(&typed_to_legacy(payload)).map_err(corrupted)
}

/// Decode exact legacy MSRT bytes; trailing bytes cannot belong to this record.
pub(crate) fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<ModuleRuntimeRecordSnapshot> {
    let (legacy, used): (ModuleRuntimePersistPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
    if used != bytes.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let typed = legacy_to_typed(legacy);
    validate_rows(&typed)?;
    Ok(typed)
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &ModuleRuntimeRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != MSRT_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown MSRT suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn validate_rows(payload: &ModuleRuntimeRecordSnapshot) -> SaveLoadResult<()> {
    let mut ids = std::collections::HashSet::new();
    for row in &payload.countermeasures {
        if !ids.insert(row.object_id) {
            return Err(corrupted("duplicate MSRT countermeasures object"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.checkpoints {
        if !ids.insert(row.object_id)
            || !f32::from_bits(row.max_minor_radius_bits).is_finite()
            || !f32::from_bits(row.path_radius_bits).is_finite()
            || !f32::from_bits(row.vision_range_bits).is_finite()
        {
            return Err(corrupted("invalid or duplicate MSRT checkpoint row"));
        }
    }
    let mut ids = std::collections::HashSet::new();
    for row in &payload.enemy_near {
        if !ids.insert(row.object_id) || !f32::from_bits(row.vision_range_bits).is_finite() {
            return Err(corrupted("invalid or duplicate MSRT enemy-near row"));
        }
    }
    let mut flares = std::collections::HashSet::new();
    for row in &payload.pending_flares {
        if !flares.insert((row.aircraft_id, row.frame, row.volley_index)) {
            return Err(corrupted("duplicate MSRT pending flare"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("module-runtime continuation: {error}"))
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.countermeasures.is_empty()
        && payload.checkpoints.is_empty()
        && payload.enemy_near.is_empty()
        && payload.pending_flares.is_empty()
    {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(MSRT_MAGIC);
    append_u32(bytes, MSRT_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(MSRT_MAGIC) else {
        // Fail-closed: a reused GameLogic must not keep pre-load flare states.
        game_logic.countermeasures.clear();
        return Ok(());
    };
    if record.version() != MSRT_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown MSRT suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::ModuleRuntimes(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed module-runtime representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(record.version(), &typed)?;
    // Validation is complete; only now may the receiving registry be cleared.
    game_logic.countermeasures.clear();
    apply_payload(game_logic, typed_to_legacy(&typed));
    Ok(())
}

fn capture(game_logic: &GameLogic) -> ModuleRuntimeRecordSnapshot {
    let mut ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    ids.sort();

    let mut countermeasures = Vec::new();
    let mut cm_ids = game_logic.countermeasures.aircraft_ids();
    cm_ids.sort_by_key(|id| id.0);
    for id in cm_ids {
        if let Some(state) = game_logic.countermeasures.get(id) {
            countermeasures.push(CountermeasuresPersist {
                object_id: id.0,
                state: state.clone(),
            });
        }
    }

    let mut checkpoints = Vec::new();
    let mut enemy_near = Vec::new();
    for id in ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        if let Some(data) = object.checkpoint_update.clone() {
            checkpoints.push(CheckpointPersist {
                object_id: id.0,
                data,
            });
        }
        if let Some(data) = object.enemy_near.clone() {
            enemy_near.push(EnemyNearPersist {
                object_id: id.0,
                data,
            });
        }
    }

    legacy_to_typed(ModuleRuntimePersistPayload {
        countermeasures,
        checkpoints,
        enemy_near,
        pending_flares: game_logic.countermeasures.pending_flare_spawns().to_vec(),
    })
}

fn apply_payload(game_logic: &mut GameLogic, payload: ModuleRuntimePersistPayload) {
    game_logic.countermeasures.clear();
    for entry in payload.countermeasures {
        game_logic
            .countermeasures
            .restore_state(ObjectId(entry.object_id), entry.state);
    }
    game_logic
        .countermeasures
        .restore_pending_flare_spawns(payload.pending_flares);

    for entry in payload.checkpoints {
        if let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) {
            apply_checkpoint_door_bits(object, &entry.data);
            object.checkpoint_update = Some(entry.data);
        }
    }
    for entry in payload.enemy_near {
        if let Some(object) = game_logic.host_object_mut(ObjectId(entry.object_id)) {
            apply_enemy_near_bits(object, &entry.data);
            object.enemy_near = Some(entry.data);
        }
    }
}

fn apply_checkpoint_door_bits(
    object: &mut crate::game_logic::Object,
    data: &HostCheckpointUpdateData,
) {
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    if let Some(bit) = model_condition_bit_name_index("DOOR_1_OPENING") {
        object.model_condition_bits &= !(1u128 << bit);
    }
    if let Some(bit) = model_condition_bit_name_index("DOOR_1_CLOSING") {
        object.model_condition_bits &= !(1u128 << bit);
    }
    if let Some(name) = data.door_anim.model_condition() {
        if let Some(bit) = model_condition_bit_name_index(name) {
            object.model_condition_bits |= 1u128 << bit;
        }
    }
}

fn apply_enemy_near_bits(object: &mut crate::game_logic::Object, data: &HostEnemyNearData) {
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    let Some(bit) = model_condition_bit_name_index(ENEMY_NEAR_MODEL_CONDITION) else {
        return;
    };
    if data.model_enemy_near || data.enemy_near {
        object.model_condition_bits |= 1u128 << bit;
    } else {
        object.model_condition_bits &= !(1u128 << bit);
    }
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_checkpoint_update::CheckpointDoorAnim;
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    use crate::game_logic::{GameLogic, ObjectId, Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(
            LifecycleRecords::parse(&[])
                .unwrap()
                .get(MSRT_MAGIC)
                .is_none()
        );
        let mut logic = GameLogic::new();
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert!(logic.countermeasures.aircraft_ids().is_empty());
    }

    #[test]
    fn snapshot_round_trips_flare_gate_and_wall_latch() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaJetRaptor".to_string(),
            ThingTemplate::new("AmericaJetRaptor"),
        );
        source.templates.insert(
            "AmericaCheckpoint".to_string(),
            ThingTemplate::new("AmericaCheckpoint"),
        );
        source.templates.insert(
            "AmericaWallSegment".to_string(),
            ThingTemplate::new("AmericaWallSegment"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));

        let raptor = source
            .create_object("AmericaJetRaptor", Team::USA, Vec3::new(0.0, 20.0, 0.0))
            .expect("raptor");
        let gate = source
            .create_object("AmericaCheckpoint", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .expect("gate");
        let wall = source
            .create_object("AmericaWallSegment", Team::USA, Vec3::new(80.0, 0.0, 0.0))
            .expect("wall");

        let mut cm = HostCountermeasuresState::full_load();
        cm.available = 12;
        cm.active = 4;
        cm.incoming_missiles = 3;
        cm.diverted_missiles = 2;
        cm.volleys_fired = 2;
        cm.reaction_frame = 44;
        cm.reaction_armed = true;
        cm.next_volley_frame = 74;
        cm.flare_ids = vec![ObjectId(501), ObjectId(502), ObjectId(503), ObjectId(504)];
        source.countermeasures.restore_state(raptor, cm);
        source.countermeasures.restore_pending_flare_spawns(vec![
            PendingCountermeasureFlareSpawn {
                aircraft_id: raptor,
                frame: 40,
                volley_index: 1,
            },
        ]);

        {
            let object = source.host_object_mut(gate).expect("gate");
            let mut data = object
                .checkpoint_update
                .clone()
                .unwrap_or_else(HostCheckpointUpdateData::default);
            data.enemy_near = false;
            data.ally_near = true;
            data.scan_delay = 17;
            data.open = true;
            data.door_anim = CheckpointDoorAnim::Opening;
            data.path_radius = 3.5;
            apply_checkpoint_door_bits(object, &data);
            object.checkpoint_update = Some(data);
        }
        {
            let object = source.host_object_mut(wall).expect("wall");
            let mut data = object
                .enemy_near
                .clone()
                .unwrap_or_else(HostEnemyNearData::default);
            data.enemy_near = true;
            data.model_enemy_near = true;
            data.scan_delay = 11;
            apply_enemy_near_bits(object, &data);
            object.enemy_near = Some(data);
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(MSRT_MAGIC)
                .is_some(),
            "MSRT suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded_cm = restored
            .countermeasures
            .get(raptor)
            .expect("restored flare registry");
        assert_eq!(loaded_cm.available, 12);
        assert_eq!(loaded_cm.active, 4);
        assert_eq!(loaded_cm.incoming_missiles, 3);
        assert_eq!(loaded_cm.diverted_missiles, 2);
        assert_eq!(loaded_cm.volleys_fired, 2);
        assert_eq!(loaded_cm.reaction_frame, 44);
        assert!(loaded_cm.reaction_armed);
        assert_eq!(loaded_cm.next_volley_frame, 74);
        assert_eq!(
            loaded_cm.flare_ids,
            vec![ObjectId(501), ObjectId(502), ObjectId(503), ObjectId(504)]
        );
        let pending = restored.countermeasures.pending_flare_spawns();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].aircraft_id, raptor);
        assert_eq!(pending[0].frame, 40);
        assert_eq!(pending[0].volley_index, 1);
        // Post-load ensure must not rebuild a full 20-flare load.
        assert_eq!(restored.countermeasures.ensure(raptor).available, 12);

        let loaded_gate = restored.host_object(gate).expect("restored gate");
        let cp = loaded_gate
            .checkpoint_update
            .as_ref()
            .expect("checkpoint latch");
        assert!(!cp.enemy_near);
        assert!(cp.ally_near);
        assert_eq!(cp.scan_delay, 17);
        assert!(cp.open, "open gate must not snap shut after load");
        assert_eq!(cp.door_anim, CheckpointDoorAnim::Opening);
        assert!((cp.path_radius - 3.5).abs() < f32::EPSILON);
        if let Some(bit) = model_condition_bit_name_index("DOOR_1_OPENING") {
            assert_ne!(
                loaded_gate.model_condition_bits & (1u128 << bit),
                0,
                "open gate must keep DOOR_1_OPENING"
            );
        }

        let loaded_wall = restored.host_object(wall).expect("restored wall");
        let en = loaded_wall.enemy_near.as_ref().expect("enemy-near latch");
        assert!(en.enemy_near);
        assert!(en.model_enemy_near);
        assert_eq!(en.scan_delay, 11);
        if let Some(bit) = model_condition_bit_name_index(ENEMY_NEAR_MODEL_CONDITION) {
            assert_ne!(
                loaded_wall.model_condition_bits & (1u128 << bit),
                0,
                "wall must keep ENEMYNEAR pose after load"
            );
        }
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;
    use crate::game_logic::host_checkpoint_update::CheckpointDoorAnim;

    fn sample() -> ModuleRuntimeRecordSnapshot {
        ModuleRuntimeRecordSnapshot {
            checkpoints: vec![CheckpointSnapshot {
                object_id: ObjectId(7),
                enemy_near: false,
                ally_near: true,
                scan_delay: 17,
                scan_delay_time: 30,
                max_minor_radius_bits: (-0.0f32).to_bits(),
                path_radius_bits: 1.0e-42f32.to_bits(),
                door_anim: CheckpointDoorAnim::Opening,
                open: true,
                vision_range_bits: f32::MIN_POSITIVE.to_bits(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn typed_payload_reencodes_exactly_and_rejects_bad_shapes() {
        let sample = sample();
        let encoded = encode_typed_payload(&sample).unwrap();
        assert_eq!(decode_legacy_payload(&encoded).unwrap(), sample);
        assert_eq!(encode_typed_payload(&decode_legacy_payload(&encoded).unwrap()).unwrap(), encoded);

        let mut trailing = encoded.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());

        let mut duplicate = sample.clone();
        duplicate.checkpoints.push(duplicate.checkpoints[0].clone());
        assert!(validate_typed_payload(MSRT_VERSION, &duplicate).is_err());
        assert!(validate_typed_payload(MSRT_VERSION + 1, &sample).is_err());

        let mut nan = sample;
        nan.checkpoints[0].path_radius_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(MSRT_VERSION, &nan).is_err());
    }


    #[test]
    fn malformed_legacy_payload_rejects_before_receiver_mutation() {
        let mut receiving = GameLogic::new();
        let owner = ObjectId(7);
        let mut state = HostCountermeasuresState::full_load();
        state.available = 12;
        receiving.countermeasures.restore_state(owner, state);
        let before = receiving.countermeasures.get(owner).unwrap().clone();

        let mut legacy = typed_to_legacy(&sample());
        legacy.checkpoints[0].data.path_radius = f32::NAN;
        let encoded = bincode_legacy::serialize(&legacy).unwrap();
        let mut framed = MSRT_MAGIC.to_vec();
        append_u32(&mut framed, MSRT_VERSION);
        append_u32(&mut framed, encoded.len() as u32);
        framed.extend_from_slice(&encoded);

        let records = LifecycleRecords::parse(&framed).unwrap();
        assert!(apply(&records, &mut receiving).is_err());
        assert_eq!(receiving.countermeasures.get(owner).unwrap().available, before.available);
        assert_eq!(receiving.countermeasures.get(owner).unwrap().active, before.active);
    }
}
