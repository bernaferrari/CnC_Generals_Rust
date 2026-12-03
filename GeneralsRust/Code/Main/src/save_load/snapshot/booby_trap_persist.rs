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

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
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

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(BTRY_MAGIC) else {
        clear_absent(game_logic);
        return Ok(());
    };
    let Some(LifecycleRecordPayload::BoobyTraps(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed booby-trap representation"));
    };
    validate_typed_payload(record.version(), payload)?;
    apply_payload(game_logic, payload, record.version() == 1);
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

fn capture(game_logic: &GameLogic) -> BoobyTrapRecordSnapshot {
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
    game_logic
        .booby_trap_residual()
        .capture_snapshot(game_logic.booby_trap_objects_spawned(), trapped_ids)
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
    payload: &BoobyTrapRecordSnapshot,
    legacy_v1_status_union: bool,
) {
    // V1 predates canonical status serialization and repaired BOOBY_TRAPPED
    // from registry rows. Preserve that historical load behavior. V2 carries
    // an exact status list, independent from registry plant metadata.
    let mut trapped_ids = payload.trapped_ids.clone();
    if legacy_v1_status_union {
        trapped_ids.extend(payload.plants.iter().map(|plant| plant.structure_id.0));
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
    game_logic.restore_booby_traps(
        HostBoobyTrapRegistry::from_snapshot(payload),
        payload.objects_spawned,
    );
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(LifecycleRecords::default().get(BTRY_MAGIC).is_none());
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
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.booby_traps = capture_record(&receiving).unwrap();
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        // Start from a fresh registry while retaining the target object; this
        // executes the actual BTRY serialization and restore route.
        receiving.restore_booby_traps(HostBoobyTrapRegistry::new(), 0);
        apply(&records, &mut receiving).expect("BTRY restore");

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
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.booby_traps = capture_record(&source).unwrap();
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        assert!(records.get(BTRY_MAGIC).is_some());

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

        apply(&records, &mut receiving).expect("v2 restore");
        assert!(
            !receiving
                .host_object(receiving_id)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED"),
            "v2 exact status list clears receiving-only status"
        );
    }

    #[test]
    fn typed_v1_registry_status_union_remains_compatible() {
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
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.booby_traps =
            Some(super::super::LifecycleRecordSnapshot::booby_traps(
                1,
                registry.capture_snapshot(1, Vec::new()),
            ));
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        apply(&records, &mut game).expect("typed v1 restore");
        assert!(
            game.host_object(structure)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED")
        );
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
            last_plant_frames: vec![BoobyTrapPlanterFrameSnapshot {
                planter_id: ObjectId(8),
                plant_frame: 30,
            }],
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
        let reg = HostBoobyTrapRegistry::from_snapshot(&typed);
        assert_eq!(reg.capture_snapshot(1, vec![7]), typed);
        let mut duplicate = typed.clone();
        duplicate.plants.push(duplicate.plants[0].clone());
        assert!(validate_typed_payload(BTRY_VERSION, &duplicate).is_err());
        let mut nan = typed.clone();
        nan.plants[0].plant_x_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(BTRY_VERSION, &nan).is_err());
        assert!(validate_typed_payload(3, &typed).is_err());
    }
}
