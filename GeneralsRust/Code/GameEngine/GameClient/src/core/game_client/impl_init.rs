// GameClient construction, init, reset, and subsystem/translator bootstrap.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

include!("impl_message_stream.rs");

impl GameClient {
    /// Publish the logic-owned W3D ghost source and the Mesh/HLOD final
    /// capture bridge at the same lifecycle boundary as the live client.
    /// Other classes and incomplete HLOD animation facts remain fail-closed.
    fn register_w3d_ghost_snapshot_bridges() {
        let _ =
            gamelogic::object::w3d_ghost_object::register_w3d_ghost_snapshot_capture_source_hook(
                Some(Arc::new(|object_id| {
                    TheGameClient::get()
                        .and_then(|client| client.object_w3d_ghost_snapshot_source(object_id))
                })),
            );
        // Ownerless GameLogic hook: no receiving client is reachable from a
        // process fn-pointer, so the capture window has no owner to consult
        // (identical to native, where the live slot was never registered).
        gamelogic::object::w3d_ghost_object::register_w3d_ghost_snapshot_capture_hook(Some(
            Arc::new(|_object_id| None),
        ));
    }

    /// Creates a new GameClient instance
    pub fn new() -> GameClientResult<Self> {
        Self::new_with_input_authority(ClientInputAuthority::StandaloneCore)
    }

    /// Construction chooses the runtime owner but installs no translators or
    /// global state. The role remains fixed for this client's lifetime.
    pub fn new_with_input_authority(
        input_authority: ClientInputAuthority,
    ) -> GameClientResult<Self> {
        #[cfg(test)]
        crate::test_support::ensure_ambient_host();
        let ui_owner = UiOwner::new();
        // C++ TheGameText of this client, read by its own window callbacks.
        let game_text_store =
            std::sync::Arc::new(std::sync::RwLock::new(crate::game_text::GameText::default()));
        ui_owner.update(|ui| ui.admit_game_text(std::sync::Arc::clone(&game_text_store)));
        Ok(Self {
            ui: ClientUi {
                ui_renderer: None,
                ui_owner,
                receiving_ui_images: None,
                draw_group_info: None,
            },
            shell: ClientShell::default(),
            scripts: ClientScripts::default(),
            input: ClientInput {
                message_stream: crate::message_stream::message_stream::MessageStream::new(),
                authority: input_authority,
                host_command_authority: None,
            },
            media: ClientMedia::default(),
            loading: ClientLoading::default(),
            frame: 0,
            environment: ClientEnvironment::default(),
            effects: ClientEffects::default(),
            client_stores: None,
            localization: ClientLocalization {
                game_text_store,
                language_filter: None,
            },
            tactical_view: {
                let mut view = crate::display::view::View::new();
                view.init();
                view
            },
            render: ClientRendering::default(),
            local_player_id: 0,
            audio: ClientAudio {
                native_audio_device: None,
                native_audio_instance: Default::default(),
            },
            visual_world: None,
            captions: ClientCaptions::default(),
            drawable_manager: crate::drawable::DrawableManager::new(),
            host_contained_flash_queue: Vec::new(),
            client_random: game_engine::common::random_value::RandomState::default(),
            drawables: crate::core::scene_access::SceneOwner::new(NativeDrawableWorld::new()),
            radius_snapshot: Vec::new(),
            pending_drawable_post_process_order: None,
            network_bridge: None,
            subsystem_manager: SubsystemManager::new(),
            shadows: ClientShadows::default(),
            timing: ClientTiming::default(),
            initialized: false,
        })
    }

    /// Bind the native device and the scope shared by this engine's audio producers.
    pub fn bind_native_audio_instance(
        &mut self,
        device: std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        instance: game_engine::common::audio::AudioInstance,
    ) {
        if let Some(audio) = self.subsystem_manager.audio.as_ref() {
            lock_or_recover(audio)
                .bind_common_audio_instance(std::sync::Arc::clone(&device), instance.clone());
        }
        if let Some(slot) = self.media.video_player_slot.as_ref() {
            crate::video_player::bind_video_slot_movie_audio_device(slot, &device);
        }
        self.audio.native_audio_device = Some(device);
        self.audio.native_audio_instance = instance;
    }

    /// Initializes all subsystems and resources
    /// Borrow this client's live campaign progress.
    pub fn campaign_manager(&self) -> &crate::gui::campaign_manager::CampaignManager {
        &self.shell.campaign_manager
    }

    pub fn challenge_generals(&self) -> &crate::gui::challenge_generals::ChallengeGenerals {
        self.shell.menu_manager.challenge_generals()
    }

    /// Mutably borrow this client's live campaign progress.
    pub fn campaign_manager_mut(&mut self) -> &mut crate::gui::campaign_manager::CampaignManager {
        &mut self.shell.campaign_manager
    }

    /// ShellGameLoadScreen and the low-memory LegalPage use this same label.
    /// A native host displays it without sleeping on the window event thread.
    pub fn begin_host_startup_notice(&mut self, play_intro: bool) {
        if !self.shell.shell_game_first_load {
            return;
        }
        self.shell.shell_game_first_load = false;
        if !play_intro {
            return;
        }
        let text = self.ensure_game_text_store();
        let (notice, found) = write_or_recover(&text)
            .fetch_with_exists_owned("GUI:EACopyright");
        if found && !notice.trim().is_empty() {
            self.shell.host_startup_notice = Some((notice, Instant::now()));
        }
    }

    pub fn host_startup_notice(&self) -> Option<&str> {
        self.shell.host_startup_notice.as_ref().map(|(text, _)| text.as_str())
    }

    pub fn host_startup_notice_active(&self) -> bool {
        self.shell.host_startup_notice.as_ref().is_some_and(|(_, start)| {
            start.elapsed() < Duration::from_millis(u64::from(
                crate::gui::load_screen::SHELL_GAME_LEGAL_HOLD_MILLIS,
            ))
        })
    }

    /// Admit effective settings to this client without publishing a recipient.
    pub fn configure_shell_map(
        &mut self,
        settings: crate::gui::campaign_launch_host_bridge::ShellMapSettings,
    ) {
        self.shell.menu_host.configure_shell_map(settings);
    }

    pub fn init(&mut self) -> GameClientResult<()> {
        self.init_with_window_owner()
    }

    fn init_with_window_owner(&mut self) -> GameClientResult<()> {
        if self.initialized {
            return Err(GameClientError::InvalidOperation(
                "GameClient already initialized".to_string(),
            ));
        }

        crate::terrain::terrain_visual::publish_terrain_visual(std::sync::Arc::clone(
            &self.render.terrain_visual_gpu,
        ));
        Self::register_w3d_ghost_snapshot_bridges();

        // Set expected frame rate
        self.set_frame_rate(Duration::from_millis(33))?; // ~30 FPS

        // Initialize subsystems in dependency order
        // C++ GameClient.cpp:395-398: initialize LanguageFilter during GameClient::init.
        let _ = self.ensure_language_filter();
        self.init_core_subsystems()?;
        self.init_input_subsystems()?;
        self.init_display_subsystems()?;
        self.init_audio_subsystems()?;
        self.init_game_subsystems()?;
        self.post_process_display_strings()?;
        self.reset_message_stream()?;
        self.init_network_bridge();
        self.init_recorder_bridge();
        // Each receiving GameClient owns its own campaign runtime. Definitions
        // are initialized here; construction itself remains inert.
        self.shell.campaign_manager.init();

        self.initialized = true;

        log::info!("GameClient initialized successfully");
        Ok(())
    }

    pub fn mark_initialized(&mut self) {
        // Native Main owns its client directly. Snapshot, frame, bone and FX
        // operations receive that owner and never publish its address.
        self.shell.campaign_manager.init();
        self.initialized = true;
    }

    /// Mark native initialization using the receiving application's Campaign.ini.
    pub fn mark_initialized_with_campaign_definitions(
        &mut self,
        campaigns: &game_engine::common::ini::ini_campaign::CampaignStore,
    ) {
        self.shell.campaign_manager.install_definitions(campaigns);
        self.initialized = true;
    }

    /// Command ingress for the world admitted to this client, when bound.
    /// Ownerless compatibility callers use the legacy active-world queue.
    pub(crate) fn command_ingress_port(
        &self,
    ) -> Option<gamelogic::helpers::ClientCommandIngressPort> {
        self.visual_world
            .as_ref()
            .map(|visual_world| visual_world.command_ingress_port())
    }

    /// Bind the committed logic world's presentation queues to this client.
    /// A staged candidate does not call this until its world is installed.
    pub fn bind_visual_world(&mut self, visual_world: gamelogic::helpers::ClientVisualHandle) {
        if self.initialized && self.input.authority == ClientInputAuthority::StandaloneCore {
            // The standalone core's ControlBar hooks follow its bound world.
            crate::helpers::register_legacy_core_control_bar_ui_ingress(
                visual_world.world_services(),
            );
        }
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.bind_logic_world(visual_world.world_services());
        }
        gamelogic::helpers::install_legacy_tracer_ray_owner_in(
            visual_world.world_services(),
            std::sync::Arc::clone(&self.drawables.tracer_ray)
                as std::sync::Arc<dyn std::any::Any + Send + Sync>,
        );
        if self.input.authority == ClientInputAuthority::StandaloneCore {
            crate::fx_list::register_fx_list_manager_bridge_for_world(visual_world.world_services());
        }
        crate::drawable::logic_visual_hooks::ensure_logic_draw_hooks_in(
            visual_world.world_services(),
        );
        crate::helpers::register_observer_audio_locality_hooks_in(visual_world.world_services());
        crate::helpers::register_observer_audio_view_hooks_in(visual_world.world_services());
        visual_world
            .observer_audio_view_port()
            .set_observer_audio_view(crate::helpers::observer_audio_view_state(
                &self.tactical_view,
            ));
        self.visual_world = Some(visual_world);
    }

    /// Discard presentation-owned Drawable state after a successful world
    /// replacement.
    ///
    /// This is deliberately narrower than `reset`: it touches no client
    /// subsystems or map assets.  Before the drawables are dropped, reset their
    /// non-Xfer direct-shroud history so any retained implementation observes
    /// the same clear-frame/full-obscured defaults as a newly created
    /// Drawable.  Objectless and unbound drawables are not assigned a direct
    /// association; after invalidation they are absent just like all other
    /// presentation drawables.
    pub fn invalidate_presentation_drawable_world(&mut self) {
        // Explicit void world boundary, never a Drop cleanup. A poisoned
        // required service cannot silently discard owner retirement.
        self.try_invalidate_presentation_drawable_world()
            .expect("native Drawable retirement must complete before invalidation");
    }

    fn try_invalidate_presentation_drawable_world(&mut self) -> GameClientResult<()> {
        self.drawables
            .preflight_native_retirement_with_device(self.audio.native_audio_device.as_ref())?;
        self.retire_native_drawable_particles(None)?;
        self.drawables
            .finish_native_retirement_with_device(self.audio.native_audio_device.as_ref())?;
        self.invalidate_presentation_shell();
        for drawable in self.drawables.drawable_map.values_mut() {
            drawable.reset_volatile_shroud_state();
        }
        self.drawables.drawable_map.clear();
        self.drawables.anim2d = Default::default();
        self.drawables.native_drawable_order.clear();
        self.drawables.ray_effects.reset();
        self.drawables.fx.scene = Default::default();
        self.drawables.tracer_ray.clear();
        self.drawables.beacons = Default::default();
        self.drawables.owned_laser_order.clear();
        self.drawables.drawable_object_map.clear();
        self.drawables.presentation_direct_drawable_bindings.clear();
        self.drawables.text_bearing_drawables.clear();
        self.shadows.map.clear();
        self.timing.rendered_object_count = 0;
        self.render.render_bridge.reset_world_after_drawable_retirement();
        self.drawable_manager.clear_drawables();
        // Particle/native retirement has succeeded; clear both playback and
        // transport now, before another world can be installed or rendered.
        self.clear_world_animation_runtime_after_retirement()?;
        Ok(())
    }

    /// Retire the native Drawable roster before the application audio owner is
    /// shut down. Each ambient stop enters the bound AudioManager's request
    /// queue in the same module-destruction order as ordinary removal.
    pub fn retire_native_drawables_for_application_shutdown(&mut self) -> GameClientResult<()> {
        // The engine has joined its worker. A panic may have dropped the
        // callback token before finish_drawable_tick could receive it.
        self.drawables.reclaim_abandoned_tick();
        self.drawables
            .finish_native_retirement_with_device(self.audio.native_audio_device.as_ref())?;
        self.drawables.drawable_map.clear();
        self.drawables.native_drawable_order.clear();
        self.drawables.drawable_object_map.clear();
        self.drawables.owned_laser_order.clear();
        Ok(())
    }

    pub fn retire_native_direct_audio(&mut self) {
        if let Some(audio) = self.subsystem_manager.audio.as_ref() {
            lock_or_recover(audio).retire_direct_audio();
        }
    }

    fn clear_world_animation_runtime_after_retirement(&mut self) -> GameClientResult<()> {
        let ui = self.subsystem_manager.in_game_ui.as_mut();
        self.effects.owned_world_animations.clear_runtime();
        if let Some(ui) = ui {
            ui.replace_world_anims_from_presentation(&[]);
        }
        Ok(())
    }

    /// Admit a detached semantic CPU world without reconstructing or renumbering
    /// its Drawables. Retire the old world's effects while its visual handle is
    /// still bound. The application must call this before replacing GameLogic.
    ///
    /// This retains the existing required retirement capability and can fail;
    /// callers must not treat failure as an empty candidate or continue commit.
    pub fn retire_native_drawable_world_for_replace(&mut self) -> GameClientResult<()> {
        self.try_invalidate_presentation_drawable_world()?;
        self.effects.command_hints.clear();
        Ok(())
    }
    /// Only after retirement succeeded. No callbacks or failure after moving
    /// the candidate, so its IDs/order and continuation are installed unchanged.
    pub fn install_prepared_native_drawable_world(&mut self, world: NativeDrawableWorld) {
        self.pending_drawable_post_process_order = None;
        self.drawables = crate::core::scene_access::SceneOwner::new(world);
        self.radius_snapshot.clear();
    }

    /// Resets the game client for a new game
    pub fn reset(&mut self) -> GameClientResult<()> {
        // A client-only reset cannot infer the world that owns a popup pause.
        if self.shell.menu_manager.popup_message().is_some_and(|data| data.pause) {
            return Err(GameClientError::SubsystemError(
                "paused popup reset requires its receiving Core world or native host retirement"
                    .into(),
            ));
        }
        self.reset_with_popup_retirement(|client| {
            let _ = client.clear_owned_popup_message();
        })
    }

    fn reset_with_popup_retirement(
        &mut self,
        retire_popup: impl FnOnce(&mut Self),
    ) -> GameClientResult<()> {
        self.pending_drawable_post_process_order = None;
        self.loading.load_screen.movies.reset();
        self.reset_with_window_owner(retire_popup)
    }

    fn reset_with_window_owner(
        &mut self,
        retire_popup: impl FnOnce(&mut Self),
    ) -> GameClientResult<()> {
        self.effects.command_hints.clear();
        self.render.receiving_draw_icon_ui = true;
        self.render.drawable_icon_camera = None;
        if let Some(renderer) = self.ui.ui_renderer.as_mut() {
            renderer.clear_client_presentation();
        }
        self.shell.startup_sizzle_pending = false;

        // GameClient.cpp:435 resets InGameUI before destroying Drawables.
        // Its popup clear destroys the WND before resuming the paired world
        // (InGameUI.cpp:5187). Keep both operations in this same reset phase.
        self.subsystem_manager.reset_in_game_ui()?;
        self.with_ui_effects(None, |effects| {
            crate::gui::callbacks::quit_menu::hide_quit_menu(effects);
        });
        retire_popup(self);

        self.try_invalidate_presentation_drawable_world()?;

        // Reset subsystems
        self.scripts.display.stop_native_movie();
        self.subsystem_manager
            .reset_all(self.scripts.display.fx_mut(), &self.environment.lighting)?;
        // C++ GameClient::reset unconditionally calls TheEva->reset
        // (GameClient.cpp:450); ClientInputAuthority only decides who owns
        // camera input, not whether this client owns an EVA speaker.
        let world = self
            .visual_world
            .as_ref()
            .map(|handle| std::sync::Arc::clone(handle.world_services()));
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            match world.as_deref() {
                Some(world) => crate::eva::reset_eva_system_for_world(&mut ui.eva, world),
                // No bound world: there is no logic EVA flag to re-arm.
                None => {
                    ui.eva.set_host_frame(0);
                    ui.eva.clear_host_sufficient_power();
                    ui.eva.reset();
                }
            }
        }
        if let Some(particles) = self.drawables.particles.as_mut() { particles.reset_runtime(); };

        // C++ GameClient.cpp:438-451 clears Drawables, then resets the
        // Display/Terrain/RayEffects for the next match. Drop the Rust
        // transient tracer/ray/light streams at the same boundary.
        crate::effects::clear_live_effects_after_drawables(self.fx_mut());


        // C++ GameClient.cpp:451-452 TheSnowManager->reset() restores
        // m_isVisible=TRUE so SHOW_WEATHER=No does not stick across maps.
        self.effects.snow.reset();

        log::info!("GameClient reset completed");
        Ok(())
    }

    // Subsystem initialization methods

    pub fn init_core_subsystems(&mut self) -> GameClientResult<()> {
        log::debug!("Initializing core subsystems");
        self.init_draw_group_info()?;

        Ok(())
    }

    fn init_draw_group_info(&mut self) -> GameClientResult<()> {
        // C++ parity: DrawGroupInfo is loaded before the display string manager.
        let mut ini = INI::new();
        ini.load("Data/INI/DrawGroupInfo.ini", INILoadType::Overwrite)
            .map_err(|err| {
                GameClientError::SubsystemError(format!("DrawGroupInfo init failed: {err}"))
            })?;

        // C++ parity: localized DrawGroupInfo font overrides INI values.
        // Drop the ui_defs read guard before writing draw_group_info in the same group.
        let override_font = get_global_language_read()
            .map(|language| language.draw_group_info_font.clone())
            .filter(|font| !font.name.is_empty());
        if let (Some(font), Some(draw_group_info)) = (
            override_font,
            game_engine::common::ini::ini_draw_group_info::get_draw_group_info(),
        ) {
            let mut draw_group_info = draw_group_info.write();
            draw_group_info.font.name = font.name;
            draw_group_info.font.size = font.size;
            draw_group_info.font.is_bold = font.bold;
        }

        if let Some(draw_group_info) =
            game_engine::common::ini::ini_draw_group_info::get_draw_group_info()
        {
            let draw_group_info = draw_group_info.read();
            let owned_draw_group_info = self.ensure_draw_group_info();
            write_or_recover(&owned_draw_group_info).apply_common(&draw_group_info);
        }

        Ok(())
    }

    pub fn init_input_subsystems(&mut self) -> GameClientResult<()> {
        log::debug!("Initializing input subsystems");

        // Create keyboard
        let mut keyboard = create_keyboard();
        keyboard.init()?;
        self.subsystem_manager.input_keyboard = Some(keyboard);

        // Create mouse
        let mut mouse = create_mouse();
        mouse.init()?;
        self.subsystem_manager.input_mouse = Some(mouse);

        Ok(())
    }

    fn init_localized_ui_resources(&mut self) -> GameClientResult<()> {
        log::info!("init_localized_ui_resources: loading GameText strings");
        let loaded_strings = {
            let mut text = write_or_recover(self.game_text_store());
            let count = text.load_runtime_strings().map_err(|err| {
                GameClientError::SubsystemError(format!("GameText init failed: {err}"))
            })?;
            if count != 0 {
                text.publish_legacy_language_strings();
            }
            count
        };
        log::info!("Loaded {loaded_strings} localized GameText strings");

        log::info!("init_localized_ui_resources: loading mapped images");
        game_engine::common::ini::ini_mapped_image::ImageCollection::load_global(512);
        log::info!("init_localized_ui_resources: load_global done, syncing");
        let imported = sync_mapped_images_from_common();
        log::info!("Imported {imported} mapped images into client image collection");
        log_startup_shell_mapped_images();

        Ok(())
    }

    pub fn init_display_subsystems(&mut self) -> GameClientResult<()> {
        let video_catalog = crate::video_player::VideoIniCatalogSources::from_game_file_system();
        self.init_display_subsystems_with_startup_content(&video_catalog, None)
    }

    fn video_search_paths(&self) -> crate::video_player::VideoSearchPaths {
        let game_root = self.media.movie_install_root.clone()
            .or_else(|| {
                ["GENERALS_ASSETS_DIR", "GENERALS_RETAIL_DIR"]
                    .into_iter()
                    .find_map(std::env::var_os)
                    .map(PathBuf::from)
            })
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let game_root = if game_root.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("Data")) {
            game_root.parent().map(PathBuf::from).unwrap_or(game_root)
        } else { game_root };
        let mod_dir = get_global_data().and_then(|data| {
            let data = data.read();
            let value = data.mod_dir.trim();
            (!value.is_empty()).then(|| PathBuf::from(value))
        });
        crate::video_player::VideoSearchPaths::new(
            mod_dir,
            game_root,
            game_engine::common::ini::ini_webpage_url::get_registry_language().to_string(),
        )
    }

    /// Install the receiving application's immutable startup content before
    /// Shell can open windows or request a movie.
    pub fn init_display_subsystems_with_startup_content(
        &mut self,
        video_catalog: &crate::video_player::VideoIniCatalogSources,
        movie_install_root: Option<PathBuf>,
    ) -> GameClientResult<()> {
        log::info!("init_display_subsystems: starting");
        // C++ initializes TheVideoPlayer before Shell can request menu movies.
        // Game subsystem registration reuses these paths after display startup.
        self.media.movie_install_root = movie_install_root;
        let video_player_slot = self.ensure_video_player_slot();
        let video_search_paths = self.video_search_paths();
        crate::video_player::init_video_player_slot(
            &video_player_slot,
            &video_search_paths,
            video_catalog,
        );
        if let Some(device) = self.audio.native_audio_device.as_ref() {
            crate::video_player::bind_video_slot_movie_audio_device(&video_player_slot, device);
        }
        self.scripts.display
            .bind_video_player_slot(video_player_slot.clone());
        self.loading.load_screen.movies.bind_video_player(video_player_slot);
        // Definitions have been loaded; construction itself publishes nothing.
        if !self.shell.menu_host.shell_map_is_configured() {
            if let Some(global) = get_global_data() {
                let definitions = global.read();
                self.shell.menu_host.configure_shell_map(
                    crate::gui::campaign_launch_host_bridge::ShellMapSettings {
                        initial_file: definitions.files.initial_file.clone(),
                        enabled: definitions.media.shell_map_on,
                        map: definitions.media.shell_map_name.clone(),
                    },
                );
            }
        }

        self.init_localized_ui_resources()?;

        if self.subsystem_manager.font_library.is_none() {
            log::info!("init_display_subsystems: initializing FontLibrary");
            let mut font_library = FontLibrarySubsystem::new();
            font_library.init()?;
            self.subsystem_manager.font_library = Some(Arc::new(parking_lot::Mutex::new(font_library)));
        }


        if self.subsystem_manager.display_strings.is_none() {
            let mut display_strings = DisplayStringManagerSubsystem::new();
            display_strings.init()?;
            self.subsystem_manager.display_strings = Some(Arc::new(Mutex::new(display_strings)));
        }

        log::debug!("init_display_subsystems done");
        Ok(())
    }

    /// Shared handle to this client's UI state.
    pub fn ui_owner(&self) -> UiOwner {
        self.ui.ui_owner.clone()
    }

    /// The UI owns the live value (meta-event player switches write it through
    /// `ReceivingUi`); the field covers a client with no UI installed yet.
    pub(crate) fn local_player_id(&self) -> i32 {
        self.subsystem_manager
            .in_game_ui
            .as_ref()
            .map_or(self.local_player_id, |ui| ui.local_player_id())
    }

    /// C++ `InitRandom(seed)` presentation half: reseed this instance's
    /// client stream only.
    pub fn seed_presentation_random(&mut self, seed: u32) {
        self.client_random.seed_random(seed);
    }

    /// Borrow this client's message pipeline for its synchronous producer/consumer operations.
    pub fn message_stream(&self) -> &crate::message_stream::message_stream::MessageStream {
        &self.input.message_stream
    }

    /// Borrow this client's message pipeline for an explicit producer operation.
    pub fn message_stream_mut(
        &mut self,
    ) -> &mut crate::message_stream::message_stream::MessageStream {
        &mut self.input.message_stream
    }
    /// Authored CommandMap belonging to this receiving client.
    pub fn meta_map(&self) -> &crate::message_stream::command_map::MetaMap {
        &self.shell.menu_manager.command_map
    }

    pub fn meta_map_mut(&mut self) -> &mut crate::message_stream::command_map::MetaMap {
        &mut self.shell.menu_manager.command_map
    }

    pub fn init_audio_subsystems(&mut self) -> GameClientResult<()> {
        if self.subsystem_manager.audio.is_none() {
            let mut audio = AudioSubsystem::new()
                .map_err(|e| GameClientError::SubsystemError(format!("Audio init failed: {e}")))?;
            if let Some(device) = self.audio.native_audio_device.as_ref() {
                audio.bind_common_audio_instance(
                    std::sync::Arc::clone(device),
                    self.audio.native_audio_instance.clone(),
                );
            }
            audio.init()?;
            let audio_arc = Arc::new(Mutex::new(audio));
            let hook_audio = Arc::clone(&audio_arc);
            self.fx_mut().register_audio(Box::new(move |event, position| {
                if let Ok(mut guard) = hook_audio.lock() {
                    let _ = guard.play_event(event, position);
                }
            }));
            let button_audio = Arc::clone(&audio_arc);
            self.ui_owner()
                .register_gui_sound_hook(Box::new(move |event| {
                    if let Ok(mut guard) = button_audio.lock() {
                        let _ = guard.play_event(event, None);
                    }
                }));
            self.subsystem_manager.audio = Some(audio_arc);
        }

        Ok(())
    }

    pub fn init_game_subsystems(&mut self) -> GameClientResult<()> {
        crate::snow::register_weather_definition_parser();
        if self.input.authority == ClientInputAuthority::StandaloneCore {
            {
                let eva = self
                    .subsystem_manager
                    .in_game_ui
                    .get_or_insert_with(crate::core::subsystems::InGameUISubsystem::default);
                crate::eva::initialize_eva_system(&mut eva.eva)
            }.map_err(|err| {
                GameClientError::SubsystemError(format!("Eva init failed: {err}"))
            })?;
        }
        if self.subsystem_manager.terrain_visual.is_none() {
            let mut terrain_visual = TerrainVisualStub::default();
            terrain_visual.init()?;
            let terrain_visual = Arc::new(Mutex::new(terrain_visual));
            self.subsystem_manager.terrain_visual = Some(terrain_visual);
        }

        if let Some(terrain_visual) = self.subsystem_manager.terrain_visual.as_ref() {
            let terrain_visual = Arc::clone(terrain_visual);
            let _ = register_terrain_tree_hook(Arc::new(move |event| {
                if let Ok(mut terrain) = terrain_visual.lock() {
                    match event {
                        TerrainTreeEvent::Add(tree) => terrain.add_tree_registration(tree),
                        TerrainTreeEvent::Remove(drawable_id) => {
                            terrain.remove_tree_registration(drawable_id)
                        }
                    }
                }
            }));
        }
        let _ = register_terrain_unit_moved_hook(Arc::new(|info: TerrainUnitMovedInfo| {
            crate::terrain::notify_terrain_unit_moved(
                crate::terrain::TreeCollisionUnit {
                    object_id: info.object_id,
                    position: glam::Vec3::new(info.x, info.y, info.z),
                    direction_2d: glam::Vec2::new(info.dir_x, info.dir_y),
                    major_radius: info.major_radius,
                    minor_radius: info.minor_radius,
                    geometry_type: if info.is_box {
                        crate::terrain::TreeGeometryType::Box
                    } else {
                        crate::terrain::TreeGeometryType::Cylinder
                    },
                    crusher_level: info.crusher_level,
                    immobile: info.immobile,
                },
                info.frame,
            );
        }));

        init_fx_list_store()
            .map_err(|e| GameClientError::SubsystemError(format!("FXList init failed: {e}")))?;
        if self.input.authority == ClientInputAuthority::StandaloneCore {
            crate::fx_list::register_fx_list_manager_bridge();
        }
        crate::effects::particle_manager::initialize_particle_system_manager(
            &mut self.drawables.particles,
        );

        if self.subsystem_manager.decal_manager.is_none() {
            let decals = Arc::new(Mutex::new(DecalManager::default()));
            self.fx_mut().register_decal_manager(Arc::clone(&decals));
            let _ = register_scorch_hook(Arc::new(move |position, size, type_id| {
                // C++ W3DGameClient::addScorch → terrain scorch only, no decal.
                let _ = crate::terrain::scorch_mesh::add_terrain_scorch(
                    [position.x, position.y, position.z],
                    size,
                    type_id,
                );
            }));
            self.subsystem_manager.decal_manager = Some(decals);
        }

        let mut prefs = UserPreferences::new();
        let _ = prefs.load("Options.ini");
        if let Some(value) = prefs.get_string("DynamicGameLOD") {
            game_engine::common::game_lod::set_dynamic_lod_from_string(value);
        }
        if let Some(value) = prefs.get_string("StaticGameLOD") {
            game_engine::common::game_lod::set_static_lod_from_string(value);
        }
        // C++ W3DDisplay::init: if getStaticLODLevel()==UNKNOWN, find+set.
        game_engine::common::game_lod::ensure_static_lod_applied();

        self.init_receiving_in_game_ui()?;

        // C++ GameClient.cpp:351-353 creates and initializes
        // `TheChallengeGenerals` immediately after TheInGameUI.  The Rust UI
        // object is now only a projection of Common's authoritative authored
        // persona table, which also serves headless Skirmish validation.
        self.shell.menu_manager.init_challenge_generals();

        // Observer-locality and tactical-view audio hooks are installed by
        // bind_visual_world into the exact admitted world; installing them
        // here would select whatever world happened to be active during
        // client initialization.
        if self.input.authority == ClientInputAuthority::StandaloneCore {
            // The hooks belong to this client's own world; an unbound
            // client has no world to install them in (fails closed).
            if let Some(handle) = self.visual_world.as_ref() {
                crate::helpers::register_legacy_core_control_bar_ui_ingress(
                    handle.world_services(),
                );
            }
        }
        self.install_core_nonwindow_script_services();

        self.effects.snow_base_definition =
            game_engine::common::ini::ini_weather::get_base_weather_setting()
                .as_ref()
                .map(crate::snow::WeatherSetting::from_common)
                .unwrap_or_default();
        self.effects.snow_definition = self.effects.snow_base_definition.clone();
        self.effects.snow.init_with_definition(&self.effects.snow_definition);

        if self.subsystem_manager.video_player.is_none() {
            let slot = self.ensure_video_player_slot();
            let mut video_player =
                VideoPlayerSubsystem::new(slot.clone(), self.video_search_paths());
            video_player.init()?;
            if let Some(device) = self.audio.native_audio_device.as_ref() {
                crate::video_player::bind_video_slot_movie_audio_device(&slot, device);
            }
            self.subsystem_manager.video_player = Some(Arc::new(Mutex::new(video_player)));
        }

        Ok(())
    }

    pub fn post_process_display_strings(&mut self) -> GameClientResult<()> {
        let draw_group_info = self.ensure_draw_group_info();
        let draw_group_info = read_or_recover(&draw_group_info);
        if let Some(display_strings) = self.subsystem_manager.display_strings.as_ref() {
            let mut display_strings = display_strings.lock().map_err(|_| {
                GameClientError::SubsystemError(
                    "Display string manager lock poisoned during post-process load".to_string(),
                )
            })?;
            self.ui.ui_owner.with_display_string_manager_mut(|manager| {
                display_strings.post_process_load(&draw_group_info, manager)
            })?;
        }
        Ok(())
    }

    fn install_core_nonwindow_script_services(&self) {
        if let Ok(mut engine_guard) = gamelogic::get_script_engine().write() {
            if let Some(engine) = engine_guard.as_mut() {
                let world = engine.owning_world_services();
                engine.set_action_handler(Some(Arc::new(GameClientScriptActionHandler::for_world(
                    world.as_ref(),
                ))));
            }
        }
    }

    pub fn reset_message_stream(&mut self) -> GameClientResult<()> {
        self.shell.menu_host.clear_pending();
        self.input.message_stream.clear_messages();
        Ok(())
    }

    fn init_network_bridge(&mut self) {
        if self.network_bridge.is_some() {
            return;
        }

        match NetworkBridgeHandle::install() {
            Some(handle) => {
                log::info!("Network command bridge installed");
                self.network_bridge = Some(handle);
            }
            None => {
                log::debug!(
                    "Network interface unavailable; network command bridge not installed yet"
                );
            }
        }
    }

    // Update methods

    pub fn create_frame_tick_message(&mut self) -> GameClientResult<()> {
        let frame = self.frame;
        let message = self
            .input.message_stream
            .append_message(GameMessageType::FrameTick(frame));
        message.append_timestamp_argument(frame);
        Ok(())
    }

    /// Supply lighting facts from the GameLogic instance that drives this client.
    /// This keeps message callbacks from consulting process-wide weather state.
    pub fn set_session_model_environment(
        &mut self,
        lighting: &game_engine::common::ini::ini_game_data::LightingContentRules,
        weather_is_snowy: bool,
    ) {
        self.environment.time_of_day = lighting.time_of_day as i32;
        self.environment.weather_is_snowy = weather_is_snowy;
        self.environment.force_models_to_follow_time_of_day =
            lighting.force_models_to_follow_time_of_day;
        self.environment.force_models_to_follow_weather = lighting.force_models_to_follow_weather;
        self.environment.lighting.clone_from(lighting);
    }

    /// Transfer a local demo TOD input to the GameLogic instance driving this client.
    pub fn take_requested_session_time_of_day(
        &mut self,
    ) -> Option<game_engine::common::ini::TimeOfDay> {
        self.subsystem_manager
            .in_game_ui
            .as_mut()
            .and_then(|ui| ui.requested_session_time_of_day.take())
    }

    pub fn take_host_options_requests(
        &mut self,
    ) -> Vec<crate::gui::options_host_bridge::HostOptionsRequest> {
        self.shell.menu_host.options.take_requests()
    }
    pub fn take_menu_host_requests(
        &mut self,
    ) -> Vec<crate::gui::campaign_launch_host_bridge::MenuHostRequest> {
        self.shell.menu_host.take_requests()
    }
    pub fn has_menu_host_requests(&self) -> bool {
        self.shell.menu_host.has_requests()
    }
    pub fn clear_pending_client_messages(&mut self) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            crate::gui::control_bar::clear_host_control_bar_requests(ui);
            crate::gui::control_bar::clear_host_production_pause_requests(ui);
        }
        self.input.message_stream.clear_messages();
        self.shell.menu_host.clear_pending();
    }
    pub fn set_receiving_menu_cursor_visibility(&mut self, visible: bool) {
        if let Some(mouse) = self.subsystem_manager.input_mouse.as_mut() {
            mouse.set_cursor_visible(visible);
        }
    }
    pub fn reset_receiving_menu_placement(&mut self) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            ui.reset_menu_placement();
        }
    }

    pub fn script_display_receiver(
        &mut self,
    ) -> &mut crate::core::script_action_handler::ScriptDisplayReceiver {
        &mut self.scripts.display
    }

    pub fn take_pending_display_mode(
        &mut self,
    ) -> Option<crate::display::display_fx::PendingDeviceMode> {
        self.scripts.display.take_pending_device_mode()
    }

    pub fn clear_owned_popup_message(&mut self) -> Option<(bool, bool)> {
        self.with_ui_effects(None, |effects| {
            crate::gui::callbacks::in_game_popup_message::clear_popup_message(effects)
                .map(|data| (data.pause, data.pause_music))
        })
    }
    pub fn with_ui_effects<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        operation: impl FnOnce(&mut crate::gui::ui_effects::UiEffects<'_>) -> R,
    ) -> R {
        self.with_ui_effects_and_audio(menu_world, None, operation)
    }

    pub fn with_ui_effects_and_menu_audio<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        audio: &mut dyn crate::gui::menu_audio::MenuAudioEffects,
        operation: impl FnOnce(&mut crate::gui::ui_effects::UiEffects<'_>) -> R,
    ) -> R {
        self.with_ui_effects_and_audio(menu_world, Some(audio), operation)
    }

    fn init_receiving_in_game_ui(&mut self) -> GameClientResult<()> {
        // IME callbacks can allocate this client’s UI during display startup.
        // Finish initializing that same instance and its native transport.
        self.ensure_receiving_in_game_ui();
        let ui = self.subsystem_manager.in_game_ui.as_mut().expect("receiving UI");
        ui.init()?;
        if let Some(handle) = self.visual_world.as_ref() {
            ui.bind_logic_world(handle.world_services());
        }
        // InGameUI.cpp creates the transport eagerly. Native presentation
        // binds directly to this client's recorder, including during seeks.
        Ok(())
    }

    fn ensure_receiving_in_game_ui(&mut self) {
        if self.subsystem_manager.in_game_ui.is_none() {
            self.set_in_game_ui_subsystem(InGameUISubsystem::default());
        }
    }

    pub(super) fn with_ui_effects_and_audio<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        mut audio: Option<&mut dyn crate::gui::menu_audio::MenuAudioEffects>,
        operation: impl FnOnce(&mut crate::gui::ui_effects::UiEffects<'_>) -> R,
    ) -> R {
        // WND callbacks can run before full subsystem initialization.
        self.ensure_receiving_in_game_ui();
        let owner = &self.ui.ui_owner;
        let mut messages = Vec::new();
        let mut effects = crate::gui::ui_effects::UiEffects {
            cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
            menu_audio: audio
                .as_mut()
                .map(|audio| &mut **audio as &mut dyn crate::gui::menu_audio::MenuAudioEffects),
            client_frame: Some(self.frame),
            // Chat/UI message paths need a frame even without MenuWorldFacts.
            logic_frame: Some(menu_world.as_ref().map(|facts| facts.logic_frame).unwrap_or(0)),
            ui: self.subsystem_manager.in_game_ui.as_mut(),
            menus: Some(self.shell.menu_manager.receiving_menus()),
            ui_owner: Some(owner),
            campaign_manager: Some(&mut self.shell.campaign_manager),
            menu_world,
            menu_host: Some(&mut self.shell.menu_host),
            script_display: Some(&mut self.scripts.display),
            ..crate::gui::ui_effects::UiEffects::new(&mut messages)
        };
        let result = operation(&mut effects);
        drop(effects);
        for message in messages {
            self.input.message_stream.append_message_value(message);
        }
        result
    }

    pub fn init_recorder_bridge(&self) {
        init_recorder();

        let command_source: Arc<dyn Fn() -> Vec<GameMessage> + Send + Sync> = Arc::new(|| {
            let command_list_arc = get_command_list();
            let read_result = command_list_arc.read();
            match read_result {
                Ok(command_list) => command_list.snapshot_messages(),
                Err(_) => Vec::new(),
            }
        });

        let command_sink: Arc<dyn Fn(GameMessage) + Send + Sync> = Arc::new(|message| {
            let command_list_arc = get_command_list();
            let write_result = command_list_arc.write();
            if let Ok(mut command_list) = write_result {
                command_list.append_message(message);
            }
        });

        let command_cull: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {
            let command_list_arc = get_command_list();
            let write_result = command_list_arc.write();
            if let Ok(mut command_list) = write_result {
                command_list.retain_messages(|msg| {
                    let msg_type = msg.get_type().clone();
                    !(is_network_command_message(&msg_type)
                        && !matches!(msg_type, GameMessageType::LogicCRC(_)))
                });
            }
        });

        with_recorder_mut(|recorder| {
            recorder.set_command_source(Some(command_source));
            recorder.set_command_sink(Some(command_sink));
            recorder.set_command_cull(Some(command_cull));
            recorder.set_game_mode_provider(Some(Arc::new(TheGameLogic::get_game_mode)));
            // UI visibility is admitted by the lexical receiving-client boundary,
            // never a retained Send+Sync callback selecting a window manager.
        });
    }
}

#[cfg(test)]
mod native_world_install_tests {
    use super::*;

    #[test]
    fn whole_native_world_install_keeps_candidate_ids_order_and_peer() {
        crate::test_support::ensure_ambient_host();
        let mut receiving = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        receiving
            .drawables
            .admit_native_drawable(DrawableId(7), Box::new(BasicDrawable::new(DrawableId(7))));
        peer.drawables
            .admit_native_drawable(DrawableId(7), Box::new(BasicDrawable::new(DrawableId(7))));
        peer.drawables.next_drawable_id = DrawableId(80);
        let mut candidate = NativeDrawableWorld::new();
        candidate
            .admit_native_drawable(DrawableId(41), Box::new(BasicDrawable::new(DrawableId(41))));
        candidate
            .admit_native_drawable(DrawableId(12), Box::new(BasicDrawable::new(DrawableId(12))));
        candidate.next_drawable_id = DrawableId(52);
        receiving
            .retire_native_drawable_world_for_replace()
            .unwrap();
        receiving.install_prepared_native_drawable_world(candidate);
        assert_eq!(
            receiving.drawables.native_drawable_order,
            vec![DrawableId(12), DrawableId(41)]
        );
        assert_eq!(receiving.drawables.next_drawable_id, DrawableId(52));
        assert!(
            !receiving
                .drawables
                .drawable_map
                .contains_key(&DrawableId(7))
        );
        assert_eq!(peer.drawables.native_drawable_order, vec![DrawableId(7)]);
        assert_eq!(peer.drawables.next_drawable_id, DrawableId(80));
        assert_eq!(receiving.drawables.alloc_drawable_id(), DrawableId(52));
        assert_eq!(peer.drawables.alloc_drawable_id(), DrawableId(80));
    }
}

#[cfg(test)]
mod load_screen_latch_owner_tests {
    use super::GameClient;

    #[test]
    fn host_legal_notice_is_localized_and_quick_start_does_not_block() {
        let make_client = || {
            let mut client = GameClient::new_with_input_authority(
                super::ClientInputAuthority::NativeHosted,
            ).unwrap();
            client.ensure_game_text_store().write().unwrap()
                .replace_map_strings("GUI:EACopyright\n\"Local notice\"\nEND\n");
            client
        };
        let mut regular = make_client();
        let mut quick = make_client();
        regular.begin_host_startup_notice(true);
        quick.begin_host_startup_notice(false);
        assert_eq!(regular.host_startup_notice(), Some("Local notice"));
        assert!(regular.host_startup_notice_active());
        assert!(quick.host_startup_notice().is_none());
        assert!(!quick.host_startup_notice_active());
    }

    #[test]
    fn shell_first_load_memory_is_owned_by_the_persistent_client() {
        crate::test_support::ensure_ambient_host();
        let mut receiving = GameClient::new().unwrap();
        let peer = GameClient::new().unwrap();

        assert!(receiving.shell.shell_game_first_load);
        assert!(peer.shell.shell_game_first_load);
        receiving.shell.shell_game_first_load = false;
        assert!(!receiving.shell.shell_game_first_load);
        assert!(peer.shell.shell_game_first_load);
    }
}

impl GameClient {
    pub fn set_ui_renderer(&mut self, renderer: crate::gui::UIRenderer) {
        if let Some(images) = &mut self.ui.receiving_ui_images {
            images.clear_gpu_textures();
        }
        self.effects.owned_world_animations.count_plates.clear();
        self.effects.owned_world_animations.images.clear_gpu_textures();
        self.ui.ui_renderer = Some(renderer);
    }
    pub fn ui_renderer(&self) -> Option<&crate::gui::UIRenderer> {
        self.ui.ui_renderer.as_ref()
    }
    pub fn ui_renderer_mut(&mut self) -> Option<&mut crate::gui::UIRenderer> {
        self.ui.ui_renderer.as_mut()
    }
}

impl GameClient {
    pub fn diplomacy(&self) -> &crate::gui::callbacks::diplomacy::DiplomacyCallbacks {
        self.shell.menu_manager.diplomacy()
    }
}
