//! Per-instance system managers (C++ TheXxx on TheGameEngine).
//!
//! Dense Common system bags hang off [`crate::common::common_services::CommonServices`]
//! instead of process LazyLock/OnceCell slots so parallel game instances do not share
//! AI data, upgrade masks, file systems, or team factories.

use crate::common::ini::ini_ai_data::AIDataStore;
use crate::common::language::LanguageId;
use std::collections::HashMap;
use crate::common::ini::ini_damage_fx::FxBonePosQuery;
#[cfg(test)]
use crate::common::ini::ini_fx_list::DispatchedFxNugget;
use crate::common::ini::ini_fx_list::FxListObjRuntime;
use crate::common::ini::ini_game_data::GlobalData;
use crate::common::system::build_assistant::BuildAssistant;
use crate::common::system::cd_manager::CDManagerInterface;
use crate::common::system::debug::{DebugSystem, Profiler};
use crate::common::system::local_file_system::LocalFileSystem;
use crate::common::system::radar::{
    RadarDataSink, RadarEventFeedback, RadarMapSource, RadarObjectProvider, RadarSystem,
    RadarTerrainPaintSource, RadarWindowSource,
};
use crate::common::system::registry::Registry;
use crate::common::system::upgrade::center::UpgradeCenter;
use crate::common::system::subsystem_interface::SubsystemResult;
use crate::common::game_engine::{GameClientInterface, GameEngine};
use crate::common::global_data::GlobalData as RuntimeGlobalData;
use crate::common::recorder::Recorder;
use crate::common::version::Version;
use crate::common::audio::audio_cache::AudioFileCache;
use crate::common::audio::game_speech::Speech;
use crate::common::audio::game_audio::{
    AudioLocalityResolver, AudioViewResolver, SoundPlaybackHook,
};
use crate::common::audio::gameplay_audio_dispatch::GameplayAudioDispatch;
use crate::common::audio::audio_event_rts::AudioEventOwnerResolver;
use crate::common::audio::game_sounds::AudioShroudResolver;
use parking_lot::Mutex as ParkingMutex;
use ww3d_animation::AnimatedSoundMgr;
use crate::System::SaveGame::GameState;
use crate::common::thing::thing::ThingTerrainProviders;
use crate::common::thing::thing_factory::ThingBridgeSlots;
use parking_lot::RwLock as ParkingRwLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, RwLock};


/// GameEngine client overlay / init callbacks.
///
/// Stored as `Arc` so callers clone the handle and drop the lock before
/// invoking the callback, preventing re-entrancy deadlocks.
#[derive(Default)]
pub struct ClientCallbacks {
    pub command_list_init: Option<Arc<dyn Fn() + Send + Sync>>,
    pub show_blank_window: Option<Arc<dyn Fn() + Send + Sync>>,
    pub hide_blank_window: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// Radar bridge hooks (formerly separate process `OnceLock`s / mutexes).
///
/// Callers clone the `Arc` and drop the lock before invoking any trait method.
#[derive(Default)]
pub struct RadarHooks {
    pub feedback: Option<Arc<dyn RadarEventFeedback>>,
    pub object_provider: Option<Arc<dyn RadarObjectProvider>>,
    pub data_sink: Option<Arc<dyn RadarDataSink>>,
    pub map_source: Option<Arc<dyn RadarMapSource>>,
    pub window_source: Option<Arc<dyn RadarWindowSource>>,
    pub paint_source: Option<Arc<dyn RadarTerrainPaintSource>>,
}

/// Audio resolver and dispatch hooks.
///
/// Callers clone the `Arc` and drop the lock before invoking any trait method.
#[derive(Default)]
pub struct AudioHooks {
    pub sound_playback_hook: Option<Arc<dyn SoundPlaybackHook>>,
    pub locality_resolver: Option<Arc<dyn AudioLocalityResolver>>,
    pub view_resolver: Option<Arc<dyn AudioViewResolver>>,
    pub gameplay_dispatch: Option<Arc<dyn GameplayAudioDispatch>>,
    pub event_owner_resolver: Option<Arc<dyn AudioEventOwnerResolver>>,
    pub shroud_resolver: Option<Arc<dyn AudioShroudResolver>>,
}

/// One game-instance owned system-manager bag.
pub struct SystemStores {
    /// Engine-lifetime AIData (C++ TheAI data while no world is active).
    pub ai_data_lifetime: Arc<RwLock<AIDataStore>>,
    /// Installed world AIData override.
    pub ai_data_active: Mutex<Option<Arc<RwLock<AIDataStore>>>>,
    /// Engine-lifetime UpgradeCenter.
    pub upgrade_center_lifetime: Arc<RwLock<UpgradeCenter>>,
    /// Installed world UpgradeCenter override.
    pub upgrade_center_active: ParkingMutex<Option<Arc<RwLock<UpgradeCenter>>>>,
    /// C++ `TheBuildAssistant`.
    pub build_assistant: Arc<ParkingMutex<BuildAssistant>>,
    pub build_assistant_ready: AtomicBool,
    /// C++ `TheLocalFileSystem`.
    pub local_file_system: Arc<ParkingMutex<LocalFileSystem>>,
    /// C++ `TheCDManager`.
    pub cd_manager: ParkingMutex<Option<Arc<Mutex<Box<dyn CDManagerInterface + Send>>>>>,
    /// ZH registry (JSON-backed config).
    pub zh_registry: ParkingMutex<Registry>,
    /// C++ debug system + profiler.
    pub debug_system: ParkingMutex<Option<Arc<Mutex<DebugSystem>>>>,
    pub profiler: ParkingMutex<Option<Arc<Profiler>>>,
    /// FXList::doFXObj live runner.
    pub fx_list_obj_runtime: RwLock<Option<Arc<dyn FxListObjRuntime>>>,
    /// Standalone FX fixture trace.
    #[cfg(test)]
    pub dispatched_fx_nuggets: Mutex<Vec<DispatchedFxNugget>>,
    /// Drawable bone-position query for FX.
    pub fx_bone_pos_runtime: Mutex<Option<FxBonePosQuery>>,
    /// C++ `TheWritableGlobalData` / `TheGlobalData`.
    pub global_data: Mutex<Option<Arc<ParkingRwLock<GlobalData>>>>,
    /// C++ `TheGameState`.
    pub game_state: Arc<ParkingMutex<GameState>>,
    /// C++ `TheRadar`.
    pub radar_system: Mutex<Option<Arc<RwLock<RadarSystem>>>>,
    /// Language runtime (was process LANGUAGE_RUNTIME).
    pub language_current: Mutex<LanguageId>,
    pub language_strings: Mutex<HashMap<String, String>>,
    /// Radar bridge hooks (was process OnceLocks).
    pub radar_hooks: ParkingMutex<RadarHooks>,
    /// Instance-owned fast flag mirroring `radar_hooks.lock().data_sink.is_some()` so per-object
    /// radar updates avoid locking `radar_hooks` when no sink is installed.
    pub has_radar_data_sink: std::sync::atomic::AtomicBool,
    /// GameLOD client rebuild / adjust hooks (was process OnceLocks).
    pub rebuild_shadows: Mutex<Option<fn()>>,
    pub rebuild_shoreline: Mutex<Option<fn()>>,
    pub rebuild_tank_tracks: Mutex<Option<fn()>>,
    pub adjust_client_lod: Mutex<Option<fn(i32)>>,
    pub game_lod_ini_loaded: Mutex<bool>,
    /// GameEngine client factory / blank-window / instance slots.
    pub game_client_factory: Arc<
        ParkingMutex<
            Option<
                Arc<
                    dyn Fn() -> SubsystemResult<Box<dyn GameClientInterface>>
                        + Send
                        + Sync
                        + 'static,
                >,
            >,
        >,
    >,
    pub client_callbacks: ParkingMutex<ClientCallbacks>,
    pub game_engine_instance: Arc<ParkingMutex<Option<Arc<ParkingMutex<GameEngine>>>>>,
    /// Legacy `common::global_data` registry (distinct from INI GlobalData).
    pub runtime_global_data: Arc<ParkingRwLock<RuntimeGlobalData>>,
    pub global_data_test_lock: Arc<ParkingMutex<()>>,
    pub recorder: ParkingMutex<Option<Arc<Mutex<Recorder>>>>,
    pub version: ParkingMutex<Option<Arc<ParkingRwLock<Version>>>>,
    /// C++ TheAudio — owned per CommonServices instance.
    pub the_audio: Mutex<Option<Arc<dyn std::any::Any + Send + Sync>>>,
    /// C++ `MilesAudioManager` audio file cache, owned by this service bag.
    pub live_audio_file_cache: Arc<dyn std::any::Any + Send + Sync>,
    /// WW3D animated-sound definition bag (per CommonServices).
    pub animated_sound_mgr: Arc<AnimatedSoundMgr>,
    pub audio_hooks: ParkingMutex<AudioHooks>,
    /// GameLogic's default audio resolvers are installed once per receiving service bag.
    pub game_logic_audio_resolvers_installed: std::sync::OnceLock<()>,
    pub play_failure_reports: ParkingMutex<std::collections::HashMap<String, String>>,
    /// Rodio default output stream slot (non-wasm). Stored as opaque mutex payload
    /// so system_stores does not depend on rodio types at the type level.
    pub rodio_stream_slot: ParkingMutex<Option<Box<dyn std::any::Any + Send>>>,
    pub speech_registry: Arc<dyn std::any::Any + Send + Sync>,
    pub effects_next_handle: std::sync::atomic::AtomicU32,
    /// Type-erased published terrain visual of the live GameClient (C++
    /// `TheTerrainVisual`); GameClient downcasts.
    pub terrain_visual_any: Mutex<Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>>,
    /// SaveGame post-load partition / world-dict hooks.
    /// C++ ThePlayerList academy peer counters (advice #31/#32).
    pub academy_local_player_mines: AtomicU32,
    pub academy_neutral_vehicles_sniped: AtomicU32,
    /// Thing terrain provider bridges (GameLogic registration).
    pub thing_terrain: Arc<ThingTerrainProviders>,
    /// ThingFactory object/drawable create bridges + ObjectCreateOverride leftovers.
    pub thing_bridge: Arc<ThingBridgeSlots>,
}

impl SystemStores {
    pub fn new() -> Self {
        // CommonServices seeds this catalog with its own name-key namespace.
        let upgrade = UpgradeCenter::new();
        Self {
            ai_data_lifetime: Arc::new(RwLock::new(AIDataStore::default())),
            ai_data_active: Mutex::new(None),
            upgrade_center_lifetime: Arc::new(RwLock::new(upgrade)),
            upgrade_center_active: ParkingMutex::new(None),
            build_assistant: Arc::new(ParkingMutex::new(BuildAssistant::new())),
            build_assistant_ready: AtomicBool::new(false),
            local_file_system: Arc::new(ParkingMutex::new(LocalFileSystem::new())),
            cd_manager: ParkingMutex::new(None),
            zh_registry: ParkingMutex::new(Registry::new()),
            debug_system: ParkingMutex::new(None),
            profiler: ParkingMutex::new(None),
            fx_list_obj_runtime: RwLock::new(None),
            #[cfg(test)]
            dispatched_fx_nuggets: Mutex::new(Vec::new()),
            fx_bone_pos_runtime: Mutex::new(None),
            global_data: Mutex::new(None),
            game_state: {
                // Avoid get_global_data during CommonServices construction.
                let state = GameState::new(std::path::PathBuf::from("UserData/Save"));
                Arc::new(ParkingMutex::new(state))
            },
            radar_system: Mutex::new(None),
            language_current: Mutex::new(LanguageId::Us),
            language_strings: Mutex::new(HashMap::new()),
            radar_hooks: ParkingMutex::new(RadarHooks::default()),
            has_radar_data_sink: std::sync::atomic::AtomicBool::new(false),
            rebuild_shadows: Mutex::new(None),
            rebuild_shoreline: Mutex::new(None),
            rebuild_tank_tracks: Mutex::new(None),
            adjust_client_lod: Mutex::new(None),
            game_lod_ini_loaded: Mutex::new(false),
            game_client_factory: Arc::new(ParkingMutex::new(None)),
            client_callbacks: ParkingMutex::new(ClientCallbacks::default()),
            game_engine_instance: Arc::new(ParkingMutex::new(None)),
            runtime_global_data: Arc::new(ParkingRwLock::new(RuntimeGlobalData::default())),
            global_data_test_lock: Arc::new(ParkingMutex::new(())),
            recorder: ParkingMutex::new(None),
            version: ParkingMutex::new(None),
            the_audio: Mutex::new(None),
            live_audio_file_cache: Arc::new(AudioFileCache::new(16 * 1024 * 1024)),
            animated_sound_mgr: Arc::new(AnimatedSoundMgr::new()),
            audio_hooks: ParkingMutex::new(AudioHooks::default()),
            game_logic_audio_resolvers_installed: std::sync::OnceLock::new(),
            play_failure_reports: ParkingMutex::new(std::collections::HashMap::new()),
            rodio_stream_slot: ParkingMutex::new(None),
            speech_registry: Arc::new(ParkingRwLock::new(std::collections::HashMap::<String, Speech>::new())),
            effects_next_handle: std::sync::atomic::AtomicU32::new(10000),
            terrain_visual_any: Mutex::new(None),
            academy_local_player_mines: AtomicU32::new(0),
            academy_neutral_vehicles_sniped: AtomicU32::new(0),
            thing_terrain: Arc::new(ThingTerrainProviders::default()),
            thing_bridge: Arc::new(ThingBridgeSlots::default()),
        }
    }


}

impl Default for SystemStores {
    fn default() -> Self {
        Self::new()
    }
}
