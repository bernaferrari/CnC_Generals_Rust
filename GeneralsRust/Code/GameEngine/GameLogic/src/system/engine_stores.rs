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
use crate::special_power_module::area_damage::DamageOverTimeField;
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

/// Special-power runtime managers consolidated under one lock (4 -> 1).
/// Callers must drop any projected guard before invoking external callbacks
/// (see `special_power_module::update` for cooldown+snapshot separation).
pub struct SpecialPowerStores {
    pub player_money: crate::special_power_module::player_money::PlayerMoneyManager,
    pub player_science: crate::special_power_module::player_science::PlayerScienceManager,
    pub special_power_integration:
        crate::special_power_module::integration::SpecialPowerIntegrationContext,
    pub special_power_registry: crate::special_power_module::registry::SpecialPowerRegistry,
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
    shroud: Arc<Mutex<ShroudManager>>,
    client_visuals: ClientVisualState,
    terrain: Arc<RwLock<crate::terrain::TerrainLogic>>,
    /// Pending radar updates for this world (C++ logic→client fan-out).
    radar_updates: Mutex<VecDeque<RadarUpdate>>,
    /// Host-script request drains for this world (formerly process TLS).
    session_flags: SessionLogicFlags,
    /// Per-world Common TheXxx bag (RNG, ThingFactory, CRC flags).
    common: Arc<CommonServices>,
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
    /// Main world-services GameLogic slot (was process PROCESS_LIFETIME Core).
    main_game_logic: OnceLock<&'static Mutex<crate::system::game_logic::GameLogic>>,
    /// Headless GameClient ImageCollection when no live client is registered
    /// (type-erased `Arc<RwLock<ImageCollection>>` owned by the GameClient crate).
    client_image_collection: Mutex<Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>>,
    damage_over_time_fields: Mutex<Vec<DamageOverTimeField>>,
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
    special_powers: Arc<ParkingRwLock<SpecialPowerStores>>,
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
            locomotor_store: crate::locomotor::new_locomotor_store(common.ini.locomotor_handle()),
            common,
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
            main_game_logic: OnceLock::new(),
            client_image_collection: Mutex::new(None),
            damage_over_time_fields: Mutex::new(Vec::new()),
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
            special_powers: Arc::new(ParkingRwLock::new(SpecialPowerStores {
                player_money: crate::special_power_module::player_money::PlayerMoneyManager::new(),
                player_science:
                    crate::special_power_module::player_science::PlayerScienceManager::new(),
                special_power_integration:
                    crate::special_power_module::integration::SpecialPowerIntegrationContext::new(),
                special_power_registry:
                    crate::special_power_module::registry::SpecialPowerRegistry::new(),
            })),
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
    /// Seed this world's client random stream.
    pub fn seed_client_random(&self, seed: u32) {
        self.client_random.lock().seed_random(seed);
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
        self.object_registry
            .owning_logic()
            .and_then(|logic| logic.lock().ok().map(|logic| logic.get_frame()))
            .unwrap_or(0)
    }
    /// C++ `TheGameLogic->destroyObject(obj)` on this world's own GameLogic.
    pub(crate) fn destroy_logic_object(
        &self,
        object_id: crate::common::ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if object_id == crate::common::INVALID_ID {
            return Ok(());
        }
        let logic = self
            .object_registry
            .owning_logic()
            .ok_or("world has no GameLogic to destroy the object in")?;
        logic
            .lock()
            .map_err(|_| "Failed to lock game logic")?
            .destroy_object(object_id);
        Ok(())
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
    /// Publish the validated replay-camera pose for the receiving client.
    pub fn publish_replay_camera(&self, pose: PendingReplayCamera) {
        *self.pending_replay_camera.lock() = Some(pose);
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
    pub(crate) fn game_logic_mutex(self: &Arc<Self>) -> &'static Mutex<crate::system::game_logic::GameLogic> {
        *self.main_game_logic.get_or_init(|| {
            let logic = crate::system::game_logic::GameLogic::new_with_world_services(Arc::clone(self));
            let partition = logic.partition_weak();
            let logic: &'static Mutex<crate::system::game_logic::GameLogic> =
                Box::leak(Box::new(Mutex::new(logic)));
            if let Err(error) = self.object_registry.bind_owning_logic(logic, partition) {
                log::warn!("world services GameLogic: {error}");
            }
            logic
        })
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
    pub(crate) fn damage_over_time_fields(&self) -> &Mutex<Vec<DamageOverTimeField>> {
        &self.damage_over_time_fields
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
    pub(crate) fn player_money(
        &self,
    ) -> ProjectedRwLock<
        SpecialPowerStores,
        crate::special_power_module::player_money::PlayerMoneyManager,
    > {
        ProjectedRwLock::new(
            Arc::clone(&self.special_powers),
            |stores| &stores.player_money,
            |stores| &mut stores.player_money,
        )
    }
    pub(crate) fn player_science(
        &self,
    ) -> ProjectedRwLock<
        SpecialPowerStores,
        crate::special_power_module::player_science::PlayerScienceManager,
    > {
        ProjectedRwLock::new(
            Arc::clone(&self.special_powers),
            |stores| &stores.player_science,
            |stores| &mut stores.player_science,
        )
    }
    pub(crate) fn special_power_integration(
        &self,
    ) -> ProjectedRwLock<
        SpecialPowerStores,
        crate::special_power_module::integration::SpecialPowerIntegrationContext,
    > {
        ProjectedRwLock::new(
            Arc::clone(&self.special_powers),
            |stores| &stores.special_power_integration,
            |stores| &mut stores.special_power_integration,
        )
    }
    pub(crate) fn special_power_registry(
        &self,
    ) -> ProjectedRwLock<
        SpecialPowerStores,
        crate::special_power_module::registry::SpecialPowerRegistry,
    > {
        ProjectedRwLock::new(
            Arc::clone(&self.special_powers),
            |stores| &stores.special_power_registry,
            |stores| &mut stores.special_power_registry,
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
    pub(crate) fn set_hlod_live_child_capture_hook(
        &self,
        hook: Option<crate::object::draw::w3d_model_draw::HlodLiveChildCaptureHook>,
    ) {
        let _old = {
            let mut guard = self.presentation_bridge.write();
            std::mem::replace(&mut guard.hooks.hlod_live_child_capture, hook)
        };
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
    pub(crate) fn w3d_ghost_snapshot_capture_hook(
        &self,
    ) -> Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureHook> {
        self.presentation_bridge
            .read()
            .hooks
            .w3d_ghost_snapshot_capture
            .clone()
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
    pub(crate) fn w3d_ghost_snapshot_capture_source_hook(
        &self,
    ) -> Option<crate::object::w3d_ghost_object::W3DGhostSnapshotCaptureSourceHook> {
        self.presentation_bridge
            .read()
            .hooks
            .w3d_ghost_snapshot_capture_source
            .clone()
    }
}
/// Standalone Core runtime; AI is mandatory, never optional or deferred.
pub struct EngineStores {
    upgrade_center: Arc<RwLock<UpgradeCenter>>,
    services: Arc<WorldServices>,
    ai: Arc<RwLock<AI>>,
    ai_data: Arc<RwLock<AIDataStore>>,
    /// Core `GameLogic` singleton for this runtime (was process OnceLock).
    core_game_logic: OnceLock<&'static Mutex<crate::system::game_logic::GameLogic>>,
}
#[cfg(test)]
fn lock_or_recover<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn read_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write_or_recover<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl EngineStores {
    pub fn new_for_world() -> Self {
        let snapshot = read_or_recover(&ini_ai_data::process_lifetime_ai_data_store()).clone();
        Self {
            upgrade_center: Arc::new(RwLock::new(
                read_or_recover(&common_upgrade::process_lifetime_upgrade_center()).clone(),
            )),
            services: new_world_services(),
            ai: Arc::new(RwLock::new(AI::new())),
            ai_data: Arc::new(RwLock::new(snapshot)),
            core_game_logic: OnceLock::new(),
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

    /// Player.cpp completion refresh, applied to this world's actual pathfinder.
    pub(crate) fn refresh_completed_structure_footprint(
        &self,
        structure: &crate::object::Object,
    ) -> Result<(), String> {
        let pathfinder = self.ai.try_read().map_err(|error| format!("cannot borrow construction AI: {error}"))?
            .pathfinder().ok_or("construction pathfinder missing")?;
        let mut pathfinder = pathfinder.try_write()
            .map_err(|error| format!("cannot borrow construction pathfinder: {error}"))?;
        pathfinder.refresh_completed_object_footprint(structure)
    }
    pub(crate) fn classify_owned_object_footprint(
        &self,
        object: &crate::object::Object,
        insert: bool,
    ) -> Result<(), String> {
        let pathfinder = self.ai.try_read()
            .map_err(|err| format!("cannot borrow construction AI: {err}"))?
            .pathfinder().ok_or("construction pathfinder missing")?;
        let mut pathfinder = pathfinder.try_write()
            .map_err(|err| format!("cannot borrow construction pathfinder: {err}"))?;
        if insert {
            pathfinder.add_object_to_pathfind_map(object)
        } else {
            pathfinder.remove_object_from_pathfind_map(object)
        }
    }
    pub fn ai_data(&self) -> &Arc<RwLock<AIDataStore>> {
        &self.ai_data
    }
    pub(crate) fn game_logic_mutex(self: &Arc<Self>) -> &'static Mutex<crate::system::game_logic::GameLogic> {
        self.core_game_logic.get_or_init(|| {
            let logic = crate::system::game_logic::GameLogic::new_with_engine_stores(Arc::clone(self));
            let partition = logic.partition_weak();
            // Process-lifetime Core slot: leak so accessors keep `&'static Mutex`.
            let logic: &'static Mutex<crate::system::game_logic::GameLogic> =
                Box::leak(Box::new(Mutex::new(logic)));
            // C++ findObjectByID resolves this Core's own GameLogic.
            if let Err(error) = self.services.object_registry().bind_owning_logic(logic, partition) {
                log::warn!("core GameLogic: {error}");
            }
            logic
        })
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
    fn uninstall_common(&self) {
        // Release this engine's slots while its Common is still current, then
        // pop the Common itself.
        if let Self::Core(core) = self {
            common_upgrade::uninstall_upgrade_center_if_current(core.upgrade_center());
            ini_ai_data::uninstall_ai_data_store_if_current(core.ai_data());
        }
        let _ = common_services::uninstall_common_services_if_current(self.services().common());
    }
}

// Built-in per-thread publication stack for transitional free-function bridges.
//
// Long-term: delete this TLS and pass `&WorldServices` / `&mut GameLogic`
// explicitly (C++ ownership-through-the-engine). Host/runtime paths in Main
// already prefer owned `world_services`; nested GameLogic-crate free functions
// still resolve here until those call sites are migrated.
thread_local! {
    static SCOPED_ACTIVE: std::cell::RefCell<Vec<PublishedOwner>> =
        const { std::cell::RefCell::new(Vec::new()) };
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
fn stack_push(owner: PublishedOwner) {
    SCOPED_ACTIVE.with(|stack| stack.borrow_mut().push(owner));
}
fn stack_pop_if_head(owner: &PublishedOwner) -> bool {
    // Take the popped owner out of the borrow so its drop (which may tear down
    // a whole world) runs after the stack borrow is released.
    let popped = SCOPED_ACTIVE.with(|stack| {
        let mut active = stack.borrow_mut();
        if active.last().is_some_and(|head| head.same(owner)) {
            active.pop()
        } else {
            None
        }
    });
    popped.is_some()
}
fn stack_retain_not(owner: &PublishedOwner) {
    // Removed owners are dropped after the borrow ends (see `stack_pop_if_head`).
    let removed: Vec<PublishedOwner> = SCOPED_ACTIVE.with(|stack| {
        let mut active = stack.borrow_mut();
        let (removed, kept) = std::mem::take(&mut *active)
            .into_iter()
            .partition(|entry| entry.same(owner));
        *active = kept;
        removed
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
    SCOPED_ACTIVE.with(|stack| stack.borrow().len())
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
pub fn active() -> Arc<EngineStores> {
    match published_owner() {
        Some(PublishedOwner::Core(core)) => core,
        Some(PublishedOwner::Services(_)) => {
            panic!("Core AI runtime requested from a Main world-services boundary")
        }
        None => panic!(
            "EngineStores::active requires with_active_stores / install_active (no process-lifetime fallback bag)"
        ),
    }
}
pub fn try_active_services() -> Option<Arc<WorldServices>> {
    published_owner().map(|owner| Arc::clone(owner.services()))
}
pub fn active_services() -> Arc<WorldServices> {
    try_active_services().expect(
        "WorldServices::active_services requires with_world_services / install_services (no process bag)",
    )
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
fn uninstall(owner: &PublishedOwner) -> bool {
    let was_head = stack_head().is_some_and(|head| head.same(owner));
    let restored = if was_head {
        stack_pop_if_head(owner);
        stack_head()
    } else {
        stack_retain_not(owner);
        None
    };
    if was_head {
        owner.uninstall_common();
        if let Some(restored) = restored {
            restored.install_common();
            // Main services do not own the Common AI parser slot. If a Core
            // owner was popped above them, restore the still-installed Core
            // parser below them without selecting/constructing a runtime.
            if matches!(owner, PublishedOwner::Core(_))
                && matches!(restored, PublishedOwner::Services(_))
            {
                if let Some(prior_data) = stack_prior_core_ai_data() {
                    ini_ai_data::install_ai_data_store(prior_data);
                }
            }
        }
    }
    was_head
}
pub fn uninstall_active_if_current(core: &Arc<EngineStores>) -> bool {
    uninstall(&PublishedOwner::Core(Arc::clone(core)))
}
pub fn uninstall_services(services: &Arc<WorldServices>) -> bool {
    uninstall(&PublishedOwner::Services(Arc::clone(services)))
}
pub(crate) fn restore_active(
    expected: &Arc<EngineStores>,
    previous: Option<Arc<EngineStores>>,
) -> bool {
    let owner = PublishedOwner::Core(Arc::clone(expected));
    if !is_published(&owner) {
        return false;
    }
    let removed = uninstall(&owner);
    if let Some(previous) = previous {
        if !is_active(&previous) {
            install_active(previous);
        }
    }
    removed
}
fn with_owner<R>(owner: PublishedOwner, f: impl FnOnce() -> R) -> R {
    struct RestoreScope {
        owner: PublishedOwner,
        prior_common: Option<Arc<CommonServices>>,
        prior_upgrade: Option<Arc<RwLock<UpgradeCenter>>>,
        prior_ai_data: Option<Arc<RwLock<AIDataStore>>>,
    }
    impl Drop for RestoreScope {
        fn drop(&mut self) {
            stack_pop_if_head(&self.owner);
            if let PublishedOwner::Core(core) = &self.owner {
                let upgrade = core.upgrade_center();
                if Arc::ptr_eq(&common_upgrade::get_upgrade_center(), upgrade) {
                    if let Some(previous) = self.prior_upgrade.take() {
                        common_upgrade::install_upgrade_center(previous);
                    } else {
                        common_upgrade::uninstall_upgrade_center_if_current(upgrade);
                    }
                }
            }
            if let PublishedOwner::Core(core) = &self.owner {
                if Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), core.ai_data()) {
                    if let Some(previous) = self.prior_ai_data.take() {
                        ini_ai_data::install_ai_data_store(previous);
                    } else {
                        ini_ai_data::uninstall_ai_data_store_if_current(core.ai_data());
                    }
                }
            }
            // The engine's own upgrade/AIData slots are restored above while
            // its Common is current; only then is the Common popped.
            if common_services::uninstall_common_services_if_current(self.owner.services().common()) {
                if let Some(previous) = self.prior_common.take() {
                    common_services::install_common_services(previous);
                }
            }
        }
    }
    // Publish the world's own Common first: its UpgradeCenter and AIData slots
    // live in that Common (C++ TheUpgradeCenter / TheAI per GameEngine).
    let prior_common = common_services::install_common_services(Arc::clone(owner.services().common()));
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
    stack_push(owner.clone());
    let _restore = RestoreScope {
        owner,
        prior_common,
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

/// Swap AI contents for the scoped-bundle restoration fixture.
#[cfg(test)]
pub(crate) fn take_ai_for_world_boundary(bundle: &Arc<EngineStores>) -> AI {
    let mut ai = write_or_recover(bundle.ai());
    std::mem::replace(&mut *ai, AI::new())
}

/// Restore the fixture's captured AI contents to its original bundle.
#[cfg(test)]
pub(crate) fn replace_ai_for_world_boundary(bundle: &Arc<EngineStores>, next: AI) -> AI {
    let mut ai = write_or_recover(bundle.ai());
    std::mem::replace(&mut *ai, next)
}

#[cfg(test)]
fn active_stack_depth() -> usize {
    stack_depth()
}

#[cfg(test)]
mod tests {
    /// Resolve with the per-thread test convenience world disabled, so the
    /// "nothing published" contract itself stays testable.
    fn strict<R>(f: impl FnOnce() -> R) -> R {
        struct Restore;
        impl Drop for Restore {
            fn drop(&mut self) {
                super::TEST_AMBIENT_SUPPRESSED.with(|flag| flag.set(false));
            }
        }
        super::TEST_AMBIENT_SUPPRESSED.with(|flag| flag.set(true));
        let _restore = Restore;
        f()
    }

    use super::*;

    #[test]
    fn client_visuals_follow_world_rollback_and_commit() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);
        let client = crate::helpers::TheGameClient::get().expect("logic client bridge");
        let drawable_id = 9_700_101;
        let object_id = 9_700_102;

        let live = new_for_world();
        // Constructing a candidate must not publish its empty visual maps.
        let candidate = new_for_world();
        assert_eq!(active_stack_depth(), 0);
        install_active(Arc::clone(&live));
        client.seed_drawable_pose_for_test(drawable_id, crate::common::Coord3D::ZERO, 0.25);
        client.begin_object_model_draw_frame(object_id);
        client.set_object_wheel_info(object_id, crate::helpers::DrawWheelInfo::default());
        crate::helpers::ClientVisualHandle::new(Arc::clone(live.services()))
            .note_weapon_recoil(object_id, 2.0, 0.5);
        let live_light = crate::helpers::create_scene_point_light();
        client.add_tree(
            drawable_id,
            &crate::common::Coord3D::ZERO,
            1.0,
            0.0,
            0.0,
            &crate::object::draw::w3d_tree_draw::W3DTreeDrawModuleData::new(),
        );

        // Map/save staging works on its own captured bundle. Reusing IDs in
        // the candidate cannot overwrite any live-world presentation data.
        with_active_stores(&candidate, || {
            assert!(client.find_drawable_by_id(drawable_id).is_none());
            assert!(client.get_object_wheel_info(object_id).is_none());
            assert!(client.get_registered_tree(drawable_id).is_none());
            assert!(
                crate::helpers::ClientVisualHandle::new(Arc::clone(candidate.services()))
                    .take_weapon_recoils()
                    .is_empty()
            );
            assert!(crate::helpers::scene_point_lights().is_empty());
            client.seed_drawable_pose_for_test(
                drawable_id,
                crate::common::Coord3D::new(3.0, 4.0, 5.0),
                0.75,
            );
            assert_eq!(crate::helpers::create_scene_point_light(), 1);
            crate::helpers::ClientVisualHandle::new(Arc::clone(candidate.services()))
                .note_weapon_recoil(object_id, 4.0, 0.75);
        });
        assert_eq!(live_light, 1);
        let candidate_visuals =
            crate::helpers::ClientVisualHandle::new(Arc::clone(candidate.services()));
        let captured = candidate_visuals.snapshot_objectless_drawables();
        assert_eq!(captured.len(), 1);
        assert_eq!(captured[0].1.orientation, 0.75);
        assert_eq!(
            candidate_visuals.take_weapon_recoils(),
            vec![(object_id, 4.0, 0.75)]
        );
        assert_eq!(
            client.find_drawable_by_id(drawable_id).unwrap().orientation,
            0.25
        );
        assert_eq!(
            crate::helpers::ClientVisualHandle::new(Arc::clone(live.services()))
                .take_weapon_recoils(),
            vec![(object_id, 2.0, 0.5)]
        );
        assert_eq!(
            live.client_visuals().model_draw_frames.lock().len(),
            1
        );
        assert_eq!(live.client_visuals().terrain_trees.lock().len(), 1);

        // Failed candidate: dropping it leaves the installed live world and
        // its visual state intact. Successful candidate: the candidate's
        // bundle becomes the head and the buried old world can be dropped.
        install_active(Arc::clone(&candidate));
        assert_eq!(
            client.find_drawable_by_id(drawable_id).unwrap().orientation,
            0.75
        );
        assert!(uninstall_active_if_current(&candidate));
        assert_eq!(
            client.find_drawable_by_id(drawable_id).unwrap().orientation,
            0.25
        );
        candidate_visuals.clear_visual_state_for_reset();
        with_active_stores(&candidate, || {
            assert!(client.find_drawable_by_id(drawable_id).is_none());
            assert!(crate::helpers::scene_point_lights().is_empty());
            client.seed_drawable_pose_for_test(
                drawable_id,
                crate::common::Coord3D::new(3.0, 4.0, 5.0),
                0.75,
            );
        });
        assert_eq!(
            client.find_drawable_by_id(drawable_id).unwrap().orientation,
            0.25
        );
        install_active(Arc::clone(&candidate));
        assert!(!uninstall_active_if_current(&live));
        assert_eq!(
            client.find_drawable_by_id(drawable_id).unwrap().orientation,
            0.75
        );
        assert!(uninstall_active_if_current(&candidate));
        assert_eq!(active_stack_depth(), 0);
    }

    #[test]
    fn drawable_recoil_uses_bound_world_even_when_another_is_active() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);
        let a = new_for_world();
        let b = new_for_world();
        let a_weak = Arc::downgrade(&a);
        let a_visuals = crate::helpers::ClientVisualHandle::new(Arc::clone(a.services()));
        let b_visuals = crate::helpers::ClientVisualHandle::new(Arc::clone(b.services()));
        let mut drawable = crate::object::drawable::Drawable::new(
            71,
            81,
            "RecoilOwnerTest".to_string(),
            crate::object::drawable::DrawableType::Animated,
        );
        drawable.bind_visual_owner(a_visuals.downgrade());

        install_active(Arc::clone(&b));
        drawable.apply_weapon_recoil(2.5, 0.75);
        assert!(b_visuals.take_weapon_recoils().is_empty());
        assert_eq!(a_visuals.take_weapon_recoils(), vec![(81, 2.5, 0.75)]);
        assert!(uninstall_active_if_current(&b));

        drop(a_visuals);
        drop(a);
        assert!(a_weak.upgrade().is_none(), "drawable must not retain world");
        drawable.apply_weapon_recoil(1.0, 0.25);
        assert!(b_visuals.take_weapon_recoils().is_empty());
    }

    #[test]
    fn client_created_drawable_keeps_its_world_after_active_switch() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);
        let a = new_for_world();
        let b = new_for_world();
        let a_weak = Arc::downgrade(&a);
        let a_visuals = crate::helpers::ClientVisualHandle::new(Arc::clone(a.services()));
        let b_visuals = crate::helpers::ClientVisualHandle::new(Arc::clone(b.services()));
        install_active(Arc::clone(&a));
        let template = crate::common::DefaultThingTemplate::new("VisualOwnerTest".to_string());
        let id = crate::helpers::TheGameClient::get()
            .expect("client bridge")
            .create_drawable(&template);
        let drawable = a
            .client_visuals()
            .drawables
            .lock()
            .get(&id)
            .and_then(|state| state.drawable.clone())
            .expect("created drawable");
        let mut saved = a
            .client_visuals()
            .drawables
            .lock()
            .get(&id)
            .cloned()
            .expect("saved drawable");
        saved.position = crate::common::Coord3D::new(4.0, 5.0, 6.0);
        saved.orientation = 0.5;
        saved.beam_start = Some(crate::common::Coord3D::ZERO);
        saved.beam_end = Some(crate::common::Coord3D::new(1.0, 2.0, 3.0));
        install_active(Arc::clone(&b));
        let b_id = crate::helpers::TheGameClient::get()
            .expect("client bridge")
            .create_drawable(&template);
        drawable.write().unwrap().apply_weapon_recoil(1.5, 0.25);
        assert_eq!(
            a_visuals.take_weapon_recoils(),
            vec![(crate::common::INVALID_ID, 1.5, 0.25)]
        );
        assert!(b_visuals.take_weapon_recoils().is_empty());
        a_visuals.restore_objectless_drawable(id, &saved);
        let restored = a
            .client_visuals()
            .drawables
            .lock()
            .get(&id)
            .cloned()
            .unwrap();
        assert_eq!(restored.position, saved.position);
        assert_eq!(restored.orientation, saved.orientation);
        assert_eq!(restored.beam_end, saved.beam_end);
        assert_eq!(
            b.client_visuals()
                .drawables
                .lock()
                .get(&b_id)
                .unwrap()
                .position,
            crate::common::Coord3D::ZERO
        );
        a_visuals.clear_objectless_drawables();
        assert!(a.client_visuals().drawables.lock().is_empty());
        assert!(
            b.client_visuals()
                .drawables
                .lock()
                .contains_key(&b_id)
        );
        assert!(uninstall_active_if_current(&b));
        assert!(uninstall_active_if_current(&a));
        drop(a_visuals);
        drop(saved);
        drop(restored);
        drop(a);
        assert!(a_weak.upgrade().is_none(), "drawable must not retain world");
    }

    #[test]
    fn dropping_newer_world_restores_previous_as_active() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        // Construct A, construct B (both at their start boundaries), drop B:
        // the audit's headline ordering. Resolution must fail closed to A,
        // never to the engine-lifetime fallback.
        let a = new_for_world();
        install_active(Arc::clone(&a));
        let b = new_for_world();
        let displaced_by_b = install_active(Arc::clone(&b));
        assert!(displaced_by_b.as_ref().is_some_and(|p| Arc::ptr_eq(p, &a)));
        assert!(Arc::ptr_eq(&active(), &b));

        uninstall_active_if_current(&b); // GameLogic::drop for B
        assert!(Arc::ptr_eq(&active(), &a));
        assert!(Arc::ptr_eq(&the_ai(), a.ai()));
        assert!(Arc::ptr_eq(&upgrade_center(), a.upgrade_center()));
        assert!(Arc::ptr_eq(&shroud_manager(), a.shroud()));
        // The Common INI funnels mirror the reinstated head.
        assert!(Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), a.ai_data()));
        assert!(Arc::ptr_eq(
            &common_upgrade::get_upgrade_center(),
            a.upgrade_center()
        ));

        let services = new_world_services();
        install_services(Arc::clone(&services));
        assert!(Arc::ptr_eq(&active_services(), &services));
        assert!(Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), a.ai_data()));
        install_active(Arc::clone(&b));
        assert!(uninstall_active_if_current(&b));
        assert!(Arc::ptr_eq(&active_services(), &services));
        assert!(Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), a.ai_data()));
        assert!(uninstall_services(&services));
        assert!(Arc::ptr_eq(&active(), &a));
        assert!(uninstall_active_if_current(&a));
        assert_eq!(active_stack_depth(), 0);
    }

    #[test]
    fn staged_restore_rollback_never_touches_process_lifetime() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        // Live world A with content worth protecting.
        let a = new_for_world();
        install_active(Arc::clone(&a));
        let shroud_before = lock_or_recover(a.shroud()).snapshot_state();
        // Capture the live bundle explicitly and take the live AI/shroud
        // contents out (fresh defaults stay behind as staging scratch).
        let live_bundle = active();
        assert!(Arc::ptr_eq(&live_bundle, &a));
        let live_ai = take_ai_for_world_boundary(&live_bundle);
        let live_shroud = with_active_stores(&live_bundle, || {
            let manager = shroud_manager();
            let mut guard = lock_or_recover(&manager);
            std::mem::replace(&mut *guard, ShroudManager::new())
        });

        // The candidate installs at its start_new_game boundary.
        let b = new_for_world();
        install_active(Arc::clone(&b));

        // Early Err: locals drop newest-declared-first, so staged GameLogic B
        // drops before rollback; B's drop pops it and reinstates A as head...
        uninstall_active_if_current(&b);
        assert!(Arc::ptr_eq(&active(), &a));

        // ...then rollback reinstalls the live contents through the CAPTURED
        // bundle handle (pinned via with_active_stores), never
        // through ambient/engine-lifetime resolution. This is exactly the
        // ordering that used to install A's AI/shroud into the
        // engine-lifetime bundle.
        let pinned_bundle = Arc::clone(&live_bundle);
        with_active_stores(&live_bundle, move || {
            let scratch_ai = take_ai_for_world_boundary(&pinned_bundle);
            drop(scratch_ai);
            let replaced = replace_ai_for_world_boundary(&pinned_bundle, live_ai);
            drop(replaced);
            // Shroud rides the same pinned ambient funnel.
            let manager = shroud_manager();
            let mut guard = lock_or_recover(&manager);
            let scratch_shroud = std::mem::replace(&mut *guard, live_shroud);
            drop(scratch_shroud);
        });

        // A serves its own bundle and contents again...
        assert!(Arc::ptr_eq(&the_ai(), a.ai()));
        assert!(Arc::ptr_eq(&shroud_manager(), a.shroud()));
        let shroud_after = lock_or_recover(a.shroud()).snapshot_state();
        assert_eq!(shroud_before, shroud_after);
        // No process-lifetime bag remains to pollute; A alone is authoritative.

        assert!(uninstall_active_if_current(&a));
        assert_eq!(active_stack_depth(), 0);
    }

    #[test]
    fn unscoped_active_services_panics_without_process_bag() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| strict(active_services))).is_err(),
            "unscoped active_services must not mint a process bag"
        );
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| strict(active))).is_err(),
            "unscoped active must not mint a process bag"
        );
    }

    #[test]
    fn world_construction_does_not_touch_the_active_slot() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        let _bundled = new_for_world();
        let _plain = EngineStores::new_for_world();

        assert_eq!(active_stack_depth(), 0);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| strict(active))).is_err(),
            "constructing a world must not publish a process bag"
        );
    }

    #[test]
    fn one_upgrade_center_per_bundle_shared_with_common() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);
        // A world snapshots Common's process center under a fresh lock.
        let world = new_for_world();
        assert!(!Arc::ptr_eq(
            world.upgrade_center(),
            &common_upgrade::process_lifetime_upgrade_center()
        ));
        let engine = common_upgrade::process_lifetime_upgrade_center()
            .read()
            .unwrap()
            .clone();
        for template in world.upgrade_center().read().unwrap().get_all_upgrades() {
            let engine_template = engine.find_upgrade(template.get_name().as_str()).unwrap();
            assert_eq!(engine_template.get_mask(), template.get_mask());
        }
        // Installed, GameLogic and Common resolve the same instance.
        install_active(Arc::clone(&world));
        assert!(Arc::ptr_eq(&upgrade_center(), world.upgrade_center()));
        assert!(Arc::ptr_eq(
            &common_upgrade::get_upgrade_center(),
            world.upgrade_center()
        ));
        assert!(uninstall_active_if_current(&world));
        assert_eq!(active_stack_depth(), 0);
    }

    #[test]
    fn with_active_stores_pins_and_restores_resolution() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        let a = new_for_world();
        install_active(Arc::clone(&a));
        let b = new_for_world();

        let scoped_saw_bundle = with_active_stores(&b, || {
            assert!(Arc::ptr_eq(&active(), &b));
            assert!(Arc::ptr_eq(&the_ai(), b.ai()));
            assert!(Arc::ptr_eq(&shroud_manager(), b.shroud()));
            assert!(Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), b.ai_data()));
            // Nested scopes: innermost wins, outer restored after.
            let nested = with_active_stores(&a, || Arc::ptr_eq(&active(), &a));
            assert!(nested);
            assert!(Arc::ptr_eq(&active(), &b));
            true
        });
        assert!(scoped_saw_bundle);
        assert!(Arc::ptr_eq(&active(), &a));
        assert!(Arc::ptr_eq(&ini_ai_data::get_ai_data_store(), a.ai_data()));
        assert!(Arc::ptr_eq(
            &common_upgrade::get_upgrade_center(),
            a.upgrade_center()
        ));

        assert!(uninstall_active_if_current(&a));
        assert_eq!(active_stack_depth(), 0);
    }

    #[test]
    fn with_active_stores_restores_on_unwind() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        let b = new_for_world();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_active_stores(&b, || panic!("scoped active-stores unwind probe"));
        }))
        .is_err();
        assert!(panicked);

        // Scoped publication and the Common INI slots are restored even on
        // unwind: no published owner remains (no process-lifetime bag).
        assert_eq!(active_stack_depth(), 0);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| strict(active))).is_err(),
            "unscoped active() must not resolve a process bag"
        );
        assert!(Arc::ptr_eq(
            &ini_ai_data::get_ai_data_store(),
            &ini_ai_data::process_lifetime_ai_data_store()
        ));
    }

    #[test]
    fn restore_active_reinstates_previous_only_while_head() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        let a = new_for_world();
        let b = new_for_world();
        let c = new_for_world();
        install_active(Arc::clone(&a));

        let displaced_by_b = install_active(Arc::clone(&b));
        assert!(displaced_by_b.as_ref().is_some_and(|p| Arc::ptr_eq(p, &a)));
        assert!(restore_active(&b, displaced_by_b));
        assert!(Arc::ptr_eq(&active(), &a));

        // A newer install between install and restore must not be clobbered.
        let displaced_by_c = install_active(Arc::clone(&c));
        assert!(displaced_by_c.as_ref().is_some_and(|p| Arc::ptr_eq(p, &a)));
        assert!(!restore_active(&b, Some(Arc::clone(&a))));
        assert!(Arc::ptr_eq(&active(), &c));

        assert!(uninstall_active_if_current(&c));
        assert!(Arc::ptr_eq(&active(), &a));
        assert!(uninstall_active_if_current(&a));
        assert_eq!(active_stack_depth(), 0);
    }

    #[test]
    fn dropping_buried_world_cannot_be_reinstated_by_later_pop() {
        let _serial = crate::test_sync::lock();
        assert_eq!(active_stack_depth(), 0);

        // The staged-commit ordering: A live, B staged on top, A dies while
        // B is the newer world (host drops the old world after install).
        let a = new_for_world();
        let b = new_for_world();
        install_active(Arc::clone(&a));
        install_active(Arc::clone(&b));

        assert!(!uninstall_active_if_current(&a)); // buried: head unchanged
        assert!(Arc::ptr_eq(&active(), &b));
        assert_eq!(active_stack_depth(), 1);

        // The newer world dying later leaves no published owner and must
        // never reinstate the dead world A (no process-lifetime bag).
        assert!(uninstall_active_if_current(&b));
        assert_eq!(active_stack_depth(), 0);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| strict(active))).is_err(),
            "unscoped active() must not resolve a process bag"
        );
    }
}

#[cfg(test)]
mod client_random_isolation_tests {
    use super::*;

    #[test]
    fn client_random_stream_is_owned_per_world() {
        let a = WorldServices::new_for_world();
        let b = WorldServices::new_for_world();
        a.seed_client_random(7);
        b.seed_client_random(7);
        let first_a = a.client_random_value_real(0.0, 1.0);
        // Drawing on A must not advance B: B's first draw equals A's first draw.
        for _ in 0..5 {
            a.client_random_value(0, 100);
        }
        assert_eq!(b.client_random_value_real(0.0, 1.0), first_a);
        // And hi <= lo draws nothing.
        assert_eq!(b.client_random_value(5, 4), 4);
    }
}
