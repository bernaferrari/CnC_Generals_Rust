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
use crate::helpers::{ClientVisualState, EvaState, InGameUIState};
use crate::system::game_logic::RadarUpdate;
use crate::system::shroud_manager::ShroudManager;
use crate::system::world_logic_managers::WorldLogicManagers;
use game_engine::common::common_services::{self, CommonServices};
use game_engine::common::owned_lock::ProjectedRwLock;
use parking_lot::RwLock as ParkingRwLock;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize};
use std::sync::{Arc, Mutex, RwLock, OnceLock};

/// Per-world session flags formerly process atomics on `TheGameLogic` bridge.
pub struct SessionLogicFlags {
    pub(crate) game_paused: AtomicBool,
    pub(crate) game_pause_music: AtomicBool,
    pub(crate) intro_movie_playing: AtomicBool,
    pub(crate) start_new_game_requested: AtomicBool,
    pub(crate) game_start_rank_points: AtomicI32,
    pub(crate) global_difficulty: AtomicI32,
    pub(crate) local_allied_victory: AtomicBool,
    pub(crate) local_allied_defeat: AtomicBool,
    pub(crate) single_alliance_remaining: AtomicBool,
    pub(crate) victory_flags_from_live: AtomicBool,
    pub(crate) local_player_defeated: AtomicBool,
    pub(crate) hulk_max_lifetime_override: AtomicI32,
    pub(crate) input_enabled: AtomicBool,
    pub(crate) radar_attack_glow: AtomicBool,
    pub(crate) script_temp_group_id: AtomicU32,
    /// C++ ScriptGroup default-name counter (was process SCRIPT_GROUP_ID).
    pub(crate) script_group_name_id: AtomicU32,
    /// 0 = not inside GameLogic::update; else frame.saturating_add(1).
    pub(crate) in_update_frame_plus_one: AtomicU32,
    pub(crate) rogue_eva_disable_warned: AtomicBool,
    pub(crate) next_formation_id: AtomicU32,
    pub next_command_id: AtomicU32,
    pub(crate) object_manager_reset_count: AtomicUsize,
    pub(crate) next_drawable_id: AtomicU32,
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
pub(crate) struct PendingReplayCamera {
    pub(crate) position: [f32; 3],
    pub(crate) angle: f32,
    pub(crate) pitch: f32,
    pub(crate) zoom: f32,
    /// C++ `TheMouse->getMouseCursor()` integer recorded with the pose.
    pub(crate) cursor: i32,
    /// C++ `LookAtTranslator::m_currentPos` pixel recorded with the pose.
    pub(crate) pixel: (i32, i32),
    /// C++ `GameMessage::getPlayerIndex()` — original issuing player.
    pub(crate) player_index: i32,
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
pub(crate) struct GhostObjectStores {
    pub(crate) ghost_objects: crate::object::ghost_object::GhostObjectManager,
    pub(crate) w3d_ghost_objects: crate::object::w3d_ghost_object::W3DGhostObjectManager,
}

/// Per-world definition & overlay stores consolidated under one lock (7 -> 1).
/// Callers must drop guards before calling helpers that may lock another store
/// (e.g., `parse_object_creation_lists_from_str` runs before locking `ocl_store`).
pub struct WorldDefStores {
    pub(crate) weapon_store: Option<crate::weapon::WeaponStore>,
    pub(crate) ocl_store: Option<crate::object_creation_list::store::ObjectCreationListStore>,
    pub(crate) special_power_store: crate::object::special_power_template::SpecialPowerStore,
    pub(crate) tech_tree: crate::upgrade::prerequisites::TechTree,
    pub(crate) rank_info_store: crate::system::rank_info::RankInfoStore,
    pub(crate) map_string_overlay: std::collections::HashMap<String, String>,
    pub(crate) armor_definitions: generals_sim::armor::ArmorDefinitions,
}

/// Presentation UI bridge state and visual hooks consolidated under one lock (3 -> 1).
/// All accessors are pure leaf reads/clones/swaps; lock guards drop before any
/// callback execution or old-`Arc` drop.
#[derive(Default)]
pub(crate) struct PresentationBridgeStores {
    in_game_ui: InGameUIState,
    control_bar_bridge: Option<std::sync::Arc<crate::control_bar::ControlBarBridge>>,
    hooks: EngineHooks,
}

/// Service values shared by Main and the standalone Core runtime. No Core AI.
pub struct WorldServices {
    pub(super) object_ids: Arc<ObjectIds>,
    // Standalone hosts supply their own AI. Core objects can reach theirs
    // without retaining the whole engine or selecting the published world.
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
    /// This world's client-visual random stream (C++ GameClientRandomValue for
    /// logic-side draws); isolated per world, not Common's shared stream.
    client_random: parking_lot::Mutex<game_engine::common::random_value::RandomState>,
    logic_managers: WorldLogicManagers,
    players: Arc<RwLock<crate::player::PlayerList>>,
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
    locomotor_store: std::sync::Arc<crate::locomotor::LocomotorStore>,
    /// Headless GameClient ImageCollection when no live client is registered
    /// (type-erased `Arc<RwLock<ImageCollection>>` owned by the GameClient crate).
    client_image_collection: Mutex<Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>>,
    host_script_query: Mutex<crate::scripting::conditions::HostScriptQuerySnapshot>,
    selection: Arc<RwLock<crate::commands::selection::SelectionManager>>,
    sides: Arc<RwLock<generals_sim::sides::SidesList>>,
    ghosts: Arc<ParkingRwLock<GhostObjectStores>>,
    pending_team_script_events: Mutex<Vec<crate::team::PendingTeamScriptEvent>>,
    /// C++ `TheTeamFactory` of this world (Main's GameLogic shares this handle).
    team_factory: crate::team::TeamFactoryHandle,
    def_stores: Arc<ParkingRwLock<WorldDefStores>>,
    /// Lazy default-load attempts belong to this world, including failures.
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
    pub(crate) fn new_for_world() -> Self {
        Self::with_common(fresh_common_for_world())
    }

    /// Create fresh match services in the specified application's channels.
    pub fn in_application(application: Arc<common_services::ApplicationChannels>) -> Self {
        Self::with_common(Arc::new(CommonServices::in_application(application)))
    }

    fn with_common(common: Arc<CommonServices>) -> Self {
        let players = Arc::new(RwLock::new(crate::player::PlayerList::new()));
        let team_factory = crate::team::TeamFactoryHandle::new();
        let selection = Arc::new(RwLock::new(crate::commands::selection::SelectionManager::new()));
        let logic_managers = WorldLogicManagers::default();
        Self {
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
            locomotor_store: crate::locomotor::new_locomotor_store(common.ini.locomotor_handle()),
            common,
            client_random: parking_lot::Mutex::new(Default::default()),
            logic_managers,
            players,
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
            client_image_collection: Mutex::new(None),
            host_script_query: Mutex::new(Default::default()),
            selection,
            sides: Arc::new(RwLock::new(generals_sim::sides::SidesList::new())),
            ghosts: Arc::new(ParkingRwLock::new(GhostObjectStores {
                ghost_objects: crate::object::ghost_object::GhostObjectManager::new(),
                w3d_ghost_objects: crate::object::w3d_ghost_object::W3DGhostObjectManager::new(),
            })),
            pending_team_script_events: Mutex::new(Vec::new()),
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
            ocl_defaults_initialized: OnceLock::new(),
            presentation_bridge: Arc::new(ParkingRwLock::new(PresentationBridgeStores::default())),
            committed_live_states: Mutex::new(std::collections::HashMap::new()),
            scripts: crate::scripting::engine::WorldScriptState::default(),
            reentrant_locomotor_snapshot: parking_lot::Mutex::new(None),
        }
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
    /// Client-side random integer (visual only). C++ RandomValue.cpp:189-196:
    /// only a wrapping delta == 0 (hi == lo - 1) skips the draw; wider inverted
    /// ranges still consume one, reproduced inside `next_int`.
    pub(crate) fn client_random_value(&self, lo: i32, hi: i32) -> i32 {
        self.client_random.lock().next_int(lo, hi)
    }
    /// Client-side random real (visual only); `hi <= lo` returns `hi` without a draw.
    pub fn client_random_value_real(&self, lo: f32, hi: f32) -> f32 {
        self.client_random.lock().next_real(lo, hi)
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
    pub(crate) fn logic_frame(&self) -> u32 {
        let plus = self
            .session_flags
            .in_update_frame_plus_one
            .load(std::sync::atomic::Ordering::Relaxed);
        if plus != 0 {
            return plus - 1;
        }
        self.logic_clock.load(std::sync::atomic::Ordering::Relaxed)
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
    pub(crate) fn locomotor_store(
        &self,
    ) -> &std::sync::Arc<crate::locomotor::LocomotorStore> {
        &self.locomotor_store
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
    pub(crate) fn host_script_query(
        &self,
    ) -> &Mutex<crate::scripting::conditions::HostScriptQuerySnapshot> {
        &self.host_script_query
    }
    /// This world's script engine slot and script side tables.
    pub fn scripts(&self) -> &crate::scripting::engine::WorldScriptState {
        &self.scripts
    }
    pub(crate) fn selection(&self) -> &Arc<RwLock<crate::commands::selection::SelectionManager>> {
        &self.selection
    }
    pub fn sides(&self) -> &Arc<RwLock<generals_sim::sides::SidesList>> {
        &self.sides
    }
    pub(crate) fn pending_team_script_events(
        &self,
    ) -> &Mutex<Vec<crate::team::PendingTeamScriptEvent>> {
        &self.pending_team_script_events
    }
    /// C++ `TheTeamFactory` owned by this world.
    pub fn team_factory(&self) -> &crate::team::TeamFactoryHandle {
        &self.team_factory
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
    pub(crate) fn special_power_store(
        &self,
    ) -> ProjectedRwLock<WorldDefStores, crate::object::special_power_template::SpecialPowerStore> {
        ProjectedRwLock::new(
            Arc::clone(&self.def_stores),
            |stores| &stores.special_power_store,
            |stores| &mut stores.special_power_store,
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


use crate::{read_or_recover, write_or_recover};


fn install_common(services: &WorldServices) {
    common_services::install_common_services(Arc::clone(services.common()));
    services.locomotor_store().sync_from_definitions();
}

// Built-in per-thread publication stack for transitional free-function bridges.
//
// Long-term: delete this TLS and pass `&WorldServices` / `&mut GameLogic`
// explicitly (C++ ownership-through-the-engine). Host/runtime paths in Main
// already prefer owned `world_services`; nested GameLogic-crate free functions
// still resolve here until those call sites are migrated.
use game_engine::common::service_bindings::{BindingId, ServiceBindings};

thread_local! {
    static SCOPED_ACTIVE: std::cell::RefCell<ServiceBindings<Arc<WorldServices>>> =
        const { std::cell::RefCell::new(ServiceBindings::new()) };
}

/// Current published owner, or `None` when the stack is unavailable.
///
/// Drop glue for owned objects can run while this thread-local is being torn
/// down or while the stack itself is mutably borrowed (popping the last owner
/// drops its world). Both cases must read as "nothing published" instead of
/// panicking inside a destructor.
fn stack_head() -> Option<Arc<WorldServices>> {
    SCOPED_ACTIVE
        .try_with(|stack| stack.try_borrow().ok().and_then(|s| s.last().cloned()))
        .ok()
        .flatten()
}
fn stack_push(owner: Arc<WorldServices>) -> BindingId {
    SCOPED_ACTIVE.with(|stack| stack.borrow_mut().push(owner))
}
#[cfg(test)]
fn stack_depth() -> usize {
    SCOPED_ACTIVE.with(|stack| stack.borrow().iter().len())
}

fn published_owner() -> Option<Arc<WorldServices>> {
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
    static TEST_THREAD_DEFAULT: std::cell::RefCell<Option<Arc<WorldServices>>> =
        const { std::cell::RefCell::new(None) };
    static TEST_AMBIENT_SUPPRESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(test, feature = "test-ambient-services"))]
fn test_thread_default_owner() -> Option<Arc<WorldServices>> {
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
            let owner = new_world_services();
            TEST_ADOPT_COMMON.with(|slot| *slot.borrow_mut() = None);
            install_common(&owner);
            *slot.borrow_mut() = Some(owner.clone());
            Some(owner)
        })
        .ok()
        .flatten()
}
pub fn try_active_services() -> Option<Arc<WorldServices>> {
    published_owner()
}
#[track_caller]
pub fn active_services() -> Arc<WorldServices> {
    published_owner().expect("No world bound. Scope the operation with with_world_services")
}
pub fn is_services_active(services: &Arc<WorldServices>) -> bool {
    stack_head().is_some_and(|head| Arc::ptr_eq(&head, services))
}
pub fn install_services(services: Arc<WorldServices>) {
    install_common(&services);
    stack_push(services);
}

/// GameLogic destruction ends every installation of this world. In particular,
/// switching A -> B -> A must not resurrect A when B later leaves the stack.
pub fn retire_services(services: &Arc<WorldServices>) {
    let (was_head, removed) = SCOPED_ACTIVE.with(|stack| {
        let mut active = stack.borrow_mut();
        let is_this_world = |world: &Arc<WorldServices>| Arc::ptr_eq(world, services);
        let was_head = active.last().is_some_and(is_this_world);
        (was_head, active.remove_all(is_this_world))
    });
    for _ in removed {
        common_services::remove_common_services(services.common());
    }
    if was_head
        && let Some(restored) = stack_head()
        && common_services::published_common_services()
            .is_some_and(|common| Arc::ptr_eq(&common, restored.common()))
    {
        restored.locomotor_store().sync_from_definitions();
    }
}

/// Publish one world for the duration of `f`, including when it unwinds.
pub fn with_world_services<R>(services: &Arc<WorldServices>, f: impl FnOnce() -> R) -> R {
    struct RestoreScope(BindingId);
    impl Drop for RestoreScope {
        fn drop(&mut self) {
            drop(SCOPED_ACTIVE.with(|stack| stack.borrow_mut().release(&self.0)));
        }
    }
    let _common =
        common_services::CommonServicesScope::from_services(Arc::clone(services.common()));
    let _restore = RestoreScope(stack_push(Arc::clone(services)));
    f()
}
pub fn new_world_services() -> Arc<WorldServices> {
    Arc::new(WorldServices::new_for_world())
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
}
