//! Typed snapshots of PlayerList and TeamFactory state.

use crate::game_logic::host_upgrade_module_residuals::KindOfProductionCostChange;
use crate::game_logic::{GameLogic, ObjectId, Player, PlayerSideRole};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const MAX_ATTACKED_BY: usize = 16;
const MAX_GENERIC_SCRIPTS: usize = 16;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamRelPersist {
    pub team_id: u32,
    pub relationship: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayerRelPersist {
    pub player_index: i32,
    pub relationship: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KindOfChangePersist {
    pub kind_of_name: String,
    pub kind_of_bits: u128,
    pub percent: f32,
    pub refs: u32,
}

/// Rust owner metadata; separate from the original Player::xfer field layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct HostSideIdentityPersist {
    pub role: PlayerSideRole,
    pub authored_name: String,
    pub start_position: i32,
}

/// C++ `BattlePlanBonuses` block of `Player::xfer` (Player.cpp:4497-4503),
/// fields in xfer order: armorScalar, sightRangeScalar, bombardment,
/// holdTheLine, searchAndDestroy, validKindOf, invalidKindOf.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BattlePlanBonusesPersist {
    pub armor_scalar: f32,
    pub sight_range_scalar: f32,
    pub bombardment: i32,
    pub hold_the_line: i32,
    pub search_and_destroy: i32,
    pub valid_kind_of: u128,
    pub invalid_kind_of: u128,
}

impl From<generals_sim::battle_plan::BattlePlanBonuses> for BattlePlanBonusesPersist {
    fn from(bonus: generals_sim::battle_plan::BattlePlanBonuses) -> Self {
        Self {
            armor_scalar: bonus.armor_scalar,
            sight_range_scalar: bonus.sight_range_scalar,
            bombardment: bonus.bombardment,
            hold_the_line: bonus.hold_the_line,
            search_and_destroy: bonus.search_and_destroy,
            valid_kind_of: bonus.valid_kind_of,
            invalid_kind_of: bonus.invalid_kind_of,
        }
    }
}

impl From<BattlePlanBonusesPersist> for generals_sim::battle_plan::BattlePlanBonuses {
    fn from(persist: BattlePlanBonusesPersist) -> Self {
        Self {
            armor_scalar: persist.armor_scalar,
            sight_range_scalar: persist.sight_range_scalar,
            bombardment: persist.bombardment,
            hold_the_line: persist.hold_the_line,
            search_and_destroy: persist.search_and_destroy,
            valid_kind_of: persist.valid_kind_of,
            invalid_kind_of: persist.invalid_kind_of,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlayerRuntimePersist {
    pub player_id: u32,
    pub sciences: Vec<String>,
    pub sciences_disabled: Vec<String>,
    pub sciences_hidden: Vec<String>,
    pub team_relations: Vec<TeamRelPersist>,
    pub player_relations: Vec<PlayerRelPersist>,
    pub can_build_units: bool,
    pub can_build_base: bool,
    pub is_observer: bool,
    pub skill_points_modifier: f32,
    pub list_in_score_screen: bool,
    pub attacked_by: [bool; MAX_ATTACKED_BY],
    pub radar_count: i32,
    pub is_player_dead: bool,
    pub disable_proof_radar_count: i32,
    pub radar_disabled: bool,
    pub cash_bounty_percent: f32,
    pub kind_of_changes: Vec<KindOfChangePersist>,
    /// C++ Player::xfer battlePlanBonus presence bool + m_battlePlanBonuses
    /// block; None encodes the absent bool (Player.cpp:4481-4503).
    pub battle_plan_bonuses: Option<BattlePlanBonusesPersist>,
    /// C++ m_bombardBattlePlans / m_holdTheLineBattlePlans /
    /// m_searchAndDestroyBattlePlans, xfer'd in this order right after the
    /// bonus block and before m_unitsShouldHunt (Player.cpp:4505-4507).
    pub bombard_battle_plans: i32,
    pub hold_the_line_battle_plans: i32,
    pub search_and_destroy_battle_plans: i32,
    pub units_should_hunt: bool,
    pub current_selection: Vec<u32>,
    /// C++ Player::m_squads, each slot retaining its ordered ObjectID list.
    pub hotkey_squads: Vec<Vec<u32>>,
    pub did_preorder: bool,
    /// None for legacy/native-only rows; Some(-1) is explicit host authoring.
    pub host_alliance_team: Option<i32>,
    pub(crate) host_side_identity: Option<HostSideIdentityPersist>,
    pub host_default_team_id: Option<u32>,
    /// C++ ResourceGatheringManager.cpp:244 transfers both lists in registration order.
    pub supply_warehouses: Vec<ObjectId>,
    pub supply_centers: Vec<ObjectId>,
}

impl Default for PlayerRuntimePersist {
    fn default() -> Self {
        Self {
            player_id: 0,
            sciences: Vec::new(),
            sciences_disabled: Vec::new(),
            sciences_hidden: Vec::new(),
            team_relations: Vec::new(),
            player_relations: Vec::new(),
            can_build_units: true,
            can_build_base: true,
            is_observer: false,
            skill_points_modifier: 1.0,
            list_in_score_screen: true,
            attacked_by: [false; MAX_ATTACKED_BY],
            radar_count: 0,
            is_player_dead: false,
            disable_proof_radar_count: 0,
            radar_disabled: false,
            cash_bounty_percent: 0.0,
            kind_of_changes: Vec::new(),
            battle_plan_bonuses: None,
            bombard_battle_plans: 0,
            hold_the_line_battle_plans: 0,
            search_and_destroy_battle_plans: 0,
            units_should_hunt: false,
            current_selection: Vec::new(),
            hotkey_squads: vec![Vec::new(); 10],
            did_preorder: false,
            host_alliance_team: None,
            host_side_identity: None,
            host_default_team_id: None,
            supply_warehouses: Vec::new(),
            supply_centers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamRuntimePersist {
    pub team_name: String,
    pub team_id: u32,
    pub members: Vec<u32>,
    pub controller: Option<u32>,
    /// Session-local Object identity owned by this Team, not its prototype name.
    pub common_attack_target: Option<u32>,
    pub created: bool,
    pub active: bool,
    pub see_enemy: bool,
    pub prev_see_enemy: bool,
    pub was_idle: bool,
    pub destroy_threshold: i32,
    pub cur_units: i32,
    pub current_waypoint_id: u32,
    pub generic_script_attempts: Vec<bool>,
    pub recruitability_set: bool,
    pub recruitable: bool,
    pub state: String,
    pub entered_or_exited: bool,
    pub check_enemy_sighted: bool,
    pub team_relations: Vec<TeamRelPersist>,
    pub player_relations: Vec<PlayerRelPersist>,
}

impl Default for TeamRuntimePersist {
    fn default() -> Self {
        Self {
            team_name: String::new(),
            team_id: 0,
            members: Vec::new(),
            controller: None,
            common_attack_target: None,
            created: false,
            active: false,
            see_enemy: false,
            prev_see_enemy: false,
            was_idle: false,
            destroy_threshold: 0,
            cur_units: 0,
            current_waypoint_id: 0,
            generic_script_attempts: vec![true; MAX_GENERIC_SCRIPTS],
            recruitability_set: false,
            recruitable: false,
            state: String::new(),
            entered_or_exited: false,
            check_enemy_sighted: false,
            team_relations: Vec::new(),
            player_relations: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostStartingCashSource {
    GameInfo,
    Definitions(u32),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayersChunkPersist {
    pub players: Vec<PlayerRuntimePersist>,
    /// None on v1-v5: current wallets cannot recover initial GameInfo cash.
    pub host_starting_cash: Option<u32>,
    /// None on v1–v6: the historical capsule did not retain source provenance.
    pub host_starting_cash_source: Option<HostStartingCashSource>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamFactoryChunkPersist {
    pub unique_team_id: u32,
    pub teams: Vec<TeamRuntimePersist>,
    pub prototypes: Vec<TeamPrototypePersist>,
}

/// Leftover `TeamPrototype::xfer` v2 + `TeamTemplateInfo::xfer` v1 fields.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TeamPrototypePersist {
    pub team_name: String,
    pub attack_priority_name: String,
    pub production_priority: i32,
    pub prototype_id: u32,
    /// None uses the map definition, Some(None) records an explicitly unowned prototype.
    pub controller: Option<Option<u32>>,
    /// Index in the controlling Player's team list, present for an admitted owner.
    pub owner_order: Option<u32>,
    /// C++ `TeamPrototype::m_productionConditionAlwaysFalse` (Team.cpp:1195).
    pub production_condition_always_false: bool,
}

pub(super) fn relationship_from_i32(raw: i32) -> game_engine::common::game_common::Relationship {
    match raw {
        0 => game_engine::common::game_common::Relationship::Enemies,
        2 => game_engine::common::game_common::Relationship::Allies,
        _ => game_engine::common::game_common::Relationship::Neutral,
    }
}

fn relationship_to_i32(rel: game_engine::common::game_common::Relationship) -> i32 {
    match rel {
        game_engine::common::game_common::Relationship::Enemies => 0,
        game_engine::common::game_common::Relationship::Neutral => 1,
        game_engine::common::game_common::Relationship::Allies => 2,
    }
}

fn leftover_relationship_from_i32(raw: i32) -> game_engine::common::game_common::Relationship {
    relationship_from_i32(raw)
}

fn science_type_from_name(name: &str) -> game_engine::common::rts::ScienceType {
    if let Some(store) = game_engine::common::rts::get_science_store() {
        let science = store.get_science_from_internal_name(name);
        if science != game_engine::common::rts::SCIENCE_INVALID {
            return science;
        }
    }
    if let Some(science) = game_engine::common::ini::ini_science::get_science_store()
        .get_science_from_internal_name(name)
    {
        return science.0;
    }
    game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(name)
        as game_engine::common::rts::ScienceType
}

pub(super) fn capture_players_chunk(game_logic: &GameLogic) -> PlayersChunkPersist {
    let mut persist = PlayersChunkPersist {
        host_starting_cash: Some(game_logic.skirmish_rules().starting_cash),
        host_starting_cash_source: Some(game_logic.skirmish_rules().starting_cash_default.map_or(
            HostStartingCashSource::GameInfo,
            HostStartingCashSource::Definitions,
        )),
        ..Default::default()
    };
    // The battle-plan counters live only on the legacy PlayerList entries
    // keyed by the same index as the host player id.
    let engine_roster = game_logic.world_services.players().read().ok();
    for (id, player) in game_logic.get_players() {
        let mut slot = PlayerRuntimePersist {
            player_id: *id,
            ..Default::default()
        };
        slot.host_alliance_team = Some(player.alliance_team);
        slot.host_side_identity = Some(HostSideIdentityPersist {
            role: player.map_side.role,
            authored_name: player.map_side.map_player_name.clone(),
            start_position: player.start_position,
        });
        slot.host_default_team_id = player.default_team_id;
        slot.supply_warehouses = player.resource_gathering.get_supply_warehouses().to_vec();
        slot.supply_centers = player.resource_gathering.get_supply_centers().to_vec();
        slot.sciences = player.unlocked_sciences.iter().cloned().collect();
        slot.sciences_disabled = player.sciences_disabled.iter().cloned().collect();
        slot.sciences_hidden = player.sciences_hidden.iter().cloned().collect();
        slot.sciences.sort_unstable();
        slot.sciences_disabled.sort_unstable();
        slot.sciences_hidden.sort_unstable();
        slot.team_relations = player
            .team_relations
            .iter()
            .map(|(id, rel)| TeamRelPersist {
                team_id: *id,
                relationship: relationship_to_i32(*rel),
            })
            .collect();
        slot.player_relations = player
            .map_side
            .relations
            .iter()
            .map(|(other, rel)| PlayerRelPersist {
                player_index: *other as i32,
                relationship: relationship_to_i32(*rel),
            })
            .collect();
        slot.team_relations
            .sort_unstable_by_key(|entry| entry.team_id);
        slot.player_relations
            .sort_unstable_by_key(|entry| entry.player_index);
        slot.can_build_units = player.can_build_units;
        slot.can_build_base = player.can_build_base;
        slot.is_observer = player.is_observer;
        slot.skill_points_modifier = player.skill_points_modifier;
        slot.list_in_score_screen = true;
        slot.attacked_by = player.attacked_by;
        slot.radar_count = player.radar_count;
        slot.is_player_dead = !player.is_alive;
        slot.disable_proof_radar_count = player.disable_proof_radar_count;
        slot.radar_disabled = player.radar_disabled;
        slot.cash_bounty_percent = player.cash_bounty_percent;
        slot.kind_of_changes = player
            .kind_of_production_cost_changes
            .iter()
            .map(|entry| KindOfChangePersist {
                kind_of_name: if entry.kind_of.is_empty() {
                    "NONE".to_owned()
                } else {
                    entry.kind_of.clone()
                },
                kind_of_bits: entry.kind_of_bits,
                percent: entry.percent,
                refs: entry.ref_count,
            })
            .collect();
        slot.units_should_hunt = player.units_should_hunt;
        slot.current_selection = player.selected_objects.iter().map(|id| id.0).collect();
        slot.hotkey_squads = player
            .hotkey_squads
            .iter()
            .map(|squad| squad.iter().map(|id| id.0).collect())
            .collect();
        slot.did_preorder = player.did_preorder;
        if let Some(engine_player) = engine_roster
            .as_ref()
            .and_then(|roster| roster.get_player(*id as gamelogic::player::PlayerIndex))
        {
            if let Ok(guard) = engine_player.read() {
                let (bombard, hold_the_line, search_and_destroy, bonuses) =
                    guard.battle_plan_persist_state();
                slot.bombard_battle_plans = bombard;
                slot.hold_the_line_battle_plans = hold_the_line;
                slot.search_and_destroy_battle_plans = search_and_destroy;
                slot.battle_plan_bonuses = bonuses.map(BattlePlanBonusesPersist::from);
            }
        }
        persist.players.push(slot);
    }
    persist
        .players
        .sort_unstable_by_key(|player| player.player_id);
    persist
}

pub(super) fn capture_team_factory_chunk(
    team_factory: &gamelogic::team::TeamFactoryHandle,
) -> SaveLoadResult<TeamFactoryChunkPersist> {
    let factory = team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    let unique_team_id = factory.get_next_team_id();
    let mut teams = Vec::new();
    for team_arc in factory.instances().snapshot() {
        let team = team_arc
            .read()
            .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
        team.validate_creation_snapshot()
            .map_err(SaveLoadError::Corrupted)?;
        let mut generic_script_attempts = Vec::with_capacity(MAX_GENERIC_SCRIPTS);
        for i in 0..MAX_GENERIC_SCRIPTS {
            generic_script_attempts.push(team.should_attempt_generic_script(i));
        }
        teams.push(TeamRuntimePersist {
            team_name: team.get_name().to_string(),
            team_id: team.get_id(),
            members: team.get_members().to_vec(),
            controller: team.get_controlling_player_id(),
            common_attack_target: Some(team.receiving_common_target()).filter(|id| *id != 0),
            created: team.is_created(),
            active: team.is_active(),
            see_enemy: team.get_see_enemy(),
            prev_see_enemy: team.get_prev_see_enemy(),
            was_idle: team.get_was_idle(),
            destroy_threshold: team.get_destroy_threshold(),
            cur_units: team.get_cur_units_count(),
            current_waypoint_id: team.get_current_waypoint_id().unwrap_or(0),
            generic_script_attempts,
            recruitability_set: team.is_recruitability_set(),
            recruitable: team.is_recruitable(),
            state: team.get_state().to_string(),
            entered_or_exited: team.did_enter_or_exit(),
            check_enemy_sighted: team.get_check_enemy_sighted(),
            team_relations: team
                .team_relation_override_pairs()
                .into_iter()
                .map(|(team_id, relationship)| TeamRelPersist {
                    team_id,
                    relationship: relationship_to_i32(relationship),
                })
                .collect(),
            player_relations: team
                .player_relation_override_pairs()
                .into_iter()
                .map(|(player_index, relationship)| PlayerRelPersist {
                    player_index,
                    relationship: relationship_to_i32(relationship),
                })
                .collect(),
        });
    }
    let prototypes: Vec<TeamPrototypePersist> = factory
        .list_team_prototypes()
        .into_iter()
        .map(|proto| TeamPrototypePersist {
            team_name: proto.get_name().to_string(),
            prototype_id: proto.get_id(),
            attack_priority_name: proto.get_attack_priority_name().to_string(),
            production_priority: proto.get_production_priority(),
            controller: factory.admitted_prototype_controller(proto.get_name().as_str()),
            owner_order: factory
                .admitted_prototype_controller(proto.get_name().as_str())
                .flatten()
                .and_then(|controller| {
                    factory.player_prototype_order_index(controller, proto.get_name().as_str())
                }),
            production_condition_always_false: proto.production_condition_always_false(),
        })
        .collect();
    Ok(TeamFactoryChunkPersist {
        unique_team_id,
        teams,
        prototypes,
    })
}

pub(super) fn apply_player_to_live(game_logic: &mut GameLogic, persist: &PlayerRuntimePersist) {
    let Some(player) = game_logic.get_player_mut(persist.player_id) else {
        return;
    };
    player.team_relations = persist
        .team_relations
        .iter()
        .map(|relation| {
            (
                relation.team_id,
                relationship_from_i32(relation.relationship),
            )
        })
        .collect();
    if let Some(alliance) = persist.host_alliance_team {
        player.alliance_team = alliance;
    }
    if let Some(identity) = &persist.host_side_identity {
        player.map_side.role = identity.role;
        player.map_side.map_player_name = identity.authored_name.clone();
        player.start_position = identity.start_position;
    }
    player.default_team_id = persist.host_default_team_id;
    player.resource_gathering =
        generals_sim::resource_gathering::ResourceGatheringManager::from_docks(
            persist.supply_warehouses.clone(),
            persist.supply_centers.clone(),
        );
    player.sciences_disabled = persist.sciences_disabled.iter().cloned().collect();
    player.sciences_hidden = persist.sciences_hidden.iter().cloned().collect();
    for name in &persist.sciences {
        player.unlocked_sciences.insert(name.clone());
    }
    for rel in &persist.player_relations {
        if rel.player_index >= 0 {
            player.map_side.relations.insert(
                rel.player_index as u32,
                relationship_from_i32(rel.relationship),
            );
        }
    }
    player.can_build_units = persist.can_build_units;
    player.can_build_base = persist.can_build_base;
    player.is_observer = persist.is_observer;
    player.skill_points_modifier = persist.skill_points_modifier;
    player.attacked_by = persist.attacked_by;
    player.radar_count = persist.radar_count;
    player.is_alive = !persist.is_player_dead;
    player.disable_proof_radar_count = persist.disable_proof_radar_count;
    player.radar_disabled = persist.radar_disabled;
    player.cash_bounty_percent = persist.cash_bounty_percent;
    player.units_should_hunt = persist.units_should_hunt;
    player.selected_objects = persist
        .current_selection
        .iter()
        .copied()
        .map(ObjectId)
        .collect();
    if persist.hotkey_squads.len() == Player::HOTKEY_SQUAD_COUNT {
        player.replace_hotkey_squads(std::array::from_fn(|slot| {
            persist.hotkey_squads[slot]
                .iter()
                .copied()
                .map(ObjectId)
                .collect()
        }));
    }
    player.did_preorder = persist.did_preorder;

    // Player::xfer appends each saved list entry. Adding a new contribution
    // instead would coalesce equal rows and change their unsigned refcounts.
    player.kind_of_production_cost_changes = persist
        .kind_of_changes
        .iter()
        .map(|entry| {
            use game_engine::common::system::kind_of::KindOfMask;

            let name = entry.kind_of_name.trim();
            let mut bits = entry.kind_of_bits;
            if bits == 0 && !name.eq_ignore_ascii_case("NONE") {
                bits = name
                    .split_whitespace()
                    .filter_map(KindOfMask::from_string)
                    .fold(0, |mask, flag| mask | flag.bits());
            }
            let kind_of = if bits != 0 {
                String::new()
            } else if name.is_empty() || name.eq_ignore_ascii_case("NONE") {
                "NONE".to_owned()
            } else {
                entry.kind_of_name.clone()
            };
            KindOfProductionCostChange {
                kind_of_bits: bits,
                kind_of,
                percent: entry.percent,
                ref_count: entry.refs,
            }
        })
        .collect();

    // Player.cpp:4481-4507 — the counters and bonus block live only on the
    // legacy PlayerList entry sharing this host id. Xfer moves the numbers
    // alone; object scalars re-apply through the normal object restore paths.
    if let Ok(roster) = game_logic.world_services.players().read() {
        if let Some(engine_player) =
            roster.get_player(persist.player_id as gamelogic::player::PlayerIndex)
        {
            if let Ok(mut guard) = engine_player.write() {
                guard.restore_battle_plan_persist_state(
                    persist.bombard_battle_plans,
                    persist.hold_the_line_battle_plans,
                    persist.search_and_destroy_battle_plans,
                    persist.battle_plan_bonuses.map(generals_sim::battle_plan::BattlePlanBonuses::from),
                );
            }
        }
    }
}

fn validate_team_factory_restore(
    factory: &gamelogic::team::TeamFactory,
    persist: &TeamFactoryChunkPersist,
) -> SaveLoadResult<()> {
    // Validate every saved identity and sibling owner before changing the
    // receiving candidate. Sibling Team records must agree with their shared prototype owner.
    let mut prototype_names = std::collections::HashSet::new();
    let mut owner_indices: std::collections::HashMap<u32, Vec<u32>> =
        std::collections::HashMap::new();
    for proto_persist in &persist.prototypes {
        if !prototype_names.insert(proto_persist.team_name.as_str()) {
            return Err(SaveLoadError::Corrupted(format!(
                "Saved prototype {} occurs more than once",
                proto_persist.team_name
            )));
        }
        let prototype = factory
            .find_team_prototype(&proto_persist.team_name)
            .ok_or_else(|| {
                SaveLoadError::Corrupted(format!(
                    "Saved prototype {} is absent from the loaded map",
                    proto_persist.team_name
                ))
            })?;
        if proto_persist.prototype_id != prototype.get_id() {
            return Err(SaveLoadError::Corrupted(
                "Saved prototype ID does not match map definition".into(),
            ));
        }
        for sibling in persist
            .teams
            .iter()
            .filter(|team| team.team_name == proto_persist.team_name)
        {
            if proto_persist
                .controller
                .is_some_and(|owner| sibling.controller != owner)
            {
                return Err(SaveLoadError::Corrupted(format!(
                    "Saved sibling Team owners disagree for prototype {}",
                    proto_persist.team_name
                )));
            }
        }
        if let Some(order_index) = proto_persist.owner_order {
            let Some(Some(controller)) = proto_persist.controller else {
                return Err(SaveLoadError::Corrupted(format!(
                    "Saved owner order has no controller for prototype {}",
                    proto_persist.team_name
                )));
            };
            owner_indices
                .entry(controller)
                .or_default()
                .push(order_index);
        } else if proto_persist.controller.flatten().is_some() {
            return Err(SaveLoadError::Corrupted(format!(
                "Saved owner order is missing for prototype {}",
                proto_persist.team_name
            )));
        }
    }
    for indices in owner_indices.values_mut() {
        indices.sort_unstable();
        if indices
            .iter()
            .enumerate()
            .any(|(expected, actual)| u32::try_from(expected).ok() != Some(*actual))
        {
            return Err(SaveLoadError::Corrupted(
                "Saved Player team visitation order has duplicate or missing indices".into(),
            ));
        }
    }
    Ok(())
}

pub(super) fn apply_teams_to_leftover(
    team_factory: &gamelogic::team::TeamFactoryHandle,
    persist: &TeamFactoryChunkPersist,
) -> SaveLoadResult<()> {
    team_factory
        .with_read_without_flushing(|factory| validate_team_factory_restore(factory, persist))
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))??;

    let mut factory = team_factory
        .lock()
        .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
    factory.set_next_team_id(persist.unique_team_id);
    for proto_persist in &persist.prototypes {
        let prototype = factory
            .find_team_prototype(&proto_persist.team_name)
            .ok_or_else(|| {
                SaveLoadError::Corrupted(format!(
                    "Saved prototype {} is absent from the loaded map",
                    proto_persist.team_name
                ))
            })?;
        if proto_persist.prototype_id != prototype.get_id() {
            return Err(SaveLoadError::Corrupted(
                "Saved prototype ID does not match map definition".into(),
            ));
        }
        let mut updated = (*prototype).clone();
        updated.set_attack_priority_name(proto_persist.attack_priority_name.clone().into());
        updated.set_production_priority(proto_persist.production_priority);
        updated
            .set_production_condition_always_false(proto_persist.production_condition_always_false);
        factory.replace_team_prototype(updated);
        if let Some(controller) = proto_persist.controller
            && !factory.restore_prototype_controller(&proto_persist.team_name, controller)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "Saved controller owner refers to absent prototype {}",
                proto_persist.team_name
            )));
        }
    }
    factory
        .restore_prototype_admission_order(
            &persist
                .prototypes
                .iter()
                .map(|prototype| prototype.team_name.clone())
                .collect::<Vec<_>>(),
        )
        .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
    let owner_order = persist
        .prototypes
        .iter()
        .filter_map(|prototype| {
            Some((
                prototype.team_name.clone(),
                prototype.controller.flatten()?,
                prototype.owner_order?,
            ))
        })
        .collect::<Vec<_>>();
    if !factory.restore_player_prototype_orders(&owner_order) {
        return Err(SaveLoadError::Corrupted(
            "Saved Player team visitation order does not match map definitions".into(),
        ));
    }
    for team_persist in &persist.teams {
        let team_arc = factory
            .restore_owned_team_instance(
                &team_persist.team_name,
                team_persist.team_id,
                team_persist.controller,
            )
            .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
        let mut team = team_arc
            .write()
            .map_err(|e| SaveLoadError::Corrupted(e.to_string()))?;
        team.set_receiving_common_target(team_persist.common_attack_target.unwrap_or(0));
        let waypoint = if team_persist.current_waypoint_id == 0 {
            None
        } else {
            Some(team_persist.current_waypoint_id)
        };
        team.restore_save_script_state(
            team_persist.created,
            team_persist.active,
            team_persist.see_enemy,
            team_persist.prev_see_enemy,
            team_persist.was_idle,
            team_persist.destroy_threshold,
            team_persist.cur_units,
            waypoint,
            &team_persist.generic_script_attempts,
            team_persist.recruitability_set,
            team_persist.recruitable,
            &team_persist.state,
        );
        team.restore_save_edge_flags(
            team_persist.entered_or_exited,
            team_persist.check_enemy_sighted,
        );
        for relation in &team_persist.team_relations {
            team.set_override_team_relationship(
                relation.team_id,
                leftover_relationship_from_i32(relation.relationship),
            );
        }
        for rel in &team_persist.player_relations {
            team.set_override_player_relationship(
                rel.player_index,
                leftover_relationship_from_i32(rel.relationship),
            );
        }
    }
    // CPP Team.cpp:1249 keeps an existing instance in place; a missing
    // instance is constructed/prepended in saved visitation order. Do not
    // sort, reverse or relink that resulting live list.
    factory.set_next_team_id(persist.unique_team_id);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Player, Team};

    use super::super::player_team_chunks::{PlayerTeamChunks, apply_pending, stamp_from_live};

    #[test]
    fn players_and_team_factory_chunks_round_trip_sciences_relations_and_script_latches() {
        let mut players = PlayersChunkPersist {
            host_starting_cash: Some(17_321),
            host_starting_cash_source: Some(HostStartingCashSource::Definitions(10_000)),
            ..PlayersChunkPersist::default()
        };
        let mut player = PlayerRuntimePersist {
            player_id: 1,
            sciences_disabled: vec!["SCIENCE_PaladinTank".into()],
            sciences_hidden: vec!["SCIENCE_StealthFighter".into()],
            can_build_units: false,
            radar_disabled: true,
            skill_points_modifier: 1.5,
            cash_bounty_percent: 0.2,
            units_should_hunt: true,
            current_selection: vec![11, 22],
            hotkey_squads: vec![
                vec![31, 32],
                vec![],
                vec![44],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
                vec![],
            ],
            did_preorder: true,
            ..PlayerRuntimePersist::default()
        };
        player.team_relations.push(TeamRelPersist {
            team_id: 7,
            relationship: 2,
        });
        player.attacked_by[2] = true;
        players.players.push(player);

        let mut teams = TeamFactoryChunkPersist {
            unique_team_id: 12,
            teams: vec![TeamRuntimePersist {
                team_name: "HuntWave".into(),
                team_id: 4,
                members: Vec::new(),
                controller: Some(2),
                created: false,
                active: true,
                see_enemy: true,
                prev_see_enemy: true,
                was_idle: false,
                destroy_threshold: -1,
                cur_units: 2,
                current_waypoint_id: 9,
                common_attack_target: None,
                generic_script_attempts: vec![false; MAX_GENERIC_SCRIPTS],
                recruitability_set: true,
                recruitable: false,
                state: "Attacking".into(),
                entered_or_exited: true,
                check_enemy_sighted: true,
                team_relations: vec![TeamRelPersist {
                    team_id: 8,
                    relationship: 1,
                }],
                player_relations: vec![PlayerRelPersist {
                    player_index: 2,
                    relationship: 2,
                }],
            }],
            prototypes: vec![TeamPrototypePersist {
                team_name: "HuntWave".into(),
                attack_priority_name: "PrioritySetA".into(),
                production_priority: 42,
                prototype_id: 2,
                controller: Some(Some(2)),
                owner_order: Some(0),
                production_condition_always_false: false,
            }],
        };
        teams.teams[0].generic_script_attempts[0] = true;

        let chunks = PlayerTeamChunks {
            players: Some(players.clone()),
            teams: Some(teams.clone()),
        };

        let bytes = generals_save::codec::encode(&chunks).unwrap();
        let decoded: PlayerTeamChunks = generals_save::codec::decode_exact(&bytes).unwrap();
        let parsed_players = decoded.players.unwrap();
        assert_eq!(parsed_players.host_starting_cash, Some(17_321));
        assert_eq!(
            parsed_players.host_starting_cash_source,
            Some(HostStartingCashSource::Definitions(10_000))
        );
        assert_eq!(
            parsed_players.players[0].sciences_disabled,
            ["SCIENCE_PaladinTank"]
        );
        assert_eq!(
            parsed_players.players[0].sciences_hidden,
            ["SCIENCE_StealthFighter"]
        );
        assert!(!parsed_players.players[0].can_build_units);
        assert!(parsed_players.players[0].radar_disabled);
        assert!((parsed_players.players[0].skill_points_modifier - 1.5).abs() < f32::EPSILON);
        assert_eq!(parsed_players.players[0].team_relations[0].team_id, 7);
        assert!(parsed_players.players[0].attacked_by[2]);
        assert!(parsed_players.players[0].units_should_hunt);
        assert_eq!(parsed_players.players[0].current_selection, [11, 22]);
        assert_eq!(parsed_players.players[0].hotkey_squads[0], [31, 32]);
        assert_eq!(parsed_players.players[0].hotkey_squads[2], [44]);
        assert!(parsed_players.players[0].did_preorder);

        let parsed_teams = decoded.teams.unwrap();
        assert_eq!(parsed_teams.unique_team_id, 12);
        assert!(!parsed_teams.teams[0].created);
        assert_eq!(parsed_teams.teams[0].destroy_threshold, -1);
        assert!(parsed_teams.teams[0].see_enemy);
        assert_eq!(parsed_teams.teams[0].current_waypoint_id, 9);
        assert_eq!(parsed_teams.teams[0].state, "Attacking");
        assert_eq!(parsed_teams.teams[0].team_relations[0].team_id, 8);
        assert_eq!(parsed_teams.teams[0].team_relations[0].relationship, 1);
        assert_eq!(parsed_teams.teams[0].player_relations[0].player_index, 2);
        assert_eq!(parsed_teams.teams[0].player_relations[0].relationship, 2);
        assert!(parsed_teams.teams[0].entered_or_exited);
        assert!(parsed_teams.teams[0].check_enemy_sighted);
        assert_eq!(parsed_teams.prototypes[0].team_name, "HuntWave");
        assert_eq!(
            parsed_teams.prototypes[0].attack_priority_name,
            "PrioritySetA"
        );
        assert_eq!(parsed_teams.prototypes[0].production_priority, 42);
        assert_eq!(parsed_teams.prototypes[0].controller, Some(Some(2)));
        assert_eq!(parsed_teams.prototypes[0].owner_order, Some(0));
        assert_eq!(parsed_teams.prototypes[0].prototype_id, 2);
        let _ = parsed_players;
    }

    #[test]
    fn conflicting_sibling_owners_are_rejected_before_factory_mutation() {
        let factory_handle = gamelogic::team::TeamFactoryHandle::new();
        let original_priority;
        let original_next_id;
        let prototype_id;
        let team_ids;
        {
            let mut factory = factory_handle.lock().unwrap();
            factory.init_team_owned("Shared".into(), "Owner".into(), false, None, Some(1));
            team_ids = [(); 2].map(|()| {
                factory
                    .create_inactive_team("Shared")
                    .unwrap()
                    .read()
                    .unwrap()
                    .get_id()
            });
            prototype_id = factory.find_team_prototype("Shared").unwrap().get_id();
            original_priority = factory
                .find_team_prototype("Shared")
                .unwrap()
                .get_production_priority();
            original_next_id = factory.get_next_team_id();
        }

        let persist = TeamFactoryChunkPersist {
            unique_team_id: 99,
            teams: vec![
                TeamRuntimePersist {
                    team_name: "Shared".into(),
                    team_id: team_ids[0],
                    controller: Some(2),
                    ..TeamRuntimePersist::default()
                },
                TeamRuntimePersist {
                    team_name: "Shared".into(),
                    team_id: team_ids[1],
                    controller: Some(3),
                    ..TeamRuntimePersist::default()
                },
            ],
            prototypes: vec![TeamPrototypePersist {
                team_name: "Shared".into(),
                attack_priority_name: "must-not-apply".into(),
                production_priority: 77,
                prototype_id,
                controller: Some(Some(2)),
                owner_order: Some(0),
                production_condition_always_false: false,
            }],
        };

        assert!(apply_teams_to_leftover(&factory_handle, &persist).is_err());
        let factory = factory_handle.lock().unwrap();
        let prototype = factory.find_team_prototype("Shared").unwrap();
        assert_eq!(prototype.get_production_priority(), original_priority);
        assert_ne!(
            prototype.get_attack_priority_name().as_str(),
            "must-not-apply"
        );
        assert_eq!(factory.get_next_team_id(), original_next_id);
        assert_eq!(
            factory.admitted_prototype_controller("Shared"),
            Some(Some(1))
        );
    }

    #[test]
    fn restore_keeps_factory_order_and_restores_player_visitation_order() {
        let factory_handle = gamelogic::team::TeamFactoryHandle::new();
        let factory_order;
        let prototype_ids;
        {
            let mut factory = factory_handle.lock().unwrap();
            factory.init_team_owned("Alpha".into(), "Owner".into(), false, None, Some(1));
            factory.init_team_owned("Beta".into(), "Receiver".into(), false, None, Some(2));
            factory.init_team_owned("Gamma".into(), "Receiver".into(), false, None, Some(2));
            factory_order = factory.prototype_names();
            prototype_ids = ["Alpha", "Beta", "Gamma"]
                .map(|name| factory.find_team_prototype(name).unwrap().get_id());
        }
        let persist = TeamFactoryChunkPersist {
            prototypes: vec![
                TeamPrototypePersist {
                    team_name: "Alpha".into(),
                    prototype_id: prototype_ids[0],
                    controller: Some(Some(2)),
                    owner_order: Some(1),
                    ..TeamPrototypePersist::default()
                },
                TeamPrototypePersist {
                    team_name: "Beta".into(),
                    prototype_id: prototype_ids[1],
                    controller: Some(Some(2)),
                    owner_order: Some(0),
                    ..TeamPrototypePersist::default()
                },
                TeamPrototypePersist {
                    team_name: "Gamma".into(),
                    prototype_id: prototype_ids[2],
                    controller: Some(Some(2)),
                    owner_order: Some(2),
                    ..TeamPrototypePersist::default()
                },
            ],
            ..TeamFactoryChunkPersist::default()
        };

        apply_teams_to_leftover(&factory_handle, &persist).expect("restore prototype orders");
        let factory = factory_handle.lock().unwrap();
        assert_eq!(factory.prototype_names(), factory_order);
        assert_eq!(
            factory
                .owned_team_prototypes_for_controller(2)
                .iter()
                .map(|prototype| prototype.get_name().to_string())
                .collect::<Vec<_>>(),
            ["Beta", "Alpha", "Gamma"]
        );
    }

    #[test]
    fn stamp_and_apply_restore_live_science_hide_and_team_relation() {
        let mut logic = GameLogic::new();
        let mut usa = Player::new(1, Team::USA, "USA", true);
        usa.set_science_availability("SCIENCE_PaladinTank", "Hidden");
        usa.set_team_relationship_override(
            42,
            game_engine::common::game_common::Relationship::Allies,
        );
        usa.can_build_units = false;
        usa.radar_disabled = true;
        usa.set_attacked_by_at(3, 0);
        usa.units_should_hunt = true;
        usa.selected_objects = vec![ObjectId(11), ObjectId(22)];
        usa.did_preorder = true;
        logic.add_player(usa);

        let chunks = stamp_from_live(&logic).expect("capture owner");

        let mut loaded = GameLogic::new();
        loaded.add_player(Player::new(1, Team::USA, "USA", true));
        apply_pending(&mut loaded, &chunks).expect("restore owned chunks");

        let player = loaded.get_player(1).expect("player");
        assert!(player.is_science_hidden("SCIENCE_PaladinTank"));
        assert_eq!(
            player.team_relationship_override(42),
            Some(game_engine::common::game_common::Relationship::Allies)
        );
        assert!(!player.can_build_units);
        assert!(player.radar_disabled);
        assert!(player.get_attacked_by(3));
        assert!(player.units_should_hunt);
        assert_eq!(player.selected_objects, vec![ObjectId(11), ObjectId(22)]);
        assert!(player.did_preorder);
    }

    #[test]
    fn team_prototype_always_false_latch_round_trips_through_factory_chunk() {
        // hq-7oe2r / C++ Team.cpp:1195 — m_productionConditionAlwaysFalse.
        let source = GameLogic::new();
        let mut destination = GameLogic::new();
        {
            let mut factory = source.team_factory.lock().expect("source factory");
            let mut prototype = generals_sim::team::TeamPrototype::new("AlwaysFalseTeam".into());
            prototype.set_id(91);
            prototype.set_production_condition_always_false(true);
            factory.replace_team_prototype(prototype);
        }
        {
            let mut factory = destination.team_factory.lock().expect("dest factory");
            let mut prototype = generals_sim::team::TeamPrototype::new("AlwaysFalseTeam".into());
            prototype.set_id(91);
            prototype.set_production_condition_always_false(false);
            factory.replace_team_prototype(prototype);
        }

        let chunks = stamp_from_live(&source).expect("capture");
        let bytes = generals_save::codec::encode(&chunks).unwrap();
        let decoded: PlayerTeamChunks = generals_save::codec::decode_exact(&bytes).unwrap();
        let parsed = decoded.teams.unwrap();
        assert!(
            parsed.prototypes[0].production_condition_always_false,
            "typed record carries the production latch"
        );

        apply_pending(
            &mut destination,
            &PlayerTeamChunks {
                players: None,
                teams: Some(parsed),
            },
        )
        .expect("restore");
        let dest = destination.team_factory.lock().expect("dest");
        assert!(
            dest.find_team_prototype("AlwaysFalseTeam")
                .expect("proto")
                .production_condition_always_false()
        );
        let src = source.team_factory.lock().expect("src");
        assert!(
            src.find_team_prototype("AlwaysFalseTeam")
                .expect("proto")
                .production_condition_always_false(),
            "peer source unchanged"
        );
    }

    #[test]
    fn team_factory_snapshot_captures_and_restores_the_world_owned_factory() {
        let source = GameLogic::new();
        let mut destination = GameLogic::new();

        for (factory_handle, priority, active) in [
            (&source.team_factory, 42, true),
            (&destination.team_factory, 3, false),
        ] {
            let mut factory = factory_handle.lock().expect("world team factory");
            let mut prototype = generals_sim::team::TeamPrototype::new("SnapshotTeam".into());
            prototype.set_production_priority(priority);
            factory.replace_team_prototype(prototype);
            let team = factory
                .create_inactive_team("SnapshotTeam")
                .expect("snapshot team instance");
            let mut team = team.write().expect("snapshot team");
            if active {
                team.set_active();
            }
            team.set_state(game_engine::common::ascii_string::AsciiString::from(
                "SourceState",
            ));
        }

        let chunks = stamp_from_live(&source).expect("capture owner");
        let bytes = generals_save::codec::encode(&chunks).unwrap();
        let decoded: PlayerTeamChunks = generals_save::codec::decode_exact(&bytes).unwrap();
        let parsed = decoded.teams.unwrap();
        assert_eq!(parsed.prototypes[0].production_priority, 42);
        assert_eq!(parsed.teams[0].state, "SourceState");
        let source_team_id = parsed.teams[0].team_id;

        let chunks = PlayerTeamChunks {
            players: None,
            teams: Some(parsed),
        };
        apply_pending(&mut destination, &chunks).expect("restore owning factory");

        let source_factory = source.team_factory.lock().expect("source factory");
        assert_eq!(
            source_factory
                .find_team_prototype("SnapshotTeam")
                .expect("source prototype")
                .get_production_priority(),
            42,
            "restoring another world must not mutate the source factory"
        );
        let destination_factory = destination
            .team_factory
            .lock()
            .expect("destination factory");
        assert_eq!(
            destination_factory
                .find_team_prototype("SnapshotTeam")
                .expect("destination prototype")
                .get_production_priority(),
            42
        );
        let restored = destination_factory
            .instances()
            .find_by_id(source_team_id)
            .expect("destination team instance");
        let restored = restored.read().expect("restored team");
        assert!(restored.is_active());
        assert_eq!(restored.get_state().to_string(), "SourceState");
    }

    #[test]
    fn battle_plan_counters_and_bonuses_round_trip_through_players_chunk() {
        use std::sync::{Arc, RwLock};

        let bonuses = generals_sim::battle_plan::BattlePlanBonuses {
            armor_scalar: 1.5,
            sight_range_scalar: 1.25,
            bombardment: 1,
            hold_the_line: 0,
            search_and_destroy: 1,
            valid_kind_of: 0x12,
            invalid_kind_of: 0x34,
        };

        let mut source = GameLogic::new();
        source.add_player(Player::new(1, Team::USA, "USA", true));
        let engine = Arc::new(RwLock::new(gamelogic::player::Player::new(1)));
        engine
            .write()
            .unwrap()
            .restore_battle_plan_persist_state(2, 1, 3, Some(bonuses));
        source
            .world_services
            .players()
            .write()
            .unwrap()
            .add_player(engine);

        let chunks = stamp_from_live(&source).expect("capture owner");
        let bytes = generals_save::codec::encode(&chunks).unwrap();
        let decoded: PlayerTeamChunks = generals_save::codec::decode_exact(&bytes).unwrap();
        let parsed = decoded.players.clone().expect("players chunk");
        assert_eq!(parsed.players[0].bombard_battle_plans, 2);
        assert_eq!(parsed.players[0].hold_the_line_battle_plans, 1);
        assert_eq!(parsed.players[0].search_and_destroy_battle_plans, 3);
        assert_eq!(
            parsed.players[0].battle_plan_bonuses,
            Some(BattlePlanBonusesPersist::from(bonuses))
        );

        let mut loaded = GameLogic::new();
        loaded.add_player(Player::new(1, Team::USA, "USA", true));
        loaded
            .world_services
            .players()
            .write()
            .unwrap()
            .add_player(Arc::new(RwLock::new(gamelogic::player::Player::new(1))));
        apply_pending(&mut loaded, &decoded).expect("restore owned chunks");

        let roster = loaded.world_services.players().read().unwrap();
        let engine = roster.get_player(1).expect("engine player");
        let guard = engine.read().unwrap();
        let (bombard, hold_the_line, search_and_destroy, restored) =
            guard.battle_plan_persist_state();
        assert_eq!((bombard, hold_the_line, search_and_destroy), (2, 1, 3));
        assert_eq!(guard.get_num_battle_plans_active(), 6);
        assert_eq!(restored, Some(bonuses));
    }
}
