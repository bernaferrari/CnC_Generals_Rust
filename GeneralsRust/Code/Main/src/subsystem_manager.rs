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
use log::{debug, info, warn};
use std::any::Any;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use ww3d_engine::FrameTiming;

mod audio;
mod manager;
#[cfg(test)]
mod tests;

pub use self::audio::AudioManagerSubsystem;
pub use self::manager::{SubsystemHandle, SubsystemManager, SubsystemStats};
pub(crate) use self::manager::ApplicationServices;
#[cfg(feature = "game_client")]
pub(crate) use self::manager::{
    ReceivingClientPhaseDriver, ReceivingClientUpdateCursor, ReceivingClientUpdateProgress,
};

/// Subsystem interface trait - matches C++ SubsystemInterface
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
    pub(super) startup_archives: Vec<ArchiveImage>,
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
    pub(super) fn produce_common_filesystem_plan(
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
    pub(super) fn admit_common_filesystem_plan(&self, prepared: FileSystem) -> Result<()> {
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

    pub(super) fn complete_initialization_after_common_mount(&mut self) -> Result<()> {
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
    pub(super) user_data_root: Option<PathBuf>,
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
    pub(super) fn with_user_data_root(root: Option<&std::path::Path>) -> Self {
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
    pub(super) fn update_receiving_client(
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
