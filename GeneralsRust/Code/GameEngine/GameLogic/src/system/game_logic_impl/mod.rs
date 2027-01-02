//! Legacy GameLogic compatibility surface and world-owned object lifecycle.


use crate::ai::Pathfinder;
use crate::common::{
    Bool, Coord3D, Int, ObjectID, Real,
    UnsignedInt,
};
use crate::control_bar::ControlBarOverrides;
use crate::object::Object;
use crate::player::PlayerList;
use crate::system::cave_system::CaveSystem;
use crate::system::engine_stores::{EngineStores, WorldServices};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};

pub(crate) use crate::object::collide::partition_manager::PartitionManager;
pub use generals_game_domain::primitives::GAME_INTERNET;
pub use generals_game_domain::primitives::GAME_LAN;
pub use generals_game_domain::primitives::GAME_NONE;
pub use generals_game_domain::primitives::GAME_REPLAY;
pub use generals_game_domain::primitives::GAME_SHELL;
pub use generals_game_domain::primitives::GAME_SINGLE_PLAYER;
pub use generals_game_domain::primitives::GAME_SKIRMISH;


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
pub struct RadarUpdate {
    pub(crate) player_id: Int,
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

#[derive(Debug)]
pub(crate) struct HostObjectIndex {
    pub(crate) cell_size: Real,
}

impl Default for HostObjectIndex {
    fn default() -> Self { Self::new() }
}

impl HostObjectIndex {
    pub(crate) fn new() -> Self { Self { cell_size: 40.0 } }
    pub(crate) fn find_objects_in_radius(&self, _center: Coord3D, _radius: Real) -> Vec<ObjectID> { Vec::new() }
}

impl PartitionManager {
    pub(crate) fn find_objects_in_radius_by_center(&self, center: Coord3D, radius: Real) -> Vec<ObjectID> { self.host.find_objects_in_radius(center, radius) }
}

mod destruction;
mod scheduling;
pub(crate) use destruction::Destruction;
pub(crate) use scheduling::Schedule;

pub(crate) struct GameLogic {
    width: Real,
    height: Real,
    frame: Arc<AtomicU32>,
    game_time: f32,
    random_seed: u64,
    object_ids: Arc<crate::system::engine_stores::ObjectIds>,
    all_objects: Vec<ObjectID>,
    objects: Arc<crate::object::registry::ObjectRegistry>,
    pathfinding_owner: Option<Arc<EngineStores>>,
    world_services: Option<Weak<WorldServices>>,
    cave_system: CaveSystem,
    partition: Arc<RwLock<PartitionManager>>,
    game_mode: Int,
    game_paused: Bool,
    loading_map: Bool,
    is_scoring_enabled: Bool,
    show_behind_building_markers: Bool,
    draw_icon_ui: Bool,
    show_dynamic_lod: Bool,
    players: Arc<RwLock<PlayerList>>,
    schedule: Arc<Mutex<Schedule>>,
    buildable_status_overrides: HashMap<String, Int>,
    pub(crate) control_bar_overrides: ControlBarOverrides,
    pub(crate) last_update_was_empty_noop: bool,
    pub(crate) empty_world_tick: UnsignedInt,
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
            frame: Arc::default(),
            game_time: 0.0,
            random_seed: 0,
            object_ids: Arc::default(),
            all_objects: Vec::new(),
            objects: Arc::default(),
            pathfinding_owner: None,
            world_services: None,
            cave_system: CaveSystem::new(),
            partition,
            game_mode: GAME_NONE,
            game_paused: false,
            loading_map: false,
            is_scoring_enabled: true,
            show_behind_building_markers: true,
            draw_icon_ui: true,
            show_dynamic_lod: true,
            players: Arc::default(),
            schedule: Arc::default(),
            buildable_status_overrides: HashMap::new(),
            control_bar_overrides: Default::default(),
            last_update_was_empty_noop: false,
            empty_world_tick: 0,
        }
    }

    pub(crate) fn new_with_world_services(services: Arc<WorldServices>) -> Self {
        let mut logic = Self::with_partition(Arc::clone(&services.logic_managers().partition));
        logic.control_bar_overrides = Arc::clone(services.control_bar_overrides());
        logic.objects = Arc::clone(services.object_registry());
        logic.players = Arc::clone(services.players());
        logic.schedule = Arc::clone(&services.schedule);
        logic.object_ids = Arc::clone(&services.object_ids);
        logic.frame = Arc::clone(&services.logic_clock);
        logic.world_services = Some(Arc::downgrade(&services));
        logic
    }

    pub(crate) fn partition_weak(&self) -> Weak<RwLock<PartitionManager>> { Arc::downgrade(&self.partition) }
    pub(crate) fn owning_world_services(&self) -> Option<Arc<WorldServices>> {
        self.pathfinding_owner.as_ref().map(|o| Arc::clone(o.services())).or_else(|| self.world_services.as_ref().and_then(Weak::upgrade))
    }
    pub(crate) fn owned_pathfinder_handle(&self) -> Option<Arc<RwLock<Pathfinder>>> {
        self.owning_world_services()?.core_ai()?.read().ok()?.pathfinder()
    }

    pub(crate) fn get_draw_icon_ui(&self) -> Bool { self.draw_icon_ui }
    pub(crate) fn set_draw_icon_ui(&mut self, enabled: Bool) { self.draw_icon_ui = enabled; }
    pub(crate) fn get_show_behind_building_markers(&self) -> Bool { self.show_behind_building_markers }
    pub(crate) fn set_show_behind_building_markers(&mut self, enabled: Bool) { self.show_behind_building_markers = enabled; }
    pub(crate) fn is_scoring_enabled(&self) -> Bool { self.is_scoring_enabled }
    pub(crate) fn reset(&mut self) {
        self.clear_all_objects();
        self.set_current_frame(0);
        self.game_time = 0.0;
        self.game_mode = GAME_NONE;
        self.game_paused = false;
        self.last_update_was_empty_noop = false;
        self.empty_world_tick = 0;
    }

    pub(crate) fn partition_manager(&self) -> RwLockReadGuard<'_, PartitionManager> { crate::read_or_recover(&self.partition) }
    pub(crate) fn partition_manager_mut(&mut self) -> RwLockWriteGuard<'_, PartitionManager> { crate::write_or_recover(&self.partition) }
    pub(crate) fn set_game_mode(&mut self, mode: Int) { self.game_mode = mode; }
    pub(crate) fn get_game_mode(&self) -> Int { self.game_mode }
    pub(crate) fn is_in_multiplayer_game(&self) -> Bool { self.game_mode == GAME_LAN || self.game_mode == GAME_INTERNET }
    pub(crate) fn is_in_skirmish_game(&self) -> Bool { self.game_mode == GAME_SKIRMISH }
    pub(crate) fn is_loading_map(&self) -> Bool { self.loading_map }
    pub(crate) fn update_objects_changed_trigger_areas(&mut self) {}

    pub(crate) fn set_current_frame(&mut self, frame: u64) { self.frame.store(frame as u32, Ordering::Relaxed); }

    #[cfg(test)]
    pub(crate) fn admit_radar_owner_for_test(&mut self, _owner: &Arc<RwLock<Object>>) {}
    #[cfg(test)]
    pub(crate) fn run_normal_updates_for_test(&mut self, frame: u32) { self.set_current_frame(frame.into()); }
}

fn try_game_logic_mutex() -> Option<Arc<Mutex<GameLogic>>> {
    crate::system::engine_stores::try_active_services().map(|s| s.game_logic_mutex())
}

fn game_logic_mutex() -> Arc<Mutex<GameLogic>> {
    try_game_logic_mutex().unwrap_or_else(|| {
        panic!("GameLogic mutex requires with_active_stores / with_world_services (no process bag)")
    })
}

pub(crate) fn get_game_logic() -> Arc<Mutex<GameLogic>> {
    crate::system::object_data_provider::ensure_object_data_provider();
    game_logic_mutex()
}

pub(crate) fn try_get_game_logic() -> Option<Arc<Mutex<GameLogic>>> {
    crate::system::object_data_provider::ensure_object_data_provider();
    try_game_logic_mutex()
}

pub(crate) fn try_current_frame() -> Result<UnsignedInt, String> {
    crate::system::engine_stores::try_active_services()
        .map(|services| services.logic_frame())
        .ok_or_else(|| "a current frame requires a receiving match".to_owned())
}

pub(crate) fn current_frame() -> UnsignedInt {
    try_current_frame().unwrap_or(0)
}

pub(crate) fn reset_game_logic() -> Result<(), String> {
    let logic = game_logic_mutex();
    let mut guard = logic.lock().map_err(|_| "GameLogic mutex poisoned".to_string())?;
    guard.reset();
    Ok(())
}

#[cfg(test)]
mod destruction_tests;

#[cfg(test)]
mod player_tests;
#[cfg(test)]
mod scheduling_tests;
