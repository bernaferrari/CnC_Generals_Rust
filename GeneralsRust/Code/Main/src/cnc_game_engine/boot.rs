#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use game_engine::common::ini::ini_game_data::LightingContentRules;
use game_engine::common::ini::ini_game_lod::{GameLODManager, StaticGameLODLevel};

type StartupAssets = Mutex<crate::assets::manager::AssetManager>;

/// Millisecond timer for the otherwise silent constructor path before the
/// loading-state bootstage transitions exist.  Drop logging is intentional:
/// a failed `?` still leaves one ordered timing line at the abandonment point.
pub(super) struct BootStageTimer {
    label: &'static str,
    started_at: Instant,
    log_on_drop: bool,
}

impl BootStageTimer {
    pub(super) fn start(label: &'static str) -> Self {
        Self {
            label,
            started_at: Instant::now(),
            log_on_drop: true,
        }
    }

    fn write_log(&self, elapsed: Duration, outcome: &str) {
        info!(
            "⏱️ bootstage {} {} in {:.2}ms",
            self.label,
            outcome,
            elapsed.as_secs_f64() * 1000.0
        );
    }

    pub(super) fn finish(mut self) -> Duration {
        self.log_on_drop = false;
        let elapsed = self.started_at.elapsed();
        self.write_log(elapsed, "completed");
        elapsed
    }
}

impl Drop for BootStageTimer {
    fn drop(&mut self) {
        if self.log_on_drop {
            self.write_log(self.started_at.elapsed(), "abandoned");
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct StartupHeadlessWw3dWorker {
    join_handle: std::thread::JoinHandle<
        Result<(ww3d_engine::SharedEngine, Duration), String>,
    >,
}

#[cfg(target_arch = "wasm32")]
pub(super) struct StartupHeadlessWw3dWorker;

#[cfg(not(target_arch = "wasm32"))]
pub(super) struct StartupPrewarmWorkers {
    pub(super) headless_ww3d: Option<StartupHeadlessWw3dWorker>,
    pub(super) audio_sink: Option<
        std::thread::JoinHandle<Option<std::sync::Arc<rodio::MixerDeviceSink>>>,
    >,
}

#[cfg(target_arch = "wasm32")]
pub(super) struct StartupPrewarmWorkers;

#[cfg(not(target_arch = "wasm32"))]
fn spawn_startup_headless_ww3d_worker(
    engine_config: EngineConfig,
) -> StartupHeadlessWw3dWorker {
    let join_handle = std::thread::spawn(move || {
        let started_at = Instant::now();
        match ww3d_engine::init_headless_blocking(engine_config) {
            Ok(engine) => {
                let elapsed = started_at.elapsed();
                info!(
                    "⏱️ bootstage ww3d.headless_device_worker completed in {:.2}ms",
                    elapsed.as_secs_f64() * 1000.0
                );
                Ok((engine, elapsed))
            }
            Err(error) => Err(format!("{error:?}")),
        }
    });
    StartupHeadlessWw3dWorker { join_handle }
}

#[cfg(not(target_arch = "wasm32"))]
fn join_startup_headless_ww3d_worker(
    worker: StartupHeadlessWw3dWorker,
) -> Result<ww3d_engine::SharedEngine, String> {
    let join_started = Instant::now();
    let produced = worker
        .join_handle
        .join()
        .map_err(|_| "headless WW3D worker panicked".to_string())?;
    let join_wait = join_started.elapsed();
    let (engine, worker_elapsed) = produced?;
    info!(
        "⏱️ bootstage ww3d.headless_device_join completed in {:.2}ms (worker {:.2}ms)",
        join_wait.as_secs_f64() * 1000.0,
        worker_elapsed.as_secs_f64() * 1000.0
    );
    Ok(engine)
}

struct StartupTerrainLod {
    level: StaticGameLODLevel,
    use_trees: bool,
    max_edges: i32,
    max_opaque_edges: i32,
    fade_delay: i32,
}

impl StartupTerrainLod {
    fn capture(lod: &GameLODManager, use_trees: bool) -> Self {
        let level = lod.get_static_lod_level();
        // GameLOD init snapshots authored GameData tracks into Custom before Options.
        let index = level.to_index().unwrap_or(StaticGameLODLevel::Custom as usize);
        let preset = &lod.static_game_lod_info[index];
        Self {
            level,
            use_trees,
            max_edges: preset.max_tank_track_edges,
            max_opaque_edges: preset.max_tank_track_opaque_edges,
            fade_delay: preset.max_tank_track_fade_delay,
        }
    }

    fn admit(self, world: &mut GameLogic, mut rules: LightingContentRules) {
        rules.terrain_tracks.max_tank_track_edges = self.max_edges;
        rules.terrain_tracks.max_tank_track_opaque_edges = self.max_opaque_edges;
        rules.terrain_tracks.max_tank_track_fade_delay = self.fade_delay;
        world.admit_lighting_rules_base(rules);
        world.admit_static_lod_level(Some(self.level));
        world.admit_map_tree_setting(self.use_trees);
    }
}

impl CnCGameEngine {
    fn load_map_victory_rule_sources(
        assets: &StartupAssets,
    ) -> Result<Vec<(&'static str, String)>, String> {
        const SOURCES: [&str; 2] = ["Data/INI/MapVictoryRules.ini", "INI/MapVictoryRules.ini"];
        let mut ordered = Vec::new();
        for path in SOURCES {
            match Self::load_startup_ini_texts(&[path], Some(assets)) {
                Ok(mut sources) => ordered.append(&mut sources),
                // The previous loose-file loader warned and continued when an
                // individual rule file could not be read or decoded. Keep that
                // tolerance while allowing archive/asset-owner failures through.
                Err(error) if error.starts_with(&format!("{path}:")) => {
                    warn!("Skipping unreadable map victory rules {path}: {error}");
                }
                Err(error) => return Err(error),
            }
        }
        Ok(ordered)
    }

    /// Called after this application's mapped images have been admitted.
    /// GameData texts are the already captured default/retail/debug startup order.
    pub(super) fn load_presentation_definitions(
        game_data: &[(&str, String)],
        image_exists: &dyn Fn(&str) -> bool,
        assets: &StartupAssets,
    ) -> Result<crate::game_logic::presentation_definitions::PresentationDefinitions, String> {
        // Original GameAudio::init loads MiscAudio.ini; Anim2DCollection::init
        // loads Animation2D.ini. No runtime global collection is consulted.
        let misc = Self::load_startup_ini_texts(&["Data/INI/MiscAudio.ini"], Some(assets))?;
        #[cfg(feature = "game_client")]
        let animations =
            Self::load_startup_ini_texts(&["Data/INI/Animation2D.ini"], Some(assets))?;
        #[cfg(not(feature = "game_client"))]
        let animations = Vec::new(); // No native Anim2D collection in this configuration.
        crate::game_logic::presentation_definitions::PresentationDefinitions::from_ordered_sources(
            game_data,
            &misc,
            &animations,
            image_exists,
        )
    }
    /// One application-boundary loose-file/archive resolver; constructors
    /// consume private parsed content and never select ambient game data.
    pub(crate) fn load_startup_game_data_texts(
        assets: Option<&StartupAssets>,
    ) -> Result<Vec<(&'static str, String)>, String> {
        Self::load_startup_game_data_with_images(assets, &[])
    }

    pub(super) fn load_startup_game_data_with_images(
        assets: Option<&StartupAssets>,
        archive_images: &[crate::assets::archive::ArchiveImage],
    ) -> Result<Vec<(&'static str, String)>, String> {
        let mut paths = vec!["Data/INI/Default/GameData.ini", "Data/INI/GameData.ini"];
        #[cfg(any(debug_assertions, feature = "internal"))]
        paths.push("Data/INI/GameDataDebug.ini");
        Self::load_startup_ini_texts_with_images(&paths, assets, archive_images)
    }
    pub(super) fn load_production_energy_baseline(
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_game_data::ProductionEnergyRules, String> {
        let mut rules = game_engine::common::ini::ini_game_data::ProductionEnergyRules::default();
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
        }
        Ok(rules)
    }
    /// GameEngine.cpp initializes GlobalData before parsing `-mod`; consume
    /// the captured startup GameData sources rather than later archive mounts.
    pub(super) fn load_power_bar_baseline(
        sources: &[(&str, String)],
    ) -> Result<game_engine::common::ini::ini_game_data::PowerBarRules, String> {
        let mut rules = game_engine::common::ini::ini_game_data::PowerBarRules::default();
        for (path, text) in sources {
            rules = rules
                .overlay_ini_text(text)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        Ok(rules)
    }
    pub(super) fn load_application_terrain_definitions(
        assets: &StartupAssets,
    ) -> Result<Arc<game_engine::common::ini::ini_terrain::TerrainTypes>, String> {
        let sources = Self::load_startup_ini_texts(
            &["Data/INI/Default/Terrain.ini", "Data/INI/Terrain.ini"],
            Some(assets),
        )?;
        crate::game_logic::terrain_definitions::parse_application_terrain_sources(&sources)
    }

    pub(super) fn load_application_road_definitions(
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_road::TerrainRoadCollection, String> {
        let sources = Self::load_startup_ini_texts(
            &["Data/INI/Default/Roads.ini", "Data/INI/Roads.ini"],
            Some(assets),
        )?;
        crate::game_logic::terrain_definitions::parse_application_road_sources(&sources)
    }

    pub(super) fn load_body_damage_baseline(
        assets: &StartupAssets,
    ) -> Result<crate::game_logic::body_damage_rules::BodyDamagePolicy, String> {
        use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
        let mut rules = BodyDamageRules::default();
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        Ok(BodyDamagePolicy::Receiving(rules))
    }
    pub(super) fn load_lighting_rules_baseline(
        raw_args: &[String],
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_game_data::LightingContentRules, String> {
        let mut rules = game_engine::common::ini::ini_game_data::LightingContentRules::default();
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        for (path, text) in Self::load_startup_ini_texts(
            &["Data/INI/Default/Water.ini", "Data/INI/Water.ini"],
            Some(assets),
        )?
        {
            rules.water_definitions = rules
                .water_definitions
                .overlay_ini_text(&text, game_engine::common::ini::INILoadType::Overwrite)
                .map_err(|error| format!("{path}: {error}"))?;
        }
        let mut cli = game_engine::common::command_line::WritableGlobalData::default();
        Self::apply_ordered_startup_overrides_from_raw_args(
            raw_args,
            &mut cli,
            Self::allow_debug_startup_flags(),
        );
        rules.show_client_physics &= cli.show_client_physics;
        Ok(rules)
    }

    pub(super) fn load_physics_rules_baseline(
        assets: &StartupAssets,
    ) -> Result<game_engine::common::ini::ini_game_data::PhysicsContentRules, String> {
        let mut rules =
            game_engine::common::ini::ini_game_data::PhysicsContentRules::from_global_data(
                &game_engine::common::global_data::GlobalData::default(),
            );
        for (path, text) in Self::load_startup_game_data_texts(Some(assets))? {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
        }
        rules.validate()
    }

    pub(super) fn load_camera_rules_baseline(
        sources: Vec<(&'static str, String)>,
        user_data_root: &Path,
    ) -> Result<
        (
            game_engine::common::ini::ini_game_data::CameraContentRules,
            game_engine::common::ini::ini_game_data::CameraClipRules,
            game_engine::common::ini::ini_game_data::CameraShakeRules,
            game_engine::common::ini::ini_game_data::CameraMovementRules,
            game_engine::common::ini::ini_game_data::CameraInputRules,
            std::path::PathBuf,
            bool,
        ),
        String,
    > {
        let mut rules = game_engine::common::ini::ini_game_data::CameraContentRules::default();
        let mut clip = game_engine::common::ini::ini_game_data::CameraClipRules::default();
        let mut shake = game_engine::common::ini::ini_game_data::CameraShakeRules::default();
        let mut movement = game_engine::common::ini::ini_game_data::CameraMovementRules::default();
        let mut input = game_engine::common::ini::ini_game_data::CameraInputRules::default();
        let (_, replay_fast_forward) = crate::config::GlobalData::startup_options_from_texts(
            &sources
                .iter()
                .map(|(_, text)| text.clone())
                .collect::<Vec<_>>(),
            Some(user_data_root),
        )
        .map_err(|e| e.to_string())?;
        let options_path = user_data_root.join("Options.ini");
        for (path, text) in sources {
            rules = rules
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            clip = clip
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            shake = shake
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            input = input
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
            movement = movement
                .overlay_ini_text(&text)
                .map_err(|err| format!("{path}: {err}"))?;
        }
        Ok((
            rules.validate()?,
            clip,
            shake.validate()?,
            movement,
            input,
            options_path,
            replay_fast_forward,
        ))
    }

    pub(super) fn admit_camera_movement_startup_switches(
        mut rules: game_engine::common::ini::ini_game_data::CameraMovementRules,
        raw_args: &[String],
        allow_debug_flags: bool,
    ) -> game_engine::common::ini::ini_game_data::CameraMovementRules {
        let mut camera_cli = game_engine::common::command_line::WritableGlobalData::default();
        Self::apply_ordered_startup_overrides_from_raw_args(
            raw_args,
            &mut camera_cli,
            allow_debug_flags,
        );
        if camera_cli.disable_camera_movement {
            rules.disable_camera_movement = true;
        }
        rules
    }

    pub async fn new(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
    ) -> Result<Self> {
        let window = window.into_host_window();
        let prewarmed =
            Self::start_prewarmed_startup_workers(&window, command_line.as_ref());
        let startup_sources = Self::load_startup_game_data_texts(None)
            .map_err(anyhow::Error::msg)?;
        let application_paths = crate::config::startup_paths::StartupUserData::admit(
            &startup_sources
                .iter()
                .map(|(_, text)| text.clone())
                .collect::<Vec<_>>(),
            &command_line,
        )?;
        Self::new_with_startup(
            window,
            command_line,
            startup_sources,
            application_paths,
            application_services,
            &[],
            None,
            Some(prewarmed),
        )
        .await
    }

    /// Boot one engine of a multi-instance host: headless, rendering on the
    /// host's shared device into this engine's own off-screen target.
    pub(super) async fn new_for_instance(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        startup_sources: Vec<(&'static str, String)>,
        application_paths: crate::config::startup_paths::StartupUserData,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
        host_gpu: ww3d_engine::HostGpu,
    ) -> Result<Self> {
        let window = window.into_host_window();
        Self::new_with_startup(
            window,
            command_line,
            startup_sources,
            application_paths,
            application_services,
            &[],
            Some(host_gpu),
            None,
        )
        .await
    }

    pub(super) async fn new_for_application(
        window: impl IntoHostWindow,
        command_line: Arc<CommandLineArgs>,
        startup_sources: Vec<(&'static str, String)>,
        application_paths: crate::config::startup_paths::StartupUserData,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
        archive_images: &[crate::assets::archive::ArchiveImage],
        prewarmed_workers: Option<StartupPrewarmWorkers>,
    ) -> Result<Self> {
        let window = window.into_host_window();
        Self::new_with_startup(
            window,
            command_line,
            startup_sources,
            application_paths,
            application_services,
            archive_images,
            None,
            prewarmed_workers,
        )
        .await
    }

    /// Start headless GPU discovery and audio output device opening before the
    /// serial startup GameData scan. Each worker is joined at its original
    /// construction point so observable initialization order is unchanged.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn start_prewarmed_startup_workers(
        window: &Arc<HostWindow>,
        command_line: &CommandLineArgs,
    ) -> StartupPrewarmWorkers {
        let headless_ww3d = if window.uses_offscreen_target() || RuntimeHostBridge::is_headless_mode(command_line) {
            let (logical_w, logical_h) = super::types::logical_window_extent_for_mode(window, true);
            let target = winit::dpi::PhysicalSize::new(logical_w, logical_h);
            let mut engine_config = EngineConfig::default();
            engine_config.width = target.width.max(1);
            engine_config.height = target.height.max(1);
            Some(spawn_startup_headless_ww3d_worker(engine_config))
        } else {
            None
        };
        let no_audio = command_line.no_audio && Self::allow_debug_startup_flags();
        let audio_sink = if !no_audio {
            Some(game_engine::common::audio::game_audio::spawn_rodio_default_sink_prewarm())
        } else {
            None
        };
        StartupPrewarmWorkers {
            headless_ww3d,
            audio_sink,
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(super) fn start_prewarmed_startup_workers(
        _window: &Arc<HostWindow>,
        _command_line: &CommandLineArgs,
    ) -> StartupPrewarmWorkers {
        StartupPrewarmWorkers
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn init_startup_headless_ww3d(
        worker: Option<StartupHeadlessWw3dWorker>,
        engine_config: EngineConfig,
    ) -> Result<ww3d_engine::SharedEngine, String> {
        if let Some(worker) = worker {
            return join_startup_headless_ww3d_worker(worker);
        }
        ww3d_engine::init_headless(engine_config)
            .await
            .map_err(|error| format!("{error:?}"))
    }

    #[cfg(target_arch = "wasm32")]
    async fn init_startup_headless_ww3d(
        _worker: Option<StartupHeadlessWw3dWorker>,
        engine_config: EngineConfig,
    ) -> Result<ww3d_engine::SharedEngine, String> {
        ww3d_engine::init_headless(engine_config)
            .await
            .map_err(|error| format!("{error:?}"))
    }

    async fn new_with_startup(
        window: Arc<HostWindow>,
        command_line: Arc<CommandLineArgs>,
        startup_sources: Vec<(&'static str, String)>,
        application_paths: crate::config::startup_paths::StartupUserData,
        application_services: &mut crate::subsystem_manager::ApplicationServices,
        archive_images: &[crate::assets::archive::ArchiveImage],
        host_gpu: Option<ww3d_engine::HostGpu>,
        prewarmed_workers: Option<StartupPrewarmWorkers>,
    ) -> Result<Self> {
        let mut command_line = command_line;
        if host_gpu.is_none() && !RuntimeHostBridge::is_headless_mode(&command_line) {
            crate::config::mod_selection::ModSelection::apply(
                application_paths.root(), Arc::make_mut(&mut command_line),
            );
        }
        let total_timer = InitTimer::new("🎮 Engine initialization");
        info!("🎮 Initializing Command & Conquer Generals Zero Hour Game Engine");
        info!("📋 Starting subsystem initialization sequence...");

        let debug_overlay = command_line.wants_debug_overlay();
        let no_audio_command_line = command_line.no_audio && Self::allow_debug_startup_flags();
        if no_audio_command_line {
            info!("🔇 Audio disabled via -noaudio");
        }
        if command_line.quick_start {
            info!("⚡ QuickStart enabled: skipping intro sequences (handled by SAGE runtime).");
        }

        let runtime_host_headless = host_gpu.is_some()
            || RuntimeHostBridge::is_headless_mode(command_line.as_ref());
        let runtime_host_active =
            RuntimeHostBridge::is_runtime_host_requested(command_line.as_ref());
        let (logical_w, logical_h) =
            super::types::logical_window_extent_for_mode(&window, runtime_host_headless);
        let size = winit::dpi::LogicalSize::new(logical_w, logical_h);
        let mut engine_config = EngineConfig::default();
        let target = if runtime_host_headless {
            // Offscreen captures and multi-instance tiles have a fixed requested extent.
            winit::dpi::PhysicalSize::new(logical_w, logical_h)
        } else {
            window.inner_size()
        };
        engine_config.width = target.width.max(1);
        engine_config.height = target.height.max(1);

        // Headless device creation is pure GPU-driver work and has no dependency
        // on user data, archives, or subsystem state.  Run it beside the CPU/IO
        // preamble and join it at the old WW3D construction point.  This is
        // deliberately skipped when a HostGpu is supplied (multi-instance boot)
        // or when windowed rendering needs the real surface.
        #[cfg(not(target_arch = "wasm32"))]
        let (prewarmed_headless_ww3d, mut prewarmed_audio_sink) = match prewarmed_workers {
            Some(workers) => (workers.headless_ww3d, workers.audio_sink),
            None => (None, None),
        };
        #[cfg(not(target_arch = "wasm32"))]
        let startup_headless_ww3d_worker = if (runtime_host_headless || window.uses_offscreen_target()) && host_gpu.is_none() {
            prewarmed_headless_ww3d
                .or_else(|| Some(spawn_startup_headless_ww3d_worker(engine_config.clone())))
        } else {
            None
        };
        #[cfg(not(target_arch = "wasm32"))]
        if prewarmed_audio_sink.is_none() && !no_audio_command_line {
            prewarmed_audio_sink = Some(
                game_engine::common::audio::game_audio::spawn_rodio_default_sink_prewarm(),
            );
        }
        #[cfg(target_arch = "wasm32")]
        let startup_headless_ww3d_worker: Option<StartupHeadlessWw3dWorker> = None;

        // Bind the application owner before publishing compatibility paths or
        // registering any subsystem; later engines must use this same root.
        let user_data_timer = BootStageTimer::start("boot.user_data_root_admission");
        application_services.admit_user_data_root(application_paths.root())?;
        user_data_timer.finish();

        // GameLogic ambient TLS hooks must exist before ObjectCreationListStore
        // (and later subsystems) / early WeaponStore init touch WorldServices.
        // ensure_world_ambient installs a bootstrap bag (also publishes its
        // CommonServices for NameKey); the match-owned bag replaces it later.
        let world_ambient_timer = BootStageTimer::start("boot.world_ambient_publish");
        crate::game_logic::ensure_world_ambient();
        world_ambient_timer.finish();
        let application_channels = Arc::clone(
            &gamelogic::system::engine_stores::active_services().common().application,
        );

        // Publish that accepted root around callbacks that still read common preferences.
        let subsystem_registration_timer = BootStageTimer::start("boot.subsystem_registration");
        let mut subsystem_manager = crate::subsystem_manager::SubsystemManager::new();
        subsystem_registration_timer.finish();
        let subsystem_init_timer = BootStageTimer::start("boot.subsystem_manager_initialize");
        application_paths
            .initialize_with_admitted_paths(|| {
                subsystem_manager
                    .initialize_for_user_data(
                        Some(application_paths.root()),
                        application_services,
                        archive_images,
                    )
            })
            .map_err(|err| warn!("Subsystem manager initialization failed: {err}"))
            .ok();
        subsystem_init_timer.finish();

        let command_line_timer = BootStageTimer::start("boot.command_line_overrides");
        Self::apply_command_line_overrides(&command_line);
        command_line_timer.finish();

        // Profile discovery deliberately uses the base UserDataLeafName. Once
        // the profile is fixed, load the selected GameData for the simulation,
        // and keep the same mount for early definitions such as Eva.ini.
        let selected_mod = command_line.mod_dir.as_deref()
            .or(command_line.mod_big.as_deref()).map(std::path::Path::new);
        let startup_sources = if let Some(path) = selected_mod {
            crate::assets::archive::init_archive_file_system_with_images(archive_images)?;
            let archive = crate::assets::archive::get_archive_file_system()
                .ok_or_else(|| anyhow::anyhow!("Startup archive unavailable for selected mod"))?;
            let mounted = archive.lock().unwrap_or_else(|err| err.into_inner()).mount_selected_mod(path);
            match mounted {
                Ok(()) => {
                    application_channels.file_system.lock()
                        .map_err(|_| anyhow::anyhow!("Common filesystem unavailable for mod"))?
                        .mount_user_mod(path)?;
                    Self::load_startup_game_data_with_images(None, archive_images)
                        .map_err(anyhow::Error::msg)?
                }
                Err(error) => {
                    warn!("Could not mount mod '{}': {error}. Using base data.", path.display());
                    startup_sources
                }
            }
        } else {
            startup_sources
        };

        // C++ GameEngine::init (GameEngine.cpp:360-361): TheGameLODManager
        // after parseCommandLine, before Water/Weather INI. init() loads
        // GameLOD.ini + GameLODPresets.ini, applies Options.ini, then
        // setStaticLODLevel. Live execute cap reads the resulting
        // GlobalData.writable.frames_per_second_limit / use_fps_limit
        // (GameEngine.cpp:535 setFramesPerSecondLimit).
        let game_lod_timer = BootStageTimer::start("boot.game_lod_presets_options");
        game_engine::common::game_lod::load_game_lod_ini_presets_and_options();
        game_lod_timer.finish();
        // GameEngine::init sets m_maxFPS from the now-admitted application
        // defaults. Capture them as this engine's immutable baseline before
        // its startup worker or any later session can mutate compatibility data.
        let lod_capture_timer = BootStageTimer::start("boot.game_lod_capture");
        let (fps_configured_rate, fps_configured_enabled, startup_use_trees) = {
            let global = game_engine::common::global_data::read();
            (
                global.writable.frames_per_second_limit,
                global.writable.use_fps_limit,
                global.use_trees,
            )
        };
        let startup_terrain_lod = StartupTerrainLod::capture(
            &gamelogic::system::engine_stores::active_services().common().ini.game_lod.read(),
            startup_use_trees,
        );
        lod_capture_timer.finish();
        // C++ GameEngine::init createAudioManager / TheAudio (GameEngine.cpp:410).
        // This is one of the largest formerly silent blocks: AudioManager::init,
        // rodio device/output setup, and the ordered AudioSettings/Music/
        // SoundEffects/Speech/Voice/MiscAudio INI chain all occur inside.
        let native_audio_timer = BootStageTimer::start("boot.native_audio_initialize");
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(worker) = prewarmed_audio_sink.take() {
            if let Ok(sink) = worker.join() {
                game_engine::common::audio::game_audio::install_prewarmed_rodio_sink(sink);
            }
        }
        let native_audio_device =
            game_engine::common::audio::game_audio::initialize_global_audio_manager();
        native_audio_timer.finish();

        let audio_binding_timer = BootStageTimer::start("boot.audio_binding");
        if let Some(audio) = subsystem_manager.get_mut::<AudioManagerSubsystem>() {
            audio.bind_common_audio_device(std::sync::Arc::clone(&native_audio_device));
        }
        #[cfg(feature = "game_client")]
        let audio_instance = subsystem_manager
            .get::<AudioManagerSubsystem>()
            .map(|audio| audio.audio_instance().clone())
            .unwrap_or_default();
        #[cfg(feature = "game_client")]
        let menu_audio = {
            let mut owner = super::menu_audio::NativeMenuAudioService::default();
            owner.bind_instance(std::sync::Arc::clone(&native_audio_device), audio_instance.clone());
            owner
        };
        audio_binding_timer.finish();

        // C++ Eva::init loads these definitions before they are used. Each
        // application admits its own source into its own mutable speaker.
        #[cfg(feature = "game_client")]
        let eva_speaker = {
            let eva_timer = BootStageTimer::start("boot.eva_ini_load_parse");
            let result = match Self::load_startup_ini_texts_with_images(
                &["Data/INI/Eva.ini"],
                None,
                archive_images,
            ) {
                Ok(sources) if sources.is_empty() => {
                    warn!("Eva.ini is unavailable at startup");
                    game_client::eva::Eva::new()
                }
                Ok(sources) => match game_client::eva::Eva::from_ordered_ini_sources(
                    sources.iter().map(|(_, source)| source.as_str()),
                ) {
                    Ok(speaker) => speaker,
                    Err(error) => {
                        warn!("Eva.ini load failed: {error}");
                        game_client::eva::Eva::new()
                    }
                },
                Err(error) => {
                    warn!("Eva.ini load failed: {error}");
                    game_client::eva::Eva::new()
                }
            };
            eva_timer.finish();
            result
        };

        let audio_flags_timer = BootStageTimer::start("boot.audio_channel_flags");
        Self::apply_startup_audio_channel_flags(&mut subsystem_manager);
        audio_flags_timer.finish();
        // C++ parity: initialize startup RNG stream during engine init.
        let random_init_timer = BootStageTimer::start("boot.random_init");
        game_engine::common::random_value::init_random();
        random_init_timer.finish();
        let duplicate_probe_timer = BootStageTimer::start("boot.duplicate_inizh_probe");
        Self::remove_legacy_duplicate_inizh_big_best_effort();
        duplicate_probe_timer.finish();

        let save_system_timer = BootStageTimer::start("boot.save_load_system_initialize");
        application_services
            .initialize_save_load_system(application_paths.root())
            .map_err(|err| warn!("Game state system init failed: {err}"))
            .ok();
        save_system_timer.finish();

        // Campaign metadata and progress follow the receiving engine and root.
        let campaign_timer = BootStageTimer::start("boot.campaign_manager_initialize");
        let mut campaign_manager = crate::save_load::CampaignManager::with_campaign_directory(
            application_paths.root().join("Save/Campaign"),
        );
        campaign_manager
            .init()
            .map_err(|error| warn!("Campaign manager initialization failed: {error}"))
            .ok();
        campaign_timer.finish();

        // Subsystems are initialized on this engine-owned manager, in source order.
        if subsystem_manager.is_initialized() {
            info!("✅ Core subsystems initialized");
        } else {
            warn!("Subsystem manager available but not initialized");
        }

        let ww3d_timer = BootStageTimer::start("boot.ww3d_engine_initialize");
        let ww3d = if let Some(host) = host_gpu.as_ref() {
            ww3d_engine::init_headless_on(engine_config, host).map_err(|err| {
                anyhow::anyhow!("Failed to initialize WW3D instance engine: {err:?}")
            })?
        } else if runtime_host_headless || window.uses_offscreen_target() {
            Self::init_startup_headless_ww3d(startup_headless_ww3d_worker, engine_config)
                .await
                .map_err(|err| anyhow::anyhow!("Failed to initialize WW3D headless engine: {err}"))?
        } else {
            ww3d_engine::init_with_window(window.clone(), engine_config)
                .await
                .map_err(|err| anyhow::anyhow!("Failed to initialize WW3D engine: {err:?}"))?
        };
        ww3d_timer.finish();

        // Initialize C++ SAGE equivalent graphics system
        info!("🎨 Initializing GraphicsSystem (C++ SAGE equivalent)...");
        let graphics_timer = InitTimer::new("✅ GraphicsSystem initialized");
        let (device, queue, color_format, depth_format) = {
            let mut eng = ww3d.lock();
            if command_line.has_option("novsync") {
                eng.set_swap_interval(0);
            }
            (
                eng.device(),
                eng.queue(),
                eng.color_format(),
                eng.depth_format(),
            )
        };
        let graphics_system = GraphicsSystem::new(device, queue, color_format, depth_format)?;
        graphics_timer.finish();

        // Initialize render pipeline
        info!("🔧 Initializing RenderPipeline (C++ SAGE equivalent)...");
        let pipeline_timer = InitTimer::new("✅ RenderPipeline initialized");
        let mut render_pipeline = RenderPipeline::initialize(ww3d.clone(), &graphics_system)?;
        pipeline_timer.finish();
        let render_interpolation = command_line.has_option("interpolate");
        render_pipeline.set_render_interpolation_enabled(render_interpolation);
        if render_interpolation {
            info!("Render interpolation enabled (-interpolate): unit transforms blend between 30Hz logic frames");
        }

        // C++ parity: BIG archives MUST be initialized BEFORE asset manager so textures/INI can be read
        info!("📦 Initializing BIG archive file system...");
        let big_archive_timer = BootStageTimer::start("boot.big_archive_initialize");
        if let Err(err) = crate::assets::archive::init_archive_file_system_with_images(archive_images) {
            warn!(
                "BIG archive file system init failed: {err}. Continuing without archive support."
            );
        }
        big_archive_timer.finish();

        // Host combat WeaponStore: guarantee init even if asset manager init fails.
        // (AssetManager also inits this; this is a hard early guarantee for create_object.)
        // Note: Common ini_weapon store (filled later from archives) is separate;
        // host create_object binds via gamelogic WeaponStore — see weapon_bootstrap.
        let weapon_seed_timer = BootStageTimer::start("boot.host_weapon_seed");
        if let Err(e) = gamelogic::initialize_weapon_store() {
            warn!("Early WeaponStore init failed (will retry via assets): {e}");
        }
        let seeded = crate::game_logic::ensure_host_weapon_store();
        weapon_seed_timer.finish();
        if seeded > 0 {
            info!(
                "Early host WeaponStore bootstrap registered {} templates (archive load may add more)",
                seeded
            );
        }

        // C++ parity: initialize the asset manager during engine setup so startup loading
        // can reuse the live archive/definition caches immediately.
        info!("🎨 Initializing C&C Asset Manager during engine setup...");
        let asset_timer = BootStageTimer::start("boot.asset_manager_initialize");
        let (receiving_object_sources, application_assets) =
            crate::assets::manager::init_asset_manager_with_sources(
                graphics_system.device_arc().as_ref(),
                graphics_system.queue_arc().as_ref(),
                archive_images,
                selected_mod,
                |manager| {
                    super::object_ini_boot::capture_receiving_object_sources(
                        manager,
                        &Self::startup_ini_disk_roots(),
                    )
                    .map_err(anyhow::Error::msg)
                },
            )
            .await?;
        let asset_duration = asset_timer.finish();

        let startup_music_timer = BootStageTimer::start("boot.startup_music_definitions");
        if let Err(error) = Self::load_startup_music_definitions(
            &application_assets,
            &native_audio_device,
            application_paths.root(),
        ) {
            warn!("Startup music definitions unavailable: {error}");
        }
        startup_music_timer.finish();

        // The scene renderer was created before the archive-backed application
        // assets. Bind its lazy pass-texture resolver now to this engine's
        // retained asset owner rather than a process-global lookup.
        render_pipeline.bind_application_assets(Arc::clone(&application_assets));

        let big_reader_timer = BootStageTimer::start("boot.big_archive_texture_reader");
        if let Err(err) = crate::assets::archive::init_big_archive_file_reader() {
            warn!(
                "BIG archive texture reader init failed: {err}. Continuing without archive texture reader."
            );
        }
        big_reader_timer.finish();
        info!(
            "BIG archive texture reader wired ({:.2}s total asset setup)",
            asset_duration.as_secs_f32()
        );

        // Model preloading will be done after graphics system is ready
        // This is handled in the run loop after engine creation
        // Models are preloaded later; keep placeholder timer for consistency if needed.

        // No direct wgpu initialization needed - graphics system handles this

        // Initialize platform-specific message handling
        let initial_fullscreen = window.fullscreen().is_some();
        let message_handler =
            crate::platform::create_platform_message_handler_for_mode(!initial_fullscreen);
        let mut message_processor = WindowMessageProcessor::new(message_handler);
        message_processor.set_fullscreen(initial_fullscreen);
        if let Some(winit_window) = window.as_winit() {
            message_processor.attach_window(winit_window.clone());
        }

        // Initialize audio system unless disabled
        let audio_output_timer = BootStageTimer::start("boot.audio_output_stream");
        let audio_output = if no_audio_command_line {
            None
        } else {
            match DeviceSinkBuilder::open_default_sink() {
                Ok(mut output) => {
                    output.log_on_drop(false);
                    Some(Arc::new(output))
                }
                Err(e) => {
                    warn!(
                        "Failed to initialize audio output: {e}; C++ init would quit when music is not ready, so startup will exit"
                    );
                    None
                }
            }
        };
        audio_output_timer.finish();
        let audio_startup_requires_quit =
            Self::startup_audio_should_quit(no_audio_command_line, audio_output.is_some());

        // Initialize game systems.
        // CombatSystem + PathfindingSystem live on GameLogic (sole host authority).
        let camera_rules_timer = BootStageTimer::start("boot.camera_rules_options_load");
        let (
            camera_rule_base,
            camera_clip_base,
            camera_shake_base,
            mut camera_movement_base,
            camera_input_base,
            camera_options_path,
            replay_fast_forward,
        ) = Self::load_camera_rules_baseline(startup_sources.clone(), application_paths.root())
            .map_err(anyhow::Error::msg)?;
        // C++ GameEngine.cpp339 then357: application INI before CLI.
        // Reuse the actual ordered CLI decoder; never copy late GlobalData.
        camera_movement_base = Self::admit_camera_movement_startup_switches(
            camera_movement_base,
            &command_line.raw_args,
            Self::allow_debug_startup_flags(),
        );
        // Actual application Options owner is loaded once before worker handoff.
        let mut camera_options = game_engine::common::user_preferences::UserPreferences::new();
        let camera_options_filename = camera_options_path
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("Options path is not UTF-8"))?;
        if !camera_options.load(camera_options_filename) {
            info!(
                "No readable camera Options.ini at admitted application path {}; retaining defaults",
                camera_options_path.display()
            );
        }
        camera_rules_timer.finish();

        // This is the serial post-asset INI/rules chain. Time the whole chain
        // and each archive-backed definition family because these reads compose
        // much of the visible boot cost while the helpers themselves stay foreign.
        let startup_rules_timer = BootStageTimer::start("boot.startup_rules_ini_chain");
        let ocl_sources_timer = BootStageTimer::start("boot.ocl_sources_load");
        let ocl_sources = Self::load_ocl_application_sources(&application_assets)
            .map_err(anyhow::Error::msg)?;
        ocl_sources_timer.finish();

        let map_victory_timer = BootStageTimer::start("boot.map_victory_rules_load_parse");
        let map_victory_rule_sources = Self::load_map_victory_rule_sources(&application_assets)
            .map_err(anyhow::Error::msg)?;
        let map_victory_rules = Arc::new(
            crate::game_logic::victory_conditions::MapVictoryRules::from_ordered_sources(
                &map_victory_rule_sources,
            ),
        );
        map_victory_timer.finish();

        let armor_definitions_timer = BootStageTimer::start("boot.armor_definitions_load");
        let armor_definition_seed = Self::load_application_armor_definitions(&application_assets)
            .map_err(anyhow::Error::msg)?;
        armor_definitions_timer.finish();

        let terrain_definitions_timer = BootStageTimer::start("boot.terrain_definitions_load");
        let terrain_definition_seed =
            Self::load_application_terrain_definitions(&application_assets)
                .map_err(anyhow::Error::msg)?;
        terrain_definitions_timer.finish();
        let historic_damage_limit = startup_sources.iter().try_fold(
            game_engine::common::ini::ini_game_data::HistoricDamageLimitRules::default(),
            |rules, (path, text)| {
                rules
                    .overlay_ini_text(text)
                    .map_err(|error| anyhow::anyhow!("{path}: {error}"))
            },
        )?;
        let sell_percentage = startup_sources.iter().try_fold(
            game_engine::common::ini::ini_game_data::SellPercentageRules::default(),
            |rules, (path, text)| {
                rules
                    .overlay_ini_text(text)
                    .map_err(|error| anyhow::anyhow!("{path}: {error}"))
            },
        )?;
        let tunnel_capacity = startup_sources.iter().try_fold(
            game_engine::common::ini::ini_game_data::TunnelCapacityRules::default(),
            |rules, (path, text)| {
                rules
                    .overlay_ini_text(text)
                    .map_err(|error| anyhow::anyhow!("{path}: {error}"))
            },
        )?;
        let combat_bonus = startup_sources.iter().try_fold(
            game_engine::common::ini::ini_game_data::CombatBonusRules::default(),
            |rules, (path, text)| {
                rules
                    .overlay_ini_text(text)
                    .map_err(|error| anyhow::anyhow!("{path}: {error}"))
            },
        )?;
        let mut game_logic = GameLogic::in_application(&application_channels);
        game_logic.bind_application_assets(Arc::clone(&application_assets));
        game_logic.admit_combat_bonus_baseline(combat_bonus);
        game_logic.admit_tunnel_capacity_baseline(tunnel_capacity.max_capacity);
        game_logic.admit_historic_damage_limit(historic_damage_limit.frames);
        game_logic.admit_sell_percentage(sell_percentage.percentage);
        game_logic.admit_armor_definitions(armor_definition_seed);
        if command_line.has_option("classicmotion") {
            // Exact original movement and contact rules for parity runs and
            // retail replays; Enhanced is the native default.
            game_logic.motion_rules = generals_sim::world_rules::MotionRules::Classic;
            info!("Classic motion rules (-classicmotion): Rust-only contact responses disabled");
        }
        game_logic
            .admit_terrain_definitions(terrain_definition_seed)
            .map_err(anyhow::Error::msg)?;
        let road_definitions_timer = BootStageTimer::start("boot.road_definitions_load");
        let road_definition_seed = Self::load_application_road_definitions(&application_assets)
            .map_err(anyhow::Error::msg)?;
        road_definitions_timer.finish();
        game_logic
            .admit_terrain_road_definitions(road_definition_seed)
            .map_err(anyhow::Error::msg)?;
        game_logic
            .admit_ocl_application_sources(&ocl_sources)
            .map_err(anyhow::Error::msg)?;
        game_logic.admit_camera_application_clip(camera_clip_base);
        game_logic.admit_camera_application_movement(camera_movement_base);
        game_logic.admit_camera_application_input(camera_input_base);
        game_logic
            .admit_camera_application_shake(camera_shake_base)
            .map_err(anyhow::Error::msg)?;
        game_logic
            .admit_camera_application_rules(camera_rule_base)
            .map_err(anyhow::Error::msg)?;
        let body_damage_timer = BootStageTimer::start("boot.body_damage_baseline_load");
        let body_damage_baseline = Self::load_body_damage_baseline(&application_assets)
            .map_err(anyhow::Error::msg)?;
        body_damage_timer.finish();
        game_logic.admit_body_damage_baseline(body_damage_baseline);

        let lighting_rules_timer = BootStageTimer::start("boot.lighting_rules_baseline_load");
        let lighting_rules_baseline =
            Self::load_lighting_rules_baseline(&command_line.raw_args, &application_assets)
                .map_err(anyhow::Error::msg)?;
        lighting_rules_timer.finish();
        startup_terrain_lod.admit(&mut game_logic, lighting_rules_baseline);
        // Copy the application-selected mask into the receiving simulation;
        // live OCL calls then advance a per-world debris generation counter.
        game_logic.admit_dynamic_debris_skip_mask(
            game_engine::common::ini::ini_game_lod::get_game_lod_manager()
                .dynamic_debris_skip_mask() as u32,
        );
        let physics_rules_timer = BootStageTimer::start("boot.physics_rules_baseline_load");
        let physics_rules_base = Self::load_physics_rules_baseline(&application_assets)
            .map_err(|error| anyhow::anyhow!(error))?;
        physics_rules_timer.finish();
        game_logic
            .admit_physics_rules_base(physics_rules_base)
            .map_err(|error| anyhow::anyhow!(error))?;

        let production_energy_timer =
            BootStageTimer::start("boot.production_energy_baseline_load");
        let production_energy_base = Self::load_production_energy_baseline(&application_assets)
            .map_err(|err| anyhow::anyhow!(err))?;
        production_energy_timer.finish();
        game_logic.admit_production_energy_base(production_energy_base);

        let power_bar_timer = BootStageTimer::start("boot.power_bar_baseline_parse");
        let power_bar_base = Self::load_power_bar_baseline(&startup_sources)
            .map_err(|error| anyhow::anyhow!(error))?;
        power_bar_timer.finish();
        game_logic.admit_power_bar_base(power_bar_base);
        let body_auto_particle_rules = startup_sources.iter().try_fold(
            game_engine::common::ini::ini_game_data::BodyAutoParticleRules::default(),
            |rules, (path, text)| {
                rules
                    .overlay_ini_text(text)
                    .map_err(|error| anyhow::anyhow!("{path}: {error}"))
            },
        )?;
        // The live session needs this baseline even if its startup worker is
        // cancelled before the prepared map can be installed.
        game_logic.admit_body_auto_particle_baseline(body_auto_particle_rules);
        startup_rules_timer.finish();

        let persistence_timer = BootStageTimer::start("boot.recorder_resource_savefile_init");
        let recorder_inputs = Self::capture_recorder_application_inputs(
            game_logic.get_current_map_name().to_owned(),
            game_logic.logic_base_seed,
            application_paths.root(),
        );
        game_logic
            .replay_pending
            .reset_recorder_owned(recorder_inputs.clone());
        let resource_manager = ResourceManager::new();
        let mut save_file_manager =
            SaveFileManager::with_save_directory(application_paths.save_directory());
        save_file_manager
            .init()
            .map_err(|err| anyhow::anyhow!("Save file manager init failed: {err}"))?;
        persistence_timer.finish();

        // Initialize minimap renderer now that we know the world bounds.
        let minimap_timer = BootStageTimer::start("boot.minimap_renderer_initialize");
        let world_bounds = game_logic.world_bounds();
        render_pipeline.initialize_minimap_renderer(
            graphics_system.device_arc(),
            graphics_system.queue_arc(),
            world_bounds,
        )?;
        minimap_timer.finish();

        let camera_target = Vec3::ZERO;
        let camera_zoom = 1.0;
        let aspect = size.width as f32 / size.height as f32;
        let projection_matrix = perspective_rh_from_horizontal_fov(
            DEFAULT_VIEW_FOV_RADIANS,
            aspect,
            DEFAULT_VIEW_NEAR_CLIP,
            DEFAULT_VIEW_FAR_CLIP,
        );

        let build_map_cache = {
            let global = game_engine::common::global_data::read();
            global.writable.build_map_cache
        };
        // Main owns AuthorityOnly physical-world input.  Snapshot the live
        // C++ GlobalData preference at creation, then accept later Options
        // changes only through its typed host bridge.
        let use_alternate_mouse = game_engine::common::global_data::read().use_alternate_mouse;
        let (draw_rmb_scroll_anchor, move_rmb_scroll_anchor) =
            game_engine::common::user_preferences::load_rmb_scroll_anchor_preferences();

        let startup_initial_file = Self::startup_initial_file_from_command_line(
            &command_line,
            Self::allow_debug_startup_flags(),
        );

        let (startup_initial_map, startup_initial_replay) =
            Self::split_startup_initial_file(startup_initial_file);

        if startup_initial_map.is_some() {
            let mut global = game_engine::common::global_data::write();
            global.writable.shell_map_on = false;
            global.writable.play_intro = false;
        }

        if let Some(initial_replay) = startup_initial_replay.as_ref() {
            // C++ parity: `.rep` startup is delegated to the recorder path and does not
            // force shell/intro flags or clear `pending_file` here.
            info!("Replay startup override requested: {}", initial_replay);
        }

        // C++ treats `-file` as the startup initial file, not as a direct `-map` request.
        let startup_map_requested_from_cli = false;
        let startup_map_requested_from_initial_file = startup_initial_map.is_some();
        let startup_replay_requested_from_initial_file = startup_initial_replay.is_some();
        let startup_requested_map = startup_initial_map.clone();
        let startup_requested_replay = startup_initial_replay.clone();
        let start_in_menu = startup_requested_map.is_none() && startup_requested_replay.is_none();
        let startup_shell_map = Self::configured_startup_shell_map();
        let map_to_load = if start_in_menu {
            startup_shell_map
        } else {
            startup_requested_map
        };

        // C++ parity (GameEngine.cpp): if intro is disabled by INI/flags, startup enters
        // the post-intro state after shell-map validation.
        Self::sync_after_intro_when_intro_disabled();

        // C++ GameEngine.cpp:399 initializes authored setup definitions before
        // client UI. Complete this once before the archive worker can run.
        let multiplayer_definitions_timer =
            BootStageTimer::start("boot.multiplayer_definitions_load");
        let max_beacons_per_player =
            Self::load_startup_multiplayer_definitions(&application_assets)
                .map_err(anyhow::Error::msg)?;
        game_logic.admit_max_beacons_per_player(max_beacons_per_player);
        multiplayer_definitions_timer.finish();
        // TheMultiplayerSettings (GameEngine.cpp:399) belongs to this game
        // instance. Skirmish admission runs under the world's own
        // CommonServices, so hand the authored palette to the world
        // explicitly instead of relying on whichever services were active
        // during startup parsing.
        game_logic.multiplayer_definitions = Some(std::sync::Arc::new(
            game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(Clone::clone),
        ));

        let startup_map_spawn_timer = BootStageTimer::start("boot.startup_map_worker_spawn");
        let startup_load_state = if build_map_cache || audio_startup_requires_quit {
            StartupLoadState::Complete
        } else {
            Self::spawn_startup_map_load(
                Arc::clone(&application_assets),
                super::startup_definition_source::StartupSimulationRules::capture(&game_logic),
                Arc::new(receiving_object_sources),
                start_in_menu,
                map_to_load,
                startup_map_requested_from_cli,
                startup_map_requested_from_initial_file,
                startup_requested_replay.clone(),
                startup_replay_requested_from_initial_file,
                command_line.player_name.clone(),
                camera_rule_base,
                camera_clip_base,
                camera_shake_base,
                camera_movement_base,
                camera_input_base,
                game_logic.ocl_application_definitions(),
                Arc::clone(game_logic.effective_terrain_definitions()),
                game_logic
                    .current_armor_definitions()
                    .cloned()
                    .expect("application armor admitted"),
                recorder_inputs,
            )
        };
        startup_map_spawn_timer.finish();

        let defaults = Self::startup_camera_defaults_for(&game_logic);
        let native_camera = super::camera_height::CameraHeight::new(
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        let camera_pitch_radians = 0.0;
        let camera_yaw_radians = 0.0;
        let (camera_position, camera_look) = native_camera.basis().pose(
            camera_target,
            camera_zoom,
            camera_pitch_radians,
            camera_yaw_radians,
        );
        let view_matrix = Mat4::look_at_rh(camera_position, camera_look, Vec3::Y);

        let pending_shell_model_prewarm = if start_in_menu {
            // C++ shell startup does not run this extra Rust-only synchronous prewarm loop.
            // Keep shell-scene warmup disabled here and rely on the render pipeline's
            // incremental non-blocking budget instead so the menu can paint first.
            VecDeque::new()
        } else {
            info!("Skipping blocking startup model preload for gameplay startup");
            VecDeque::new()
        };

        let ui_manager_timer = BootStageTimer::start("boot.ui_manager_initialize");
        let mut ui_manager = UIManager::new(size.width, size.height);
        ui_manager.admit_options_preferences(camera_options);
        if command_line.quick_start {
            ui_manager.enable_quick_start();
        }
        ui_manager
            .initialize()
            .map_err(|err| anyhow::anyhow!("failed to initialize startup UI: {err}"))?;
        ui_manager.admit_camera_input_defaults(game_logic.camera_input_rules());
        ui_manager_timer.finish();
        // C++ parity: loading visuals are GameClient .wnd load screens
        // (ShellGameLoadScreen/SinglePlayerLoadScreen/etc.), not Main/src/ui.
        ui_manager.suspend_for_shell_overlay();
        let initial_state = GameState::Loading;
        let pending_state = None;

        let camera_settings = game_logic.session_view.camera.settings;
        let camera_clip_policy = game_logic.session_view.camera.clip_policy;
        let camera_shake_policy = game_logic.session_view.camera.shake_policy;
        let camera_movement_policy = game_logic.session_view.camera.movement_policy;
        let camera_input_policy = game_logic.session_view.camera.input_policy;
        game_logic.session_view.camera = crate::presentation_frame::camera::SessionCamera {
            settings: camera_settings,
            clip_policy: camera_clip_policy,
            shake_policy: camera_shake_policy,
            movement_policy: camera_movement_policy,
            input_policy: camera_input_policy,
            viewport: crate::presentation_frame::camera::viewport::TacticalViewport::for_display(
                logical_w, logical_h,
            )
            .map_err(anyhow::Error::msg)?,
            camera_follow_factor: -1.0,
            constraints: Default::default(),
            camera_follow_snap_immediate: false,
            camera_position,
            scripted_camera_constraint_widen: None,
            camera_zoom,
            camera_zoom_target: None,
            camera_zoom_start: camera_zoom,
            camera_zoom_duration: 0.0,
            camera_zoom_frame: 0,
            camera_zoom_ease_in: 0.0,
            camera_zoom_ease_out: 0.0,
            native_camera,
            #[cfg(feature = "game_client")]
            native_filter_scroll: glam::Vec2::ZERO,
            #[cfg(feature = "game_client")]
            native_filter_previous_target: Vec3::ZERO,
            camera_pitch_radians,
            camera_pitch_target: None,
            camera_pitch_start: camera_pitch_radians,
            camera_pitch_duration: 0.0,
            camera_pitch_frame: 0,
            camera_pitch_ease_in: 0.0,
            camera_pitch_ease_out: 0.0,
            camera_fx_pitch: 1.0,
            camera_yaw_radians,
            rotation_registers: Default::default(),
            rotation: Default::default(),
            camera_yaw_frame: 0,
            camera_shake_rotation: Vec3::ZERO,
            reduced_motion: false,
            shake_percent: 100,
            script_camera_shakers: Vec::new(),
            camera_slave_mode: None,
            view_matrix,
            projection_matrix,
            terrain_center_refresh_pending: false,
        };

        let application_map_fallback = Self::allow_debug_startup_flags()
            .then(|| command_line.map_name.as_deref())
            .flatten()
            .map(str::trim)
            .filter(|map| !map.is_empty())
            .map(str::to_owned);

        #[cfg(feature = "game_client")]
        let game_client = {
            let game_client_create_timer =
                BootStageTimer::start("boot.game_client_constructor");
            // Main owns the offline Rust simulation.  Route Control Bar
            // interactions into its typed host bridge rather than the
            // separate legacy GameLogic global queue.
            let mut client =
                game_client::core::game_client::GameClient::new_with_input_authority(
                    game_client::core::game_client::ClientInputAuthority::NativeHosted,
                )
                .map_err(|e| anyhow::anyhow!("Failed to create GameClient: {e}"))?;
            #[cfg(gpui_menu_native)]
            client.set_host_presents_startup(
                window.as_gpui().is_some() && !crate::gpui_menu::classic_style(),
            );
            #[cfg(gpui_menu_native)]
            if client.host_presents_startup() {
                let native = command_line.get_option_value("hud_backend").is_none_or(|mode| mode == "gpui");
                client.window_manager_owner_ref().with_manager(|wm| wm.set_native_layouts_only(native));
            }
            client.bind_options_preferences_path(&camera_options_path)
                .map_err(anyhow::Error::msg)?;
            client.bind_native_audio_instance(
                std::sync::Arc::clone(&native_audio_device),
                audio_instance,
            );
            game_client_create_timer.finish();
            client
        };

        let engine_assembly_timer = BootStageTimer::start("boot.engine_struct_assembly");
        let mut engine = Self {
            application_assets,
            subsystem_manager,
            #[cfg(feature = "game_client")]
            menu_audio,
            window: window.clone(),
            command_line,

            // C++ SAGE equivalent rendering subsystems
            ww3d,
            graphics_system,
            render_pipeline,
            render_interpolation,

            message_processor,
            subsystem_app_active: false,
            subsystem_audio_has_focus: true,
            audio_output,
            background_music: None,
            sound_effects: Vec::new(),
            draw_module_name_cache: std::cell::RefCell::new(HashMap::new()),
            kind_name_cache: std::cell::RefCell::new(HashMap::new()),

            // Default boot flow should land in the menu unless explicitly quick-starting.
            current_state: initial_state,
            pending_state,
            startup_load_state,
            startup_target_state: Some(if start_in_menu {
                GameState::Menu
            } else {
                GameState::InGame
            }),
            startup_start_in_menu: start_in_menu,
            last_loading_title_update: None,
            startup_last_reported_progress: 0.0,
            startup_loading_phase: DEFAULT_LOADING_PHASE.to_string(),
            startup_last_progress_change_at: Instant::now(),
            startup_last_stall_warning_at: None,
            startup_stall_events: 0,
            startup_max_stall_duration: Duration::ZERO,
            startup_health_summary_logged: false,
            last_caustic_warmup_attempt: None,
            loading_overlay_active: false,
            #[cfg(feature = "game_client")]
            active_load_screen: None,
            #[cfg(gpui_menu_native)]
            gpui_menu: None,
            shell_menu_active: false,
            #[cfg(not(feature = "game_client"))]
            host_message_stream: game_engine::common::message_stream::MessageStream::new(),

            #[cfg(feature = "game_client")]
            game_client,
            #[cfg(feature = "game_client")]
            control_bar: game_client::gui::control_bar::ControlBar::new(),

            game_logic,
            live_multiplayer: None,
            campaign_manager,
            map_victory_rules,
            camera_rule_base,
            default_starting_cash: crate::game_logic::Player::DEFAULT_STARTING_MONEY,
            presentation_terrain_cache: PresentationTerrainCache::default(),
            last_presentation_frame: None,
            world_environment: Default::default(),
            #[cfg(feature = "game_client")]
            collapse_dust: Default::default(),
            #[cfg(feature = "game_client")]
            crash_breakup: Default::default(),
            presentation_defer: PresentationDefer::default(),
            host_direct_visual_world_epoch: 1,
            #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
            save_capture: Default::default(),
            rejected_native_worlds: Default::default(),
            host_match_game_mode: None,
            host_match_map_name: None,
            application_map_fallback,
            host_match_local_player_id: None,
            host_match_ai_difficulty: None,
            host_match_visual_speed: None,
            host_match_time_frozen: None,
            host_match_total_play_time: None,
            host_match_logic_frame: None,
            host_match_logic_steps: None,
            host_visual_logic_frame_applied: None,
            host_snow_logic_frame_applied: None,
            host_snow_client_only_last_tick: None,
            host_match_in_replay: None,
            host_match_in_shell: None,
            host_match_local_team: None,
            host_match_diplomacy_players: None,
            host_match_known_template_names: None,
            host_match_unlocked_sciences: None,
            host_match_local_barracks_ids: None,
            host_match_local_producer_ids: None,
            host_match_local_unfinished_producer_ids: None,
            host_match_local_team_sample_pos: None,
            host_match_over: None,
            host_match_victory_label: None,
            host_match_victory_winner: None,
            host_match_victory_summary: None,
            host_match_selected_ids: None,
            host_match_alive_object_ids: None,
            host_match_purchasable_sciences: None,
            host_match_local_science_purchase_points: None,
            host_match_local_supplies: None,
            host_match_special_power_ready_ids: None,
            host_match_boot_victory_condition: None,
            host_legal_build_cache_frame: None,
            host_legal_build_cache: std::collections::HashMap::new(),
            host_match_in_multiplayer: None,
            host_match_world_bounds: None,
            host_match_first_opponent_id: None,
            last_ui_state: None,
            resource_manager,
            save_file_manager,
            autosave_clock: Default::default(),
            look_at_modes: super::mouse::LookAtHostModes::default(),
            render_limit: super::render_limit::RenderLimit::load(application_paths.root()),
            fps_limiter: super::fps_limiter::FpsLimiterState::new(
                fps_configured_rate,
                fps_configured_enabled,
            ),
            fps_limiter_last_tick: None,
            startup_fps_rollback: None,
            keys_pressed: HashSet::new(),
            #[cfg(feature = "game_client")]
            pending_bar_inputs: Vec::new(),
            mouse_position: (0.0, 0.0),
            mouse_cursor_seen: false,

            mouse_world_position: Vec3::ZERO,
            last_context_cursor: None,
            last_eva_low_power_count: 0,
            last_eva_insufficient_funds_count: 0,
            last_eva_base_under_attack_count: 0,
            last_eva_ally_under_attack_count: 0,
            eva_recipient: {
                #[cfg(feature = "game_client")]
                {
                    super::eva_delivery::EvaRecipient::new(eva_speaker)
                }
                #[cfg(not(feature = "game_client"))]
                {
                    super::eva_delivery::EvaRecipient::new()
                }
            },
            sticky_waypoint_mode: false,
            #[cfg(gpui_menu_native)]
            build_plans: Default::default(),
            planned_orders: Default::default(),
            production_loops: Default::default(),
            sticky_auto_attack: false,
            use_alternate_mouse,
            is_dragging: false,
            selection_start: None,
            selection_start_screen: None,
            last_click_time: None,
            last_click_position: None,
            last_right_click_time: None,
            last_right_click_screen: None,
            left_click_release_behavior: LeftMouseReleaseBehavior::Selection,
            displayed_max_selection_warning: false,
            lmb_context_started_physically: false,
            is_windowed: window.fullscreen().is_none(),
            rmb_scroll_anchor: None,
            is_rmb_scrolling: false,
            move_rmb_scroll_anchor,
            draw_rmb_scroll_anchor,
            rmb_scroll_started_physically: false,
            rmb_deselect_down_at: None,
            rmb_deselect_down_screen: None,
            rmb_deselect_down_camera: None,

            is_mmb_rotating: false,
            mmb_anchor: None,
            selected_objects: Vec::new(),
            last_control_group_select: None,
            camera_view_bookmarks: [None; 8],
            camera_rotate_left_held: false,
            camera_rotate_right_held: false,
            camera_zoom_in_held: false,
            camera_zoom_out_held: false,
            meta_force_attack_held: false,
            meta_force_move_held: false,
            camera_tracking_selection: false,
            replay_fast_forward,
            replay_seek_target: None,
            diplomacy_panel: crate::ui::DiplomacyPanel::new(),
            chat_panel: crate::ui::ChatPanel::new(),
            current_player_id: 0,
            game_paused: false,
            pause_input_enabled_memory: true,
            pause_mouse_visible_memory: true,
            quit_menu_host_active: false,
            popup_host_pause_owned: false,
            popup_host_pause_music: false,
            show_debug_info: debug_overlay,
            show_health_bars: true,
            show_fps: false,
            // Ctrl+F3 is the all-unit diagnostic. Normal movement uses
            // the selected unit's remaining route in modern_order_paths.
            show_move_lines: false,
            show_attack_lines: false,
            frame_counter: 0,
            fps: 0.0,
            average_fps_tracker: super::run_loop::AverageFpsTracker::new(),
            native_display: super::native_display::NativeDisplayState::new(),
            last_new_game_identity: None,
            #[cfg(feature = "game_client")]
            replay_menu_metadata:
                game_client::gui::shell::replay_menu::ReplayMenuMetadataPolicy::capture_application(
                ),
            last_frame_timing: None,
            fixed_logic_step: None,
            frame_clock: FrameClock::new(),
            menu_loading_tick_accumulator: Duration::ZERO,
            menu_loading_last_tick: Instant::now(),
            diagnostics_overlay: None,
            ui_manager,
            pending_structure_placement: None,
            pending_map_command: None,
            prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click: false,

            active_menu_shell_hook: None,
            runtime_host_headless,
            golden_capture: super::golden_capture::GoldenCapture::from_env(),
            runtime_host_active,
            runtime_host_update_timings: None,
            runtime_host_base_ui_screen: None,
            runtime_host_ui_screen_override: None,
            runtime_host_saw_skirmish_menu: false,
            runtime_host_last_gameplay_cmd: String::new(),
            runtime_host_construction: None,
            #[cfg(feature = "game_client")]
            runtime_host_campaign_map_override: None,

            pending_popup_save_slot: None,
            pending_popup_save_display_name: None,
            interactive_playability: InteractivePlayabilityEvidence::default(),
            pending_match_start: None,
            #[cfg(feature = "game_client")]
            source_new_game_background: None,
            physical_gather_carrier_ids: HashSet::new(),
            pending_physical_gather_attempts: Vec::new(),
            match_damage_applied: 0.0,
            match_kills: 0,
            runtime_host_pending_capture: false,
            models_loaded: true, // Already loaded during init
            pending_shell_model_prewarm,
            menu_enter_frame: None,
            shell_ui_enqueued_frame: None,
            last_shell_prewarm_log: None,
            shell_prewarm_completion_logged: false,
            menu_world_frames_rendered: 0,
            last_slow_menu_tick_log: None,
            ingame_entered_at: None,
            match_over: false,
            victory_summary: None,
        };
        engine_assembly_timer.finish();

        if audio_startup_requires_quit {
            warn!(
                "Audio startup parity: music was not ready during init, marking engine as exiting"
            );
            engine.current_state = GameState::Exiting;
            engine.startup_target_state = None;
            engine.startup_load_state = StartupLoadState::Complete;
        }

        Self::initialize_cpp_startup_masks();

        #[cfg(feature = "game_client")]
        {
            let game_text_timer = BootStageTimer::start("boot.game_text_store_load");
            let text = engine.game_client.ensure_game_text_store();
            engine.ui_manager.admit_game_text(text);
            game_text_timer.finish();
        }

        // C++ parity: GameClient::init() creates WindowManager, Shell, FontLibrary, etc.
        // BUT it also tries to create a PlatformContext (new window + OpenGL context)
        // which deadlocks on macOS when called inside the winit event loop.
        // Only init the non-display subsystems that don't conflict with our wgpu pipeline.
        #[cfg(feature = "game_client")]
        {
            let game_client_early_timer =
                BootStageTimer::start("boot.game_client_core_asset_input_init");
            if let Err(e) = engine.game_client.init_core_subsystems() {
                warn!("GameClient core subsystems init failed: {}", e);
            }
            if let Err(e) = engine.game_client.init_asset_systems() {
                warn!("GameClient asset systems init failed: {}", e);
            }
            if let Err(e) = engine.game_client.init_message_translators() {
                warn!("GameClient message translators init failed: {}", e);
            }
            if let Err(e) = engine.game_client.init_input_subsystems() {
                warn!("GameClient input subsystems init failed: {}", e);
            }
            game_client_early_timer.finish();
            {
                let settings = game_engine::common::global_data::read();
                engine.game_client.configure_shell_map(
                    game_client::gui::campaign_launch_host_bridge::ShellMapSettings {
                        initial_file: startup_initial_map
                            .as_ref()
                            .or(startup_initial_replay.as_ref())
                            .cloned()
                            .unwrap_or_default(),
                        enabled: settings.writable.shell_map_on,
                        map: settings.writable.shell_map_name.clone(),
                    },
                );
            }
            let replay_menu_inputs = engine.receiving_replay_menu_inputs();
            let wnd_assets = Arc::clone(&engine.application_assets);
            engine
                .game_client
                .window_manager_owner()
                .with_manager(|manager| {
                    manager.bind_layout_source(move |path| {
                        super::startup_definition_source::read_optional_text(&wnd_assets, path)
                    });
                });
            let game_client_display_timer =
                BootStageTimer::start("boot.game_client_display_init");
            // Retail movies are loose siblings of the mounted archives. The
            // standalone client already handles explicit asset overrides.
            let movie_root = if std::env::var_os("GENERALS_ASSETS_DIR").is_none()
                && std::env::var_os("GENERALS_RETAIL_DIR").is_none()
            {
                engine.application_assets.lock().ok().and_then(|mut assets| {
                    let files = assets.archive_file_system_mut();
                    files.get_archive_filename_for_file("Data/INI/Video.ini")
                        .and_then(|owner| movie_install_root(&owner))
                        .or_else(|| files.get_loaded_archives().iter().find_map(|p| movie_install_root(p)))
                })
            } else {
                None
            };
            let video_catalog = game_client::video_player::VideoIniCatalogSources::read_from(|path| {
                match super::startup_definition_source::read_optional_bytes(
                    engine.application_assets.as_ref(),
                    path,
                ) {
                    Ok(source) => source,
                    Err(error) => {
                        warn!("Receiving video catalog read failed: {error}");
                        None
                    }
                }
            });
            if let Err(e) = engine
                .game_client
                .init_display_subsystems_with_startup_content(
                    Some(replay_menu_inputs),
                    &video_catalog,
                    movie_root,
                )
            {
                warn!("GameClient display subsystems init failed: {}", e);
            }
            game_client_display_timer.finish();

            // C++ GameEngine::init updates MapCache after TheGameText exists
            // and before shell-map startup checks. Display initialization has
            // loaded this client's localized catalog at that point.
            let map_cache_timer = BootStageTimer::start("boot.map_cache_update");
            engine
                .ensure_receiving_map_cache()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .update_cache();
            map_cache_timer.finish();
            engine.game_client.set_drawable_texture_provider(Some(
                crate::graphics::render_pipeline::drawable_pipeline_texture_provider(Arc::clone(
                    &engine.application_assets,
                )),
            ));

            // Create UIRenderer from GraphicsSystem instead of PlatformContext.
            // C++ SAGE uses PlatformContext (OpenGL window) for UI rendering, but we skip
            // PlatformContext creation to avoid macOS winit deadlock (second EventLoop).
            // The GraphicsSystem holds the same wgpu device/queue we need.
            {
                use game_client::gui::ui_renderer::UIRenderer;

                let ui_renderer_timer = BootStageTimer::start("boot.ui_renderer_create");
                let device = engine.graphics_system.device_arc();
                let queue = engine.graphics_system.queue_arc();
                let format = engine.graphics_system.color_format();

                match UIRenderer::new(device, queue, format) {
                    Ok(renderer) => {
                        engine.game_client.set_ui_renderer(renderer);
                        info!(
                            "UIRenderer created from GraphicsSystem (format: {:?})",
                            format
                        );
                    }
                    Err(err) => {
                        return Err(anyhow::anyhow!(
                            "UIRenderer creation from GraphicsSystem failed: {err}"
                        ));
                    }
                }
                ui_renderer_timer.finish();
            }

            let game_client_tail_timer =
                BootStageTimer::start("boot.game_client_game_audio_init");
            if let Err(e) = engine.game_client.init_game_subsystems() {
                warn!("GameClient game subsystems init failed: {}", e);
            }
            if let Err(e) = engine.game_client.post_process_display_strings() {
                warn!("GameClient post-process display strings failed: {}", e);
            }
            // init_display_subsystems loaded GameText; publish its completed
            // immutable labels before any native event can open ReplayMenu.
            engine.admit_replay_menu_application_metadata();

            if let Err(e) = engine.game_client.init_audio_subsystems() {
                warn!("GameClient audio subsystems init failed: {}", e);
            }
            game_client_tail_timer.finish();

            // Native Recorder lives in the receiving GameLogic. Standalone
            // Core owns its separate explicit bridge; do not install it here.

            engine
                .game_client
                .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                    &engine.game_logic.world_services,
                )));

            // CampaignManager.cpp:226 resolves one file through the application's
            // local and BIG archive mounts.
            let campaign_definitions_timer =
                BootStageTimer::start("boot.campaign_definitions_admission");
            use game_engine::common::ini::ini_campaign::CampaignStore;
            let campaign_definitions = super::startup_definition_source::read_optional_text(
                engine.application_assets.as_ref(),
                "Data/INI/Campaign.ini",
            )
            .and_then(|source| {
                source
                    .as_deref()
                    .map(CampaignStore::from_ini_text)
                    .transpose()
                    .map_err(|error| error.to_string())
            });
            match campaign_definitions {
                Ok(Some(campaigns)) => engine.game_client
                    .mark_initialized_with_campaign_definitions(&campaigns),
                Ok(None) => engine.game_client.mark_initialized(),
                Err(error) => {
                    warn!("Receiving Campaign.ini admission failed: {error}");
                    engine.game_client.mark_initialized();
                }
            }
            campaign_definitions_timer.finish();
            info!("GameClient: all subsystems initialized");
        }

        // Application admission freezes actual parsed animation/image definitions
        // for this Client and this session. Runtime promotion never selects globals.
        let presentation_definitions_timer =
            BootStageTimer::start("boot.presentation_definitions_load");
        let promotion_images =
            game_engine::common::ini::ini_mapped_image::get_mapped_image_collection()
                .map(|collection| {
                    game_engine::common::ini::ini_mapped_image::OwnedMappedImages::from_collection(
                        &collection.read(),
                    )
                })
                .unwrap_or_default();
        let presentation_definitions = Self::load_presentation_definitions(
            &startup_sources,
            &|name| promotion_images.find(name).is_some(),
            &engine.application_assets,
        )
        .map_err(anyhow::Error::msg)?;
        presentation_definitions_timer.finish();
        #[cfg(gpui_menu_native)]
        engine.control_bar.set_native_hud(
            engine.game_client.host_presents_startup()
                && engine.command_line.get_option_value("hud_backend").is_none_or(|mode| mode == "gpui"),
        );
        #[cfg(feature = "game_client")]
        engine
            .control_bar
            .set_receiving_cameo_images(&promotion_images);
        #[cfg(feature = "game_client")]
        engine
            .game_client
            .admit_receiving_ui_images(&promotion_images);
        #[cfg(feature = "game_client")]
        engine.game_client.admit_owned_world_animations(
            presentation_definitions.animation_templates(),
            &promotion_images,
        );
        engine
            .game_logic
            .admit_presentation_definitions(presentation_definitions)
            .map_err(anyhow::Error::msg)?;

        let subsystem_reset_timer = BootStageTimer::start("boot.subsystem_reset_after_init");
        #[cfg(feature = "game_client")]
        let reset_result = engine
            .subsystem_manager
            .reset_all_receiving_client(&mut engine.game_client);
        #[cfg(not(feature = "game_client"))]
        let reset_result = engine.subsystem_manager.reset_all();
        if let Err(err) = reset_result {
            warn!("Subsystem reset after startup init failed: {}", err);
        }
        subsystem_reset_timer.finish();

        engine.hide_control_bar();

        if build_map_cache {
            engine.current_state = GameState::Exiting;
            engine.startup_load_state = StartupLoadState::Complete;
            engine.startup_target_state = None;
            return Ok(engine);
        }

        if audio_startup_requires_quit {
            return Ok(engine);
        }

        // Start background music
        // DISABLED: Using proper AssetManager audio system instead of synthetic tones
        // engine.start_background_music();

        // Display subsystem status
        let stats = engine.subsystem_manager.get_stats();
        info!("📊 Subsystem Status:");
        info!("  ✅ {} subsystems initialized", stats.total_subsystems);
        if let Some(init_time) = stats.initialization_time {
            info!("  ⏱️ Total init time: {:.2}ms", init_time.as_millis());
        }

        info!("🎉 C&C Game Engine with Enhanced Subsystem Architecture initialized successfully!");
        let total_duration = total_timer.finish();
        info!(
            "⏱️ Total Engine Initialization Time: {:.2}s",
            total_duration.as_secs_f32()
        );
        if asset_duration > Duration::ZERO {
            info!("   Asset Manager: {:.2}s", asset_duration.as_secs_f32());
        } else {
            info!("   Asset Manager: initialized during engine setup");
        }
        info!("🎮 Controls:");
        info!("  WASD - Move camera");
        info!("  Mouse - Select units");
        info!("  Right click - Move/Attack command");
        info!("  SPACE - Pause game");
        info!("  F1 - Toggle debug info");
        info!("  M - Toggle music");
        info!("  ESC - Exit game");

        engine
            .window
            .set_title("Command & Conquer Generals Zero Hour - Loading...");
        #[cfg(gpui_menu_native)]
        if engine.game_client.host_presents_startup() {
            // During construction the GPUI view has no engine yet. Preserve
            // logical sizing and progress without constructing a hidden WND.
            let (width, height) = super::types::logical_window_extent_for_mode(&engine.window, false);
            engine.game_client.window_manager_owner_ref().with_manager(|manager| {
                manager.set_screen_size(width as i32, height as i32);
            });
            let play_intro = {
                let global = game_engine::common::global_data::read();
                global.writable.play_intro && global.writable.play_sizzle
            };
            engine.game_client.begin_host_startup_notice(play_intro);
            engine.loading_overlay_active = true;
        }
        engine
            .ensure_shell_loading_overlay()
            .map_err(anyhow::Error::msg)?;
        // The browser must return to the event loop while the legal screen
        // is visible. The load-screen pump already submitted its first frame.
        #[cfg(all(target_arch = "wasm32", feature = "game_client"))]
        if engine.active_load_screen == Some(game_client::gui::load_screen::LoadScreenKind::ShellGame)
            && game_engine::common::game_lod::did_mem_pass()
        {
            gloo_timers::future::TimeoutFuture::new(
                game_client::gui::load_screen::SHELL_GAME_LEGAL_HOLD_MILLIS,
            )
            .await;
        }
        engine
            .update_shell_loading_progress(0.0, Some("Loading assets..."))
            .map_err(anyhow::Error::msg)?;

        Ok(engine)
    }

    pub(super) fn apply_command_line_overrides(command_line: &CommandLineArgs) {
        let allow_debug_flags = Self::allow_debug_startup_flags();
        let shell_map_override = if allow_debug_flags {
            Self::command_line_option_value_case_insensitive(command_line, "shellmap")
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        } else {
            None
        };

        let initial_file_override = if allow_debug_flags {
            Self::command_line_option_value_case_insensitive(command_line, "file")
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        } else {
            None
        };
        let map_name_override = if allow_debug_flags {
            command_line
                .map_name
                .as_ref()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        } else {
            None
        };

        {
            let mut global = game_engine::common::global_data::write();
            if let Some(width) = command_line.width {
                global.writable.x_resolution = i32::try_from(width).unwrap_or(i32::MAX);
            }
            if let Some(height) = command_line.height {
                global.writable.y_resolution = i32::try_from(height).unwrap_or(i32::MAX);
            }
            if let Some(initial_file) = initial_file_override.as_ref() {
                global.writable.initial_file = initial_file.clone();
            }
            if let Some(map_name) = map_name_override.as_ref() {
                // C++ parseMapName updates the writable startup map path.
                global.writable.map_name = map_name.clone();
            }
            Self::apply_ordered_startup_overrides_from_raw_args(
                &command_line.raw_args,
                &mut global.writable,
                allow_debug_flags,
            );
            if let Some(shell_map_name) = shell_map_override {
                global.writable.shell_map_name = shell_map_name;
            }
            if let Some(lang) = command_line.language.as_deref() {
                global.set_override(
                    "language",
                    game_engine::common::global_data::GlobalValue::String(lang.to_string()),
                );
            }
            if command_line.has_option("mod") {
                if let Some(mod_dir) = command_line.mod_dir.as_deref() {
                    global.writable.mod_dir = mod_dir.to_string();
                    global.writable.mod_big.clear();
                    global.set_override(
                        "active_mod",
                        game_engine::common::global_data::GlobalValue::String(mod_dir.to_string()),
                    );
                } else if let Some(mod_big) = command_line.mod_big.as_deref() {
                    global.writable.mod_big = mod_big.to_string();
                    global.writable.mod_dir.clear();
                    global.set_override(
                        "active_mod",
                        game_engine::common::global_data::GlobalValue::String(mod_big.to_string()),
                    );
                } else if let Some(mod_name) = command_line.mod_name.as_deref() {
                    if mod_name.trim().is_empty() {
                        global.writable.mod_dir.clear();
                        global.writable.mod_big.clear();
                        global.clear_override("active_mod");
                    } else {
                        global.writable.mod_dir.clear();
                        global.writable.mod_big.clear();
                        global.set_override(
                            "active_mod",
                            game_engine::common::global_data::GlobalValue::String(
                                mod_name.to_string(),
                            ),
                        );
                    }
                } else {
                    // Invalid `-mod` path should behave like C++ parseMod: consume option
                    // but leave prior mod configuration untouched.
                }
            }
        }

        let language = command_line.language.as_deref().unwrap_or("English");
        localization::set_language(language);
    }

    pub(super) fn initialize_cpp_startup_masks() {
        game_engine::common::system::kind_of::init_kind_of_masks();
        Self::init_disabled_masks();
    }

    pub(super) fn init_disabled_masks() {
        game_engine::common::system::disabled_types::init_disabled_masks();
    }

    pub(super) fn startup_water_weather_ini_paths() -> [&'static str; 4] {
        [
            "Data/INI/Default/Water.ini",
            "Data/INI/Water.ini",
            "Data/INI/Default/Weather.ini",
            "Data/INI/Weather.ini",
        ]
    }

    /// Disk roots that hold extracted `Data/INI/...` trees (INIZH).
    pub(super) fn startup_ini_disk_roots() -> [&'static str; 6] {
        [
            ".",
            "windows_game/extracted_big_files/INIZH",
            "windows_game/extracted_big_files_v2/INIZH",
            "../windows_game/extracted_big_files/INIZH",
            "../windows_game/extracted_big_files_v2/INIZH",
            "../../windows_game/extracted_big_files/INIZH",
        ]
    }

    /// Read a virtual INI path from extracted disk. Fail-open (None) — never hang.
    pub(crate) fn read_startup_ini_from_disk(virtual_path: &str) -> Option<String> {
        let virtual_path = virtual_path.replace('\\', "/");
        for root in Self::startup_ini_disk_roots() {
            let candidate = if root == "." {
                std::path::PathBuf::from(&virtual_path)
            } else {
                std::path::Path::new(root).join(&virtual_path)
            };
            if let Some(text) = Self::read_startup_ini_candidate(&candidate, root != ".") {
                return Some(text);
            }
        }
        None
    }

    /// Direct authored files retain the existing explicit-path behavior (Main
    /// also accepts [Paths] configuration). Discovered extraction roots follow
    /// Common's existing authority policy before archive fallback.
    pub(super) fn read_startup_ini_candidate(
        candidate: &std::path::Path,
        discovered: bool,
    ) -> Option<String> {
        if discovered
            && !game_engine::common::system::install_layout::ini_loose_override_is_authoritative(
                candidate,
            )
        {
            return None;
        }
        std::fs::read_to_string(candidate).ok()
    }

    pub(super) fn preload_startup_weather_inis() {
        // Water definitions were already parsed into the receiving application
        // baseline. Do not republish them through the compatibility singleton.
        for path in Self::startup_water_weather_ini_paths().into_iter().skip(2) {
            // Disk first (extracted INIZH). Archive `INI::load` can block on
            // FileSystem/asset locks held by the main thread during Loading.
            if let Some(text) = Self::read_startup_ini_from_disk(path) {
                let mut ini = game_engine::common::ini::INI::new();
                match ini.with_inline_source(&text, |ini| ini.parse_current_file()) {
                    Ok(()) => info!("Preloaded startup INI from disk: {}", path),
                    Err(err) => warn!(
                        "Failed to parse startup INI '{}' from disk; continuing: {}",
                        path, err
                    ),
                }
                continue;
            }
            let mut ini = game_engine::common::ini::INI::new();
            ini.set_ai_data_store_target(
                game_engine::common::ini::ini_ai_data::process_lifetime_ai_data_store(),
            );
            match ini.load(path, game_engine::common::ini::INILoadType::Overwrite) {
                Ok(()) => info!("Preloaded startup INI: {}", path),
                Err(err) => warn!(
                    "Failed to preload startup INI '{}' during init; continuing: {}",
                    path, err
                ),
            }
        }
    }

    /// C++ parity: GameEngine.cpp:480 — AIData.ini load paths.
    /// Loaded after Upgrade, before Crate.
    pub(super) fn startup_ai_data_ini_paths() -> [&'static str; 2] {
        ["Data/INI/Default/AIData.ini", "Data/INI/AIData.ini"]
    }

    pub(super) fn startup_audio_should_quit(no_audio: bool, audio_ready: bool) -> bool {
        !no_audio && !audio_ready
    }

    pub(super) fn apply_startup_audio_channel_flags(
        subsystem_manager: &mut crate::subsystem_manager::SubsystemManager,
    ) {
        let global = game_engine::common::global_data::read();
        let audio_on = global.writable.audio_on;
        let music_on = global.writable.music_on;
        let sounds_on = global.writable.sounds_on;
        let speech_on = global.writable.speech_on;
        let sounds_3d_on = global.sounds_3d_on;
        drop(global);

        if let Some(manager) = game_engine::common::audio::game_audio::get_global_audio_manager() {
            if let Ok(mut audio) = manager.lock() {
                // C++ GameEngine.cpp:537-540 TheAudio->setOn per affect.
                audio.set_on(
                    audio_on && music_on,
                    generals_game_domain::audio::AudioAffect::Music,
                );
                audio.set_on(
                    audio_on && sounds_on,
                    generals_game_domain::audio::AudioAffect::Sound,
                );
                audio.set_on(
                    audio_on && sounds_3d_on,
                    generals_game_domain::audio::AudioAffect::Sound3D,
                );
                audio.set_on(
                    audio_on && speech_on,
                    generals_game_domain::audio::AudioAffect::Speech,
                );
            }
        }

        if let Some(audio) = subsystem_manager.get_mut::<AudioManagerSubsystem>() {
            audio.apply_startup_channel_flags(
                audio_on,
                music_on,
                sounds_on,
                sounds_3d_on,
                speech_on,
            );
        }
    }

    pub(super) fn allow_debug_startup_flags() -> bool {
        // PARITY_NOTE: C++ gates debug flags on internal builds only.
        // Rust allows -noaudio and similar flags in all builds for cross-platform compatibility.
        true
    }

    pub(super) fn remove_legacy_duplicate_inizh_big_best_effort() {
        let legacy_path = std::path::Path::new("Data").join("INI").join("INIZH.big");
        if !legacy_path.exists() {
            return;
        }

        match std::fs::remove_file(&legacy_path) {
            Ok(()) => info!(
                "Removed legacy duplicate INI archive to match C++ startup cleanup: {}",
                legacy_path.display()
            ),
            Err(err) => warn!(
                "Failed to remove legacy duplicate INI archive '{}': {}",
                legacy_path.display(),
                err
            ),
        }
    }

    pub(super) fn hide_control_bar(&mut self) {
        // C++ GameEngine::init / HideControlBar — hide the live WND parent.
        #[cfg(feature = "game_client")]
        {
            self.hide_owned_control_bar(true);
        }
        // Soft GameHUD visibility stays paired for construction-ghost residual.
        if self.game_hud_mut().hud_visible() {
            self.game_hud_mut().toggle_visibility();
        }
    }

    pub(super) fn apply_fps_limit_overrides_from_raw_args(
        raw_args: &[String],
        writable: &mut game_engine::common::command_line::WritableGlobalData,
    ) {
        // C++ parity: process `-nofpslimit`/`-fps` in original argv order.
        // This preserves precedence when both are present.
        let mut arg_index = 1usize;
        while arg_index < raw_args.len() {
            let raw = raw_args[arg_index].trim();
            if !raw.starts_with('-') {
                arg_index += 1;
                continue;
            }

            let mut option = raw.trim_start_matches('-');
            let mut inline_value: Option<&str> = None;
            if let Some((name, value)) = option.split_once('=') {
                option = name;
                inline_value = Some(value);
            }

            match option.to_ascii_lowercase().as_str() {
                "nofpslimit" => {
                    writable.use_fps_limit = false;
                    writable.frames_per_second_limit = 30000;
                }
                "fps" => {
                    if let Some(value) =
                        Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                    {
                        writable.frames_per_second_limit =
                            Self::parse_startup_i32_like_atoi(&value);
                    }
                }
                _ => {}
            }

            arg_index += 1;
        }
    }

    pub(super) fn apply_ordered_startup_overrides_from_raw_args(
        raw_args: &[String],
        writable: &mut game_engine::common::command_line::WritableGlobalData,
        allow_debug_flags: bool,
    ) {
        let mut arg_index = 1usize;
        while arg_index < raw_args.len() {
            let raw = raw_args[arg_index].trim();
            if !raw.starts_with('-') {
                arg_index += 1;
                continue;
            }

            let mut option = raw.trim_start_matches('-');
            let mut inline_value: Option<&str> = None;
            if let Some((name, value)) = option.split_once('=') {
                option = name;
                inline_value = Some(value);
            }

            match option.to_ascii_lowercase().as_str() {
                "win" | "windowed" | "w" => {
                    writable.windowed = true;
                }
                "fullscreen" | "f" | "nowin" => {
                    writable.windowed = false;
                }
                "particleedit" => {
                    writable.particle_edit = true;
                    writable.win_cursors = true;
                    writable.windowed = true;
                }
                "quickstart" => {
                    writable.shell_map_on = false;
                    writable.animate_windows = false;
                    writable.play_sizzle = false;

                    if cfg!(any(debug_assertions, feature = "internal")) {
                        writable.play_intro = false;
                        writable.after_intro = true;
                    }
                }
                "nologo" | "nointro" => {
                    if allow_debug_flags {
                        writable.play_intro = false;
                        writable.after_intro = true;
                        writable.play_sizzle = false;
                    }
                }
                "noshellmap" => {
                    writable.shell_map_on = false;
                }
                "noshellanim" => {
                    if allow_debug_flags {
                        writable.animate_windows = false;
                    }
                }
                "noaudio" => {
                    if allow_debug_flags {
                        writable.audio_on = false;
                        writable.speech_on = false;
                        writable.sounds_on = false;
                        writable.music_on = false;
                    }
                }
                "novideo" => {
                    writable.video_on = false;
                }
                "noshowclientphysics" => {
                    writable.show_client_physics = false;
                }
                "scriptdebug" => {
                    writable.script_debug = true;
                    writable.win_cursors = true;
                }
                "wincursors" => {
                    if allow_debug_flags {
                        writable.win_cursors = true;
                    }
                }
                "nomusic" => {
                    writable.music_on = false;
                }
                "nodraw" => {
                    if allow_debug_flags {
                        writable.no_draw = true;
                    }
                }
                "noshaders" => {
                    writable.chip_set_type = 1;
                }
                "forcebenchmark" => {
                    if allow_debug_flags {
                        writable.force_benchmark = true;
                    }
                }
                "nomovecamera" => {
                    if allow_debug_flags {
                        writable.disable_camera_movement = true;
                    }
                }
                "constantdebug" => {
                    if allow_debug_flags {
                        writable.constant_debug_update = true;
                    }
                }
                "showteamdot" => {
                    if allow_debug_flags {
                        writable.show_team_dot = true;
                    }
                }
                "nofpslimit" => {
                    if allow_debug_flags {
                        writable.use_fps_limit = false;
                        writable.frames_per_second_limit = 30000;
                    }
                }
                "buildmapcache" | "buildcache" => {
                    if allow_debug_flags {
                        writable.build_map_cache = true;
                    }
                }
                "updateimages" | "updatedds" => {
                    if allow_debug_flags {
                        writable.should_update_tga_to_dds = true;
                    }
                }
                "fps" => {
                    if allow_debug_flags {
                        if let Some(value) =
                            Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                        {
                            writable.frames_per_second_limit =
                                Self::parse_startup_i32_like_atoi(&value);
                        }
                    }
                }
                "seed" => {
                    if allow_debug_flags {
                        if let Some(value) =
                            Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                        {
                            writable.fixed_seed = Self::parse_startup_i32_like_atoi(&value);
                        }
                    }
                }
                "jumptoframe" => {
                    if allow_debug_flags {
                        if let Some(value) =
                            Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                        {
                            writable.no_draw = Self::parse_startup_i32_like_atoi(&value) != 0;
                            writable.use_fps_limit = false;
                            writable.frames_per_second_limit = 30000;
                        }
                    }
                }
                "netminplayers" => {
                    if allow_debug_flags {
                        if let Some(value) =
                            Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                        {
                            writable.net_min_players = Self::parse_startup_i32_like_atoi(&value);
                        }
                    }
                }
                "playstats" => {
                    if let Some(value) =
                        Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                    {
                        writable.play_stats = Self::parse_startup_i32_like_atoi(&value);
                    }
                }
                "benchmark" if allow_debug_flags => {
                    if let Some(value) =
                        Self::consume_startup_value(raw_args, &mut arg_index, inline_value)
                    {
                        let parsed = Self::parse_startup_i32_like_atoi(&value);
                        writable.benchmark_timer = parsed;
                        writable.play_stats = parsed;
                    }
                }
                _ => {}
            }

            arg_index += 1;
        }
    }

    pub(super) fn consume_startup_value(
        raw_args: &[String],
        arg_index: &mut usize,
        inline_value: Option<&str>,
    ) -> Option<String> {
        if let Some(value) = inline_value {
            return Some(value.to_string());
        }

        if *arg_index + 1 < raw_args.len() {
            *arg_index += 1;
            return Some(raw_args[*arg_index].trim().to_string());
        }

        None
    }

    pub(super) fn parse_startup_i32_like_atoi(value: &str) -> i32 {
        value.trim().parse::<i32>().unwrap_or(0)
    }

    pub(super) fn has_command_line_option_case_insensitive(
        command_line: &CommandLineArgs,
        option: &str,
    ) -> bool {
        command_line
            .options
            .keys()
            .any(|name| name.eq_ignore_ascii_case(option))
    }

    pub(super) fn command_line_option_value_case_insensitive(
        command_line: &CommandLineArgs,
        option: &str,
    ) -> Option<String> {
        command_line.options.iter().find_map(|(name, value)| {
            if name.eq_ignore_ascii_case(option) {
                value.clone()
            } else {
                None
            }
        })
    }

    pub(super) fn startup_initial_file_from_command_line(
        command_line: &CommandLineArgs,
        allow_debug_flags: bool,
    ) -> Option<String> {
        if !allow_debug_flags {
            return None;
        }

        let runtime_initial_file = {
            let global = game_engine::common::global_data::read();
            global.writable.initial_file.trim().to_string()
        };
        if !runtime_initial_file.is_empty() {
            return Some(runtime_initial_file);
        }

        Self::command_line_option_value_case_insensitive(command_line, "file")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    pub(super) fn split_startup_initial_file(
        initial_file: Option<String>,
    ) -> (Option<String>, Option<String>) {
        let Some(initial_file) = initial_file else {
            return (None, None);
        };

        let lower = initial_file.to_ascii_lowercase();
        if lower.ends_with(".map") {
            (Some(initial_file), None)
        } else if lower.ends_with(".rep") {
            (None, Some(initial_file))
        } else {
            (None, None)
        }
    }

    pub(super) fn sync_after_intro_when_intro_disabled() {
        let mut global = game_engine::common::global_data::write();
        if !global.writable.play_intro {
            global.writable.after_intro = true;
        }
    }



    /// Create GPU buffers for all loaded W3D models
    pub(super) fn create_model_buffers(
        loaded_models: &HashMap<String, Arc<W3DModel>>,
        device: &wgpu::Device,
        model_buffers: &mut HashMap<String, (wgpu::Buffer, wgpu::Buffer, u32)>,
    ) -> Result<()> {
        info!(
            "🔧 Creating GPU buffers for {} loaded models...",
            loaded_models.len()
        );

        // Keep track of processed models to avoid duplicates
        let mut processed_models: std::collections::HashSet<*const W3DModel> =
            std::collections::HashSet::new();

        for (model_key, w3d_model) in loaded_models {
            // Skip if we've already processed this exact model instance
            let model_ptr = w3d_model.as_ref() as *const W3DModel;
            if processed_models.contains(&model_ptr) {
                continue;
            }
            processed_models.insert(model_ptr);

            for (mesh_idx, mesh) in w3d_model.meshes.iter().enumerate() {
                let mesh_key = format!("{}_{}", model_key, mesh_idx);

                // Skip if buffer already exists
                if model_buffers.contains_key(&mesh_key) {
                    continue;
                }

                // Convert W3D vertices to C++ SAGE VertexFormatXYZNDUV2 format
                let material_color = mesh.material.diffuse_color;
                let vertices: Vec<VertexXYZNDUV2> = mesh
                    .vertices
                    .iter()
                    .map(|v| {
                        // Pack diffuse color as RGBA bytes (D3D8 style)
                        let r = ((v.color[0] * material_color.x * 255.0) as u32).min(255);
                        let g = ((v.color[1] * material_color.y * 255.0) as u32).min(255);
                        let b = ((v.color[2] * material_color.z * 255.0) as u32).min(255);
                        let a = ((v.color[3] * 255.0) as u32).min(255);
                        let diffuse_packed = (a << 24) | (r << 16) | (g << 8) | b;

                        VertexXYZNDUV2 {
                            position: v.position,
                            normal: v.normal,
                            diffuse: diffuse_packed,
                            tex_coords0: v.uv,       // Primary texture coordinates
                            tex_coords1: [0.0, 0.0], // Secondary UV for multi-texturing
                        }
                    })
                    .collect();

                // Create vertex buffer
                let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&format!("{} Vertex Buffer", mesh_key)),
                    contents: bytemuck::cast_slice(&vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });

                // Convert indices to u16 format
                let indices: Vec<u16> = mesh.indices.iter().map(|&i| i as u16).collect();
                let index_count = indices.len() as u32;

                // Create index buffer
                let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(&format!("{} Index Buffer", mesh_key)),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                });

                let buffer_data = (vertex_buffer, index_buffer, index_count);
                model_buffers.insert(mesh_key.clone(), buffer_data);

                info!(
                    "✅ Created GPU buffers for mesh: {} ({} vertices, {} indices)",
                    mesh_key,
                    vertices.len(),
                    index_count
                );
            }
        }

        info!(
            "📦 Created GPU buffers for {} model meshes total",
            model_buffers.len()
        );
        Ok(())
    }
}

#[path = "boot/ocl_content.rs"]
mod ocl_content;

#[cfg(test)]
#[path = "camera_movement_boot_tests.rs"]
mod camera_movement_rules_tests;

#[cfg(test)]
#[path = "boot/terrain_lod_tests.rs"]
mod terrain_lod_tests;

#[cfg(test)]
mod loose_ini_authority_tests {
    use super::*;
    #[test]
    fn startup_keeps_direct_paths_settings_but_rejects_generated_extraction() {
        let root = tempfile::tempdir().unwrap();
        let explicit = root.path().join("GameData.ini");
        let settings = "[Paths]\nUserDataPath = UserData\n";
        std::fs::write(&explicit, settings).unwrap();
        assert_eq!(
            CnCGameEngine::read_startup_ini_candidate(&explicit, false).as_deref(),
            Some(settings)
        );
        let generated = root.path().join("Generated.ini");
        std::fs::write(&generated, b".ini\0\0Table\xff").unwrap();
        assert!(CnCGameEngine::read_startup_ini_candidate(&generated, true).is_none());
        // Existing direct read_to_string failure still falls through; no lossy decode.
        assert!(CnCGameEngine::read_startup_ini_candidate(&generated, false).is_none());
        let genuine = root.path().join("Genuine.ini");
        let text = "GameData\n MapName = RealMap.map\nEnd\n";
        std::fs::write(&genuine, text).unwrap();
        assert_eq!(
            CnCGameEngine::read_startup_ini_candidate(&genuine, true).as_deref(),
            Some(text)
        );
    }
}

#[path = "boot/armor_content.rs"]
mod armor_content;
pub(crate) use armor_content::armor_definitions_from_texts;

#[cfg(feature = "game_client")]
fn movie_install_root(archive: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(archive);
    if !path.file_name()?.eq_ignore_ascii_case("INIZH.big") {
        return None;
    }
    path.parent().filter(|p| !p.as_os_str().is_empty()).map(std::path::Path::to_owned)
}

#[cfg(all(test, feature = "game_client"))]
#[test]
fn movie_install_root_uses_the_receiving_zero_hour_archive() {
    assert_eq!(
        movie_install_root("Game Install/iniZH.BIG"),
        Some(std::path::PathBuf::from("Game Install"))
    );
    assert_eq!(movie_install_root("Mods/Video.big"), None);
    assert_eq!(movie_install_root("INIZH.big"), None);
}
