//! Core `CnCGameEngine::new_with_startup` initialization sequence.
use super::super as engine;
use super::ini_baselines::{overlay_startup_rules, overlay_startup_rules_from};
use super::*;
use crate::subsystem_manager::SubsystemManager;
use engine::object_ini_boot::ObjectSourceSnapshot;
use engine::shell::{StartupCameraRules, StartupDefinitions, StartupServices, StartupTarget};
use game_engine::common::common_services::ApplicationChannels;
use game_engine::common::user_preferences::UserPreferences;

mod application;
mod client;

struct StartupLaunch {
    audio_startup_requires_quit: bool,
    build_map_cache: bool,
    #[cfg(feature = "game_client")]
    client_initial_file: String,
}

struct StartupMap {
    start_in_menu: bool,
    load: StartupLoadState,
    #[cfg(feature = "game_client")]
    client_initial_file: String,
}

struct StartupAudio {
    #[cfg(feature = "game_client")]
    output_ready: bool,
    device: Arc<Mutex<game_engine::common::audio::game_audio::AudioManager>>,
    #[cfg(feature = "game_client")]
    instance: game_engine::common::audio::AudioInstance,
    #[cfg(feature = "game_client")]
    menu: engine::menu_audio::NativeMenuAudioService,
    #[cfg(feature = "game_client")]
    speaker: game_client::eva::Eva,
}

struct StartupCamera {
    camera: StartupCameraRules,
    options: UserPreferences,
    options_path: PathBuf,
}

/// Resources that must exist before constructing a match or starting its loader.
/// The archive images and worker handles are consumed during application setup.
struct StartupApplication {
    application: ApplicationHost,
    services: StartupServices,
    render: Box<RenderHost>,
    audio: StartupAudio,
    objects: ObjectSourceSnapshot,
    campaign: crate::save_load::CampaignManager,
    terrain_lod: StartupTerrainLod,
    fps_limiter: engine::fps_limiter::FpsLimiterState,
    size: winit::dpi::LogicalSize<u32>,
    headless: bool,
    asset_duration: Duration,
}

impl SaveSession {
    fn open(application_paths: &StartupSettings) -> Result<Self> {
        let mut save_file_manager =
            SaveFileManager::with_save_directory(application_paths.save_directory());
        save_file_manager
            .init()
            .map_err(|err| anyhow::anyhow!("Save file manager init failed: {err}"))?;
        Ok(Self {
            #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
            save_capture: Default::default(),
            save_file_manager,
            autosave_clock: Default::default(),
            pending_popup_save_slot: None,
            pending_popup_save_display_name: None,
        })
    }
}

impl MatchTransition {
    fn loading(
        campaign_manager: crate::save_load::CampaignManager,
        map_victory_rules: Arc<crate::game_logic::victory_conditions::MapVictoryRules>,
        command_line: &CommandLineArgs,
    ) -> Self {
        let application_map_fallback =
            CnCGameEngine::startup_map_name(command_line).map(str::to_owned);

        Self {
            // Default boot flow should land in the menu unless explicitly quick-starting.
            current_state: GameState::Loading,
            pending_state: None,
            campaign_manager,
            map_victory_rules,
            default_starting_cash: crate::game_logic::Player::DEFAULT_STARTING_MONEY,
            rejected_native_worlds: Default::default(),
            application_map_fallback,
            last_new_game_identity: None,
            pending_match_start: None,
            #[cfg(feature = "game_client")]
            source_new_game_background: None,
        }
    }
}

impl CnCGameEngine {
    pub(super) async fn new_with_startup(
        boot: EngineBoot,
        mut profile: StartupProfile,
        services: &mut ApplicationServices,
    ) -> Result<Self> {
        let timer = InitTimer::new("Engine initialization");
        let loaded = Self::load_application(boot, &mut profile, services).await?;
        let asset_duration = loaded.asset_duration;
        let (mut engine, launch) = Self::start_session(loaded, &profile)?;
        engine
            .finish_startup(launch, &profile.sources, timer, asset_duration)
            .await?;
        Ok(engine)
    }

    fn start_session(
        loaded: StartupApplication,
        profile: &StartupProfile,
    ) -> Result<(Self, StartupLaunch)> {
        let StartupApplication {
            application,
            mut render,
            audio,
            ..
        } = loaded;
        let window = &application.window;
        let command_line = &application.command_line;
        let application_assets = &application.application_assets;
        let application_paths = &profile.settings;
        let message_processor = Self::startup_message_processor(window);
        #[cfg(feature = "game_client")]
        let audio_startup_requires_quit = Self::startup_audio_should_quit(
            EngineBoot::audio_disabled(command_line),
            audio.output_ready,
            Self::retry_audio_output,
        );
        // A simulation host needs the event catalog but has no output device to probe.
        #[cfg(not(feature = "game_client"))]
        let audio_startup_requires_quit = false;

        let camera_settings =
            Self::load_startup_camera(&profile.sources, application_paths, command_line)?;
        let (mut game_logic, map_victory_rules) = Self::create_startup_world(
            &loaded.services.world.common().application,
            application_assets,
            &profile.sources,
            camera_settings.camera,
            &command_line.raw_args,
            loaded.terrain_lod,
        )?;

        let (recorder_inputs, resource_manager, saves) =
            Self::prepare_session_storage(&mut game_logic, application_paths)?;
        // Initialize minimap renderer now that we know the world bounds.
        let minimap_timer = BootStageTimer::start("boot.minimap_renderer_initialize");
        render.render_pipeline.initialize_minimap_renderer(
            render.graphics_system.device_arc(),
            render.graphics_system.queue_arc(),
            game_logic.world_bounds(),
        )?;
        minimap_timer.finish();

        let (build_map_cache, pointer) = PointerInput::startup_preferences();
        let launch = Self::prepare_startup_launch(
            loaded.services,
            &mut game_logic,
            command_line,
            application_assets,
            loaded.objects,
            camera_settings.camera,
            recorder_inputs,
            build_map_cache || audio_startup_requires_quit,
        )?;

        let ui_manager = Self::initialize_startup_view(
            &mut game_logic,
            loaded.size,
            &saves.save_file_manager,
            camera_settings.options,
            command_line.quick_start,
        )?;

        let transition = MatchTransition::loading(loaded.campaign, map_victory_rules, command_line);

        #[cfg(feature = "game_client")]
        let game_client = Self::create_startup_client(
            window,
            command_line,
            &camera_settings.options_path,
            audio.device,
            audio.instance,
        )?;

        let engine_assembly_timer = BootStageTimer::start("boot.engine_struct_assembly");
        let host = InteractiveHost {
            headless: loaded.headless,
            golden_capture: engine::golden_capture::GoldenCapture::from_env(),
            active: RuntimeHostBridge::is_runtime_host_requested(command_line),
            ..Default::default()
        };
        let engine = Self {
            application,
            sound: HostAudio {
                #[cfg(feature = "game_client")]
                menu_audio: audio.menu,
                subsystem_audio_has_focus: true,
            },
            render,
            control: ClientControl::at_startup(
                message_processor,
                ui_manager,
                #[cfg(feature = "game_client")]
                game_client,
            ),
            transition,
            startup: EngineStartup::new(launch.load, launch.start_in_menu),
            shell: ShellSession::capture_application(),
            game_logic: engine::match_owner::MatchOwner::new(game_logic),
            live_multiplayer: None,
            last_presentation_frame: None,
            simulation: Default::default(),
            effects: Default::default(),
            saves,
            #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
            rewind: Default::default(),
            match_view: Default::default(),
            local: Default::default(),
            resource_manager,
            camera: Default::default(),
            clock: HostFrameClock::from_preferences(application_paths.root(), loaded.fps_limiter),
            keyboard: Default::default(),
            orders: Default::default(),
            pointer,
            voice: EvaPlayback {
                last_eva_low_power_count: 0,
                last_eva_insufficient_funds_count: 0,
                last_eva_base_under_attack_count: 0,
                last_eva_ally_under_attack_count: 0,
                eva_recipient: engine::eva_delivery::EvaRecipient::new(
                    #[cfg(feature = "game_client")]
                    audio.speaker,
                ),
            },
            selection: Default::default(),
            replay: ReplayControls {
                fast_forward: application_paths.replay_fast_forward(),
                seek_target: None,
            },
            current_player_id: 0,
            pause: Default::default(),
            overlays: Default::default(),
            host,
            outcome: Default::default(),
        };
        engine_assembly_timer.finish();
        Ok((
            engine,
            StartupLaunch {
                audio_startup_requires_quit,
                build_map_cache,
                #[cfg(feature = "game_client")]
                client_initial_file: launch.client_initial_file,
            },
        ))
    }

    async fn finish_startup(
        &mut self,
        launch: StartupLaunch,
        startup_sources: &[(&str, String)],
        total_timer: InitTimer,
        asset_duration: Duration,
    ) -> Result<()> {
        if launch.audio_startup_requires_quit {
            warn!(
                "Audio startup parity: music was not ready during init, marking engine as exiting"
            );
            self.exit_during_startup();
        }

        Self::initialize_cpp_startup_masks();

        #[cfg(feature = "game_client")]
        self.initialize_client_content(launch.client_initial_file)?;
        self.initialize_presentation_content(startup_sources)?;
        self.reset_startup_subsystems();

        self.hide_control_bar();

        if launch.build_map_cache {
            self.exit_during_startup();
        }
        if launch.build_map_cache || launch.audio_startup_requires_quit {
            return Ok(());
        }

        let stats = self.application.subsystem_manager.get_stats();
        let total_duration = total_timer.finish();
        info!(
            "Initialized {} subsystems in {:.2}s (assets {:.2}s)",
            stats.total_subsystems,
            total_duration.as_secs_f32(),
            asset_duration.as_secs_f32()
        );
        self.begin_shell_loading().await?;
        Ok(())
    }

    fn exit_during_startup(&mut self) {
        self.transition.current_state = GameState::Exiting;
        self.startup.target_state = None;
        self.startup.load_state = StartupLoadState::Complete;
    }

    pub(super) fn startup_surface(
        window: &HostWindow,
        headless: bool,
    ) -> (winit::dpi::LogicalSize<u32>, EngineConfig) {
        let (logical_w, logical_h) =
            engine::types::logical_window_extent_for_mode(window, headless);
        let size = winit::dpi::LogicalSize::new(logical_w, logical_h);
        let mut engine_config = EngineConfig::default();
        let target = if headless {
            // Offscreen captures and multi-instance tiles have a fixed requested extent.
            winit::dpi::PhysicalSize::new(logical_w, logical_h)
        } else {
            window.inner_size()
        };
        engine_config.width = target.width.max(1);
        engine_config.height = target.height.max(1);

        (size, engine_config)
    }

    fn prepare_startup_launch(
        services: StartupServices,
        game_logic: &mut GameLogic,
        command_line: &CommandLineArgs,
        application_assets: &Arc<StartupAssets>,
        receiving_object_sources: ObjectSourceSnapshot,
        camera: StartupCameraRules,
        recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
        skip_worker: bool,
    ) -> Result<StartupMap> {
        let file = Self::startup_initial_file_from_command_line(
            command_line,
            Self::allow_debug_startup_flags(),
        );
        let target = StartupTarget::from_initial_file(file, Self::configured_startup_shell_map);
        let start_in_menu = matches!(target, StartupTarget::Menu(_));
        let initial_file = match &target {
            StartupTarget::Map(path) => {
                let mut global = game_engine::common::global_data::write();
                global.writable.shell_map_on = false;
                global.writable.play_intro = false;
                path.as_str()
            }
            StartupTarget::Replay(path) => {
                info!("Replay startup override requested: {path}");
                path.as_str()
            }
            StartupTarget::Menu(_) => "",
        };
        #[cfg(feature = "game_client")]
        let client_initial_file = initial_file.to_owned();

        // C++ parity (GameEngine.cpp): if intro is disabled by INI/flags, startup enters
        // the post-intro state after shell-map validation.
        Self::sync_after_intro_when_intro_disabled();

        Self::admit_startup_player_settings(game_logic, application_assets)?;
        let startup_map_spawn_timer = BootStageTimer::start("boot.startup_map_worker_spawn");
        let startup_load_state = if skip_worker {
            StartupLoadState::Complete
        } else {
            let definitions = StartupDefinitions {
                simulation: engine::startup_definition_source::StartupSimulationRules::capture(
                    game_logic,
                ),
                objects: Arc::new(receiving_object_sources),
                camera,
                creation_lists: game_logic.ocl_application_definitions(),
                terrain: Arc::clone(game_logic.effective_terrain_definitions()),
                armor: game_logic
                    .current_armor_definitions()
                    .cloned()
                    .ok_or_else(|| {
                        anyhow::anyhow!("startup armor definitions were not admitted")
                    })?,
            };
            Self::spawn_startup_map_load(
                services,
                Arc::clone(application_assets),
                definitions,
                target,
                command_line.player_name.clone(),
                recorder_inputs,
            )
        };
        startup_map_spawn_timer.finish();
        Ok(StartupMap {
            start_in_menu,
            load: startup_load_state,
            #[cfg(feature = "game_client")]
            client_initial_file,
        })
    }

    fn initialize_startup_view(
        game_logic: &mut GameLogic,
        size: winit::dpi::LogicalSize<u32>,
        save_file_manager: &SaveFileManager,
        options: UserPreferences,
        quick_start: bool,
    ) -> Result<UIManager> {
        let defaults = Self::startup_camera_defaults_for(game_logic);
        let native_camera = engine::camera_height::CameraHeight::new(
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        let camera = &game_logic.view.session_view.camera;
        let (camera_position, camera_look) = native_camera.basis().pose(
            Vec3::ZERO,
            camera.camera_zoom,
            camera.camera_pitch_radians,
            camera.camera_yaw_radians,
        );
        let view_matrix = Mat4::look_at_rh(camera_position, camera_look, Vec3::Y);

        let ui_manager =
            Self::initialize_startup_ui(size, save_file_manager, options, quick_start, game_logic)?;

        // GameLogic created the default camera, then admitted the five application
        // policies above. Only the host viewport, native pose and matrices remain.
        let camera = &mut game_logic.view.session_view.camera;
        camera.viewport =
            crate::presentation_frame::camera::viewport::TacticalViewport::for_display(
                size.width,
                size.height,
            )
            .map_err(anyhow::Error::msg)?;
        camera.native_camera = native_camera;
        camera.camera_position = camera_position;
        camera.view_matrix = view_matrix;
        camera.projection_matrix = perspective_rh_from_horizontal_fov(
            DEFAULT_VIEW_FOV_RADIANS,
            size.width as f32 / size.height as f32,
            DEFAULT_VIEW_NEAR_CLIP,
            DEFAULT_VIEW_FAR_CLIP,
        );
        Ok(ui_manager)
    }

    fn load_startup_camera(
        startup_sources: &[(&str, String)],
        application_paths: &StartupSettings,
        command_line: &CommandLineArgs,
    ) -> Result<StartupCamera> {
        let camera_rules_timer = BootStageTimer::start("boot.camera_rules_options_load");
        let camera_options_path = application_paths.root().join("Options.ini");
        let mut camera = Self::load_camera_rules_baseline(startup_sources)?;
        // C++ GameEngine.cpp339 then357: application INI before CLI.
        // Reuse the actual ordered CLI decoder; never copy late GlobalData.
        camera.movement = Self::admit_camera_movement_startup_switches(
            camera.movement,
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
        Ok(StartupCamera {
            camera,
            options: camera_options,
            options_path: camera_options_path,
        })
    }

    fn prepare_session_storage(
        game_logic: &mut GameLogic,
        application_paths: &StartupSettings,
    ) -> Result<(
        game_engine::common::recorder::RecorderOwnerInputs,
        ResourceManager,
        SaveSession,
    )> {
        let persistence_timer = BootStageTimer::start("boot.recorder_resource_savefile_init");
        let recorder_inputs = Self::capture_recorder_application_inputs(
            game_logic.get_current_map_name().to_owned(),
            game_logic.timing.logic_base_seed,
            application_paths.root(),
        );
        game_logic
            .timing
            .replay_pending
            .reset_recorder_owned(recorder_inputs.clone());
        let resource_manager = ResourceManager::new();
        let saves = SaveSession::open(application_paths)?;
        persistence_timer.finish();
        Ok((recorder_inputs, resource_manager, saves))
    }

    fn admit_startup_player_settings(
        game_logic: &mut GameLogic,
        application_assets: &StartupAssets,
    ) -> Result<()> {
        // C++ GameEngine.cpp:399 initializes authored setup definitions before
        // client UI. Complete this once before the archive worker can run.
        let multiplayer_definitions_timer =
            BootStageTimer::start("boot.multiplayer_definitions_load");
        let max_beacons_per_player = Self::load_startup_multiplayer_definitions(application_assets)
            .map_err(anyhow::Error::msg)?;
        game_logic.admit_max_beacons_per_player(max_beacons_per_player);
        multiplayer_definitions_timer.finish();
        // TheMultiplayerSettings (GameEngine.cpp:399) belongs to this game
        // instance. Skirmish admission runs under the world's own
        // CommonServices, so hand the authored palette to the world
        // explicitly instead of relying on whichever services were active
        // during startup parsing.
        game_logic.definitions.player_setup.multiplayer_definitions = Some(std::sync::Arc::new(
            game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(Clone::clone),
        ));
        Ok(())
    }

    fn create_startup_world(
        application_channels: &Arc<game_engine::common::common_services::ApplicationChannels>,
        application_assets: &Arc<StartupAssets>,
        startup_sources: &[(&str, String)],
        camera: StartupCameraRules,
        raw_args: &[String],
        terrain_lod: StartupTerrainLod,
    ) -> anyhow::Result<(
        GameLogic,
        Arc<crate::game_logic::victory_conditions::MapVictoryRules>,
    )> {
        let startup_rules_timer = BootStageTimer::start("boot.startup_rules_ini_chain");
        let ocl_sources_timer = BootStageTimer::start("boot.ocl_sources_load");
        let ocl_sources =
            Self::load_ocl_application_sources(application_assets).map_err(anyhow::Error::msg)?;
        ocl_sources_timer.finish();

        let map_victory_timer = BootStageTimer::start("boot.map_victory_rules_load_parse");
        let map_victory_rule_sources =
            Self::load_map_victory_rule_sources(application_assets).map_err(anyhow::Error::msg)?;
        let map_victory_rules = Arc::new(
            crate::game_logic::victory_conditions::MapVictoryRules::from_ordered_sources(
                &map_victory_rule_sources,
            ),
        );
        map_victory_timer.finish();

        let armor_definitions_timer = BootStageTimer::start("boot.armor_definitions_load");
        let armor_definition_seed = Self::load_application_armor_definitions(application_assets)
            .map_err(anyhow::Error::msg)?;
        armor_definitions_timer.finish();

        let terrain_definitions_timer = BootStageTimer::start("boot.terrain_definitions_load");
        let terrain_definition_seed =
            Self::load_application_terrain_definitions(application_assets)
                .map_err(anyhow::Error::msg)?;
        terrain_definitions_timer.finish();
        use game_engine::common::ini::ini_game_data::{
            CombatBonusRules, HistoricDamageLimitRules, SellPercentageRules, TunnelCapacityRules,
        };
        let historic_damage_limit =
            overlay_startup_rules(startup_sources, HistoricDamageLimitRules::overlay_ini_text)?;
        let sell_percentage =
            overlay_startup_rules(startup_sources, SellPercentageRules::overlay_ini_text)?;
        let tunnel_capacity =
            overlay_startup_rules(startup_sources, TunnelCapacityRules::overlay_ini_text)?;
        let combat_bonus =
            overlay_startup_rules(startup_sources, CombatBonusRules::overlay_ini_text)?;
        let health = overlay_startup_rules(
            startup_sources,
            game_engine::common::ini::ini_game_data::ObjectHealthRules::overlay_ini_text,
        )?;
        application_channels.extension(|| health);
        let mut game_logic = GameLogic::in_application(application_channels);
        game_logic.bind_application_assets(Arc::clone(application_assets));
        game_logic.admit_combat_bonus_baseline(combat_bonus);
        game_logic.admit_tunnel_capacity_baseline(tunnel_capacity.max_capacity);
        game_logic.admit_historic_damage_limit(historic_damage_limit.frames);
        game_logic.admit_sell_percentage(sell_percentage.percentage);
        game_logic.admit_armor_definitions(armor_definition_seed);
        game_logic
            .admit_terrain_definitions(terrain_definition_seed)
            .map_err(anyhow::Error::msg)?;
        let road_definitions_timer = BootStageTimer::start("boot.road_definitions_load");
        let road_definition_seed = Self::load_application_road_definitions(application_assets)
            .map_err(anyhow::Error::msg)?;
        road_definitions_timer.finish();
        game_logic
            .admit_terrain_road_definitions(road_definition_seed)
            .map_err(anyhow::Error::msg)?;
        game_logic
            .admit_ocl_application_sources(&ocl_sources)
            .map_err(anyhow::Error::msg)?;
        camera.admit(&mut game_logic).map_err(anyhow::Error::msg)?;
        Self::admit_startup_world_rules(
            &mut game_logic,
            application_assets,
            startup_sources,
            raw_args,
            terrain_lod,
        )?;
        startup_rules_timer.finish();
        Ok((game_logic, map_victory_rules))
    }

    fn admit_startup_world_rules(
        game_logic: &mut GameLogic,
        application_assets: &StartupAssets,
        startup_sources: &[(&str, String)],
        raw_args: &[String],
        startup_terrain_lod: StartupTerrainLod,
    ) -> anyhow::Result<()> {
        use crate::game_logic::body_damage_rules::{BodyDamagePolicy, BodyDamageRules};
        use game_engine::common::ini::ini_game_data::{
            PhysicsContentRules, PowerBarRules, ProductionEnergyRules,
        };
        let body_damage_timer = BootStageTimer::start("boot.body_damage_baseline_load");
        // These four families use the archives after mount. Power bar and particles
        // below still use the earlier application sources (GameEngine.cpp:339).
        let mounted = Self::load_startup_game_data_with_images(Some(application_assets), &[])
            .map_err(anyhow::Error::msg)?;
        let damage = overlay_startup_rules(&mounted, BodyDamageRules::overlay_ini_text)?;
        body_damage_timer.finish();
        game_logic.admit_body_damage_baseline(BodyDamagePolicy::Receiving(damage));

        let lighting_rules_timer = BootStageTimer::start("boot.lighting_rules_baseline_load");
        let lighting_rules_baseline =
            Self::load_lighting_rules_baseline(raw_args, application_assets, &mounted)?;
        lighting_rules_timer.finish();
        startup_terrain_lod.admit(game_logic, lighting_rules_baseline);
        // Copy the application-selected mask into the receiving simulation;
        // live OCL calls then advance a per-world debris generation counter.
        game_logic.admit_dynamic_debris_skip_mask(
            game_engine::common::ini::ini_game_lod::get_game_lod_manager()
                .dynamic_debris_skip_mask() as u32,
        );
        let physics_rules_timer = BootStageTimer::start("boot.physics_rules_baseline_load");
        let physics_rules_base = overlay_startup_rules_from(
            &mounted,
            PhysicsContentRules::from_global_data(
                &game_engine::common::global_data::GlobalData::default(),
            ),
            PhysicsContentRules::overlay_ini_text,
        )?
        .validate()
        .map_err(anyhow::Error::msg)?;
        physics_rules_timer.finish();
        game_logic
            .admit_physics_rules_base(physics_rules_base)
            .map_err(|error| anyhow::anyhow!(error))?;

        let production_energy_timer = BootStageTimer::start("boot.production_energy_baseline_load");
        let production_energy_base =
            overlay_startup_rules(&mounted, ProductionEnergyRules::overlay_ini_text)?;
        production_energy_timer.finish();
        game_logic.admit_production_energy_base(production_energy_base);

        let power_bar_timer = BootStageTimer::start("boot.power_bar_baseline_parse");
        let power_bar_base =
            overlay_startup_rules(startup_sources, PowerBarRules::overlay_ini_text)?;
        power_bar_timer.finish();
        game_logic.admit_power_bar_base(power_bar_base);
        let body_auto_particle_rules = overlay_startup_rules(
            startup_sources,
            game_engine::common::ini::ini_game_data::BodyAutoParticleRules::overlay_ini_text,
        )?;
        // The live session needs this baseline even if its startup worker is
        // cancelled before the prepared map can be installed.
        game_logic.admit_body_auto_particle_baseline(body_auto_particle_rules);
        Ok(())
    }
}

#[cfg(test)]
mod startup_overlay_tests {
    use super::{CnCGameEngine, overlay_startup_rules};

    #[test]
    fn startup_camera_keeps_earlier_settings_across_partial_overrides() {
        let sources = [
            ("base", "GameData\n MaxCameraHeight = 600\n DisableCameraMovements = Yes\n End\n".into()),
            ("mod", "GameData\n MaxCameraHeight = 750\n KeyboardDefaultScrollSpeedFactor = 0.375\n End\n".into()),
        ];
        let camera = CnCGameEngine::load_camera_rules_baseline(&sources).unwrap();
        assert_eq!(camera.rules.max_camera_height, 750.0);
        assert!(camera.movement.disable_camera_movement);
        assert_eq!(camera.input.keyboard_default_scroll_factor, 0.375);
    }

    #[test]
    fn startup_overlay_preserves_order_and_the_first_failing_source() {
        let sources = [("base", "1".to_owned()), ("mod", "7".to_owned())];
        let fold = |n: u32, value: &str| value.parse::<u32>().map(|v| n * 10 + v);
        assert_eq!(overlay_startup_rules(&sources, fold).unwrap(), 17);
        let invalid = [("mod", "broken".to_owned()), ("next", "invalid".to_owned())];
        assert!(
            overlay_startup_rules(&invalid, fold)
                .unwrap_err()
                .to_string()
                .starts_with("mod:")
        );
    }
}

include!("engine_init_defaults.rs");
