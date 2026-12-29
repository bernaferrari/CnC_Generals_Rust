//! Persist session-owned AI queues, condition caches, and authored construction state.
//!
//! C++ `AIPlayer::xfer` (`AI/AIPlayer.cpp:3278-3446`) writes TeamBuildQueue +
//! TeamReadyQueue `TeamInQueue` snapshots (work orders numRequired/numCompleted),
//! readyToBuild flags, teamTimer/structureTimer/buildDelay/teamDelay, warehouse
//! ID, repair-dozer, and structuresToRepair. C++ `Player::xfer` also
//! writes each `BuildListInfo.num_rebuilds` remaining count,
//! `BuildListInfo.object_timestamp` rebuild-delay clock, `m_objectID`,
//! `m_underConstruction`, and `m_priorityBuild`. Live spends remaining rebuilds
//! as `AIBuildingInfo.rebuild_count`, the clock as `destroyed_at_time`, and the
//! pad binding as `object_id` / `is_built` / `is_priority`. Ordinary campaign
//! rows also keep the original raw frame and solo BuildList state, along with
//! the controller's signed countdowns and readiness flags.
//!
//! One typed continuation per AI controller.
//! Restore installs the saved queue order, clocks and build-list state without
//! rerunning team selection or the authored layout.

use crate::ai::{
    AIBuildingInfo, AITeamQueue, AIWorkOrder, OrdinaryAiTiming, OrdinaryBuildListFields,
    OwnedProductionConditionState,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiPlayerQueueSnapshot {
    owners: Vec<AiPlayerQueueOwnerSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct AiPlayerQueueOwnerSnapshot {
    queue: AIPlayerQueuePersist,
    buildings: Vec<AIBuildingInfo>,
    production_conditions: BTreeMap<String, OwnedProductionConditionState>,
    ordinary: Option<OrdinaryAiContinuation>,
    initialized_on_map: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct OrdinaryAiContinuation {
    timing: OrdinaryAiTiming,
    // AIBuildingInfo does not serialize runtime ordinary fields. Their
    // positions here match the ordered BuildList, including missing objects.
    rows: Vec<Option<Box<OrdinaryBuildListFields>>>,
}

fn finite_player_row(row: &AIPlayerQueuePersist) -> bool {
    [
        row.next_building_time,
        row.next_team_queue_time,
        row.next_team_time,
        row.team_seconds,
        row.last_update_time,
        row.last_bridge_repair_time,
        row.cur_front_left_defense_angle,
        row.cur_front_right_defense_angle,
        row.cur_left_flank_left_defense_angle,
        row.cur_left_flank_right_defense_angle,
        row.cur_right_flank_left_defense_angle,
        row.cur_right_flank_right_defense_angle,
    ]
    .into_iter()
    .all(f32::is_finite)
        && row
            .repair_dozer_origin
            .iter()
            .all(|value| value.is_finite())
        && row
            .building_destroyed_at_times
            .iter()
            .all(|time| time.is_none_or(|time| time.is_finite()))
}

impl AiPlayerQueueSnapshot {
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let mut ids = HashSet::new();
        for owner in &self.owners {
            let id = owner.queue.player_id;
            if !ids.insert(id) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate AI queue player row".into(),
                ));
            }
            if !owner.queue.general.valid_continuation() {
                return Err(SaveLoadError::Corrupted(format!("invalid AI field orders for {id}")));
            }
            if !finite_player_row(&owner.queue) {
                return Err(SaveLoadError::Corrupted(
                    "non-finite AI queue scalar".into(),
                ));
            }
            if owner.buildings.iter().any(|pad| {
                !pad.position.is_finite()
                    || pad.destroyed_at_time.is_some_and(|time| !time.is_finite())
            }) {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid AI BuildList for {id}"
                )));
            }
            if owner.ordinary.as_ref().is_some_and(|ordinary| {
                ordinary.rows.len() != owner.buildings.len()
                    || ordinary.rows.iter().flatten().any(|row| {
                        !row.angle.is_finite()
                            || row.rally_point_offset.iter().any(|v| !v.is_finite())
                    })
            }) {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid ordinary AI BuildList continuation for {id}"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AIPlayerQueuePersist {
    pub player_id: u32,
    pub team_queue: Vec<AITeamQueuePersist>,
    pub team_ready_queue: Vec<AITeamQueuePersist>,
    pub next_building_time: f32,
    pub next_team_queue_time: f32,
    pub next_team_time: f32,
    pub team_seconds: f32,
    pub last_update_time: f32,
    pub current_warehouse_id: Option<u32>,
    pub repair_dozer: Option<u32>,
    pub repair_dozer_origin: [f32; 3],
    pub structures_to_repair: Vec<u32>,
    pub dozer_queued_for_repair: bool,
    pub dozer_is_repairing: bool,
    pub last_bridge_repair_time: f32,
    pub skillset_selector: i32,
    pub cur_front_base_defense: i32,
    pub cur_flank_base_defense: i32,
    pub cur_front_left_defense_angle: f32,
    pub cur_front_right_defense_angle: f32,
    pub cur_left_flank_left_defense_angle: f32,
    pub cur_left_flank_right_defense_angle: f32,
    pub cur_right_flank_left_defense_angle: f32,
    pub cur_right_flank_right_defense_angle: f32,
    /// Live `AIBuildingInfo.rebuild_count` per pad, leftover remaining spend.
    pub building_rebuild_counts: Vec<u32>,
    /// Live `AIBuildingInfo.destroyed_at_time` per pad, leftover object_timestamp.
    pub building_destroyed_at_times: Vec<Option<f32>>,
    /// Live `AIBuildingInfo.object_id` per pad, leftover `BuildListInfo.object_id`.
    pub building_object_ids: Vec<Option<u32>>,
    /// Live `AIBuildingInfo.is_built` per pad, leftover `!under_construction` when bound.
    pub building_is_built: Vec<bool>,
    /// Live `AIBuildingInfo.is_priority` per pad, leftover `priority_build`.
    pub building_is_priority: Vec<bool>,
    /// What the skirmish general knows and has under way.
    #[serde(default)]
    pub(crate) general: crate::ai::general::General,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AITeamQueuePersist {
    pub name: String,
    pub team_id: Option<u32>,
    pub work_orders: Vec<AIWorkOrderPersist>,
    pub priority_build: bool,
    pub frame_started: u32,
    pub completed: bool,
    pub execute_actions: bool,
    pub sent_to_start_location: bool,
    pub activated: bool,
    pub reinforcement: bool,
    pub reinforcement_id: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AIWorkOrderPersist {
    pub template_name: String,
    pub factory_id: Option<u32>,
    pub queued_count: u32,
    pub num_completed: u32,
    pub num_required: u32,
    pub is_required: bool,
    pub priority: u32,
    pub observed_unit_ids: Vec<u32>,
    pub is_resource_gatherer: bool,
    pub supply_center_id: Option<u32>,
}

impl AITeamQueuePersist {
    pub fn from_live(team: &AITeamQueue) -> Self {
        Self {
            name: team.name.clone(),
            team_id: team.team_id,
            work_orders: team
                .work_orders
                .iter()
                .map(AIWorkOrderPersist::from_live)
                .collect(),
            priority_build: team.priority_build,
            frame_started: team.frame_started,
            completed: team.completed,
            execute_actions: team.execute_actions,
            sent_to_start_location: team.sent_to_start_location,
            activated: team.activated,
            reinforcement: team.reinforcement,
            reinforcement_id: team.reinforcement_id.map(|id| id.0),
        }
    }

    pub fn into_live(self) -> AITeamQueue {
        AITeamQueue {
            visit_token: 0,
            name: self.name,
            team_id: self.team_id,
            work_orders: self
                .work_orders
                .into_iter()
                .map(AIWorkOrderPersist::into_live)
                .collect(),
            priority_build: self.priority_build,
            frame_started: self.frame_started,
            completed: self.completed,
            execute_actions: self.execute_actions,
            sent_to_start_location: self.sent_to_start_location,
            activated: self.activated,
            reinforcement: self.reinforcement,
            reinforcement_id: self.reinforcement_id.map(ObjectId),
        }
    }
}

impl AIWorkOrderPersist {
    pub fn from_live(order: &AIWorkOrder) -> Self {
        Self {
            template_name: order.template_name.clone(),
            factory_id: order.factory_id.map(|id| id.0),
            queued_count: order.queued_count,
            num_completed: order.num_completed,
            num_required: order.num_required,
            is_required: order.is_required,
            priority: order.priority,
            observed_unit_ids: order.observed_unit_ids.iter().map(|id| id.0).collect(),
            is_resource_gatherer: order.is_resource_gatherer,
            supply_center_id: order.supply_center_id.map(|id| id.0),
        }
    }

    pub fn into_live(self) -> AIWorkOrder {
        AIWorkOrder {
            template_name: self.template_name,
            factory_id: self.factory_id.map(ObjectId),
            queued_count: self.queued_count,
            num_completed: self.num_completed,
            num_required: self.num_required,
            is_required: self.is_required,
            priority: self.priority,
            observed_unit_ids: self.observed_unit_ids.into_iter().map(ObjectId).collect(),
            is_resource_gatherer: self.is_resource_gatherer,
            supply_center_id: self.supply_center_id.map(ObjectId),
        }
    }
}

pub(crate) fn capture(world: &GameLogic) -> SaveLoadResult<AiPlayerQueueSnapshot> {
    let controllers = &world.behavior.ai_manager.ai_players;
    let mut owners = Vec::with_capacity(controllers.len());
    for (&id, ai) in controllers {
        if id != ai.player_id {
            return Err(SaveLoadError::Corrupted(format!(
                "AI controller {id} reports owner {}",
                ai.player_id
            )));
        }
        owners.push(AiPlayerQueueOwnerSnapshot {
            queue: ai.capture_queue_persist(),
            buildings: ai.building_queue.clone(),
            production_conditions: ai.production_condition_states.clone(),
            ordinary: ai.ordinary_timing.map(|timing| OrdinaryAiContinuation {
                timing,
                rows: ai
                    .building_queue
                    .iter()
                    .map(|pad| pad.ordinary.clone())
                    .collect(),
            }),
            initialized_on_map: ai.initialized_on_map(),
        });
    }
    let snapshot = AiPlayerQueueSnapshot { owners };
    snapshot.validate()?;
    Ok(snapshot)
}

pub fn apply_from_snapshot(
    snapshot: &super::WorldSnapshot,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(queues) = snapshot.ai_player_queue.as_ref() else {
        return Ok(());
    };
    queues.validate()?;

    let mut initialized = HashSet::new();
    for owner in &queues.owners {
        let id = owner.queue.player_id;
        let has_controller = game_logic.behavior.ai_manager.ai_players.contains_key(&id);
        if owner.ordinary.is_some()
            && (!has_controller
                || game_logic
                    .get_player(id)
                    .is_none_or(|player| player.map_side.is_skirmish_ai))
        {
            return Err(SaveLoadError::Corrupted(format!(
                "invalid receiving ordinary AI controller {id}"
            )));
        }
        if owner.initialized_on_map {
            if !has_controller {
                return Err(SaveLoadError::Corrupted(format!(
                    "missing initialized AI controller {id}"
                )));
            }
            initialized.insert(id);
        }
    }

    for (&id, ai) in &mut game_logic.behavior.ai_manager.ai_players {
        ai.restore_map_initialization(initialized.contains(&id));
        ai.production_condition_states.clear();
    }
    game_logic.clear_ai_player_queue_persist();
    game_logic.apply_ai_player_queue_persist(
        queues
            .owners
            .iter()
            .map(|owner| owner.queue.clone())
            .collect(),
    );
    for owner in &queues.owners {
        if let Some(ai) = game_logic
            .behavior.ai_manager
            .ai_players
            .get_mut(&owner.queue.player_id)
        {
            // Player::xfer replaces the ordered list. An ordinary missing
            // object still needs its first base-building visit.
            ai.building_queue.clone_from(&owner.buildings);
            // The receiving AI hands out its own row names from one. An old
            // name would tie a new building to somebody else's row.
            for row in &mut ai.building_queue {
                row.runtime_visit_token = 0;
            }
            ai.ordinary_timing = owner.ordinary.as_ref().map(|ordinary| {
                for (pad, fields) in ai.building_queue.iter_mut().zip(&ordinary.rows) {
                    pad.ordinary.clone_from(fields);
                }
                ordinary.timing
            });
            ai.production_condition_states
                .clone_from(&owner.production_conditions);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::AIDifficulty;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use crate::save_load::snapshot::SnapshotBuilder;
    use glam::Vec3;

    fn queue_snapshot(queue: AiPlayerQueueSnapshot) -> super::super::WorldSnapshot {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.ai_player_queue = Some(queue);
        let encoded = generals_save::codec::encode(&snapshot).expect("encode typed queue");
        generals_save::codec::decode_exact(&encoded).expect("decode typed queue")
    }

    fn china_ai_logic() -> GameLogic {
        let mut logic = GameLogic::new();
        logic.definitions.templates.insert(
            "ChinaTankBattleMaster".into(),
            ThingTemplate::new("ChinaTankBattleMaster"),
        );
        logic
            .definitions.templates
            .insert("ChinaDozer".into(), ThingTemplate::new("ChinaDozer"));
        logic.definitions.templates.insert(
            "ChinaSupplyWarehouse".into(),
            ThingTemplate::new("ChinaSupplyWarehouse"),
        );
        logic.add_player(Player::new(1, Team::China, "China AI", false));
        logic.add_ai_opponent(1, Team::China, AIDifficulty::Hard);
        logic
    }

    /// A resumed ordinary campaign map admits an ordinary controller, not an
    /// AISkirmishPlayer. Keep the same template/prototype seeding as the
    /// skirmish fixture without marking the receiving Player as skirmish AI.
    fn china_ordinary_receiving_logic() -> GameLogic {
        let mut logic = GameLogic::new();
        logic.definitions.templates.insert(
            "ChinaTankBattleMaster".into(),
            ThingTemplate::new("ChinaTankBattleMaster"),
        );
        logic
            .definitions.templates
            .insert("ChinaDozer".into(), ThingTemplate::new("ChinaDozer"));
        logic.definitions.templates.insert(
            "ChinaSupplyWarehouse".into(),
            ThingTemplate::new("ChinaSupplyWarehouse"),
        );
        let mut player = Player::new(1, Team::China, "China AI", false);
        player.can_build_base = false;
        player.can_build_units = false;
        logic.add_player(player);
        logic.admit_direct_map_ai_controllers(Some(generals_game_domain::AIDifficulty::Hard));
        logic
    }

    #[test]
    fn encoded_snapshot_restores_ordinary_ai_paused_timers_and_ordered_build_list() {
        let mut source = GameLogic::new();
        let mut player = Player::new(1, Team::China, "Campaign builder", false);
        player.can_build_base = false;
        player.can_build_units = false;
        source.add_player(player);
        let civilian = || {
            let mut player = Player::new(2, Team::Neutral, "Civilian", false)
                .with_script_identity("PlyrCivilian");
            player.map_side.role = crate::game_logic::PlayerSideRole::Participant;
            player
        };
        source.add_player(civilian());
        source.admit_direct_map_ai_controllers(Some(generals_game_domain::AIDifficulty::Hard));

        let timing = OrdinaryAiTiming {
            ready_to_build_team: true,
            ready_to_build_structure: false,
            team_timer: -3,
            structure_timer: 37,
            build_delay: 19,
            team_delay: 21,
            team_seconds: 11,
            frame_last_building_built: 219,
            bridge_timer: 1401,
        };
        let mut gatherers = [None; generals_sim::build_list::BuildListInfo::MAX_RESOURCE_GATHERERS];
        gatherers[1] = Some(ObjectId(74));
        gatherers[8] = Some(ObjectId(3));
        let former = OrdinaryBuildListFields {
            rally_point_offset: [9.0, -7.5],
            angle: 0.375,
            initially_built: true,
            whiner: true,
            repairable: false,
            object_timestamp: 0xf123_4567,
            under_construction: false,
            resource_gatherers: gatherers,
        };
        let next = OrdinaryBuildListFields {
            rally_point_offset: [-11.0, 6.0],
            angle: -0.625,
            initially_built: false,
            object_timestamp: 0,
            under_construction: true,
            ..former.clone()
        };
        let missing = ObjectId(600);
        let mut first = crate::ai::AIBuildingInfo::new(
            "ChinaSupplyCenter".into(),
            Vec3::new(9.0, 0.0, -5.0),
            4,
        );
        first.object_id = Some(missing);
        first.is_built = true;
        first.rebuild_count = 2;
        first.supply_building = true;
        first.current_gatherers = -1;
        first.desired_gatherers = 8;
        first.ordinary = Some(Box::new(former.clone()));
        let mut second = crate::ai::AIBuildingInfo::new(
            "ChinaSupplyCenter".into(),
            Vec3::new(-3.0, 0.0, 1.0),
            2,
        );
        second.is_priority = true;
        second.automatic_build = false;
        second.ordinary = Some(Box::new(next.clone()));
        let ai = source.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
        ai.is_active = false;
        ai.ordinary_timing = Some(timing);
        ai.building_queue = vec![first, second];
        let empty = source.behavior.ai_manager.ai_players.get_mut(&2).unwrap();
        empty.is_active = false;
        empty.ordinary_timing = Some(OrdinaryAiTiming {
            structure_timer: 7,
            ..timing
        });
        empty.building_queue.clear();

        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&saved).unwrap();
        let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
        let mut receiving = china_ordinary_receiving_logic();
        // As with a real resumed map, the receiving TeamFactory already has
        // each authored default prototype before the save applies the roster.
        receiving.add_player(civilian());
        let mut peer = china_ai_logic();
        let peer_ai = peer.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
        let peer_timing = OrdinaryAiTiming {
            team_timer: 76,
            ..timing
        };
        peer_ai.ordinary_timing = Some(peer_timing);
        let peer_layout_len = peer_ai.building_queue.len();
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .unwrap();

        let player = receiving.get_player(1).unwrap();
        assert!(!player.can_build_base && !player.can_build_units);
        let ai = &receiving.behavior.ai_manager.ai_players[&1];
        assert!(!ai.is_active);
        assert_eq!(ai.ordinary_timing, Some(timing));
        let [first, second] = ai.building_queue.as_slice() else {
            panic!("receiving list must match the two saved rows");
        };
        assert_eq!(first.template_name, second.template_name);
        assert_eq!(first.position, Vec3::new(9.0, 0.0, -5.0));
        assert_eq!(second.position, Vec3::new(-3.0, 0.0, 1.0));
        assert_eq!(first.object_id, Some(missing));
        assert!(first.is_built);
        assert_eq!(first.max_rebuilds - first.rebuild_count, 2);
        assert_eq!((first.current_gatherers, first.desired_gatherers), (-1, 8));
        assert!(second.is_priority && !second.automatic_build);
        assert_eq!(first.ordinary.as_deref(), Some(&former));
        assert_eq!(second.ordinary.as_deref(), Some(&next));
        assert!(
            receiving.behavior.ai_manager.ai_players[&2]
                .building_queue
                .is_empty()
        );
        assert_eq!(
            receiving.behavior.ai_manager.ai_players[&2]
                .ordinary_timing
                .unwrap()
                .structure_timer,
            7
        );
        let peer_ai = &peer.behavior.ai_manager.ai_players[&1];
        assert_eq!(peer_ai.ordinary_timing, Some(peer_timing));
        assert_eq!(peer_ai.building_queue.len(), peer_layout_len);
    }

    #[test]
    fn typed_queue_restores_authored_pad_callback_and_supply_continuation() {
        let mut source = china_ai_logic();
        let ai = source.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
        ai.building_queue.clear();
        let mut pad =
            crate::ai::AIBuildingInfo::new("ChinaSupplyCenter".into(), Vec3::new(1.0, 0.0, 3.0), 4);
        pad.completion = Some(crate::ai::AuthoredStructureCompletion {
            name: "AuthoredAITQDepot".into(),
            script: "AttachedAITQSupply".into(),
            health_percent: 65,
            unsellable: true,
        });
        pad.supply_building = true;
        pad.current_gatherers = -1;
        pad.desired_gatherers = 8;
        ai.building_queue.push(pad);
        ai.restore_map_initialization(true);
        let snapshot = queue_snapshot(capture(&source).unwrap());
        let mut target = china_ai_logic();
        apply_from_snapshot(&snapshot, &mut target).unwrap();
        assert!(target.behavior.ai_manager.ai_players[&1].initialized_on_map());
        let pad = &target.behavior.ai_manager.ai_players[&1].building_queue[0];
        assert_eq!(pad.template_name, "ChinaSupplyCenter");
        assert_eq!(pad.position, Vec3::new(1.0, 0.0, 3.0));
        assert_eq!(
            pad.completion,
            source.behavior.ai_manager.ai_players[&1].building_queue[0].completion
        );
        assert!(pad.supply_building);
        assert_eq!((pad.current_gatherers, pad.desired_gatherers), (-1, 8));
    }

    #[test]
    fn restores_owned_production_condition_delay() {
        let mut source = china_ai_logic();
        let mut script = generals_sim::scripting::program::Script::new();
        script.frame_to_evaluate_at = 600;
        script.delay_evaluation_seconds = 2;
        source
            .behavior.ai_manager
            .ai_players
            .get_mut(&1)
            .unwrap()
            .production_condition_states
            .insert(
                "CachedTeam".into(),
                crate::ai::OwnedProductionConditionState {
                    condition_name: "AITQCondition".into(),
                    always_false: false,
                    script: Some(script),
                },
            );
        let snapshot = queue_snapshot(capture(&source).unwrap());
        let mut target = china_ai_logic();
        apply_from_snapshot(&snapshot, &mut target).unwrap();
        let state = &target.behavior.ai_manager.ai_players[&1].production_condition_states["CachedTeam"];
        assert_eq!(state.condition_name, "AITQCondition");
        assert_eq!(state.script.as_ref().unwrap().frame_to_evaluate_at, 600);
        assert_eq!(state.script.as_ref().unwrap().delay_evaluation_seconds, 2);
    }

    #[test]
    fn capture_rejects_controller_with_mismatched_player_identity() {
        let mut source = china_ai_logic();
        source.behavior.ai_manager.ai_players.get_mut(&1).unwrap().player_id = 2;
        assert!(capture(&source).is_err());
    }

    #[test]
    fn duplicate_saved_owner_preserves_receiving_queue_and_cache() {
        let mut queue = capture(&china_ai_logic()).unwrap();
        queue.owners.push(queue.owners[0].clone());
        let snapshot = queue_snapshot(queue);
        assert!(snapshot.to_bytes().is_err());
        let mut target = china_ai_logic();
        let ai = target.behavior.ai_manager.ai_players.get_mut(&1).unwrap();
        ai.next_building_time = 987.0;
        ai.production_condition_states.insert(
            "Retained".into(),
            OwnedProductionConditionState {
                condition_name: "Before".into(),
                always_false: true,
                script: None,
            },
        );
        let before = capture(&target).unwrap();
        assert!(apply_from_snapshot(&snapshot, &mut target).is_err());
        assert_eq!(before, capture(&target).unwrap());
    }

    #[test]
    fn absent_typed_queue_leaves_receiving_state_unchanged() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.ai_player_queue = None;
        let mut target = china_ai_logic();
        let before = generals_save::codec::encode(&capture(&target).unwrap()).unwrap();
        apply_from_snapshot(&snapshot, &mut target).unwrap();
        assert_eq!(
            before,
            generals_save::codec::encode(&capture(&target).unwrap()).unwrap()
        );
    }

    #[test]
    fn snapshot_round_trips_team_build_queue_and_timers() {
        let mut source = china_ai_logic();
        let factory = source
            .create_object(
                "ChinaTankBattleMaster",
                Team::China,
                Vec3::new(40.0, 0.0, 10.0),
            )
            .expect("factory");
        let dozer = source
            .create_object("ChinaDozer", Team::China, Vec3::new(8.0, 0.0, 8.0))
            .expect("dozer");
        let warehouse = source
            .create_object(
                "ChinaSupplyWarehouse",
                Team::China,
                Vec3::new(80.0, 0.0, 20.0),
            )
            .expect("warehouse");
        source.apply_ai_player_queue_persist(vec![AIPlayerQueuePersist {
            player_id: 1,
            team_queue: vec![AITeamQueuePersist {
                name: "China_TankSquad".into(),
                team_id: Some(7),
                work_orders: vec![AIWorkOrderPersist {
                    template_name: "ChinaTankBattleMaster".into(),
                    factory_id: Some(factory.0),
                    queued_count: 1,
                    num_completed: 1,
                    num_required: 3,
                    is_required: true,
                    priority: 50,
                    observed_unit_ids: Vec::new(),
                    is_resource_gatherer: false,
                    supply_center_id: None,
                }],
                priority_build: true,
                frame_started: 120,
                completed: false,
                execute_actions: true,
                sent_to_start_location: true,
                activated: false,
                reinforcement: false,
                reinforcement_id: None,
            }],
            team_ready_queue: vec![AITeamQueuePersist {
                name: "China_ReadyDozer".into(),
                team_id: Some(8),
                work_orders: vec![AIWorkOrderPersist {
                    template_name: "ChinaDozer".into(),
                    factory_id: None,
                    queued_count: 0,
                    num_completed: 1,
                    num_required: 1,
                    is_required: true,
                    priority: 10,
                    observed_unit_ids: Vec::new(),
                    is_resource_gatherer: false,
                    supply_center_id: None,
                }],
                priority_build: false,
                frame_started: 30,
                completed: true,
                execute_actions: false,
                sent_to_start_location: true,
                activated: true,
                reinforcement: false,
                reinforcement_id: None,
            }],
            next_building_time: 8.5,
            next_team_queue_time: 3.0,
            next_team_time: 11.0,
            team_seconds: 10.0,
            cur_front_base_defense: 3,
            cur_flank_base_defense: 2,
            cur_front_left_defense_angle: 0.5,
            cur_front_right_defense_angle: -0.25,
            cur_left_flank_left_defense_angle: 1.1,
            cur_left_flank_right_defense_angle: -1.2,
            cur_right_flank_left_defense_angle: 0.75,
            cur_right_flank_right_defense_angle: -0.8,
            last_update_time: 40.0,
            current_warehouse_id: Some(warehouse.0),
            repair_dozer: Some(dozer.0),
            repair_dozer_origin: [1.0, 0.0, 2.0],
            structures_to_repair: vec![factory.0],
            dozer_queued_for_repair: true,
            dozer_is_repairing: true,
            last_bridge_repair_time: 22.0,
            skillset_selector: 2,
            building_rebuild_counts: vec![2, 1, 0],
            building_destroyed_at_times: vec![Some(12.5), None, Some(3.0)],
            building_object_ids: vec![Some(factory.0), None, Some(dozer.0)],
            building_is_built: vec![true, false, false],
            building_is_priority: vec![false, true, false],
            general: Default::default(),
        }]);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot
                .ai_player_queue
                .as_ref()
                .is_some_and(|queue| !queue.owners.is_empty()),
            "typed AITQ continuation must be captured when AI queues are live"
        );

        let mut restored = china_ai_logic();
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let persisted = restored.capture_ai_player_queue_persist();
        let row = persisted
            .iter()
            .find(|row| row.player_id == 1)
            .expect("persisted row");
        assert_eq!(row.team_queue.len(), 1);
        assert_eq!(row.team_queue[0].name, "China_TankSquad");
        assert_eq!(row.team_queue[0].team_id, Some(7));
        assert!(row.team_queue[0].priority_build);
        assert_eq!(row.team_queue[0].work_orders.len(), 1);
        assert_eq!(row.team_queue[0].work_orders[0].num_completed, 1);
        assert_eq!(row.team_queue[0].work_orders[0].num_required, 3);
        assert_eq!(row.team_queue[0].work_orders[0].factory_id, Some(factory.0));
        assert_eq!(row.team_ready_queue.len(), 1);
        assert_eq!(row.team_ready_queue[0].name, "China_ReadyDozer");
        assert!(row.team_ready_queue[0].completed);
        assert!((row.next_building_time - 8.5).abs() < 1e-4);
        assert!((row.next_team_queue_time - 3.0).abs() < 1e-4);
        assert_eq!(row.cur_front_base_defense, 3);
        assert_eq!(row.cur_flank_base_defense, 2);
        assert!((row.cur_front_left_defense_angle - 0.5).abs() < 1e-4);
        assert!((row.cur_front_right_defense_angle + 0.25).abs() < 1e-4);
        assert!((row.cur_left_flank_left_defense_angle - 1.1).abs() < 1e-4);
        assert!((row.cur_left_flank_right_defense_angle + 1.2).abs() < 1e-4);
        assert!((row.cur_right_flank_left_defense_angle - 0.75).abs() < 1e-4);
        assert!((row.cur_right_flank_right_defense_angle + 0.8).abs() < 1e-4);
        assert!((row.next_team_time - 11.0).abs() < 1e-4);
        assert!((row.team_seconds - 10.0).abs() < 1e-4);
        assert_eq!(row.repair_dozer, Some(dozer.0));
        assert_eq!(row.current_warehouse_id, Some(warehouse.0));
        assert_eq!(row.structures_to_repair, vec![factory.0]);
        assert!(row.dozer_queued_for_repair);
        assert!(row.dozer_is_repairing);
        assert!((row.last_bridge_repair_time - 22.0).abs() < 1e-4);
        assert_eq!(row.skillset_selector, 2);
        assert!(row.building_rebuild_counts.len() >= 3);
        assert_eq!(&row.building_rebuild_counts[..3], &[2, 1, 0]);
        assert!(row.building_destroyed_at_times.len() >= 3);
        assert_eq!(
            &row.building_destroyed_at_times[..3],
            &[Some(12.5), None, Some(3.0)]
        );
        assert!(row.building_object_ids.len() >= 3);
        assert_eq!(
            &row.building_object_ids[..3],
            &[Some(factory.0), None, Some(dozer.0)]
        );
        assert!(row.building_is_built.len() >= 3);
        assert_eq!(&row.building_is_built[..3], &[true, false, false]);
        assert!(row.building_is_priority.len() >= 3);
        assert_eq!(&row.building_is_priority[..3], &[false, true, false]);
    }

    #[test]
    fn snapshot_round_trips_spent_rebuild_counts() {
        let mut source = china_ai_logic();
        let mut rows = source.capture_ai_player_queue_persist();
        {
            let row = rows
                .iter_mut()
                .find(|row| row.player_id == 1)
                .expect("china persist row");
            assert!(
                row.building_rebuild_counts.len() >= 2,
                "layout pads exist to spend rebuilds"
            );
            row.building_rebuild_counts[0] = 3;
            row.building_rebuild_counts[1] = 1;
        }
        source.apply_ai_player_queue_persist(rows);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = china_ai_logic();
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let row = restored
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("restored row");
        assert_eq!(row.building_rebuild_counts[0], 3);
        assert_eq!(row.building_rebuild_counts[1], 1);
        assert!(
            row.building_rebuild_counts
                .iter()
                .skip(2)
                .all(|count| *count == 0),
            "unspent pads stay at INI remaining"
        );
    }

    #[test]
    fn snapshot_round_trips_rebuild_delay_timestamps() {
        let mut source = china_ai_logic();
        let mut rows = source.capture_ai_player_queue_persist();
        {
            let row = rows
                .iter_mut()
                .find(|row| row.player_id == 1)
                .expect("china persist row");
            assert!(
                row.building_destroyed_at_times.len() >= 2,
                "layout pads exist to stamp rebuild delay"
            );
            row.building_destroyed_at_times[0] = Some(18.0);
            row.building_destroyed_at_times[1] = Some(4.5);
        }
        source.apply_ai_player_queue_persist(rows);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = china_ai_logic();
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let row = restored
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("restored row");
        assert_eq!(row.building_destroyed_at_times[0], Some(18.0));
        assert_eq!(row.building_destroyed_at_times[1], Some(4.5));
        assert!(
            row.building_destroyed_at_times
                .iter()
                .skip(2)
                .all(|stamp| stamp.is_none()),
            "unstamped pads stay without a rebuild-delay clock"
        );
    }

    #[test]
    fn snapshot_round_trips_build_list_object_binding() {
        let mut source = china_ai_logic();
        source.definitions.templates.insert(
            "ChinaPowerPlant".into(),
            ThingTemplate::new("ChinaPowerPlant"),
        );
        let plant = source
            .create_object("ChinaPowerPlant", Team::China, Vec3::new(-50.0, 0.0, 0.0))
            .expect("power plant");
        if let Some(object) = source.host_object_mut(plant) {
            object.status.under_construction = true;
        }
        let mut rows = source.capture_ai_player_queue_persist();
        {
            let row = rows
                .iter_mut()
                .find(|row| row.player_id == 1)
                .expect("china persist row");
            assert!(
                row.building_object_ids.len() >= 3,
                "layout pads exist to bind"
            );
            // China layout: [CC, Supply, Power, Barracks, Factory, Propaganda, Airfield]
            row.building_object_ids[2] = Some(plant.0);
            row.building_is_built[2] = false;
            row.building_is_priority[1] = true;
            row.building_is_built[0] = true;
        }
        source.apply_ai_player_queue_persist(rows);

        let builder = SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        let mut restored = china_ai_logic();
        restored.definitions.templates = source.definitions.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let row = restored
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("restored row");
        assert_eq!(row.building_object_ids[2], Some(plant.0));
        assert!(!row.building_is_built[2]);
        assert!(row.building_is_priority[1]);
        assert!(row.building_is_built[0]);
        assert!(
            restored
                .host_object(plant)
                .is_some_and(|object| object.status.under_construction),
            "scaffold status must survive so resume_interrupted_construction can find it"
        );
    }

    #[test]
    fn retain_drops_stale_pad_object_ids() {
        let mut logic = china_ai_logic();
        let mut rows = logic.capture_ai_player_queue_persist();
        {
            let row = rows.iter_mut().find(|row| row.player_id == 1).expect("row");
            row.building_object_ids[0] = Some(9999);
            row.building_is_built[0] = true;
        }
        logic.apply_ai_player_queue_persist(rows);
        let row = logic
            .capture_ai_player_queue_persist()
            .into_iter()
            .find(|row| row.player_id == 1)
            .expect("row");
        assert!(
            row.building_object_ids[0].is_none(),
            "missing world objects must not stay bound after retain"
        );
        assert!(
            !row.building_is_built[0],
            "stale binding must not keep is_built"
        );
    }
}
