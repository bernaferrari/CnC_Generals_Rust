//! Persist live `HostBoobyTrapRegistry` and `OBJECT_STATUS_BOOBY_TRAPPED`.
//!
//! C++ `StickyBombUpdate::xfer` (`StickyBombUpdate.cpp:280-299`) writes
//! `m_targetID` / `m_dieFrame` / `m_nextPingFrame`. Leftover
//! `StickyBombUpdate` already matches that table, and leftover `Object::xfer`
//! already writes `BOOBY_TRAPPED` in the named status mask. Live host plants
//! live in `HostBoobyTrapRegistry` plus `Object.status.booby_trapped`.
//! Schema 104 stores that continuation as typed rows with exact IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_booby_trap::HostBoobyTrapRegistry;
use crate::game_logic::{GameLogic, ObjectId, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const BTRY_MAGIC: &[u8; 4] = b"BTRY";
const BTRY_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BoobyTrapPersistPayload {
    registry: HostBoobyTrapRegistry,
    objects_spawned: u32,
    /// Object ids that carried `OBJECT_STATUS_BOOBY_TRAPPED`.
    trapped_ids: Vec<u32>,
}

/// Schema-104 typed BTRY continuation. Hash-map iteration order in the legacy
/// serde representation was never semantic; typed rows are canonicalized by
/// object id. Finite f32 values retain exact IEEE bits, including -0.0 and
/// subnormals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoobyTrapRecordSnapshot {
    pub plants: Vec<BoobyTrapPlantSnapshot>,
    pub last_plant_frames: Vec<BoobyTrapPlanterFrameSnapshot>,
    pub plants_total: u32,
    pub detonations_total: u32,
    pub units_hit_total: u32,
    pub capture_triggers: u32,
    pub death_triggers: u32,
    pub upgrades_applied: u32,
    pub objects_spawned: u32,
    pub trapped_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoobyTrapPlantSnapshot {
    pub structure_id: ObjectId,
    pub planter_id: ObjectId,
    pub planter_team: Team,
    pub plant_frame: u32,
    pub geometry_radius_bits: u32,
    pub charge_object_id: Option<ObjectId>,
    pub plant_x_bits: u32,
    pub plant_z_bits: u32,
    pub next_ping_frame: Option<u32>,
}

impl BoobyTrapPlantSnapshot {
    fn geometry_radius(&self) -> f32 {
        f32::from_bits(self.geometry_radius_bits)
    }
    fn plant_x(&self) -> f32 {
        f32::from_bits(self.plant_x_bits)
    }
    fn plant_z(&self) -> f32 {
        f32::from_bits(self.plant_z_bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoobyTrapPlanterFrameSnapshot {
    pub planter_id: ObjectId,
    pub plant_frame: u32,
}

// Mirror of the legacy serde field order. HashMap and Vec<Pair> share the
// same bincode length-plus-pairs shape, while this mirror lets validation
// reject duplicate keys that HashMap decode would silently overwrite.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoobyTrapLegacyPayload {
    registry: BoobyTrapLegacyRegistry,
    objects_spawned: u32,
    trapped_ids: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoobyTrapLegacyRegistry {
    plants: Vec<(u32, BoobyTrapLegacyPlant)>,
    last_plant_frame: Vec<(u32, u32)>,
    plants_total: u32,
    detonations_total: u32,
    units_hit_total: u32,
    capture_triggers: u32,
    death_triggers: u32,
    upgrades_applied: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BoobyTrapLegacyPlant {
    structure_id: ObjectId,
    planter_id: ObjectId,
    planter_team: Team,
    plant_frame: u32,
    geometry_radius: f32,
    charge_object_id: Option<ObjectId>,
    plant_x: f32,
    plant_z: f32,
    next_ping_frame: Option<u32>,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let Some(payload) = capture(game_logic) else {
        return Ok(None);
    };
    if payload.plants.is_empty()
        && payload.last_plant_frames.is_empty()
        && payload.plants_total == 0
        && payload.detonations_total == 0
        && payload.units_hit_total == 0
        && payload.capture_triggers == 0
        && payload.death_triggers == 0
        && payload.upgrades_applied == 0
        && payload.objects_spawned == 0
        && payload.trapped_ids.is_empty()
    {
        return Ok(None);
    }
    validate_typed_payload(BTRY_VERSION, &payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::booby_traps(
        BTRY_VERSION,
        payload,
    )))
}

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.plants.is_empty()
        && payload.last_plant_frames.is_empty()
        && payload.plants_total == 0
        && payload.detonations_total == 0
        && payload.units_hit_total == 0
        && payload.capture_triggers == 0
        && payload.death_triggers == 0
        && payload.upgrades_applied == 0
        && payload.objects_spawned == 0
        && payload.trapped_ids.is_empty()
    {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(BTRY_MAGIC);
    append_u32(bytes, BTRY_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(BTRY_MAGIC) else {
        clear_absent(game_logic);
        return Ok(());
    };
    let version = record.version();
    if version != 1 && version != BTRY_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown BTRY suffix version {version}"
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::BoobyTraps(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed booby-trap representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(version, &typed)?;
    // Re-encode through the exact legacy shape so the registry owner's private
    // serde fields are reconstructed without exposing them.
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (BoobyTrapPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    apply_payload(game_logic, payload, version == 1);
    Ok(())
}

fn clear_absent(game_logic: &mut GameLogic) {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    for id in object_ids {
        if let Some(object) = game_logic.host_object_mut(id) {
            object.set_status_booby_trapped(false);
        }
    }
    game_logic.restore_booby_traps(HostBoobyTrapRegistry::new(), 0);
}

fn capture(game_logic: &GameLogic) -> Option<BoobyTrapRecordSnapshot> {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut trapped_ids = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        if object.status.booby_trapped {
            trapped_ids.push(id.0);
        }
    }
    let legacy = BoobyTrapPersistPayload {
        registry: game_logic.booby_trap_residual().clone(),
        objects_spawned: game_logic.booby_trap_objects_spawned(),
        trapped_ids,
    };
    let encoded = bincode_legacy::serialize(&legacy).ok()?;
    decode_legacy_payload(&encoded).ok()
}

fn typed_to_legacy(payload: &BoobyTrapRecordSnapshot) -> BoobyTrapLegacyPayload {
    let mut plants = payload
        .plants
        .iter()
        .map(|plant| {
            (
                plant.structure_id.0,
                BoobyTrapLegacyPlant {
                    structure_id: plant.structure_id,
                    planter_id: plant.planter_id,
                    planter_team: plant.planter_team,
                    plant_frame: plant.plant_frame,
                    geometry_radius: plant.geometry_radius(),
                    charge_object_id: plant.charge_object_id,
                    plant_x: plant.plant_x(),
                    plant_z: plant.plant_z(),
                    next_ping_frame: plant.next_ping_frame,
                },
            )
        })
        .collect::<Vec<_>>();
    plants.sort_by_key(|(structure_id, _)| *structure_id);
    let mut last_plant_frame = payload
        .last_plant_frames
        .iter()
        .map(|row| (row.planter_id.0, row.plant_frame))
        .collect::<Vec<_>>();
    last_plant_frame.sort_by_key(|(planter_id, _)| *planter_id);
    BoobyTrapLegacyPayload {
        registry: BoobyTrapLegacyRegistry {
            plants,
            last_plant_frame,
            plants_total: payload.plants_total,
            detonations_total: payload.detonations_total,
            units_hit_total: payload.units_hit_total,
            capture_triggers: payload.capture_triggers,
            death_triggers: payload.death_triggers,
            upgrades_applied: payload.upgrades_applied,
        },
        objects_spawned: payload.objects_spawned,
        trapped_ids: payload.trapped_ids.clone(),
    }
}

fn legacy_to_typed(payload: BoobyTrapLegacyPayload) -> BoobyTrapRecordSnapshot {
    let mut plants = payload
        .registry
        .plants
        .into_iter()
        .map(|(_, plant)| BoobyTrapPlantSnapshot {
            structure_id: plant.structure_id,
            planter_id: plant.planter_id,
            planter_team: plant.planter_team,
            plant_frame: plant.plant_frame,
            geometry_radius_bits: plant.geometry_radius.to_bits(),
            charge_object_id: plant.charge_object_id,
            plant_x_bits: plant.plant_x.to_bits(),
            plant_z_bits: plant.plant_z.to_bits(),
            next_ping_frame: plant.next_ping_frame,
        })
        .collect::<Vec<_>>();
    plants.sort_by_key(|plant| plant.structure_id);
    let mut last_plant_frames = payload
        .registry
        .last_plant_frame
        .into_iter()
        .map(|(planter_id, plant_frame)| BoobyTrapPlanterFrameSnapshot {
            planter_id: ObjectId(planter_id),
            plant_frame,
        })
        .collect::<Vec<_>>();
    last_plant_frames.sort_by_key(|row| row.planter_id);
    BoobyTrapRecordSnapshot {
        plants,
        last_plant_frames,
        plants_total: payload.registry.plants_total,
        detonations_total: payload.registry.detonations_total,
        units_hit_total: payload.registry.units_hit_total,
        capture_triggers: payload.registry.capture_triggers,
        death_triggers: payload.registry.death_triggers,
        upgrades_applied: payload.registry.upgrades_applied,
        objects_spawned: payload.objects_spawned,
        trapped_ids: payload.trapped_ids,
    }
}

/// Re-encode the exact legacy BTRY bincode payload, canonicalizing only the
/// nonsemantic HashMap iteration order.
pub(crate) fn encode_typed_payload(
    payload: &BoobyTrapRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_rows(payload)?;
    bincode_legacy::serialize(&typed_to_legacy(payload)).map_err(corrupted)
}

/// Decode exact legacy BTRY bytes; trailing bytes cannot belong to this record.
pub(crate) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<BoobyTrapRecordSnapshot> {
    let (decoded, used): (BoobyTrapLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let typed = legacy_to_typed(decoded);
    validate_rows(&typed)?;
    Ok(typed)
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &BoobyTrapRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != 1 && version != BTRY_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown BTRY suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn validate_rows(payload: &BoobyTrapRecordSnapshot) -> SaveLoadResult<()> {
    let mut plants = HashSet::with_capacity(payload.plants.len());
    for plant in &payload.plants {
        if plant.structure_id.0 == 0
            || plant.planter_id.0 == 0
            || !plants.insert(plant.structure_id)
        {
            return Err(corrupted("invalid or duplicate booby-trap plant"));
        }
        if !plant.geometry_radius().is_finite()
            || plant.geometry_radius() < 0.0
            || !plant.plant_x().is_finite()
            || !plant.plant_z().is_finite()
        {
            return Err(corrupted("invalid booby-trap plant geometry"));
        }
    }
    let mut planters = HashSet::with_capacity(payload.last_plant_frames.len());
    for row in &payload.last_plant_frames {
        if row.planter_id.0 == 0 || !planters.insert(row.planter_id) {
            return Err(corrupted("invalid or duplicate booby-trap planter"));
        }
    }
    let mut trapped = HashSet::with_capacity(payload.trapped_ids.len());
    for id in &payload.trapped_ids {
        if *id == 0 || !trapped.insert(*id) {
            return Err(corrupted("invalid or duplicate booby-trapped object"));
        }
    }
    Ok(())
}

fn apply_payload(
    game_logic: &mut GameLogic,
    payload: BoobyTrapPersistPayload,
    legacy_v1_status_union: bool,
) {
    // V1 predates canonical status serialization and repaired BOOBY_TRAPPED
    // from registry rows. Preserve that historical load behavior. V2 carries
    // an exact status list, independent from registry plant metadata.
    let mut trapped_ids = payload.trapped_ids;
    if legacy_v1_status_union {
        trapped_ids.extend(payload.registry.plants().map(|plant| plant.structure_id.0));
    } else {
        let mut object_ids: Vec<ObjectId> = game_logic
            .host_objects()
            .registered_keys()
            .copied()
            .collect();
        object_ids.sort();
        for id in object_ids {
            if let Some(object) = game_logic.host_object_mut(id) {
                object.set_status_booby_trapped(false);
            }
        }
    }
    game_logic.restore_booby_traps(payload.registry, payload.objects_spawned);
    for id in trapped_ids {
        let Some(object) = game_logic.host_object_mut(ObjectId(id)) else {
            continue;
        };
        object.set_status_booby_trapped(true);
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("booby-trap continuation: {error}"))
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
        assert!(
            LifecycleRecords::parse(&[])
                .unwrap()
                .get(BTRY_MAGIC)
                .is_none()
        );
    }

    #[test]
    fn snapshot_round_trips_booby_registry_and_status() {
        let mut source = GameLogic::new();
        source
            .templates
            .insert("GLABarracks".to_string(), ThingTemplate::new("GLABarracks"));
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let structure_id = source
            .create_object("GLABarracks", Team::GLA, Vec3::new(40.0, 0.0, 12.0))
            .expect("barracks");
        let mut registry = HostBoobyTrapRegistry::new();
        registry.install(
            structure_id,
            ObjectId(7),
            Team::GLA,
            30,
            8.0,
            Some(ObjectId(99)),
        );
        source.restore_booby_traps(registry, 1);
        source
            .host_object_mut(structure_id)
            .expect("structure")
            .apply_status_bits_upgrade_masks(&["BOOBY_TRAPPED"], &[]);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(BTRY_MAGIC)
                .is_some(),
            "BTRY suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert!(
            restored
                .booby_trap_residual()
                .is_booby_trapped(structure_id),
            "planted booby registry must survive load"
        );
        let plant = restored
            .booby_trap_residual()
            .plant(structure_id)
            .expect("plant");
        assert_eq!(plant.planter_id, ObjectId(7));
        assert_eq!(plant.planter_team, Team::GLA);
        assert_eq!(plant.charge_object_id, Some(ObjectId(99)));
        assert_eq!(restored.booby_trap_objects_spawned(), 1);
        let loaded = restored
            .host_object(structure_id)
            .expect("restored barracks");
        assert!(
            loaded.status.booby_trapped,
            "OBJECT_STATUS_BOOBY_TRAPPED must survive load"
        );
        assert!(loaded.has_object_status_bit("BOOBY_TRAPPED"));
        assert_eq!(
            loaded.object_status_bits
                & crate::game_logic::host_status_bits_upgrade::object_status_mask_from_names(&[
                    "BOOBY_TRAPPED",
                ]),
            0,
            "restored live object stores no duplicate mask bit"
        );
    }

    #[test]
    fn same_id_worlds_keep_status_mask_updates_local() {
        let mut first = GameLogic::new();
        let mut second = GameLogic::new();
        for world in [&mut first, &mut second] {
            world
                .templates
                .insert("GLABarracks".to_string(), ThingTemplate::new("GLABarracks"));
            world.add_player(Player::new(0, Team::GLA, "GLA", true));
        }
        let first_id = first
            .create_object("GLABarracks", Team::GLA, Vec3::ZERO)
            .expect("first barracks");
        let second_id = second
            .create_object("GLABarracks", Team::GLA, Vec3::ZERO)
            .expect("second barracks");
        assert_eq!(first_id, second_id, "worlds use the same numeric ObjectId");

        first
            .host_object_mut(first_id)
            .expect("first object")
            .apply_status_bits_upgrade_masks(&["BOOBY_TRAPPED"], &[]);
        assert!(
            first
                .host_object(first_id)
                .expect("first object")
                .has_object_status_bit("BOOBY_TRAPPED")
        );
        assert!(
            !second
                .host_object(second_id)
                .expect("second object")
                .has_object_status_bit("BOOBY_TRAPPED")
        );
        second
            .host_object_mut(second_id)
            .expect("second object")
            .apply_status_bits_upgrade_masks(&["BOOBY_TRAPPED"], &[]);
        second
            .host_object_mut(second_id)
            .expect("second object")
            .apply_status_bits_upgrade_masks(&[], &["BOOBY_TRAPPED"]);
        assert!(
            first
                .host_object(first_id)
                .expect("first object")
                .status
                .booby_trapped
        );
        assert!(
            !second
                .host_object(second_id)
                .expect("second object")
                .status
                .booby_trapped
        );
    }

    #[test]
    fn registry_only_plant_save_does_not_repair_missing_object_status_on_restore() {
        let mut receiving = GameLogic::new();
        receiving
            .templates
            .insert("GLABarracks".to_string(), ThingTemplate::new("GLABarracks"));
        receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
        let structure = receiving
            .create_object("GLABarracks", Team::GLA, Vec3::ZERO)
            .expect("barracks");
        assert!(
            !receiving
                .host_object(structure)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED")
        );

        let mut registry = HostBoobyTrapRegistry::new();
        registry.install(
            structure,
            ObjectId(7),
            Team::GLA,
            30,
            8.0,
            Some(ObjectId(99)),
        );
        receiving.restore_booby_traps(registry, 1);
        let mut suffix = Vec::new();
        append_to_lifecycle_tail(&mut suffix, &receiving);
        // Start from a fresh registry while retaining the target object; this
        // executes the actual BTRY serialization and restore route.
        receiving.restore_booby_traps(HostBoobyTrapRegistry::new(), 0);
        apply(&LifecycleRecords::parse(&suffix).unwrap(), &mut receiving).expect("BTRY restore");

        assert!(receiving.booby_trap_residual().is_booby_trapped(structure));
        assert!(
            !receiving
                .host_object(structure)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED"),
            "BTRY metadata must not synthesize the C++ status gate"
        );
    }

    #[test]
    fn v2_restore_clears_receiving_only_status_bits() {
        let mut source = GameLogic::new();
        source
            .templates
            .insert("GLABarracks".to_string(), ThingTemplate::new("GLABarracks"));
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let source_id = source
            .create_object("GLABarracks", Team::GLA, Vec3::ZERO)
            .expect("source barracks");
        let mut registry = HostBoobyTrapRegistry::new();
        registry.install(source_id, ObjectId(7), Team::GLA, 30, 8.0, None);
        source.restore_booby_traps(registry, 1);
        let mut bytes = Vec::new();
        append_to_lifecycle_tail(&mut bytes, &source);
        assert!(!bytes.is_empty(), "v2 payload should encode registry metadata");

        let mut receiving = GameLogic::new();
        receiving
            .templates
            .insert("GLABarracks".to_string(), ThingTemplate::new("GLABarracks"));
        receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
        let receiving_id = receiving
            .create_object("GLABarracks", Team::GLA, Vec3::ZERO)
            .expect("receiving barracks");
        assert_eq!(source_id, receiving_id);
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .apply_status_bits_upgrade_masks(&["BOOBY_TRAPPED"], &[]);

        apply(&LifecycleRecords::parse(&bytes).unwrap(), &mut receiving).expect("v2 restore");
        assert!(
            !receiving
                .host_object(receiving_id)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED"),
            "v2 exact status list clears receiving-only status"
        );
    }

    #[test]
    fn legacy_v1_registry_status_union_remains_compatible() {
        let mut game = GameLogic::new();
        game.templates
            .insert("GLABarracks".to_string(), ThingTemplate::new("GLABarracks"));
        game.add_player(Player::new(0, Team::GLA, "GLA", true));
        let structure = game
            .create_object("GLABarracks", Team::GLA, Vec3::ZERO)
            .expect("barracks");
        let mut registry = HostBoobyTrapRegistry::new();
        registry.install(
            structure,
            ObjectId(7),
            Team::GLA,
            30,
            8.0,
            Some(ObjectId(99)),
        );
        let payload = BoobyTrapPersistPayload {
            registry,
            objects_spawned: 1,
            trapped_ids: Vec::new(),
        };
        let encoded = bincode_legacy::serialize(&payload).expect("legacy BTRY payload");
        let mut suffix = Vec::new();
        suffix.extend_from_slice(BTRY_MAGIC);
        append_u32(&mut suffix, 1);
        append_u32(&mut suffix, encoded.len() as u32);
        suffix.extend_from_slice(&encoded);

        apply(&LifecycleRecords::parse(&suffix).unwrap(), &mut game).expect("legacy v1 restore");
        assert!(game
            .host_object(structure)
            .unwrap()
            .has_object_status_bit("BOOBY_TRAPPED"));
    }
}

#[cfg(test)]
mod typed_contract_tests {
    use super::*;

    fn payload() -> BoobyTrapRecordSnapshot {
        BoobyTrapRecordSnapshot {
            plants: vec![BoobyTrapPlantSnapshot {
                structure_id: ObjectId(7),
                planter_id: ObjectId(8),
                planter_team: Team::GLA,
                plant_frame: 30,
                geometry_radius_bits: 1.0e-42f32.to_bits(),
                charge_object_id: Some(ObjectId(9)),
                plant_x_bits: (-0.0f32).to_bits(),
                plant_z_bits: 12.0f32.to_bits(),
                next_ping_frame: Some(40),
            }],
            last_plant_frames: vec![BoobyTrapPlanterFrameSnapshot { planter_id: ObjectId(8), plant_frame: 30 }],
            plants_total: 1,
            detonations_total: 0,
            units_hit_total: 0,
            capture_triggers: 0,
            death_triggers: 0,
            upgrades_applied: 1,
            objects_spawned: 1,
            trapped_ids: vec![7],
        }
    }

    #[test]
    fn typed_payload_round_trips_exact_ieee_bits_and_rejects_edges() {
        let typed = payload();
        let bytes = encode_typed_payload(&typed).unwrap();
        assert_eq!(decode_legacy_payload(&bytes).unwrap(), typed);
        assert!(decode_legacy_payload(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
        let mut duplicate = typed.clone();
        duplicate.plants.push(duplicate.plants[0].clone());
        assert!(encode_typed_payload(&duplicate).is_err());
        let mut nan = typed.clone();
        nan.plants[0].plant_x_bits = f32::NAN.to_bits();
        assert!(encode_typed_payload(&nan).is_err());
        assert!(validate_typed_payload(3, &typed).is_err());
    }
}
