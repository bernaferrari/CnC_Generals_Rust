//! COMPLETE GAME INITIALIZATION FLOW
//!
//! Master orchestration module that ties together all initialization components based on:
//! - /GeneralsMD/Code/GameEngine/Source/GameLogic/GameLogic.cpp (startNewGame)
//! - /GeneralsMD/Code/GameEngine/Source/Common/GameEngine.cpp (init/reset)
//!
//! This module provides the complete game initialization flow from map loading
//! through player setup to game start.

use super::game_start::{GameStartSequence, ScriptResult};
use super::map_loader::{Coord3D, MapCache, MapLoader};
use super::engine_stores::{EngineStores, WorldServices};
use super::player_init::{Difficulty, PlayerInitializer, PlayerList, make_player_template};
use super::victory_conditions::{VictoryConditions, VictoryType};
use crate::ai::integration::{initialize_ai_integration, with_ai_integration_mut};
use crate::common::well_known_keys::{
    key_multiplayer_start_index, key_player_allies, key_player_color, key_player_display_name,
    key_player_enemies, key_player_faction, key_player_is_human, key_player_is_preorder,
    key_player_is_skirmish, key_player_name, key_player_night_color, key_player_start_money,
    key_skirmish_difficulty, key_team_all_clear_script, key_team_enemy_sighted_script,
    key_team_generic_script_hook, key_team_is_singleton, key_team_name, key_team_on_create_script,
    key_team_on_destroyed_script, key_team_on_idle_script, key_team_on_unit_destroyed_script,
    key_team_owner, key_team_production_condition,
};
use crate::common::{AsciiString, Color, Dict, Relationship};
use crate::player::{
    GameDifficulty as LogicGameDifficulty, Player as LogicPlayer, PlayerList as LogicPlayerList,
    PlayerType as LogicPlayerType, ThePlayerList,
};
use crate::team::MAX_GENERIC_SCRIPTS;
use crate::team::get_team_factory;
use game_engine::System::get_game_state;
use game_engine::common::ini::ini::{INI, INILoadType};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::resource_manager::get_resource_manager;
use game_engine::common::rts::player_template::{PlayerTemplate, get_player_template_store};
use game_engine::common::system::file::FileAccess;
use game_engine::common::system::file_system::get_file_system;

use generals_sim::scripting::chunk_codec::ScriptListReadInfo;
use generals_sim::sides::{STANDARD_SKIRMISH_SCRIPTS, SidesList};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, RwLock};

pub(crate) const LOAD_PROGRESS_START: i32 = 0;
const LOAD_PROGRESS_POST_PARTICLE_INI_LOAD: i32 = LOAD_PROGRESS_START + 1;
const LOAD_PROGRESS_POST_LOAD_MAP: i32 = LOAD_PROGRESS_POST_PARTICLE_INI_LOAD + 1;
const LOAD_PROGRESS_SIDE_POPULATION: i32 = LOAD_PROGRESS_POST_LOAD_MAP + 1;
const LOAD_PROGRESS_POST_SIDE_LIST_INIT: i32 =
    LOAD_PROGRESS_SIDE_POPULATION + 1 + super::map_loader::MAX_SLOTS as i32;
const LOAD_PROGRESS_POST_PLAYER_LIST_RESET: i32 = LOAD_PROGRESS_POST_SIDE_LIST_INIT + 1;
const LOAD_PROGRESS_POST_SCRIPT_ENGINE_NEW_MAP: i32 = LOAD_PROGRESS_POST_PLAYER_LIST_RESET + 1;
const LOAD_PROGRESS_POST_STARTING_CAMERA: i32 = 92;
const LOAD_PROGRESS_POST_STARTING_CAMERA_2: i32 = LOAD_PROGRESS_POST_STARTING_CAMERA + 1;
pub(crate) const LOAD_PROGRESS_END: i32 = 100;

#[cfg(test)]
thread_local! {
    static START_NEW_GAME_REQUEST_AT_INIT_ENTRY: std::cell::Cell<bool> =
        std::cell::Cell::new(false);
}

/// Game mode enumeration
/// Matches C++ GameMode from GameLogic
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    SinglePlayer,
    Skirmish,
    Multiplayer,
    Replay,
    ShellMap,
}

/// Difficulty setting for AI
/// Matches C++ difficulty levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameDifficulty {
    Easy,
    Normal,
    Hard,
    Brutal,
}

impl From<GameDifficulty> for Difficulty {
    fn from(diff: GameDifficulty) -> Self {
        match diff {
            GameDifficulty::Easy => Difficulty::Easy,
            GameDifficulty::Normal => Difficulty::Normal,
            GameDifficulty::Hard => Difficulty::Hard,
            GameDifficulty::Brutal => Difficulty::Brutal,
        }
    }
}

fn skirmish_difficulty_from_int(value: i32) -> Option<Difficulty> {
    match value {
        0 => Some(Difficulty::Easy),
        1 => Some(Difficulty::Normal),
        2 => Some(Difficulty::Hard),
        3 => Some(Difficulty::Brutal),
        _ => None,
    }
}

/// C++ `TheGlobalData->m_defaultStartingCash` (Player.cpp:433).
/// Lobby/map cash is applied separately after Player::init when set.
pub fn default_starting_cash() -> u32 {
    game_engine::common::ini::get_global_data()
        .map(|data| data.read().default_starting_cash.max(0) as u32)
        .filter(|&cash| cash > 0)
        .unwrap_or(0)
}

/// Game initialization parameters
/// Encapsulates all configuration needed to start a game
pub struct GameInitParams {
    pub map_path: String,
    pub game_mode: GameMode,
    pub difficulty: GameDifficulty,
    pub num_players: usize,
    pub player_templates: Vec<PlayerTemplate>,
    pub victory_type: VictoryType,
    pub fog_of_war_enabled: bool,
    pub starting_resources: u32,
    pub ai_script: String,
}

#[derive(Debug, Clone)]
struct PlayerMeta {
    is_skirmish: bool,
    is_preorder: bool,
    mp_start_index: i32,
    skirmish_difficulty: Option<Difficulty>,
}

impl Default for GameInitParams {
    fn default() -> Self {
        Self {
            map_path: String::new(),
            game_mode: GameMode::Skirmish,
            difficulty: GameDifficulty::Normal,
            num_players: 2,
            player_templates: Vec::new(),
            victory_type: VictoryType::default(),
            fog_of_war_enabled: true,
            starting_resources: 10000,
            ai_script: "DefaultAI".to_string(),
        }
    }
}

/// Complete game state after initialization
pub struct GameState {
    pub map_loader: MapLoader,
    pub player_list: PlayerList,
    pub start_sequence: GameStartSequence,
    pub victory_conditions: VictoryConditions,
    pub game_mode: GameMode,
    pub is_initialized: bool,
}

impl GameState {
    pub fn new() -> Self {
        Self {
            map_loader: MapLoader::new(),
            player_list: PlayerList::new(),
            start_sequence: GameStartSequence::new(0, 0),
            victory_conditions: VictoryConditions::new(),
            game_mode: GameMode::Skirmish,
            is_initialized: false,
        }
    }

    /// Reset game state
    pub fn reset(&mut self) {
        self.map_loader.reset();
        self.player_list.clear();
        self.victory_conditions.reset();
        self.is_initialized = false;
    }
}

impl Default for GameState {
    fn default() -> Self {
        Self::new()
    }
}

/// Complete game initialization orchestrator
/// Matches C++ GameLogic::startNewGame() flow
pub struct GameInitializer;

impl GameInitializer {
    /// Initialize a complete game from parameters
    /// This is the main entry point that orchestrates the entire initialization flow
    ///
    /// Matches C++ flow from GameLogic.cpp startNewGame()
    pub fn initialize_game(params: GameInitParams) -> io::Result<GameState> {
        Self::initialize_game_with_load_screen_hooks(params, None)
    }

    pub(crate) fn initialize_game_with_load_screen_hooks(
        params: GameInitParams,
        mut load_screen_hooks: Option<&mut dyn crate::helpers::LoadScreenHooks>,
    ) -> io::Result<GameState> {
        #[cfg(test)]
        START_NEW_GAME_REQUEST_AT_INIT_ENTRY.with(|slot| {
            slot.set(crate::helpers::TheGameLogic::is_start_new_game_requested());
        });

        let mut game_state = GameState::new();

        // PHASE 1: MAP LOADING
        // =====================================================================
        // Load the map file, parse heightmap, objects, waypoints
        // Matches C++ map loading from MapUtil.cpp
        if let Some(hooks) = load_screen_hooks.as_deref_mut() {
            hooks
                .update_load_screen(LOAD_PROGRESS_POST_PARTICLE_INI_LOAD)
                .map_err(std::io::Error::other)?;
        }
        let owner = super::engine_stores::active();
        Self::load_map_sidecar_resources(owner.services(), &params.map_path);
        let mut delivery = |state: &generals_sim::terrain::WaterGridState| {
            owner
                .services()
                .deliver_terrain_water(crate::helpers::TerrainWaterUpdate::Map(state));
        };
        Self::load_map_in(&mut game_state, &params.map_path, &owner, Some(&mut delivery))?;
        if let Some(hooks) = load_screen_hooks.as_deref_mut() {
            hooks
                .update_load_screen(LOAD_PROGRESS_POST_LOAD_MAP)
                .map_err(std::io::Error::other)?;
        }
        Self::prepare_sides_for_new_game(&params, &owner);

        // PHASE 2: PLAYER INITIALIZATION
        // =====================================================================
        // Create players from map data, assign colors, resources, alliances
        // Matches C++ player initialization from GameLogic.cpp
        Self::initialize_players(&mut game_state, &params, owner.services())?;
        if let Some(hooks) = load_screen_hooks.as_deref_mut() {
            hooks
                .update_load_screen(LOAD_PROGRESS_POST_SCRIPT_ENGINE_NEW_MAP)
                .map_err(std::io::Error::other)?;
        }

        // PHASE 3: GAME START SEQUENCE
        // =====================================================================
        // Run scripts, position camera, init fog of war, generate minimap, start AI
        // Matches C++ startup sequence from GameLogic.cpp and GameClient.cpp
        Self::execute_start_sequence(&mut game_state, &params)?;
        if let Some(hooks) = load_screen_hooks.as_deref_mut() {
            hooks
                .update_load_screen(LOAD_PROGRESS_POST_STARTING_CAMERA_2)
                .map_err(std::io::Error::other)?;
        }

        // PHASE 4: VICTORY CONDITIONS
        // =====================================================================
        // Setup victory condition checking. Runtime Players own score tracking.
        // Matches C++ VictoryConditions initialization
        Self::setup_victory_conditions(&mut game_state, &params);

        game_state.game_mode = params.game_mode;
        game_state.is_initialized = true;

        // C++ GameLogic.cpp:2222-2230 GAME_REPLAY setLocalPlayer(ReplayObserver).
        if matches!(params.game_mode, GameMode::Replay) {
            Self::apply_replay_observer_as_local_player();
        }

        Ok(game_state)
    }

    fn apply_replay_observer_as_local_player() {
        let observer = {
            let __player_list_arc = ThePlayerList();
        let Ok(list) = __player_list_arc.read() else {
                return;
            };
            list.find_player_by_name("ReplayObserver")
        };
        let Some(observer) = observer else {
            return;
        };
        let index = observer.read().ok().map(|player| player.get_player_index());
        let Some(index) = index else {
            return;
        };
        if let Ok(mut list) = ThePlayerList().write() {
            list.set_local_player_index(index);
        }
        if let Ok(mut radar) = game_engine::common::system::radar::get_radar_system().write() {
            radar.force_on(true);
        }
        use crate::system::shroud_manager::ShroudManagerHostExt;
        if let Ok(mut shroud) = crate::system::shroud_manager::get_shroud_manager().lock() {
            shroud.refresh_shroud_for_local_player();
        }
    }

    /// Phase 1 of ordinary Core startup. The sidecars have already been read.
    pub(crate) fn load_map_in(
        game_state: &mut GameState,
        map_path: &str,
        owner: &EngineStores,
        deliver_water: Option<&mut dyn FnMut(&generals_sim::terrain::WaterGridState)>,
    ) -> io::Result<()> {
        println!("[INIT] Phase 1: Loading map from {}", map_path);
        let world = owner.services();
        game_state
            .map_loader
            .load_map_in(Path::new(map_path), world)?;
        let map_data = game_state.map_loader.to_map_data();
        generals_sim::terrain::TerrainMap::validate_geometry(&map_data).map_err(io::Error::other)?;
        game_state.map_loader.install_sides_in(world.sides())?;

        let pathfinder = {
            let mut ai = owner
                .ai()
                .write()
                .map_err(|error| io::Error::other(error.to_string()))?;
            let store = owner.ai_data().read().ok();
            ai.init_with_authored_data(store.as_deref().and_then(|store| store.get_active()));
            ai.pathfinder()
        };
        {
            let mut terrain = world
                .terrain()
                .write()
                .map_err(|error| io::Error::other(error.to_string()))?;
            let mut pathfinder = pathfinder
                .as_ref()
                .map(|owner| {
                    owner
                        .write()
                        .map_err(|error| io::Error::other(error.to_string()))
                })
                .transpose()?;
            terrain
                .admit_core_map(map_data, pathfinder.as_deref_mut())
                .map_err(io::Error::other)?;
            drop(pathfinder);
            terrain.set_source_filename(AsciiString::from(map_path));

            let definitions = world
                .common()
                .system
                .global_data
                .lock()
                .map_err(|error| io::Error::other(error.to_string()))?
                .clone();
            let definitions = definitions.as_ref().map(|data| data.read().clone());
            let source = definitions
                .as_ref()
                .map(|data| data.map_name.as_str())
                .unwrap_or("");
            terrain.new_map_with_water_configuration(
                false,
                source,
                definitions.as_ref(),
                deliver_water,
            );
        }

        let heightmap = game_state.map_loader.get_heightmap();
        let (width, height) = heightmap.get_playable_dimensions();

        println!("[INIT] Map loaded: {}x{} grid", width, height);
        println!(
            "[INIT] Found {} start positions",
            game_state.map_loader.count_start_spots()
        );
        println!(
            "[INIT] Found {} tech buildings",
            game_state.map_loader.get_tech_positions().len()
        );
        println!(
            "[INIT] Found {} supply sources",
            game_state.map_loader.get_supply_positions().len()
        );

        // Initialize game start sequence with map dimensions
        game_state.start_sequence = GameStartSequence::new(width as usize, height as usize);

        Ok(())
    }

    /// C++ GameLogic.cpp:1289-1461 — prepareForMP_or_Skirmish, add lobby
    /// slots, always add ReplayObserver, then validateSides.
    fn prepare_sides_for_new_game(params: &GameInitParams, owner: &std::sync::Arc<EngineStores>) {
        let is_mp_or_skirmish = matches!(
            params.game_mode,
            GameMode::Skirmish | GameMode::Multiplayer | GameMode::Replay
        );
        let world = owner.services();
        let common = world.common();
        let Ok(mut sides) = world.sides().write() else {
            return;
        };
        if is_mp_or_skirmish {
            let templates = world
                .scripts()
                .engine()
                .read()
                .ok()
                .and_then(|engine| engine.as_ref().map(|engine| engine.script_template_lookup()))
                .unwrap_or_default();
            sides.prepare_for_skirmish_from_archive(&common.name_key_namespace, || {
                let data = common
                    .application
                    .file_system
                    .lock()
                    .ok()?
                    .open_file(
                        STANDARD_SKIRMISH_SCRIPTS,
                        FileAccess::READ.combine(FileAccess::BINARY),
                    )?
                    .read_entire_and_close()
                    .ok()?;
                let world = Arc::clone(world);
                let reader = ScriptListReadInfo::with_templates(templates, move || {
                    world.allocate_script_group()
                });
                Some((data, reader))
            });
            Self::add_occupied_session_sides(&mut sides, params);
        }
        Self::add_replay_observer_side(&mut sides);
        sides.validate_sides(|name| {
            common
                .name_key_namespace
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .name_to_key(name)
        });
    }

    fn add_occupied_session_sides(sides: &mut SidesList, params: &GameInitParams) {
        for index in 0..params.num_players {
            let player_name = format!("player{index}");
            let template = params.player_templates.get(index);
            let faction = template
                .map(|t| {
                    if !t.name.is_empty() {
                        t.name.clone()
                    } else if !t.side.is_empty() {
                        format!("Faction{}", t.side)
                    } else {
                        String::from("FactionAmerica")
                    }
                })
                .unwrap_or_else(|| String::from("FactionAmerica"));
            let display_name = template
                .map(|t| {
                    if !t.display_name.is_empty() {
                        t.display_name.clone()
                    } else {
                        player_name.clone()
                    }
                })
                .unwrap_or_else(|| player_name.clone());
            let is_human = index == 0;

            let mut dict = Dict::new();
            dict.set_ascii_string(key_player_name(), player_name.clone());
            dict.set_bool(key_player_is_human(), is_human);
            dict.set_unicode_string(key_player_display_name(), display_name);
            dict.set_ascii_string(key_player_faction(), faction);
            dict.set_ascii_string(key_player_allies(), String::new());
            dict.set_ascii_string(key_player_enemies(), String::new());
            dict.set_int(key_multiplayer_start_index(), index as i32);
            if matches!(params.game_mode, GameMode::Skirmish) {
                dict.set_bool(key_player_is_skirmish(), !is_human);
            }
            sides.add_side(&dict);

            let mut team = Dict::new();
            let mut team_name = String::from("team");
            team_name.push_str(&player_name);
            team.set_ascii_string(key_team_name(), team_name);
            team.set_ascii_string(key_team_owner(), player_name);
            team.set_bool(key_team_is_singleton(), true);
            sides.add_team(&team);
        }
    }

    fn add_replay_observer_side(sides: &mut SidesList) {
        if sides
            .find_side_info(
                "ReplayObserver",
                game_engine::common::well_known_keys::key_player_name,
            )
            .is_some()
        {
            return;
        }
        let mut dict = Dict::new();
        dict.set_ascii_string(key_player_name(), "ReplayObserver");
        dict.set_bool(key_player_is_human(), true);
        dict.set_unicode_string(key_player_display_name(), "Observer");
        dict.set_ascii_string(key_player_faction(), "FactionObserver");
        dict.set_ascii_string(key_player_allies(), String::new());
        dict.set_ascii_string(key_player_enemies(), String::new());
        dict.set_int(key_multiplayer_start_index(), 0);
        sides.add_side(&dict);

        let mut team = Dict::new();
        team.set_ascii_string(key_team_name(), "teamReplayObserver");
        team.set_ascii_string(key_team_owner(), "ReplayObserver");
        team.set_bool(key_team_is_singleton(), true);
        sides.add_team(&team);
    }

    /// C++ `GameLogic::loadMapINI` (GameLogic.cpp:2367).
    pub fn load_map_ini(world: &crate::system::engine_stores::WorldServices, map_name: &str) {
        if map_name.is_empty() || map_name.len() < 4 {
            return;
        }
        Self::load_map_sidecar_resources(world, map_name);
    }

    fn load_map_sidecar_resources(world: &crate::system::engine_stores::WorldServices, map_path: &str) {
        let map_for_sidecars = Self::resolve_sidecar_map_path(map_path);
        let Some(map_dir) = Self::map_directory_for_sidecars(&map_for_sidecars) else {
            return;
        };

        Self::load_map_ini_override(&map_dir, "map.ini");
        Self::load_map_ini_override(&map_dir, "solo.ini");

        if let Some(map_str_path) = Self::find_existing_case_variants(&[
            format!("{map_dir}/map.str"),
            format!("{map_dir}/Map.str"),
        ]) {
            // C++ GameLogic.cpp:2421-2424: map.str goes into the loading
            // world's GameText, never another world's.
            if let Err(err) = world.init_map_string_file(&map_str_path) {
                log::warn!(
                    "Failed to initialize map string file '{}': {}",
                    map_str_path,
                    err
                );
            }
        }

        // C++ parity note: Display::doSmartAssetPurgeAndPreload consumes this file.
        // Missing files still trigger a purge with an empty exclusion list.
        Self::smart_asset_purge_from_usage_manifest(&format!("{map_dir}/AssetUsage.txt"));
    }

    fn resolve_sidecar_map_path(map_path: &str) -> String {
        let normalized_map = Self::normalize_path_for_compare(map_path);
        let state = get_game_state();
        let normalized_save_dir =
            Self::normalize_path_for_compare(state.get_save_directory().to_string_lossy().as_ref());

        if !normalized_save_dir.is_empty() && normalized_map.starts_with(&normalized_save_dir) {
            let pristine = state.get_pristine_map_name().trim();
            if !pristine.is_empty() {
                return pristine.to_string();
            }
        }

        map_path.to_string()
    }

    fn normalize_path_for_compare(path: &str) -> String {
        path.replace('\\', "/").to_ascii_lowercase()
    }

    fn map_directory_for_sidecars(map_path: &str) -> Option<String> {
        let normalized = map_path.replace('\\', "/");
        let trimmed = normalized.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }

        let mut without_ext = trimmed.to_string();
        if without_ext.to_ascii_lowercase().ends_with(".map") {
            without_ext.truncate(without_ext.len() - 4);
        }

        let slash = without_ext.rfind('/')?;
        let directory = without_ext[..slash].trim_end_matches('/');
        if directory.is_empty() {
            None
        } else {
            Some(directory.to_string())
        }
    }

    fn load_map_ini_override(map_dir: &str, filename: &str) {
        let path = format!("{map_dir}/{filename}");
        if !Self::file_exists(&path) {
            return;
        }

        if let Err(err) = load_map_ini_create_overrides_from_path(&path, None) {
            log::warn!("Failed to load map override INI '{}': {}", path, err);
            if let Some(contents) = Self::read_text_file(&path) {
                if let Err(err) = load_map_ini_ui_overrides_from_contents(&contents) {
                    log::warn!(
                        "map.ini CommandSet/CommandButton/Upgrade fallback failed for '{}': {}",
                        path,
                        err
                    );
                }
            }
        }
    }

    fn smart_asset_purge_from_usage_manifest(path: &str) {
        let resources = Self::read_asset_usage_manifest(path);

        let manager_arc = get_resource_manager();
        let manager_lock = manager_arc.lock();
        if let Ok(manager_guard) = manager_lock {
            let refs = resources.iter().map(|s| s.as_str()).collect::<Vec<_>>();
            let _ = manager_guard.free_resources_with_exclusion_list(&refs);
        }
    }

    fn read_asset_usage_manifest(path: &str) -> Vec<String> {
        let Some(contents) = Self::read_text_file(path) else {
            return Vec::new();
        };

        let mut resources = Vec::new();
        for raw_line in contents.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') {
                continue;
            }

            let resource = line.split_whitespace().next().unwrap_or("").trim();
            if !resource.is_empty() {
                resources.push(resource.to_string());
            }
        }

        resources
    }

    fn find_existing_case_variants(candidates: &[String]) -> Option<String> {
        candidates
            .iter()
            .find(|candidate| Self::file_exists(candidate))
            .cloned()
    }

    fn read_text_file(path: &str) -> Option<String> {
        if let Ok(contents) = fs::read_to_string(path) {
            return Some(contents);
        }

        let fs = get_file_system();
        let mut fs_guard = fs.lock().ok()?;
        let mut file = fs_guard.open_file(path, FileAccess::READ.combine(FileAccess::BINARY))?;
        let bytes = file.read_entire_and_close().ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn file_exists(path: &str) -> bool {
        if Path::new(path).exists() {
            return true;
        }
        let alt = path.replace('/', "\\");
        if alt != path && Path::new(&alt).exists() {
            return true;
        }

        let fs = get_file_system();
        if let Ok(fs_guard) = fs.lock() {
            if fs_guard.does_file_exist(path) {
                return true;
            }
            if alt != path && fs_guard.does_file_exist(&alt) {
                return true;
            }
        }
        false
    }
}

/// C++ GameLogic.cpp:2407-2408 `ini.load(..., INI_LOAD_CREATE_OVERRIDES)`.
pub fn load_map_ini_create_overrides_from_contents(contents: &str) -> Result<(), String> {
    load_map_ini_create_overrides_with_target(contents, None)
}

fn load_map_ini_create_overrides_with_target(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
) -> Result<(), String> {
    if contents.trim().is_empty() {
        return Ok(());
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "map_ini_create_overrides_{}_{}.ini",
        std::process::id(),
        nanos
    ));
    fs::write(&path, contents).map_err(|err| err.to_string())?;
    let result = load_map_ini_create_overrides_from_path(&path, target);
    let _ = fs::remove_file(&path);
    result
}

/// C++ loadMapINI dispatches the full block table. If a mixed Object block
/// aborts the file, still apply CommandSet/CommandButton/Upgrade overrides.
pub fn load_map_ini_ui_overrides_from_contents(contents: &str) -> Result<usize, String> {
    load_map_ini_ui_overrides_with_target(contents, None)
}

/// Explicit owner-local AIData target, including fallback UI dispatches.
/// The parser retains no handle after this synchronous call.
pub fn load_map_ini_ui_overrides_with_ai_data(
    contents: &str,
    target: std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
) -> Result<usize, String> {
    load_map_ini_ui_overrides_with_target(contents, Some(target))
}

/// Complete CREATE_OVERRIDES dispatch into a detached Terrain catalogue and
/// the actual receiving AI draft, using the ordinary INI block parser once.
/// Failure drops this operation's catalogue; callers retain their prior owner.
pub fn load_map_ini_ui_overrides_with_definition_targets(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
    terrain: game_engine::common::ini::ini_terrain::TerrainTypes,
) -> Result<(usize, game_engine::common::ini::ini_terrain::TerrainTypes), String> {
    let mut ini = INI::new();
    if let Some(target) = target {
        ini.set_ai_data_store_target(target);
    }
    ini.set_terrain_types_target(terrain);
    ini.with_inline_source_and_load_type(contents, INILoadType::CreateOverrides, |ini| {
        ini.parse_current_file()
    })
    .map_err(|error| error.to_string())?;
    let terrain = ini
        .take_terrain_types_target()
        .expect("operation owns terrain definition target");
    Ok((
        count_map_ini_blocks(contents, &["CommandButton", "CommandSet", "Upgrade"]),
        terrain,
    ))
}

pub fn load_map_ini_ui_overrides_with_armor_definition_targets(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
    terrain: game_engine::common::ini::ini_terrain::TerrainTypes,
    armor: game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
) -> Result<
    (
        usize,
        game_engine::common::ini::ini_terrain::TerrainTypes,
        game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
    ),
    String,
> {
    load_map_ini_ui_overrides_with_receiving_definitions(contents, target, terrain, armor, false)
}

pub fn load_map_ini_ui_overrides_with_receiving_definitions(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
    terrain: game_engine::common::ini::ini_terrain::TerrainTypes,
    armor: game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
    object_definitions_admitted: bool,
) -> Result<
    (
        usize,
        game_engine::common::ini::ini_terrain::TerrainTypes,
        game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
    ),
    String,
> {
    let mut ini = INI::new();
    ini.set_particle_definitions_admitted();
    if object_definitions_admitted {
        ini.set_object_definitions_admitted();
    }
    if let Some(target) = target {
        ini.set_ai_data_store_target(target);
    }
    ini.set_terrain_types_target(terrain);
    ini.set_armor_definitions_target(armor);
    ini.with_inline_source_and_load_type(contents, INILoadType::CreateOverrides, |ini| {
        ini.parse_current_file()
    })
    .map_err(|error| error.to_string())?;
    let terrain = ini
        .take_terrain_types_target()
        .expect("operation owns terrain definition target");
    let armor = ini
        .take_armor_definitions_target()
        .expect("operation owns armor target");
    Ok((
        count_map_ini_blocks(contents, &["CommandButton", "CommandSet", "Upgrade"]),
        terrain,
        armor,
    ))
}

pub fn load_map_ini_ui_overrides_with_owned_upgrade_definitions(
    contents: &str,
    target: Option<&mut game_engine::common::ini::ini_ai_data::AIDataStore>,
    sciences: Option<std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>>,
    terrain: game_engine::common::ini::ini_terrain::TerrainTypes,
    roads: game_engine::common::ini::ini_road::TerrainRoadCollection,
    armor: game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
    object_definitions_admitted: bool,
    player_templates_admitted: bool,
    locomotor_definitions_admitted: bool,
    upgrades: game_engine::common::system::upgrade::UpgradeCenter,
) -> Result<
    (
        usize,
        game_engine::common::ini::ini_terrain::TerrainTypes,
        game_engine::common::ini::ini_road::TerrainRoadCollection,
        game_engine::common::ini::ini::armor_definitions::ArmorDefinitions,
        game_engine::common::system::upgrade::UpgradeCenter,
    ),
    String,
> {
    let mut ini = INI::new();
    ini.set_owned_upgrade_center_target(upgrades);
    ini.set_particle_definitions_admitted();
    if object_definitions_admitted {
        ini.set_object_definitions_admitted();
        ini.set_action_definitions_admitted();
        ini.set_science_definitions_admitted();
    }
    if player_templates_admitted {
        ini.set_player_templates_admitted();
    }
    if locomotor_definitions_admitted {
        ini.set_locomotor_definitions_admitted();
    }
    if let Some(target) = target.as_ref() {
        ini.set_owned_ai_data_store_target((**target).clone());
    }
    if let Some(sciences) = sciences {
        ini.set_receiving_science_names(sciences);
    }
    ini.set_terrain_types_target(terrain);
    ini.set_terrain_roads_target(roads);
    ini.set_armor_definitions_target(armor);
    ini.with_inline_source_and_load_type(contents, INILoadType::CreateOverrides, |ini| {
        ini.parse_current_file()
    })
    .map_err(|error| error.to_string())?;
    if let Some(target) = target {
        *target = ini
            .take_owned_ai_data_store_target()
            .expect("operation owns AIData draft");
    }
    let terrain = ini
        .take_terrain_types_target()
        .expect("operation owns terrain definition target");
    let armor = ini
        .take_armor_definitions_target()
        .expect("operation owns armor target");
    Ok((
        count_map_ini_blocks(contents, &["CommandButton", "CommandSet", "Upgrade"]),
        terrain,
        ini.take_terrain_roads_target()
            .expect("operation owns road definition target"),
        armor,
        ini.take_owned_upgrade_center_target()
            .expect("operation owns upgrade draft"),
    ))
}

fn load_map_ini_ui_overrides_with_target(
    contents: &str,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
) -> Result<usize, String> {
    const UI_BLOCKS: &[&str] = &["CommandButton", "CommandSet", "Upgrade"];
    match load_map_ini_create_overrides_with_target(contents, target.clone()) {
        Ok(()) => Ok(count_map_ini_blocks(contents, UI_BLOCKS)),
        Err(full_err) => {
            // A detached definition draft is transactional. UI-only recovery
            // must not turn a partially failed AIData parse into admission.
            if target.is_some() {
                return Err(full_err);
            }
            let mut applied = 0usize;
            let mut last_err = full_err;
            for token in UI_BLOCKS {
                let extracted = extract_map_ini_named_blocks(contents, &[token]);
                if extracted.trim().is_empty() {
                    continue;
                }
                match load_map_ini_create_overrides_with_target(&extracted, target.clone()) {
                    Ok(()) => applied += count_map_ini_blocks(&extracted, &[token]),
                    Err(err) => last_err = err,
                }
            }
            if applied == 0 {
                Err(last_err)
            } else {
                Ok(applied)
            }
        }
    }
}

fn load_map_ini_create_overrides_from_path<P: AsRef<Path>>(
    path: P,
    target: Option<
        std::sync::Arc<std::sync::RwLock<game_engine::common::ini::ini_ai_data::AIDataStore>>,
    >,
) -> Result<(), String> {
    let mut ini = INI::new();
    if let Some(target) = target {
        ini.set_ai_data_store_target(target);
    }
    ini.load(path, INILoadType::CreateOverrides)
        .map_err(|err| err.to_string())
}

fn extract_map_ini_named_blocks(contents: &str, block_names: &[&str]) -> String {
    let mut out = String::new();
    let mut in_block = false;
    for raw in contents.lines() {
        let line = raw.split(';').next().unwrap_or("").trim_end();
        let trimmed = line.trim();
        if !in_block {
            if trimmed.split_whitespace().next().is_some_and(|token| {
                block_names
                    .iter()
                    .any(|name| token.eq_ignore_ascii_case(name))
            }) {
                in_block = true;
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
        if trimmed.eq_ignore_ascii_case("End") {
            in_block = false;
        }
    }
    out
}

fn count_map_ini_blocks(contents: &str, block_names: &[&str]) -> usize {
    contents
        .lines()
        .filter(|line| {
            line.trim().split_whitespace().next().is_some_and(|token| {
                block_names
                    .iter()
                    .any(|name| token.eq_ignore_ascii_case(name))
            })
        })
        .count()
}

impl GameInitializer {
    /// Phase 2: Initialize players from map data and templates
    fn initialize_players(
        game_state: &mut GameState,
        params: &GameInitParams,
        world: &Arc<WorldServices>,
    ) -> io::Result<()> {
        let sides = world.sides();
        println!(
            "[INIT] Phase 2: Initializing {} players",
            params.num_players
        );

        // Extract start positions from map waypoints
        let start_positions =
            Self::extract_start_positions(&game_state.map_loader, params.num_players);

        let mut human_flags: Option<Vec<bool>> = None;
        let mut per_player_meta: Option<Vec<PlayerMeta>> = None;
        let mut templates = if params.player_templates.is_empty() {
            if let Ok(sides_guard) = sides.read() {
                let mut from_sides = Vec::new();
                let mut flags = Vec::new();
                let mut meta = Vec::new();
                let store = get_player_template_store();
                for index in 0..sides_guard.get_num_sides() {
                    let Some(side) = sides_guard.get_side_info(index) else {
                        continue;
                    };
                    let dict = side.get_dict();
                    let player_name = dict.get_ascii_string(key_player_name());
                    if player_name.is_empty() {
                        continue;
                    }
                    let faction = dict.get_ascii_string(key_player_faction());
                    if faction.is_empty() {
                        continue;
                    }
                    let display_name = dict.get_unicode_string(key_player_display_name());
                    let allies = dict.get_ascii_string(key_player_allies());
                    let enemies = dict.get_ascii_string(key_player_enemies());
                    let is_human = dict.get_bool(key_player_is_human());
                    let is_skirmish = dict.get_bool(key_player_is_skirmish());
                    let is_preorder = dict.get_bool(key_player_is_preorder());
                    let mp_start_index = if dict.get_type(key_multiplayer_start_index()).is_some() {
                        dict.get_int(key_multiplayer_start_index())
                    } else {
                        0
                    };
                    let skirmish_difficulty = if dict.get_type(key_skirmish_difficulty()).is_some()
                    {
                        skirmish_difficulty_from_int(dict.get_int(key_skirmish_difficulty()))
                    } else {
                        None
                    };

                    let mut template = store
                        .find_template(&faction)
                        .cloned()
                        .unwrap_or_else(|| make_player_template(&player_name, &faction));

                    template.name = player_name.clone();
                    if !display_name.is_empty() {
                        template.display_name = display_name;
                    } else {
                        template.display_name = player_name.clone();
                    }
                    if template.side.is_empty() {
                        template.side = faction.clone();
                    }
                    if template.base_side.is_empty() {
                        template.base_side = template.side.clone();
                    }
                    template.player_allies = allies;
                    template.player_enemies = enemies;

                    from_sides.push(template);
                    flags.push(is_human);
                    meta.push(PlayerMeta {
                        is_skirmish,
                        is_preorder,
                        mp_start_index,
                        skirmish_difficulty,
                    });
                }
                if !from_sides.is_empty() {
                    human_flags = Some(flags);
                    per_player_meta = Some(meta);
                    from_sides
                } else {
                    store
                        .iter()
                        .filter(|template| template.playable && !template.is_observer)
                        .cloned()
                        .collect::<Vec<PlayerTemplate>>()
                }
            } else {
                let store = get_player_template_store();
                store
                    .iter()
                    .filter(|template| template.playable && !template.is_observer)
                    .cloned()
                    .collect::<Vec<PlayerTemplate>>()
            }
        } else {
            params.player_templates.clone()
        };

        if templates.len() < params.num_players {
            let needed = params.num_players - templates.len();
            for i in 0..needed {
                let name = format!("Player {}", templates.len() + i + 1);
                templates.push(make_player_template(&name, "USA"));
            }
        }

        // Create player list from templates and start positions
        game_state.player_list = PlayerInitializer::init_from_map_with_human_flags(
            params.num_players,
            &templates,
            &start_positions,
            human_flags.as_deref(),
        );

        if let Some(meta) = per_player_meta {
            for (player, meta) in game_state
                .player_list
                .get_all_players_mut()
                .iter_mut()
                .zip(meta)
            {
                player.set_mp_start_index(meta.mp_start_index);
                player.set_preorder(meta.is_preorder);
                player.set_skirmish(meta.is_skirmish);
                player.set_skirmish_difficulty(meta.skirmish_difficulty);
            }
        }

        Self::apply_skirmish_overrides(&mut game_state.player_list, sides);
        Self::apply_player_dict_overrides(&mut game_state.player_list, sides);

        // Apply game difficulty to AI players (allow per-player overrides)
        let difficulty = Difficulty::from(params.difficulty);
        for player in game_state.player_list.get_all_players_mut() {
            if player.is_ai {
                if let Some(player_diff) = player.skirmish_difficulty {
                    player.set_difficulty(player_diff);
                } else {
                    player.set_difficulty(difficulty);
                }
            }
        }

        // Set custom starting resources if specified
        if params.starting_resources > 0 {
            for player in game_state.player_list.get_all_players_mut() {
                player.current_money = params.starting_resources;
            }
        }

        // Runtime Players own their C++ ScoreKeeper instances; no aggregate
        // victory score-keeper duplicate is seeded here.

        // Apply alliances/enemies from SidesList. Unlisted pairs stay Neutral.
        game_state
            .player_list
            .init_relationships_from_allies_enemies();

        Self::sync_player_list_to_game_logic(
            &game_state.player_list,
            params.starting_resources,
            world,
        );
        Self::sync_teams_from_sides(sides);
        Self::sync_side_scripts_to_script_engine(sides);
        Self::initialize_ai_integration_for_players();

        println!("[INIT] Players initialized:");
        for player in game_state.player_list.get_all_players() {
            println!(
                "[INIT]   Player {}: {} ({}, {}, ${}) at {:?}",
                player.index + 1,
                player.name,
                player.template.side,
                if player.is_human { "Human" } else { "AI" },
                player.current_money,
                player.start_position
            );
        }

        Ok(())
    }

    fn sync_player_list_to_game_logic(
        system_list: &super::player_init::PlayerList,
        starting_resources: u32,
        world: &Arc<WorldServices>,
    ) {
        let sides = world.sides();
        let mut logic_list = LogicPlayerList::new();
        let mut logic_players = Vec::new();
        for system_player in system_list.get_all_players() {
            let mut logic_player = LogicPlayer::new_for_world(system_player.index as i32, world);
            let display_name = if system_player.template.display_name.is_empty() {
                system_player.name.clone()
            } else {
                system_player.template.display_name.clone()
            };
            logic_player.set_display_name(display_name);
            logic_player.set_side(system_player.template.side.clone());
            logic_player.set_base_side(system_player.template.base_side.clone());
            logic_player.set_observer(system_player.is_observer);
            let name_key = NameKeyGenerator::name_to_key(&system_player.original_name);
            logic_player.set_player_name_key(name_key);

            let player_type = if system_player.is_observer {
                LogicPlayerType::Observer
            } else if system_player.is_human {
                LogicPlayerType::Human
            } else {
                LogicPlayerType::Computer
            };
            logic_player.set_player_type(player_type, system_player.is_skirmish);
            logic_player.set_mp_start_index(system_player.mp_start_index);
            logic_player.set_is_preorder(system_player.is_preorder);
            let base_logic_diff = match system_player.difficulty {
                Difficulty::Easy => LogicGameDifficulty::Easy,
                Difficulty::Normal => LogicGameDifficulty::Normal,
                Difficulty::Hard => LogicGameDifficulty::Hard,
                Difficulty::Brutal => LogicGameDifficulty::Brutal,
            };
            logic_player.set_difficulty(base_logic_diff);
            if let Some(player_diff) = system_player.skirmish_difficulty {
                let logic_diff = match player_diff {
                    Difficulty::Easy => LogicGameDifficulty::Easy,
                    Difficulty::Normal => LogicGameDifficulty::Normal,
                    Difficulty::Hard => LogicGameDifficulty::Hard,
                    Difficulty::Brutal => LogicGameDifficulty::Brutal,
                };
                logic_player.set_difficulty(logic_diff);
            }

            let color = Color {
                a: ((system_player.color >> 24) & 0xFF) as u8,
                r: ((system_player.color >> 16) & 0xFF) as u8,
                g: ((system_player.color >> 8) & 0xFF) as u8,
                b: (system_player.color & 0xFF) as u8,
            };
            let night_color = Color {
                a: ((system_player.night_color >> 24) & 0xFF) as u8,
                r: ((system_player.night_color >> 16) & 0xFF) as u8,
                g: ((system_player.night_color >> 8) & 0xFF) as u8,
                b: (system_player.night_color & 0xFF) as u8,
            };
            logic_player.set_colors(color, night_color);

            let template = crate::player::PlayerTemplate::from_common(&system_player.template);
            let template_start_money = template.starting_money.count_money();
            logic_player.init(std::sync::Arc::new(template));
            logic_player.init_from_dict_defaults();

            // C++ Player.cpp:425-436 then 1007-1009: after init, apply GameInfo /
            // lobby cash when the template left money at 0, then deposit
            // map playerStartMoney on top. Do not set_money before init.
            if template_start_money == 0 {
                let lobby_or_default = if starting_resources > 0 {
                    starting_resources
                } else {
                    default_starting_cash()
                };
                if lobby_or_default > 0 {
                    logic_player
                        .get_money_mut()
                        .set_money(lobby_or_default as i32);
                }
            }
            if let Ok(sides_guard) = sides.read() {
                if let Some(side_info) = sides_guard.get_side_info(system_player.index as usize) {
                    let dict = side_info.get_dict();
                    logic_player.apply_handicap_from_dict(dict);
                    if dict.get_type(key_player_start_money()).is_some() {
                        let money = dict.get_int(key_player_start_money());
                        logic_player.get_money_mut().deposit_money(money);
                    }
                }
            }

            if let Ok(mut sides_guard) = sides.write() {
                if let Some(side_info) = sides_guard.get_side_info_mut(system_player.index as usize)
                {
                    if let Some(build_list) = side_info.take_build_list() {
                        logic_player.set_build_list(Some(*build_list));
                    }
                }
            }

            let arc = std::sync::Arc::new(std::sync::RwLock::new(logic_player));
            logic_list.add_player(std::sync::Arc::clone(&arc));
            logic_players.push(arc);
        }

        if let Some(local_index) = system_list.get_local_player_index() {
            logic_list.set_local_player_index(local_index as i32);
            let __w3d_ghosts = crate::object::the_w3d_ghost_object_manager();
            if let Ok(mut manager) = __w3d_ghosts.write() {
                manager.set_local_player_index(local_index as usize);
            }
        }

        let system_players = system_list.get_all_players();
        for (i, system_player) in system_players.iter().enumerate() {
            let Some(player_arc) = logic_players.get(i) else {
                continue;
            };
            for (j, _) in system_players.iter().enumerate() {
                if i == j {
                    // C++ PlayerList.cpp:197: after loading sides every player
                    // is explicitly ALLIES toward itself.
                    if let Ok(mut player_guard) = player_arc.write() {
                        let own_index = player_guard.get_player_index();
                        player_guard
                            .set_player_relationship_by_index(own_index, Relationship::Allies);
                    }
                    continue;
                }
                let rel = match system_player.get_relationship(j) {
                    super::player_init::PlayerRelationship::Ally => Relationship::Allies,
                    super::player_init::PlayerRelationship::Enemy => Relationship::Enemies,
                    super::player_init::PlayerRelationship::Neutral => Relationship::Neutral,
                };
                let other_arc = match logic_players.get(j) {
                    Some(arc) => arc,
                    None => continue,
                };
                if let (Ok(mut player_guard), Ok(other_guard)) =
                    (player_arc.write(), other_arc.read())
                {
                    player_guard.set_player_relationship(&other_guard, rel);
                }
            }
        }

        if let Ok(mut guard) = ThePlayerList().write() {
            *guard = logic_list;
        }
    }

    fn apply_skirmish_overrides(system_list: &mut PlayerList, sides: &RwLock<SidesList>) {
        let Ok(mut sides_guard) = sides.write() else {
            return;
        };

        if sides_guard.get_num_skirmish_sides() == 0 {
            return;
        }

        let store = get_player_template_store();

        for player in system_list.get_all_players_mut() {
            let side_index = player.index as usize;
            let player_name = match sides_guard.get_side_info(side_index) {
                Some(side_info) => side_info.get_dict().get_ascii_string(key_player_name()),
                None => continue,
            };
            if player_name.is_empty() {
                continue;
            }

            let has_skirmish_key = sides_guard
                .get_side_info(side_index)
                .and_then(|side_info| side_info.get_dict().get_type(key_player_is_skirmish()))
                .is_some();
            if has_skirmish_key {
                let mut found = false;
                for sp_idx in 0..sides_guard.get_num_skirmish_sides() {
                    let Some(skirmish_side) = sides_guard.get_skirmish_side_info(sp_idx) else {
                        continue;
                    };
                    let template_name = skirmish_side
                        .get_dict()
                        .get_ascii_string(key_player_faction());
                    if let Some(template) = store.find_template(&template_name) {
                        if template.side == player.template.side {
                            found = true;
                            break;
                        }
                    }
                }
                if !found {
                    player.is_skirmish = false;
                    player.is_human = true;
                    player.is_ai = false;
                }
            }

            let qualifier = format!("{}", player.mp_start_index);

            if player.is_human {
                if sides_guard.get_num_skirmish_sides() > 0 {
                    let mut civ_index = None;
                    for sp_idx in 0..sides_guard.get_num_skirmish_sides() {
                        let Some(skirmish_side) = sides_guard.get_skirmish_side_info(sp_idx) else {
                            continue;
                        };
                        let template_name = skirmish_side
                            .get_dict()
                            .get_ascii_string(key_player_faction());
                        if let Some(template) = store.find_template(&template_name) {
                            if template.side == "Civilian" {
                                civ_index = Some(sp_idx);
                                break;
                            }
                        }
                    }

                    if let Some(skirmish_idx) = civ_index {
                        let qual_template_player_name = {
                            let skirmish_side =
                                sides_guard.get_skirmish_side_info(skirmish_idx).unwrap();
                            format!(
                                "{}{}",
                                skirmish_side.get_dict().get_ascii_string(key_player_name()),
                                player.mp_start_index
                            )
                        };

                        let duplicated_scripts = if let Some(skirmish_side) =
                            sides_guard.get_skirmish_side_info_mut(skirmish_idx)
                        {
                            let scripts = skirmish_side.get_script_list().map(|scripts| {
                                scripts.duplicate_and_qualify(
                                    &qualifier,
                                    &qual_template_player_name,
                                    &player_name,
                                )
                            });
                            skirmish_side.set_script_list(None);
                            scripts
                        } else {
                            None
                        };
                        if let Some(scripts) = duplicated_scripts {
                            if let Some(side_info) = sides_guard.get_side_info_mut(side_index) {
                                side_info.set_script_list(Some(scripts));
                            }
                        }
                    }
                }

                player.is_skirmish = false;
                continue;
            }

            if !player.is_skirmish {
                continue;
            }

            let mut skirmish_index = None;
            for sp_idx in 0..sides_guard.get_num_skirmish_sides() {
                let Some(skirmish_side) = sides_guard.get_skirmish_side_info(sp_idx) else {
                    continue;
                };
                let template_name = skirmish_side
                    .get_dict()
                    .get_ascii_string(key_player_faction());
                if let Some(template) = store.find_template(&template_name) {
                    if template.side == player.template.side {
                        skirmish_index = Some(sp_idx);
                        break;
                    }
                }
            }

            let Some(skirmish_index) = skirmish_index else {
                continue;
            };

            let qual_template_player_name = {
                let skirmish_side = sides_guard.get_skirmish_side_info(skirmish_index).unwrap();
                format!(
                    "{}{}",
                    skirmish_side.get_dict().get_ascii_string(key_player_name()),
                    player.mp_start_index
                )
            };

            let duplicated_scripts = if let Some(skirmish_side) =
                sides_guard.get_skirmish_side_info_mut(skirmish_index)
            {
                let scripts = skirmish_side.get_script_list().map(|scripts| {
                    scripts.duplicate_and_qualify(
                        &qualifier,
                        &qual_template_player_name,
                        &player_name,
                    )
                });
                skirmish_side.set_script_list(None);
                scripts
            } else {
                None
            };
            if let Some(scripts) = duplicated_scripts {
                if let Some(side_info) = sides_guard.get_side_info_mut(side_index) {
                    side_info.set_script_list(Some(scripts));
                }
            }

            player.name = qual_template_player_name;

            let mut team_index = 0usize;
            while team_index < sides_guard.get_num_teams() {
                let remove = sides_guard
                    .get_team_info(team_index)
                    .map(|team| team.get_dict().get_ascii_string(key_team_owner()) == player_name)
                    .unwrap_or(false);
                if remove {
                    sides_guard.remove_team(team_index);
                } else {
                    team_index += 1;
                }
            }

            let original_player_name = {
                let skirmish_side = sides_guard.get_skirmish_side_info(skirmish_index).unwrap();
                skirmish_side.get_dict().get_ascii_string(key_player_name())
            };

            for team_idx in 0..sides_guard.get_num_skirmish_teams() {
                let Some(team_info) = sides_guard.get_skirmish_team_info(team_idx) else {
                    continue;
                };
                if team_info.get_dict().get_ascii_string(key_team_owner()) != original_player_name {
                    continue;
                }

                let mut team_dict = team_info.get_dict().clone();
                let team_name = team_dict.get_ascii_string(key_team_name());
                let new_name = format!("{}{}", team_name, player.mp_start_index);
                if sides_guard
                    .find_team_info(
                        new_name.as_str(),
                        game_engine::common::well_known_keys::key_team_name,
                    )
                    .is_some()
                {
                    continue;
                }
                team_dict.set_ascii_string(key_team_owner(), player_name.clone());
                team_dict.set_ascii_string(key_team_name(), new_name);

                let script_keys = [
                    key_team_on_create_script(),
                    key_team_on_idle_script(),
                    key_team_on_unit_destroyed_script(),
                    key_team_on_destroyed_script(),
                    key_team_enemy_sighted_script(),
                    key_team_all_clear_script(),
                    key_team_production_condition(),
                ];
                for key in script_keys {
                    if let Some(text) = match team_dict.get_type(key) {
                        Some(_) => {
                            let value = team_dict.get_ascii_string(key);
                            if value.is_empty() { None } else { Some(value) }
                        }
                        None => None,
                    } {
                        team_dict
                            .set_ascii_string(key, format!("{}{}", text, player.mp_start_index));
                    }
                }

                let generic_base = NameKeyGenerator::key_to_name(key_team_generic_script_hook())
                    .unwrap_or_default();
                for j in 0..MAX_GENERIC_SCRIPTS {
                    let key_name = format!("{}{}", generic_base, j);
                    let key = NameKeyGenerator::name_to_key(&key_name);
                    let value = team_dict.get_ascii_string(key);
                    if !value.is_empty() {
                        team_dict
                            .set_ascii_string(key, format!("{}{}", value, player.mp_start_index));
                    }
                }

                sides_guard.add_team(&team_dict);
            }
        }
    }

    fn apply_player_dict_overrides(system_list: &mut PlayerList, sides: &RwLock<SidesList>) {
        let Ok(sides_guard) = sides.read() else {
            return;
        };

        for player in system_list.get_all_players_mut() {
            let side_index = player.index as usize;
            let Some(side_info) = sides_guard.get_side_info(side_index) else {
                continue;
            };
            let dict = side_info.get_dict();

            if dict.get_type(key_player_color()).is_some() {
                let color = dict.get_int(key_player_color());
                player.color = (color as u32) | 0xff00_0000;
                player.night_color = player.color;
            }

            if dict.get_type(key_player_night_color()).is_some() {
                let color = dict.get_int(key_player_night_color());
                player.night_color = (color as u32) | 0xff00_0000;
            }

            if dict.get_type(key_player_start_money()).is_some() {
                let money = dict.get_int(key_player_start_money());
                player.current_money = player.current_money.saturating_add(money.max(0) as u32);
            }

            if !player.is_human {
                player.is_preorder = false;
            }
        }
    }

    fn sync_teams_from_sides(sides: &RwLock<SidesList>) {
        let Ok(sides_guard) = sides.read() else {
            return;
        };

        let published_team_factory = get_team_factory();
        let mut team_factory = published_team_factory.lock().unwrap();
        team_factory.reset();

        for index in 0..sides_guard.get_num_teams() {
            let Some(team_info) = sides_guard.get_team_info(index) else {
                continue;
            };
            let dict = team_info.get_dict();
            let team_name = dict.get_ascii_string(crate::common::well_known_keys::key_team_name());
            if team_name.is_empty() {
                continue;
            }
            let owner = dict.get_ascii_string(crate::common::well_known_keys::key_team_owner());
            let singleton = dict.get_bool(crate::common::well_known_keys::key_team_is_singleton());

            let _ = team_factory.init_team(
                team_name.clone().into(),
                owner.clone().into(),
                singleton,
                Some(dict),
            );
            let team = team_factory
                .find_team(&team_name)
                .or_else(|| team_factory.create_team(&team_name));

            let Some(team_arc) = team else { continue };

            if let Ok(mut team_guard) = team_arc.write() {
                if !owner.is_empty() {
                    let __player_list_arc = ThePlayerList();
        if let Ok(player_list) = __player_list_arc.read() {
                        if let Some(player_arc) = player_list.find_player_by_name(&owner) {
                            if let Ok(player_guard) = player_arc.read() {
                                team_guard.set_controlling_player_id(Some(
                                    player_guard.get_player_index() as u32,
                                ));
                            }
                        }
                    }
                }
            };
        }

        let __player_list_arc = ThePlayerList();
        if let Ok(player_list) = __player_list_arc.read() {
            for player_arc in player_list.iter() {
                let Ok(player_guard) = player_arc.read() else {
                    continue;
                };
                let name_key = player_guard.get_player_name_key();
                let player_name = NameKeyGenerator::key_to_name(name_key).unwrap_or_default();
                drop(player_guard);

                let default_team_name = format!("team{}", player_name);
                if let Some(team_arc) = team_factory.find_team(&default_team_name) {
                    if let Ok(mut player_guard) = player_arc.write() {
                        player_guard.set_default_team(Some(team_arc.clone()));
                    }
                    if let Ok(mut team_guard) = team_arc.write() {
                        team_guard.set_active();
                    }
                }
            }
        }
    }

    fn sync_side_scripts_to_script_engine(sides: &RwLock<SidesList>) {
        let side_scripts = {
            let Ok(sides_guard) = sides.read() else {
                return;
            };

            let mut side_scripts = Vec::with_capacity(sides_guard.get_num_sides());
            for index in 0..sides_guard.get_num_sides() {
                let script_list = sides_guard
                    .get_side_info(index)
                    .and_then(|side| side.get_script_list().cloned())
                    .map(Box::new);
                side_scripts.push(script_list);
            }
            side_scripts
        };

        if let Err(err) = crate::scripting::engine::initialize_script_engine() {
            log::warn!(
                "Failed to initialize script engine while syncing side scripts: {}",
                err
            );
            return;
        }

        let engine_lock = crate::scripting::engine::get_script_engine();
        let Ok(mut engine_guard) = engine_lock.write() else {
            return;
        };
        let Some(engine) = engine_guard.as_mut() else {
            return;
        };

        engine.clear_script_lists();
        for (index, script_list) in side_scripts.into_iter().enumerate() {
            if let Err(err) = engine.set_script_list_for_player(index, script_list) {
                log::warn!(
                    "Failed to register side script list {} into script engine: {}",
                    index,
                    err
                );
            }
        }
    }

    fn initialize_ai_integration_for_players() {
        if initialize_ai_integration().is_err() {
            return;
        }

        let __player_list_arc = ThePlayerList();
        let Ok(player_list) = __player_list_arc.read() else {
            return;
        };

        for player_arc in player_list.iter() {
            let Ok(player_guard) = player_arc.read() else {
                continue;
            };
            if player_guard.get_player_type() != LogicPlayerType::Computer {
                continue;
            }
            let player_id = player_guard.get_player_index() as u32;
            let difficulty = player_guard.get_player_difficulty();

            let _ = with_ai_integration_mut(|manager| manager.create_ai_player(player_id));
            let _ = with_ai_integration_mut(|manager| {
                manager.set_ai_player_difficulty(player_id, difficulty)
            });
        }
    }

    /// Phase 3: Execute complete startup sequence
    fn execute_start_sequence(
        game_state: &mut GameState,
        params: &GameInitParams,
    ) -> io::Result<()> {
        println!("[INIT] Phase 3: Executing game start sequence");

        // Prepare startup scripts from map
        let startup_scripts = Self::get_startup_scripts(&game_state.map_loader);

        // Execute full startup sequence
        let result = game_state.start_sequence.execute_full_sequence(
            &game_state.map_loader,
            &game_state.player_list,
            &startup_scripts,
            &params.ai_script,
        );

        match result {
            ScriptResult::Success => {
                println!("[INIT] Startup scripts executed successfully");
            }
            ScriptResult::Failed(reason) => {
                return Err(io::Error::new(
                    io::ErrorKind::Other,
                    format!("Startup script failed: {}", reason),
                ));
            }
        }

        let _ = with_ai_integration_mut(|manager| manager.new_map());
        // Configure fog of war
        game_state
            .start_sequence
            .get_fog_of_war_mut()
            .set_enabled(params.fog_of_war_enabled);

        println!("[INIT] Camera positioned");
        println!(
            "[INIT] Fog of war: {}",
            if params.fog_of_war_enabled {
                "enabled"
            } else {
                "disabled"
            }
        );
        println!("[INIT] Minimap generated");
        println!(
            "[INIT] {} AI players started",
            game_state.start_sequence.get_ai_players().len()
        );

        Ok(())
    }

    /// Phase 4: Setup victory conditions
    fn setup_victory_conditions(game_state: &mut GameState, params: &GameInitParams) {
        println!("[INIT] Phase 4: Setting up victory conditions");

        let mut victory_conditions = VictoryConditions::new();
        victory_conditions.set_victory_conditions(params.victory_type);
        game_state.victory_conditions = victory_conditions;
        // C++ VictoryConditions has no score-limit or time-limit mode; those
        // speculative legacy knobs were retired with the divergent duplicate.

        if params.victory_type == VictoryType::default() {
            println!("[INIT] Victory condition: Last player/team standing");
        }
    }

    // Helper functions
    // =====================================================================

    /// Extract player start positions from map waypoints
    fn extract_start_positions(map_loader: &MapLoader, num_players: usize) -> Vec<(f32, f32, f32)> {
        let mut positions = Vec::new();

        for i in 0..num_players {
            let waypoint_name = format!("Player_{}_Start", i + 1);

            if let Some(pos) = map_loader.get_waypoints().get(&waypoint_name) {
                positions.push((pos.x, pos.y, pos.z));
            } else {
                // Fallback to default positions if waypoint missing
                positions.push((100.0 * (i as f32 + 1.0), 100.0 * (i as f32 + 1.0), 0.0));
            }
        }

        positions
    }

    /// Get startup script names from map world dictionary
    fn get_startup_scripts(map_loader: &MapLoader) -> Vec<String> {
        let world_dict = map_loader.get_world_dict();

        let mut scripts = Vec::new();
        let keys = [
            "startupScript",
            "startupScripts",
            "StartupScript",
            "StartupScripts",
        ];

        for key in keys {
            let Some(value) = world_dict.get(key) else {
                continue;
            };
            for token in value.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
                let name = token.trim();
                if !name.is_empty() {
                    scripts.push(name.to_string());
                }
            }
        }

        scripts
    }

    /// Quick initialization for testing (minimal setup)
    pub fn quick_init_for_test(map_path: &str) -> io::Result<GameState> {
        let params = GameInitParams {
            map_path: map_path.to_string(),
            game_mode: GameMode::Skirmish,
            difficulty: GameDifficulty::Normal,
            num_players: 2,
            player_templates: vec![
                make_player_template("Player 1", "USA"),
                make_player_template("Player 2", "China"),
            ],
            victory_type: VictoryType::default(),
            fog_of_war_enabled: true,
            ..Default::default()
        };

        Self::initialize_game(params)
    }
}

/// Map cache loader for browsing available maps
pub struct MapCacheManager {
    cache: MapCache,
}

impl MapCacheManager {
    pub fn new() -> Self {
        Self {
            cache: MapCache::new(),
        }
    }

    /// Update cache with available maps
    pub fn update_cache(&mut self) -> io::Result<()> {
        self.cache.update_cache()
    }

    /// Get cache
    pub fn get_cache(&self) -> &MapCache {
        &self.cache
    }

    /// Find map by name
    pub fn find_map(&self, name: &str) -> Option<&super::map_loader::MapMetaData> {
        self.cache.find_map(name)
    }

    /// List all available maps
    pub fn list_maps(&self) -> Vec<String> {
        // Would iterate cache and return list
        Vec::new()
    }
}

impl Default for MapCacheManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_game_init_params_default() {
        let params = GameInitParams::default();

        assert_eq!(params.game_mode, GameMode::Skirmish);
        assert_eq!(params.difficulty, GameDifficulty::Normal);
        assert_eq!(params.num_players, 2);
        assert_eq!(params.victory_type, VictoryType::default());
        assert!(params.fog_of_war_enabled);
        assert_eq!(params.starting_resources, 10000);
    }

    #[test]
    fn test_game_state_reset() {
        let mut state = GameState::new();
        state.is_initialized = true;

        state.reset();

        assert!(!state.is_initialized);
        assert!(state.player_list.is_empty());
    }

    #[test]
    fn test_start_new_game_request_is_cleared_before_initialize_game_entry() {
        use crate::system::game_logic::{GAME_SKIRMISH, GameLogic};
        use game_engine::common::ini::get_global_data;
        use std::sync::Mutex;

        static TEST_LOCK: Mutex<()> = Mutex::new(());

        let _guard = TEST_LOCK.lock().unwrap();

        let original_map_name = get_global_data()
            .map(|data| data.read().map_name.clone())
            .unwrap_or_default();

        crate::helpers::TheGameLogic::clear_start_new_game_request();
        crate::helpers::TheGameLogic::request_start_new_game();
        START_NEW_GAME_REQUEST_AT_INIT_ENTRY.with(|slot| slot.set(false));

        if let Some(global) = get_global_data() {
            let mut global = global.write();
            global.map_name = "__definitely_missing_startup_map__.map".to_string();
        }

        let mut logic = GameLogic::new();
        logic.set_game_mode(GAME_SKIRMISH);

        let _ = logic.start_new_game_now(false);

        assert!(
            !START_NEW_GAME_REQUEST_AT_INIT_ENTRY.with(|slot| slot.get()),
            "startup request must be cleared before initialize_game() begins"
        );

        if let Some(global) = get_global_data() {
            let mut global = global.write();
            global.map_name = original_map_name;
        }
        crate::helpers::TheGameLogic::clear_start_new_game_request();
    }

    #[test]
    fn test_difficulty_conversion() {
        assert_eq!(Difficulty::from(GameDifficulty::Easy), Difficulty::Easy);
        assert_eq!(Difficulty::from(GameDifficulty::Normal), Difficulty::Normal);
        assert_eq!(Difficulty::from(GameDifficulty::Hard), Difficulty::Hard);
        assert_eq!(Difficulty::from(GameDifficulty::Brutal), Difficulty::Brutal);
    }
}

#[cfg(test)]
#[path = "receiving_map_definition_tests.rs"]
mod receiving_map_definition_tests;
