//! C++ engine services separated from the standalone Core AI runtime.
//!
//! Main owns `WorldServices`: content upgrades, shroud and client visuals.
//! Constructing it never constructs Core AI or selects a world. Core's
//! reference runtime owns `EngineStores`, which adds mandatory AI and AIData.
//! The existing publication stack remains a bounded migration aid for legacy
//! presentation callbacks. It carries services independently of Core runtime;
//! asking for Core AI inside a Main service scope is an explicit error.
//! Unscoped `active` / `active_services` panic: there is no process-wide
//! fallback bag. Prefer passing `Arc<WorldServices>` / `EngineStores`.
use crate::ai::AI;
use crate::helpers::{ClientVisualState, EvaState, InGameUIState};
use crate::system::game_logic::RadarUpdate;
use crate::system::shroud_manager::ShroudManager;
use crate::system::world_logic_managers::WorldLogicManagers;
use crate::upgrade::center::UpgradeCenter;
use game_engine::common::common_services::{self, CommonServices};
use game_engine::common::ini::ini_ai_data::{self, AIDataStore};
use game_engine::common::owned_lock::ProjectedRwLock;
use game_engine::common::system::upgrade as common_upgrade;
use parking_lot::RwLock as ParkingRwLock;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize};
use std::sync::{Arc, LazyLock, Mutex, RwLock, OnceLock};

/// Per-world session flags formerly process atomics on `TheGameLogic` bridge.
pub struct SessionLogicFlags {
    pub game_paused: AtomicBool,
    pub game_pause_music: AtomicBool,
    pub intro_movie_playing: AtomicBool,
    pub start_new_game_requested: AtomicBool,
    pub game_start_rank_points: AtomicI32,
    pub global_difficulty: AtomicI32,
    pub local_allied_victory: AtomicBool,
    pub local_allied_defeat: AtomicBool,
    pub single_alliance_remaining: AtomicBool,
    pub victory_flags_from_live: AtomicBool,
    pub local_player_defeated: AtomicBool,
    pub hulk_max_lifetime_override: AtomicI32,
    pub input_enabled: AtomicBool,
    pub radar_attack_glow: AtomicBool,
    pub script_temp_group_id: AtomicU32,
    /// C++ ScriptGroup default-name counter (was process SCRIPT_GROUP_ID).
    pub script_group_name_id: AtomicU32,
    /// 0 = not inside GameLogic::update; else frame.saturating_add(1).
    pub in_update_frame_plus_one: AtomicU32,
    pub rogue_eva_disable_warned: AtomicBool,
    pub next_formation_id: AtomicU32,
    pub next_command_id: AtomicU32,
    pub object_manager_reset_count: AtomicUsize,
    pub next_drawable_id: AtomicU32,
}

impl Default for SessionLogicFlags {
    fn default() -> Self {
        Self {
            game_paused: AtomicBool::new(false),
            game_pause_music: AtomicBool::new(false),
            intro_movie_playing: AtomicBool::new(false),
            start_new_game_requested: AtomicBool::new(false),
            game_start_rank_points: AtomicI32::new(0),
            global_difficulty: AtomicI32::new(0),
            local_allied_victory: AtomicBool::new(false),
            local_allied_defeat: AtomicBool::new(false),
            single_alliance_remaining: AtomicBool::new(false),
            victory_flags_from_live: AtomicBool::new(false),
            local_player_defeated: AtomicBool::new(false),
            hulk_max_lifetime_override: AtomicI32::new(-1),
            input_enabled: AtomicBool::new(true),
            radar_attack_glow: AtomicBool::new(false),
            script_temp_group_id: AtomicU32::new(1),
            script_group_name_id: AtomicU32::new(0),
            in_update_frame_plus_one: AtomicU32::new(0),
            rogue_eva_disable_warned: AtomicBool::new(false),
            next_formation_id: AtomicU32::new(1),
            next_command_id: AtomicU32::new(1),
            object_manager_reset_count: AtomicUsize::new(0),
            next_drawable_id: AtomicU32::new(1),
        }
    }
}

/// A validated MSG_SET_REPLAY_CAMERA pose awaiting application by the
/// receiving client. C++ applies it synchronously inside
/// `GameLogic::logicMessageDispatcher` (GameLogicDispatch.cpp:1801-1825)
/// because the monolith shares `TheTacticalView`/`TheMouse`; in Rust the view
/// is receiving-client state, so the logic-side dispatch publishes plain
/// values here and the owning client applies them on its next update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingReplayCamera {
    pub position: [f32; 3],
    pub angle: f32,
    pub pitch: f32,
    pub zoom: f32,
    /// C++ `TheMouse->getMouseCursor()` integer recorded with the pose.
    pub cursor: i32,
    /// C++ `LookAtTranslator::m_currentPos` pixel recorded with the pose.
    pub pixel: (i32, i32),
    /// C++ `GameMessage::getPlayerIndex()` — original issuing player.
    pub player_index: i32,
}

/// Per-world renderer/visual hook callbacks consolidated under one lock.
/// Accessors clone the `Arc` (or swap out the old `Arc`) so the lock guard
/// is always dropped before any callback executes or drops.
#[derive(Default)]
struct EngineHooks {
    hlod_live_child_capture: Option<crate::object::draw::w3d_model_draw::HlodLiveChildCaptureHook>,
    model_obj_bounds: Option<crate::object::draw::w3d_model_draw::ModelBoundsHook>,
    pristine_bone_lookup: Option<crate::object::draw::w3d_model_draw::PristineBoneLookupHook>,
    sub_object_name: Option<crate::object::draw::w3d_model_draw::SubObjectNameHook>,
    w3d_ghost_snapshot_capture: Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureHook>,
    w3d_ghost_snapshot_capture_source:
        Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSourceHook>,
}

/// Ghost object managers consolidated under one lock (2 -> 1).
/// `map_boundary.rs` locks both together via [`WorldServices::ghosts`].
pub struct GhostObjectStores {
    pub ghost_objects: crate::object::ghost_object::GhostObjectManager,
    pub w3d_ghost_objects: crate::object::w3d_ghost_object::W3DGhostObjectManager,
}

/// Per-world definition & overlay stores consolidated under one lock (7 -> 1).
/// Callers must drop guards before calling helpers that may lock another store
/// (e.g., `parse_object_creation_lists_from_str` runs before locking `ocl_store`).
pub struct WorldDefStores {
    pub weapon_store: Option<crate::weapon::WeaponStore>,
    pub ocl_store: Option<crate::object_creation_list::store::ObjectCreationListStore>,
    pub special_power_store: crate::object::special_power_template::SpecialPowerStore,
    pub tech_tree: crate::upgrade::prerequisites::TechTree,
    pub rank_info_store: crate::system::rank_info::RankInfoStore,
    pub map_string_overlay: std::collections::HashMap<String, String>,
    pub armor_definitions: generals_sim::armor::ArmorDefinitions,
}

/// Presentation UI bridge state and visual hooks consolidated under one lock (3 -> 1).
/// All accessors are pure leaf reads/clones/swaps; lock guards drop before any
/// callback execution or old-`Arc` drop.
#[derive(Default)]
pub struct PresentationBridgeStores {
    in_game_ui: InGameUIState,
    control_bar_bridge: Option<std::sync::Arc<crate::control_bar::ControlBarBridge>>,
    hooks: EngineHooks,
}

/// Service values shared by Main and the standalone Core runtime. No Core AI.
pub struct WorldServices {
    pub(super) object_ids: Arc<ObjectIds>,
    // Standalone hosts supply their own AI. Core objects can reach theirs
    // without retaining the whole engine or selecting the published world.
    core_ai: std::sync::Weak<RwLock<AI>>,
    shroud: Arc<Mutex<ShroudManager>>,
    client_visuals: ClientVisualState,
    terrain: Arc<RwLock<crate::terrain::TerrainLogic>>,
    /// Pending radar updates for this world (C++ logic→client fan-out).
    radar_updates: Mutex<VecDeque<RadarUpdate>>,
    /// Host-script request drains for this world (formerly process TLS).
    session_flags: SessionLogicFlags,
    /// Per-world Common TheXxx bag (RNG, ThingFactory, CRC flags).
    common: Arc<CommonServices>,
    /// Immutable match definitions, also available while the logic driver is borrowed.
    weapon_bonuses: crate::weapon::WeaponBonusSet,
    // Shared with this world's driver. An object can fire while that driver
    // is already mutably borrowed, so reading time must not re-lock it.
    pub(super) logic_clock: Arc<AtomicU32>,
    /// Callbacks can change their deadlines while the driver holds GameLogic.
    pub(crate) schedule: Arc<Mutex<crate::system::game_logic::Schedule>>,
    /// This world's client-visual random stream (C++ GameClientRandomValue for
    /// logic-side draws); isolated per world, not Common's shared stream.
    client_random: parking_lot::Mutex<game_engine::common::random_value::RandomState>,
    logic_managers: WorldLogicManagers,
    players: Arc<RwLock<crate::player::PlayerList>>,
    objects: Arc<RwLock<crate::object_manager::ObjectManager>>,
    eva: Arc<Mutex<EvaState>>,
    control_bar_ui_hooks: Arc<Mutex<Option<std::sync::Arc<dyn crate::control_bar::ControlBarUiHooks>>>>,
    /// C++ GameLogic::m_controlBarOverrides of this world (shared with its ControlBar).
    control_bar_overrides: crate::control_bar::ControlBarOverrides,
    game_pause_hooks: parking_lot::Mutex<Option<std::sync::Arc<dyn crate::helpers::GamePauseHooks>>>,
    observer_audio_locality_hooks: parking_lot::Mutex<Option<std::sync::Arc<dyn crate::helpers::ObserverAudioLocalityHooks>>>,
    observer_audio_view_hooks: parking_lot::Mutex<Option<std::sync::Arc<dyn crate::helpers::ObserverAudioViewHooks>>>,
    /// Validated replay-camera pose published by the logic-side command
    /// dispatch, drained by the receiving client (C++ GameLogicDispatch.cpp:1801-1825).
    pending_replay_camera: parking_lot::Mutex<Option<PendingReplayCamera>>,
    scene_submission: Mutex<Option<std::sync::Arc<dyn game_engine::common::system::scene_submission::SceneSubmission>>>,
    fx_list_manager: parking_lot::Mutex<Option<std::sync::Arc<dyn crate::common::types::FXListManagerInterface>>>,
    particle_system_manager: Mutex<Option<std::sync::Arc<dyn crate::common::types::ParticleSystemManagerInterface>>>,
    scorch_hook: parking_lot::Mutex<Option<crate::helpers::ScorchHook>>,
    terrain_unit_moved_hook: parking_lot::Mutex<Option<crate::helpers::TerrainUnitMovedHook>>,
    terrain_tree_hook: parking_lot::Mutex<Option<crate::helpers::TerrainTreeHook>>,
    animation_metadata_hook: parking_lot::Mutex<Option<crate::helpers::AnimationMetadataHook>>,
    terrain_decal_client: parking_lot::Mutex<Option<std::sync::Arc<dyn crate::object::draw::TerrainDecalClient>>>,
    terrain_track_client: parking_lot::Mutex<Option<std::sync::Arc<dyn crate::object::draw::TerrainTrackClient>>>,
    object_registry: std::sync::Arc<crate::object::registry::ObjectRegistry>,
    unit_registry: std::sync::Arc<std::sync::RwLock<crate::object::unit::UnitRegistry>>,
    legacy_object_registry: std::sync::Arc<crate::ai::object_registry::LegacyObjectRegistryFacade>,
    locomotor_store: std::sync::Arc<crate::locomotor::LocomotorStore>,
    /// Core and presentation share one GameLogic for this world. The logic
    /// and object registry refer back to their owners through weak handles.
    game_logic: OnceLock<Arc<Mutex<crate::system::game_logic::GameLogic>>>,
    /// Headless GameClient ImageCollection when no live client is registered
    /// (type-erased `Arc<RwLock<ImageCollection>>` owned by the GameClient crate).
    client_image_collection: Mutex<Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>>,
    damage_over_time_next_id: AtomicU32,
    host_script_query: Mutex<crate::scripting::conditions::HostScriptQuerySnapshot>,
    cur_update_module: Mutex<Option<crate::modules::UpdateModulePtr>>,
    selection: Arc<RwLock<crate::commands::selection::SelectionManager>>,
    physics: Arc<RwLock<crate::physics::PhysicsEngine>>,
    sides: Arc<RwLock<generals_sim::sides::SidesList>>,
    rts_actions: Arc<RwLock<game_engine::common::rts::ActionManager>>,
    ghosts: Arc<ParkingRwLock<GhostObjectStores>>,
    taxi_to_takeoff: Mutex<Vec<crate::common::ObjectID>>,
    transport_statuses: Mutex<Vec<(u32, u32, i32)>>,
    pending_team_script_events: Mutex<Vec<crate::team::PendingTeamScriptEvent>>,
    named_evac_disposition: Arc<Mutex<std::collections::HashMap<String, u32>>>,
    /// C++ `TheTeamFactory` of this world (Main's GameLogic shares this handle).
    team_factory: crate::team::TeamFactoryHandle,
    def_stores: Arc<ParkingRwLock<WorldDefStores>>,
    /// Lazy default-load attempts belong to this world, including failures.
    armor_defaults_initialized: OnceLock<()>,
    ocl_defaults_initialized: OnceLock<()>,
    presentation_bridge: Arc<ParkingRwLock<PresentationBridgeStores>>,
    committed_live_states: Mutex<std::collections::HashMap<crate::common::ObjectID, Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>>>,

    /// C++ `TheScriptEngine` and its named-object/area/event side tables for
    /// this world (formerly process statics in `scripting::engine::types`).
    scripts: crate::scripting::engine::WorldScriptState,
    /// Snapshot of the locomotor set whose owner is mid-chain in this world,
    /// used when `findPositionAround` reenters while the source AI mutex is held.
    reentrant_locomotor_snapshot: parking_lot::Mutex<Option<crate::locomotor::LocomotorSet>>,
}
#[cfg(any(test, feature = "test-ambient-services"))]
thread_local! {
    static TEST_ADOPT_COMMON: std::cell::RefCell<Option<Arc<CommonServices>>> =
        const { std::cell::RefCell::new(None) };
}
#[cfg(any(test, feature = "test-ambient-services"))]
fn fresh_common_for_world() -> Arc<CommonServices> {
    TEST_ADOPT_COMMON
        .try_with(|slot| slot.borrow().clone())
        .ok()
        .flatten()
        .unwrap_or_else(common_in_publishing_application)
}
#[cfg(not(any(test, feature = "test-ambient-services")))]
fn fresh_common_for_world() -> Arc<CommonServices> {
    common_in_publishing_application()
}
/// A world's fresh Common bag stays inside the application that creates it:
/// C++ keeps one `TheMessageStream` / `TheCommandList` / `TheFileSystem` for
/// the whole run, across every match, so the new bag shares the publishing
/// application's channels. A thread with no published application starts one.
fn common_in_publishing_application() -> Arc<CommonServices> {
    Arc::new(match common_services::published_common_services() {
        Some(parent) => CommonServices::in_application(Arc::clone(&parent.application)),
        None => CommonServices::new(),
    })
}
impl WorldServices {
    /// Snapshot engine content; fresh mutable per-world services. Inert.
    pub fn new_for_world() -> Self {
        Self::with_common(fresh_common_for_world())
    }

    /// Create fresh match services in the specified application's channels.
    pub fn in_application(application: Arc<common_services::ApplicationChannels>) -> Self {
        Self::with_common(Arc::new(CommonServices::in_application(application)))
    }

    fn with_common(common: Arc<CommonServices>) -> Self {
        let object_registry = std::sync::Arc::new(crate::object::registry::ObjectRegistry::default());
        let players = Arc::new(RwLock::new(crate::player::PlayerList::new()));
        let team_factory = crate::team::TeamFactoryHandle::new();
        let selection = Arc::new(RwLock::new(crate::commands::selection::SelectionManager::new()));
        if let Ok(mut manager) = selection.write() {
            manager.set_object_lookup(Arc::new(
                crate::commands::selection::ExactWorldObjectLookup::new(
                    Arc::clone(&object_registry),
                    Arc::clone(&players),
                    team_factory.clone(),
                ),
            ));
        }
        let logic_managers = WorldLogicManagers::for_common(common.as_ref());
        let objects = Arc::new(RwLock::new(
            crate::object_manager::ObjectManager::with_object_factory(Arc::clone(
                &logic_managers.object_factory,
            )),
        ));
        let services = Self {
            // Only definitions are inherited. Visibility, cells and queued
            // reveals belong to this match (CPP PartitionManager.cpp:2515).
            shroud: Arc::new(Mutex::new(ShroudManager::new())),
            client_visuals: ClientVisualState::default(),
            terrain: Arc::new(RwLock::new(crate::terrain::TerrainLogic::new())),
            radar_updates: Mutex::new(VecDeque::new()),
            session_flags: SessionLogicFlags::default(),
            weapon_bonuses: crate::weapon::WeaponBonusSet::new(),
            object_ids: Arc::default(),
            logic_clock: Arc::default(),
            schedule: Arc::default(),
            locomotor_store: crate::locomotor::new_locomotor_store(common.ini.locomotor_handle()),
            common,
            core_ai: std::sync::Weak::new(),
            client_random: parking_lot::Mutex::new(Default::default()),
            logic_managers,
            players,
            objects,
            eva: Arc::new(Mutex::new(EvaState::new_enabled())),
            control_bar_ui_hooks: Arc::new(Mutex::new(None)),
            control_bar_overrides: Default::default(),
            game_pause_hooks: parking_lot::Mutex::new(None),
            observer_audio_locality_hooks: parking_lot::Mutex::new(None),
            observer_audio_view_hooks: parking_lot::Mutex::new(None),
            pending_replay_camera: parking_lot::Mutex::new(None),
            scene_submission: Mutex::new(None),
            fx_list_manager: parking_lot::Mutex::new(None),
            particle_system_manager: Mutex::new(None),
            scorch_hook: parking_lot::Mutex::new(None),
            terrain_unit_moved_hook: parking_lot::Mutex::new(None),
            terrain_tree_hook: parking_lot::Mutex::new(None),
            animation_metadata_hook: parking_lot::Mutex::new(None),
            terrain_decal_client: parking_lot::Mutex::new(None),
            terrain_track_client: parking_lot::Mutex::new(None),
            object_registry,
            unit_registry: crate::object::unit::new_unit_registry(),
            legacy_object_registry: crate::ai::object_registry::new_legacy_object_registry(),
            game_logic: OnceLock::new(),
            client_image_collection: Mutex::new(None),
            damage_over_time_next_id: AtomicU32::new(50000),
            host_script_query: Mutex::new(Default::default()),
            cur_update_module: Mutex::new(None),
            selection,
            physics: Arc::new(RwLock::new(crate::physics::PhysicsEngine::new())),
            sides: Arc::new(RwLock::new(generals_sim::sides::SidesList::new())),
            rts_actions: {
                let mut manager = game_engine::common::rts::ActionManager::new();
                crate::action_manager::GameLogicActionExecutor::install(&mut manager);
                Arc::new(RwLock::new(manager))
            },
            ghosts: Arc::new(ParkingRwLock::new(GhostObjectStores {
                ghost_objects: crate::object::ghost_object::GhostObjectManager::new(),
                w3d_ghost_objects: crate::object::w3d_ghost_object::W3DGhostObjectManager::new(),
            })),
            taxi_to_takeoff: Mutex::new(Vec::new()),
            transport_statuses: Mutex::new(Vec::new()),
            pending_team_script_events: Mutex::new(Vec::new()),
            named_evac_disposition: Arc::new(Mutex::new(std::collections::HashMap::new())),
            team_factory,
            def_stores: Arc::new(ParkingRwLock::new(WorldDefStores {
                weapon_store: None,
                ocl_store: None,
                special_power_store: crate::object::special_power_template::SpecialPowerStore::new(),
                tech_tree: crate::upgrade::prerequisites::TechTree::new(),
                rank_info_store: crate::system::rank_info::RankInfoStore::default(),
                map_string_overlay: std::collections::HashMap::new(),
                armor_definitions: generals_sim::armor::ArmorDefinitions::default(),
            })),
            armor_defaults_initialized: OnceLock::new(),
            ocl_defaults_initialized: OnceLock::new(),
            presentation_bridge: Arc::new(ParkingRwLock::new(PresentationBridgeStores::default())),
            committed_live_states: Mutex::new(std::collections::HashMap::new()),
            scripts: crate::scripting::engine::WorldScriptState::default(),
            reentrant_locomotor_snapshot: parking_lot::Mutex::new(None),
        };
        // The registry's script-side cleanup belongs to this world's engine.
        services.object_registry.bind_owning_scripts(services.scripts.engine());
        services
    }
    pub fn set_reentrant_locomotor_snapshot(
        &self,
        snapshot: Option<crate::locomotor::LocomotorSet>,
    ) {
        *self.reentrant_locomotor_snapshot.lock() = snapshot;
    }
    pub fn reentrant_locomotor_snapshot(&self) -> Option<crate::locomotor::LocomotorSet> {
        self.reentrant_locomotor_snapshot.lock().clone()
    }
    pub(crate) fn core_ai(&self) -> Option<Arc<RwLock<AI>>> {
        self.core_ai.upgrade()
    }

    pub fn terrain(&self) -> &Arc<RwLock<crate::terrain::TerrainLogic>> {
        &self.terrain
    }
    pub fn shroud(&self) -> &Arc<Mutex<ShroudManager>> {
        &self.shroud
    }
    /// C++ `PartitionManager::xfer` version 2 queue capture on this world's
    /// compatibility partition mirror: the delayed undo-shroud-reveals in
    /// FIFO order, serialized alongside the sim shroud snapshot at save time.
    pub fn snapshot_partition_pending_undo_reveals(
        &self,
    ) -> Vec<crate::object::collide::partition_shroud::PendingUndoShroudReveal> {
        read_or_recover(&self.logic_managers.partition).snapshot_pending_undo_shroud_reveals()
    }
    /// Install the xfer'd queue into the compatibility partition mirror on
    /// load; malformed entries are rejected before any state is replaced.
    pub fn restore_partition_pending_undo_reveals(
        &self,
        entries: &[crate::object::collide::partition_shroud::PendingUndoShroudReveal],
    ) -> Result<(), String> {
        write_or_recover(&self.logic_managers.partition)
            .restore_pending_undo_shroud_reveals(entries)
    }
    /// Read-only visibility port pinned to this world's shroud state.
    pub fn shroud_visibility(&self) -> generals_sim::shroud::ShroudVisibility {
        generals_sim::shroud::ShroudVisibility::new(Arc::clone(&self.shroud))
    }
    /// Narrow mutation port pinned to this world's shroud state.
    pub fn shroud_control(&self) -> generals_sim::shroud::ShroudControl {
        generals_sim::shroud::ShroudControl::new(Arc::clone(&self.shroud))
    }
    pub(crate) fn client_visuals(&self) -> &ClientVisualState {
        &self.client_visuals
    }
    pub(crate) fn deliver_terrain_water(&self, update: crate::helpers::TerrainWaterUpdate<'_>) {
        let receiver = self
            .client_visuals
            .terrain_water_receiver
            .lock()
            .clone();
        if let Some(receiver) = receiver {
            receiver(update);
        }
    }
    /// Client-side random integer (visual only). C++ RandomValue.cpp:189-196:
    /// only a wrapping delta == 0 (hi == lo - 1) skips the draw; wider inverted
    /// ranges still consume one, reproduced inside `next_int`.
    pub fn client_random_value(&self, lo: i32, hi: i32) -> i32 {
        self.client_random.lock().next_int(lo, hi)
    }
    /// Client-side random real (visual only); `hi <= lo` returns `hi` without a draw.
    pub fn client_random_value_real(&self, lo: f32, hi: f32) -> f32 {
        self.client_random.lock().next_real(lo, hi)
    }
    /// Snapshot this world's client random stream for a synchronous client FX pass.
    pub fn snapshot_client_random(&self) -> game_engine::common::random_value::RandomState {
        self.client_random.lock().clone()
    }
    /// Store the updated client random stream after a synchronous client FX pass.
    pub fn store_client_random(&self, state: game_engine::common::random_value::RandomState) {
        *self.client_random.lock() = state;
    }
    pub(crate) fn radar_updates(&self) -> &Mutex<VecDeque<RadarUpdate>> {
        &self.radar_updates
    }
    pub fn session_flags(&self) -> &SessionLogicFlags {
        &self.session_flags
    }
    /// Allocate the next default group name in this world (Scripts.cpp getNextID).
    pub fn allocate_script_group(&self) -> generals_sim::scripting::program::ScriptGroup {
        let id = self
            .session_flags
            .script_group_name_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        generals_sim::scripting::program::ScriptGroup::new(id)
    }
    pub(crate) fn projectile_clock(&self) -> (u32, u32) {
        (self.logic_frame(), self.object_ids.next())
    }

    pub(crate) fn restore_projectile_clock(&self, frame: u32, next_id: u32) {
        use std::sync::atomic::Ordering::Relaxed;
        self.logic_clock.store(frame, Relaxed);
        self.object_ids.0.store(next_id, Relaxed);
    }

    pub(crate) fn allocate_projectile_id(&self) -> crate::common::ObjectID {
        // Imported actors can predate the ID cursor. The factory and weapon
        // callbacks otherwise draw from one sequence even inside a logic tick.
        loop {
            let id = self.object_ids.allocate();
            if !self.object_registry.contains(id) {
                return id;
            }
        }
    }

    /// C++ `TheGameLogic->getFrame()` of this world: the frame of an update in
    /// flight on it, else its own GameLogic's frame (0 before one is bound).
    pub fn logic_frame(&self) -> u32 {
        let plus = self
            .session_flags
            .in_update_frame_plus_one
            .load(std::sync::atomic::Ordering::Relaxed);
        if plus != 0 {
            return plus - 1;
        }
        self.logic_clock.load(std::sync::atomic::Ordering::Relaxed)
    }
    /// May be called by a construction callback inside GameLogic::update.
    pub(crate) fn destroy_logic_object(self: &Arc<Self>, id: crate::common::ObjectID) {
        crate::system::game_logic::Destruction::in_world(self).request(id);
    }
    pub fn common(&self) -> &Arc<CommonServices> {
        &self.common
    }
    pub(crate) fn logic_managers(&self) -> &WorldLogicManagers {
        &self.logic_managers
    }
    pub fn players(&self) -> &Arc<RwLock<crate::player::PlayerList>> {
        &self.players
    }
    pub fn select_local_player(&self, index: crate::player::PlayerIndex) {
        crate::write_or_recover(&self.players)
            .select_local_player_in(index, &self.common.application);
    }

    pub fn objects(&self) -> &Arc<RwLock<crate::object_manager::ObjectManager>> {
        &self.objects
    }
    pub(crate) fn in_game_ui(&self) -> ProjectedRwLock<PresentationBridgeStores, InGameUIState> {
        ProjectedRwLock::new(
            Arc::clone(&self.presentation_bridge),
            |stores| &stores.in_game_ui,
            |stores| &mut stores.in_game_ui,
        )
    }
    pub(crate) fn eva(&self) -> &Arc<Mutex<EvaState>> {
        &self.eva
    }
    pub(crate) fn control_bar_ui_hooks(
        &self,
    ) -> &Arc<Mutex<Option<std::sync::Arc<dyn crate::control_bar::ControlBarUiHooks>>>> {
        &self.control_bar_ui_hooks
    }
    pub(crate) fn control_bar_overrides(&self) -> &crate::control_bar::ControlBarOverrides {
        &self.control_bar_overrides
    }
    pub(crate) fn game_pause_hooks(
        &self,
    ) -> &parking_lot::Mutex<Option<std::sync::Arc<dyn crate::helpers::GamePauseHooks>>> {
        &self.game_pause_hooks
    }
    pub(crate) fn observer_audio_locality_hooks(
        &self,
    ) -> &parking_lot::Mutex<Option<std::sync::Arc<dyn crate::helpers::ObserverAudioLocalityHooks>>> {
        &self.observer_audio_locality_hooks
    }
    pub(crate) fn observer_audio_view_hooks(
        &self,
    ) -> &parking_lot::Mutex<Option<std::sync::Arc<dyn crate::helpers::ObserverAudioViewHooks>>> {
        &self.observer_audio_view_hooks
    }
    /// Drain the pending replay-camera pose (receiving client applies once).
    pub fn take_pending_replay_camera(&self) -> Option<PendingReplayCamera> {
        self.pending_replay_camera.lock().take()
    }
    pub(crate) fn scene_submission(
        &self,
    ) -> &Mutex<Option<std::sync::Arc<dyn game_engine::common::system::scene_submission::SceneSubmission>>> {
        &self.scene_submission
    }
    pub(crate) fn fx_list_manager(
        &self,
    ) -> &parking_lot::Mutex<Option<std::sync::Arc<dyn crate::common::types::FXListManagerInterface>>> {
        &self.fx_list_manager
    }
    pub(crate) fn particle_system_manager(
        &self,
    ) -> &Mutex<Option<std::sync::Arc<dyn crate::common::types::ParticleSystemManagerInterface>>> {
        &self.particle_system_manager
    }
    pub(crate) fn scorch_hook(&self) -> &parking_lot::Mutex<Option<crate::helpers::ScorchHook>> {
        &self.scorch_hook
    }
    pub(crate) fn terrain_unit_moved_hook(
        &self,
    ) -> &parking_lot::Mutex<Option<crate::helpers::TerrainUnitMovedHook>> {
        &self.terrain_unit_moved_hook
    }
    pub(crate) fn terrain_tree_hook(
        &self,
    ) -> &parking_lot::Mutex<Option<crate::helpers::TerrainTreeHook>> {
        &self.terrain_tree_hook
    }
    pub(crate) fn animation_metadata_hook(
        &self,
    ) -> &parking_lot::Mutex<Option<crate::helpers::AnimationMetadataHook>> {
        &self.animation_metadata_hook
    }
    pub(crate) fn terrain_decal_client(
        &self,
    ) -> &parking_lot::Mutex<Option<std::sync::Arc<dyn crate::object::draw::TerrainDecalClient>>> {
        &self.terrain_decal_client
    }
    pub(crate) fn terrain_track_client(
        &self,
    ) -> &parking_lot::Mutex<Option<std::sync::Arc<dyn crate::object::draw::TerrainTrackClient>>> {
        &self.terrain_track_client
    }
    pub(crate) fn object_registry(
        &self,
    ) -> &std::sync::Arc<crate::object::registry::ObjectRegistry> {
        &self.object_registry
    }
    pub(crate) fn unit_registry(
        &self,
    ) -> &std::sync::Arc<std::sync::RwLock<crate::object::unit::UnitRegistry>> {
        &self.unit_registry
    }
    pub(crate) fn legacy_object_registry(
        &self,
    ) -> &std::sync::Arc<crate::ai::object_registry::LegacyObjectRegistryFacade> {
        &self.legacy_object_registry
    }
    pub(crate) fn locomotor_store(
        &self,
    ) -> &std::sync::Arc<crate::locomotor::LocomotorStore> {
        &self.locomotor_store
    }
    pub(crate) fn game_logic_mutex(
        self: &Arc<Self>,
    ) -> Arc<Mutex<crate::system::game_logic::GameLogic>> {
        Arc::clone(self.game_logic.get_or_init(|| {
            let logic = crate::system::game_logic::GameLogic::new_with_world_services(Arc::clone(self));
            let partition = logic.partition_weak();
            let logic = Arc::new(Mutex::new(logic));
            if let Err(error) = self.object_registry.bind_owning_logic(&logic, partition) {
                log::warn!("world services GameLogic: {error}");
            }
            logic
        }))
    }
    pub fn client_image_collection(
        &self,
    ) -> &Mutex<Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>> {
        &self.client_image_collection
    }
    pub(crate) fn control_bar_bridge(
        &self,
    ) -> ProjectedRwLock<
        PresentationBridgeStores,
        Option<std::sync::Arc<crate::control_bar::ControlBarBridge>>,
    > {
        ProjectedRwLock::new(
            Arc::clone(&self.presentation_bridge),
            |stores| &stores.control_bar_bridge,
            |stores| &mut stores.control_bar_bridge,
        )
    }
    pub(crate) fn damage_over_time_next_id(&self) -> &AtomicU32 {
        &self.damage_over_time_next_id
    }
    pub(crate) fn host_script_query(
        &self,
    ) -> &Mutex<crate::scripting::conditions::HostScriptQuerySnapshot> {
        &self.host_script_query
    }
    pub(crate) fn cur_update_module(
        &self,
    ) -> &Mutex<Option<crate::modules::UpdateModulePtr>> {
        &self.cur_update_module
    }
    /// This world's script engine slot and script side tables.
    pub fn scripts(&self) -> &crate::scripting::engine::WorldScriptState {
        &self.scripts
    }
    pub(crate) fn selection(&self) -> &Arc<RwLock<crate::commands::selection::SelectionManager>> {
        &self.selection
    }
    pub(crate) fn physics(&self) -> &Arc<RwLock<crate::physics::PhysicsEngine>> {
        &self.physics
    }
    pub fn sides(&self) -> &Arc<RwLock<generals_sim::sides::SidesList>> {
        &self.sides
    }
    pub(crate) fn rts_actions(&self) -> &Arc<RwLock<game_engine::common::rts::ActionManager>> {
        &self.rts_actions
    }
    pub(crate) fn ghosts(&self) -> &Arc<ParkingRwLock<GhostObjectStores>> {
        &self.ghosts
    }
    pub(crate) fn ghost_objects(
        &self,
    ) -> ProjectedRwLock<GhostObjectStores, crate::object::ghost_object::GhostObjectManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.ghosts),
            |stores| &stores.ghost_objects,
            |stores| &mut stores.ghost_objects,
        )
    }
    pub(crate) fn w3d_ghost_objects(
        &self,
    ) -> ProjectedRwLock<GhostObjectStores, crate::object::w3d_ghost_object::W3DGhostObjectManager> {
        ProjectedRwLock::new(
            Arc::clone(&self.ghosts),
            |stores| &stores.w3d_ghost_objects,
            |stores| &mut stores.w3d_ghost_objects,
        )
    }
    pub(crate) fn taxi_to_takeoff(&self) -> &Mutex<Vec<crate::common::ObjectID>> {
        &self.taxi_to_takeoff
    }
    pub(crate) fn transport_statuses(&self) -> &Mutex<Vec<(u32, u32, i32)>> {
        &self.transport_statuses
    }
    pub(crate) fn pending_team_script_events(
        &self,
    ) -> &Mutex<Vec<crate::team::PendingTeamScriptEvent>> {
        &self.pending_team_script_events
    }
    pub(crate) fn named_evac_disposition(
        &self,
    ) -> &Arc<Mutex<std::collections::HashMap<String, u32>>> {
        &self.named_evac_disposition
    }
    /// C++ `TheTeamFactory` owned by this world.
    pub fn team_factory(&self) -> &crate::team::TeamFactoryHandle {
        &self.team_factory
    }

    /// Exact-world Player/Team roster traversal for this world.
    ///
    /// This is a narrow borrowed-owner view: it clones only the world's
    /// service handles, publishes nothing, and returns object identities rather
    /// than lending mutable gameplay state across subsystems.
    pub(crate) fn player_roster(self: &Arc<Self>) -> crate::player::ExactWorldPlayerRoster {
        crate::player::ExactWorldPlayerRoster::new(
            Arc::clone(&self.players),
            self.team_factory.clone(),
            Arc::clone(&self.object_registry),
        )
    }
    pub fn map_string_overlay(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, std::collections::HashMap<String, String>> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.map_string_overlay,
            |stores| &mut stores.map_string_overlay,
        )
    }
    pub(crate) fn armor_definitions(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, generals_sim::armor::ArmorDefinitions> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.armor_definitions,
            |stores| &mut stores.armor_definitions,
        )
    }
    pub(crate) fn armor_defaults_initialized(&self) -> &OnceLock<()> {
        &self.armor_defaults_initialized
    }
    pub(crate) fn ocl_defaults_initialized(&self) -> &OnceLock<()> {
        &self.ocl_defaults_initialized
    }
    pub(crate) fn special_power_store(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, crate::object::special_power_template::SpecialPowerStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.special_power_store,
            |stores| &mut stores.special_power_store,
        )
    }
    pub(crate) fn tech_tree(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, crate::upgrade::prerequisites::TechTree> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.tech_tree,
            |stores| &mut stores.tech_tree,
        )
    }
    /// Rank definitions owned by this world.
    pub fn rank_info_store(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, crate::system::rank_info::RankInfoStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.rank_info_store,
            |stores| &mut stores.rank_info_store,
        )
    }
    pub(crate) fn global_weapon_bonus_set(&self) -> &crate::weapon::WeaponBonusSet {
        &self.weapon_bonuses
    }

    pub(crate) fn weapon_store(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, Option<crate::weapon::WeaponStore>> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.weapon_store,
            |stores| &mut stores.weapon_store,
        )
    }
    pub(crate) fn ocl_store(
        &self,
    ) -> ProjectedRwLock<
        WorldDefStores,
        Option<crate::object_creation_list::store::ObjectCreationListStore>,
    > {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.ocl_store,
            |stores| &mut stores.ocl_store,
        )
    }
    pub(crate) fn hlod_live_child_capture_hook(
        &self,
    ) -> Option<crate::object::draw::w3d_model_draw::HlodLiveChildCaptureHook> {
        self.presentation_bridge
            .read()
            .hooks
            .hlod_live_child_capture
            .clone()
    }
    pub(crate) fn committed_live_states(
        &self,
    ) -> &Mutex<
        std::collections::HashMap<
            crate::common::ObjectID,
            Vec<crate::object::draw::w3d_model_draw::HlodLiveChildState>,
        >,
    > {
        &self.committed_live_states
    }
    pub(crate) fn set_model_obj_bounds_hook(
        &self,
        hook: Option<crate::object::draw::w3d_model_draw::ModelBoundsHook>,
    ) {
        let _old = {
            let mut guard = self.presentation_bridge.write();
            std::mem::replace(&mut guard.hooks.model_obj_bounds, hook)
        };
    }
    pub(crate) fn has_model_obj_bounds_hook(&self) -> bool {
        self.presentation_bridge
            .read()
            .hooks
            .model_obj_bounds
            .is_some()
    }
    pub(crate) fn model_obj_bounds_hook(
        &self,
    ) -> Option<crate::object::draw::w3d_model_draw::ModelBoundsHook> {
        self.presentation_bridge
            .read()
            .hooks
            .model_obj_bounds
            .clone()
    }
    pub(crate) fn set_pristine_bone_lookup_hook(
        &self,
        hook: Option<crate::object::draw::w3d_model_draw::PristineBoneLookupHook>,
    ) {
        let _old = {
            let mut guard = self.presentation_bridge.write();
            std::mem::replace(&mut guard.hooks.pristine_bone_lookup, hook)
        };
    }
    pub(crate) fn pristine_bone_lookup_hook(
        &self,
    ) -> Option<crate::object::draw::w3d_model_draw::PristineBoneLookupHook> {
        self.presentation_bridge
            .read()
            .hooks
            .pristine_bone_lookup
            .clone()
    }
    pub(crate) fn set_sub_object_name_hook(
        &self,
        hook: Option<crate::object::draw::w3d_model_draw::SubObjectNameHook>,
    ) {
        let _old = {
            let mut guard = self.presentation_bridge.write();
            std::mem::replace(&mut guard.hooks.sub_object_name, hook)
        };
    }
    pub(crate) fn has_sub_object_name_hook(&self) -> bool {
        self.presentation_bridge
            .read()
            .hooks
            .sub_object_name
            .is_some()
    }
    pub(crate) fn sub_object_name_hook(
        &self,
    ) -> Option<crate::object::draw::w3d_model_draw::SubObjectNameHook> {
        self.presentation_bridge
            .read()
            .hooks
            .sub_object_name
            .clone()
    }
    pub(crate) fn set_w3d_ghost_snapshot_capture_hook(
        &self,
        hook: Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureHook>,
    ) {
        let _old = {
            let mut guard = self.presentation_bridge.write();
            std::mem::replace(&mut guard.hooks.w3d_ghost_snapshot_capture, hook)
        };
    }
    pub(crate) fn set_w3d_ghost_snapshot_capture_source_hook(
        &self,
        hook: Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSourceHook>,
    ) {
        let _old = {
            let mut guard = self.presentation_bridge.write();
            std::mem::replace(&mut guard.hooks.w3d_ghost_snapshot_capture_source, hook)
        };
    }
}
/// Standalone Core runtime; AI is mandatory, never optional or deferred.
pub struct EngineStores {
    upgrade_center: Arc<RwLock<UpgradeCenter>>,
    services: Arc<WorldServices>,
    ai: Arc<RwLock<AI>>,
    ai_data: Arc<RwLock<AIDataStore>>,
}

use crate::{read_or_recover, write_or_recover};

impl EngineStores {
    pub fn new_for_world() -> Self {
        let snapshot = read_or_recover(&ini_ai_data::process_lifetime_ai_data_store()).clone();
        let ai = Arc::new(RwLock::new(AI::new()));
        let mut services = WorldServices::new_for_world();
        services.core_ai = Arc::downgrade(&ai);
        Self {
            upgrade_center: Arc::new(RwLock::new(
                read_or_recover(&common_upgrade::process_lifetime_upgrade_center()).clone(),
            )),
            services: Arc::new(services),
            ai,
            ai_data: Arc::new(RwLock::new(snapshot)),
        }
    }
    pub fn services(&self) -> &Arc<WorldServices> {
        &self.services
    }
    pub fn upgrade_center(&self) -> &Arc<RwLock<UpgradeCenter>> {
        &self.upgrade_center
    }
    pub fn shroud(&self) -> &Arc<Mutex<ShroudManager>> {
        self.services.shroud()
    }
    pub fn ai(&self) -> &Arc<RwLock<AI>> {
        &self.ai
    }

    pub fn ai_data(&self) -> &Arc<RwLock<AIDataStore>> {
        &self.ai_data
    }
    pub(crate) fn client_visuals(&self) -> &ClientVisualState {
        self.services.client_visuals()
    }
}
/// Published ambient owner (Core AI runtime or Main world services).
#[derive(Clone)]
pub enum PublishedOwner {
    Core(Arc<EngineStores>),
    Services(Arc<WorldServices>),
}
impl PublishedOwner {
    pub fn services(&self) -> &Arc<WorldServices> {
        match self {
            Self::Core(core) => core.services(),
            Self::Services(services) => services,
        }
    }
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Core(a), Self::Core(b)) => Arc::ptr_eq(a, b),
            (Self::Services(a), Self::Services(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    fn install_common(&self) {
        common_services::install_common_services(Arc::clone(self.services().common()));
        self.bind_common_slots();
    }
    fn bind_common_slots(&self) {
        self.services().locomotor_store().sync_from_definitions();
        match self {
            Self::Core(core) => {
                common_upgrade::install_upgrade_center(Arc::clone(core.upgrade_center()));
                ini_ai_data::install_ai_data_store(Arc::clone(core.ai_data()));
            }
            // A Main services boundary above a Core world is the same game's
            // engine: TheAI->getAiData() still names the Core's AIData, so its
            // own Common parser slot resolves that store rather than the
            // engine-lifetime fallback.
            Self::Services(_) => {
                if let Some(prior_data) = stack_prior_core_ai_data() {
                    ini_ai_data::install_ai_data_store(prior_data);
                }
            }
        }
    }
}

// Built-in per-thread publication stack for transitional free-function bridges.
//
// Long-term: delete this TLS and pass `&WorldServices` / `&mut GameLogic`
// explicitly (C++ ownership-through-the-engine). Host/runtime paths in Main
// already prefer owned `world_services`; nested GameLogic-crate free functions
// still resolve here until those call sites are migrated.
use game_engine::common::service_bindings::{BindingId, ServiceBindings};

thread_local! {
    static SCOPED_ACTIVE: std::cell::RefCell<ServiceBindings<PublishedOwner>> =
        const { std::cell::RefCell::new(ServiceBindings::new()) };
}

/// Current published owner, or `None` when the stack is unavailable.
///
/// Drop glue for owned objects can run while this thread-local is being torn
/// down or while the stack itself is mutably borrowed (popping the last owner
/// drops its world). Both cases must read as "nothing published" instead of
/// panicking inside a destructor.
fn stack_head() -> Option<PublishedOwner> {
    SCOPED_ACTIVE
        .try_with(|stack| stack.try_borrow().ok().and_then(|s| s.last().cloned()))
        .ok()
        .flatten()
}
fn stack_push(owner: PublishedOwner) -> BindingId {
    SCOPED_ACTIVE.with(|stack| stack.borrow_mut().push(owner))
}
fn stack_remove_last(owner: &PublishedOwner) {
    let removed = SCOPED_ACTIVE.with(|stack| {
        stack.borrow_mut().remove_last(|entry| entry.same(owner))
    });
    drop(removed);
}
fn stack_prior_core_ai_data() -> Option<Arc<RwLock<AIDataStore>>> {
    SCOPED_ACTIVE.with(|stack| {
        stack.borrow().iter().rev().find_map(|entry| match entry {
            PublishedOwner::Core(core) => Some(Arc::clone(core.ai_data())),
            PublishedOwner::Services(_) => None,
        })
    })
}
fn stack_depth() -> usize {
    SCOPED_ACTIVE.with(|stack| stack.borrow().iter().len())
}

fn published_owner() -> Option<PublishedOwner> {
    let head = stack_head();
    #[cfg(any(test, feature = "test-ambient-services"))]
    if head.is_none() {
        return test_thread_default_owner();
    }
    head
}

#[cfg(any(test, feature = "test-ambient-services"))]
thread_local! {
    // Unit-test convenience only: each libtest thread is its own isolated
    // "game instance" and lazily gets its own owned world when a test did not
    // publish one explicitly. Never compiled into production, never shared
    // between threads.
    static TEST_THREAD_DEFAULT: std::cell::RefCell<Option<PublishedOwner>> =
        const { std::cell::RefCell::new(None) };
    static TEST_AMBIENT_SUPPRESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-ambient-services"))]
fn test_thread_default_owner() -> Option<PublishedOwner> {
    if TEST_AMBIENT_SUPPRESSED.try_with(|flag| flag.get()).unwrap_or(true) {
        return None;
    }
    TEST_THREAD_DEFAULT
        .try_with(|slot| {
            if let Ok(existing) = slot.try_borrow() {
                if let Some(owner) = existing.as_ref() {
                    return Some(owner.clone());
                }
            } else {
                return None;
            }
            // The test world adopts the thread's ambient CommonServices so
            // Common-level and world-level state stay one consistent owner.
            let common = common_services::common_services();
            TEST_ADOPT_COMMON.with(|slot| *slot.borrow_mut() = Some(common));
            let core = Arc::new(EngineStores::new_for_world());
            TEST_ADOPT_COMMON.with(|slot| *slot.borrow_mut() = None);
            let owner = PublishedOwner::Core(core);
            owner.install_common();
            *slot.borrow_mut() = Some(owner.clone());
            Some(owner)
        })
        .ok()
        .flatten()
}
pub(crate) fn published_core_for_game_logic() -> Option<Arc<EngineStores>> {
    match published_owner() {
        Some(PublishedOwner::Core(core)) => Some(core),
        _ => None,
    }
}
#[track_caller]
fn required_owner() -> PublishedOwner {
    let Some(owner) = published_owner() else {
        panic!("No world bound. Scope the operation with with_active_stores or with_world_services");
    };
    owner
}
#[track_caller]
pub fn active() -> Arc<EngineStores> {
    match required_owner() {
        PublishedOwner::Core(core) => core,
        PublishedOwner::Services(_) => {
            panic!("Core AI runtime requested from a Main world-services boundary")
        }
    }
}
pub fn try_active_services() -> Option<Arc<WorldServices>> {
    published_owner().map(|owner| Arc::clone(owner.services()))
}
#[track_caller]
pub fn active_services() -> Arc<WorldServices> {
    Arc::clone(required_owner().services())
}
fn is_published(owner: &PublishedOwner) -> bool {
    stack_head().is_some_and(|head| head.same(owner))
}
pub fn is_active(core: &Arc<EngineStores>) -> bool {
    is_published(&PublishedOwner::Core(Arc::clone(core)))
}
pub fn is_services_active(services: &Arc<WorldServices>) -> bool {
    is_published(&PublishedOwner::Services(Arc::clone(services)))
}
fn install(owner: PublishedOwner) -> Option<PublishedOwner> {
    owner.install_common();
    let prior = stack_head();
    stack_push(owner);
    prior
}
pub fn install_active(core: Arc<EngineStores>) -> Option<Arc<EngineStores>> {
    install(PublishedOwner::Core(core)).and_then(|owner| match owner {
        PublishedOwner::Core(core) => Some(core),
        PublishedOwner::Services(_) => None,
    })
}
pub fn install_services(services: Arc<WorldServices>) {
    let _ = install(PublishedOwner::Services(services));
}
fn rebind_exposed_services() {
    if let Some(restored) = stack_head()
        && common_services::published_common_services()
            .is_some_and(|common| Arc::ptr_eq(&common, restored.services().common()))
    {
        // Common is already exposed. Only the parser and upgrade slots need rebinding.
        restored.bind_common_slots();
    }
}

/// End one active installation. An owner buried by a replacement is retired.
pub fn uninstall_services(services: &Arc<WorldServices>) -> bool {
    let owner = PublishedOwner::Services(Arc::clone(services));
    if !is_published(&owner) {
        retire_services(services);
        return false;
    }
    stack_remove_last(&owner);
    common_services::remove_common_services(services.common());
    rebind_exposed_services();
    true
}

/// GameLogic destruction ends every installation of this world. In particular,
/// switching A -> B -> A must not resurrect A when B later leaves the stack.
pub fn retire_services(services: &Arc<WorldServices>) {
    let (was_head, removed) = SCOPED_ACTIVE.with(|stack| {
        let mut active = stack.borrow_mut();
        let belongs_to_world = |entry: &PublishedOwner| {
            matches!(entry, PublishedOwner::Services(world) if Arc::ptr_eq(world, services))
        };
        let was_head = active.last().is_some_and(belongs_to_world);
        (was_head, active.remove_all(belongs_to_world))
    });
    for _ in removed {
        common_services::remove_common_services(services.common());
    }
    if was_head {
        rebind_exposed_services();
    }
}

fn with_owner<R>(owner: PublishedOwner, f: impl FnOnce() -> R) -> R {
    struct RestoreScope {
        binding: BindingId,
        owner: PublishedOwner,
        prior_upgrade: Option<Arc<RwLock<UpgradeCenter>>>,
        prior_ai_data: Option<Arc<RwLock<AIDataStore>>>,
    }
    impl Drop for RestoreScope {
        fn drop(&mut self) {
            let removed = SCOPED_ACTIVE.with(|stack| stack.borrow_mut().release(&self.binding));
            drop(removed);
            if let PublishedOwner::Core(core) = &self.owner {
                // Restore parser slots on the exiting Core, even if a newer
                // installation is now on top of the Common stack.
                let common = core.services().common();
                let _binding = (!common_services::published_common_services()
                    .is_some_and(|active| Arc::ptr_eq(&active, common)))
                .then(|| common_services::CommonServicesScope::from_services(Arc::clone(common)));
                let upgrade = core.upgrade_center();
                if Arc::ptr_eq(&common_upgrade::get_upgrade_center(), upgrade) {
                    if let Some(previous) = self.prior_upgrade.take() {
                        common_upgrade::install_upgrade_center(previous);
                    } else {
                        common_upgrade::uninstall_upgrade_center_if_current(upgrade);
                    }
                }
                if Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), core.ai_data()) {
                    if let Some(previous) = self.prior_ai_data.take() {
                        ini_ai_data::install_ai_data_store(previous);
                    } else {
                        ini_ai_data::uninstall_ai_data_store_if_current(core.ai_data());
                    }
                }
            }
        }
    }
    // Publish the world's own Common first: its UpgradeCenter and AIData slots
    // live in that Common (C++ TheUpgradeCenter / TheAI per GameEngine).
    // Declared before RestoreScope so the slot restoration runs while this
    // world's Common is current, including when the callback unwinds.
    let _common =
        common_services::CommonServicesScope::from_services(Arc::clone(owner.services().common()));
    let prior_upgrade = match &owner {
        PublishedOwner::Core(core) => {
            common_upgrade::install_upgrade_center(Arc::clone(core.upgrade_center()))
        }
        PublishedOwner::Services(_) => None,
    };
    let prior_ai_data = match &owner {
        PublishedOwner::Core(core) => {
            ini_ai_data::install_ai_data_store(Arc::clone(core.ai_data()))
        }
        PublishedOwner::Services(_) => None,
    };
    let binding = stack_push(owner.clone());
    let _restore = RestoreScope {
        binding,
        owner,
        prior_upgrade,
        prior_ai_data,
    };
    f()
}
pub fn with_active_stores<R>(core: &Arc<EngineStores>, f: impl FnOnce() -> R) -> R {
    with_owner(PublishedOwner::Core(Arc::clone(core)), f)
}
/// Temporary synchronous service-only publication for legacy presentation.
/// This never publishes an AI owner or writes the Common AIData parser slot.
pub fn with_world_services<R>(services: &Arc<WorldServices>, f: impl FnOnce() -> R) -> R {
    with_owner(PublishedOwner::Services(Arc::clone(services)), f)
}
pub fn new_for_world() -> Arc<EngineStores> {
    Arc::new(EngineStores::new_for_world())
}
pub fn new_world_services() -> Arc<WorldServices> {
    Arc::new(WorldServices::new_for_world())
}
pub fn upgrade_center() -> Arc<RwLock<UpgradeCenter>> {
    Arc::clone(active().upgrade_center())
}
pub fn shroud_manager() -> Arc<Mutex<ShroudManager>> {
    Arc::clone(active_services().shroud())
}

pub fn the_ai() -> Arc<RwLock<AI>> {
    Arc::clone(active().ai())
}

#[cfg(test)]
mod publication_tests {
    use super::*;
    use game_engine::common::global_data;

    fn assert_current(world: &Arc<WorldServices>) {
        assert!(is_services_active(world));
        assert!(Arc::ptr_eq(
            world.common(),
            &common_services::common_services()
        ));
    }

    #[test]
    fn nested_world_scopes_restore_both_stacks_on_return_and_unwind() {
        let first = new_world_services();
        let second = new_world_services();
        let base = common_services::CommonServicesScope::new();
        let depth = stack_depth();
        let baseline = Arc::strong_count(base.services());
        with_world_services(&first, || {
            global_data::write_safe().unwrap().camera.camera_height = 150.0;
            with_world_services(&second, || {
                assert_current(&second);
                global_data::write_safe().unwrap().camera.camera_height = 300.0;
            });
            assert_current(&first);
            assert_eq!(
                global_data::read_safe().unwrap().camera.camera_height,
                150.0
            );
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_world_services(&second, || panic!("unwind world callback"));
            }));
            assert!(result.is_err());
            assert_current(&first);
        });
        assert_eq!(depth, stack_depth());
        assert!(Arc::ptr_eq(
            base.services(),
            &common_services::common_services()
        ));
        assert_eq!(baseline, Arc::strong_count(base.services()));
        with_world_services(&second, || {
            assert_eq!(
                global_data::read_safe().unwrap().camera.camera_height,
                300.0
            );
        });
    }

    #[test]
    fn core_and_presentation_share_one_logic_which_retires_with_the_world() {
        let _base = common_services::CommonServicesScope::new();
        let core = new_for_world();
        let retired_core = Arc::downgrade(&core);
        let registry = Arc::clone(core.services().object_registry());
        let retired_logic = with_active_stores(&core, || {
            let logic = crate::system::game_logic::get_game_logic();
            logic.lock().unwrap().set_current_frame(41);
            with_world_services(core.services(), || {
                let view = crate::system::game_logic::get_game_logic();
                assert!(Arc::ptr_eq(&logic, &view));
                assert_eq!(view.lock().unwrap().get_current_frame(), 41);
            });
            assert!(Arc::ptr_eq(&logic, &registry.owning_logic().unwrap()));
            Arc::downgrade(&logic)
        });
        assert!(retired_logic.upgrade().is_some());
        drop(core);
        assert!(retired_core.upgrade().is_none());
        assert!(retired_logic.upgrade().is_none());
        assert!(registry.owning_logic().is_none());
    }

    #[test]
    fn scope_exit_keeps_a_later_installation_of_the_same_world_and_common() {
        let base = common_services::CommonServicesScope::new();
        let depth = stack_depth();
        let a = new_world_services();
        let b = new_world_services();
        with_world_services(&a, || {
            install_services(Arc::clone(&b));
            install_services(Arc::clone(&a));
        });
        assert_current(&a);
        assert!(uninstall_services(&a));
        assert_current(&b);
        assert!(uninstall_services(&b));
        assert_eq!(stack_depth(), depth);
        assert!(Arc::ptr_eq(base.services(), &common_services::common_services()));
    }

    #[test]
    fn a_persistent_install_may_outlive_the_enclosing_scope() {
        let temporary = new_world_services();
        let persistent = new_world_services();
        let base = common_services::CommonServicesScope::new();
        let depth = stack_depth();
        with_world_services(&temporary, || {
            install_services(Arc::clone(&persistent));
        });
        assert_current(&persistent);
        assert!(uninstall_services(&persistent));
        assert_eq!(stack_depth(), depth);
        assert!(Arc::ptr_eq(base.services(), &common_services::common_services()));
    }

    #[test]
    fn retirement_clears_every_installation_but_a_single_pop_preserves_the_previous_one() {
        let base = common_services::CommonServicesScope::new();
        let first = new_world_services();
        let second = new_world_services();
        let depth = stack_depth();
        install_services(Arc::clone(&first));
        install_services(Arc::clone(&second));
        install_services(Arc::clone(&first));
        assert!(uninstall_services(&first));
        assert_current(&second);
        assert_eq!(stack_depth(), depth + 2);

        install_services(Arc::clone(&first));
        retire_services(&first);
        assert_current(&second);
        assert_eq!(stack_depth(), depth + 1);
        retire_services(&second);
        assert_eq!(stack_depth(), depth);
        assert!(Arc::ptr_eq(base.services(), &common_services::common_services()));
    }

    #[test]
    fn retiring_installed_worlds_releases_head_and_buried_common_bindings() {
        let first = new_world_services();
        let second = new_world_services();
        let base = common_services::CommonServicesScope::new();
        let depth = stack_depth();
        for retire_first in [false, true] {
            install_services(Arc::clone(&first));
            install_services(Arc::clone(&second));
            if retire_first {
                assert!(!uninstall_services(&first));
                assert_current(&second);
                assert!(uninstall_services(&second));
            } else {
                assert!(uninstall_services(&second));
                assert_current(&first);
                assert!(uninstall_services(&first));
            }
            assert_eq!(depth, stack_depth());
            assert!(Arc::ptr_eq(
                base.services(),
                &common_services::common_services()
            ));
        }
    }
}

/// Actor creation is also reachable from a firing callback while its GameLogic
/// guard is held. Share just this world's monotonic C++ object counter.
#[derive(Debug)]
pub(super) struct ObjectIds(AtomicU32);

impl Default for ObjectIds {
    fn default() -> Self { Self(AtomicU32::new(1)) }
}

impl ObjectIds {
    pub(super) fn next(&self) -> u32 { self.0.load(std::sync::atomic::Ordering::Relaxed) }
    pub(super) fn reset(&self) { self.0.store(1, std::sync::atomic::Ordering::Relaxed); }
    pub(super) fn observe(&self, id: u32) {
        self.0
            .fetch_max(id.saturating_add(1), std::sync::atomic::Ordering::Relaxed);
    }
    pub(super) fn allocate(&self) -> u32 {
        use std::sync::atomic::Ordering::Relaxed;
        loop {
            let id = self.next();
            if self.0.compare_exchange_weak(id, id.wrapping_add(1).max(1), Relaxed, Relaxed).is_ok() {
                return id;
            }
        }
    }
}
