//! Minimal compatibility stub for `system::game_logic`.
//! Preserves exact external types, fields, enums, consts, traits, free fns,
//! and method signatures without legacy simulation logic.

#![allow(dead_code, unused_variables, unused_mut)]

use crate::ai::Pathfinder;
use crate::common::{
    AsciiString, Bool, Coord3D, Int, ObjectID, ObjectShroudStatus, ObjectStatusMaskType,
    PlayerMaskType, Real, ThingTemplate, UnsignedInt,
};
use crate::control_bar::ControlBarOverrides;
use crate::damage::{DamageType, DeathType};
use crate::helpers::{CameraTimeObservation, LoadScreenHooks};
use crate::messages::GameMessage;
use crate::modules::{SleepyUpdatePhase, UpdateModuleInterface, UpdateModulePtr, UpdateSleepTime};
use crate::object::body::active_body::BodyDefinitionCatalog;
use crate::object::collide::collision_system::CollisionSystem;
use crate::object::object_factory::ObjectFactory;
use crate::object::w3d_ghost_object::{W3DGhostSceneId, W3DGhostSnapshotCapture};
use crate::object::{BehaviorModuleHandle, Object, ObjectWorld, W3DGhostObjectManager};
use crate::player::{Player, PlayerIndex, PlayerList, RadarEdgeServices};
use crate::scripting::engine::{ScriptEngine, ScriptEngineHandle, ScriptExecutionDriver};
use crate::system::cave_system::CaveSystem;
use crate::system::engine_stores::{EngineStores, WorldServices};
use crate::team::Team;
use crate::terrain::TerrainLogic;
use crate::upgrade::UpgradeCenter;
use crate::weapon::WeaponBonusSet;
use game_engine::System::CampaignManagerXferState;
use game_engine::common::audio::AudioEventRts;
use game_engine::common::common_services::LogicRandom;
use game_engine::common::crc::WordCrc;
use game_engine::common::recorder::Recorder;
use game_engine::common::thing::module_factory::ModuleFactory;
use game_engine::common::thing::thing_factory::ThingFactory;
use game_engine::common::thing::update_module::{
    MinefieldFootprint, MinefieldServiceError, UpgradeProductionObservation,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};

pub use crate::object::collide::partition_manager::PartitionManager;
pub use generals_game_domain::primitives::{
    GAME_INTERNET, GAME_LAN, GAME_NONE, GAME_REPLAY, GAME_SHELL, GAME_SINGLE_PLAYER, GAME_SKIRMISH,
};

pub const MAX_SLOTS: usize = 32;

#[derive(Debug, Clone, Default)]
pub struct Snapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildableStatus {
    Available,
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrcMode {
    Disabled,
    Cached,
    Recalc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameMode {
    Skirmish,
}

pub trait SubsystemInterface: Send + Sync {
    fn update(&mut self, _delta_time: f32) {}
}

pub fn set_fp_mode() {}

pub(crate) fn send_object_created_borrowed(_object: &mut Object, _object_arc: &Arc<RwLock<Object>>) {}

#[derive(Debug, Clone)]
pub enum GameLogicError {
    ObjectNotFound(ObjectID),
    PhysicsError(String),
    ScriptError(String),
    AIError(String),
    InvalidState(String),
    CommandError(String),
    VisionError(String),
    Generic(String),
}

impl std::fmt::Display for GameLogicError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GameLogicError::ObjectNotFound(id) => write!(f, "Object not found: {}", id),
            GameLogicError::PhysicsError(msg) => write!(f, "Physics error: {}", msg),
            GameLogicError::ScriptError(msg) => write!(f, "Script error: {}", msg),
            GameLogicError::AIError(msg) => write!(f, "AI error: {}", msg),
            GameLogicError::InvalidState(msg) => write!(f, "Invalid state: {}", msg),
            GameLogicError::CommandError(msg) => write!(f, "Command error: {}", msg),
            GameLogicError::VisionError(msg) => write!(f, "Vision error: {}", msg),
            GameLogicError::Generic(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for GameLogicError {}

#[derive(Debug, Clone)]
pub enum GameEvent {
    ObjectCreated(ObjectID),
    ObjectDestroyed(ObjectID),
    DamageDealt { attacker: ObjectID, target: ObjectID, amount: f32 },
    RadarUpdate { player_id: Int, position: (f32, f32), event_type: RadarEventType },
    BeaconPlaced { player_id: Int, position: Coord3D, text: Option<AsciiString> },
    BeaconRemoved { player_id: Int, position: Coord3D },
    BeaconTextUpdated { player_id: Int, position: Coord3D, text: AsciiString },
    VictoryConditionMet { player_id: Int, condition_name: String },
}

#[derive(Debug, Clone)]
pub enum GameCommand {
    MoveUnit { player_id: Int, unit_ids: Vec<ObjectID>, target_position: (f32, f32, f32) },
    AttackTarget { player_id: Int, attacker_ids: Vec<ObjectID>, target_id: ObjectID },
    BuildStructure { player_id: Int, builder_id: ObjectID, structure_type: String, position: (f32, f32) },
    UseSpecialPower { player_id: Int, power_name: String, target_position: Option<(f32, f32, f32)> },
}

#[derive(Debug, Clone)]
pub struct RadarUpdate {
    pub player_id: Int,
    pub position: (f32, f32),
    pub event_type: RadarEventType,
}

#[derive(Debug, Clone, Copy)]
pub enum RadarEventType {
    UnitCreated,
    UnitDestroyed,
    BaseAttacked,
    EnemyDetected,
    BeaconPlaced,
    BeaconRemoved,
}

#[derive(Debug, Default)]
pub struct PhysicsWorld;

impl PhysicsWorld {
    pub fn new() -> Self { Self }
}

#[derive(Debug)]
pub struct HostObjectIndex {
    pub(crate) cell_size: Real,
}

impl Default for HostObjectIndex {
    fn default() -> Self { Self::new() }
}

impl HostObjectIndex {
    pub fn new() -> Self { Self { cell_size: 40.0 } }
    pub fn find_objects_in_radius(&self, _center: Coord3D, _radius: Real) -> Vec<ObjectID> { Vec::new() }
    pub fn update(&mut self) -> Result<(), GameLogicError> { Ok(()) }
    pub fn contains_object(&self, _object_id: ObjectID) -> bool { false }
    pub fn add_object(&mut self, _object_id: ObjectID, _position: (f32, f32, f32)) {}
    pub fn remove_object(&mut self, _object_id: ObjectID) {}
    pub fn attach_object_ghost(&mut self, _object_id: ObjectID, _eligible: bool, _manager: &mut W3DGhostObjectManager) -> Option<W3DGhostSceneId> { None }
    pub fn detach_object_ghost(&mut self, _object_id: ObjectID, _manager: &mut W3DGhostObjectManager) -> bool { false }
    pub fn update_orphaned_ghosts(&mut self, _player_index: usize, _current_status: impl Fn(W3DGhostSceneId) -> ObjectShroudStatus, _manager: &mut W3DGhostObjectManager) {}
    pub fn rebuild(&mut self) {}
    pub fn register_object(&mut self, _object_id: ObjectID, _x: f32, _y: f32) {}
    pub fn cell_size(&self) -> Real { self.cell_size }
    pub fn clear(&mut self) {}
}

impl PartitionManager {
    pub fn contains_object(&self, object_id: ObjectID) -> bool { self.host.contains_object(object_id) }
    pub fn cell_size(&self) -> Real { self.host.cell_size() }
    pub fn add_object(&mut self, object_id: ObjectID, position: (f32, f32, f32)) { self.host.add_object(object_id, position) }
    pub fn remove_object(&mut self, object_id: ObjectID) { self.host.remove_object(object_id) }
    pub fn rebuild(&mut self) { self.host.rebuild() }
    pub fn attach_object_ghost(&mut self, object_id: ObjectID, eligible: bool, manager: &mut W3DGhostObjectManager) -> Option<W3DGhostSceneId> { self.host.attach_object_ghost(object_id, eligible, manager) }
    pub fn detach_object_ghost(&mut self, object_id: ObjectID, manager: &mut W3DGhostObjectManager) -> bool { self.host.detach_object_ghost(object_id, manager) }
    pub fn register_object_at(&mut self, object_id: ObjectID, x: f32, y: f32) { self.host.register_object(object_id, x, y); }
    pub fn find_objects_in_radius_by_center(&self, center: Coord3D, radius: Real) -> Vec<ObjectID> { self.host.find_objects_in_radius(center, radius) }
    pub fn update_orphaned_ghosts(&mut self, player_index: usize, current_status: impl Fn(W3DGhostSceneId) -> ObjectShroudStatus, manager: &mut W3DGhostObjectManager) { self.host.update_orphaned_ghosts(player_index, current_status, manager); }
}

pub trait UpgradeCompletionServices {
    fn observation(&self, owner: &Object, frame: u32) -> UpgradeProductionObservation;
    fn complete(&mut self, logic: &mut GameLogic, object_id: ObjectID, upgrade_name: &str);
}

pub struct GameLogic {
    width: Real,
    height: Real,
    frame: UnsignedInt,
    game_time: f32,
    random_seed: u64,
    next_object_id: ObjectID,
    all_objects: Vec<ObjectID>,
    objects: HashMap<ObjectID, Arc<RwLock<Object>>>,
    pathfinding_owner: Option<Arc<EngineStores>>,
    world_services: Option<Weak<WorldServices>>,
    cave_system: CaveSystem,
    partition: Arc<RwLock<PartitionManager>>,
    game_mode: Int,
    game_paused: Bool,
    loading_map: Bool,
    loading_save: Bool,
    is_scoring_enabled: Bool,
    show_behind_building_markers: Bool,
    draw_icon_ui: Bool,
    show_dynamic_lod: Bool,
    standalone_rank_level_limit: Int,
    buildable_status_overrides: HashMap<String, Int>,
    global_weapon_bonus_set: WeaponBonusSet,
    pub(crate) control_bar_overrides: ControlBarOverrides,
    pub last_update_was_empty_noop: bool,
    pub empty_world_tick: UnsignedInt,
}

impl Default for GameLogic {
    fn default() -> Self {
        Self::with_partition(Arc::new(RwLock::new(PartitionManager::new())))
    }
}

impl GameLogic {
    fn with_partition(partition: Arc<RwLock<PartitionManager>>) -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            frame: 0,
            game_time: 0.0,
            random_seed: 0,
            next_object_id: 1,
            all_objects: Vec::new(),
            objects: HashMap::new(),
            pathfinding_owner: None,
            world_services: None,
            cave_system: CaveSystem::new(),
            partition,
            game_mode: GAME_NONE,
            game_paused: false,
            loading_map: false,
            loading_save: false,
            is_scoring_enabled: true,
            show_behind_building_markers: true,
            draw_icon_ui: true,
            show_dynamic_lod: true,
            standalone_rank_level_limit: crate::player::DEFAULT_RANK_LEVEL_LIMIT,
            buildable_status_overrides: HashMap::new(),
            global_weapon_bonus_set: WeaponBonusSet::new(),
            control_bar_overrides: Default::default(),
            last_update_was_empty_noop: false,
            empty_world_tick: 0,
        }
    }

    pub fn new() -> Self { Self::default() }

    pub fn new_with_engine_stores(engine_stores: Arc<EngineStores>) -> Self {
        let mut logic = Self::with_partition(Arc::clone(&engine_stores.services().logic_managers().partition));
        logic.control_bar_overrides = Arc::clone(engine_stores.services().control_bar_overrides());
        logic.pathfinding_owner = Some(engine_stores);
        logic
    }

    pub(crate) fn new_with_world_services(services: Arc<WorldServices>) -> Self {
        let mut logic = Self::with_partition(Arc::clone(&services.logic_managers().partition));
        logic.control_bar_overrides = Arc::clone(services.control_bar_overrides());
        logic.world_services = Some(Arc::downgrade(&services));
        logic
    }

    pub(crate) fn partition_weak(&self) -> Weak<RwLock<PartitionManager>> { Arc::downgrade(&self.partition) }
    pub(crate) fn owning_world_services(&self) -> Option<Arc<WorldServices>> {
        self.pathfinding_owner.as_ref().map(|o| Arc::clone(o.services())).or_else(|| self.world_services.as_ref().and_then(Weak::upgrade))
    }
    pub(crate) fn owned_pathfinder_handle(&self) -> Option<Arc<RwLock<Pathfinder>>> {
        self.pathfinding_owner.as_ref()?.ai().read().ok()?.pathfinder()
    }
    pub(crate) fn cave_system(&self) -> &CaveSystem { &self.cave_system }
    pub(crate) fn cave_system_mut(&mut self) -> &mut CaveSystem { &mut self.cave_system }
    pub(crate) fn owned_object_world(&self) -> Option<ObjectWorld> { self.owning_world_services().map(|s| ObjectWorld::of(&s)) }
    pub(crate) fn owned_player_list(&self) -> Option<Arc<RwLock<PlayerList>>> { self.owning_world_services().map(|s| Arc::clone(s.players())) }
    pub(crate) fn script_engine_slot(&self) -> ScriptEngineHandle {
        match self.owning_world_services() {
            Some(s) => s.scripts().engine().clone(),
            None => crate::scripting::engine::get_script_engine(),
        }
    }

    pub fn last_update_was_empty_noop(&self) -> bool { self.last_update_was_empty_noop }
    pub fn get_draw_icon_ui(&self) -> Bool { self.draw_icon_ui }
    pub fn set_draw_icon_ui(&mut self, enabled: Bool) { self.draw_icon_ui = enabled; }
    pub fn get_show_behind_building_markers(&self) -> Bool { self.show_behind_building_markers }
    pub fn set_show_behind_building_markers(&mut self, enabled: Bool) { self.show_behind_building_markers = enabled; }
    pub fn set_show_dynamic_lod(&mut self, enabled: Bool) { self.show_dynamic_lod = enabled; }
    pub fn is_scoring_enabled(&self) -> Bool { self.is_scoring_enabled }
    pub fn set_scoring_enabled(&mut self, enabled: Bool) { self.is_scoring_enabled = enabled; }
    pub fn set_rank_level_limit(&mut self, level: Int) { self.standalone_rank_level_limit = level.max(1); }
    pub fn set_buildable_status_override(&mut self, template_name: &str, status: Int) {
        if !template_name.is_empty() { self.buildable_status_overrides.insert(template_name.to_string(), status); }
    }
    pub fn find_buildable_status_override(&self, template_name: &str) -> Option<Int> { self.buildable_status_overrides.get(template_name).copied() }
    pub fn init(&mut self) {}
    pub fn reset(&mut self) { self.frame = 0; self.game_time = 0.0; self.game_mode = GAME_NONE; self.last_update_was_empty_noop = false; self.empty_world_tick = 0; }

    pub fn update(&mut self, _frame: u32, _observe_camera: impl FnOnce() -> Option<CameraTimeObservation>) -> Result<(), GameLogicError> { Ok(()) }
    pub fn update_with_script_phase(&mut self, _frame: u32, _script_engine: &ScriptEngine, _scripts: &mut dyn FnMut(&mut Self) -> Result<(), GameLogicError>, _observe_camera: impl FnOnce() -> Option<CameraTimeObservation>) -> Result<(), GameLogicError> { Ok(()) }

    pub fn clear_frame_events(&mut self) -> Result<(), GameLogicError> { Ok(()) }
    pub fn partition_manager(&self) -> RwLockReadGuard<'_, PartitionManager> { crate::read_or_recover(&self.partition) }
    pub fn partition_manager_mut(&mut self) -> RwLockWriteGuard<'_, PartitionManager> { crate::write_or_recover(&self.partition) }
    pub fn update_orphaned_w3d_ghosts(&mut self) {}
    pub fn get_crc(&self, _mode: CrcMode) -> UnsignedInt { 0 }

    pub(crate) fn set_ocl_lifetime_range(&mut self, _owner: &Arc<RwLock<Object>>, _min: u32, _max: u32, _random: &mut dyn LogicRandom) -> Result<(), String> { Ok(()) }
    pub fn friend_awaken_update_module(&mut self, _module: &UpdateModulePtr, _when_to_wake_up: UnsignedInt) {}
    pub fn get_number_sleepy_updates(&self) -> usize { 0 }
    pub fn register_sleepy_update_module(&mut self, _object_id: ObjectID, _module: UpdateModulePtr, _wake_frame: UnsignedInt) {}
    pub fn unregister_update_module(&mut self, _object_id: ObjectID, _module: UpdateModulePtr) {}

    pub fn cleanup_dead_objects(&mut self) -> Result<(), GameLogicError> { Ok(()) }
    pub fn register_object(&mut self, _object: Arc<RwLock<Object>>) -> Result<ObjectID, GameLogicError> { Ok(0) }
    pub fn admit_object(&mut self, _object: Arc<RwLock<Object>>) -> Result<ObjectID, GameLogicError> { Ok(0) }
    pub fn register_object_with_partition(&mut self, _object_id: ObjectID, _object: &Arc<RwLock<Object>>) {}
    pub(crate) fn register_scaffold_with_partition(&mut self, _object_id: ObjectID, _object: &Arc<RwLock<Object>>) -> Result<(), String> { Ok(()) }
    pub fn track_object_in_update_list(&mut self, _object: Arc<RwLock<Object>>) -> Result<ObjectID, GameLogicError> { Ok(0) }
    pub(crate) fn track_object_in_update_list_with_borrowed_head(&mut self, _object: Arc<RwLock<Object>>, _borrowed_head: Option<&mut Object>) -> Result<ObjectID, GameLogicError> { Ok(0) }
    pub fn destroy_object(&mut self, _object_id: ObjectID) {}
    pub(crate) fn destroy_object_with_borrowed_owner(&mut self, _object: &mut Object) {}
    pub fn find_object_by_id(&self, object_id: ObjectID) -> Option<Arc<RwLock<Object>>> { self.objects.get(&object_id).cloned() }
    pub fn allocate_object_id(&mut self) -> ObjectID { let id = self.next_object_id; self.next_object_id = id.wrapping_add(1).max(1); id }
    pub fn get_object_id_counter(&self) -> ObjectID { self.next_object_id }
    pub fn get_all_object_ids(&self) -> &[ObjectID] { &self.all_objects }
    pub(crate) fn contains_object_id(&self, object_id: ObjectID) -> bool { self.objects.contains_key(&object_id) }
    pub fn get_object_count(&self) -> usize { self.objects.len() }
    pub fn get_frame(&self) -> UnsignedInt { self.frame }
    pub fn set_dimensions(&mut self, width: Real, height: Real) { self.width = width; self.height = height; }
    pub fn get_width(&self) -> Real { self.width }
    pub fn get_height(&self) -> Real { self.height }
    pub fn set_game_mode(&mut self, mode: Int) { self.game_mode = mode; }
    pub fn get_game_mode(&self) -> Int { self.game_mode }
    pub fn is_in_single_player_game(&self) -> Bool { self.game_mode == GAME_SINGLE_PLAYER }
    pub fn is_in_multiplayer_game(&self) -> Bool { self.game_mode == GAME_LAN || self.game_mode == GAME_INTERNET }
    pub fn is_in_skirmish_game(&self) -> Bool { self.game_mode == GAME_SKIRMISH }
    pub fn set_loading_map(&mut self, loading: Bool) { self.loading_map = loading; }
    pub fn is_loading_map(&self) -> Bool { self.loading_map }
    pub fn queue_command(&mut self, _command: GameCommand) {}
    pub fn queue_objects_changed_trigger_areas(&mut self, _object_id: ObjectID) {}
    pub fn update_objects_changed_trigger_areas(&mut self) {}
    pub fn get_object(&self, object_id: ObjectID) -> Option<Arc<RwLock<Object>>> { self.objects.get(&object_id).cloned() }
    pub fn get_object_mut(&mut self, object_id: ObjectID) -> Option<Arc<RwLock<Object>>> { self.objects.get(&object_id).cloned() }
    pub fn get_player(&self, _player_id: u32) -> Option<Arc<RwLock<Player>>> { None }
    pub fn get_player_mut(&mut self, _player_id: u32) -> Option<Arc<RwLock<Player>>> { None }
    pub fn get_current_frame(&self) -> u64 { self.frame as u64 }
    pub fn set_current_frame(&mut self, frame: u64) { self.frame = frame as UnsignedInt; }
    pub fn get_random_seed(&self) -> u64 { self.random_seed }
    pub fn set_random_seed(&mut self, seed: u64) { self.random_seed = seed; }
    pub fn clear_all_objects(&mut self) { self.all_objects.clear(); self.objects.clear(); }
    pub fn get_global_weapon_bonus_set(&self) -> &WeaponBonusSet { &self.global_weapon_bonus_set }
    pub fn set_defaults(&mut self, loading_save_game: bool) { self.frame = 0; if !loading_save_game { self.next_object_id = 1; } }
    pub fn process_destroy_list(&mut self) -> Result<(), GameLogicError> { Ok(()) }
    pub fn select_object(&mut self, _object_id: ObjectID, _create_new_selection: bool, _player_mask: PlayerMaskType, _affect_client: bool) {}
    pub fn deselect_object(&mut self, _object_id: ObjectID, _player_mask: PlayerMaskType, _affect_client: bool) {}
    pub fn start_new_game(&mut self, _loading_save_game: bool) {}

    pub fn admit_campaign_context(&mut self, _campaign: &CampaignManagerXferState) {}
    pub fn set_control_bar_override(&mut self, command_set_name: &str, slot: i32, command_button_name: Option<&str>) {
        crate::write_or_recover(&self.control_bar_overrides).set_button(command_set_name, slot, command_button_name);
    }
    pub fn find_control_bar_override(&self, command_set_name: &str, slot: i32) -> Option<Option<String>> {
        crate::read_or_recover(&self.control_bar_overrides).button(command_set_name, slot).map(|v| v.map(str::to_owned))
    }
    pub fn is_game_paused(&self) -> bool { self.game_paused }
    pub fn set_game_paused(&mut self, paused: bool, _pause_music: bool) { self.game_paused = paused; }
    pub fn load_post_process(&mut self) -> Result<(), String> { Ok(()) }

    #[cfg(test)]
    pub(crate) fn admit_radar_owner_for_test(&mut self, _owner: &Arc<RwLock<Object>>) {}
    #[cfg(test)]
    pub(crate) fn run_owned_production_updates_for_test(&mut self, frame: u32, _services: &mut dyn UpgradeCompletionServices) { self.frame = frame; }
    #[cfg(test)]
    pub(crate) fn run_normal_updates_for_test(&mut self, frame: u32) { self.frame = frame; }
}

fn try_game_logic_mutex() -> Option<&'static Mutex<GameLogic>> {
    if let Some(core) = crate::system::engine_stores::published_core_for_game_logic() {
        Some(core.game_logic_mutex())
    } else {
        crate::system::engine_stores::try_active_services().map(|s| s.game_logic_mutex())
    }
}

fn game_logic_mutex() -> &'static Mutex<GameLogic> {
    try_game_logic_mutex().unwrap_or_else(|| {
        panic!("GameLogic mutex requires with_active_stores / with_world_services (no process bag)")
    })
}

pub fn get_game_logic() -> &'static Mutex<GameLogic> {
    crate::system::object_data_provider::ensure_object_data_provider();
    game_logic_mutex()
}

pub fn try_get_game_logic() -> Option<&'static Mutex<GameLogic>> {
    crate::system::object_data_provider::ensure_object_data_provider();
    try_game_logic_mutex()
}

pub(crate) struct InUpdateFrameGuard {
    services: Arc<WorldServices>,
    previous: u32,
}

impl Drop for InUpdateFrameGuard {
    fn drop(&mut self) {
        self.services
            .session_flags()
            .in_update_frame_plus_one
            .store(self.previous, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) fn enter_update_frame(frame: UnsignedInt) -> InUpdateFrameGuard {
    let services = crate::system::engine_stores::active_services();
    let previous = services.session_flags().in_update_frame_plus_one.swap(
        frame.saturating_add(1),
        std::sync::atomic::Ordering::Relaxed,
    );
    InUpdateFrameGuard { services, previous }
}

pub fn try_current_frame() -> Result<UnsignedInt, String> {
    if let Some(services) = crate::system::engine_stores::try_active_services() {
        let plus = services.session_flags().in_update_frame_plus_one.load(std::sync::atomic::Ordering::Relaxed);
        if plus != 0 {
            return Ok(plus - 1);
        }
    }
    let mutex = try_game_logic_mutex().ok_or_else(|| {
        "GameLogic mutex requires with_active_stores / with_world_services (no process bag)".to_string()
    })?;
    mutex.lock().map(|logic| logic.get_frame()).map_err(|_| "GameLogic mutex poisoned".to_string())
}

pub fn current_frame() -> UnsignedInt {
    try_current_frame().unwrap_or(0)
}

pub fn init_game_logic() -> Result<(), String> {
    let mut guard = game_logic_mutex().lock().map_err(|_| "GameLogic mutex poisoned".to_string())?;
    guard.init();
    Ok(())
}

pub fn reset_game_logic() -> Result<(), String> {
    let mut guard = game_logic_mutex().lock().map_err(|_| "GameLogic mutex poisoned".to_string())?;
    guard.reset();
    Ok(())
}

pub fn update_game_logic_with_load_screen_hooks(
    _hooks: &mut dyn LoadScreenHooks,
    _observe_camera: impl FnOnce() -> Option<CameraTimeObservation>,
) -> Result<(), String> {
    Ok(())
}

pub fn update_game_logic(
    _observe_camera: impl FnOnce() -> Option<CameraTimeObservation>,
) -> Result<(), String> {
    Ok(())
}

