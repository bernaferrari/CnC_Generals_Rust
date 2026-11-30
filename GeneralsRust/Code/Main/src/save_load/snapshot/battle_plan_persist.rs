//! Typed Strategy Center battle-plan lifecycle state.
//!
//! Schema 89 promotes the former opaque BPPL payload. Typed state preserves
//! the registry, per-center door continuations, and per-object bonus rows;
//! positional bincode framing, byte order, and f32 byte representations are
//! representation details. Exact IEEE bits are retained for sight scalars.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_strategy_center::{
    HostBattlePlan, HostBattlePlanDoor, HostBattlePlanDoorState, HostBattlePlanRegistry,
    HostBattlePlanSelection, HostBattlePlanTransition,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const BPPL_MAGIC: &[u8; 4] = b"BPPL";
const BPPL_VERSION: u32 = 1;

/// Schema-89 typed BattlePlanUpdate registry and object bonus state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BattlePlanRecordSnapshot {
    pub registry: BattlePlanRegistrySnapshot,
    pub object_bonuses: Vec<BattlePlanObjectBonusSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BattlePlanRegistrySnapshot {
    pub next_id: u32,
    pub active_by_player: Vec<(u32, HostBattlePlan)>,
    pub selections: Vec<BattlePlanSelectionSnapshot>,
    pub door_states: Vec<BattlePlanDoorStateSnapshot>,
    pub selection_count: u32,
    pub buff_count: u32,
    pub building_bonus_count: u32,
    pub paralyze_count: u32,
    pub turret_fire_count: u32,
    pub turret_units_hit: u32,
    pub stealth_detector_enable_count: u32,
    pub stealth_detector_disable_count: u32,
    pub door_transition_count: u32,
    pub door_active_count: u32,
    pub delayed_active_apply_count: u32,
    pub pack_clear_count: u32,
    pub turret_recenter_count: u32,
    pub turret_idle_scan_start_count: u32,
    pub turret_idle_scan_complete_count: u32,
    pub turret_hold_start_count: u32,
    pub turret_hold_complete_count: u32,
    pub turret_idle_recenter_start_count: u32,
    pub turret_idle_recenter_complete_count: u32,
    pub turret_mood_target_acquire_count: u32,
    pub turret_mood_target_clear_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattlePlanSelectionSnapshot {
    pub id: u32,
    pub player_id: u32,
    pub plan: HostBattlePlan,
    pub activate_frame: u32,
    pub strategy_center_id: Option<ObjectId>,
    pub buffs: u32,
    pub building_bonus: bool,
    pub paralyzed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattlePlanDoorStateSnapshot {
    pub center_id: ObjectId,
    pub player_id: u32,
    pub status: HostBattlePlanTransition,
    pub door_plan: Option<HostBattlePlan>,
    pub door: HostBattlePlanDoor,
    pub next_ready_frame: u32,
    pub desired_plan: Option<HostBattlePlan>,
    pub centering_turret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattlePlanObjectBonusSnapshot {
    pub object_id: ObjectId,
    pub bombardment: bool,
    pub hold_the_line: bool,
    pub search_and_destroy: bool,
    /// Exact IEEE-754 bits of the applied sight scalar.
    pub sight_scalar_applied_bits: u32,
}

// Live restore target. Its layout is the legacy bincode row shape.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct BattlePlanPersistPayload {
    registry: HostBattlePlanRegistry,
    object_bonuses: Vec<ObjectBattlePlanBonusPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ObjectBattlePlanBonusPersist {
    object_id: u32,
    bombardment: bool,
    hold_the_line: bool,
    search_and_destroy: bool,
    sight_scalar_applied: f32,
}

// Mirror used only to decode legacy bytes without needing private registry
// fields. Field order is part of the legacy bincode wire format.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct BattlePlanLegacyPayload {
    registry: BattlePlanRegistryLegacy,
    object_bonuses: Vec<ObjectBattlePlanBonusPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BattlePlanRegistryLegacy {
    next_id: u32,
    active_by_player: Vec<(u32, HostBattlePlan)>,
    selections: Vec<HostBattlePlanSelection>,
    door_states: Vec<HostBattlePlanDoorState>,
    selection_count: u32,
    buff_count: u32,
    building_bonus_count: u32,
    paralyze_count: u32,
    turret_fire_count: u32,
    turret_units_hit: u32,
    stealth_detector_enable_count: u32,
    stealth_detector_disable_count: u32,
    door_transition_count: u32,
    door_active_count: u32,
    delayed_active_apply_count: u32,
    pack_clear_count: u32,
    turret_recenter_count: u32,
    turret_idle_scan_start_count: u32,
    turret_idle_scan_complete_count: u32,
    turret_hold_start_count: u32,
    turret_hold_complete_count: u32,
    turret_idle_recenter_start_count: u32,
    turret_idle_recenter_complete_count: u32,
    turret_mood_target_acquire_count: u32,
    turret_mood_target_clear_count: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.registry.active_by_player.is_empty()
        && payload.registry.selections.is_empty()
        && payload.registry.door_states.is_empty()
        && payload.object_bonuses.is_empty()
    {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(BPPL_MAGIC);
    append_u32(bytes, BPPL_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub fn encode_typed_payload(snapshot: &BattlePlanRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(snapshot)?;
    bincode_legacy::serialize(&typed_to_legacy(snapshot))
        .map_err(|error| corrupted(format!("serialize typed payload: {error}")))
}

pub fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<BattlePlanRecordSnapshot> {
    let (legacy, consumed): (BattlePlanLegacyPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy())
            .map_err(|error| corrupted(format!("decode legacy payload: {error}")))?;
    if consumed != bytes.len() {
        return Err(corrupted("trailing bytes"));
    }
    let snapshot = legacy_to_typed(legacy);
    validate_typed_payload(&snapshot)?;
    Ok(snapshot)
}

pub fn validate_typed_payload(snapshot: &BattlePlanRecordSnapshot) -> SaveLoadResult<()> {
    let registry = &snapshot.registry;
    let mut active_players = HashSet::new();
    for (player, _) in &registry.active_by_player {
        if !active_players.insert(*player) {
            return Err(corrupted("duplicate active player"));
        }
    }
    let mut selection_ids = HashSet::new();
    for selection in &registry.selections {
        if selection.strategy_center_id == Some(ObjectId(0)) {
            return Err(corrupted("zero selection center id"));
        }
        if !selection_ids.insert(selection.id) {
            return Err(corrupted("duplicate selection id"));
        }
    }
    let mut centers = HashSet::new();
    for door in &registry.door_states {
        if door.center_id.0 == 0 {
            return Err(corrupted("zero door center id"));
        }
        if !centers.insert(door.center_id) {
            return Err(corrupted("duplicate door center"));
        }
    }
    let mut objects = HashSet::new();
    for bonus in &snapshot.object_bonuses {
        if bonus.object_id.0 == 0 {
            return Err(corrupted("zero object id"));
        }
        if !objects.insert(bonus.object_id) {
            return Err(corrupted("duplicate object bonus"));
        }
        if !f32::from_bits(bonus.sight_scalar_applied_bits).is_finite() {
            return Err(corrupted("non-finite sight scalar"));
        }
    }
    Ok(())
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(BPPL_MAGIC) else {
        clear_battle_plan_state(game_logic);
        return Ok(());
    };
    if record.version() != BPPL_VERSION {
        return Err(corrupted(format!("unsupported version {}", record.version())));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::BattlePlans(typed)) => typed.clone(),
        Some(_) => return Err(corrupted("invalid typed battle-plan representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    let encoded = encode_typed_payload(&typed)?;
    let (payload, consumed): (BattlePlanPersistPayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(|error| corrupted(format!("decode live payload: {error}")))?;
    if consumed != encoded.len() {
        return Err(corrupted("trailing live payload bytes"));
    }
    clear_battle_plan_state(game_logic);
    apply_payload(game_logic, payload);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Option<BattlePlanRecordSnapshot> {
    let registry_bytes = bincode_legacy::serialize(game_logic.battle_plans()).ok()?;
    let (registry, consumed): (BattlePlanRegistryLegacy, usize) =
        bincode::serde::decode_from_slice(&registry_bytes, bincode::config::legacy()).ok()?;
    if consumed != registry_bytes.len() {
        return None;
    }
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut object_bonuses = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        let sight = object.battle_plan_sight_scalar_applied;
        if !object.has_battle_plan_bonus() && (sight - 1.0).abs() <= f32::EPSILON {
            continue;
        }
        object_bonuses.push(BattlePlanObjectBonusSnapshot {
            object_id: id,
            bombardment: object.weapon_bonus_battle_plan_bombardment,
            hold_the_line: object.weapon_bonus_battle_plan_hold_the_line,
            search_and_destroy: object.weapon_bonus_battle_plan_search_and_destroy,
            sight_scalar_applied_bits: sight.to_bits(),
        });
    }
    Some(BattlePlanRecordSnapshot {
        registry: registry_to_typed(registry),
        object_bonuses,
    })
}

fn legacy_to_typed(legacy: BattlePlanLegacyPayload) -> BattlePlanRecordSnapshot {
    BattlePlanRecordSnapshot {
        registry: registry_to_typed(legacy.registry),
        object_bonuses: legacy
            .object_bonuses
            .into_iter()
            .map(|row| BattlePlanObjectBonusSnapshot {
                object_id: ObjectId(row.object_id),
                bombardment: row.bombardment,
                hold_the_line: row.hold_the_line,
                search_and_destroy: row.search_and_destroy,
                sight_scalar_applied_bits: row.sight_scalar_applied.to_bits(),
            })
            .collect(),
    }
}

fn registry_to_typed(registry: BattlePlanRegistryLegacy) -> BattlePlanRegistrySnapshot {
    BattlePlanRegistrySnapshot {
        next_id: registry.next_id,
        active_by_player: registry.active_by_player,
        selections: registry
            .selections
            .into_iter()
            .map(|row| BattlePlanSelectionSnapshot {
                id: row.id,
                player_id: row.player_id,
                plan: row.plan,
                activate_frame: row.activate_frame,
                strategy_center_id: row.strategy_center_id,
                buffs: row.buffs,
                building_bonus: row.building_bonus,
                paralyzed: row.paralyzed,
            })
            .collect(),
        door_states: registry
            .door_states
            .into_iter()
            .map(|row| BattlePlanDoorStateSnapshot {
                center_id: row.center_id,
                player_id: row.player_id,
                status: row.status,
                door_plan: row.door_plan,
                door: row.door,
                next_ready_frame: row.next_ready_frame,
                desired_plan: row.desired_plan,
                centering_turret: row.centering_turret,
            })
            .collect(),
        selection_count: registry.selection_count,
        buff_count: registry.buff_count,
        building_bonus_count: registry.building_bonus_count,
        paralyze_count: registry.paralyze_count,
        turret_fire_count: registry.turret_fire_count,
        turret_units_hit: registry.turret_units_hit,
        stealth_detector_enable_count: registry.stealth_detector_enable_count,
        stealth_detector_disable_count: registry.stealth_detector_disable_count,
        door_transition_count: registry.door_transition_count,
        door_active_count: registry.door_active_count,
        delayed_active_apply_count: registry.delayed_active_apply_count,
        pack_clear_count: registry.pack_clear_count,
        turret_recenter_count: registry.turret_recenter_count,
        turret_idle_scan_start_count: registry.turret_idle_scan_start_count,
        turret_idle_scan_complete_count: registry.turret_idle_scan_complete_count,
        turret_hold_start_count: registry.turret_hold_start_count,
        turret_hold_complete_count: registry.turret_hold_complete_count,
        turret_idle_recenter_start_count: registry.turret_idle_recenter_start_count,
        turret_idle_recenter_complete_count: registry.turret_idle_recenter_complete_count,
        turret_mood_target_acquire_count: registry.turret_mood_target_acquire_count,
        turret_mood_target_clear_count: registry.turret_mood_target_clear_count,
    }
}

fn typed_to_legacy(snapshot: &BattlePlanRecordSnapshot) -> BattlePlanLegacyPayload {
    fn registry_to_legacy(registry: &BattlePlanRegistrySnapshot) -> BattlePlanRegistryLegacy {
        BattlePlanRegistryLegacy {
            next_id: registry.next_id,
            active_by_player: registry.active_by_player.clone(),
            selections: registry
                .selections
                .iter()
                .map(|row| HostBattlePlanSelection {
                    id: row.id,
                    player_id: row.player_id,
                    plan: row.plan,
                    activate_frame: row.activate_frame,
                    strategy_center_id: row.strategy_center_id,
                    buffs: row.buffs,
                    building_bonus: row.building_bonus,
                    paralyzed: row.paralyzed,
                })
                .collect(),
            door_states: registry
                .door_states
                .iter()
                .map(|row| HostBattlePlanDoorState {
                    center_id: row.center_id,
                    player_id: row.player_id,
                    status: row.status,
                    door_plan: row.door_plan,
                    door: row.door,
                    next_ready_frame: row.next_ready_frame,
                    desired_plan: row.desired_plan,
                    centering_turret: row.centering_turret,
                })
                .collect(),
            selection_count: registry.selection_count,
            buff_count: registry.buff_count,
            building_bonus_count: registry.building_bonus_count,
            paralyze_count: registry.paralyze_count,
            turret_fire_count: registry.turret_fire_count,
            turret_units_hit: registry.turret_units_hit,
            stealth_detector_enable_count: registry.stealth_detector_enable_count,
            stealth_detector_disable_count: registry.stealth_detector_disable_count,
            door_transition_count: registry.door_transition_count,
            door_active_count: registry.door_active_count,
            delayed_active_apply_count: registry.delayed_active_apply_count,
            pack_clear_count: registry.pack_clear_count,
            turret_recenter_count: registry.turret_recenter_count,
            turret_idle_scan_start_count: registry.turret_idle_scan_start_count,
            turret_idle_scan_complete_count: registry.turret_idle_scan_complete_count,
            turret_hold_start_count: registry.turret_hold_start_count,
            turret_hold_complete_count: registry.turret_hold_complete_count,
            turret_idle_recenter_start_count: registry.turret_idle_recenter_start_count,
            turret_idle_recenter_complete_count: registry.turret_idle_recenter_complete_count,
            turret_mood_target_acquire_count: registry.turret_mood_target_acquire_count,
            turret_mood_target_clear_count: registry.turret_mood_target_clear_count,
        }
    }
    BattlePlanLegacyPayload {
        registry: registry_to_legacy(&snapshot.registry),
        object_bonuses: snapshot
            .object_bonuses
            .iter()
            .map(|row| ObjectBattlePlanBonusPersist {
                object_id: row.object_id.0,
                bombardment: row.bombardment,
                hold_the_line: row.hold_the_line,
                search_and_destroy: row.search_and_destroy,
                sight_scalar_applied: f32::from_bits(row.sight_scalar_applied_bits),
            })
            .collect(),
    }
}

fn clear_battle_plan_state(game_logic: &mut GameLogic) {
    game_logic.restore_battle_plans(HostBattlePlanRegistry::new());
    for object in game_logic.objects.registered_values_mut() {
        object.weapon_bonus_battle_plan_bombardment = false;
        object.weapon_bonus_battle_plan_hold_the_line = false;
        object.weapon_bonus_battle_plan_search_and_destroy = false;
        object.battle_plan_sight_scalar_applied = 1.0;
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: BattlePlanPersistPayload) {
    game_logic.restore_battle_plans(payload.registry);
    for bonus in payload.object_bonuses {
        let Some(object) = game_logic.host_object_mut(ObjectId(bonus.object_id)) else {
            continue;
        };
        object.weapon_bonus_battle_plan_bombardment = bonus.bombardment;
        object.weapon_bonus_battle_plan_hold_the_line = bonus.hold_the_line;
        object.weapon_bonus_battle_plan_search_and_destroy = bonus.search_and_destroy;
        object.battle_plan_sight_scalar_applied = bonus.sight_scalar_applied;
    }
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("battle-plan lifecycle record: {error}"))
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
                .get(BPPL_MAGIC)
                .is_none()
        );
    }

    #[test]
    fn snapshot_round_trips_strategy_center_battle_plan() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaTankCrusader".to_string(),
            ThingTemplate::new("AmericaTankCrusader"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let tank_id = source
            .create_object("AmericaTankCrusader", Team::USA, Vec3::new(12.0, 0.0, 8.0))
            .expect("crusader");
        source.activate_battle_plan(0, HostBattlePlan::Bombardment, None);
        {
            let tank = source.host_object_mut(tank_id).expect("tank");
            tank.weapon_bonus_battle_plan_bombardment = true;
            assert!(tank.weapon_bonus_battle_plan_bombardment);
        }
        assert_eq!(
            source.battle_plans().active_plan_for_player(0),
            Some(HostBattlePlan::Bombardment)
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(BPPL_MAGIC)
                .is_some(),
            "BPPL suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(
            restored.battle_plans().active_plan_for_player(0),
            Some(HostBattlePlan::Bombardment),
            "Strategy Center plan must survive load"
        );
        let loaded = restored.host_object(tank_id).expect("restored tank");
        assert!(
            loaded.weapon_bonus_battle_plan_bombardment,
            "army Bombardment bonus must survive load"
        );
        assert!((loaded.battle_plan_damage_multiplier() - 1.20).abs() < 1e-4);
    }

    fn sample_payload() -> BattlePlanRecordSnapshot {
        BattlePlanRecordSnapshot {
            registry: BattlePlanRegistrySnapshot {
                next_id: 2,
                active_by_player: vec![(0, HostBattlePlan::Bombardment)],
                selections: vec![BattlePlanSelectionSnapshot {
                    id: 1,
                    player_id: 0,
                    plan: HostBattlePlan::Bombardment,
                    activate_frame: 30,
                    strategy_center_id: Some(ObjectId(9)),
                    buffs: 3,
                    building_bonus: true,
                    paralyzed: 1,
                }],
                door_states: vec![BattlePlanDoorStateSnapshot {
                    center_id: ObjectId(9),
                    player_id: 0,
                    status: HostBattlePlanTransition::Active,
                    door_plan: Some(HostBattlePlan::Bombardment),
                    door: HostBattlePlanDoor::Door1WaitingToClose,
                    next_ready_frame: 60,
                    desired_plan: Some(HostBattlePlan::Bombardment),
                    centering_turret: false,
                }],
                selection_count: 1,
                buff_count: 3,
                building_bonus_count: 1,
                paralyze_count: 1,
                ..Default::default()
            },
            object_bonuses: vec![BattlePlanObjectBonusSnapshot {
                object_id: ObjectId(7),
                bombardment: true,
                hold_the_line: false,
                search_and_destroy: false,
                sight_scalar_applied_bits: 1.25f32.to_bits(),
            }],
        }
    }

    #[test]
    fn typed_bppl_payload_round_trips_exact_legacy_bits() {
        let payload = sample_payload();
        let bytes = encode_typed_payload(&payload).unwrap();
        assert!(bytes
            .windows(4)
            .any(|window| window == 1.25f32.to_bits().to_le_bytes()));
        let decoded = decode_legacy_payload(&bytes).unwrap();
        assert_eq!(decoded, payload);
        assert_eq!(encode_typed_payload(&decoded).unwrap(), bytes);
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::battle_plans(
            BPPL_VERSION,
            payload,
        );
        let mut legacy_body = BPPL_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&bytes);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_bppl_payload_rejects_trailing_bytes() {
        let mut bytes = encode_typed_payload(&sample_payload()).unwrap();
        bytes.push(0);
        assert!(decode_legacy_payload(&bytes).is_err());
    }

    #[test]
    fn duplicate_zero_or_nonfinite_bppl_rows_are_rejected() {
        let mut payload = sample_payload();
        payload.object_bonuses.push(payload.object_bonuses[0].clone());
        assert!(validate_typed_payload(&payload).is_err());
        let mut payload = sample_payload();
        payload.object_bonuses[0].object_id = ObjectId(0);
        assert!(validate_typed_payload(&payload).is_err());
        let mut payload = sample_payload();
        payload.object_bonuses[0].sight_scalar_applied_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(&payload).is_err());
    }

    #[test]
    fn absent_suffix_clears_stale_battle_plan_state() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        logic.activate_battle_plan(0, HostBattlePlan::Bombardment, None);
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert_eq!(logic.battle_plans().active_plan_for_player(0), None);
    }

    #[test]
    fn malformed_typed_bppl_rejects_before_receiver_mutation() {
        let mut payload = sample_payload();
        payload.object_bonuses.push(payload.object_bonuses[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.battle_plans = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::battle_plans(BPPL_VERSION, payload),
        );
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("duplicate object bonus"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

    #[test]
    fn bppl_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot.lifecycle_records.combat_projectile.as_mut().unwrap().payload =
            LifecycleRecordPayload::BattlePlans(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag BPPL payload must be rejected"),
        };
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }


}
