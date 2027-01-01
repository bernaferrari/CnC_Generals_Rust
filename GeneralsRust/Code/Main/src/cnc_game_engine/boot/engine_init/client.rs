//! Input, view and window initialization for one engine.
use super::*;

impl PointerInput {
    pub(super) fn startup_preferences() -> (bool, Self) {
        // Main owns AuthorityOnly physical-world input.  Snapshot the live
        // C++ GlobalData preference at creation, then accept later Options
        // changes only through its typed host bridge.
        let (build_map_cache, use_alternate_mouse) = {
            let global = game_engine::common::global_data::read();
            (
                global.writable.build_map_cache,
                global.controls.use_alternate_mouse,
            )
        };
        let (draw_rmb_scroll_anchor, move_rmb_scroll_anchor) =
            game_engine::common::user_preferences::load_rmb_scroll_anchor_preferences();
        (
            build_map_cache,
            Self {
                use_alternate_mouse,
                move_rmb_scroll_anchor,
                draw_rmb_scroll_anchor,
                ..Default::default()
            },
        )
    }
}

impl ClientControl {
    pub(super) fn at_startup(
        message_processor: WindowMessageProcessor,
        ui_manager: UIManager,
        #[cfg(feature = "game_client")] game_client: game_client::core::game_client::GameClient,
    ) -> Self {
        Self {
            message_processor,
            #[cfg(not(feature = "game_client"))]
            host_message_stream: game_engine::common::message_stream::MessageStream::new(),
            #[cfg(feature = "game_client")]
            game_client,
            #[cfg(feature = "game_client")]
            control_bar: game_client::gui::control_bar::ControlBar::new(),
            last_ui_state: None,
            diplomacy_panel: crate::ui::DiplomacyPanel::new(),
            chat_panel: crate::ui::ChatPanel::new(),
            ui_manager,
        }
    }
}

impl CnCGameEngine {
    pub(super) fn startup_message_processor(window: &HostWindow) -> WindowMessageProcessor {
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

    /// Prewarming normally supplies the Common mixer. Retry only when opening
    /// it failed, preserving the late startup availability check.
    #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
    pub(super) fn retry_audio_output() -> bool {
        let timer = BootStageTimer::start("boot.audio_output_stream");
        let ready = match rodio::DeviceSinkBuilder::open_default_sink() {
            Ok(mut output) => {
                output.log_on_drop(false);
                game_engine::common::audio::game_audio::install_prewarmed_rodio_sink(Some(
                    Arc::new(output),
                ));
                true
            }
            Err(error) => {
                warn!("Audio output unavailable: {error}");
                false
            }
        };
        timer.finish();
        ready
    }

    /// A page opens its output after the first click. See `open_browser_audio`.
    #[cfg(all(feature = "game_client", target_arch = "wasm32"))]
    pub(super) fn retry_audio_output() -> bool {
        true
    }

    pub(super) fn initialize_startup_ui(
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
    pub(super) fn create_startup_client(
        window: &HostWindow,
        command_line: &CommandLineArgs,
        camera_options_path: &Path,
        native_audio_device: Arc<Mutex<game_engine::common::audio::game_audio::AudioManager>>,
        audio_instance: game_engine::common::audio::AudioInstance,
    ) -> Result<game_client::core::game_client::GameClient> {
        let game_client_create_timer = BootStageTimer::start("boot.game_client_constructor");
        // Main owns the offline Rust simulation.  Route Control Bar
        // interactions into its typed host bridge rather than the
        // separate legacy GameLogic global queue.
        let mut client = game_client::core::game_client::GameClient::new_with_input_authority(
            game_client::core::game_client::ClientInputAuthority::NativeHosted,
        )
        .map_err(|e| anyhow::anyhow!("Failed to create GameClient: {e}"))?;
        #[cfg(gpui_menu_native)]
        client.set_host_presents_startup(
            window.as_gpui().is_some() && !crate::gpui_menu::classic_style(),
        );
        #[cfg(gpui_menu_native)]
        if client.host_presents_startup() {
            let native = command_line
                .get_option_value("hud_backend")
                .is_none_or(|mode| mode == "gpui");
            client
                .window_manager_owner_ref()
                .with_manager(|wm| wm.set_native_layouts_only(native));
        }
        client
            .bind_options_preferences_path(camera_options_path)
            .map_err(anyhow::Error::msg)?;
        client.bind_native_audio_instance(native_audio_device, audio_instance);
        game_client_create_timer.finish();
        Ok(client)
    }

    pub(super) fn reset_startup_subsystems(&mut self) {
        let subsystem_reset_timer = BootStageTimer::start("boot.subsystem_reset_after_init");
        #[cfg(feature = "game_client")]
        let reset_result = self
            .application
            .subsystem_manager
            .reset_all_receiving_client(&mut self.control.game_client);
        #[cfg(not(feature = "game_client"))]
        let reset_result = self.application.subsystem_manager.reset_all();
        if let Err(err) = reset_result {
            warn!("Subsystem reset after startup init failed: {}", err);
        }
        subsystem_reset_timer.finish();
    }

    #[cfg(feature = "game_client")]
    pub(super) fn initialize_client_content(&mut self, initial_file: String) -> anyhow::Result<()> {
        let game_text_timer = BootStageTimer::start("boot.game_text_store_load");
        let text = self.control.game_client.ensure_game_text_store();
        self.control.ui_manager.admit_game_text(text);
        game_text_timer.finish();

        // The host owns the window and GPU. Starting another event loop for
        // the Client here would deadlock on macOS.
        let game_client_early_timer =
            BootStageTimer::start("boot.game_client_core_asset_input_init");
        if let Err(e) = self.control.game_client.init_core_subsystems() {
            warn!("GameClient core subsystems init failed: {}", e);
        }
        if let Err(e) = self.control.game_client.init_asset_systems() {
            warn!("GameClient asset systems init failed: {}", e);
        }
        if let Err(e) = self.control.game_client.init_message_translators() {
            warn!("GameClient message translators init failed: {}", e);
        }
        if let Err(e) = self.control.game_client.init_input_subsystems() {
            warn!("GameClient input subsystems init failed: {}", e);
        }
        game_client_early_timer.finish();
        self.initialize_client_display(initial_file)?;
        self.initialize_client_gameplay();
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn initialize_client_display(&mut self, initial_file: String) -> Result<()> {
        {
            let settings = game_engine::common::global_data::read();
            self.control.game_client.configure_shell_map(
                game_client::gui::campaign_launch_host_bridge::ShellMapSettings {
                    initial_file,
                    enabled: settings.writable.shell_map_on,
                    map: settings.writable.shell_map_name.clone(),
                },
            );
        }
        let replay_menu_inputs = self.receiving_replay_menu_inputs();
        let wnd_assets = Arc::clone(&self.application.application_assets);
        self.control
            .game_client
            .window_manager_owner()
            .with_manager(|manager| {
                manager.bind_layout_source(move |path| {
                    engine::startup_definition_source::read_optional_text(&wnd_assets, path)
                });
            });
        let game_client_display_timer = BootStageTimer::start("boot.game_client_display_init");
        // Retail movies are loose siblings of the mounted archives. The
        // standalone client already handles explicit asset overrides.
        let movie_root = if std::env::var_os("GENERALS_ASSETS_DIR").is_none()
            && std::env::var_os("GENERALS_RETAIL_DIR").is_none()
        {
            self.application
                .application_assets
                .lock()
                .ok()
                .and_then(|mut assets| {
                    let files = assets.archive_file_system_mut();
                    files
                        .get_archive_filename_for_file("Data/INI/Video.ini")
                        .and_then(|owner| movie_install_root(&owner))
                        .or_else(|| {
                            files
                                .get_loaded_archives()
                                .iter()
                                .find_map(|p| movie_install_root(p))
                        })
                })
        } else {
            None
        };
        let video_catalog = game_client::video_player::VideoIniCatalogSources::read_from(|path| {
            match engine::startup_definition_source::read_optional_bytes(
                self.application.application_assets.as_ref(),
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
            .control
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
        self.control.game_client.set_drawable_texture_provider(Some(
            crate::graphics::render_pipeline::drawable_pipeline_texture_provider(Arc::clone(
                &self.application.application_assets,
            )),
        ));

        // Share the host device. A second native event loop deadlocks on macOS.
        let timer = BootStageTimer::start("boot.ui_renderer_create");
        let graphics = &self.render.graphics_system;
        let renderer = game_client::gui::ui_renderer::UIRenderer::new(
            graphics.device_arc(),
            graphics.queue_arc(),
            graphics.color_format(),
        )
        .map_err(|err| anyhow::anyhow!("UIRenderer creation from GraphicsSystem failed: {err}"))?;
        self.control.game_client.set_ui_renderer(renderer);
        timer.finish();
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn initialize_client_gameplay(&mut self) {
        let game_client_tail_timer = BootStageTimer::start("boot.game_client_game_audio_init");
        if let Err(e) = self.control.game_client.init_game_subsystems() {
            warn!("GameClient game subsystems init failed: {}", e);
        }
        if let Err(e) = self.control.game_client.post_process_display_strings() {
            warn!("GameClient post-process display strings failed: {}", e);
        }
        // init_display_subsystems loaded GameText; publish its completed
        // immutable labels before any native event can open ReplayMenu.
        self.admit_replay_menu_application_metadata();

        if let Err(e) = self.control.game_client.init_audio_subsystems() {
            warn!("GameClient audio subsystems init failed: {}", e);
        }
        game_client_tail_timer.finish();

        // Native Recorder lives in the receiving GameLogic. Standalone
        // Core owns its separate explicit bridge; do not install it here.

        self.control
            .game_client
            .bind_visual_world(gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
                &self.game_logic.services.world_services,
            )));

        // CampaignManager.cpp:226 resolves one file through the application's
        // local and BIG archive mounts.
        let campaign_definitions_timer =
            BootStageTimer::start("boot.campaign_definitions_admission");
        use game_engine::common::ini::ini_campaign::CampaignStore;
        let campaign_definitions = engine::startup_definition_source::read_optional_text(
            self.application.application_assets.as_ref(),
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
            Ok(Some(campaigns)) => self
                .control
                .game_client
                .mark_initialized_with_campaign_definitions(&campaigns),
            Ok(None) => self.control.game_client.mark_initialized(),
            Err(error) => {
                warn!("Receiving Campaign.ini admission failed: {error}");
                self.control.game_client.mark_initialized();
            }
        }
        campaign_definitions_timer.finish();
    }

    pub(super) fn initialize_presentation_content(
        &mut self,
        startup_sources: &[(&str, String)],
    ) -> anyhow::Result<()> {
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
            &self.application.application_assets,
        )
        .map_err(anyhow::Error::msg)?;
        presentation_definitions_timer.finish();
        #[cfg(gpui_menu_native)]
        self.control.control_bar.set_native_hud(
            self.control.game_client.host_presents_startup()
                && self
                    .application
                    .command_line
                    .get_option_value("hud_backend")
                    .is_none_or(|mode| mode == "gpui"),
        );
        #[cfg(feature = "game_client")]
        self.control
            .control_bar
            .set_receiving_cameo_images(&promotion_images);
        #[cfg(feature = "game_client")]
        self.control
            .game_client
            .admit_receiving_ui_images(&promotion_images);
        #[cfg(feature = "game_client")]
        self.control.game_client.admit_owned_world_animations(
            presentation_definitions.animation_templates(),
            &promotion_images,
        );
        self.game_logic
            .admit_presentation_definitions(presentation_definitions)
            .map_err(anyhow::Error::msg)?;
        Ok(())
    }

    pub(super) async fn begin_shell_loading(&mut self) -> anyhow::Result<()> {
        self.application
            .window
            .set_title("Command & Conquer Generals Zero Hour - Loading...");
        #[cfg(gpui_menu_native)]
        if self.control.game_client.host_presents_startup() {
            // During construction the GPUI view has no engine yet. Preserve
            // logical sizing and progress without constructing a hidden WND.
            let (width, height) =
                engine::types::logical_window_extent_for_mode(&self.application.window, false);
            self.control
                .game_client
                .window_manager_owner_ref()
                .with_manager(|manager| {
                    manager.set_screen_size(width as i32, height as i32);
                });
            let play_intro = {
                let global = game_engine::common::global_data::read();
                global.writable.play_intro && global.writable.play_sizzle
            };
            self.control
                .game_client
                .begin_host_startup_notice(play_intro);
            self.startup.loading_overlay_active = true;
        }
        self.ensure_shell_loading_overlay()
            .map_err(anyhow::Error::msg)?;
        // The browser must return to the event loop while the legal screen
        // is visible. The load-screen pump already submitted its first frame.
        #[cfg(all(target_arch = "wasm32", feature = "game_client"))]
        if self.startup.active_load_screen
            == Some(game_client::gui::load_screen::LoadScreenKind::ShellGame)
        {
            gloo_timers::future::TimeoutFuture::new(
                game_client::gui::load_screen::SHELL_GAME_LEGAL_HOLD_MILLIS,
            )
            .await;
        }
        self.update_shell_loading_progress(0.0, Some("Loading assets..."))
            .map_err(anyhow::Error::msg)?;

        Ok(())
    }
}
