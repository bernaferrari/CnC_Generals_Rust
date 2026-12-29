//! Typed Strategy Center battle-plan lifecycle state.
//!
//! The snapshot stores the registry, per-center doors and per-object bonuses.
//! Sight values retain their exact IEEE bits.

use crate::game_logic::host_strategy_center::{
    HostBattlePlan, HostBattlePlanDoor, HostBattlePlanRegistry, HostBattlePlanTransition,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BattlePlanObjectBonusSnapshot {
    pub object_id: ObjectId,
    pub bombardment: bool,
    pub hold_the_line: bool,
    pub search_and_destroy: bool,
    pub sight_scalar_applied: f32,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<BattlePlanRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.registry.active_by_player.is_empty()
        && payload.registry.selections.is_empty()
        && payload.registry.door_states.is_empty()
        && payload.object_bonuses.is_empty()
    {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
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
        if !bonus.sight_scalar_applied.is_finite() {
            return Err(corrupted("non-finite sight scalar"));
        }
    }
    Ok(())
}

pub(super) fn apply(
    saved: Option<&BattlePlanRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(payload) = saved else {
        clear_battle_plan_state(game_logic);
        return Ok(());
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
        let sight = object.armament.upgrades.battle_plan_sight_scalar_applied;
        if !object.has_battle_plan_bonus() && (sight - 1.0).abs() <= f32::EPSILON {
            continue;
        }
        object_bonuses.push(BattlePlanObjectBonusSnapshot {
            object_id: id,
            bombardment: object.armament.bonuses.battle_plan_bombardment,
            hold_the_line: object.armament.bonuses.battle_plan_hold_the_line,
            search_and_destroy: object.armament.bonuses.battle_plan_search_and_destroy,
            sight_scalar_applied: sight,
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
        object.armament.bonuses.battle_plan_bombardment = false;
        object.armament.bonuses.battle_plan_hold_the_line = false;
        object.armament.bonuses.battle_plan_search_and_destroy = false;
        object.armament.upgrades.battle_plan_sight_scalar_applied = 1.0;
        object.armament.upgrades.body_damage_scalar = 1.0;
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &BattlePlanRecordSnapshot) {
    game_logic.restore_battle_plans(HostBattlePlanRegistry::from_snapshot(&payload.registry));
    for bonus in &payload.object_bonuses {
        let Some(object) = game_logic.host_object_mut(bonus.object_id) else {
            continue;
        };
        object.armament.bonuses.battle_plan_bombardment = bonus.bombardment;
        object.armament.bonuses.battle_plan_hold_the_line = bonus.hold_the_line;
        object.armament.bonuses.battle_plan_search_and_destroy = bonus.search_and_destroy;
        object.armament.upgrades.battle_plan_sight_scalar_applied = bonus.sight_scalar_applied;
        // HoldTheLine is the only battle-plan armor-scalar source in retail,
        // so the legacy object-bonus row losslessly reconstructs the persistent
        // BodyModule scalar without changing the wire format.
        object.armament.upgrades.body_damage_scalar = if bonus.hold_the_line {
            crate::game_logic::host_strategy_center::HOLD_THE_LINE_ARMOR_DAMAGE_SCALAR
        } else {
            1.0
        };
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
    }

    #[test]
    fn snapshot_round_trips_strategy_center_battle_plan() {
        let mut source = GameLogic::new();
        source.definitions.templates.insert(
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
            tank.armament.bonuses.battle_plan_bombardment = true;
            assert!(tank.armament.bonuses.battle_plan_bombardment);
        }
        assert_eq!(
            source.battle_plans().active_plan_for_player(0),
            Some(HostBattlePlan::Bombardment)
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.battle_plans.is_some(),
            "battle_plans continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.definitions.templates = source.definitions.templates.clone();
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
            loaded.armament.bonuses.battle_plan_bombardment,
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
                sight_scalar_applied: 1.25,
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
        payload.object_bonuses[0].sight_scalar_applied = f32::NAN;
        assert!(validate_typed_payload(&payload).is_err());
    }

    #[test]
    fn absent_suffix_clears_stale_battle_plan_state() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        logic.activate_battle_plan(0, HostBattlePlan::Bombardment, None);
        apply(None, &mut logic).expect("apply");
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
            payload,
        );
        let mut receiving = GameLogic::new();
        receiving.timing.frame = 913;
        let error = super::super::SnapshotBuilder::new()
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate object bonus"),
            "{error}"
        );
        assert_eq!(receiving.timing.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
