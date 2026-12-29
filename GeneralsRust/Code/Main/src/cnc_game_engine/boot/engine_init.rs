//! Core `CnCGameEngine::new_with_startup` initialization sequence.
#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;
use crate::assets::archive::ArchiveImage;
use crate::config::startup_paths::StartupUserData;
use crate::subsystem_manager::{ApplicationServices, SubsystemManager};
use game_engine::common::common_services::ApplicationChannels;
use game_engine::common::user_preferences::UserPreferences;
use super::super::object_ini_boot::ObjectSourceSnapshot;

/// Apply every layer in the admitted order and retain the failing source.
fn overlay_startup_rules<T: Default, E: std::fmt::Display>(
    sources: &[(&str, String)],
    apply: impl Fn(T, &str) -> std::result::Result<T, E>,
) -> anyhow::Result<T> {
    sources.iter().try_fold(T::default(), |rules, (path, text)| {
        apply(rules, text).map_err(|error| anyhow::anyhow!("{path}: {error}"))
    })
}

struct StartupLaunch {
    start_in_menu: bool,
    load: StartupLoadState,
    #[cfg(feature = "game_client")]
    client_initial_file: String,
}

struct StartupAudio {
    device: Arc<Mutex<game_engine::common::audio::game_audio::AudioManager>>,
    #[cfg(feature = "game_client")]
    instance: game_engine::common::audio::AudioInstance,
    #[cfg(feature = "game_client")]
    menu: super::super::menu_audio::NativeMenuAudioService,
    #[cfg(feature = "game_client")]
    speaker: game_client::eva::Eva,
}

/// These five rules come from the same options snapshot. Both the provisional
/// world and the map worker must start with exactly this camera configuration.
struct StartupCamera {
    rules: game_engine::common::ini::ini_game_data::CameraContentRules,
    clip: game_engine::common::ini::ini_game_data::CameraClipRules,
    shake: game_engine::common::ini::ini_game_data::CameraShakeRules,
    movement: game_engine::common::ini::ini_game_data::CameraMovementRules,
    input: game_engine::common::ini::ini_game_data::CameraInputRules,
    options: UserPreferences,
    options_path: PathBuf,
    replay_fast_forward: bool,
}

impl StartupCamera {
    fn admit(&self, game_logic: &mut GameLogic) -> Result<()> {
        game_logic.admit_camera_application_clip(self.clip);
        game_logic.admit_camera_application_movement(self.movement);
        game_logic.admit_camera_application_input(self.input);
        game_logic.admit_camera_application_shake(self.shake).map_err(anyhow::Error::msg)?;
        game_logic.admit_camera_application_rules(self.rules).map_err(anyhow::Error::msg)
    }
}

impl CnCGameEngine {
    pub(super) async fn new_with_startup(
        window: Arc<HostWindow>,
        command_line: Arc<CommandLineArgs>,
        startup_sources: Vec<(&'static str, String)>,
        application_paths: StartupUserData,
        application_services: &mut ApplicationServices,
        archive_images: &[ArchiveImage],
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
        let (size, engine_config) = Self::startup_surface(&window, runtime_host_headless);
        #[cfg(not(target_arch = "wasm32"))]
        let workers = Self::prepare_startup_workers(
            prewarmed_workers, &engine_config,
            (runtime_host_headless || window.uses_offscreen_target()) && host_gpu.is_none(),
            !no_audio_command_line,
        );
        #[cfg(not(target_arch = "wasm32"))]
        let startup_headless_ww3d_worker = workers.headless_ww3d;
        #[cfg(target_arch = "wasm32")]
        let startup_headless_ww3d_worker = None;

        let (application_channels, mut subsystem_manager) = Self::initialize_application_subsystems(
            &application_paths, application_services, archive_images,
        )?;
        let command_line_timer = BootStageTimer::start("boot.command_line_overrides");
        Self::apply_command_line_overrides(&command_line);
        command_line_timer.finish();

        // Profile discovery deliberately uses the base UserDataLeafName. Once
        // the profile is fixed, load the selected GameData for the simulation,
        // and keep the same mount for early definitions such as Eva.ini.
        let selected_mod = command_line.mod_dir.as_deref()
            .or(command_line.mod_big.as_deref()).map(std::path::Path::new);
        // Before anything is read: an edit from here on is a change.
        let mod_stamp = super::super::mod_reload::stamp(selected_mod);
        let startup_sources = Self::mount_startup_mod(
            selected_mod, startup_sources, archive_images, &application_channels,
        )?;
        let (fps_limiter, startup_terrain_lod) = Self::capture_startup_lod();
        let audio = Self::initialize_startup_audio(
            &mut subsystem_manager, archive_images,
            #[cfg(not(target_arch = "wasm32"))]
            workers.audio_sink,
        );
        // C++ parity: initialize startup RNG stream during engine init.
        let random_init_timer = BootStageTimer::start("boot.random_init");
        game_engine::common::random_value::init_random();
        random_init_timer.finish();
        let duplicate_probe_timer = BootStageTimer::start("boot.duplicate_inizh_probe");
        Self::remove_legacy_duplicate_inizh_big_best_effort();
        duplicate_probe_timer.finish();

        let campaign_manager = Self::initialize_campaign_saves(application_services, &application_paths);
        // Subsystems are initialized on this engine-owned manager, in source order.
        if subsystem_manager.is_initialized() {
            info!("✅ Core subsystems initialized");
        } else {
            warn!("Subsystem manager available but not initialized");
        }

        let (ww3d, graphics_system, mut render_pipeline) = Self::initialize_startup_graphics(
            &window, &command_line, engine_config, runtime_host_headless,
            host_gpu.as_ref(), startup_headless_ww3d_worker,
        ).await?;
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        let overlay_worker = if runtime_host_headless {
            None
        } else {
            render_pipeline.compile_order_overlays()
        };
        let render_interpolation = command_line.has_option("interpolate");
        render_pipeline.set_render_interpolation_enabled(render_interpolation);
        if render_interpolation {
            info!("Render interpolation enabled (-interpolate): unit transforms blend between 30Hz logic frames");
        }

        let (receiving_object_sources, application_assets, asset_duration) = Self::load_startup_assets(
            &graphics_system, &mut render_pipeline, archive_images, selected_mod,
            &audio.device, &application_paths,
        ).await?;
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        if let Some(worker) = overlay_worker {
            let (selection, ribbon) = worker.join()
                .map_err(|_| anyhow::anyhow!("Order overlay compilation failed"))?;
            render_pipeline.install_order_overlays(selection, ribbon);
        }
        info!(
            "BIG archive texture reader wired ({:.2}s total asset setup)",
            asset_duration.as_secs_f32()
        );

        let message_processor = Self::startup_message_processor(&window);
        let audio_output = Self::open_startup_audio_output(no_audio_command_line);
        let audio_startup_requires_quit =
            Self::startup_audio_should_quit(no_audio_command_line, audio_output.is_some());

        let camera_settings = Self::load_startup_camera(&startup_sources, &application_paths, &command_line)?;
        // This is the serial post-asset INI/rules chain. Time the whole chain
        // and each archive-backed definition family because these reads compose
        // much of the visible boot cost while the helpers themselves stay foreign.
        let startup_rules_timer = BootStageTimer::start("boot.startup_rules_ini_chain");
        let (mut game_logic, map_victory_rules) = Self::create_startup_world(
            &application_channels,
            &application_assets,
            &startup_sources,
        )?;
        camera_settings.admit(&mut game_logic)?;
        Self::admit_startup_world_rules(
            &mut game_logic,
            &application_assets,
            &startup_sources,
            &command_line.raw_args,
            startup_terrain_lod,
        )?;
        startup_rules_timer.finish();

        let (recorder_inputs, resource_manager, save_file_manager) =
            Self::prepare_session_storage(&mut game_logic, &application_paths)?;
        // Initialize minimap renderer now that we know the world bounds.
        let minimap_timer = BootStageTimer::start("boot.minimap_renderer_initialize");
        let world_bounds = game_logic.world_bounds();
        render_pipeline.initialize_minimap_renderer(
            graphics_system.device_arc(),
            graphics_system.queue_arc(),
            world_bounds,
        )?;
        minimap_timer.finish();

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

        let launch = Self::prepare_startup_launch(
            &mut game_logic, &command_line, &application_assets, receiving_object_sources,
            &camera_settings, recorder_inputs, build_map_cache || audio_startup_requires_quit,
        )?;

        let ui_manager = Self::initialize_startup_view(
            &mut game_logic, size, projection_matrix, &save_file_manager,
            camera_settings.options, command_line.quick_start, launch.start_in_menu,
        )?;

        let application_map_fallback = Self::allow_debug_startup_flags()
            .then(|| command_line.map_name.as_deref())
            .flatten()
            .map(str::trim)
            .filter(|map| !map.is_empty())
            .map(str::to_owned);

        #[cfg(feature = "game_client")]
        let game_client = Self::create_startup_client(
            &window, &command_line, &camera_settings.options_path, audio.device, audio.instance,
        )?;

        let engine_assembly_timer = BootStageTimer::start("boot.engine_struct_assembly");
        let mut engine = Self {
            application_assets,
            mod_stamp,
            subsystem_manager,
            #[cfg(feature = "game_client")]
            menu_audio: audio.menu,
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
            current_state: GameState::Loading,
            pending_state: None,
            startup_load_state: launch.load,
            startup_target_state: Some(if launch.start_in_menu {
                GameState::Menu
            } else {
                GameState::InGame
            }),
            startup_start_in_menu: launch.start_in_menu,
            last_loading_title_update: None,
            startup_last_reported_progress: 0.0,
            startup_loading_phase: DEFAULT_LOADING_PHASE.to_string(),
            startup_last_progress_change_at: Instant::now(),
            startup_last_stall_warning_at: None,
            startup_stall_events: 0,
            startup_max_stall_duration: Duration::ZERO,
            startup_health_summary_logged: false,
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

            game_logic: super::super::match_owner::MatchOwner::new(game_logic),
            live_multiplayer: None,
            campaign_manager,
            map_victory_rules,
            default_starting_cash: crate::game_logic::Player::DEFAULT_STARTING_MONEY,
            presentation_terrain_cache: PresentationTerrainCache::default(),
            last_presentation_frame: None,
            last_tick_meta: None,
            sim_feedback: std::collections::VecDeque::new(),
            sim_worker: None,
            #[cfg(feature = "game_client")]
            pending_material_observations: None,
            pending_published_tick: None,
            pending_recorded_effects: None,
            needs_scene_recollect: false,
            next_sim_tick_at: None,
            observe_sim_frame: None,
            #[cfg(feature = "game_client")]
            last_prepared_particles: None,
            world_environment: Default::default(),
            #[cfg(feature = "game_client")]
            collapse_dust: Default::default(),
            #[cfg(feature = "game_client")]
            crash_breakup: Default::default(),
            #[cfg(feature = "game_client")]
            gunfire: Default::default(),
            presentation_defer: PresentationDefer::default(),
            host_direct_visual_world_epoch: 1,
            #[cfg(feature = "game_client")]
            settled_drawables: Default::default(),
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
            host_match_purchasable_sciences: None,
            host_match_local_science_purchase_points: None,
            host_match_local_supplies: None,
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
            look_at_modes: super::super::mouse::LookAtHostModes::default(),
            render_limit: super::super::render_limit::RenderLimit::load(application_paths.root()),
            fps_limiter,
            fps_limiter_last_tick: None,
            startup_fps_rollback: None,
            keys_pressed: HashSet::new(),
            physical_keys: Default::default(),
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
                    super::super::eva_delivery::EvaRecipient::new(audio.speaker)
                }
                #[cfg(not(feature = "game_client"))]
                {
                    super::super::eva_delivery::EvaRecipient::new()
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
            host_input_at: None,
            host_input_view: None,
            last_click_time: None,
            last_click_position: None,
            last_right_click_time: None,
            last_right_click_screen: None,
            left_click_release_behavior: LeftMouseReleaseBehavior::Selection,
            displayed_max_selection_warning: false,
            lmb_context_started_physically: false,
            is_windowed: window.fullscreen().is_none(),
            window,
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
            replay_fast_forward: camera_settings.replay_fast_forward,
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
            render_call_count: 0,
            fps: 0.0,
            average_fps_tracker: super::super::run_loop::AverageFpsTracker::new(),
            native_display: super::super::native_display::NativeDisplayState::new(),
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
            golden_capture: super::super::golden_capture::GoldenCapture::from_env(),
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
            pending_shell_model_prewarm: VecDeque::new(),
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
        engine.initialize_client_content(launch.client_initial_file)?;
        engine.initialize_presentation_content(&startup_sources)?;
        engine.reset_startup_subsystems();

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

        let stats = engine.subsystem_manager.get_stats();
        let total_duration = total_timer.finish();
        info!(
            "Initialized {} subsystems in {:.2}s (assets {:.2}s)",
            stats.total_subsystems,
            total_duration.as_secs_f32(),
            asset_duration.as_secs_f32()
        );
        engine.begin_shell_loading().await?;
        Ok(engine)
    }

    fn startup_surface(window: &HostWindow, headless: bool) -> (winit::dpi::LogicalSize<u32>, EngineConfig) {
        let (logical_w, logical_h) =
            super::super::types::logical_window_extent_for_mode(window, headless);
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

    // Overlap device setup with archive and profile loading. Hosted instances
    // supply their own GPU and windowed engines need a real surface.
    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_startup_workers(
        prewarmed: Option<StartupPrewarmWorkers>,
        config: &EngineConfig,
        headless: bool,
        audio_enabled: bool,
    ) -> StartupPrewarmWorkers {
        let mut workers = prewarmed.unwrap_or(StartupPrewarmWorkers {
            headless_ww3d: None,
            audio_sink: None,
        });
        if headless {
            workers.headless_ww3d.get_or_insert_with(|| {
                super::workers::spawn_startup_headless_ww3d_worker(config.clone())
            });
        } else {
            workers.headless_ww3d = None;
        }
        if audio_enabled {
            workers.audio_sink.get_or_insert_with(
                game_engine::common::audio::game_audio::spawn_rodio_default_sink_prewarm,
            );
        }
        workers
    }

    fn prepare_startup_launch(
        game_logic: &mut GameLogic,
        command_line: &CommandLineArgs,
        application_assets: &Arc<StartupAssets>,
        receiving_object_sources: ObjectSourceSnapshot,
        camera_settings: &StartupCamera,
        recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
        skip_worker: bool,
    ) -> Result<StartupLaunch> {
        let (initial_map, initial_replay) = Self::admit_startup_initial_file(command_line);
        // Only the client and the worker both need to own the initial filename.
        #[cfg(feature = "game_client")]
        let client_initial_file = initial_map
            .as_ref()
            .or(initial_replay.as_ref())
            .cloned()
            .unwrap_or_default();
        // C++ treats `-file` as the startup initial file, not as a direct `-map` request.
        let startup_map_requested_from_cli = false;
        let startup_map_requested_from_initial_file = initial_map.is_some();
        let startup_replay_requested_from_initial_file = initial_replay.is_some();
        let start_in_menu = initial_map.is_none() && initial_replay.is_none();
        let startup_shell_map = Self::configured_startup_shell_map();
        let map_to_load = if start_in_menu { startup_shell_map } else { initial_map };

        // C++ parity (GameEngine.cpp): if intro is disabled by INI/flags, startup enters
        // the post-intro state after shell-map validation.
        Self::sync_after_intro_when_intro_disabled();

        Self::admit_startup_player_settings(game_logic, application_assets)?;
        let startup_map_spawn_timer = BootStageTimer::start("boot.startup_map_worker_spawn");
        let startup_load_state = if skip_worker {
            StartupLoadState::Complete
        } else {
            Self::spawn_startup_map_load(
                Arc::clone(application_assets),
                super::super::startup_definition_source::StartupSimulationRules::capture(game_logic),
                Arc::new(receiving_object_sources),
                start_in_menu,
                map_to_load,
                startup_map_requested_from_cli,
                startup_map_requested_from_initial_file,
                initial_replay,
                startup_replay_requested_from_initial_file,
                command_line.player_name.clone(),
                camera_settings.rules,
                camera_settings.clip,
                camera_settings.shake,
                camera_settings.movement,
                camera_settings.input,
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
        Ok(StartupLaunch {
            start_in_menu,
            load: startup_load_state,
            #[cfg(feature = "game_client")]
            client_initial_file,
        })
    }

    fn initialize_startup_view(
        game_logic: &mut GameLogic,
        size: winit::dpi::LogicalSize<u32>,
        projection_matrix: Mat4,
        save_file_manager: &SaveFileManager,
        options: UserPreferences,
        quick_start: bool,
        start_in_menu: bool,
    ) -> Result<UIManager> {
        let defaults = Self::startup_camera_defaults_for(game_logic);
        let native_camera = super::super::camera_height::CameraHeight::new(
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        let camera = &game_logic.session_view.camera;
        let (camera_position, camera_look) = native_camera.basis().pose(
            Vec3::ZERO,
            camera.camera_zoom,
            camera.camera_pitch_radians,
            camera.camera_yaw_radians,
        );
        let view_matrix = Mat4::look_at_rh(camera_position, camera_look, Vec3::Y);

        // Both shell and gameplay rely on incremental loading, without a blocking prewarm.
        if !start_in_menu {
            info!("Skipping blocking startup model preload for gameplay startup");
        }

        let ui_manager = Self::initialize_startup_ui(
            size, save_file_manager, options, quick_start, game_logic,
        )?;

        // GameLogic created the default camera, then admitted the five application
        // policies above. Only the host viewport, native pose and matrices remain.
        let camera = &mut game_logic.session_view.camera;
        camera.viewport = crate::presentation_frame::camera::viewport::TacticalViewport::for_display(
            size.width, size.height,
        )
        .map_err(anyhow::Error::msg)?;
        camera.native_camera = native_camera;
        camera.camera_position = camera_position;
        camera.view_matrix = view_matrix;
        camera.projection_matrix = projection_matrix;
        Ok(ui_manager)
    }

    fn initialize_application_subsystems(
        application_paths: &StartupUserData,
        application_services: &mut ApplicationServices,
        archive_images: &[ArchiveImage],
    ) -> Result<(Arc<ApplicationChannels>, SubsystemManager)> {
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
        Ok((application_channels, subsystem_manager))
    }

    fn mount_startup_mod(
        selected_mod: Option<&Path>,
        startup_sources: Vec<(&'static str, String)>,
        archive_images: &[ArchiveImage],
        application_channels: &ApplicationChannels,
    ) -> Result<Vec<(&'static str, String)>> {
        let startup_sources = if let Some(path) = selected_mod {
            crate::assets::archive::init_archive_file_system_with_images(archive_images)?;
            let archive = crate::assets::archive::get_archive_file_system()
                .ok_or_else(|| anyhow::anyhow!("Startup archive unavailable for selected mod"))?;
            let mounted = lock_or_recover(&archive).mount_selected_mod(path);
            match mounted {
                Ok(()) => {
                    let mut files = application_channels.file_system.lock()
                        .map_err(|_| anyhow::anyhow!("Common filesystem unavailable for mod"))?;
                    for path in crate::config::mod_selection::layers(path) {
                        files.mount_user_mod(&path)?;
                    }
                    drop(files);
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
        Ok(startup_sources)
    }

    fn capture_startup_lod() -> (super::super::fps_limiter::FpsLimiterState, StartupTerrainLod) {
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
                global.use_trees,
            )
        };
        let startup_terrain_lod = StartupTerrainLod::capture(
            &gamelogic::system::engine_stores::active_services().common().ini.game_lod.read(),
            startup_use_trees,
        );
        lod_capture_timer.finish();
        let limiter = super::super::fps_limiter::FpsLimiterState::new(fps_configured_rate, fps_configured_enabled);
        (limiter, startup_terrain_lod)
    }

    fn initialize_startup_audio(
        subsystem_manager: &mut SubsystemManager,
        archive_images: &[ArchiveImage],
        #[cfg(not(target_arch = "wasm32"))]
        prewarmed_audio_sink: Option<std::thread::JoinHandle<Option<Arc<MixerDeviceSink>>>>,
    ) -> StartupAudio {
        // C++ GameEngine::init createAudioManager / TheAudio (GameEngine.cpp:410).
        // This is one of the largest formerly silent blocks: AudioManager::init,
        // rodio device/output setup, and the ordered AudioSettings/Music/
        // SoundEffects/Speech/Voice/MiscAudio INI chain all occur inside.
        let native_audio_timer = BootStageTimer::start("boot.native_audio_initialize");
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(worker) = prewarmed_audio_sink {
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
            let mut owner = super::super::menu_audio::NativeMenuAudioService::default();
            owner.bind_instance(std::sync::Arc::clone(&native_audio_device), audio_instance.clone());
            owner
        };
        audio_binding_timer.finish();

        #[cfg(feature = "game_client")]
        let eva_speaker = Self::load_startup_eva(archive_images);

        let audio_flags_timer = BootStageTimer::start("boot.audio_channel_flags");
        Self::apply_startup_audio_channel_flags(subsystem_manager);
        audio_flags_timer.finish();
        StartupAudio {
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
        application_paths: &StartupUserData,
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
    ) -> Result<(ww3d_engine::SharedEngine, GraphicsSystem, RenderPipeline)> {
        let ww3d_timer = BootStageTimer::start("boot.ww3d_engine_initialize");
        let ww3d = if let Some(host) = host_gpu {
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
        let render_pipeline = RenderPipeline::initialize(ww3d.clone(), &graphics_system)?;
        pipeline_timer.finish();
        Ok((ww3d, graphics_system, render_pipeline))
    }

    async fn load_startup_assets(
        graphics_system: &GraphicsSystem,
        render_pipeline: &mut RenderPipeline,
        archive_images: &[ArchiveImage],
        selected_mod: Option<&Path>,
        native_audio_device: &Mutex<game_engine::common::audio::game_audio::AudioManager>,
        application_paths: &StartupUserData,
    ) -> Result<(ObjectSourceSnapshot, Arc<StartupAssets>, Duration)> {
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
                    super::super::object_ini_boot::capture_receiving_object_sources(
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
            native_audio_device,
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
        Ok((receiving_object_sources, application_assets, asset_duration))
    }

    fn startup_message_processor(window: &HostWindow) -> WindowMessageProcessor {
        // Initialize platform-specific message handling
        let initial_fullscreen = window.fullscreen().is_some();
        let message_handler =
            crate::platform::create_platform_message_handler_for_mode(!initial_fullscreen);
        let mut message_processor = WindowMessageProcessor::new(message_handler);
        message_processor.set_fullscreen(initial_fullscreen);
        if let Some(winit_window) = window.as_winit() {
            message_processor.attach_window(winit_window.clone());
        }
        message_processor
    }

    fn open_startup_audio_output(no_audio_command_line: bool) -> Option<Arc<MixerDeviceSink>> {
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
        audio_output
    }

    fn load_startup_camera(
        startup_sources: &[(&str, String)],
        application_paths: &StartupUserData,
        command_line: &CommandLineArgs,
    ) -> Result<StartupCamera> {
        let camera_rules_timer = BootStageTimer::start("boot.camera_rules_options_load");
        let (
            camera_rule_base,
            camera_clip_base,
            camera_shake_base,
            mut camera_movement_base,
            camera_input_base,
            camera_options_path,
            replay_fast_forward,
        ) = Self::load_camera_rules_baseline(startup_sources, application_paths.root())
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
        Ok(StartupCamera {
            rules: camera_rule_base,
            clip: camera_clip_base,
            shake: camera_shake_base,
            movement: camera_movement_base,
            input: camera_input_base,
            options: camera_options,
            options_path: camera_options_path,
            replay_fast_forward,
        })
    }

    fn prepare_session_storage(
        game_logic: &mut GameLogic,
        application_paths: &StartupUserData,
    ) -> Result<(game_engine::common::recorder::RecorderOwnerInputs, ResourceManager, SaveFileManager)> {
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
        Ok((recorder_inputs, resource_manager, save_file_manager))
    }

    fn admit_startup_player_settings(
        game_logic: &mut GameLogic,
        application_assets: &StartupAssets,
    ) -> Result<()> {
        // C++ GameEngine.cpp:399 initializes authored setup definitions before
        // client UI. Complete this once before the archive worker can run.
        let multiplayer_definitions_timer =
            BootStageTimer::start("boot.multiplayer_definitions_load");
        let max_beacons_per_player =
            Self::load_startup_multiplayer_definitions(application_assets)
                .map_err(anyhow::Error::msg)?;
        game_logic.admit_max_beacons_per_player(max_beacons_per_player);
        multiplayer_definitions_timer.finish();
        // TheMultiplayerSettings (GameEngine.cpp:399) belongs to this game
        // instance. Skirmish admission runs under the world's own
        // CommonServices, so hand the authored palette to the world
        // explicitly instead of relying on whichever services were active
        // during startup parsing.
        game_logic.player_setup.multiplayer_definitions = Some(std::sync::Arc::new(
            game_engine::common::ini::ini_multiplayer::with_multiplayer_settings(Clone::clone),
        ));
        Ok(())
    }

    fn initialize_startup_ui(
        size: winit::dpi::LogicalSize<u32>,
        save_file_manager: &SaveFileManager,
        camera_options: UserPreferences,
        quick_start: bool,
        game_logic: &GameLogic,
    ) -> Result<UIManager> {
        let ui_manager_timer = BootStageTimer::start("boot.ui_manager_initialize");
        let mut ui_manager = UIManager::new(size.width, size.height);
        ui_manager.admit_save_directory(save_file_manager.save_directory());
        ui_manager.admit_options_preferences(camera_options);
        if quick_start {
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
        Ok(ui_manager)
    }

    #[cfg(feature = "game_client")]
    fn create_startup_client(
        window: &HostWindow,
        command_line: &CommandLineArgs,
        camera_options_path: &Path,
        native_audio_device: Arc<Mutex<game_engine::common::audio::game_audio::AudioManager>>,
        audio_instance: game_engine::common::audio::AudioInstance,
    ) -> Result<game_client::core::game_client::GameClient> {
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
        client.bind_options_preferences_path(camera_options_path)
            .map_err(anyhow::Error::msg)?;
        client.bind_native_audio_instance(native_audio_device, audio_instance);
        game_client_create_timer.finish();
        Ok(client)
    }

    fn reset_startup_subsystems(&mut self) {
        let subsystem_reset_timer = BootStageTimer::start("boot.subsystem_reset_after_init");
        #[cfg(feature = "game_client")]
        let reset_result = self
            .subsystem_manager
            .reset_all_receiving_client(&mut self.game_client);
        #[cfg(not(feature = "game_client"))]
        let reset_result = self.subsystem_manager.reset_all();
        if let Err(err) = reset_result {
            warn!("Subsystem reset after startup init failed: {}", err);
        }
        subsystem_reset_timer.finish();
    }

    fn create_startup_world(
        application_channels: &Arc<game_engine::common::common_services::ApplicationChannels>,
        application_assets: &Arc<StartupAssets>,
        startup_sources: &[(&str, String)],
    ) -> anyhow::Result<(
        GameLogic,
        Arc<crate::game_logic::victory_conditions::MapVictoryRules>,
    )> {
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
        let armor_definition_seed =
            Self::load_application_armor_definitions(application_assets).map_err(anyhow::Error::msg)?;
        armor_definitions_timer.finish();

        let terrain_definitions_timer = BootStageTimer::start("boot.terrain_definitions_load");
        let terrain_definition_seed = Self::load_application_terrain_definitions(application_assets)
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
        let combat_bonus = overlay_startup_rules(startup_sources, CombatBonusRules::overlay_ini_text)?;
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
        let road_definition_seed =
            Self::load_application_road_definitions(application_assets).map_err(anyhow::Error::msg)?;
        road_definitions_timer.finish();
        game_logic
            .admit_terrain_road_definitions(road_definition_seed)
            .map_err(anyhow::Error::msg)?;
        game_logic
            .admit_ocl_application_sources(&ocl_sources)
            .map_err(anyhow::Error::msg)?;
        Ok((game_logic, map_victory_rules))
    }

    fn admit_startup_world_rules(
        game_logic: &mut GameLogic,
        application_assets: &StartupAssets,
        startup_sources: &[(&str, String)],
        raw_args: &[String],
        startup_terrain_lod: StartupTerrainLod,
    ) -> anyhow::Result<()> {
        let body_damage_timer = BootStageTimer::start("boot.body_damage_baseline_load");
        let body_damage_baseline =
            Self::load_body_damage_baseline(application_assets).map_err(anyhow::Error::msg)?;
        body_damage_timer.finish();
        game_logic.admit_body_damage_baseline(body_damage_baseline);

        let lighting_rules_timer = BootStageTimer::start("boot.lighting_rules_baseline_load");
        let lighting_rules_baseline = Self::load_lighting_rules_baseline(raw_args, application_assets)
            .map_err(anyhow::Error::msg)?;
        lighting_rules_timer.finish();
        startup_terrain_lod.admit(game_logic, lighting_rules_baseline);
        // Copy the application-selected mask into the receiving simulation;
        // live OCL calls then advance a per-world debris generation counter.
        game_logic.admit_dynamic_debris_skip_mask(
            game_engine::common::ini::ini_game_lod::get_game_lod_manager().dynamic_debris_skip_mask()
                as u32,
        );
        let physics_rules_timer = BootStageTimer::start("boot.physics_rules_baseline_load");
        let physics_rules_base = Self::load_physics_rules_baseline(application_assets)
            .map_err(|error| anyhow::anyhow!(error))?;
        physics_rules_timer.finish();
        game_logic
            .admit_physics_rules_base(physics_rules_base)
            .map_err(|error| anyhow::anyhow!(error))?;

        let production_energy_timer = BootStageTimer::start("boot.production_energy_baseline_load");
        let production_energy_base = Self::load_production_energy_baseline(application_assets)
            .map_err(|err| anyhow::anyhow!(err))?;
        production_energy_timer.finish();
        game_logic.admit_production_energy_base(production_energy_base);

        let power_bar_timer = BootStageTimer::start("boot.power_bar_baseline_parse");
        let power_bar_base =
            Self::load_power_bar_baseline(startup_sources).map_err(|error| anyhow::anyhow!(error))?;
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

    // C++ Eva::init loads the receiving application's ordered speaker definitions.
    #[cfg(feature = "game_client")]
    fn load_startup_eva(
        archive_images: &[ArchiveImage],
    ) -> game_client::eva::Eva {
        let eva_timer = BootStageTimer::start("boot.eva_ini_load_parse");
        let result =
            match Self::load_startup_ini_texts_with_images(&["Data/INI/Eva.ini"], None, archive_images)
            {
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

    fn admit_startup_initial_file(command_line: &CommandLineArgs) -> (Option<String>, Option<String>) {
        let startup_initial_file = Self::startup_initial_file_from_command_line(
            command_line,
            Self::allow_debug_startup_flags(),
        );

        let (map, replay) = Self::split_startup_initial_file(startup_initial_file);

        if map.is_some() {
            let mut global = game_engine::common::global_data::write();
            global.writable.shell_map_on = false;
            global.writable.play_intro = false;
        }

        if let Some(initial_replay) = replay.as_ref() {
            // C++ parity: `.rep` startup is delegated to the recorder path and does not
            // force shell/intro flags or clear `pending_file` here.
            info!("Replay startup override requested: {}", initial_replay);
        }

        (map, replay)
    }

    #[cfg(feature = "game_client")]
    fn initialize_client_content(&mut self, initial_file: String) -> anyhow::Result<()> {
        let game_text_timer = BootStageTimer::start("boot.game_text_store_load");
        let text = self.game_client.ensure_game_text_store();
        self.ui_manager.admit_game_text(text);
        game_text_timer.finish();

        // The host owns the window and GPU. Starting another event loop for
        // the Client here would deadlock on macOS.
        let game_client_early_timer =
            BootStageTimer::start("boot.game_client_core_asset_input_init");
        if let Err(e) = self.game_client.init_core_subsystems() {
            warn!("GameClient core subsystems init failed: {}", e);
        }
        if let Err(e) = self.game_client.init_asset_systems() {
            warn!("GameClient asset systems init failed: {}", e);
        }
        if let Err(e) = self.game_client.init_message_translators() {
            warn!("GameClient message translators init failed: {}", e);
        }
        if let Err(e) = self.game_client.init_input_subsystems() {
            warn!("GameClient input subsystems init failed: {}", e);
        }
        game_client_early_timer.finish();
        {
            let settings = game_engine::common::global_data::read();
            self.game_client.configure_shell_map(
                game_client::gui::campaign_launch_host_bridge::ShellMapSettings {
                    initial_file,
                    enabled: settings.writable.shell_map_on,
                    map: settings.writable.shell_map_name.clone(),
                },
            );
        }
        let replay_menu_inputs = self.receiving_replay_menu_inputs();
        let wnd_assets = Arc::clone(&self.application_assets);
        self
            .game_client
            .window_manager_owner()
            .with_manager(|manager| {
                manager.bind_layout_source(move |path| {
                    super::super::startup_definition_source::read_optional_text(&wnd_assets, path)
                });
            });
        let game_client_display_timer =
            BootStageTimer::start("boot.game_client_display_init");
        // Retail movies are loose siblings of the mounted archives. The
        // standalone client already handles explicit asset overrides.
        let movie_root = if std::env::var_os("GENERALS_ASSETS_DIR").is_none()
            && std::env::var_os("GENERALS_RETAIL_DIR").is_none()
        {
            self.application_assets.lock().ok().and_then(|mut assets| {
                let files = assets.archive_file_system_mut();
                files.get_archive_filename_for_file("Data/INI/Video.ini")
                    .and_then(|owner| movie_install_root(&owner))
                    .or_else(|| files.get_loaded_archives().iter().find_map(|p| movie_install_root(p)))
            })
        } else {
            None
        };
        let video_catalog = game_client::video_player::VideoIniCatalogSources::read_from(|path| {
            match super::super::startup_definition_source::read_optional_bytes(
                self.application_assets.as_ref(),
                path,
            ) {
                Ok(source) => source,
                Err(error) => {
                    warn!("Receiving video catalog read failed: {error}");
                    None
                }
            }
        });
        if let Err(e) = self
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
        lock_or_recover(&self.ensure_receiving_map_cache()).update_cache();
        map_cache_timer.finish();
        self.game_client.set_drawable_texture_provider(Some(
            crate::graphics::render_pipeline::drawable_pipeline_texture_provider(Arc::clone(
                &self.application_assets,
            )),
        ));

        // Create UIRenderer from GraphicsSystem instead of PlatformContext.
        // C++ SAGE uses PlatformContext (OpenGL window) for UI rendering, but we skip
        // PlatformContext creation to avoid macOS winit deadlock (second EventLoop).
        // The GraphicsSystem holds the same wgpu device/queue we need.
        {
            use game_client::gui::ui_renderer::UIRenderer;

            let ui_renderer_timer = BootStageTimer::start("boot.ui_renderer_create");
            let device = self.graphics_system.device_arc();
            let queue = self.graphics_system.queue_arc();
            let format = self.graphics_system.color_format();

            match UIRenderer::new(device, queue, format) {
                Ok(renderer) => {
                    self.game_client.set_ui_renderer(renderer);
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
        if let Err(e) = self.game_client.init_game_subsystems() {
            warn!("GameClient game subsystems init failed: {}", e);
        }
        if let Err(e) = self.game_client.post_process_display_strings() {
            warn!("GameClient post-process display strings failed: {}", e);
        }
        // init_display_subsystems loaded GameText; publish its completed
        // immutable labels before any native event can open ReplayMenu.
        self.admit_replay_menu_application_metadata();

        if let Err(e) = self.game_client.init_audio_subsystems() {
            warn!("GameClient audio subsystems init failed: {}", e);
        }
        game_client_tail_timer.finish();

        // Native Recorder lives in the receiving GameLogic. Standalone
        // Core owns its separate explicit bridge; do not install it here.

        self
            .game_client
            .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                &self.game_logic.world_services,
            )));

        // CampaignManager.cpp:226 resolves one file through the application's
        // local and BIG archive mounts.
        let campaign_definitions_timer =
            BootStageTimer::start("boot.campaign_definitions_admission");
        use game_engine::common::ini::ini_campaign::CampaignStore;
        let campaign_definitions = super::super::startup_definition_source::read_optional_text(
            self.application_assets.as_ref(),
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
            Ok(Some(campaigns)) => self.game_client
                .mark_initialized_with_campaign_definitions(&campaigns),
            Ok(None) => self.game_client.mark_initialized(),
            Err(error) => {
                warn!("Receiving Campaign.ini admission failed: {error}");
                self.game_client.mark_initialized();
            }
        }
        campaign_definitions_timer.finish();
        Ok(())
    }

    fn initialize_presentation_content(&mut self, startup_sources: &[(&str, String)]) -> anyhow::Result<()> {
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
            startup_sources,
            &|name| promotion_images.find(name).is_some(),
            &self.application_assets,
        )
        .map_err(anyhow::Error::msg)?;
        presentation_definitions_timer.finish();
        #[cfg(gpui_menu_native)]
        self.control_bar.set_native_hud(
            self.game_client.host_presents_startup()
                && self.command_line.get_option_value("hud_backend").is_none_or(|mode| mode == "gpui"),
        );
        #[cfg(feature = "game_client")]
        self
            .control_bar
            .set_receiving_cameo_images(&promotion_images);
        #[cfg(feature = "game_client")]
        self
            .game_client
            .admit_receiving_ui_images(&promotion_images);
        #[cfg(feature = "game_client")]
        self.game_client.admit_owned_world_animations(
            presentation_definitions.animation_templates(),
            &promotion_images,
        );
        self
            .game_logic
            .admit_presentation_definitions(presentation_definitions)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    }

    async fn begin_shell_loading(&mut self) -> anyhow::Result<()> {
        self
            .window
            .set_title("Command & Conquer Generals Zero Hour - Loading...");
        #[cfg(gpui_menu_native)]
        if self.game_client.host_presents_startup() {
            // During construction the GPUI view has no engine yet. Preserve
            // logical sizing and progress without constructing a hidden WND.
            let (width, height) = super::super::types::logical_window_extent_for_mode(&self.window, false);
            self.game_client.window_manager_owner_ref().with_manager(|manager| {
                manager.set_screen_size(width as i32, height as i32);
            });
            let play_intro = {
                let global = game_engine::common::global_data::read();
                global.writable.play_intro && global.writable.play_sizzle
            };
            self.game_client.begin_host_startup_notice(play_intro);
            self.loading_overlay_active = true;
        }
        self
            .ensure_shell_loading_overlay()
            .map_err(anyhow::Error::msg)?;
        // The browser must return to the event loop while the legal screen
        // is visible. The load-screen pump already submitted its first frame.
        #[cfg(all(target_arch = "wasm32", feature = "game_client"))]
        if self.active_load_screen == Some(game_client::gui::load_screen::LoadScreenKind::ShellGame)
        {
            gloo_timers::future::TimeoutFuture::new(
                game_client::gui::load_screen::SHELL_GAME_LEGAL_HOLD_MILLIS,
            )
            .await;
        }
        self
            .update_shell_loading_progress(0.0, Some("Loading assets..."))
            .map_err(anyhow::Error::msg)?;

        Ok(())
    }
}

#[cfg(test)]
mod startup_overlay_tests {
    use super::overlay_startup_rules;

    #[test]
    fn startup_overlay_preserves_order_and_the_first_failing_source() {
        let sources = [("base", "1".to_owned()), ("mod", "7".to_owned())];
        let fold = |n: u32, value: &str| value.parse::<u32>().map(|v| n * 10 + v);
        assert_eq!(overlay_startup_rules(&sources, fold).unwrap(), 17);
        let invalid = [("mod", "broken".to_owned()), ("next", "invalid".to_owned())];
        assert!(overlay_startup_rules(&invalid, fold).unwrap_err().to_string().starts_with("mod:"));
    }
}
