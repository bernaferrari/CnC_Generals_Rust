use crate::assets::archive::ArchiveImage;
use crate::config::GlobalData;
use crate::game_results_queue;
use crate::input_system::InputSystem;
use anyhow::{Result, anyhow};
use game_engine::common::message_stream::{
    GameMessageType as MessageStreamGameMessageType, get_message_stream,
};
use game_engine::common::system::{
    big_file_system::BigArchiveBackend, file_system::FileSystem,
    local_file_system::LocalFileSystem,
    subsystem_interface::SubsystemInterface as CommonSubsystemInterface,
};
#[cfg(not(target_arch = "wasm32"))]
use game_engine::common::system::subsystem_interface::SubsystemState as CommonSubsystemState;
#[cfg(test)]
use game_engine::get_game_state;
use log::{debug, error, info, warn};
use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant as StartupInstant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant as StartupInstant;
use ww3d_engine::FrameTiming;

/// Subsystem interface trait - matches C++ SubsystemInterface
#[cfg(feature = "game_client")]
pub(crate) struct ReceivingClientUpdateCursor {
    order: Vec<usize>,
    next: usize,
    messages: Vec<game_engine::common::message_stream::GameMessage>,
    stream: Option<game_engine::common::message_stream::PropagationCursor>,
}
#[cfg(feature = "game_client")]
impl ReceivingClientUpdateCursor {
    pub(crate) fn after_world_reset(mut self) -> Self {
        self.stream = self.stream.map(|cursor| cursor.after_world_reset());
        self.messages.clear();
        self
    }
}
#[cfg(feature = "game_client")]
pub(crate) enum ReceivingClientUpdateProgress {
    HostBoundary(ReceivingClientUpdateCursor),
    Complete(Vec<game_engine::common::message_stream::GameMessage>),
}

pub trait SubsystemInterface: Send + Sync + Any {
    /// Initialize the subsystem
    fn init(&mut self) -> Result<()>;

    /// Reset the subsystem (for new games/maps)
    fn reset(&mut self) -> Result<()>;

    /// Update the subsystem (called each frame)
    fn update(&mut self, dt: f32) -> Result<()>;

    /// Update hook that includes the full frame timing (defaults to `update`)
    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.update(timing.delta_seconds())
    }

    /// Shutdown the subsystem
    fn shutdown(&mut self) -> Result<()>;

    /// Optional save/load CRC hook for systems that mirror C++ XferCRC initialization.
    fn calculate_ini_crc(&self) -> Option<u32> {
        None
    }

    /// Get subsystem name for debugging
    fn name(&self) -> &'static str;

    /// Post-process loading (called after all subsystems are loaded)
    fn post_process_load(&mut self) -> Result<()> {
        Ok(())
    }
}

/// Initialize shell/menu-facing INI scheme managers at the UI handoff point.
///
/// This matches the C++ flow more closely than doing it during `GlobalData`
/// loading: the shell scheme files are read when the shell/UI layer comes up,
/// not while the core data subsystem is still being initialized.
pub fn initialize_shell_ui_schemes() {
    game_engine::common::ini::ini_control_bar_scheme::initialize_control_bar_scheme_manager();
}

/// One save folder for host list/save/load **and** Popup / Common TheGameState.
///
/// C++ writes `UserData/Save` (GlobalData path + `Save`). Host `SaveFileManager`
/// and Popup must share this directory so `list_saves` sees both writers.
pub fn resolve_save_directory() -> PathBuf {
    let user_data = game_engine::common::ini::ini_game_data::get_global_data()
        .map(|global| global.read().get_path_user_data().trim().to_string());

    resolve_save_directory_from(user_data.as_deref())
}

fn resolve_save_directory_from(user_data: Option<&str>) -> PathBuf {
    let base = match user_data.map(str::trim) {
        Some(path) if !path.is_empty() => path.to_string(),
        _ => "UserData".to_string(),
    };

    PathBuf::from(base).join("Save")
}

macro_rules! impl_bootstrap_subsystem {
    ($name:ident, $display_name:literal, $init:block) => {
        pub struct $name;

        impl $name {
            pub fn new() -> Self {
                Self
            }
        }

        impl SubsystemInterface for $name {
            fn name(&self) -> &'static str {
                $display_name
            }

            fn init(&mut self) -> Result<()> {
                let result: Result<()> = (|| -> Result<()> { $init })();
                if let Err(err) = result {
                    warn!(
                        "Optional bootstrap subsystem {} initialization warning: {}",
                        $display_name, err
                    );
                }
                Ok(())
            }

            fn reset(&mut self) -> Result<()> {
                Ok(())
            }

            fn update(&mut self, _dt: f32) -> Result<()> {
                Ok(())
            }

            fn shutdown(&mut self) -> Result<()> {
                Ok(())
            }
        }
    };
}

/// File System subsystem - manages BIG files and local files
pub struct FileSystemSubsystem {
    startup_archives: Vec<ArchiveImage>,
    archive_system: Option<crate::assets::archive::ArchiveFileSystem>,
    local_file_system: Option<crate::assets::LocalFileSystem>,
    initialized: bool,
}

impl Default for FileSystemSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl FileSystemSubsystem {
    pub fn new() -> Self {
        Self {
            startup_archives: Vec::new(),
            archive_system: None,
            local_file_system: None,
            initialized: false,
        }
    }

    pub fn get_archive_system(&self) -> Option<&crate::assets::archive::ArchiveFileSystem> {
        self.archive_system.as_ref()
    }

    /// Mount the loose and BIG backends on the receiving application's filesystem.
    pub(crate) fn mount_common_files(
        file_system: &mut FileSystem,
        application: &game_engine::common::common_services::ApplicationChannels,
    ) -> Result<()> {
        Self::mount_common_files_with_images(file_system, application, &[])
    }

    fn mount_common_files_with_images(
        file_system: &mut FileSystem,
        application: &game_engine::common::common_services::ApplicationChannels,
        startup_archives: &[ArchiveImage],
    ) -> Result<()> {
        Self::mount_common_files_with_images_inner(
            file_system,
            application,
            startup_archives,
            true,
        )
    }

    fn mount_common_files_with_images_inner(
        file_system: &mut FileSystem,
        application: &game_engine::common::common_services::ApplicationChannels,
        startup_archives: &[ArchiveImage],
        log_inizh_probe: bool,
    ) -> Result<()> {
        // Initialize the shared Common file system used by INI/map/texture loaders.
        let mut search_paths = vec![
            PathBuf::from("."),
            PathBuf::from("Data"),
            PathBuf::from("Art"),
            PathBuf::from("Code/Main/assets"),
            PathBuf::from("GeneralsRust/Code/Main/assets"),
            PathBuf::from("windows_game"),
            PathBuf::from("windows_game/Command & Conquer Generals Zero Hour"),
            PathBuf::from("windows_game/Command & Conquer Generals Zero Hour/Data"),
            PathBuf::from("windows_game/Command & Conquer Generals"),
            PathBuf::from("windows_game/Command & Conquer Generals/Data"),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets"),
        ];

        if let Ok(cwd) = std::env::current_dir() {
            search_paths.push(cwd.clone());
            search_paths.push(cwd.join("Data"));
            search_paths.push(cwd.join("Art"));
            search_paths.push(cwd.join("Code/Main/assets"));
            search_paths.push(cwd.join("GeneralsRust/Code/Main/assets"));
            search_paths.push(cwd.join("windows_game"));
            search_paths.push(cwd.join("windows_game/Command & Conquer Generals Zero Hour"));
            search_paths.push(cwd.join("windows_game/Command & Conquer Generals Zero Hour/Data"));
            search_paths.push(cwd.join("windows_game/Command & Conquer Generals"));
            search_paths.push(cwd.join("windows_game/Command & Conquer Generals/Data"));
        }

        // GameClient terrain, skybox, UI mapped images, and Roads.ini texture
        // loaders open via the shared Common FileSystem's BigArchiveBackend.
        // Match C++ Win32BIGFileSystem::init() (Win32BIGFileSystem.cpp:37-49):
        // mount Zero Hour archives FIRST and original Generals archives SECOND
        // (with overwrite=false), so Zero Hour textures such as
        // `SCLogosUserInterface512_001.tga` are never shadowed by Base Generals'
        // `Textures.big` while base-only assets (ground tiles, shared W3Ds) still
        // fall through cleanly.
        // Loose files stay on the Zero Hour roots: Win32LocalFileSystem opens
        // relative to the ZH install, so base Generals loose data (e.g. its
        // older Data\\Scripts\\SkirmishScripts.scb) must not shadow ZH's.
        let mut deduped = Vec::new();
        let mut seen = HashSet::new();
        for path in search_paths {
            let key = path
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase();
            if seen.insert(key) {
                deduped.push(path);
            }
        }
        let mut big_paths = Vec::new();
        let mut seen_big = HashSet::new();
        let mut push_big = |path: PathBuf| {
            let key = path
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase();
            if seen_big.insert(key) {
                big_paths.push(path);
            }
        };
        for env_key in ["GENERALS_ASSETS_DIR", "GENERALS_INSTALL_PATH"] {
            if let Ok(value) = std::env::var(env_key) {
                if !value.is_empty() {
                    let root = PathBuf::from(value);
                    push_big(root.clone());
                    push_big(root.join("Data"));
                }
            }
        }
        for path in game_engine::common::system::install_layout::zh_install_roots() {
            push_big(path);
        }
        for path in game_engine::common::system::install_layout::extracted_asset_roots() {
            push_big(path);
        }
        for path in &deduped {
            push_big(path.clone());
        }
        for path in crate::assets::archive::base_generals_mount_dirs() {
            push_big(path);
        }

        let local_backend = file_system.ensure_backend(LocalFileSystem::new);
        local_backend.bind_archives(application);
        for path in &deduped {
            local_backend.add_search_path(path);
        }
        let big_backend = file_system.ensure_backend(BigArchiveBackend::new);
        for path in &big_paths {
            big_backend.add_search_path(path);
        }

        file_system.clear_cache();
        CommonSubsystemInterface::init(file_system)
            .map_err(|error| anyhow!("Initializing Common FileSystem: {error}"))?;

        if !startup_archives.is_empty() {
            let big_backend = file_system.ensure_backend(BigArchiveBackend::new);
            for archive in startup_archives {
                big_backend
                    .mount_archive_bytes(&archive.name, Arc::clone(&archive.bytes))
                    .map_err(|error| {
                        anyhow!("Mounting {} in Common FileSystem: {error}", archive.name)
                    })?;
                info!("Common FileSystem: mounted {} from memory", archive.name);
            }
            file_system.clear_cache();
        }

        if log_inizh_probe {
            Self::log_inizh_detection(file_system, startup_archives);
        }
        Ok(())
    }

    fn log_inizh_detection(file_system: &FileSystem, startup_archives: &[ArchiveImage]) {
        if file_system.does_file_exist("INIZH.big") {
            info!("Common FileSystem: INIZH.big detected");
        } else if !startup_archives.iter().any(|archive| archive.name.eq_ignore_ascii_case("INIZH.big")) {
            warn!("Common FileSystem: INIZH.big not detected in configured search paths");
        }
    }

    /// Produce the Common filesystem mount in an owned value. The scan/open/index
    /// work is filesystem IO only; admission into the receiving application's
    /// shared filesystem remains a single ordered swap at FileSystem's normal
    /// sequence position.
    #[cfg(not(target_arch = "wasm32"))]
    fn produce_common_filesystem_plan(
        application: Arc<game_engine::common::common_services::ApplicationChannels>,
        startup_archives: Vec<ArchiveImage>,
    ) -> Result<FileSystem> {
        let mut prepared = FileSystem::new();
        Self::mount_common_files_with_images_inner(
            &mut prepared,
            &application,
            &startup_archives,
            false,
        )?;
        Ok(prepared)
    }

    /// Admit a completed mount plan at FileSystem's ordered position. Production
    /// boots start with an empty shared filesystem, so swapping in the prepared
    /// value is exactly the same end state as mounting in place. A pre-populated
    /// filesystem (tests or embedders) keeps the legacy in-place behavior.
    #[cfg(not(target_arch = "wasm32"))]
    fn admit_common_filesystem_plan(&self, prepared: FileSystem) -> Result<()> {
        let services = game_engine::common::common_services::common_services();
        let mut file_system = services.application.file_system
            .lock()
            .map_err(|_| anyhow!("Failed to lock Common FileSystem"))?;
        if file_system.backend_count() == 0
            && CommonSubsystemInterface::state(&*file_system) == CommonSubsystemState::Uninitialized
        {
            *file_system = prepared;
            Self::log_inizh_detection(&*file_system, &self.startup_archives);
        } else {
            Self::mount_common_files_with_images(
                &mut file_system,
                &services.application,
                &self.startup_archives,
            )?;
        }
        Ok(())
    }

    fn mount_shared_common_files(&self) -> Result<()> {
        let services = game_engine::common::common_services::common_services();
        let mut file_system = services.application.file_system
            .lock()
            .map_err(|_| anyhow!("Failed to lock Common FileSystem"))?;
        Self::mount_common_files_with_images(
            &mut file_system,
            &services.application,
            &self.startup_archives,
        )
    }

    fn complete_initialization_after_common_mount(&mut self) -> Result<()> {
        // Create local file system first (matches C++ order)
        let local_fs = crate::assets::LocalFileSystem::new();
        self.local_file_system = Some(local_fs);

        // Create and initialize archive system
        let archive_sys = crate::assets::archive::ArchiveFileSystem::new();
        // Initialize asynchronously - in production this would be handled differently
        // For now, mark as initialized and handle async loading separately
        self.archive_system = Some(archive_sys);

        self.initialized = true;
        info!("FileSystem subsystem initialized");
        Ok(())
    }
}

impl SubsystemInterface for FileSystemSubsystem {
    fn name(&self) -> &'static str {
        "FileSystem"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing FileSystem subsystem");
        self.mount_shared_common_files()?;
        self.complete_initialization_after_common_mount()
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting FileSystem subsystem");
        // FileSystem typically doesn't need resetting
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        // FileSystem is typically passive, no updates needed
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down FileSystem subsystem");
        self.archive_system = None;
        self.local_file_system = None;
        self.initialized = false;
        Ok(())
    }
}

/// Global Data subsystem - manages game configuration and data
pub struct GlobalDataSubsystem {
    ini_crc: u32,
    user_data_root: Option<PathBuf>,
}

impl Default for GlobalDataSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalDataSubsystem {
    pub fn new() -> Self {
        Self {
            ini_crc: 0,
            user_data_root: None,
        }
    }
}

impl GlobalDataSubsystem {
    fn with_user_data_root(root: Option<&std::path::Path>) -> Self {
        Self {
            ini_crc: 0,
            user_data_root: root.map(std::path::Path::to_owned),
        }
    }
}

impl SubsystemInterface for GlobalDataSubsystem {
    fn name(&self) -> &'static str {
        "GlobalData"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing GlobalData subsystem");

        // Load game configuration data
        let mut global_data = GlobalData::new();

        // Load default and override INI files (matches C++ pattern)
        global_data
            .load_ini("Data/INI/Default/GameData.ini")
            .map_err(|e| warn!("Default GameData.ini not found: {e}"))
            .ok();
        global_data
            .load_ini("Data/INI/GameData.ini")
            .map_err(|e| warn!("GameData.ini override not found: {e}"))
            .ok();

        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            // Load debug configuration in debug/internal builds
            global_data.load_ini("Data/INI/GameDataDebug.ini").ok(); // Allow failure
        }

        // C++ parity: GameEngine.cpp lines 314-530
        // XferCRC wraps INI loading, accumulating CRC over every line.
        self.ini_crc = self.calculate_ini_crc().unwrap_or_else(|| global_data.calculate_crc());
        global_data.ini_crc = self.ini_crc;
        if let Some(root) = self.user_data_root.as_deref() {
            global_data.admit_user_data_root(root);
            // Existing application compatibility namespace, before any Options IO.
            let authored = game_engine::common::ini::ini_game_data::ensure_global_data();
            authored
                .write()
                .set_path_user_data(root.to_string_lossy().into_owned());
        }
        global_data.sync_runtime_view();

        info!(
            "GlobalData subsystem initialized (INI CRC: {:08X})",
            self.ini_crc
        );
        Ok(())
    }

    fn calculate_ini_crc(&self) -> Option<u32> {
        use game_engine::common::ini::{INI, INILoadType};
        use game_engine::common::crc::WordCrc;

        let mut ini = INI::new();
        ini.set_line_crc(WordCrc::default());

        let ini_paths = [
            "Data/INI/Default/GameData.ini",
            "Data/INI/GameData.ini",
            #[cfg(any(debug_assertions, feature = "internal"))]
            "Data/INI/GameDataDebug.ini",
        ];

        for path in &ini_paths {
            if std::path::Path::new(path).exists() {
                match ini.with_file_source(
                    path,
                    INILoadType::Overwrite,
                    INI::consume_remaining_lines,
                ) {
                    Ok(()) => debug!("XferCRC INI loaded: {}", path),
                    Err(err) => debug!("XferCRC INI skipped '{}': {}", path, err),
                }
            }
        }

        ini.take_line_crc().map(|crc| crc.digest())
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting GlobalData subsystem");
        // Global data typically doesn't need resetting
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        // Global data is passive
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down GlobalData subsystem");
        Ok(())
    }
}

impl_bootstrap_subsystem!(TerrainTypesSubsystem, "TerrainTypes", {
    // The active parsed terrain catalog is owned by the receiving session.
    // TerrainTypeCollection is only a value compatibility type.
    Ok(())
});

impl_bootstrap_subsystem!(TerrainRoadsSubsystem, "TerrainRoads", {
    // Each session receives its own parsed Road and Bridge definitions.
    Ok(())
});

impl_bootstrap_subsystem!(GlobalLanguageSubsystem, "GlobalLanguage", {
    game_engine::common::ini::init_global_language();
    Ok(())
});

impl_bootstrap_subsystem!(ScienceStoreSubsystem, "ScienceStore", {
    drop(game_engine::common::ini::get_science_store());
    Ok(())
});

impl_bootstrap_subsystem!(RankInfoStoreSubsystem, "RankInfoStore", {
    game_engine::common::ini::init_rank_info_store();
    Ok(())
});

impl_bootstrap_subsystem!(PlayerTemplateSubsystem, "PlayerTemplateStore", {
    game_engine::common::ini::ensure_player_templates_loaded();
    Ok(())
});

impl_bootstrap_subsystem!(FXListSubsystem, "FXListStore", {
    drop(game_engine::common::ini::get_fx_list_store());
    Ok(())
});

impl_bootstrap_subsystem!(LocomotorSubsystem, "LocomotorStore", {
    // C++ TheLocomotorStore is per engine: each world's CommonServices owns
    // its catalog and the startup Locomotor.ini load admits it to GameLogic.
    Ok(())
});

impl_bootstrap_subsystem!(ObjectCreationListSubsystem, "ObjectCreationListStore", {
    // Real OCL init needs an active WorldServices (engine_stores TLS). That
    // exists only after GameLogic/world admission; shell bootstrap calls
    // init_object_creation_list_store + archive INI load there. Early subsystem
    // registration stays a no-op so boot does not panic on empty ambient stack.
    Ok(())
});

impl_bootstrap_subsystem!(BuildAssistantSubsystem, "BuildAssistant", {
    // Needs CommonServices TLS (install_common_services). GameLogic::init
    // installs the backend after world/common services are published.
    Ok(())
});

/// One synchronous delivery borrows the receiving presentation's audio stream.
struct ReceivingAudioSelection<'a> {
    audio: &'a mut game_engine::common::random_value::RandomState,
}
impl game_engine::common::audio::audio_event_rts::AudioEventSelection
    for ReceivingAudioSelection<'_>
{
    fn index(&mut self, _logical: bool, count: usize) -> usize {
        if count <= 1 {
            return 0;
        }
        // Queued native presentation creates non-logical AudioEventRts values.
        // Actual logical sound producers select synchronously before this queue.
        let value = self.audio.next_u32();
        value as usize % count
    }
    fn real(&mut self, low: f32, high: f32) -> f32 {
        self.audio.next_real(low, high)
    }
}

/// Audio Manager subsystem - handles all audio
#[cfg(feature = "game_client")]
pub(crate) trait ReceivingClientPhaseDriver {
    fn menu_audio(&mut self) -> &mut dyn game_client::gui::menu_audio::MenuAudioEffects;
    fn propagate(
        &mut self,
        client: &mut game_client::core::GameClient,
        cursor: Option<game_engine::common::message_stream::PropagationCursor>,
    ) -> Result<game_engine::common::message_stream::PropagationProgress>;
    fn update_audio(
        &mut self,
        audio: &mut AudioManagerSubsystem,
        timing: Option<&FrameTiming>,
    ) -> Result<()>;
}

struct RecentWorldSound {
    name: String,
    position: glam::Vec3,
    time: std::time::Instant,
    gain: f32,
}

/// A short release keeps consecutive salvos from pumping the music or
/// dialogue buses. Only the gain of new, ordinary world samples changes.
#[derive(Default)]
struct BattleMix {
    mode: i32,
    last: Option<std::time::Instant>,
    last_callout: Option<std::time::Instant>,
    last_impact: Option<(std::time::Instant, f32)>,
    load: f32,
    listener: glam::Vec3,
    sliders: game_engine::common::audio::audio_event_rts::MilesVolumeSliders,
    recent: std::collections::VecDeque<RecentWorldSound>,
}

impl BattleMix {
    // AudioEventInfo.h ST_VOICE. Some mods instead use streaming speech or
    // only mark the response on the command that emitted it.
    const VOICE: u32 = 0x10;

    fn set_listener(&mut self, pos: game_engine::common::audio::Coord3D) {
        // Common stores C++ Z-up, but requests and repeat history are Y-up.
        self.listener = game_engine::common::system::geometry::cpp_zup_to_host_yup(pos).into();
    }

    fn cinematic_impact(
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> bool {
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioType, ST_WORLD};
        let level = event.volume.filter(|v| *v != -1.).unwrap_or(info.volume);
        !event.stop && !event.is_looping && info.control & AC_LOOP == 0
            && !event.unit_response && event.variation_memory_key.is_none()
            && info.sound_type == AudioType::SoundEffect
            && info.type_field & (ST_WORLD | Self::VOICE) == ST_WORLD
            && event.position.is_some_and(|p| p.is_finite())
            && level.is_finite() && level > 0.
            && ["ExplosionNeutron", "ExplosionMiniNuke", "ExplosionMOAB",
                "BuildingCollapse1", "BuildingCollapse2", "BuildingCollapse3"]
                .iter().any(|name| event.event_type.eq_ignore_ascii_case(name))
    }

    fn impact_cutoff_hz(
        &self,
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> Option<f32> {
        if self.mode == 0 || !Self::cinematic_impact(event, info) {
            return None;
        }
        let gain = self.audibility(event, info);
        // Preserve the sharp attack inside the authored near range. Farther
        // out, high frequencies recede and the recording's rumble carries.
        (gain > 0. && gain < 1.).then(|| 520. + 15_480. * gain * gain)
    }

    fn impact_gain(&self, now: std::time::Instant) -> f32 {
        let Some((start, strength)) = self.last_impact else { return 1. };
        let t = (now.saturating_duration_since(start).as_secs_f32() / 0.65).min(1.);
        1. - 0.35 * strength * (1. - t).powi(2)
    }

    // Match the backend's distance model for estimating crowding only.
    // The sink still applies positional attenuation exactly once.
    fn audibility(
        &self,
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> f32 {
        use game_engine::common::audio::audio_event_rts::{
            ST_WORLD, miles_positional_gain, miles_positional_ranges,
        };
        let Some(position) = event.position.filter(|_| info.type_field & ST_WORLD != 0) else {
            return 1.;
        };
        let (min, max) = miles_positional_ranges(
            Some(info), self.sliders.global_min_range, self.sliders.global_max_range,
        );
        if max <= 0. || !max.is_finite() || !position.is_finite() {
            return 1.;
        }
        miles_positional_gain(position.distance(self.listener), min, max)
    }

    // Co-located copies of a sample can stack almost coherently. Ease back
    // those repeats, leaving another part of the map free to sound distinct.
    fn repeat_gain(
        &mut self,
        now: std::time::Instant,
        event: &crate::game_logic::AudioEventRequest,
        gain: f32,
    ) -> f32 {
        const WINDOW: f32 = 0.14;
        const RADIUS: f32 = 64.;
        const LIMIT: usize = 32;
        let Some(position) = event.position.filter(|p| p.is_finite()) else {
            return 1.;
        };
        let age = |sound: &RecentWorldSound| now.saturating_duration_since(sound.time).as_secs_f32();
        while self.recent.front().is_some_and(|sound| age(sound) >= WINDOW) {
            self.recent.pop_front();
        }
        let mut overlap = 0.;
        for sound in &self.recent {
            if sound.name.eq_ignore_ascii_case(&event.event_type) {
                let near = (1. - position.distance_squared(sound.position) / RADIUS.powi(2)).max(0.);
                overlap += near * (1. - age(sound) / WINDOW) * sound.gain;
            }
        }
        let mut name = if self.recent.len() == LIMIT {
            self.recent.pop_front().unwrap().name
        } else {
            String::new()
        };
        name.clone_from(&event.event_type);
        self.recent.push_back(RecentWorldSound {
            name,
            position,
            time: now,
            gain,
        });
        (1. + overlap * 1.5).sqrt().recip().max(0.35)
    }

    fn callout(
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> bool {
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioPriority, AudioType};
        let level = event.volume.filter(|v| *v != -1.).unwrap_or(info.volume);
        !event.stop
            && !event.is_looping
            && info.control & AC_LOOP == 0
            && info.sound_type != AudioType::Music
            && level.is_finite()
            && level > 0.
            && (event.unit_response
                || event.variation_memory_key.is_some()
                || info.type_field & Self::VOICE != 0
                || info.sound_type == AudioType::Streaming
                || info.priority == AudioPriority::Critical)
    }

    fn callout_gain(&self, now: std::time::Instant) -> f32 {
        let Some(start) = self.last_callout else { return 1. };
        // Keep the first syllable clear, then smoothly release over 600 ms.
        // Only new one-shots change. No live channel or bus is faded.
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        let t = ((elapsed - 0.3) / 0.6).clamp(0., 1.);
        let depth = if self.mode == 2 { 0.55 } else { 0.32 };
        1. - depth * (1. - t * t * (3. - 2. * t))
    }

    fn volume(
        &mut self,
        now: std::time::Instant,
        event: &crate::game_logic::AudioEventRequest,
        info: &game_engine::common::audio::AudioEventInfo,
    ) -> Option<f32> {
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioPriority, AudioType, ST_WORLD};
        if self.mode == 0 || event.is_looping || info.control & AC_LOOP != 0
            || event.stop || event.unit_response
            || event.variation_memory_key.is_some()
            || info.sound_type != AudioType::SoundEffect
            || info.type_field & (ST_WORLD | Self::VOICE) != ST_WORLD
            || matches!(info.priority, AudioPriority::High | AudioPriority::Critical)
        {
            return event.volume;
        }
        let level = event.volume.filter(|v| *v != -1.).unwrap_or(info.volume);
        if level <= 0. || !level.is_finite() {
            return event.volume;
        }
        let audible = self.audibility(event, info);
        if audible <= 0. {
            return event.volume;
        }
        let contribution = level.min(1.) * audible;
        let repeats = self.repeat_gain(now, event, contribution);
        let elapsed = self.last.replace(now)
            .map_or(1., |last| now.saturating_duration_since(last).as_secs_f32());
        self.load = if elapsed >= 1. { 0. } else { self.load * (-elapsed / 0.16).exp() };
        // Let quieter, low-priority ambience yield before normal gameplay
        // cues when many effects arrive together.
        let pressure = self.load * match info.priority {
            AudioPriority::Lowest => 2.,
            AudioPriority::Low => 1.5,
            _ => 1.,
        };
        self.load = (self.load + contribution).min(12.);
        let reduced = if self.mode == 2 {
            // Compress peaks gently above the knee, preserving quiet ambience.
            (level.min(0.3) + (level - 0.3).max(0.) * 0.25) / (1. + pressure * 0.55).sqrt()
        } else {
            level / (1. + pressure * 0.27).sqrt()
        };
        // A collapse should leave room for its own attack. Overlapping
        // dialogue takes precedence without stacking two reductions.
        let impact = if Self::cinematic_impact(event, info) { 1. } else { self.impact_gain(now) };
        let reduced = reduced * repeats * self.callout_gain(now).min(impact);
        (reduced < level).then_some(reduced).or(event.volume)
    }
}

#[cfg(test)]
#[test]
fn battle_mix_cinematic_impact_keeps_near_attacks_and_distant_bass() {
    use game_engine::common::audio::audio_event_rts::{AudioPriority, AudioType, Coord3D, ST_WORLD};
    let info = game_engine::common::audio::AudioEventInfo {
        sound_type: AudioType::SoundEffect,
        priority: AudioPriority::Normal,
        type_field: ST_WORLD,
        min_distance: 100.,
        max_distance: 1000.,
        volume: 1.,
        ..Default::default()
    };
    let mut mix = BattleMix::default();
    mix.set_listener(Coord3D::new(250., 1800., 35.));
    let sound = |name: &str, offset: f32| crate::game_logic::AudioEventRequest::new(name)
        .with_position(glam::Vec3::new(250. + offset, 35., 1800.));
    let far = sound("ExplosionNeutron", 800.);
    assert_eq!(mix.impact_cutoff_hz(&far, &info), None);
    mix.mode = 1;
    assert_eq!(mix.audibility(&far, &info), 0.125);
    assert_eq!(mix.impact_cutoff_hz(&sound("ExplosionNeutron", 0.), &info), None);
    assert_eq!(mix.impact_cutoff_hz(&sound("ExplosionNeutron", 1000.), &info), None);
    assert_eq!(mix.impact_cutoff_hz(&sound("Other", 800.), &info), None);
    let middle = mix.impact_cutoff_hz(&sound("BuildingCollapse1", 200.), &info).unwrap();
    let distant = mix.impact_cutoff_hz(&far, &info).unwrap();
    assert!(distant > 500. && distant < middle);
    let now = std::time::Instant::now();
    mix.last_impact = Some((now, 1.));
    assert_eq!(mix.volume(now, &far, &info), None);
    assert!(mix.volume(now, &sound("Other", 0.), &info).unwrap() < 0.7);
    assert_eq!(mix.impact_gain(now + std::time::Duration::from_secs(1)), 1.);
}

#[cfg(test)]
#[test]
fn battle_mix_recovers_between_bursts_and_protects_world_voices() {
    use game_engine::common::audio::audio_event_rts::{AudioPriority, AudioType, ST_WORLD};
    let mut mix = BattleMix { mode: 1, ..Default::default() };
    let mut info = game_engine::common::audio::AudioEventInfo::default();
    info.sound_type = AudioType::SoundEffect;
    info.priority = AudioPriority::Normal;
    info.type_field = ST_WORLD;
    info.volume = 0.9;
    let event = crate::game_logic::AudioEventRequest::new("Test");
    let now = std::time::Instant::now();
    assert_eq!(mix.volume(now, &event, &info), None);
    let overlap = mix.volume(now, &event, &info).unwrap();
    assert!(overlap > 0. && overlap < 0.9);
    info.priority = AudioPriority::Critical;
    assert_eq!(mix.volume(now, &event, &info), None);
    info.priority = AudioPriority::Normal;
    info.type_field |= 0x10;
    assert_eq!(mix.volume(now, &event, &info), None);
    info.type_field = ST_WORLD;
    let later = now + std::time::Duration::from_secs(2);
    assert_eq!(mix.volume(later, &event, &info), None);
    mix.mode = 2;
    assert!(mix.volume(later, &event, &info).unwrap() < overlap);
}

#[cfg(test)]
#[test]
fn battle_mix_prioritizes_callouts_and_releases_without_muting_the_world() {
    use game_engine::common::audio::audio_event_rts::{AC_LOOP, AudioPriority, AudioType, ST_WORLD};
    let mut info = game_engine::common::audio::AudioEventInfo::default();
    info.sound_type = AudioType::SoundEffect;
    info.priority = AudioPriority::Normal;
    info.type_field = ST_WORLD;
    info.volume = 0.8;
    let now = std::time::Instant::now();
    let mut event = crate::game_logic::AudioEventRequest::new("World");
    assert!(!BattleMix::callout(&event, &info));
    event.unit_response = true;
    assert!(BattleMix::callout(&event, &info));
    event.unit_response = false;
    info.type_field |= BattleMix::VOICE;
    assert!(BattleMix::callout(&event, &info));
    event.volume = Some(0.);
    assert!(!BattleMix::callout(&event, &info));
    event.volume = None;
    info.control |= AC_LOOP;
    assert!(!BattleMix::callout(&event, &info));
    info.type_field = ST_WORLD;
    info.control = 0;
    let mix = || BattleMix { mode: 1, last_callout: Some(now), ..Default::default() };
    let during = mix().volume(now, &event, &info).unwrap();
    let release = mix().volume(now + std::time::Duration::from_millis(600), &event, &info).unwrap();
    assert!(0. < during && during < release && release < info.volume);
    assert_eq!(mix().volume(now + std::time::Duration::from_secs(1), &event, &info), None);
    let mut original = BattleMix::default();
    assert_eq!(original.volume(now, &event, &info), None);
    info.priority = AudioPriority::Critical;
    assert!(BattleMix::callout(&event, &info));
    assert_eq!(mix().volume(now, &event, &info), None);
}

#[cfg(test)]
#[test]
fn battle_mix_weights_audible_nearby_repeats_without_double_falloff() {
    use game_engine::common::audio::audio_event_rts::{AudioPriority, AudioType, ST_WORLD};
    let info = game_engine::common::audio::AudioEventInfo {
        sound_type: AudioType::SoundEffect,
        priority: AudioPriority::Normal,
        type_field: ST_WORLD,
        min_distance: 100.,
        max_distance: 500.,
        volume: 1.,
        ..Default::default()
    };
    let now = std::time::Instant::now();
    let position = glam::Vec3::new(1000., 0., 0.);
    let sound = |name: &str, offset: f32| crate::game_logic::AudioEventRequest::new(name)
        .with_position(position + glam::Vec3::X * offset);
    let mix = || BattleMix { mode: 1, listener: position, ..Default::default() };
    let next = |first, name| {
        let mut mix = mix();
        assert_eq!(mix.volume(now, &sound("Impact", first), &info), None);
        mix.volume(now, &sound(name, 0.), &info).unwrap_or(1.)
    };
    assert_eq!(next(501., "Impact"), 1.);
    assert!(next(200., "Impact") > next(80., "Impact"));
    assert_eq!(next(80., "Impact"), next(0., "Debris"));
    assert!(next(0., "impact") < next(80., "Impact"));
    let mut mix = mix();
    for _ in 0..100 {
        mix.volume(now, &sound("Impact", 0.), &info);
    }
    assert_eq!(mix.recent.len(), 32);
    let later = now + std::time::Duration::from_secs(1);
    assert_eq!(mix.volume(later, &sound("Impact", 0.), &info), None);
    assert_eq!(mix.recent.len(), 1);
}

pub struct AudioManagerSubsystem {
    battle_mix: BattleMix,
    audio_manager: Option<crate::assets::audio::AudioManager>,
    _music_on: bool,
    _sounds_on: bool,
    _speech_on: bool,
    queued_events: Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
    /// Wave 528: object ids with active presentation FireSound loops (stop residual).
    /// Wave 23: leftover TheAudio handles so C++ `removeAudioEvent` can stop the sink.
    looping_object_audio: HashMap<u32, Vec<(String, u32)>>,
    sound_effects_table: Option<crate::assets::SoundEffectsTable>,
    /// Explicit app device capability, bound once; receipts remain per world.
    common_audio_device:
        Option<std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>>,
    audio_instance: game_engine::common::audio::AudioInstance,
    common_audio_handles: Vec<u32>,
    /// C++ template-owned `AudioEventRTS::m_playingAudioIndex` persistence
    /// (`CommandXlat.cpp:687-688`): `template\x1fslot` -> last played variation.
    voice_variation_indexes: HashMap<String, i32>,
}

impl Default for AudioManagerSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioManagerSubsystem {
    pub(crate) fn set_battle_mix(&mut self, mode: i32) {
        if mode != self.battle_mix.mode {
            self.battle_mix = BattleMix { mode, ..Default::default() };
        }
    }

    pub fn new() -> Self {
        Self {
            audio_manager: None,
            _music_on: true,
            _sounds_on: true,
            _speech_on: true,
            queued_events: Vec::new(),
            looping_object_audio: HashMap::new(),
            sound_effects_table: None,
            common_audio_device: None,
            audio_instance: game_engine::common::audio::AudioInstance::default(),
            voice_variation_indexes: HashMap::new(),
            battle_mix: BattleMix::default(),
            common_audio_handles: Vec::new(),
        }
    }

    pub(crate) fn bind_common_audio_device(
        &mut self,
        device: std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
    ) {
        assert!(
            self.common_audio_device.is_none(),
            "native audio device binds only once"
        );
        self.common_audio_device = Some(device);
    }
    /// Clone one event's immutable metadata from the receiving device. The
    /// mutex guard ends here, before any locality or shroud callback runs.
    pub(crate) fn receiving_audio_event_info(
        &self,
        event_name: &str,
    ) -> Option<game_engine::common::audio::AudioEventInfo> {
        let device = self.common_audio_device.as_ref()?;
        let audio = device.lock().ok()?;
        audio
            .find_audio_event_info(event_name)
            .map(|info| (*info).clone())
    }

    pub(crate) fn receiving_audio_parts(
        &mut self,
    ) -> Option<(
        &std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        &game_engine::common::audio::AudioInstance,
        &mut Vec<u32>,
        &mut Vec<crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest>,
    )> {
        self.common_audio_device.as_ref().map(|device| {
            (
                device,
                &self.audio_instance,
                &mut self.common_audio_handles,
                &mut self.queued_events,
            )
        })
    }
    pub(crate) fn audio_instance(&self) -> &game_engine::common::audio::AudioInstance {
        &self.audio_instance
    }
    pub(crate) fn receiving_audio_device(
        &self,
    ) -> Option<std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>> {
        self.common_audio_device.as_ref().map(std::sync::Arc::clone)
    }
    fn retire_common_audio_receipts(&mut self) {
        if let Some(device) = &self.common_audio_device {
            device
                .lock()
                .expect("native audio device poisoned")
                .retire_audio_handles(&self.common_audio_handles);
        }
        self.common_audio_handles.clear();
    }

    /// Install the real audio delivery queue into a test-owned manager.
    /// Device initialization is unnecessary for checking logic-to-audio delivery.
    #[cfg(test)]
    pub(crate) fn install_test_queue(manager: &mut SubsystemManager) {
        manager.add_subsystem(Self::new());
    }

    #[cfg(test)]
    pub(crate) fn take_test_queue(
        manager: &mut SubsystemManager,
    ) -> Vec<crate::game_logic::AudioEventRequest> {
        manager
            .get_mut::<Self>()
            .expect("installed audio subsystem")
            .drain_events()
    }

    pub(crate) fn queue_admitted_event(
        &mut self,
        event: crate::game_logic::audio_dispatch_impl::AdmittedAudioRequest,
    ) {
        self.queued_events.push(event);
    }

    #[cfg(test)]
    pub fn queue_event(&mut self, event: crate::game_logic::AudioEventRequest) {
        if let Some(event) =
            crate::game_logic::audio_dispatch_impl::admit_audio_request(event, None, &mut |_, _| {
                false
            })
        {
            self.queue_admitted_event(event);
        }
    }

    #[cfg(test)]
    fn drain_events(&mut self) -> Vec<crate::game_logic::AudioEventRequest> {
        self.queued_events
            .drain(..)
            .map(|event| event.into_request())
            .collect()
    }

    /// C++ removeAudioEvent(handle)/removePlayingAudio(name), bound to this
    /// receiver's actual device and original accepted receipts only.
    fn stop_leftover_looping_audio(&mut self, object_id: Option<u32>, event_name: &str) {
        self.stop_looping_audio(object_id, event_name, true);
    }

    /// `allow_name_fallback` preserves the generic by-name stop for legacy
    /// callers; exact-object loop stops disable it so an untracked object never
    /// cancels a same-name receipt belonging to another object.
    fn stop_looping_audio(
        &mut self,
        object_id: Option<u32>,
        event_name: &str,
        allow_name_fallback: bool,
    ) {
        let lookup = if event_name == "WeaponFireLoopStop" {
            "WeaponFireLoop"
        } else {
            event_name
        };
        let token = matches!(event_name, "WeaponFireLoopStop" | "AfterburnerStop");
        let mut handles = Vec::new();
        let fallback_by_name = if let Some(id) = object_id {
            if let Some(entries) = self.looping_object_audio.get_mut(&id) {
                entries.retain(|(name, handle)| {
                    if name == lookup {
                        if (1000..0xFFFF_FFF0).contains(handle) {
                            handles.push(*handle);
                        }
                        false
                    } else {
                        true
                    }
                });
                if entries.is_empty() {
                    self.looping_object_audio.remove(&id);
                }
                false
            } else {
                !token
            }
        } else {
            !token
        };
        if let Some(device) = self.common_audio_device.as_ref() {
            let mut device = device
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for handle in handles {
                if self.common_audio_handles.contains(&handle) {
                    device.remove_audio_event(handle);
                }
            }
            if allow_name_fallback && fallback_by_name {
                device.remove_owned_playing_audio(lookup, &self.common_audio_handles);
            }
        }
    }

    pub(crate) fn update_receiving_audio(
        &mut self,
        timing: Option<&FrameTiming>,
        random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        self.drain_and_dispatch_queued_audio(random);
        if let Some(manager) = &mut self.audio_manager {
            if let Some(timing) = timing {
                manager.update_with_time(timing.delta_seconds(), timing.total_seconds());
            } else {
                manager.update();
            }
        }
        Ok(())
    }

    fn track_looping_object_audio(&mut self, object_id: u32, event_name: String, handle: u32) {
        self.looping_object_audio
            .entry(object_id)
            .or_default()
            .push((event_name, handle));
    }

    /// Move gameplay and presentation events through the one live audio queue.
    ///
    /// Both the fixed-delta and frame-timing subsystem updates must execute
    /// this exact ordering.  The normal executable path uses
    /// `update_with_timing`, so leaving the drain only in `update` made real
    /// build/train/gather/combat/UI events accumulate without ever reaching
    /// the SoundEffectsTable/backend.
    fn drain_and_dispatch_queued_audio(
        &mut self,
        random: &mut game_engine::common::random_value::RandomState,
    ) {
        // World/player/shroud decisions were made on the receiving operation.
        // Delivery must not re-query another live world's runtime state.
        // Apply high-level toggles/events that don't require archive lookups yet.
        // Wave 528: presentation FireSound loop stop is stop-only (no replay).
        let admitted = std::mem::take(&mut self.queued_events);
        let now = std::time::Instant::now();
        // Reserve space before the first sound in the batch, even when the
        // announcement was enqueued last. Keep dispatch and RNG order intact.
        if self.battle_mix.mode != 0 && self._sounds_on && !admitted.is_empty()
            && let Some(device) = &self.common_audio_device
        {
            let manager = device.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let listener = manager.get_listener_position();
            self.battle_mix.set_listener(*listener);
            self.battle_mix.sliders = manager.miles_volume_sliders();
            let mut strongest = 0.0_f32;
            for event in &admitted {
                let Some(info) = manager.find_audio_event_info(&event.event_type) else { continue };
                if BattleMix::cinematic_impact(event, &info) {
                    strongest = strongest.max(self.battle_mix.audibility(event, &info));
                } else if BattleMix::callout(event, &info)
                    && self.battle_mix.audibility(event, &info) > 0.
                {
                    self.battle_mix.last_callout = Some(now);
                }
            }
            if strongest > 0. && 1. - 0.35 * strongest < self.battle_mix.impact_gain(now) {
                self.battle_mix.last_impact = Some((now, strongest));
            }
        }
        for admitted in admitted {
            let (event, locality, object) = admitted.into_parts();
            if event.stop {
                self.stop_looping_audio(
                    event.object_id.map(|id| id.0),
                    event.event_type.as_str(),
                    !event.object_loop_stop_only,
                );
                continue;
            }
            match event.event_type.as_str() {
                "MusicDisable" => {
                    self._music_on = false;
                    if let Some(audio_manager) = &mut self.audio_manager {
                        audio_manager.pause_audio(crate::assets::AudioAffect::Music);
                    }
                }
                "MusicEnable" => {
                    self._music_on = true;
                    if let Some(audio_manager) = &mut self.audio_manager {
                        audio_manager.resume_audio(crate::assets::AudioAffect::Music);
                    }
                }
                "WeaponFireLoopStop" | "AfterburnerStop" => {
                    if let Some(id) = event.object_id {
                        self.stop_leftover_looping_audio(Some(id.0), event.event_type.as_str());
                        self.looping_object_audio.remove(&id.0);
                        log::trace!("presentation loop stop residual object={}", id.0);
                    }
                }
                _ => {
                    if !self._sounds_on {
                        continue;
                    }
                    let position = event.position.map(|p| (p.x, p.y, p.z));
                    // Native Common admission owns category gain and falloff. The
                    // separate asset fallback below retains its own observation.
                    let volume_scale = event.volume.unwrap_or(1.0);
                    // C++ MilesAudioManager::playSample3D — keep pose + object_id
                    // on TheAudio so Common SpatialSink follows the unit.
                    // Leftover addAudioEvent already applied mute / not-for-local.
                    // C++ has no second backend — do not replay on rodio.
                    if self.common_audio_device.is_some() {
                        let variation_key = event.variation_memory_key.clone();
                        let variation_seed = variation_key.as_ref().map(|key| {
                            self.voice_variation_indexes.get(key).copied().unwrap_or(-1)
                        });
                        let outcome = self.common_audio_device.as_ref().map(|manager| {
                            let mut manager = manager
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            let (volume, cutoff) = if self.battle_mix.mode != 0
                                && let Some(info) = manager.find_audio_event_info(&event.event_type)
                            {
                                (self.battle_mix.volume(now, &event, &info),
                                 self.battle_mix.impact_cutoff_hz(&event, &info))
                            } else {
                                (event.volume, None)
                            };
                            crate::assets::audio::play_admitted_sound_at(
                                &mut manager,
                                &self.audio_instance,
                                event.event_type.as_str(),
                                position,
                                object.as_ref(),
                                event.player_index,
                                volume,
                                cutoff,
                                &locality,
                                event
                                    .script_audio_policy
                                    .as_ref()
                                    .expect("native semantic audio captured its receiving policy"),
                                &mut ReceivingAudioSelection { audio: random },
                                variation_seed,
                            )
                        });
                        if let Some((handle, written_index)) = outcome {
                            // C++ CommandXlat.cpp:687-688 writes the played
                            // variation index back onto the template-owned
                            // event so the next play avoids an immediate repeat.
                            if let Some(key) = variation_key {
                                self.voice_variation_indexes.insert(key, written_index);
                            }
                            if let Some(handle) = handle {
                                self.common_audio_handles.push(handle);
                                if event.is_looping {
                                    if let Some(id) = event.object_id {
                                        self.track_looping_object_audio(
                                            id.0,
                                            event.event_type.clone(),
                                            handle,
                                        );
                                    }
                                }
                            } else if event.is_looping {
                                if let Some(id) = event.object_id {
                                    self.track_looping_object_audio(
                                        id.0,
                                        event.event_type.clone(),
                                        0,
                                    );
                                }
                            }
                        }
                        continue;
                    }
                    if event.is_looping {
                        if let Some(id) = event.object_id {
                            self.track_looping_object_audio(id.0, event.event_type.clone(), 0);
                        }
                    }
                    let Some(table) = self.sound_effects_table.as_ref() else {
                        continue;
                    };

                    let Some(sound_path) =
                        table.resolve_sound_path(event.event_type.as_str(), random)
                    else {
                        continue;
                    };

                    if let Some(assets) = crate::assets::manager::get_asset_manager()
                        && let Ok(mut assets) = assets.lock()
                    {
                        let _ = assets.play_sound_effect_scaled_sync(&sound_path, volume_scale);
                    }
                }
            }
        }
    }

    /// C++ parity: after returning from iconic/minimized mode, pulse audio volume to wake backend.
    pub fn wake_after_iconic_return(&mut self) {
        let Some(audio_manager) = self.audio_manager.as_mut() else {
            return;
        };

        let current_master = audio_manager.get_master_volume();
        audio_manager.set_master_volume(current_master);
        debug!("Audio wake pulse applied after iconic/minimized return");
    }

    pub fn apply_startup_channel_flags(
        &mut self,
        audio_on: bool,
        music_on: bool,
        sounds_on: bool,
        sounds_3d_on: bool,
        speech_on: bool,
    ) {
        self._music_on = audio_on && music_on;
        self._sounds_on = audio_on && sounds_on;
        self._speech_on = audio_on && speech_on;

        let Some(audio_manager) = self.audio_manager.as_mut() else {
            return;
        };

        // C++ parity: apply per-affect startup channel toggles after init.
        audio_manager.set_on(self._music_on, crate::assets::AudioAffect::Music);
        audio_manager.set_on(audio_on && sounds_on, crate::assets::AudioAffect::Sound);
        audio_manager.set_on(
            audio_on && sounds_3d_on,
            crate::assets::AudioAffect::Sound3D,
        );
        audio_manager.set_on(self._speech_on, crate::assets::AudioAffect::Speech);
    }

    /// Admit a sound-effects table produced before AudioManager's ordered
    /// sequence position. Table production is pure IO/parse into an owned
    /// value; all subsystem mutation stays here on the initializing thread.
    fn init_with_sound_effects_table(
        &mut self,
        sound_effects_table: Option<crate::assets::SoundEffectsTable>,
    ) -> Result<()> {
        self.sound_effects_table = sound_effects_table;
        if let Some(table) = self.sound_effects_table.as_ref() {
            if table.is_empty() {
                self.sound_effects_table = None;
            }
        }

        // Runtime producers lend/queue this receiving audio owner explicitly.
        // Common's standalone custom dispatcher never targets a native app.
        match crate::assets::audio::AudioManager::new() {
            Ok(audio_manager) => {
                self.audio_manager = Some(audio_manager);
                info!("AudioManager subsystem initialized successfully");
                Ok(())
            }
            Err(e) => {
                warn!(
                    "Failed to initialize audio: {}. Game will continue without audio.",
                    e
                );
                // Don't fail initialization if audio fails - matches C++ behavior
                Ok(())
            }
        }
    }
}

impl SubsystemInterface for AudioManagerSubsystem {
    fn name(&self) -> &'static str {
        "AudioManager"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing AudioManager subsystem");
        let sound_effects_table = crate::assets::SoundEffectsTable::load_default();
        self.init_with_sound_effects_table(sound_effects_table)
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting AudioManager subsystem");
        // Stop host rodio leftovers; keep the audio system active.
        if let Some(audio_manager) = &mut self.audio_manager {
            audio_manager.stop_all_sounds();
        }
        self.queued_events.clear();
        self.battle_mix = BattleMix { mode: self.battle_mix.mode, ..Default::default() };
        self.looping_object_audio.clear();
        // Miles reset covers Main, menu, direct and Drawable output grouped
        // under this engine's instance on the application mixer.
        if let Some(device) = &self.common_audio_device {
            device
                .lock()
                .map_err(|_| anyhow!("receiving native audio device poisoned during reset"))?
                .retire_audio_instance(&self.audio_instance);
        }
        self.common_audio_handles.clear();
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        anyhow::bail!("AudioManager update requires the receiving session audio stream")
    }

    fn update_with_timing(&mut self, _timing: &FrameTiming) -> Result<()> {
        anyhow::bail!("AudioManager update requires the receiving session audio stream")
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down AudioManager subsystem");
        self.retire_common_audio_receipts();
        self.audio_manager = None;
        Ok(())
    }
}

impl Drop for AudioManagerSubsystem {
    fn drop(&mut self) {
        self.retire_common_audio_receipts();
    }
}

/// Radar subsystem - minimap and radar display (matches C++ TheRadar)
pub struct RadarSubsystem {
    initialized: bool,
}

impl RadarSubsystem {
    pub fn new() -> Self {
        Self { initialized: false }
    }
}

impl Default for RadarSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for RadarSubsystem {
    fn name(&self) -> &'static str {
        "Radar"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing Radar subsystem");
        self.initialized = true;
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        // Radar updates are handled by gamelogic radar notifier
        Ok(())
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.update(timing.delta_seconds())
    }

    fn shutdown(&mut self) -> Result<()> {
        self.initialized = false;
        Ok(())
    }
}

/// GameClient subsystem - client-side rendering and drawables (matches C++ TheGameClient)
pub struct GameClientSubsystem {
    initialized: bool,
    frame: u32,
}

impl GameClientSubsystem {
    pub fn new() -> Self {
        Self {
            initialized: false,
            frame: 0,
        }
    }

    fn update_frame_tick(&self) -> Result<()> {
        let stream = get_message_stream();
        let mut stream_guard = stream
            .write()
            .map_err(|e| anyhow!("Failed to lock MessageStream: {}", e))?;
        let frame_msg =
            stream_guard.append_message(MessageStreamGameMessageType::FrameTick(self.frame));
        frame_msg.append_timestamp_argument(self.frame);
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn update_receiving_client(
        &mut self,
        timing: Option<&FrameTiming>,
        client: &mut game_client::core::GameClient,
        menu_world: game_client::gui::campaign_launch_host_bridge::MenuWorldFacts,
        menu_audio: &mut dyn game_client::gui::menu_audio::MenuAudioEffects,
    ) -> Result<()> {
        self.frame = timing.map_or_else(
            || self.frame.wrapping_add(1),
            |timing| timing.frame_number as u32,
        );
        // The receiving GameClient frame was admitted by the driving logic world.
        client
            .create_frame_tick_message()
            .map_err(|error| anyhow!(error.to_string()))?;
        {
            use game_client::system::SubsystemInterface as _;
            client.with_window_event_effects_and_menu_audio(Some(menu_world), menu_audio, |effects| {
                effects.with_manager(|manager, effects| manager.update(effects))
            });
            if let Err(error) = game_client::gui::get_display_string_manager().update() {
                warn!("Display string manager update failed: {error}");
            }
        }
        client
            .with_receiving_shell_and_menu_audio(Some(menu_world), menu_audio, |shell, effects| {
                shell.update_receiving(effects)
            })
            .ok_or_else(|| anyhow!("native Shell update requires released receiving owner"))?
            .map_err(|error| anyhow!(error.to_string()))
    }

    fn update_internal(&mut self, advance_frame: bool) -> Result<()> {
        if advance_frame {
            self.frame = self.frame.wrapping_add(1);
        }

        self.update_frame_tick()?;
        // Presentation update requires update_receiving_client and its borrowed client.
        Ok(())
    }
}

impl Default for GameClientSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for GameClientSubsystem {
    fn name(&self) -> &'static str {
        "GameClient"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing GameClient subsystem");
        self.initialized = true;
        self.frame = 0;
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        self.frame = 0;
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        self.update_internal(true)
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.frame = timing.frame_number as u32;
        self.update_internal(false)
    }

    fn shutdown(&mut self) -> Result<()> {
        self.initialized = false;
        Ok(())
    }
}

/// Message Stream subsystem - game communication system
/// This wraps the actual game MessageStream singleton from Common
pub struct MessageStreamSubsystem {
    // Reference to the global message stream is obtained via get_message_stream()
    initialized: bool,
}

impl Default for MessageStreamSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl MessageStreamSubsystem {
    pub fn new() -> Self {
        Self { initialized: false }
    }

    /// Propagate messages through all translators
    /// This is the critical function that matches C++ MessageStream::propagateMessages()
    pub fn propagate_messages(&mut self) -> Result<()> {
        use game_engine::common::message_stream::get_message_stream;

        let stream = get_message_stream();
        let mut stream_guard = stream
            .write()
            .map_err(|e| anyhow!("Failed to lock MessageStream: {}", e))?;

        // Call propagate_messages which processes all messages through translators
        // and transfers them to TheCommandList (matching C++ behavior)
        let _completed = stream_guard
            .propagate_messages()
            .map_err(|e| anyhow!("Message propagation failed: {:?}", e))?;

        Ok(())
    }
}

/// Native update-order marker. The receiving GameClient owns its MessageStream;
/// this slot preserves C++ phase order without touching the process fallback.
#[derive(Default)]
pub(crate) struct NativeMessagePhase;

impl SubsystemInterface for NativeMessagePhase {
    fn name(&self) -> &'static str {
        "MessageStream"
    }
    fn init(&mut self) -> Result<()> {
        Ok(())
    }
    fn reset(&mut self) -> Result<()> {
        Ok(())
    }
    fn update(&mut self, _dt: f32) -> Result<()> {
        Ok(())
    }
    fn shutdown(&mut self) -> Result<()> {
        Ok(())
    }
}

impl SubsystemInterface for MessageStreamSubsystem {
    fn name(&self) -> &'static str {
        "MessageStream"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing MessageStream subsystem");
        use game_engine::common::message_stream::get_message_stream;

        let stream = get_message_stream();
        let mut stream_guard = stream
            .write()
            .map_err(|e| anyhow!("Failed to lock MessageStream: {}", e))?;

        // Initialize the underlying message stream
        // Note: game_engine's MessageStream has its own init() method via SubsystemInterface
        // but we can't call it directly due to trait mismatch. Just clear messages instead.
        stream_guard.clear_messages();

        self.initialized = true;
        info!("MessageStream subsystem initialized successfully");
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting MessageStream subsystem");
        use game_engine::common::message_stream::get_message_stream;

        let stream = get_message_stream();
        let mut stream_guard = stream
            .write()
            .map_err(|e| anyhow!("Failed to lock MessageStream: {}", e))?;

        // Reset the underlying message stream
        stream_guard.clear_messages();
        // Clear translators too if needed

        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        // This is the critical update - matches C++ TheMessageStream->propagateMessages()
        self.propagate_messages()
    }

    fn update_with_timing(&mut self, _timing: &FrameTiming) -> Result<()> {
        self.update(0.0)
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down MessageStream subsystem");
        use game_engine::common::message_stream::get_message_stream;

        let stream = get_message_stream();
        let mut stream_guard = stream
            .write()
            .map_err(|e| anyhow!("Failed to lock MessageStream: {}", e))?;
        stream_guard.clear_messages();

        self.initialized = false;
        Ok(())
    }
}

impl_bootstrap_subsystem!(MetaMapSubsystem, "MetaMap", {
    #[cfg(feature = "game_client")]
    let _ = game_client::message_stream::meta_event::get_command_map_entries();
    Ok(())
});

impl_bootstrap_subsystem!(ActionManagerSubsystem, "ActionManager", {
    // get_rts_action_manager requires WorldServices TLS. Constructed when the
    // match world is admitted; early subsystem registration stays a no-op.
    Ok(())
});

impl_bootstrap_subsystem!(GameStateMapSubsystem, "GameStateMap", { Ok(()) });

pub struct GameStateSubsystem;

impl Default for GameStateSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl GameStateSubsystem {
    pub fn new() -> Self {
        Self
    }
}

impl SubsystemInterface for GameStateSubsystem {
    fn name(&self) -> &'static str {
        "GameState"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing GameState subsystem");
        game_engine::init_game_state(resolve_save_directory());
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting GameState subsystem");
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down GameState subsystem");
        Ok(())
    }
}

pub struct GameResultsQueueSubsystem {
    queue: game_results_queue::GameResultsQueue,
}

impl Default for GameResultsQueueSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl GameResultsQueueSubsystem {
    pub fn new() -> Self {
        Self {
            queue: game_results_queue::GameResultsQueue::new(),
        }
    }
    pub fn queue(&self) -> &game_results_queue::GameResultsQueue {
        &self.queue
    }
    pub fn queue_mut(&mut self) -> &mut game_results_queue::GameResultsQueue {
        &mut self.queue
    }
}

impl SubsystemInterface for GameResultsQueueSubsystem {
    fn name(&self) -> &'static str {
        "GameResultsQueue"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing GameResultsQueue subsystem");
        self.queue.init();
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting GameResultsQueue subsystem");
        self.queue.reset();
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down GameResultsQueue subsystem");
        self.queue.shutdown();
        Ok(())
    }
}

/// Network subsystem - network communication (matches C++ TheNetwork)
pub struct NetworkSubsystem {
    initialized: bool,
    active_session: bool,
    frame_data_ready: bool,
}

impl NetworkSubsystem {
    pub fn new() -> Self {
        Self {
            initialized: false,
            active_session: false,
            frame_data_ready: true,
        }
    }

    /// C++ parity helper: mirrors whether `TheNetwork` exists for active gameplay sync.
    pub fn has_active_session(&self) -> bool {
        self.initialized && self.active_session
    }

    /// C++ parity helper: mirrors `TheNetwork->isFrameDataReady()`.
    pub fn is_frame_data_ready(&self) -> bool {
        self.frame_data_ready
    }

    /// Updates active-session and frame-ready state from the networking layer.
    pub fn set_session_state(&mut self, active_session: bool, frame_data_ready: bool) {
        self.active_session = active_session;
        self.frame_data_ready = if active_session {
            frame_data_ready
        } else {
            true
        };
    }

    pub fn set_active_session(&mut self, active_session: bool) {
        self.active_session = active_session;
        if !active_session {
            self.frame_data_ready = true;
        }
    }

    pub fn set_frame_data_ready(&mut self, frame_data_ready: bool) {
        self.frame_data_ready = frame_data_ready;
    }
}

impl Default for NetworkSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for NetworkSubsystem {
    fn name(&self) -> &'static str {
        "Network"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing Network subsystem");
        self.initialized = true;
        self.active_session = false;
        self.frame_data_ready = true;
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        self.active_session = false;
        self.frame_data_ready = true;
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        #[cfg(feature = "network")]
        {
            // Network update would be called here
        }
        if !self.active_session {
            // No active network session mirrors C++ `TheNetwork == NULL`.
            self.frame_data_ready = true;
        }
        Ok(())
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.update(timing.delta_seconds())
    }

    fn shutdown(&mut self) -> Result<()> {
        self.initialized = false;
        self.active_session = false;
        self.frame_data_ready = true;
        Ok(())
    }
}

/// CD Manager subsystem - CD/DVD drive management (legacy, for C++ parity)
pub struct CDManagerSubsystem {
    initialized: bool,
}

impl CDManagerSubsystem {
    pub fn new() -> Self {
        Self { initialized: false }
    }
}

impl Default for CDManagerSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for CDManagerSubsystem {
    fn name(&self) -> &'static str {
        "CDManager"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing CDManager subsystem");
        self.initialized = true;
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        // CD management is legacy - no-op in modern implementation
        Ok(())
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.update(timing.delta_seconds())
    }

    fn shutdown(&mut self) -> Result<()> {
        self.initialized = false;
        Ok(())
    }
}

/// GameLogic subsystem - main game simulation (matches C++ TheGameLogic)
pub struct GameLogicSubsystem {
    initialized: bool,
    frame: u32,
}

impl GameLogicSubsystem {
    pub fn new() -> Self {
        Self {
            initialized: false,
            frame: 0,
        }
    }
}

impl Default for GameLogicSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for GameLogicSubsystem {
    fn name(&self) -> &'static str {
        "GameLogic"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing GameLogic subsystem");
        self.initialized = true;
        self.frame = 0;
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        self.frame = 0;
        Ok(())
    }

    fn update(&mut self, _dt: f32) -> Result<()> {
        self.frame = self.frame.wrapping_add(1);
        // Actual GameLogic update is done via gamelogic::system::update_game_logic()
        // This is called separately after message propagation
        Ok(())
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.frame = timing.frame_number as u32;
        self.update(timing.delta_seconds())
    }

    fn shutdown(&mut self) -> Result<()> {
        self.initialized = false;
        Ok(())
    }
}

/// Game message structure (deprecated - use game_engine::common::message_stream::GameMessage)
#[derive(Debug, Clone)]
#[deprecated(note = "Use game_engine::common::message_stream::game_message::GameMessage instead")]
pub struct GameMessage {
    pub message_type: GameMessageType,
    pub arguments: Vec<GameMessageArgument>,
}

#[derive(Debug, Clone)]
pub enum GameMessageType {
    NewGame,
    LoadGame,
    SaveGame,
    CommandMove,
    CommandAttack,
    CommandBuild,
    GamePaused,
    GameResumed,
    UnitCreated,
    UnitDestroyed,
    MetaInstantQuit,
    MetaOptions,
    Custom(String),
}

#[derive(Debug, Clone)]
pub enum GameMessageArgument {
    Integer(i32),
    Float(f32),
    String(String),
    Position(f32, f32, f32),
}

/// Input System subsystem - keyboard and mouse handling
pub struct InputSystemSubsystem {
    input_system: Option<InputSystem>,
}

impl Default for InputSystemSubsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSystemSubsystem {
    pub fn new() -> Self {
        Self { input_system: None }
    }
}

impl SubsystemInterface for InputSystemSubsystem {
    fn name(&self) -> &'static str {
        "InputSystem"
    }

    fn init(&mut self) -> Result<()> {
        info!("Initializing InputSystem subsystem");
        self.input_system = Some(InputSystem::new());
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        info!("Resetting InputSystem subsystem");
        if let Some(input_system) = &mut self.input_system {
            input_system.reset();
        }
        Ok(())
    }

    fn update(&mut self, dt: f32) -> Result<()> {
        if let Some(input_system) = &mut self.input_system {
            input_system.update(dt);
        }
        Ok(())
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        if let Some(input_system) = &mut self.input_system {
            input_system.update_with_timing(timing);
        }
        Ok(())
    }

    fn shutdown(&mut self) -> Result<()> {
        info!("Shutting down InputSystem subsystem");
        self.input_system = None;
        Ok(())
    }
}

trait SubsystemStorage: Send {
    fn name(&self) -> &'static str;
    fn type_id(&self) -> TypeId;
    fn interface(&self) -> &dyn SubsystemInterface;
    fn interface_mut(&mut self) -> &mut dyn SubsystemInterface;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn init(&mut self) -> Result<()>;
    fn reset(&mut self) -> Result<()>;
    fn update(&mut self, dt: f32) -> Result<()>;
    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.update(timing.delta_seconds())
    }
    fn shutdown(&mut self) -> Result<()>;
    fn post_process_load(&mut self) -> Result<()>;
}

struct TypedSubsystemStorage<T: SubsystemInterface + 'static> {
    subsystem: T,
}

impl<T: SubsystemInterface + 'static> TypedSubsystemStorage<T> {
    fn new(subsystem: T) -> Self {
        Self { subsystem }
    }
}

impl<T: SubsystemInterface + 'static> SubsystemStorage for TypedSubsystemStorage<T> {
    fn name(&self) -> &'static str {
        self.subsystem.name()
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<T>()
    }

    fn interface(&self) -> &dyn SubsystemInterface {
        &self.subsystem
    }

    fn interface_mut(&mut self) -> &mut dyn SubsystemInterface {
        &mut self.subsystem
    }

    fn as_any(&self) -> &dyn Any {
        &self.subsystem
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        &mut self.subsystem
    }

    fn init(&mut self) -> Result<()> {
        self.subsystem.init()
    }

    fn reset(&mut self) -> Result<()> {
        self.subsystem.reset()
    }

    fn update(&mut self, dt: f32) -> Result<()> {
        self.subsystem.update(dt)
    }

    fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<()> {
        self.subsystem.update_with_timing(timing)
    }

    fn shutdown(&mut self) -> Result<()> {
        self.subsystem.shutdown()
    }

    fn post_process_load(&mut self) -> Result<()> {
        self.subsystem.post_process_load()
    }
}

#[derive(Copy, Clone, Debug)]
pub struct SubsystemHandle<T> {
    index: usize,
    type_id: TypeId,
    _marker: PhantomData<T>,
}

impl<T: 'static> SubsystemHandle<T> {
    fn new(index: usize) -> Self {
        Self {
            index,
            type_id: TypeId::of::<T>(),
            _marker: PhantomData,
        }
    }

    pub fn get<'a>(&self, manager: &'a SubsystemManager) -> Option<&'a T> {
        manager
            .subsystems
            .get(self.index)
            .and_then(|slot| slot.as_any().downcast_ref::<T>())
    }

    pub fn get_mut<'a>(&self, manager: &'a mut SubsystemManager) -> Option<&'a mut T> {
        // The index is immutable for the lifetime of a handle, and `get_mut`
        // already gives this call the manager's sole mutable borrow.  The old
        // raw-pointer round trip added no capability, but weakened that
        // guarantee and made a future re-entrant caller unsafe by default.
        manager
            .subsystems
            .get_mut(self.index)
            .and_then(|slot| slot.as_any_mut().downcast_mut::<T>())
    }
}

/// Process services whose lifetime is the actual application run, not an engine.
pub(crate) struct ApplicationServices {
    message_stream: MessageStreamSubsystem,
    game_state: GameStateSubsystem,
    message_stream_initialized: bool,
    game_state_initialized: bool,
    save_load_initialized: bool,
    user_data_root: Option<std::path::PathBuf>,
}

impl ApplicationServices {
    pub(crate) fn new() -> Self {
        Self {
            message_stream: MessageStreamSubsystem::new(),
            game_state: GameStateSubsystem::new(),
            message_stream_initialized: false,
            game_state_initialized: false,
            save_load_initialized: false,
            user_data_root: None,
        }
    }

    fn owns_name(name: &str) -> bool {
        matches!(name, "MessageStream" | "GameState")
    }

    #[cfg(gpui_menu_native)]
    pub(crate) fn user_data_root(&self) -> Option<&std::path::Path> {
        self.user_data_root.as_deref()
    }

    pub(crate) fn admit_user_data_root(&mut self, root: &std::path::Path) -> Result<()> {
        match &self.user_data_root {
            Some(admitted) if admitted != root => Err(anyhow!(
                "ApplicationServices is already bound to user-data root {}; cannot rebind to {}",
                admitted.display(),
                root.display(),
            )),
            Some(_) => Ok(()),
            None => {
                self.user_data_root = Some(root.to_owned());
                Ok(())
            }
        }
    }

    fn initialize_named(&mut self, name: &str) -> Result<bool> {
        match name {
            "MessageStream" => {
                if !self.message_stream_initialized {
                    self.message_stream.init()?;
                    self.message_stream_initialized = true;
                }
            }
            "GameState" => {
                if !self.game_state_initialized {
                    self.game_state.init()?;
                    self.game_state_initialized = true;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn initialize_save_load_system(&mut self, root: &std::path::Path) -> Result<()> {
        self.admit_user_data_root(root)?;
        if self.save_load_initialized {
            return Ok(());
        }
        // Preserve the startup cleanup order without constructing a session
        // manager that has no receiving game world.
        crate::save_load::SaveFileManager::with_save_directory(root.join("Save"))
            .init()
            .and_then(|()| {
                crate::save_load::ReplayManager::with_replay_directory(root.join("Save/Replays"))
                    .init()
            })
            .map_err(|error| anyhow!("Game state system init failed: {error}"))?;
        self.save_load_initialized = true;
        Ok(())
    }

    pub(crate) fn shutdown(&mut self) -> Result<()> {
        let mut first_error = None;
        if self.game_state_initialized {
            match self.game_state.shutdown() {
                Ok(()) => self.game_state_initialized = false,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        if self.message_stream_initialized {
            match self.message_stream.shutdown() {
                Ok(()) => self.message_stream_initialized = false,
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for ApplicationServices {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() {
            error!("Failed to shut down application services: {error}");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn join_scoped_boot_worker<T>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
    match handle.join() {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Rebind the exact service views the main initializing thread would have seen.
/// The boot workers only produce owned values; this scoped publish exists so
/// their legacy resolver helpers observe the same instance-scoped scan cache
/// and still-empty Main archive slot as the serial path. No worker admits its
/// result into a shared subsystem catalog.
#[cfg(not(target_arch = "wasm32"))]
fn with_boot_tls_views<R>(
    common: Option<Arc<game_engine::common::common_services::CommonServices>>,
    main: Option<Arc<crate::main_services::MainServices>>,
    f: impl FnOnce() -> R,
) -> R {
    match common {
        Some(common) => game_engine::common::common_services::with_common_services(
            &common,
            || match main {
                Some(main) => crate::main_services::with_main_services(&main, f),
                None => f(),
            },
        ),
        None => match main {
            Some(main) => crate::main_services::with_main_services(&main, f),
            None => f(),
        },
    }
}

pub struct SubsystemManager {
    subsystems: Vec<Box<dyn SubsystemStorage>>,
    indices_by_type: HashMap<TypeId, usize>,
    indices_by_name: HashMap<&'static str, usize>,
    initialization_order: Vec<&'static str>,
    /// Per-frame update order matching C++ GameEngine::update() (GameEngine.cpp:722-756).
    /// Subsystems not listed here are updated after all ordered subsystems.
    update_order: Vec<&'static str>,
    initialized: bool,
    start_time: Option<StartupInstant>,
}

impl Default for SubsystemManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemManager {
    pub fn new() -> Self {
        // Define startup initialization order matching the C++ GameEngine::init() sequence.
        // The per-frame update order is defined separately in `update_order` to match
        // C++ GameEngine::update() (GameEngine.cpp:722-756).
        let initialization_order = vec![
            "FileSystem",              // File system must be first
            "GlobalData",              // Load core INI configuration
            "ScienceStore",            // Science/rank-linked data
            "TerrainTypes",            // Terrain bootstrap
            "TerrainRoads",            // Terrain road bootstrap
            "GlobalLanguage",          // Global language/font metadata
            "CDManager",               // Legacy CD/DVD subsystem
            "AudioManager",            // Audio subsystem
            "MessageStream",           // Message propagation
            "RankInfoStore",           // Generals rank progression
            "PlayerTemplateStore",     // Player/faction templates
            "FXListStore",             // FX list bootstrap
            "LocomotorStore",          // Movement templates
            "ObjectCreationListStore", // OCL bootstrap
            "BuildAssistant",          // Build assistant backend
            "GameClient",              // Game client (drawables, effects)
            "InputSystem",             // Input handling
            "GameLogic",               // Game logic
            "Radar",                   // Radar/minimap is initialized after gameplay systems
            "MetaMap",                 // Command map / hotkey bootstrap
            "ActionManager",           // Gameplay action validation helper
            "GameStateMap",            // Save-game map bootstrap
            "GameState",               // Save-game singleton state
            "GameResultsQueue",        // Post-game results queue stub
        ];

        let update_order = vec![
            "Radar",         // C++: TheRadar->UPDATE()
            "AudioManager",  // C++: TheAudio->UPDATE()
            "GameClient",    // C++: TheGameClient->UPDATE()
            "MessageStream", // C++: TheMessageStream->propagateMessages()
            "Network",       // C++: TheNetwork->UPDATE() (conditional on active session)
            "CDManager",     // C++: TheCDManager->UPDATE()
            "GameLogic",     // C++: TheGameLogic->UPDATE() (conditional on network frame ready)
        ];

        Self {
            subsystems: Vec::new(),
            indices_by_type: HashMap::new(),
            indices_by_name: HashMap::new(),
            initialization_order,
            update_order,
            initialized: false,
            start_time: None,
        }
    }

    /// Add a subsystem to be managed, returning a handle for typed access.
    pub fn add_subsystem<T: SubsystemInterface + 'static>(
        &mut self,
        subsystem: T,
    ) -> SubsystemHandle<T> {
        let slot = Box::new(TypedSubsystemStorage::new(subsystem));
        let name = slot.name();
        // Index by the concrete subsystem type to guarantee handle_for/get/get_mut parity.
        let type_id = TypeId::of::<T>();
        self.subsystems.push(slot);
        let index = self.subsystems.len() - 1;
        self.indices_by_name.insert(name, index);
        self.indices_by_type.insert(type_id, index);
        SubsystemHandle::new(index)
    }

    pub fn get_interface_by_name(&self, name: &'static str) -> Option<&dyn SubsystemInterface> {
        self.indices_by_name
            .get(name)
            .and_then(|&idx| self.subsystems.get(idx).map(|slot| slot.interface()))
    }

    pub fn get_interface_by_name_mut(
        &mut self,
        name: &'static str,
    ) -> Option<&mut dyn SubsystemInterface> {
        if let Some(&idx) = self.indices_by_name.get(name) {
            return self
                .subsystems
                .get_mut(idx)
                .map(|slot| slot.interface_mut());
        }
        None
    }

    /// Initialize all subsystems in the correct order
    pub fn initialize_all(&mut self) -> Result<()> {
        self.initialize_all_with_application_services(None)
    }

    fn initialize_all_with_application_services(
        &mut self,
        application_services: Option<&mut ApplicationServices>,
    ) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        let result = self.initialize_all_with_application_services_parallel(application_services);
        #[cfg(target_arch = "wasm32")]
        let result = self.initialize_all_with_application_services_serial(application_services);
        result
    }

    #[cfg(target_arch = "wasm32")]
    fn initialize_all_with_application_services_serial(
        &mut self,
        mut application_services: Option<&mut ApplicationServices>,
    ) -> Result<()> {
        info!("Starting subsystem initialization sequence");
        self.start_time = Some(StartupInstant::now());
        self.initialized = false;

        let mut initialized = HashSet::new();

        // Initialize in the predefined order
        for &target_name in &self.initialization_order {
            let start_time = StartupInstant::now();
            match self.indices_by_name.get(target_name).copied() {
                Some(index) => {
                    if target_name == "MessageStream" {
                        if let Some(services) = application_services.as_deref_mut() {
                            services.initialize_named(target_name)?;
                        }
                    }
                    let slot = self
                        .subsystems
                        .get_mut(index)
                        .expect("subsystem index must be valid");

                    info!("Initializing subsystem: {}", target_name);

                    if let Err(e) = slot.init() {
                        error!("Failed to initialize subsystem {}: {}", target_name, e);
                        return Err(anyhow!(
                            "Subsystem {} initialization failed: {}",
                            target_name,
                            e
                        ));
                    }

                    let duration = start_time.elapsed();
                    info!(
                        "✅ {} initialized in {:.2}ms",
                        target_name,
                        duration.as_millis()
                    );
                    initialized.insert(index);
                }
                None => {
                    if let Some(services) = application_services.as_deref_mut() {
                        if services.initialize_named(target_name)? {
                            continue;
                        }
                    } else if ApplicationServices::owns_name(target_name) {
                        // Direct engine fixtures do not own application services.
                        continue;
                    }
                    let err = anyhow!("Subsystem {} not found during initialization", target_name);
                    error!("{}", err);
                    return Err(err);
                }
            }
        }

        // Initialize any remaining subsystems not in the order list
        for (index, slot) in self.subsystems.iter_mut().enumerate() {
            if initialized.contains(&index) {
                continue;
            }
            let name = slot.name();
            info!("Initializing additional subsystem: {}", name);
            if let Err(e) = slot.init() {
                error!("Failed to initialize additional subsystem {}: {}", name, e);
                return Err(anyhow!(
                    "Additional subsystem {} initialization failed: {}",
                    name,
                    e
                ));
            }
        }

        // Post-process loading phase
        info!("Running post-process loading for all subsystems");
        for slot in &mut self.subsystems {
            let name = slot.name();
            if let Err(e) = slot.post_process_load() {
                error!("Post-process loading failed for {}: {}", name, e);
                return Err(anyhow!(
                    "Subsystem {} post-process loading failed: {}",
                    name,
                    e
                ));
            }
        }

        self.initialized = true;
        let total_time = self
            .start_time
            .map(|start| start.elapsed())
            .unwrap_or_default();
        info!(
            "✅ All subsystems initialized successfully in {:.2}ms",
            total_time.as_millis()
        );

        Ok(())
    }

    /// Native boot fan-out for the two heavyweight subsystem producers that can
    /// be shaped as owned production + ordered admission without touching their
    /// INI implementations: the Common filesystem mount plan and the audio
    /// sound-effects table. PlayerTemplate remains serial here because its
    /// parse interns through the shared NameKey namespace and its discovery /
    /// admission implementation lives in Common INI code outside this slice.
    #[cfg(not(target_arch = "wasm32"))]
    fn initialize_all_with_application_services_parallel(
        &mut self,
        mut application_services: Option<&mut ApplicationServices>,
    ) -> Result<()> {
        info!("Starting subsystem initialization sequence");
        self.start_time = Some(StartupInstant::now());
        self.initialized = false;

        let mut initialized = HashSet::new();

        std::thread::scope(|scope| -> Result<()> {
            let overlap_file_system = self
                .initialization_order
                .iter()
                .any(|name| *name == "FileSystem")
                && self.get::<FileSystemSubsystem>().is_some();
            let overlap_audio = self
                .initialization_order
                .iter()
                .any(|name| *name == "AudioManager")
                && self.get::<AudioManagerSubsystem>().is_some();
            // Probe-only managers must not manufacture test-ambient services merely
            // because the parallel path consulted them.
            let common_services = if overlap_file_system || overlap_audio {
                game_engine::common::common_services::try_common_services()
            } else {
                None
            };
            let main_services = if overlap_audio {
                crate::main_services::try_main_services()
            } else {
                None
            };

            let mut file_system_worker = None;
            if overlap_file_system
                && let Some(files) = self.get::<FileSystemSubsystem>()
                && let Some(common) = common_services.as_ref()
            {
                let application = Arc::clone(&common.application);
                let common = Arc::clone(common);
                let startup_archives = files.startup_archives.clone();
                file_system_worker = Some(scope.spawn(move || {
                    game_engine::common::common_services::with_common_services(&common, move || {
                        FileSystemSubsystem::produce_common_filesystem_plan(
                            application,
                            startup_archives,
                        )
                    })
                }));
            }

            let mut audio_worker = None;
            if overlap_audio {
                let common = common_services.clone();
                let main = main_services.clone();
                audio_worker = Some(scope.spawn(move || {
                    with_boot_tls_views(common, main, || {
                        crate::assets::SoundEffectsTable::load_default()
                    })
                }));
            }

            // Initialize in the predefined order. Joining each worker at its
            // ordered position preserves the C++ admission/error order; the
            // workers only overlap production IO with each other.
            for &target_name in &self.initialization_order {
                let start_time = StartupInstant::now();
                match self.indices_by_name.get(target_name).copied() {
                    Some(index) => {
                        if target_name == "MessageStream" {
                            if let Some(services) = application_services.as_deref_mut() {
                                if let Err(error) = services.initialize_named(target_name) {
                                    if let Some(handle) = file_system_worker.take() {
                                        let _ = handle.join();
                                    }
                                    if let Some(handle) = audio_worker.take() {
                                        let _ = handle.join();
                                    }
                                    return Err(error);
                                }
                            }
                        }
                        let slot = self
                            .subsystems
                            .get_mut(index)
                            .expect("subsystem index must be valid");

                        info!("Initializing subsystem: {}", target_name);

                        let init_result = if target_name == "FileSystem"
                            && file_system_worker.is_some()
                        {
                            info!("Initializing FileSystem subsystem");
                            let handle = file_system_worker
                                .take()
                                .expect("FileSystem worker presence checked");
                            match join_scoped_boot_worker(handle) {
                                Ok(prepared) => {
                                    let files = slot
                                        .as_any_mut()
                                        .downcast_mut::<FileSystemSubsystem>()
                                        .expect("FileSystem subsystem type must match its name");
                                    files
                                        .admit_common_filesystem_plan(prepared)
                                        .and_then(|()| files.complete_initialization_after_common_mount())
                                }
                                Err(error) => Err(error),
                            }
                        } else if target_name == "AudioManager" && audio_worker.is_some() {
                            info!("Initializing AudioManager subsystem");
                            let handle = audio_worker
                                .take()
                                .expect("AudioManager worker presence checked");
                            let sound_effects_table = join_scoped_boot_worker(handle);
                            let audio = slot
                                .as_any_mut()
                                .downcast_mut::<AudioManagerSubsystem>()
                                .expect("AudioManager subsystem type must match its name");
                            audio.init_with_sound_effects_table(sound_effects_table)
                        } else {
                            slot.init()
                        };

                        if let Err(e) = init_result {
                            if let Some(handle) = file_system_worker.take() {
                                let _ = handle.join();
                            }
                            if let Some(handle) = audio_worker.take() {
                                let _ = handle.join();
                            }
                            error!("Failed to initialize subsystem {}: {}", target_name, e);
                            return Err(anyhow!(
                                "Subsystem {} initialization failed: {}",
                                target_name,
                                e
                            ));
                        }

                        let duration = start_time.elapsed();
                        info!(
                            "✅ {} initialized in {:.2}ms",
                            target_name,
                            duration.as_millis()
                        );
                        initialized.insert(index);
                    }
                    None => {
                        if let Some(services) = application_services.as_deref_mut() {
                            match services.initialize_named(target_name) {
                                Ok(true) => continue,
                                Ok(false) => {}
                                Err(error) => {
                                    if let Some(handle) = file_system_worker.take() {
                                        let _ = handle.join();
                                    }
                                    if let Some(handle) = audio_worker.take() {
                                        let _ = handle.join();
                                    }
                                    return Err(error);
                                }
                            }
                        } else if ApplicationServices::owns_name(target_name) {
                            // Direct engine fixtures do not own application services.
                            continue;
                        }
                        let err = anyhow!("Subsystem {} not found during initialization", target_name);
                        error!("{}", err);
                        if let Some(handle) = file_system_worker.take() {
                            let _ = handle.join();
                        }
                        if let Some(handle) = audio_worker.take() {
                            let _ = handle.join();
                        }
                        return Err(err);
                    }
                }
            }

            // Initialize any remaining subsystems not in the order list.
            for (index, slot) in self.subsystems.iter_mut().enumerate() {
                if initialized.contains(&index) {
                    continue;
                }
                let name = slot.name();
                info!("Initializing additional subsystem: {}", name);
                if let Err(e) = slot.init() {
                    if let Some(handle) = file_system_worker.take() {
                        let _ = handle.join();
                    }
                    if let Some(handle) = audio_worker.take() {
                        let _ = handle.join();
                    }
                    error!("Failed to initialize additional subsystem {}: {}", name, e);
                    return Err(anyhow!(
                        "Additional subsystem {} initialization failed: {}",
                        name,
                        e
                    ));
                }
            }

            // Post-process loading phase.
            info!("Running post-process loading for all subsystems");
            for slot in &mut self.subsystems {
                let name = slot.name();
                if let Err(e) = slot.post_process_load() {
                    if let Some(handle) = file_system_worker.take() {
                        let _ = handle.join();
                    }
                    if let Some(handle) = audio_worker.take() {
                        let _ = handle.join();
                    }
                    error!("Post-process loading failed for {}: {}", name, e);
                    return Err(anyhow!(
                        "Subsystem {} post-process loading failed: {}",
                        name,
                        e
                    ));
                }
            }

            self.initialized = true;
            let total_time = self
                .start_time
                .map(|start| start.elapsed())
                .unwrap_or_default();
            info!(
                "✅ All subsystems initialized successfully in {:.2}ms",
                total_time.as_millis()
            );

            Ok(())
        })
    }

    /// Reset all subsystems (for new games)
    pub fn reset_all(&mut self) -> Result<()> {
        info!("Resetting all subsystems");

        // C++ parity: reset in reverse registration order so teardown-sensitive
        // subsystems unwind in the opposite order they were brought up.
        for slot in self.subsystems.iter_mut().rev() {
            let name = slot.name();
            if let Err(e) = slot.reset() {
                error!("Failed to reset subsystem {}: {}", name, e);
                // Continue with other subsystems even if one fails
            }
        }

        info!("All subsystems reset");
        Ok(())
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn reset_all_receiving_client(
        &mut self,
        client: &mut game_client::core::GameClient,
    ) -> Result<()> {
        let stream_index = self
            .indices_by_type
            .get(&TypeId::of::<NativeMessagePhase>())
            .copied();
        for index in (0..self.subsystems.len()).rev() {
            if Some(index) == stream_index {
                client.clear_pending_client_messages();
                continue;
            }
            if let Err(error) = self.subsystems[index].reset() {
                error!(
                    "Failed to reset subsystem {}: {error}",
                    self.subsystems[index].name()
                );
            }
        }
        Ok(())
    }

    fn update_slot_receiving_audio(
        slot: &mut dyn SubsystemStorage,
        dt: f32,
        timing: Option<&FrameTiming>,
        audio_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        if let Some(audio) = slot.as_any_mut().downcast_mut::<AudioManagerSubsystem>() {
            audio.update_receiving_audio(timing, audio_random)
        } else if let Some(timing) = timing {
            slot.update_with_timing(timing)
        } else {
            slot.update(dt)
        }
    }

    /// Update all subsystems in C++ GameEngine::update() order.
    pub fn update_all(
        &mut self,
        dt: f32,
        audio_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        let mut updated = HashSet::new();
        for &target_name in &self.update_order {
            if let Some(&index) = self.indices_by_name.get(target_name) {
                if let Some(slot) = self.subsystems.get_mut(index) {
                    let name = slot.name();
                    if let Err(e) =
                        Self::update_slot_receiving_audio(&mut **slot, dt, None, audio_random)
                    {
                        error!("Error updating subsystem {}: {}", name, e);
                    }
                    updated.insert(index);
                }
            }
        }
        for (index, slot) in self.subsystems.iter_mut().enumerate() {
            if updated.contains(&index) {
                continue;
            }
            let name = slot.name();
            if let Err(e) = Self::update_slot_receiving_audio(&mut **slot, dt, None, audio_random) {
                error!("Error updating subsystem {}: {}", name, e);
            }
        }
        Ok(())
    }

    /// Update all subsystems with full frame timing in C++ GameEngine::update() order.
    pub fn update_all_with_timing(
        &mut self,
        timing: &FrameTiming,
        audio_random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<()> {
        let mut updated = HashSet::new();
        for &target_name in &self.update_order {
            if let Some(&index) = self.indices_by_name.get(target_name) {
                if let Some(slot) = self.subsystems.get_mut(index) {
                    let name = slot.name();
                    if let Err(e) = Self::update_slot_receiving_audio(
                        &mut **slot,
                        timing.delta_seconds(),
                        Some(timing),
                        audio_random,
                    ) {
                        error!("Error updating subsystem {}: {}", name, e);
                    }
                    updated.insert(index);
                }
            }
        }
        for (index, slot) in self.subsystems.iter_mut().enumerate() {
            if updated.contains(&index) {
                continue;
            }
            let name = slot.name();
            if let Err(e) = Self::update_slot_receiving_audio(
                &mut **slot,
                timing.delta_seconds(),
                Some(timing),
                audio_random,
            ) {
                error!("Error updating subsystem {}: {}", name, e);
            }
        }
        Ok(())
    }

    /// Preserve the registered update phases while borrowing the actual native client.
    #[cfg(feature = "game_client")]
    pub(crate) fn update_all_receiving_client(
        &mut self,
        dt: f32,
        timing: Option<&FrameTiming>,
        client: &mut game_client::core::GameClient,
        menu_world: game_client::gui::campaign_launch_host_bridge::MenuWorldFacts,
        resume: Option<ReceivingClientUpdateCursor>,
        phases: &mut dyn ReceivingClientPhaseDriver,
    ) -> Result<ReceivingClientUpdateProgress> {
        let client_index = self
            .indices_by_type
            .get(&TypeId::of::<GameClientSubsystem>())
            .copied();
        let stream_index = self
            .indices_by_type
            .get(&TypeId::of::<NativeMessagePhase>())
            .copied();
        let audio_index = self
            .indices_by_type
            .get(&TypeId::of::<AudioManagerSubsystem>())
            .copied();
        let mut cursor = resume.unwrap_or_else(|| {
            let mut order = Vec::new();
            let mut admitted = HashSet::new();
            for target in &self.update_order {
                if let Some(&index) = self.indices_by_name.get(target) {
                    if admitted.insert(index) {
                        order.push(index);
                    }
                }
            }
            order.extend((0..self.subsystems.len()).filter(|index| !admitted.contains(index)));
            ReceivingClientUpdateCursor {
                order,
                next: 0,
                messages: Vec::new(),
                stream: None,
            }
        });
        while let Some(&index) = cursor.order.get(cursor.next) {
            cursor.next += 1;
            let result = if Some(index) == client_index {
                self.get_mut::<GameClientSubsystem>()
                    .expect("typed GameClient registration changed")
                    .update_receiving_client(timing, client, menu_world, phases.menu_audio())
            } else if Some(index) == audio_index {
                phases.update_audio(
                    self.get_mut::<AudioManagerSubsystem>()
                        .expect("typed Audio registration changed"),
                    timing,
                )
            } else if Some(index) == stream_index {
                match phases.propagate(client, cursor.stream.take())? {
                    game_engine::common::message_stream::PropagationProgress::Complete(
                        messages,
                    ) => cursor.messages.extend(messages),
                    game_engine::common::message_stream::PropagationProgress::HostBoundary(
                        stream,
                    ) => {
                        cursor.next -= 1;
                        cursor.stream = Some(stream);
                        return Ok(ReceivingClientUpdateProgress::HostBoundary(cursor));
                    }
                }
                Ok(())
            } else {
                if let Some(timing) = timing {
                    self.subsystems[index].update_with_timing(timing)
                } else {
                    self.subsystems[index].update(dt)
                }
            };
            if let Err(error) = result {
                error!(
                    "Error updating subsystem {}: {error}",
                    self.subsystems[index].name()
                );
            }
            if Some(index) == client_index && client.has_menu_host_requests() {
                return Ok(ReceivingClientUpdateProgress::HostBoundary(cursor));
            }
        }
        Ok(ReceivingClientUpdateProgress::Complete(cursor.messages))
    }

    /// Obtain a typed handle to a subsystem, if registered.
    pub fn handle_for<T: SubsystemInterface + 'static>(&self) -> Option<SubsystemHandle<T>> {
        self.indices_by_type
            .get(&TypeId::of::<T>())
            .copied()
            .map(SubsystemHandle::new)
    }

    /// Borrow a subsystem immutably by type.
    pub fn get<T: SubsystemInterface + 'static>(&self) -> Option<&T> {
        self.indices_by_type
            .get(&TypeId::of::<T>())
            .and_then(|&index| self.subsystems.get(index))
            .and_then(|slot| slot.as_any().downcast_ref::<T>())
    }

    /// Borrow a subsystem mutably by type.
    pub fn get_mut<T: SubsystemInterface + 'static>(&mut self) -> Option<&mut T> {
        self.indices_by_type
            .get(&TypeId::of::<T>())
            .copied()
            .and_then(move |index| self.subsystems.get_mut(index))
            .and_then(|slot| slot.as_any_mut().downcast_mut::<T>())
    }

    /// Shutdown all subsystems
    pub fn shutdown_all(&mut self) -> Result<()> {
        self.shutdown_with_application_services(true)
    }

    fn shutdown_engine_owned(&mut self) -> Result<()> {
        self.shutdown_with_application_services(false)
    }

    fn shutdown_with_application_services(
        &mut self,
        include_application_services: bool,
    ) -> Result<()> {
        info!("Shutting down all owned subsystems");

        // Shutdown in reverse order. Application singleton adapters belong to
        // the run_loop ApplicationServices owner, never to an engine Drop.
        for slot in self.subsystems.iter_mut().rev() {
            let name = slot.name();
            if !include_application_services && ApplicationServices::owns_name(name) {
                continue;
            }
            info!("Shutting down subsystem: {}", name);
            if let Err(e) = slot.shutdown() {
                error!("Error shutting down subsystem {}: {}", name, e);
            }
        }

        self.subsystems.clear();
        self.indices_by_name.clear();
        self.indices_by_type.clear();
        self.start_time = None;
        self.initialized = false;
        info!("All subsystems shut down");
        Ok(())
    }

    /// Check if all subsystems are initialized
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Get initialization statistics
    pub fn get_stats(&self) -> SubsystemStats {
        SubsystemStats {
            total_subsystems: self.subsystems.len(),
            initialized: self.initialized,
            initialization_time: self.start_time.map(|start| start.elapsed()),
        }
    }

    /// Reset only the input subsystem (e.g. on WM_SETFOCUS / WM_KILLFOCUS)
    /// without broadcasting a spurious inactive focus transition.
    pub fn reset_input_system(&mut self) -> Result<()> {
        if let Some(input_system) = self.get_mut::<InputSystemSubsystem>() {
            if let Err(err) = input_system.reset() {
                warn!("Failed to reset input system during focus change: {}", err);
            }
        }
        Ok(())
    }

    /// Notify all subsystems of focus change (for graphics device reset equivalent)
    pub fn notify_focus_change(&mut self, active: bool) -> Result<()> {
        info!(
            "📡 Notifying all subsystems of focus change: {}",
            if active { "active" } else { "inactive" }
        );

        if !active {
            if let Some(input_system) = self.get_mut::<InputSystemSubsystem>() {
                if let Err(err) = input_system.reset() {
                    warn!("Failed to reset input system during focus loss: {}", err);
                }
            }
        }

        Ok(())
    }

    /// Notify audio subsystem of focus change (matches TheAudio->loseFocus/regainFocus)
    pub fn notify_audio_focus_change(
        &mut self,
        active: bool,
        audio: &gamelogic::helpers::TheAudio,
    ) -> Result<()> {
        info!(
            "🔊 Notifying audio subsystem of focus change: {}",
            if active { "gained" } else { "lost" }
        );

        // C++ WinMain.cpp:451-464 WM_ACTIVATE → TheAudio->loseFocus/regainFocus.
        if active {
            audio.regain_focus();
        } else {
            audio.lose_focus();
        }

        Ok(())
    }
}

/// Subsystem statistics
#[derive(Debug)]
pub struct SubsystemStats {
    pub total_subsystems: usize,
    pub initialized: bool,
    pub initialization_time: Option<std::time::Duration>,
}

/// Register native subsystems in C++ startup order and initialize them on the
/// owning engine instance. The manager is never published globally.
impl SubsystemManager {
    pub(crate) fn initialize_for_user_data(
        &mut self,
        user_data_root: Option<&std::path::Path>,
        application_services: &mut ApplicationServices,
        startup_archives: &[ArchiveImage],
    ) -> Result<()> {
        if let Some(root) = user_data_root {
            application_services.admit_user_data_root(root)?;
        }
        if self.subsystems.is_empty() {
            self.register_default_subsystems(user_data_root, startup_archives);
        }
        admit_global_data_user_data_root(self, user_data_root);
        if !self.is_initialized() {
            self.initialize_all_with_application_services(Some(application_services))?;
            // C++ GameEngine::init() lines 674-676: initialize these after
            // subsystem init and before the first reset/game start.
            game_engine::common::system::kind_of::init_kind_of_masks();
            game_engine::common::system::disabled_types::init_disabled_masks();
        }
        Ok(())
    }

    fn register_default_subsystems(
        &mut self,
        user_data_root: Option<&std::path::Path>,
        startup_archives: &[ArchiveImage],
    ) {
        let mut files = FileSystemSubsystem::new();
        files.startup_archives.extend_from_slice(startup_archives);
        let _ = self.add_subsystem(files);
        let _ = self.add_subsystem(GlobalDataSubsystem::with_user_data_root(user_data_root));
        let _ = self.add_subsystem(ScienceStoreSubsystem::new());
        let _ = self.add_subsystem(TerrainTypesSubsystem::new());
        let _ = self.add_subsystem(TerrainRoadsSubsystem::new());
        let _ = self.add_subsystem(GlobalLanguageSubsystem::new());
        let _ = self.add_subsystem(CDManagerSubsystem::new());
        let _ = self.add_subsystem(AudioManagerSubsystem::new());
        let _ = self.add_subsystem(NativeMessagePhase);
        let _ = self.add_subsystem(RankInfoStoreSubsystem::new());
        let _ = self.add_subsystem(PlayerTemplateSubsystem::new());
        let _ = self.add_subsystem(FXListSubsystem::new());
        let _ = self.add_subsystem(LocomotorSubsystem::new());
        let _ = self.add_subsystem(ObjectCreationListSubsystem::new());
        let _ = self.add_subsystem(BuildAssistantSubsystem::new());
        let _ = self.add_subsystem(GameClientSubsystem::new());
        let _ = self.add_subsystem(InputSystemSubsystem::new());
        let _ = self.add_subsystem(GameLogicSubsystem::new());
        let _ = self.add_subsystem(RadarSubsystem::new());
        let _ = self.add_subsystem(MetaMapSubsystem::new());
        let _ = self.add_subsystem(ActionManagerSubsystem::new());
        let _ = self.add_subsystem(GameStateMapSubsystem::new());
        let _ = self.add_subsystem(GameResultsQueueSubsystem::new());
        // GameState is owned by the application runner.
        // Network is registered lazily when multiplayer startup actually needs it.
    }
}

impl Drop for SubsystemManager {
    fn drop(&mut self) {
        if !self.subsystems.is_empty() {
            if let Err(error) = self.shutdown_engine_owned() {
                error!("Failed to shut down engine-owned subsystems: {error}");
            }
        }
    }
}

fn admit_global_data_user_data_root(
    manager: &mut SubsystemManager,
    root: Option<&std::path::Path>,
) {
    if let Some(root) = root {
        if let Some(data) = manager.get_mut::<GlobalDataSubsystem>() {
            data.user_data_root = Some(root.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::ini_control_bar_scheme::get_control_bar_scheme_manager;
    use std::time::{Duration, Instant};

    #[test]
    fn independently_owned_managers_update_and_reset_only_their_own_subsystems() {
        #[derive(Default)]
        struct ProbeSubsystem {
            updates: usize,
            resets: usize,
        }
        impl SubsystemInterface for ProbeSubsystem {
            fn init(&mut self) -> Result<()> {
                Ok(())
            }
            fn reset(&mut self) -> Result<()> {
                self.resets += 1;
                Ok(())
            }
            fn update(&mut self, _: f32) -> Result<()> {
                self.updates += 1;
                Ok(())
            }
            fn shutdown(&mut self) -> Result<()> {
                Ok(())
            }
            fn name(&self) -> &'static str {
                "ProbeSubsystem"
            }
        }

        // Probe-only managers: the ordered engine roster (FileSystem, ...) is
        // not under test, and initialize_all fails closed on a missing entry.
        let mut first = SubsystemManager::new();
        let mut second = SubsystemManager::new();
        first.initialization_order.clear();
        second.initialization_order.clear();
        first.add_subsystem(ProbeSubsystem::default());
        second.add_subsystem(ProbeSubsystem::default());
        first.initialize_all().unwrap();
        second.initialize_all().unwrap();
        first
            .update_all(1.0 / 30.0, &mut Default::default())
            .unwrap();
        second
            .update_all(1.0 / 30.0, &mut Default::default())
            .unwrap();
        first
            .update_all(1.0 / 30.0, &mut Default::default())
            .unwrap();
        first.reset_all().unwrap();
        assert_eq!(
            (
                first.get::<ProbeSubsystem>().unwrap().updates,
                first.get::<ProbeSubsystem>().unwrap().resets
            ),
            (2, 1),
        );
        assert_eq!(
            (
                second.get::<ProbeSubsystem>().unwrap().updates,
                second.get::<ProbeSubsystem>().unwrap().resets
            ),
            (1, 0),
        );
    }

    #[test]
    fn retry_rebinds_existing_global_data_before_actual_preference_callbacks() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "retry_rebinds_existing_global_data_before_actual_preference_callbacks",
            || {
                struct PreferenceCallback {
                    seen: Vec<(PathBuf, i32)>,
                }
                impl SubsystemInterface for PreferenceCallback {
                    fn init(&mut self) -> Result<()> {
                        let mut preferences =
                            game_engine::common::user_preferences::UserPreferences::new();
                        assert!(preferences.load("Options.ini"));
                        self.seen.push((
                            preferences.configured_path().unwrap().to_owned(),
                            preferences.get_int_or("ScrollFactor", 0),
                        ));
                        if self.seen.len() == 1 {
                            return Err(anyhow!(
                                "first initialization intentionally fails after preference observation"
                            ));
                        }
                        Ok(())
                    }
                    fn reset(&mut self) -> Result<()> {
                        Ok(())
                    }
                    fn update(&mut self, _: f32) -> Result<()> {
                        Ok(())
                    }
                    fn shutdown(&mut self) -> Result<()> {
                        Ok(())
                    }
                    fn name(&self) -> &'static str {
                        "PreferenceCallback"
                    }
                }
                let a = tempfile::tempdir().unwrap();
                let b = tempfile::tempdir().unwrap();
                std::fs::write(a.path().join("Options.ini"), "ScrollFactor = 21\n").unwrap();
                std::fs::write(b.path().join("Options.ini"), "ScrollFactor = 77\n").unwrap();
                let mut manager = SubsystemManager::new();
                manager.initialization_order = vec!["GlobalData", "PreferenceCallback"];
                manager.add_subsystem(GlobalDataSubsystem::with_user_data_root(Some(a.path())));
                let callback = manager.add_subsystem(PreferenceCallback { seen: Vec::new() });
                assert!(manager.initialize_all().is_err());
                assert!(!manager.is_initialized());
                let count = manager.subsystems.len();
                let original_order = manager.initialization_order.clone();
                admit_global_data_user_data_root(&mut manager, Some(b.path()));
                manager.initialize_all().unwrap();
                assert!(manager.is_initialized());
                assert_eq!(manager.subsystems.len(), count);
                assert_eq!(manager.initialization_order, original_order);
                let observed = &callback.get(&manager).unwrap().seen;
                assert_eq!(
                    observed,
                    &vec![
                        (a.path().join("Options.ini"), 21),
                        (b.path().join("Options.ini"), 77)
                    ]
                );
                assert_eq!(
                    game_engine::common::global_data::read().get_user_data_dir(),
                    b.path().to_str().unwrap()
                );
            },
        );
    }

    #[test]
    fn audio_timing_update_drains_receiving_request_queue() {
        let mut audio = AudioManagerSubsystem::new();
        audio.queue_event(crate::game_logic::AudioEventRequest::new("UnitCommand"));
        audio.queue_event(
            crate::game_logic::AudioEventRequest::new("AmericaTankFire")
                .with_position(glam::Vec3::new(10.0, 20.0, 0.0)),
        );
        let timing = FrameTiming {
            frame_number: 1,
            delta_time: Duration::from_millis(16),
            total_time: Duration::from_millis(16),
            fps: 60.0,
            frame_start: Instant::now(),
            sync_time: 16,
            previous_sync_time: 0,
        };
        audio
            .update_receiving_audio(Some(&timing), &mut Default::default())
            .unwrap();
        assert!(
            audio.queued_events.is_empty(),
            "timing-driven updates drain this receiver's accepted audio requests"
        );
    }

    #[test]
    fn same_id_receiving_audio_queues_survive_peer_reset_and_drop() {
        let mut a = AudioManagerSubsystem::new();
        let mut b = AudioManagerSubsystem::new();
        a.queue_event(
            crate::game_logic::AudioEventRequest::new("AuthoredWorldA")
                .with_object(crate::game_logic::ObjectId(41)),
        );
        b.queue_event(
            crate::game_logic::AudioEventRequest::new("AuthoredWorldB")
                .with_object(crate::game_logic::ObjectId(41)),
        );
        b.reset().unwrap();
        assert!(b.queued_events.is_empty());
        drop(b);
        let requests = a.drain_events();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].object_id, Some(crate::game_logic::ObjectId(41)));
        assert_eq!(requests[0].event_type, "AuthoredWorldA");
    }

    #[test]
    fn queued_object_audio_uses_receiving_birth_at_the_device() {
        use crate::game_logic::{AudioEventRequest, GameLogic, Team, ThingTemplate};
        use game_engine::common::audio::{AudioEventInfo, AudioManager, AudioType};
        use std::sync::{Arc, Mutex};

        let scene = |x| {
            let mut world = GameLogic::new();
            let mut template = ThingTemplate::new("QueuedSoundActor");
            template.set_health(100.0);
            world.templates.insert(template.name.clone(), template);
            let id = world
                .create_object("QueuedSoundActor", Team::USA, glam::Vec3::new(x, 0.0, 0.0))
                .unwrap();
            (world, id)
        };
        let (world, id) = scene(7.0);
        let (peer, peer_id) = scene(11.0);
        assert_eq!(id, peer_id);
        let actual = &world.host_object(id).unwrap().visual_draw_identity_token;
        let other = &peer.host_object(id).unwrap().visual_draw_identity_token;

        let mut device = AudioManager::new();
        device.init();
        device.register_audio_event_info(AudioEventInfo {
            audio_name: "QueuedObjectCue".into(),
            sound_type: AudioType::SoundEffect,
            volume: 1.0,
            ..Default::default()
        });
        let device = Arc::new(Mutex::new(device));
        let mut audio = AudioManagerSubsystem::new();
        audio.bind_common_audio_device(Arc::clone(&device));

        let mut request = AudioEventRequest::new("QueuedObjectCue").with_object(id);
        request.script_audio_policy = Some(Default::default());
        let mut request = crate::game_logic::audio_dispatch_impl::admit_audio_request(
            request,
            None,
            &mut |_, _| true,
        )
        .unwrap();
        peer.with_own_services(|| world.bind_receiving_audio_object(&mut request));
        audio.queue_admitted_event(request);
        audio.update_receiving_audio(None, &mut Default::default()).unwrap();
        assert_eq!(audio.common_audio_handles.len(), 1);

        let mut found = false;
        let mut device = device.lock().unwrap();
        device.refresh_receiving_object_audio_positions(&audio.common_audio_handles, |source, identity| {
            assert_eq!(source, id.0);
            assert_eq!(identity.as_ptr(), Arc::as_ptr(actual));
            assert_ne!(identity.as_ptr(), Arc::as_ptr(other));
            found = true;
            Some((game_engine::common::audio::Coord3D { x: 17.0, y: 0.0, z: 0.0 }, -1))
        });
        assert!(found);
    }

    #[test]
    fn semantic_audio_drains_using_the_receiving_shroud_observation() {
        use crate::game_logic::AudioEventRequest;
        use crate::game_logic::audio_dispatch_impl::{
            LiveAudioLocality, admit_audio_request_with_info_lookup,
        };
        use game_engine::common::audio::{
            AudioEventInfo, AudioManager, AudioShroudResolver, Coord3D, ST_SHROUDED, ST_WORLD,
            register_audio_shroud_resolver,
        };
        use std::sync::{Arc, Mutex};

        struct HiddenFromOtherWorld;
        impl AudioShroudResolver for HiddenFromOtherWorld {
            fn is_position_visible_to_local_player(&self, _: &Coord3D) -> bool {
                false
            }
        }

        let _scope = game_engine::common::common_services::CommonServicesScope::new();
        assert!(register_audio_shroud_resolver(Arc::new(HiddenFromOtherWorld)));
        let mut device = AudioManager::new();
        device.init();
        device.register_audio_event_info(AudioEventInfo {
            audio_name: "ReceivingShroudCue".into(),
            sounds: vec!["test_sample".into()],
            type_field: ST_WORLD | ST_SHROUDED,
            volume: 1.0,
            ..Default::default()
        });
        let device = Arc::new(Mutex::new(device));
        let mut audio = AudioManagerSubsystem::new();
        audio.bind_common_audio_device(Arc::clone(&device));
        let facts = LiveAudioLocality { local_player_index: 3, ..Default::default() };
        let position = glam::Vec3::new(5.0, 0.0, 7.0);
        let admit = |clear| {
            let mut request = AudioEventRequest::new("ReceivingShroudCue").with_position(position);
            request.script_audio_policy = Some(Default::default());
            admit_audio_request_with_info_lookup(
                request,
                Some(&facts),
                &mut |player, observed_position| {
                    assert_eq!((player, observed_position), (3, position));
                    clear
                },
                |name| audio.receiving_audio_event_info(name),
            )
        };
        assert!(admit(false).is_none());
        let cue = admit(true).expect("the receiving cell is clear");
        audio.queue_admitted_event(cue);
        audio.update_receiving_audio(None, &mut Default::default()).unwrap();
        assert_eq!(device.lock().unwrap().pending_play_request_count_for("ReceivingShroudCue"), 1);
    }

    #[test]
    fn native_semantic_audio_limit_is_shared_with_direct_cues_only_inside_one_receiver() {
        use crate::cnc_game_engine::native_audio_effects::NativeAudioService;
        use crate::game_logic::{AudioEventRequest, NativeAudioEffects};
        use game_engine::common::audio::{AudioEventInfo, AudioEventRts, AudioManager, AudioType};
        use std::sync::{Arc, Mutex};

        let mut audio = AudioManager::new();
        audio.init();
        audio.register_audio_event_info(AudioEventInfo {
            audio_name: "SharedSemanticCue".into(),
            sound_type: AudioType::SoundEffect,
            volume: 1.0,
            limit: 1,
            ..Default::default()
        });
        let device = Arc::new(Mutex::new(audio));
        let session = || {
            let mut owner = AudioManagerSubsystem::new();
            owner.bind_common_audio_device(Arc::clone(&device));
            let mut manager = SubsystemManager::new();
            manager.add_subsystem(owner);
            manager
        };
        let mut first = session();
        let mut second = session();
        let mut request = AudioEventRequest::new("SharedSemanticCue");
        request.script_audio_policy = Some(Default::default());
        let left = first.get_mut::<AudioManagerSubsystem>().unwrap();
        left.queue_event(request);
        left.update_receiving_audio(None, &mut Default::default()).unwrap();
        let left_handle = left.common_audio_handles[0];

        let cue = AudioEventRts::with_event_name("SharedSemanticCue");
        let locality = crate::game_logic::audio_dispatch_impl::receiving_submission_locality(-1, None);
        NativeAudioService::receiving(&mut first).unwrap().add_audio_event(&cue, &locality);
        NativeAudioService::receiving(&mut second).unwrap().add_audio_event(&cue, &locality);
        device.lock().unwrap().process_request_list();
        assert_eq!(device.lock().unwrap().active_event_count(), 2);

        second.get_mut::<AudioManagerSubsystem>().unwrap().reset().unwrap();
        let audio = device.lock().unwrap();
        assert_eq!(audio.active_event_count(), 1);
        assert!(audio.contains_audio_handle(left_handle));
    }

    #[test]
    fn test_subsystem_initialization_order_includes_bootstrap_milestones() {
        let manager = SubsystemManager::new();

        let expected = [
            "FileSystem",
            "GlobalData",
            "ScienceStore",
            "TerrainTypes",
            "TerrainRoads",
            "GlobalLanguage",
            "RankInfoStore",
            "PlayerTemplateStore",
            "FXListStore",
            "LocomotorStore",
            "ObjectCreationListStore",
            "BuildAssistant",
            "GameClient",
            "InputSystem",
            "GameLogic",
            "Radar",
            "MetaMap",
            "ActionManager",
            "GameStateMap",
            "GameState",
            "GameResultsQueue",
        ];

        for name in expected {
            assert!(
                manager.initialization_order.contains(&name),
                "missing initialization order entry: {}",
                name
            );
        }

        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["TerrainTypes", "TerrainRoads"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["TerrainRoads", "GlobalLanguage"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["RankInfoStore", "PlayerTemplateStore"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["ObjectCreationListStore", "BuildAssistant"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["Radar", "MetaMap"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["MetaMap", "ActionManager"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["ActionManager", "GameStateMap"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["GameStateMap", "GameState"].as_slice())
        );
        assert!(
            manager
                .initialization_order
                .windows(2)
                .any(|pair| pair == ["GameState", "GameResultsQueue"].as_slice())
        );
    }

    #[test]
    fn test_bootstrap_subsystems_initialize_successfully() {
        let mut terrain_types = TerrainTypesSubsystem::new();
        let mut terrain_roads = TerrainRoadsSubsystem::new();
        let mut global_language = GlobalLanguageSubsystem::new();
        let mut science_store = ScienceStoreSubsystem::new();
        let mut rank_info = RankInfoStoreSubsystem::new();
        let mut player_template = PlayerTemplateSubsystem::new();
        let mut fx_list = FXListSubsystem::new();
        let mut locomotor = LocomotorSubsystem::new();
        let mut object_creation_list = ObjectCreationListSubsystem::new();
        let mut build_assistant = BuildAssistantSubsystem::new();
        let mut meta_map = MetaMapSubsystem::new();
        let mut action_manager = ActionManagerSubsystem::new();
        let mut game_state_map = GameStateMapSubsystem::new();
        let mut game_state = GameStateSubsystem::new();
        let mut game_results_queue = GameResultsQueueSubsystem::new();

        assert!(terrain_types.init().is_ok());
        assert!(terrain_roads.init().is_ok());
        assert!(global_language.init().is_ok());
        assert!(science_store.init().is_ok());
        assert!(rank_info.init().is_ok());
        assert!(player_template.init().is_ok());
        assert!(fx_list.init().is_ok());
        assert!(locomotor.init().is_ok());
        assert!(object_creation_list.init().is_ok());
        assert!(build_assistant.init().is_ok());
        assert!(meta_map.init().is_ok());
        assert!(action_manager.init().is_ok());
        assert!(game_state_map.init().is_ok());
        assert!(game_state.init().is_ok());
        assert!(game_results_queue.init().is_ok());
    }

    #[test]
    fn test_resolve_save_directory_from_user_data_path() {
        let resolved = resolve_save_directory_from(Some("/tmp/custom-data"));
        assert_eq!(resolved, PathBuf::from("/tmp/custom-data").join("Save"));

        let fallback = resolve_save_directory_from(None);
        assert_eq!(fallback, PathBuf::from("UserData").join("Save"));
    }

    #[test]
    fn test_game_state_subsystem_init_and_reset_follow_cplusplus_lifecycle() {
        let mut subsystem = GameStateSubsystem::new();
        assert!(subsystem.init().is_ok());

        {
            let state = get_game_state();
            assert!(state.get_pristine_map_name().is_empty());
        }

        {
            let mut state = get_game_state();
            state.set_pristine_map_name("Maps/Lone Eagle/Lone Eagle.map".into());
        }

        assert!(subsystem.reset().is_ok());
        {
            let state = get_game_state();
            assert_eq!(state.get_pristine_map_name(), "Maps/Lone Eagle/Lone Eagle.map");
        }

        assert!(subsystem.init().is_ok());
        {
            let state = get_game_state();
            assert!(state.get_pristine_map_name().is_empty());
        }
    }

    #[test]
    fn test_game_results_queue_subsystem_lifecycle() {
        let mut subsystem = GameResultsQueueSubsystem::new();
        assert!(subsystem.queue_mut().dequeue().is_err());
        assert!(subsystem.init().is_ok());
        let mut victory = crate::game_logic::victory::VictorySummary::new();
        victory.mission_name = Some("Lifecycle".into());
        subsystem.queue_mut().enqueue(victory).unwrap();
        assert_eq!(subsystem.queue().len(), 1);
        assert!(subsystem.reset().is_ok());
        assert_eq!(subsystem.queue().len(), 1);
        assert!(!subsystem.queue().is_empty());
        assert_eq!(
            subsystem
                .queue()
                .peek()
                .unwrap()
                .unwrap()
                .mission_name
                .as_deref(),
            Some("Lifecycle")
        );
        assert!(subsystem.shutdown().is_ok());
        assert!(subsystem.queue_mut().dequeue().is_err());
        assert!(subsystem.init().is_ok());
        assert!(subsystem.queue().is_empty());
        subsystem
            .queue_mut()
            .enqueue(crate::game_logic::victory::VictorySummary::new())
            .unwrap();
        assert_eq!(subsystem.queue().len(), 1);
    }

    #[test]
    fn test_reset_all_runs_in_reverse_order() {
        use std::sync::{Arc, Mutex};

        struct ResetOrderSubsystem {
            name: &'static str,
            log: Arc<Mutex<Vec<&'static str>>>,
        }

        impl SubsystemInterface for ResetOrderSubsystem {
            fn name(&self) -> &'static str {
                self.name
            }

            fn init(&mut self) -> Result<()> {
                Ok(())
            }

            fn reset(&mut self) -> Result<()> {
                self.log
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(self.name);
                Ok(())
            }

            fn update(&mut self, _dt: f32) -> Result<()> {
                Ok(())
            }

            fn shutdown(&mut self) -> Result<()> {
                Ok(())
            }
        }

        let log = Arc::new(Mutex::new(Vec::new()));
        let mut manager = SubsystemManager::new();
        let _ = manager.add_subsystem(ResetOrderSubsystem {
            name: "First",
            log: log.clone(),
        });
        let _ = manager.add_subsystem(ResetOrderSubsystem {
            name: "Second",
            log: log.clone(),
        });
        let _ = manager.add_subsystem(ResetOrderSubsystem {
            name: "Third",
            log: log.clone(),
        });

        manager.reset_all().unwrap();

        assert_eq!(
            &*log.lock().unwrap_or_else(|e| e.into_inner()),
            &["Third", "Second", "First"]
        );
    }

    #[test]
    fn test_shutdown_all_runs_in_reverse_order() {
        use std::sync::{Arc, Mutex};

        struct ShutdownOrderSubsystem {
            name: &'static str,
            log: Arc<Mutex<Vec<&'static str>>>,
        }

        impl SubsystemInterface for ShutdownOrderSubsystem {
            fn name(&self) -> &'static str {
                self.name
            }

            fn init(&mut self) -> Result<()> {
                Ok(())
            }

            fn reset(&mut self) -> Result<()> {
                Ok(())
            }

            fn update(&mut self, _dt: f32) -> Result<()> {
                Ok(())
            }

            fn shutdown(&mut self) -> Result<()> {
                self.log
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(self.name);
                Ok(())
            }
        }

        let log = Arc::new(Mutex::new(Vec::new()));
        let mut manager = SubsystemManager::new();
        let _ = manager.add_subsystem(ShutdownOrderSubsystem {
            name: "First",
            log: log.clone(),
        });
        let _ = manager.add_subsystem(ShutdownOrderSubsystem {
            name: "Second",
            log: log.clone(),
        });
        let _ = manager.add_subsystem(ShutdownOrderSubsystem {
            name: "Third",
            log: log.clone(),
        });

        manager.shutdown_all().unwrap();

        assert_eq!(
            &*log.lock().unwrap_or_else(|e| e.into_inner()),
            &["Third", "Second", "First"]
        );
    }

    #[test]
    fn test_initialize_shell_ui_schemes_is_idempotent() {
        initialize_shell_ui_schemes();
        initialize_shell_ui_schemes();

        assert!(get_control_bar_scheme_manager().is_some());
        // Wave 2: the parallel Common ShellMenuScheme store was deleted;
        // GameClient's own ShellMenuSchemeManager (gui/shell/base/scheme.rs)
        // is the live retail INI discovery path.
    }

    #[test]
    fn drain_stop_clears_tracked_leftover_loop() {
        let mut audio = AudioManagerSubsystem::new();
        audio.track_looping_object_audio(7, "RaptorAfterburner".into(), 1001);
        audio.track_looping_object_audio(7, "WarFactoryAmbientLoop".into(), 1002);
        audio.queue_event(
            crate::game_logic::AudioEventRequest::new("RaptorAfterburner")
                .with_object(crate::game_logic::ObjectId(7))
                .stopping(),
        );
        audio.drain_and_dispatch_queued_audio(&mut Default::default());
        let left = audio
            .looping_object_audio
            .get(&7)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            left,
            vec![("WarFactoryAmbientLoop".to_string(), 1002)],
            "stop must remove only the named leftover loop"
        );
    }

    /// hq-8ppa0c: MilesAudioManager removePlayingAudio(name) by-name stop may
    /// only touch this session's receipts, never a same-name peer on the shared device.
    #[test]
    fn untracked_stop_by_name_leaves_same_name_peer_playing() {
        use game_engine::common::audio::{AudioEventRts, AudioManager};
        let mut device = AudioManager::new();
        for handle in [1001u32, 1002] {
            let mut event = AudioEventRts::with_event_name("SharedLoop");
            event.set_playing_handle(handle);
            device.test_insert_active_audio_event(event);
        }
        let device = std::sync::Arc::new(std::sync::Mutex::new(device));
        let mut audio = AudioManagerSubsystem::new();
        audio.bind_common_audio_device(device.clone());
        audio.common_audio_handles.push(1001);
        audio.stop_leftover_looping_audio(Some(9), "SharedLoop");
        let device = device.lock().unwrap();
        assert_eq!(device.active_event_count(), 1, "only the peer loop survives");
        assert!(device.active_event_loop_count(1001).is_none(), "own loop stops");
        assert!(device.active_event_loop_count(1002).is_some(), "peer loop survives");
    }

    /// An exact-object loop stop never falls back to canceling a same-name
    /// receipt tracked for another object when its own object is untracked.
    #[test]
    fn exact_object_loop_stop_never_cancels_untracked_object_peers() {
        use game_engine::common::audio::{AudioEventRts, AudioManager};
        let mut device = AudioManager::new();
        let mut event = AudioEventRts::with_event_name("SharedLoop");
        event.set_playing_handle(1001);
        device.test_insert_active_audio_event(event);
        let device = std::sync::Arc::new(std::sync::Mutex::new(device));
        let mut audio = AudioManagerSubsystem::new();
        audio.bind_common_audio_device(device.clone());
        audio.common_audio_handles.push(1001);
        audio.track_looping_object_audio(7, "SharedLoop".into(), 1001);

        audio.queue_event(
            crate::game_logic::AudioEventRequest::new("SharedLoop")
                .with_object(crate::game_logic::ObjectId(8))
                .stopping_object_loop(),
        );
        audio.drain_and_dispatch_queued_audio(&mut Default::default());
        {
            let device = device.lock().unwrap();
            assert_eq!(
                device.active_event_count(),
                1,
                "untracked object stop must not fall back to the name"
            );
            assert!(
                device.active_event_loop_count(1001).is_some(),
                "object 7 loop survives the unrelated stop"
            );
        }
        assert!(audio.looping_object_audio.contains_key(&7));

        audio.queue_event(
            crate::game_logic::AudioEventRequest::new("SharedLoop")
                .with_object(crate::game_logic::ObjectId(7))
                .stopping_object_loop(),
        );
        audio.drain_and_dispatch_queued_audio(&mut Default::default());
        let device = device.lock().unwrap();
        assert_eq!(
            device.active_event_count(),
            0,
            "exact object stop drains its tracked loop"
        );
        assert!(device.active_event_loop_count(1001).is_none());
        drop(device);
        assert!(audio.looping_object_audio.get(&7).is_none());
    }

    #[test]
    fn leftover_live_muted_drain_does_not_need_sound_table() {
        // C++ Miles is the only backend. When leftover TheAudio is constructed,
        // AHSV_MUTED / AHSV_NOT_FOR_LOCAL / missing info stay silent — no rodio.
        if !crate::assets::audio::leftover_the_audio_is_live() {
            return;
        }
        let mut audio = AudioManagerSubsystem::new();
        audio.queue_event(
            crate::game_logic::AudioEventRequest::new("DefinitelyNotARealAudioEvent_hq_9cfvs")
                .with_object(crate::game_logic::ObjectId(7))
                .with_position(glam::Vec3::new(10.0, 4.0, 20.0)),
        );
        audio.drain_and_dispatch_queued_audio(&mut Default::default());
        assert!(
            audio.sound_effects_table.is_none(),
            "leftover-muted drain must not require the rodio SoundEffectsTable"
        );
    }

    #[test]
    fn set_paused_calls_leftover_the_game_logic_set_game_paused() {
        // C++ GameLogic::setGamePaused → TheAudio.pauseAudio / resumeAudio
        // via leftover TheGameLogic::set_game_paused.
        let prev = gamelogic::helpers::TheGameLogic::is_game_paused();
        gamelogic::helpers::TheGameLogic::set_game_paused(false, true);
        let mut logic = crate::game_logic::GameLogic::new();
        logic.set_paused(true);
        assert!(logic.is_paused());
        assert!(
            gamelogic::helpers::TheGameLogic::is_game_paused(),
            "live pause must latch leftover TheGameLogic (and thus TheAudio.pauseAudio)"
        );
        logic.set_paused(false);
        assert!(!logic.is_paused());
        assert!(!gamelogic::helpers::TheGameLogic::is_game_paused());
        gamelogic::helpers::TheGameLogic::set_game_paused(prev, true);
    }
}
