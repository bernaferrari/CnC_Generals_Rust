//! AI Integration Module
//!
//! This module provides the integration layer between the enhanced AI systems
//! and the existing GameLogic framework, ensuring seamless interoperation
//! between modern Rust AI components and legacy systems.
//!
//! Author: Created by Claude for AI system integration

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};

use crate::common::KindOf;
use crate::common::ObjectID;
use crate::common::types::{Coord3D, Real};
use crate::object::registry::OBJECT_REGISTRY;
use crate::player::{GameDifficulty, player_list};
use crate::system::game_logic::get_game_logic;
use crate::terrain::get_terrain_logic;

use super::{AiError, the_ai};

/// Minimal no-op stub replacing the deleted `ai_player::AIPlayer`.
#[derive(Debug)]
pub struct AIPlayer {
    player_id: u32,
    difficulty: GameDifficulty,
    skillset_selector: i32,
    team_seconds: Real,
    team_delay: u32,
    build_delay: u32,
    structures_to_repair: [Option<ObjectID>; 2],
    structures_in_queue: i32,
}

impl AIPlayer {
    pub fn new(player_id: u32) -> Self {
        Self {
            player_id,
            difficulty: GameDifficulty::Normal,
            skillset_selector: -1,
            team_seconds: 0.0,
            team_delay: 0,
            build_delay: 0,
            structures_to_repair: [None; 2],
            structures_in_queue: 0,
        }
    }

    pub fn update(&mut self) -> Result<(), AiError> {
        Ok(())
    }

    pub fn new_map(&mut self) {}

    pub fn set_ai_difficulty(&mut self, difficulty: GameDifficulty) {
        self.difficulty = difficulty;
    }

    pub fn get_ai_difficulty(&self) -> GameDifficulty {
        self.difficulty
    }

    pub fn select_skillset(&mut self, skillset: i32) {
        self.skillset_selector = skillset;
    }

    pub fn set_team_delay_seconds(&mut self, delay: Real) {
        self.team_seconds = delay.max(0.0);
    }

    pub fn get_build_delay(&self) -> u32 {
        self.build_delay
    }

    pub fn get_team_delay(&self) -> u32 {
        self.team_delay
    }

    pub fn set_build_delay_frames(&mut self, frames: u32) {
        self.build_delay = frames;
    }

    pub fn set_team_delay_frames(&mut self, frames: u32) {
        self.team_delay = frames;
    }

    pub fn get_base_center(&self) -> Option<Coord3D> {
        None
    }

    pub fn build_ai_base_defense(&mut self, _flank: bool) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_ai_base_defense_structure(
        &mut self,
        _structure_name: &str,
        _flank: bool,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_ai_building(&mut self, _building_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_ai_team(
        &mut self,
        _team_name: &str,
        _priority_build: bool,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn recruit_specific_ai_team(
        &mut self,
        _team_name: &str,
        _recruit_radius: Real,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_by_supplies(
        &mut self,
        _minimum_cash: i32,
        _building_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_upgrade(&mut self, _upgrade_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_building_near_location(
        &mut self,
        _building_name: &str,
        _location: Coord3D,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_building_nearest_team(
        &mut self,
        _thing_name: &str,
        _team_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn repair_structure(&mut self, structure_id: ObjectID) -> Result<(), AiError> {
        let count = self.structures_in_queue as usize;
        if self.structures_to_repair[..count]
            .iter()
            .any(|s| *s == Some(structure_id))
            || count >= self.structures_to_repair.len()
        {
            return Ok(());
        }
        self.structures_to_repair[count] = Some(structure_id);
        self.structures_in_queue += 1;
        Ok(())
    }

    pub fn on_structure_produced(
        &mut self,
        _factory_id: ObjectID,
        _structure_id: ObjectID,
    ) -> Result<(), AiError> {
        self.team_delay = 0;
        self.build_delay = 0;
        Ok(())
    }

    pub fn is_supply_source_safe(&self, _min_supplies: i32) -> bool {
        true
    }

    pub fn is_supply_source_attacked(&mut self) -> bool {
        false
    }

    pub fn guard_supply_center(
        &mut self,
        _team_name: &str,
        _min_supplies: i32,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn calc_closest_construction_zone_near_base(
        &self,
        _template_name: &str,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub fn calc_closest_construction_zone_location(
        &self,
        _template_name: &str,
        _location: &Coord3D,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub fn compute_superweapon_target(
        &self,
        _power_template: &str,
        _weapon_radius: Real,
        _player_index: i32,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub fn ai_pre_team_destroy(&mut self, _deleted: &Arc<RwLock<crate::team::Team>>) {}

    pub fn capture_continuation(&self) -> generals_sim::ai_player_snapshot::AiPlayerContinuation {
        generals_sim::ai_player_snapshot::AiPlayerContinuation {
            player_id: self.player_id,
            building_teams: Vec::new(),
            ready_teams: Vec::new(),
            ready_to_build_team: false,
            ready_to_build_structure: false,
            team_timer: 0,
            structure_timer: 0,
            build_delay: self.build_delay,
            team_delay: self.team_delay,
            team_seconds_bits: self.team_seconds.to_bits(),
            current_warehouse_id: None,
            frame_last_building_built: 0,
            difficulty: self.difficulty as i32,
            skillset_selector: self.skillset_selector,
            base_center_bits: [0; 3],
            base_center_set: false,
            base_radius_bits: 0.0_f32.to_bits(),
            structures_to_repair: self.structures_to_repair.to_vec(),
            repair_dozer: None,
            structures_in_queue: self.structures_in_queue,
            dozer_queued_for_repair: false,
            dozer_is_repairing: false,
            bridge_timer: 0,
        }
    }
}

/// Minimal no-op stub replacing the deleted `skirmish_player::AISkirmishPlayer`.
#[derive(Debug)]
pub struct AISkirmishPlayer {
    base: AIPlayer,
}

impl AISkirmishPlayer {
    pub fn new(player_id: u32) -> Self {
        Self {
            base: AIPlayer::new(player_id),
        }
    }

    pub fn update(&mut self) {}

    pub fn new_map(&mut self) {}

    pub fn set_ai_difficulty(&mut self, difficulty: GameDifficulty) {
        self.base.set_ai_difficulty(difficulty);
    }

    pub fn get_ai_difficulty(&self) -> GameDifficulty {
        self.base.get_ai_difficulty()
    }

    pub fn select_skillset(&mut self, skillset: i32) {
        self.base.select_skillset(skillset);
    }

    pub fn set_team_delay_seconds(&mut self, delay_seconds: f32) {
        self.base.set_team_delay_seconds(delay_seconds);
    }

    pub fn get_base_center(&self) -> Option<Coord3D> {
        None
    }

    pub fn build_base_defense(&mut self, _flank: bool) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_base_defense_structure(
        &mut self,
        _structure_name: &str,
        _flank: bool,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_building(&mut self, _building_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_ai_team_by_name(&mut self, _team_name: &str, _priority_build: bool) {}

    pub fn recruit_specific_ai_team_by_name(&mut self, _team_name: &str, _recruit_radius: f32) {}

    pub fn build_by_supplies(
        &mut self,
        _minimum_cash: i32,
        _building_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_upgrade(&mut self, _upgrade_name: &str) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_building_near_location(
        &mut self,
        _building_name: &str,
        _location: Coord3D,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn build_specific_building_nearest_team(
        &mut self,
        _thing_name: &str,
        _team_name: &str,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn repair_structure(&mut self, structure_id: ObjectID) -> Result<(), AiError> {
        self.base.repair_structure(structure_id)
    }

    pub fn check_bridges(
        &mut self,
        _unit: &Arc<RwLock<crate::object::Object>>,
        _start_waypoint_id: crate::common::WaypointID,
    ) -> bool {
        false
    }

    pub fn on_structure_produced(
        &mut self,
        factory_id: ObjectID,
        structure_id: ObjectID,
    ) -> Result<(), AiError> {
        self.base.on_structure_produced(factory_id, structure_id)
    }

    pub fn is_supply_source_safe(&self, _min_supplies: i32) -> bool {
        true
    }

    pub fn is_supply_source_attacked(&mut self) -> bool {
        false
    }

    pub fn guard_supply_center(
        &mut self,
        _team_name: &str,
        _min_supplies: i32,
    ) -> Result<(), AiError> {
        Ok(())
    }

    pub fn get_ai_enemy(&mut self) -> Option<Arc<RwLock<crate::player::Player>>> {
        None
    }

    pub fn calc_closest_construction_zone_near_base(
        &self,
        _template_name: &str,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub fn calc_closest_construction_zone_location(
        &self,
        _template_name: &str,
        _location: &Coord3D,
    ) -> Result<Option<Coord3D>, AiError> {
        Ok(None)
    }

    pub fn compute_superweapon_target(
        &mut self,
        _power: &crate::object::special_power_template::SpecialPowerTemplate,
        _pos: &mut Coord3D,
        _player_index: i32,
        _weapon_radius: f32,
    ) -> bool {
        false
    }

    pub fn ai_pre_team_destroy(&mut self, _deleted: &Arc<RwLock<crate::team::Team>>) {}
}

/// Wave 285: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

pub enum IntegratedAiPlayer {
    Standard(AIPlayer),
    Skirmish(AISkirmishPlayer),
}

/// Register an obstacle through the receiving world's AI runtime. Unlike the
/// compatibility manager method below, this never resolves `the_ai()` or an
/// active EngineStores scope.
pub(crate) fn notify_object_created_for_owner(
    owner: &crate::system::engine_stores::EngineStores,
    object: &crate::object::Object,
    is_obstacle: bool,
) -> Result<(), AiError> {
    // The receiving GameLogic has already admitted this exact object. Do not
    // validate it by ID through the process-wide compatibility registry: a
    // peer world may own another object with the same ID there.
    if !is_obstacle {
        return Ok(());
    }

    let ai = owner.ai().read().map_err(|_| AiError::NoPathfinder)?;
    let pathfinder = ai.pathfinder().ok_or(AiError::NoPathfinder)?;
    let mut pathfinder = pathfinder.write().map_err(|_| AiError::NoPathfinder)?;
    pathfinder.create_wall_from_object(object);
    Ok(())
}

impl IntegratedAiPlayer {
    pub fn update(&mut self) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => player.update(),
            IntegratedAiPlayer::Skirmish(player) => {
                player.update();
                Ok(())
            }
        }
    }

    pub fn set_difficulty(&mut self, difficulty: GameDifficulty) {
        match self {
            IntegratedAiPlayer::Standard(player) => player.set_ai_difficulty(difficulty),
            IntegratedAiPlayer::Skirmish(player) => player.set_ai_difficulty(difficulty),
        }
    }

    pub fn select_skillset(&mut self, skillset: i32) {
        match self {
            IntegratedAiPlayer::Standard(player) => player.select_skillset(skillset),
            IntegratedAiPlayer::Skirmish(player) => player.select_skillset(skillset),
        }
    }

    pub fn set_team_delay_seconds(&mut self, delay_seconds: f32) {
        match self {
            IntegratedAiPlayer::Standard(player) => player.set_team_delay_seconds(delay_seconds),
            IntegratedAiPlayer::Skirmish(player) => player.set_team_delay_seconds(delay_seconds),
        }
    }

    pub fn build_base_defense(&mut self, flank: bool) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => player.build_ai_base_defense(flank),
            IntegratedAiPlayer::Skirmish(player) => player.build_base_defense(flank),
        }
    }

    pub fn build_base_defense_structure(
        &mut self,
        structure_name: &str,
        flank: bool,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_ai_base_defense_structure(structure_name, flank)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_base_defense_structure(structure_name, flank)
            }
        }
    }

    pub fn build_specific_building(&mut self, building_name: &str) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_ai_building(building_name)
            }
            IntegratedAiPlayer::Skirmish(player) => player.build_specific_building(building_name),
        }
    }

    pub fn build_specific_ai_team(
        &mut self,
        team_name: &str,
        priority_build: bool,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_ai_team(team_name, priority_build)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_specific_ai_team_by_name(team_name, priority_build);
                Ok(())
            }
        }
    }

    pub fn recruit_specific_ai_team(
        &mut self,
        team_name: &str,
        recruit_radius: Real,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.recruit_specific_ai_team(team_name, recruit_radius)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.recruit_specific_ai_team_by_name(team_name, recruit_radius);
                Ok(())
            }
        }
    }

    pub fn build_by_supplies(
        &mut self,
        minimum_cash: i32,
        building_name: &str,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_by_supplies(minimum_cash, building_name)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_by_supplies(minimum_cash, building_name)
            }
        }
    }

    pub fn build_upgrade(&mut self, upgrade_name: &str) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => player.build_upgrade(upgrade_name),
            IntegratedAiPlayer::Skirmish(player) => player.build_upgrade(upgrade_name),
        }
    }

    pub fn build_specific_building_near_location(
        &mut self,
        building_name: &str,
        location: Coord3D,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_building_near_location(building_name, location)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_specific_building_near_location(building_name, location)
            }
        }
    }

    pub fn repair_structure(&mut self, structure_id: ObjectID) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => player.repair_structure(structure_id),
            IntegratedAiPlayer::Skirmish(player) => player.repair_structure(structure_id),
        }
    }

    /// C++ Player::checkBridges → AISkirmishPlayer::checkBridges (solo AI returns false).
    pub fn check_bridges(
        &mut self,
        unit: &Arc<RwLock<crate::object::Object>>,
        start_waypoint_id: crate::common::WaypointID,
    ) -> bool {
        match self {
            IntegratedAiPlayer::Standard(_) => false,
            IntegratedAiPlayer::Skirmish(player) => player.check_bridges(unit, start_waypoint_id),
        }
    }

    pub fn on_structure_produced(
        &mut self,
        factory_id: ObjectID,
        structure_id: ObjectID,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.on_structure_produced(factory_id, structure_id)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.on_structure_produced(factory_id, structure_id)
            }
        }
    }

    pub fn is_supply_source_safe(&self, min_supplies: i32) -> bool {
        match self {
            IntegratedAiPlayer::Standard(player) => player.is_supply_source_safe(min_supplies),
            IntegratedAiPlayer::Skirmish(player) => player.is_supply_source_safe(min_supplies),
        }
    }

    pub fn is_supply_source_attacked(&mut self) -> bool {
        match self {
            IntegratedAiPlayer::Standard(player) => player.is_supply_source_attacked(),
            IntegratedAiPlayer::Skirmish(player) => player.is_supply_source_attacked(),
        }
    }

    /// C++ `Player::guardSupplyCenter` → `AIPlayer::guardSupplyCenter`.
    pub fn guard_supply_center(
        &mut self,
        team_name: &str,
        min_supplies: i32,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.guard_supply_center(team_name, min_supplies)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.guard_supply_center(team_name, min_supplies)
            }
        }
    }

    pub fn new_map(&mut self) {
        match self {
            IntegratedAiPlayer::Standard(player) => player.new_map(),
            IntegratedAiPlayer::Skirmish(player) => player.new_map(),
        }
    }

    pub fn is_skirmish_ai(&self) -> bool {
        matches!(self, IntegratedAiPlayer::Skirmish(_))
    }

    pub fn get_ai_difficulty(&self) -> GameDifficulty {
        match self {
            IntegratedAiPlayer::Standard(player) => player.get_ai_difficulty(),
            IntegratedAiPlayer::Skirmish(player) => player.get_ai_difficulty(),
        }
    }

    pub fn get_ai_enemy_index(&mut self) -> Option<i32> {
        match self {
            IntegratedAiPlayer::Standard(_) => None,
            IntegratedAiPlayer::Skirmish(player) => player
                .get_ai_enemy()
                .and_then(|arc| arc.read().ok().map(|guard| guard.get_player_index() as i32)),
        }
    }

    pub fn build_specific_building_nearest_team(
        &mut self,
        thing_name: &str,
        team_id: i32,
    ) -> Result<(), AiError> {
        let team_name = team_id.to_string();
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_building_nearest_team(thing_name, &team_name)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_specific_building_nearest_team(thing_name, &team_name)
            }
        }
    }

    /// C++ `AIPlayer::buildSpecificBuildingNearestTeam` by team instance name.
    pub fn build_specific_building_nearest_team_by_name(
        &mut self,
        thing_name: &str,
        team_name: &str,
    ) -> Result<(), AiError> {
        match self {
            IntegratedAiPlayer::Standard(player) => {
                player.build_specific_building_nearest_team(thing_name, team_name)
            }
            IntegratedAiPlayer::Skirmish(player) => {
                player.build_specific_building_nearest_team(thing_name, team_name)
            }
        }
    }

    pub fn calc_closest_construction_zone(&self, template_name: &str) -> Option<Coord3D> {
        match self {
            IntegratedAiPlayer::Standard(player) => player
                .calc_closest_construction_zone_near_base(template_name)
                .ok()
                .flatten(),
            IntegratedAiPlayer::Skirmish(player) => player
                .calc_closest_construction_zone_near_base(template_name)
                .ok()
                .flatten(),
        }
    }

    /// C++ `Player::calcClosestConstructionZoneLocation(template, &location)`.
    pub fn calc_closest_construction_zone_at(
        &self,
        template_name: &str,
        location: &Coord3D,
    ) -> Option<Coord3D> {
        match self {
            IntegratedAiPlayer::Standard(player) => player
                .calc_closest_construction_zone_location(template_name, location)
                .ok()
                .flatten(),
            IntegratedAiPlayer::Skirmish(player) => player
                .calc_closest_construction_zone_location(template_name, location)
                .ok()
                .flatten(),
        }
    }
}

/// Per-player AI controllers (C++ `Player::m_ai`) plus the Common
/// `AIPlayerInterface` bridges handed to `Player::set_ai`.
pub struct AiIntegrationManager {
    /// AI players by player ID (C++-faithful player controllers)
    ai_players: BTreeMap<u32, IntegratedAiPlayer>,
    /// Common `AIPlayerInterface` handles kept alive for Player::set_ai.
    player_interfaces: HashMap<u32, Arc<AiPlayerBridge>>,
}

impl AiIntegrationManager {
    pub fn new() -> Self {
        Self {
            ai_players: BTreeMap::new(),
            player_interfaces: HashMap::new(),
        }
    }

    /// Drop every AI player and bridge.
    pub fn initialize(&mut self) -> Result<(), AiError> {
        self.ai_players.clear();
        self.player_interfaces.clear();
        log::info!("AI Integration Manager initialized");
        Ok(())
    }

    /// Create enhanced AI player for given player
    pub fn create_ai_player(&mut self, player_id: u32) -> Result<(), AiError> {
        player_list()
            .read()
            .ok()
            .and_then(|list| {
                list.get_player(player_id as crate::player::PlayerIndex)
                    .cloned()
            })
            .ok_or(AiError::InvalidObject)?;

        let is_skirmish = get_game_logic()
            .lock()
            .map(|logic| logic.is_in_skirmish_game())
            .unwrap_or(false);

        let ai_player = if is_skirmish {
            IntegratedAiPlayer::Skirmish(AISkirmishPlayer::new(player_id))
        } else {
            IntegratedAiPlayer::Standard(AIPlayer::new(player_id))
        };
        self.ai_players.insert(player_id, ai_player);
        self.attach_player_interface(player_id);

        log::info!("Created AI player for player {}", player_id);
        Ok(())
    }

    fn insert_ai_player(&mut self, player_id: u32, is_skirmish: bool) {
        let ai_player = if is_skirmish {
            IntegratedAiPlayer::Skirmish(AISkirmishPlayer::new(player_id))
        } else {
            IntegratedAiPlayer::Standard(AIPlayer::new(player_id))
        };
        self.ai_players.insert(player_id, ai_player);
        self.attach_player_interface(player_id);
    }

    pub fn ensure_ai_player(&mut self, player_id: u32, is_skirmish: bool) {
        if !self.ai_players.contains_key(&player_id) {
            self.insert_ai_player(player_id, is_skirmish);
        }
    }

    pub fn has_ai_player(&self, player_id: u32) -> bool {
        self.ai_players.contains_key(&player_id)
    }

    fn attach_player_interface(&mut self, player_id: u32) {
        let bridge = Arc::new(AiPlayerBridge { player_id });
        self.player_interfaces.insert(player_id, bridge.clone());
    }

    fn with_player_mut<R>(
        &mut self,
        player_id: u32,
        f: impl FnOnce(&mut IntegratedAiPlayer) -> R,
    ) -> Option<R> {
        self.ai_players.get_mut(&player_id).map(f)
    }

    fn with_player<R>(
        &self,
        player_id: u32,
        f: impl FnOnce(&IntegratedAiPlayer) -> R,
    ) -> Option<R> {
        self.ai_players.get(&player_id).map(f)
    }

    /// Set AI player difficulty
    pub fn set_ai_player_difficulty(
        &mut self,
        player_id: u32,
        difficulty: GameDifficulty,
    ) -> Result<(), AiError> {
        if let Some(ai_player) = self.ai_players.get_mut(&player_id) {
            ai_player.set_difficulty(difficulty);
            Ok(())
        } else {
            Err(AiError::InvalidObject)
        }
    }

    pub fn with_ai_player_mut<F, R>(&mut self, player_id: u32, f: F) -> Option<R>
    where
        F: FnOnce(&mut IntegratedAiPlayer) -> R,
    {
        let ai_player = self.ai_players.get_mut(&player_id)?;
        Some(f(ai_player))
    }

    pub fn with_ai_player<F, R>(&self, player_id: u32, f: F) -> Option<R>
    where
        F: FnOnce(&IntegratedAiPlayer) -> R,
    {
        let ai_player = self.ai_players.get(&player_id)?;
        Some(f(ai_player))
    }

    /// Notify AI players about a new map load.
    pub fn new_map(&mut self) -> Result<(), AiError> {
        for ai_player in self.ai_players.values_mut() {
            match ai_player {
                IntegratedAiPlayer::Standard(player) => player.new_map(),
                IntegratedAiPlayer::Skirmish(player) => player.new_map(),
            }
        }

        let ai_store = the_ai();
        if let Ok(ai_guard) = ai_store.read() {
            if let Some(pathfinder) = ai_guard.pathfinder() {
                if let Ok(mut pf) = pathfinder.write() {
                    if let Ok(terrain) = get_terrain_logic().read() {
                        pf.rebuild_from_terrain(&terrain);
                    }

                    // Host path: empty dual-world registry residual.
                    if OBJECT_REGISTRY.is_empty() {
                        return Ok(());
                    }
                    for obj_id in OBJECT_REGISTRY.get_all_object_ids() {
                        let obj_arc = match OBJECT_REGISTRY.get_object(obj_id) {
                            Some(v) => v,
                            None => continue,
                        };
                        let Ok(obj_guard) = obj_arc.read() else {
                            continue;
                        };
                        if obj_guard.is_kind_of(KindOf::Structure)
                            || obj_guard.is_kind_of(KindOf::Building)
                            || obj_guard.is_kind_of(KindOf::Bridge)
                            || obj_guard.is_kind_of(KindOf::Barrier)
                        {
                            pf.create_wall_from_object(&obj_guard);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Add object to pathfinding map as obstacle
    pub fn add_pathfinding_obstacle(
        &self,
        object_id: ObjectID,
        positions: &[Coord3D],
        is_fence: bool,
    ) -> Result<(), AiError> {
        let ai_store = the_ai();
        let Some(ai) = ai_store.read().ok() else {
            return Err(AiError::NoPathfinder);
        };
        let Some(pathfinder) = ai.pathfinder() else {
            return Err(AiError::NoPathfinder);
        };
        let pathfinder_lock = pathfinder.write();
        if let Ok(mut pf) = pathfinder_lock {
            pf.add_object_to_map(object_id, positions, is_fence);
            Ok(())
        } else {
            Err(AiError::NoPathfinder)
        }
    }

    /// Remove object from pathfinding map
    pub fn remove_pathfinding_obstacle(
        &self,
        object_id: ObjectID,
        positions: &[Coord3D],
    ) -> Result<(), AiError> {
        let ai_store = the_ai();
        let Some(ai) = ai_store.read().ok() else {
            return Err(AiError::NoPathfinder);
        };
        let Some(pathfinder) = ai.pathfinder() else {
            return Err(AiError::NoPathfinder);
        };
        let pathfinder_lock = pathfinder.write();
        if let Ok(mut pf) = pathfinder_lock {
            pf.remove_object_from_map(object_id, positions);
            Ok(())
        } else {
            Err(AiError::NoPathfinder)
        }
    }

    /// Register a newly created obstacle with the pathfinder.
    ///
    /// Preserves the former adapter's admission check: an AI-controlled
    /// object that is not in the shared object registry is rejected before
    /// any pathfinder work (that check used to be a side effect of building
    /// a per-object state machine nothing ever ran or read).
    pub fn notify_object_created(
        &mut self,
        object_id: ObjectID,
        position: Coord3D,
        is_ai_controlled: bool,
        is_obstacle: bool,
    ) -> Result<(), AiError> {
        if is_ai_controlled
            && (dual_world_registry_unavailable()
                || OBJECT_REGISTRY.get_object(object_id).is_none())
        {
            return Err(AiError::InvalidObject);
        }

        if is_obstacle {
            let ai_store = the_ai();
            if let Ok(ai_guard) = ai_store.read() {
                if let Some(pathfinder) = ai_guard.pathfinder() {
                    if let Ok(mut pf) = pathfinder.write() {
                        if OBJECT_REGISTRY
                            .with_object(object_id, |obj_guard| {
                                pf.create_wall_from_object(obj_guard);
                            })
                            .is_some()
                        {
                            return Ok(());
                        }
                    }
                }
            }
            let positions = vec![position];
            self.add_pathfinding_obstacle(object_id, &positions, false)?;
        }

        Ok(())
    }

    // Internal helper methods

    /// Update all AI players in player-index order (C++ `PlayerList::update`
    /// walks `m_players[0..count]`, each `Player::update` driving its `m_ai`).
    fn update_ai_players(&mut self) -> Result<(), AiError> {
        for (player_id, ai_player) in &mut self.ai_players {
            if let Err(e) = ai_player.update() {
                log::warn!("Failed to update AI player {}: {:?}", player_id, e);
            }
        }
        Ok(())
    }

    /// Update AI players without running sensing/decision pipelines.
    pub fn update_ai_players_only(&mut self) -> Result<(), AiError> {
        self.update_ai_players()
    }

    // Helper methods removed - functionality moved to public interface

    /// Get number of active AI players
    pub fn get_ai_player_count(&self) -> usize {
        self.ai_players.len()
    }
}

/// The published world's AI integration slot.
fn ai_integration_slot() -> Arc<RwLock<Option<AiIntegrationManager>>> {
    Arc::clone(&crate::system::engine_stores::active_services().logic_managers().ai_integration)
}

/// Replace the singleton for isolated legacy construction-callback fixtures.
#[cfg(test)]
pub(crate) fn replace_ai_integration_for_world_boundary(
    next: Option<AiIntegrationManager>,
) -> Option<AiIntegrationManager> {
    let slot = ai_integration_slot();
    let mut manager = crate::write_or_recover(&slot);
    std::mem::replace(&mut *manager, next)
}

/// Initialize global AI integration manager
pub fn initialize_ai_integration() -> Result<(), AiError> {
    let slot = ai_integration_slot();
    let mut manager_guard = crate::write_or_recover(&slot);
    let mut manager = AiIntegrationManager::new();
    manager.initialize()?;
    *manager_guard = Some(manager);

    log::info!("AI Integration Manager initialized globally");
    Ok(())
}

/// Get reference to global AI integration manager
pub fn with_ai_integration<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&AiIntegrationManager) -> R,
{
    crate::read_or_recover(&ai_integration_slot()).as_ref().map(f)
}

/// Get mutable reference to global AI integration manager
pub fn with_ai_integration_mut<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut AiIntegrationManager) -> R,
{
    crate::write_or_recover(&ai_integration_slot()).as_mut().map(f)
}

/// Handle that implements Common `AIPlayerInterface` by forwarding into the
/// live GameLogic AI player owned by `AiIntegrationManager`.
#[derive(Debug)]
pub struct AiPlayerBridge {
    player_id: u32,
}

fn to_common_difficulty(
    difficulty: GameDifficulty,
) -> game_engine::common::rts::player::GameDifficulty {
    use game_engine::common::rts::player::GameDifficulty as CommonDifficulty;
    match difficulty {
        GameDifficulty::Easy => CommonDifficulty::Easy,
        GameDifficulty::Normal => CommonDifficulty::Normal,
        GameDifficulty::Hard => CommonDifficulty::Hard,
    }
}

impl game_engine::common::rts::player::AIPlayerInterface for AiPlayerBridge {
    fn new_map(&self) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| player.new_map())
        });
    }

    fn is_skirmish_ai(&self) -> bool {
        with_ai_integration(|mgr| {
            mgr.with_player(self.player_id, |player| player.is_skirmish_ai())
                .unwrap_or(false)
        })
        .unwrap_or(false)
    }

    fn get_ai_enemy(&self) -> Option<i32> {
        with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| player.get_ai_enemy_index())
                .flatten()
        })
        .flatten()
    }

    fn get_ai_difficulty(&self) -> game_engine::common::rts::player::GameDifficulty {
        with_ai_integration(|mgr| {
            mgr.with_player(self.player_id, |player| {
                to_common_difficulty(player.get_ai_difficulty())
            })
            .unwrap_or(game_engine::common::rts::player::GameDifficulty::Normal)
        })
        .unwrap_or(game_engine::common::rts::player::GameDifficulty::Normal)
    }

    fn build_specific_ai_team(&self, team_name: &str, priority: bool) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_specific_ai_team(team_name, priority);
            })
        });
    }

    fn build_ai_base_defense(&self, flank: bool) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_base_defense(flank);
            })
        });
    }

    fn build_ai_base_defense_structure(&self, thing_name: &str, flank: bool) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_base_defense_structure(thing_name, flank);
            })
        });
    }

    fn build_specific_ai_building(&self, thing_name: &str) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_specific_building(thing_name);
            })
        });
    }

    fn build_by_supplies(&self, minimum_cash: i32, thing_name: &str) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_by_supplies(minimum_cash, thing_name);
            })
        });
    }

    fn build_specific_building_nearest_team(&self, thing_name: &str, team_id: i32) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_specific_building_nearest_team(thing_name, team_id);
            })
        });
    }

    fn build_upgrade(&self, upgrade_name: &str) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.build_upgrade(upgrade_name);
            })
        });
    }

    fn recruit_specific_ai_team(&self, team_name: &str, recruit_radius: f32) {
        let _ = with_ai_integration_mut(|mgr| {
            mgr.with_player_mut(self.player_id, |player| {
                let _ = player.recruit_specific_ai_team(team_name, recruit_radius);
            })
        });
    }

    fn calc_closest_construction_zone(
        &self,
        template_name: &str,
    ) -> Option<game_engine::common::rts::player::Coord3D> {
        with_ai_integration(|mgr| {
            mgr.with_player(self.player_id, |player| {
                player
                    .calc_closest_construction_zone(template_name)
                    .map(|p| game_engine::common::rts::player::Coord3D {
                        x: p.x,
                        y: p.y,
                        z: p.z,
                    })
            })
            .flatten()
        })
        .flatten()
    }
}

