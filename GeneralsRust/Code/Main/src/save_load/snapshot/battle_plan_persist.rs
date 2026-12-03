//! Typed Strategy Center battle-plan lifecycle state.
//!
//! Schema 89 promotes the former opaque BPPL payload. Typed state preserves
//! the registry, per-center door continuations, and per-object bonus rows;
//! positional bincode framing, byte order, and f32 byte representations are
//! representation details. Exact IEEE bits are retained for sight scalars.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_strategy_center::{
    HostBattlePlan, HostBattlePlanDoor, HostBattlePlanRegistry, HostBattlePlanTransition,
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

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.registry.active_by_player.is_empty()
        && payload.registry.selections.is_empty()
        && payload.registry.door_states.is_empty()
        && payload.object_bonuses.is_empty()
    {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::battle_plans(
        BPPL_VERSION,
        payload,
    )))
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
        return Err(corrupted(format!(
            "unsupported version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::BattlePlans(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed battle-plan representation"));
    };
    validate_typed_payload(payload)?;
    clear_battle_plan_state(game_logic);
    apply_payload(game_logic, payload);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> BattlePlanRecordSnapshot {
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
    BattlePlanRecordSnapshot {
        registry: game_logic.battle_plans().capture_snapshot(),
        object_bonuses,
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

fn apply_payload(game_logic: &mut GameLogic, payload: &BattlePlanRecordSnapshot) {
    game_logic.restore_battle_plans(HostBattlePlanRegistry::from_snapshot(&payload.registry));
    for bonus in &payload.object_bonuses {
        let Some(object) = game_logic.host_object_mut(bonus.object_id) else {
            continue;
        };
        object.weapon_bonus_battle_plan_bombardment = bonus.bombardment;
        object.weapon_bonus_battle_plan_hold_the_line = bonus.hold_the_line;
        object.weapon_bonus_battle_plan_search_and_destroy = bonus.search_and_destroy;
        object.battle_plan_sight_scalar_applied = f32::from_bits(bonus.sight_scalar_applied_bits);
    }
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
    fn absent_record_is_ignored() {
        assert!(LifecycleRecords::default().get(BPPL_MAGIC).is_none());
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
            "the battle plan must be stored in the typed record"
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
    fn typed_registry_preserves_selections_and_door_state() {
        let snapshot = sample_payload().registry;
        let registry = HostBattlePlanRegistry::from_snapshot(&snapshot);
        assert_eq!(registry.capture_snapshot(), snapshot);
    }

    #[test]
    fn duplicate_zero_or_nonfinite_bppl_rows_are_rejected() {
        let mut payload = sample_payload();
        payload
            .object_bonuses
            .push(payload.object_bonuses[0].clone());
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
        payload
            .object_bonuses
            .push(payload.object_bonuses[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.battle_plans = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::battle_plans(
                BPPL_VERSION,
                payload,
            ),
        );
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate object bonus"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

    #[test]
    fn bppl_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::BattlePlans(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag BPPL payload must be rejected"),
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
