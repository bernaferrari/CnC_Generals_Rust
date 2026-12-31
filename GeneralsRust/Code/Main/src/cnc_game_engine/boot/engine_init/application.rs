//! Application initialization in GameEngine.cpp order, before match construction.
use super::*;

impl CnCGameEngine {
    pub(super) async fn load_application(
        boot: EngineBoot,
        profile: &mut StartupProfile,
        application_services: &mut ApplicationServices,
    ) -> Result<StartupApplication> {
        let EngineBoot {
            window,
            mut command_line,
            host,
        } = boot;
        let application_paths = &profile.settings;
        let (images, prewarmed_workers, host_gpu) = match host {
            StartupHost::Application { images, workers } => (images, Some(workers), None),
            StartupHost::SharedDevice(gpu) => (Vec::new(), None, Some(gpu)),
        };
        let archive_images = images.as_slice();
        if host_gpu.is_none() && !RuntimeHostBridge::is_headless_mode(&command_line) {
            crate::config::mod_selection::ModSelection::apply(
                application_paths.root(),
                Arc::make_mut(&mut command_line),
            );
        }
        let no_audio_command_line = EngineBoot::audio_disabled(&command_line);
        if no_audio_command_line {
            info!("🔇 Audio disabled via -noaudio");
        }
        if command_line.quick_start {
            info!("⚡ QuickStart enabled: skipping intro sequences (handled by SAGE runtime).");
        }

        let runtime_host_headless =
            host_gpu.is_some() || RuntimeHostBridge::is_headless_mode(command_line.as_ref());
        let (size, engine_config) = Self::startup_surface(&window, runtime_host_headless);
        #[cfg(not(target_arch = "wasm32"))]
        let workers = prewarmed_workers
            .unwrap_or_else(|| StartupPrewarmWorkers::start(None, !no_audio_command_line));
        #[cfg(not(target_arch = "wasm32"))]
        let startup_headless_ww3d_worker = workers.headless_ww3d;
        #[cfg(target_arch = "wasm32")]
        let startup_headless_ww3d_worker = None;

        let (services, mut subsystem_manager) =
            Self::initialize_application_subsystems(
                application_paths,
                application_services,
                archive_images,
            )?;
        let command_line_timer = BootStageTimer::start("boot.command_line_overrides");
        Self::apply_command_line_overrides(&command_line);
        command_line_timer.finish();

        // Profile discovery deliberately uses the base UserDataLeafName. Once
        // the profile is fixed, load the selected GameData for the simulation,
        // and keep the same mount for early definitions such as Eva.ini.
        let selected_mod = command_line
            .mod_dir
            .as_deref()
            .or(command_line.mod_big.as_deref())
            .map(std::path::Path::new);
        // Before anything is read: an edit from here on is a change.
        let mod_stamp = engine::mod_reload::stamp(selected_mod);
        let mod_sources = Self::mount_startup_mod(
            selected_mod,
            archive_images,
            &services.world.common().application,
        )?;
        let (fps_limiter, startup_terrain_lod) = Self::capture_startup_lod();
        let audio = Self::initialize_startup_audio(
            &mut subsystem_manager,
            archive_images,
            #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
            workers.audio_sink,
        );
        // C++ parity: initialize startup RNG stream during engine init.
        let random_init_timer = BootStageTimer::start("boot.random_init");
        game_engine::common::random_value::init_random();
        random_init_timer.finish();
        let duplicate_probe_timer = BootStageTimer::start("boot.duplicate_inizh_probe");
        Self::remove_legacy_duplicate_inizh_big_best_effort();
        duplicate_probe_timer.finish();

        let campaign_manager =
            Self::initialize_campaign_saves(application_services, application_paths);
        if !subsystem_manager.is_initialized() {
            warn!("Subsystem manager available but not initialized");
        }

        let mut render = Self::initialize_startup_graphics(
            &window,
            &command_line,
            engine_config,
            runtime_host_headless,
            host_gpu.as_ref(),
            startup_headless_ww3d_worker,
        )
        .await?;
        let (receiving_object_sources, application_assets, asset_duration) =
            Self::load_startup_assets(
                &mut render,
                runtime_host_headless,
                archive_images,
                selected_mod,
                &audio.device,
                application_paths,
            )
            .await?;

        if let Some(sources) = mod_sources {
            profile.sources = sources;
            profile
                .settings
                .apply_mod(profile.sources.iter().map(|(_, text)| text))?;
        }
        Ok(StartupApplication {
            application: ApplicationHost {
                application_assets,
                mod_stamp,
                subsystem_manager,
                command_line,
                subsystem_app_active: false,
                #[cfg(gpui_menu_native)]
                gpui_menu: None,
                is_windowed: window.fullscreen().is_none(),
                window,
                native_display: engine::native_display::NativeDisplayState::new(),
            },
            services,
            render,
            audio,
            objects: receiving_object_sources,
            campaign: campaign_manager,
            terrain_lod: startup_terrain_lod,
            fps_limiter,
            size,
            headless: runtime_host_headless,
            asset_duration,
        })
    }
    fn initialize_application_subsystems(
        application_paths: &StartupSettings,
        application_services: &mut ApplicationServices,
        archive_images: &[ArchiveImage],
    ) -> Result<(StartupServices, SubsystemManager)> {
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
        let services = StartupServices {
            world: gamelogic::system::engine_stores::active_services(),
            main: crate::main_services::main_services(),
        };
        // Keep command-line language and mounted localization directories on
        // this application when the provisional or map world is replaced.
        services
            .world
            .common()
            .application
            .extension(|| services.main.localization.clone());

        // Publish that accepted root around callbacks that still read common preferences.
        let subsystem_registration_timer = BootStageTimer::start("boot.subsystem_registration");
        let mut subsystem_manager = crate::subsystem_manager::SubsystemManager::new();
        subsystem_registration_timer.finish();
        let subsystem_init_timer = BootStageTimer::start("boot.subsystem_manager_initialize");
        application_paths
            .initialize_with_admitted_paths(|| {
                subsystem_manager.initialize_for_user_data(
                    Some(application_paths.root()),
                    application_services,
                    archive_images,
                )
            })
            .map_err(|err| warn!("Subsystem manager initialization failed: {err}"))
            .ok();
        subsystem_init_timer.finish();
        Ok((services, subsystem_manager))
    }

    fn mount_startup_mod(
        selected_mod: Option<&Path>,
        archive_images: &[ArchiveImage],
        application_channels: &ApplicationChannels,
    ) -> Result<Option<GameDataSources>> {
        let Some(path) = selected_mod else {
            return Ok(None);
        };
        crate::assets::archive::init_archive_file_system_with_images(archive_images)?;
        let archive = crate::assets::archive::get_archive_file_system()
            .ok_or_else(|| anyhow::anyhow!("Startup archive unavailable for selected mod"))?;
        if let Err(error) = lock_or_recover(&archive).mount_selected_mod(path) {
            warn!(
                "Could not mount mod '{}': {error}. Using base data.",
                path.display()
            );
            return Ok(None);
        }
        {
            let mut files = application_channels
                .file_system
                .lock()
                .map_err(|_| anyhow::anyhow!("Common filesystem unavailable for mod"))?;
            for layer in crate::config::mod_selection::layers(path) {
                files.mount_user_mod(&layer)?;
            }
        }
        Self::load_startup_game_data_with_images(None, archive_images)
            .map(Some)
            .map_err(anyhow::Error::msg)
    }

    fn capture_startup_lod() -> (engine::fps_limiter::FpsLimiterState, StartupTerrainLod) {
        // C++ GameEngine::init (GameEngine.cpp:360-361): TheGameLODManager
        // after parseCommandLine, before Water/Weather INI. It loads
        // GameLOD.ini and applies the player's detail, or without a choice
        // the one that suits this machine's graphics chip. Live execute cap reads the resulting
        // GlobalData.writable.frames_per_second_limit / use_fps_limit
        // (GameEngine.cpp:535 setFramesPerSecondLimit).
        let game_lod_timer = BootStageTimer::start("boot.game_lod_options");
        game_engine::common::game_lod::load_game_lod_ini_and_options(super::graphics_chip);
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
                global.terrain.use_trees,
            )
        };
        let startup_terrain_lod = StartupTerrainLod::capture(
            &gamelogic::system::engine_stores::active_services()
                .common()
                .ini
                .game_lod
                .read(),
            startup_use_trees,
        );
        lod_capture_timer.finish();
        let limiter =
            engine::fps_limiter::FpsLimiterState::new(fps_configured_rate, fps_configured_enabled);
        (limiter, startup_terrain_lod)
    }

    fn initialize_startup_audio(
        subsystem_manager: &mut SubsystemManager,
        archive_images: &[ArchiveImage],
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        prewarmed_audio_sink: Option<
            std::thread::JoinHandle<Option<Arc<rodio::MixerDeviceSink>>>,
        >,
    ) -> StartupAudio {
        // C++ GameEngine::init createAudioManager / TheAudio (GameEngine.cpp:410).
        // This is one of the largest formerly silent blocks: AudioManager::init,
        // rodio device/output setup, and the ordered AudioSettings/Music/
        // SoundEffects/Speech/Voice/MiscAudio INI chain all occur inside.
        let native_audio_timer = BootStageTimer::start("boot.native_audio_initialize");
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        let output_ready = {
            let sink = prewarmed_audio_sink.and_then(|worker| worker.join().ok().flatten());
            let ready = sink.is_some();
            game_engine::common::audio::game_audio::install_prewarmed_rodio_sink(sink);
            ready
        };
        #[cfg(all(feature = "game_client", target_arch = "wasm32"))]
        let output_ready = false;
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
            let mut owner = engine::menu_audio::NativeMenuAudioService::default();
            owner.bind_instance(
                std::sync::Arc::clone(&native_audio_device),
                audio_instance.clone(),
            );
            owner
        };
        audio_binding_timer.finish();

        #[cfg(feature = "game_client")]
        let eva_speaker = Self::load_startup_eva(archive_images);

        let audio_flags_timer = BootStageTimer::start("boot.audio_channel_flags");
        Self::apply_startup_audio_channel_flags(subsystem_manager);
        audio_flags_timer.finish();
        StartupAudio {
            #[cfg(feature = "game_client")]
            output_ready,
            device: native_audio_device,
            #[cfg(feature = "game_client")]
            instance: audio_instance,
            #[cfg(feature = "game_client")]
            menu: menu_audio,
            #[cfg(feature = "game_client")]
            speaker: eva_speaker,
        }
    }

    fn initialize_campaign_saves(
        application_services: &mut ApplicationServices,
        application_paths: &StartupSettings,
    ) -> crate::save_load::CampaignManager {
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
        campaign_manager
    }

    async fn initialize_startup_graphics(
        window: &Arc<HostWindow>,
        command_line: &CommandLineArgs,
        engine_config: EngineConfig,
        runtime_host_headless: bool,
        host_gpu: Option<&ww3d_engine::HostGpu>,
        startup_headless_ww3d_worker: Option<StartupHeadlessWw3dWorker>,
    ) -> Result<Box<RenderHost>> {
        let ww3d_timer = BootStageTimer::start("boot.ww3d_engine_initialize");
        let ww3d = if let Some(host) = host_gpu {
            ww3d_engine::init_headless_on(engine_config, host).map_err(|err| {
                anyhow::anyhow!("Failed to initialize WW3D instance engine: {err:?}")
            })?
        } else if runtime_host_headless || window.uses_offscreen_target() {
            Self::init_startup_headless_ww3d(startup_headless_ww3d_worker, engine_config)
                .await
                .map_err(|err| {
                    anyhow::anyhow!("Failed to initialize WW3D headless engine: {err}")
                })?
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
        let render_pipeline = RenderPipeline::initialize(ww3d.clone(), &graphics_system)?;
        pipeline_timer.finish();
        Ok(Box::new(RenderHost {
            ww3d,
            graphics_system,
            render_pipeline,
            render_interpolation: command_line.has_option("interpolate"),
            draw_module_name_cache: Default::default(),
            kind_name_cache: Default::default(),
            needs_scene_recollect: false,
            presentation_defer: PresentationDefer::default(),
            host_direct_visual_world_epoch: 1,
            #[cfg(feature = "game_client")]
            settled_drawables: Default::default(),
        }))
    }

    async fn load_startup_assets(
        render: &mut RenderHost,
        headless: bool,
        archive_images: &[ArchiveImage],
        selected_mod: Option<&Path>,
        native_audio_device: &Mutex<game_engine::common::audio::game_audio::AudioManager>,
        application_paths: &StartupSettings,
    ) -> Result<(ObjectSourceSnapshot, Arc<StartupAssets>, Duration)> {
        // Compile overlays while archive assets are admitted, then install them
        // on this same pipeline before any world is loaded.
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        let overlay_worker = if headless {
            None
        } else {
            render.render_pipeline.compile_order_overlays()
        };
        render
            .render_pipeline
            .set_render_interpolation_enabled(render.render_interpolation);
        if render.render_interpolation {
            info!(
                "Render interpolation enabled (-interpolate): unit transforms blend between 30Hz logic frames"
            );
        }

        // C++ parity: BIG archives MUST be initialized BEFORE asset manager so textures/INI can be read
        info!("📦 Initializing BIG archive file system...");
        let big_archive_timer = BootStageTimer::start("boot.big_archive_initialize");
        if let Err(err) =
            crate::assets::archive::init_archive_file_system_with_images(archive_images)
        {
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
                render.graphics_system.device_arc().as_ref(),
                render.graphics_system.queue_arc().as_ref(),
                archive_images,
                selected_mod,
                |manager| {
                    engine::object_ini_boot::capture_receiving_object_sources(
                        manager,
                        &crate::assets::object_ini_boot::startup_ini_disk_roots(),
                    )
                    .map_err(anyhow::Error::msg)
                },
            )
            .await?;
        let asset_duration = asset_timer.finish();

        let startup_music_timer = BootStageTimer::start("boot.startup_music_definitions");
        if let Err(error) = Self::load_startup_music_definitions(
            &application_assets,
            native_audio_device,
            application_paths.root(),
        ) {
            warn!("Startup music definitions unavailable: {error}");
        }
        startup_music_timer.finish();

        // The scene renderer was created before the archive-backed application
        // assets. Bind its lazy pass-texture resolver now to this engine's
        // retained asset owner rather than a process-global lookup.
        render
            .render_pipeline
            .bind_application_assets(Arc::clone(&application_assets));

        let big_reader_timer = BootStageTimer::start("boot.big_archive_texture_reader");
        if let Err(err) = crate::assets::archive::init_big_archive_file_reader() {
            warn!(
                "BIG archive texture reader init failed: {err}. Continuing without archive texture reader."
            );
        }
        big_reader_timer.finish();
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        if let Some(worker) = overlay_worker {
            let (selection, ribbon) = worker
                .join()
                .map_err(|_| anyhow::anyhow!("Order overlay compilation failed"))?;
            render
                .render_pipeline
                .install_order_overlays(selection, ribbon);
        }
        info!(
            "BIG archive texture reader wired ({:.2}s total asset setup)",
            asset_duration.as_secs_f32()
        );
        Ok((receiving_object_sources, application_assets, asset_duration))
    }

    // C++ Eva::init loads the receiving application's ordered speaker definitions.
    #[cfg(feature = "game_client")]
    fn load_startup_eva(archive_images: &[ArchiveImage]) -> game_client::eva::Eva {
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
    }
}
