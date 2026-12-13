// GameClient construction, init, reset, and subsystem/translator bootstrap.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

impl GameClient {
    pub fn popup_save_load_bridge_installed(&self) -> bool {
        self.menu_manager.save_load_host_installed()
    }
    pub fn publish_popup_save_load_entries(
        &mut self,
        entries: Vec<crate::gui::callbacks::popup_save_load::PopupSaveLoadEntry>,
    ) {
        self.menu_manager.publish_save_load_entries(entries);
    }
    pub fn complete_popup_save_load_delete(
        &mut self,
        entries: Vec<crate::gui::callbacks::popup_save_load::PopupSaveLoadEntry>,
    ) {
        self.with_window_event_effects(None, |effects| {
            crate::gui::callbacks::popup_save_load::refresh_host_popup_save_load_after_delete(
                entries, effects,
            );
        });
    }
    pub fn take_popup_save_load_requests(
        &mut self,
    ) -> Vec<crate::gui::callbacks::popup_save_load::HostPopupSaveLoadPublishedRequest> {
        self.menu_manager.take_save_load_requests()
    }

    pub fn in_game_callbacks(&self) -> &crate::gui::callbacks::ingame_callbacks::InGameUISystem {
        self.menu_manager.ingame_ui()
    }
    pub fn set_in_game_chat_type_owned(
        &mut self,
        chat_type: crate::gui::callbacks::ingame_callbacks::InGameChatType,
        local_player_active: bool,
    ) {
        let label = self
            .menu_manager
            .ingame_ui_mut()
            .assign_chat_type(chat_type.clone());
        if let Some(label) = label {
            let text = crate::gui::callbacks::ingame_callbacks::chat_type_label(
                &chat_type,
                local_player_active,
            );
            let _ = label.borrow_mut().set_text(&text);
        }
    }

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

    pub(crate) fn capture_w3d_ghost_snapshot(
        &mut self,
        source: &gamelogic::object::w3d_ghost_object::W3DGhostSnapshotCaptureSource,
    ) -> Option<generals_sim::w3d_ghost::W3DGhostSnapshotCapture> {
        let recoil = self.recoil_glam_for_object(source.object_id);
        let bridge = self.render_bridge_mut();
        let generation = bridge.capture_window_generation_for_source(source)?;
        bridge.materialize_exact_mesh_w3d_ghost_capture_at(source, generation, recoil)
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
        let window_manager_owner = WindowManagerOwner::new();
        // C++ TheGameText of this client, read by its own window callbacks.
        let game_text_store =
            std::sync::Arc::new(std::sync::RwLock::new(crate::game_text::GameText::default()));
        window_manager_owner.with_manager(|wm| wm.admit_game_text(std::sync::Arc::clone(&game_text_store)));
        // NativeHosted is supplied the application's Common audio device by
        // its host. Keep the standalone playback stack exclusive to the
        // standalone client so a native GameClient does not open a second
        // platform stream during construction.
        let (audio_event_queue, music_system, speech_system, audio_engine) =
            match input_authority {
                ClientInputAuthority::StandaloneCore => (
                    Some(AudioEventQueue::new(256)),
                    Some(MusicSystem::new()),
                    Some(SpeechSystem::new()),
                    AudioEngine::new().ok(),
                ),
                ClientInputAuthority::NativeHosted => (None, None, None, None),
            };
        let client = Self {
            window_manager_owner,
            prepare_background_layout: None,
            campaign_manager: crate::gui::campaign_manager::CampaignManager::new(),
            main_menu: crate::gui::shell::main_menu::MainMenu::new(),
            menu_manager: crate::gui::callbacks::menu_callbacks::MenuManager::new(),
            menu_host: crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default(),
            ui_renderer: None,
            ime: crate::gui::ime_manager::ImeManager::new(),
            script_display: crate::core::script_action_handler::ScriptDisplayReceiver::default(),
            script_runtime: crate::core::script_action_runtime::ScriptActionRuntime::new(),
            draw_schedule: crate::display::client_draw_schedule::ClientDrawScheduleState::default(),
            message_stream: crate::message_stream::message_stream::MessageStream::new(),
            input_authority,
            shell_game_first_load: true,
            host_startup_notice: None,
            window_videos: crate::gui::window_video_manager::ClientWindowVideos::new(),
            load_screen_runtime: crate::gui::load_screen::LoadScreenRuntime::default(),
            load_screen_messages: Vec::new(),
            frame: 0,
            session_time_of_day: 2,
            session_weather_is_snowy: false,
            session_force_models_to_follow_time_of_day: false,
            session_force_models_to_follow_weather: true,
            session_lighting: Default::default(),
            command_hints: Default::default(),
            owned_world_animations: OwnedWorldAnimations::default(),
            receiving_ui_images: None,
            mapped_image_collection: None,
            weather_setting: None,
            snow_manager: None,
            draw_group_info: None,
            game_text_store: Some(game_text_store),
            global_language_data: None,
            language_filter: None,
            smudge_manager: None,
            header_template_manager: None,
            translator_presentation_residual: None,
            host_command_authority: None,
            font_library: None,
            tactical_view: {
                let mut view = crate::display::view::View::new();
                view.init();
                view
            },
            terrain_visual_gpu: std::sync::Arc::new(parking_lot::Mutex::new(None)),
            render_bridge_next_line_id: std::sync::atomic::AtomicU64::new(1),
            win_draw_image_commands: std::sync::atomic::AtomicUsize::new(0),
            shipped_ui_draw_commands: std::sync::atomic::AtomicUsize::new(0),
            text_entry_draw_cnt: std::sync::atomic::AtomicU8::new(0),
            asset_id_counter: std::sync::atomic::AtomicU64::new(1),
            supply_and_tech_images: None,
            map_cache_manager: None,
            movie_install_root: None,
            video_player_slot: None,
            startup_shell_image_reported: std::collections::HashSet::new(),
            receiving_draw_icon_ui: true,
            drawable_icon_camera: None,
            snow: crate::snow::SnowManager::new(),
            snow_definition: crate::snow::WeatherSetting::default(),
            snow_base_definition: crate::snow::WeatherSetting::default(),
            last_visual_time_frame: u32::MAX,
            // C++ W3DDisplay initializes lastFrame to ~0; reset does not clear it.
            last_native_draw_frame: u32::MAX,
            native_particle_capability_gaps: Vec::new(),
            local_player_id: 0,
            native_audio_device: None,
            native_audio_instance: Default::default(),
            visual_world: None,
            last_applied_military_caption: None,
            last_applied_military_caption_remaining_ms: None,
            last_applied_cinematic_text: None,
            last_applied_cinematic_remaining_ms: None,
            cinematic_overlay_font: None,
            cinematic_overlay_frames: 0,
            last_live_ingame_hud_draw: LiveInGameHudDrawCounts::default(),

            render_bridge: crate::render_bridge::RenderBridge::new(),
            drawable_manager: crate::drawable::DrawableManager::new(),
            host_contained_flash_queue: Vec::new(),
            client_random: game_engine::common::random_value::RandomState::default(),
            audio_random: game_engine::common::random_value::RandomState::default(),
            drawables: drawable_world::DrawableWorld::new(),
            pending_drawable_post_process_order: None,
            loaded_map: None,
            translators: [TRANSLATOR_ID_INVALID; super::MAX_CLIENT_TRANSLATORS],
            num_translators: 0,
            command_translator: None,
            message_dispatcher: Arc::new(GameClientMessageDispatcher::new()),
            network_bridge: None,
            subsystem_manager: SubsystemManager::new(),
            audio_event_queue,
            music_system,
            speech_system,
            audio_engine,
            shadow_map: std::collections::HashMap::new(),
            shadows_enabled: true,
            rendered_object_count: 0,
            last_update_time: Instant::now(),
            presentation_shell_owner: std::sync::Arc::new(()),
            presentation_shell_generation: 0,
            target_frame_duration: Duration::from_millis(33),
            startup_sizzle_pending: false,
            initialized: false,
        };

        Ok(client)
    }

    /// Bind or replace the native application's audio device for this client.
    /// An already initialized audio subsystem must follow the new binding too.
    pub fn bind_native_audio_device(
        &mut self,
        device: std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
    ) {
        self.bind_native_audio_instance(device, Default::default());
    }

    /// Bind the native device and the scope shared by this engine's audio producers.
    pub fn bind_native_audio_instance(
        &mut self,
        device: std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        instance: game_engine::common::audio::AudioInstance,
    ) {
        if let Some(audio) = self.subsystem_manager.audio.as_ref() {
            audio
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .bind_common_audio_instance(std::sync::Arc::clone(&device), instance.clone());
        }
        if let Some(slot) = self.video_player_slot.as_ref() {
            crate::video_player::bind_video_slot_movie_audio_device(slot, &device);
        }
        self.native_audio_device = Some(device);
        self.native_audio_instance = instance;
    }

    /// Initializes all subsystems and resources
    /// Borrow this client's live campaign progress.
    pub fn campaign_manager(&self) -> &crate::gui::campaign_manager::CampaignManager {
        &self.campaign_manager
    }

    pub fn challenge_generals(&self) -> &crate::gui::challenge_generals::ChallengeGenerals {
        self.menu_manager.challenge_generals()
    }
    pub fn admit_challenge_generals(
        &mut self,
        catalog: crate::gui::challenge_generals::ChallengeGenerals,
    ) {
        self.menu_manager.admit_challenge_generals(catalog);
    }

    /// Mutably borrow this client's live campaign progress.
    pub fn campaign_manager_mut(&mut self) -> &mut crate::gui::campaign_manager::CampaignManager {
        &mut self.campaign_manager
    }

    /// Borrow the two receiving client owners needed by synchronous menu callbacks.
    pub fn campaign_and_menu_mut(
        &mut self,
    ) -> (
        &mut crate::gui::campaign_manager::CampaignManager,
        &mut crate::gui::shell::main_menu::MainMenu,
    ) {
        (&mut self.campaign_manager, &mut self.main_menu)
    }

    /// Borrow the receiver identity and the two disjoint menu recipients together.
    pub fn window_owner_campaign_and_menu_mut(
        &mut self,
    ) -> (
        &WindowManagerOwner,
        &mut crate::gui::campaign_manager::CampaignManager,
        &mut crate::gui::shell::main_menu::MainMenu,
    ) {
        (
            &self.window_manager_owner,
            &mut self.campaign_manager,
            &mut self.main_menu,
        )
    }

    /// Initialize a load screen using this client's persistent first-load state.
    /// Run a synchronous GameLogic operation with this client's load-screen recipient.
    /// The callback borrows both the adapter and client for the operation duration.
    pub fn with_load_screen_hooks<R>(
        &mut self,
        menu_audio: &mut dyn crate::gui::menu_audio::MenuAudioEffects,
        operation: impl FnOnce(&mut dyn generals_presentation::hooks::LoadScreenHooks) -> R,
    ) -> Result<R, String> {
        let mut hooks = crate::helpers::GameClientLoadScreenHooks::new(self, menu_audio)?;
        Ok(operation(&mut hooks))
    }

    /// Paired Core UI launch. The receiver remains borrowed through original
    /// preparation, map load and completion, never installed globally.
    pub fn prepare_and_start_core_game(
        &mut self,
        game_mode: i32,
        difficulty: i32,
        rank_points: i32,
        is_load: bool,
        menu_audio: &mut dyn crate::gui::menu_audio::MenuAudioEffects,
    ) -> Result<(), String> {
        self.with_load_screen_hooks(menu_audio, |hooks| {
            gamelogic::helpers::TheGameLogic::prepare_new_game_with_load_screen_hooks(
                game_mode,
                difficulty,
                rank_points,
                Some(&mut *hooks),
            )?;
            gamelogic::helpers::TheGameLogic::start_new_game_with_load_screen_hooks(
                is_load,
                Some(&mut *hooks),
            )
        })?
    }

    /// Set once before display initialization. The original client and a WND
    /// host keep their own startup layouts, including the hidden replay tree.
    pub fn set_host_presents_startup(&mut self, enabled: bool) {
        self.menu_host.host_presents_startup =
            enabled && self.input_authority == ClientInputAuthority::NativeHosted;
    }

    pub fn host_presents_startup(&self) -> bool {
        self.menu_host.host_presents_startup
    }

    /// ShellGameLoadScreen and the low-memory LegalPage use this same label.
    /// A native host displays it without sleeping on the window event thread.
    pub fn begin_host_startup_notice(&mut self, play_intro: bool) {
        if !self.host_presents_startup() || !self.shell_game_first_load {
            return;
        }
        self.shell_game_first_load = false;
        if !play_intro {
            return;
        }
        let text = self.ensure_game_text_store();
        let (notice, found) = text.write().unwrap_or_else(|e| e.into_inner())
            .fetch_with_exists_owned("GUI:EACopyright");
        if found && !notice.trim().is_empty() {
            self.host_startup_notice = Some((notice, Instant::now()));
        }
    }

    pub fn host_startup_notice(&self) -> Option<&str> {
        self.host_startup_notice.as_ref().map(|(text, _)| text.as_str())
    }

    pub fn host_startup_notice_active(&self) -> bool {
        self.host_startup_notice.as_ref().is_some_and(|(_, start)| {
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
        self.menu_host.configure_shell_map(settings);
    }

    pub fn init_owned_load_screen(
        &mut self,
        kind: crate::gui::load_screen::LoadScreenKind,
        context: &crate::gui::load_screen::LoadScreenInitContext,
        menu_audio: &mut dyn crate::gui::menu_audio::MenuAudioEffects,
    ) -> Result<bool, String> {
        if !menu_audio.is_bound() {
            return Err("load screen requires bound receiving menu audio".into());
        }
        let (mut operation, mut pump) = self.split_load_screen_services(menu_audio);
        operation.init(kind, context, &mut pump)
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
            &self.terrain_visual_gpu,
        ));
        Self::register_w3d_ghost_snapshot_bridges();

        // Set expected frame rate
        self.set_frame_rate(Duration::from_millis(33))?; // ~30 FPS

        // Initialize subsystems in dependency order
        // C++ GameClient.cpp:395-398: initialize LanguageFilter during GameClient::init.
        let _ = self.ensure_language_filter();
        self.init_core_subsystems()?;
        self.init_asset_systems()?;
        self.init_input_subsystems()?;
        self.init_display_subsystems()?;
        self.init_audio_subsystems()?;
        self.init_game_subsystems()?;
        self.post_process_display_strings()?;
        self.init_message_translators()?;
        self.init_network_bridge();
        self.init_recorder_bridge();
        // Each receiving GameClient owns its own campaign runtime. Definitions
        // are initialized here; construction itself remains inert.
        self.campaign_manager.init();

        self.initialized = true;

        log::info!("GameClient initialized successfully");
        Ok(())
    }

    pub fn mark_initialized(&mut self) {
        // Native Main owns its client directly. Snapshot, frame, bone and FX
        // operations receive that owner and never publish its address.
        self.campaign_manager.init();
        self.initialized = true;
    }

    /// Mark native initialization using the receiving application's Campaign.ini.
    pub fn mark_initialized_with_campaign_definitions(
        &mut self,
        campaigns: &game_engine::common::ini::ini_campaign::CampaignStore,
    ) {
        self.campaign_manager.install_definitions(campaigns);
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
        if self.initialized && self.input_authority == ClientInputAuthority::StandaloneCore {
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
        if self.input_authority == ClientInputAuthority::StandaloneCore {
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
            .preflight_native_retirement_with_device(self.native_audio_device.as_ref())?;
        self.retire_native_drawable_particles(None)?;
        self.drawables
            .finish_native_retirement_with_device(self.native_audio_device.as_ref())?;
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
        self.shadow_map.clear();
        self.rendered_object_count = 0;
        self.render_bridge.reset_world_after_drawable_retirement();
        self.drawable_manager.clear_drawables();
        if let Some(display) = self.subsystem_manager.display.as_ref() {
            display
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clear_owned_draw_state();
        }
        // Particle/native retirement has succeeded; clear both playback and
        // transport now, before another world can be installed or rendered.
        self.clear_world_animation_runtime_after_retirement()?;
        Ok(())
    }

    /// Retire the native Drawable roster before the application audio owner is
    /// shut down. Each ambient stop enters the bound AudioManager's request
    /// queue in the same module-destruction order as ordinary removal.
    pub fn retire_native_drawables_for_application_shutdown(&mut self) -> GameClientResult<()> {
        self.drawables
            .finish_native_retirement_with_device(self.native_audio_device.as_ref())?;
        self.drawables.drawable_map.clear();
        self.drawables.native_drawable_order.clear();
        self.drawables.drawable_object_map.clear();
        self.drawables.owned_laser_order.clear();
        Ok(())
    }

    pub fn retire_native_direct_audio(&mut self) {
        if let Some(audio) = self.subsystem_manager.audio.as_ref() {
            audio
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .retire_direct_audio();
        }
    }

    fn clear_world_animation_runtime_after_retirement(&mut self) -> GameClientResult<()> {
        let ui = self.subsystem_manager.in_game_ui.as_mut();
        self.owned_world_animations.clear_runtime();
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
        self.pending_drawable_post_process_order = None;
        self.command_hints.clear();
        Ok(())
    }
    /// Only after retirement succeeded. No callbacks or failure after moving
    /// the candidate, so its IDs/order and continuation are installed unchanged.
    pub fn install_prepared_native_drawable_world(&mut self, world: NativeDrawableWorld) {
        self.pending_drawable_post_process_order = None;
        self.drawables = world;
    }

    /// Resets the game client for a new game
    pub fn reset(&mut self) -> GameClientResult<()> {
        // A client-only reset cannot infer the world that owns a popup pause.
        if self.with_window_event_effects(None, |effects| {
            crate::gui::callbacks::in_game_popup_message::receiving_popup_message(effects)
                .is_some_and(|data| data.pause)
        }) {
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
        self.window_manager_owner.clear_replay_steps();
        self.window_videos.reset();
        self.reset_with_window_owner(retire_popup)
    }

    fn reset_with_window_owner(
        &mut self,
        retire_popup: impl FnOnce(&mut Self),
    ) -> GameClientResult<()> {
        self.pending_drawable_post_process_order = None;
        self.command_hints.clear();
        self.receiving_draw_icon_ui = true;
        self.drawable_icon_camera = None;
        if let Some(renderer) = self.ui_renderer.as_mut() {
            renderer.clear_client_presentation();
        }
        self.startup_sizzle_pending = false;

        // C++ parity: show a blank transition window while subsystems reset.
        let reset_background = if self.host_presents_startup() {
            None
        } else {
            self.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| {
                    manager
                        .create_layout_with_windows("Menus/BlankWindow.wnd", effects)
                        .ok()
                        .map(|(layout, _)| {
                            layout.borrow_mut().hide(manager, false);
                            layout.borrow_mut().bring_forward(manager);
                            if let Some(window) = layout.borrow().get_first_window() {
                                window.borrow_mut().clear_status(WindowStatus::IMAGE);
                            }
                            layout
                        })
                })
            })
        };

        // GameClient.cpp:435 resets InGameUI before destroying Drawables.
        // Its popup clear destroys the WND before resuming the paired world
        // (InGameUI.cpp:5187). Keep both operations in this same reset phase.
        self.subsystem_manager.reset_in_game_ui()?;
        self.with_window_event_effects(None, |effects| {
            crate::gui::callbacks::quit_menu::reset_quit_menu(effects);
            crate::gui::callbacks::popup_save_load::reset_save_load_menu(effects);
            crate::gui::callbacks::difficulty_select::reset_difficulty_select(effects);
        });
        retire_popup(self);

        self.try_invalidate_presentation_drawable_world()?;

        if let Some(loaded) = self.loaded_map.take() {
            if let Some(ref asset_manager) = self.subsystem_manager.asset_manager {
                asset_manager.release_asset(loaded.handle);
            }
        }

        // Reset subsystems
        if self.subsystem_manager.display.is_none() {
            self.script_display.stop_native_movie();
        }
        self.subsystem_manager
            .reset_all(self.script_display.fx_mut(), &self.session_lighting)?;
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
        self.window_manager_owner
            .with_manager(|manager| self.ime.reset(manager));

        // C++ GameClient.cpp:438-451 clears Drawables, then resets the
        // Display/Terrain/RayEffects for the next match. Drop the Rust
        // transient tracer/ray/light streams at the same boundary.
        crate::effects::clear_live_effects_after_drawables(self.fx_mut());

        if let Some(layout) = reset_background {
            self.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| manager.destroy_layout(&layout, effects))
            });
        }

        // C++ GameClient.cpp:451-452 TheSnowManager->reset() restores
        // m_isVisible=TRUE so SHOW_WEATHER=No does not stick across maps.
        self.snow.reset();

        // Clear TOC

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
        if let (Some(language), Some(draw_group_info)) = (
            get_global_language_read(),
            game_engine::common::ini::ini_draw_group_info::get_draw_group_info(),
        ) {
            let font = &language.draw_group_info_font;
            if !font.name.is_empty() {
                let mut draw_group_info = draw_group_info.write();
                draw_group_info.font.name = font.name.clone();
                draw_group_info.font.size = font.size;
                draw_group_info.font.is_bold = font.bold;
            }
        }

        if let Some(draw_group_info) =
            game_engine::common::ini::ini_draw_group_info::get_draw_group_info()
        {
            let draw_group_info = draw_group_info.read();
            self.ensure_draw_group_info()
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .apply_common(&draw_group_info);
        }

        Ok(())
    }

    pub fn init_asset_systems(&mut self) -> GameClientResult<()> {
        log::debug!("Initializing asset management systems");
        let mut asset_config = AssetConfig::default();

        let configured_root = std::env::var_os("GENERALS_ASSETS_DIR")
            .or_else(|| std::env::var_os("GENERALS_RETAIL_DIR"))
            .map(PathBuf::from);
        let root = configured_root.clone()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let data_path = root.join("Data");
        asset_config.base_path = if configured_root.is_none() && data_path.is_dir() {
            data_path.clone()
        } else {
            root.clone()
        };

        for directory in [&root, &data_path] {
            let Ok(entries) = std::fs::read_dir(directory) else {
                continue;
            };
            let mut archives = entries.flatten().map(|entry| entry.path()).filter(|path| {
                path.is_file() && path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("big"))
            }).collect::<Vec<_>>();
            archives.sort_by_cached_key(|path| path.to_string_lossy().to_ascii_lowercase());
            asset_config.archive_paths.extend(archives);
        }

        asset_config.cache_size_mb = 512;
        asset_config.enable_hot_reload = cfg!(debug_assertions);
        asset_config.enable_validation = cfg!(debug_assertions);

        if self.subsystem_manager.asset_manager.is_none() {
            let asset_manager = AssetManager::new(asset_config).map_err(|e| {
                GameClientError::SubsystemError(format!("Asset manager initialization failed: {e}"))
            })?;
            asset_manager.load_archives().map_err(|e| {
                GameClientError::SubsystemError(format!("Asset archive initialization failed: {e}"))
            })?;

            let asset_manager = Arc::new(asset_manager);
            asset_manager.register_hot_reload_callbacks();
            asset_manager.register_streaming_callbacks();
            self.subsystem_manager.asset_manager = Some(asset_manager);
        }

        log::info!("Asset management systems initialized");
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
            let mut text = self.game_text_store().write().unwrap_or_else(|e| e.into_inner());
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
        self.init_display_subsystems_with_startup_content(None, &video_catalog, None)
    }

    /// Bind a host-owned texture resolver to this client's actual Display
    /// drawable pipeline. A client without a Display simply has no legacy
    /// drawable lane to configure.
    pub fn set_drawable_texture_provider(
        &mut self,
        provider: Option<crate::drawable::drawable_draw_pipeline::DrawableTextureProvider>,
    ) {
        if let Some(display) = self.subsystem_manager.display.as_ref() {
            display
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .set_drawable_texture_provider(provider);
        }
    }

    fn video_search_paths(&self) -> crate::video_player::VideoSearchPaths {
        let game_root = self.movie_install_root.clone()
            .or_else(|| self.subsystem_manager.asset_manager.as_ref()
                .map(|assets| assets.base_path().to_path_buf()))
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
        replay_menu: Option<crate::gui::shell::replay_menu::ReplayMenuInputs>,
        video_catalog: &crate::video_player::VideoIniCatalogSources,
        movie_install_root: Option<PathBuf>,
    ) -> GameClientResult<()> {
        log::info!("init_display_subsystems: starting");
        // C++ initializes TheVideoPlayer before Shell can request menu movies.
        // Game subsystem registration reuses these paths after display startup.
        self.movie_install_root = movie_install_root;
        let video_player_slot = self.ensure_video_player_slot();
        let video_search_paths = self.video_search_paths();
        crate::video_player::init_video_player_slot(
            &video_player_slot,
            &video_search_paths,
            video_catalog,
        );
        if let Some(device) = self.native_audio_device.as_ref() {
            crate::video_player::bind_video_slot_movie_audio_device(&video_player_slot, device);
        }
        self.script_display
            .bind_video_player_slot(video_player_slot.clone());
        self.window_videos.bind_video_player_slot(video_player_slot);
        // Definitions have been loaded; construction itself publishes nothing.
        if !self.menu_host.shell_map_is_configured() {
            if let Some(global) = get_global_data() {
                let definitions = global.read();
                self.menu_host.configure_shell_map(
                    crate::gui::campaign_launch_host_bridge::ShellMapSettings {
                        initial_file: definitions.initial_file.clone(),
                        enabled: definitions.shell_map_on,
                        map: definitions.shell_map_name.clone(),
                    },
                );
            }
        }

        self.init_localized_ui_resources()?;

        // C++ parity: TheDisplay is created here, but we only need PlatformContext
        // if we're NOT already running inside a winit event loop.  When the engine
        // is created inside the Main event loop (the normal path on macOS), creating
        // a second EventLoop via PlatformContext::new() deadlocks.  In that case the
        // GraphicsDisplay is provided later via set_external_graphics_display().
        if self.subsystem_manager.display.is_none()
            && self.subsystem_manager.platform_context.is_some()
        {
            // We have a PlatformContext (standalone/test mode) — create GraphicsDisplay normally.
            let graphics_context =
                if let Some(context) = self.subsystem_manager.platform_context.as_ref() {
                    let size = context.window.inner_size();
                    log::info!(
                        "Platform context initialised (window {}x{})",
                        size.width,
                        size.height
                    );
                    context.graphics.clone()
                } else {
                    return Err(GameClientError::InitializationFailed(
                        "Platform context missing during display initialisation".to_string(),
                    ));
                };

            let mut display = GraphicsDisplay::new(graphics_context);
            display.bind_video_player_slot(self.ensure_video_player_slot());
            display.init()?;
            if let Some(data) = get_global_data() {
                self.script_display
                    .fx_mut()
                    .set_gamma_state(data.read().display_gamma, 0.0, 1.0);
            }
            let display = Arc::new(Mutex::new(display));

            self.subsystem_manager.display = Some(display);
        } else if let Some(display) = self.subsystem_manager.display.as_ref() {
        }
        if let (Some(display), Some(asset_manager)) = (
            self.subsystem_manager.display.as_ref(),
            self.subsystem_manager.asset_manager.as_ref(),
        ) {
            let pipeline = display
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .drawable_pipeline_handle();
            if let Some(pipeline) = pipeline {
                asset_manager.bind_drawable_pipeline(Arc::clone(&pipeline));
                self.render_bridge.bind_drawable_pipeline(pipeline);
            }
        }
        // If neither PlatformContext nor display exists, we skip GraphicsDisplay
        // creation — the engine's own wgpu pipeline handles rendering.  All logical
        // UI subsystems below still initialise normally.

        if self.subsystem_manager.font_library.is_none() {
            log::info!("init_display_subsystems: initializing FontLibrary");
            let mut font_library = FontLibrarySubsystem::new();
            font_library.init()?;
            self.subsystem_manager.font_library = Some(Arc::new(Mutex::new(font_library)));
        }

        if self.subsystem_manager.header_templates.is_none() {
            log::info!("init_display_subsystems: initializing HeaderTemplates");
            let mut header_templates = HeaderTemplateManagerSubsystem::new();
            header_templates.init()?;
            self.subsystem_manager.header_templates = Some(Arc::new(Mutex::new(header_templates)));
        }

        if !self.subsystem_manager.window_manager_initialized {
            log::info!("init_display_subsystems: initializing WindowManager");
            self.window_manager_owner
                .with_manager(|manager| manager.init());
            self.subsystem_manager.window_manager_initialized = true;
        }

        if let Some(inputs) = replay_menu {
            self.window_manager_owner
                .with_manager(|manager| manager.configure_replay_menu_owned(inputs));
        }

        {
            log::info!("init_display_subsystems: initializing IME manager");
            if self.host_presents_startup() {
                // The WND candidate list is also created on demand if an
                // original text control is opened later.
                self.window_manager_owner.with_manager(|manager| self.ime.reset(manager));
            } else {
                self.with_window_event_effects(None, |effects| {
                    effects.with_manager(|manager, effects| {
                        crate::gui::ime_manager::initialize_receiving_ime(manager, effects)
                    })
                });
            }
        }

        {
            log::info!("init_display_subsystems: initializing Shell");
            let mut shell = self.window_manager_owner.shell_handle();
            shell.init().map_err(|err| {
                GameClientError::SubsystemError(format!("Shell init failed: {err}"))
            })?;
        }

        log::info!("init_display_subsystems: continuing after Shell init");

        if let Some(context) = self.subsystem_manager.platform_context.as_ref() {
            let config = context.graphics.config();
            let renderer = UIRenderer::new(
                context.graphics.device_arc(),
                context.graphics.queue_arc(),
                config.format,
            )
            .map_err(|err| {
                GameClientError::SubsystemError(format!("UI renderer initialization failed: {err}"))
            })?;
            self.set_ui_renderer(renderer);
        }

        if self.subsystem_manager.display_strings.is_none() {
            let mut display_strings = DisplayStringManagerSubsystem::new();
            display_strings.init()?;
            self.subsystem_manager.display_strings = Some(Arc::new(Mutex::new(display_strings)));
        }

        let _ = gamelogic::helpers::register_scene_submission(Arc::new(
            crate::render_bridge::LiveClientSceneSubmission,
        ));

        log::debug!("init_display_subsystems done");
        Ok(())
    }

    /// Clone the handle to this client's sole native WND tree.
    pub fn window_manager_owner(&self) -> WindowManagerOwner {
        self.window_manager_owner.clone()
    }

    /// Borrow this client's native WND identity without cloning its owner handle.
    pub fn window_manager_owner_ref(&self) -> &WindowManagerOwner {
        &self.window_manager_owner
    }

    pub(crate) fn drawable_manager(&self) -> &crate::drawable::DrawableManager {
        &self.drawable_manager
    }

    pub(crate) fn drawable_manager_mut(&mut self) -> &mut crate::drawable::DrawableManager {
        &mut self.drawable_manager
    }

    /// The UI owns the live value (meta-event player switches write it through
    /// `ReceivingUi`); the field covers a client with no UI installed yet.
    pub(crate) fn local_player_id(&self) -> i32 {
        self.subsystem_manager
            .in_game_ui
            .as_ref()
            .map_or(self.local_player_id, |ui| ui.local_player_id())
    }


    /// This presentation instance's client random stream.
    pub fn client_random_mut(&mut self) -> &mut game_engine::common::random_value::RandomState {
        &mut self.client_random
    }

    /// This presentation instance's audio random stream.
    pub fn audio_random_mut(&mut self) -> &mut game_engine::common::random_value::RandomState {
        &mut self.audio_random
    }

    /// C++ `InitRandom(seed)` presentation half: reseed this instance's
    /// client and audio streams only.
    pub fn seed_presentation_random(&mut self, seed: u32) {
        self.audio_random.seed_random(seed);
        self.client_random.seed_random(seed);
    }

    /// Borrow this client's message pipeline for its synchronous producer/consumer operations.
    pub fn message_stream(&self) -> &crate::message_stream::message_stream::MessageStream {
        &self.message_stream
    }

    /// Borrow this client's message pipeline for an explicit producer operation.
    pub fn message_stream_mut(
        &mut self,
    ) -> &mut crate::message_stream::message_stream::MessageStream {
        &mut self.message_stream
    }
    /// Authored CommandMap belonging to this receiving client.
    pub fn meta_map(&self) -> &crate::message_stream::meta_event::MetaMap {
        &self.menu_manager.command_map
    }

    pub fn meta_map_mut(&mut self) -> &mut crate::message_stream::meta_event::MetaMap {
        &mut self.menu_manager.command_map
    }


    pub fn init_audio_subsystems(&mut self) -> GameClientResult<()> {
        if self.subsystem_manager.audio.is_none() {
            let mut audio = AudioSubsystem::new()
                .map_err(|e| GameClientError::SubsystemError(format!("Audio init failed: {e}")))?;
            if let Some(device) = self.native_audio_device.as_ref() {
                audio.bind_common_audio_instance(
                    std::sync::Arc::clone(device),
                    self.native_audio_instance.clone(),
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
            self.window_manager_owner_ref()
                .register_button_audio_hook(Box::new(move |event| {
                    if let Ok(mut guard) = button_audio.lock() {
                        let _ = guard.play_event(event, None);
                    }
                }));
            self.subsystem_manager.audio = Some(audio_arc);
        }

        if let Some(asset_manager) = self.subsystem_manager.asset_manager.as_ref() {
            crate::assets::register_audio_playback_bridge(Arc::clone(asset_manager));
        }

        Ok(())
    }

    pub fn init_game_subsystems(&mut self) -> GameClientResult<()> {
        crate::snow::register_weather_definition_parser();
        if self.input_authority == ClientInputAuthority::StandaloneCore {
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

        if let Some(asset_manager) = self.subsystem_manager.asset_manager.as_ref() {
            let resolver = Arc::new(AnimationDurationResolver::new(Arc::clone(asset_manager)));
            let _ = register_animation_metadata_hook(Arc::new(move |animation_name| {
                resolver.get_metadata(animation_name)
            }));
        }

        init_fx_list_store()
            .map_err(|e| GameClientError::SubsystemError(format!("FXList init failed: {e}")))?;
        if self.input_authority == ClientInputAuthority::StandaloneCore {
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
        if let Some(value) = prefs.get_string("IdealStaticGameLOD") {
            game_engine::common::game_lod::set_ideal_static_lod_from_string(value);
        }
        // C++ W3DDisplay::init: if getStaticLODLevel()==UNKNOWN, find+set.
        game_engine::common::game_lod::ensure_static_lod_applied();

        self.init_receiving_in_game_ui()?;

        // C++ GameClient.cpp:351-353 creates and initializes
        // `TheChallengeGenerals` immediately after TheInGameUI.  The Rust UI
        // object is now only a projection of Common's authoritative authored
        // persona table, which also serves headless Skirmish validation.
        self.menu_manager.init_challenge_generals();


        // Observer-locality and tactical-view audio hooks are installed by
        // bind_visual_world into the exact admitted world; installing them
        // here would select whatever world happened to be active during
        // client initialization.
        if self.input_authority == ClientInputAuthority::StandaloneCore {
            // The hooks belong to this client's own world; an unbound
            // client has no world to install them in (fails closed).
            if let Some(handle) = self.visual_world.as_ref() {
                crate::helpers::register_legacy_core_control_bar_ui_ingress(
                    handle.world_services(),
                );
            }
        }
        self.install_core_nonwindow_script_services();

        self.snow_base_definition =
            game_engine::common::ini::ini_weather::get_base_weather_setting()
                .as_ref()
                .map(crate::snow::WeatherSetting::from_common)
                .unwrap_or_default();
        self.snow_definition = self.snow_base_definition.clone();
        self.snow.init_with_definition(&self.snow_definition);

        if self.subsystem_manager.video_player.is_none() {
            let slot = self.ensure_video_player_slot();
            let mut video_player =
                VideoPlayerSubsystem::new(slot.clone(), self.video_search_paths());
            video_player.init()?;
            if let Some(device) = self.native_audio_device.as_ref() {
                crate::video_player::bind_video_slot_movie_audio_device(&slot, device);
            }
            self.subsystem_manager.video_player = Some(Arc::new(Mutex::new(video_player)));
        }

        Ok(())
    }

    pub fn post_process_display_strings(&mut self) -> GameClientResult<()> {
        let draw_group_info = self.ensure_draw_group_info();
        let draw_group_info = draw_group_info.read().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(display_strings) = self.subsystem_manager.display_strings.as_ref() {
            let mut display_strings = display_strings.lock().map_err(|_| {
                GameClientError::SubsystemError(
                    "Display string manager lock poisoned during post-process load".to_string(),
                )
            })?;
            self.window_manager_owner.with_display_string_manager_mut(|manager| {
                display_strings.post_process_load(&draw_group_info, manager)
            })?;
        }
        Ok(())
    }

    /// Prime group strings on this client's receiving display-string manager.
    pub fn prime_group_display_strings(&mut self) {
        let info = self.ensure_draw_group_info();
        let info = info.read().unwrap_or_else(|poisoned| poisoned.into_inner());
        self.window_manager_owner.with_display_string_manager_mut(|manager| {
            let _ = manager.get_group_numeral_string(0, &info);
            let _ = manager.get_formation_letter_string(&info);
        });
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

    pub fn init_message_translators(&mut self) -> GameClientResult<()> {
        self.message_stream.clear_messages();
        self.menu_host.clear_pending();
        let stream = &mut self.message_stream;

        self.num_translators = 0;

        let mut register_translator = |translator, priority| {
            let id = stream.attach_translator(translator, priority);
            if self.num_translators < self.translators.len() {
                self.translators[self.num_translators] = id;
                self.num_translators += 1;
            }
        };

        register_translator(TranslatorFactory::create_window_translator(), 10);
        register_translator(TranslatorFactory::create_meta_event_translator(), 20);
        register_translator(TranslatorFactory::create_hot_key_translator(), 25);
        register_translator(TranslatorFactory::create_place_event_translator(), 30);
        register_translator(TranslatorFactory::create_gui_command_translator(), 40);
        register_translator(TranslatorFactory::create_selection_translator(), 50);
        // Main's physical/raw input and per-frame camera step already own
        // the native view. Only standalone Core installs its LookAt state.
        if self.input_authority.runs_core_look_at() {
            register_translator(TranslatorFactory::create_look_at_translator(), 60);
        }

        let command_translator = TranslatorFactory::create_command_translator();
        self.command_translator = Some(command_translator.clone());
        register_translator(
            Arc::new(RwLock::new(CommandTranslatorMessageAdapter::new(
                command_translator,
            ))),
            70,
        );

        register_translator(TranslatorFactory::create_hint_spy(), 100);

        let dispatcher_translator = Arc::new(RwLock::new(DispatcherTranslator::new(Arc::clone(
            &self.message_dispatcher,
        ))));
        let dispatcher_id = stream.attach_translator(dispatcher_translator, 999_999_999);
        if self.num_translators < self.translators.len() {
            self.translators[self.num_translators] = dispatcher_id;
            self.num_translators += 1;
        }

        Ok(())
    }

    fn init_network_bridge(&mut self) {
        if self.network_bridge.is_some() {
            return;
        }

        match NetworkBridgeHandle::install(&mut self.load_screen_runtime) {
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
            .message_stream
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
        self.session_time_of_day = lighting.time_of_day as i32;
        self.session_weather_is_snowy = weather_is_snowy;
        self.session_force_models_to_follow_time_of_day =
            lighting.force_models_to_follow_time_of_day;
        self.session_force_models_to_follow_weather = lighting.force_models_to_follow_weather;
        self.session_lighting.clone_from(lighting);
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

    pub fn window_owner_campaign_menu_and_host_mut(
        &mut self,
    ) -> (
        &WindowManagerOwner,
        &mut crate::gui::campaign_manager::CampaignManager,
        &mut crate::gui::shell::main_menu::MainMenu,
        &mut crate::gui::campaign_launch_host_bridge::MenuHostMailbox,
        &mut crate::core::script_action_handler::ScriptDisplayReceiver,
        &mut crate::gui::window_video_manager::ClientWindowVideos,
        &mut crate::gui::ime_manager::ImeManager,
        crate::gui::callbacks::menu_callbacks::MenuCallbackRecipients<'_>,
        Option<&mut crate::core::subsystems::InGameUISubsystem>,
        Option<&mut crate::input::Mouse>,
    ) {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        (
            &self.window_manager_owner,
            &mut self.campaign_manager,
            &mut self.main_menu,
            &mut self.menu_host,
            &mut self.script_display,
            &mut self.window_videos,
            &mut self.ime,
            self.menu_manager.receiving_menus(self.input_authority),
            self.subsystem_manager.in_game_ui.as_mut(),
            self.subsystem_manager.input_mouse.as_mut(),
        )
    }
    pub fn main_menu(&self) -> &crate::gui::shell::main_menu::MainMenu {
        &self.main_menu
    }
    pub fn campaign_menu_and_host_mut(
        &mut self,
    ) -> (
        &mut crate::gui::campaign_manager::CampaignManager,
        &mut crate::gui::shell::main_menu::MainMenu,
        &mut crate::gui::campaign_launch_host_bridge::MenuHostMailbox,
    ) {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        (
            &mut self.campaign_manager,
            &mut self.main_menu,
            &mut self.menu_host,
        )
    }
    pub fn bind_options_preferences_path(&mut self, path: &std::path::Path) -> Result<(), &'static str> {
        if !path.is_absolute() {
            return Err("Options path must be absolute");
        }
        let filename = path.to_str().ok_or("Options path is not UTF-8")?;
        self.menu_manager.options_menu_mut().preferences_path = Some(filename.to_owned());
        Ok(())
    }

    pub fn take_host_options_requests(
        &mut self,
    ) -> Vec<crate::gui::options_host_bridge::HostOptionsRequest> {
        self.menu_host.options.take_requests()
    }
    pub fn take_menu_host_requests(
        &mut self,
    ) -> Vec<crate::gui::campaign_launch_host_bridge::QueuedMenuHostRequest> {
        self.menu_host.take_requests()
    }
    pub fn has_menu_host_requests(&self) -> bool {
        self.menu_host.has_requests()
    }
    pub fn clear_pending_client_messages(&mut self) {
        if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
            crate::gui::control_bar::clear_host_control_bar_requests(ui);
            crate::gui::control_bar::clear_host_production_pause_requests(ui);
        }
        self.message_stream.clear_messages();
        self.menu_host.clear_pending();
        self.window_manager_owner
            .discard_pending_event_operations_for_world_boundary();
    }
    pub fn finish_source_menu_campaign_start(&mut self) {
        self.main_menu.complete_source_campaign_start();
    }
    pub fn finish_source_menu_campaign_shutdown(&mut self) {
        self.main_menu.complete_source_campaign_shutdown();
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
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        &mut self.script_display
    }

    pub fn take_pending_display_mode(
        &mut self,
    ) -> Option<crate::display::display_fx::PendingDeviceMode> {
        self.script_display.take_pending_device_mode()
    }

    pub fn ime(&self) -> &crate::gui::ime_manager::ImeManager {
        &self.ime
    }
    pub fn ime_mut(&mut self) -> &mut crate::gui::ime_manager::ImeManager {
        &mut self.ime
    }

    pub fn clear_owned_popup_message(&mut self) -> Option<(bool, bool)> {
        self.with_window_event_effects(None, |effects| {
            crate::gui::callbacks::in_game_popup_message::clear_receiving_popup_message(effects)
                .map(|data| (data.pause, data.pause_music))
        })
    }
    pub fn with_window_event_effects<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        operation: impl FnOnce(&mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> R {
        self.with_window_and_control_bar_effects(menu_world, |effects, _videos| operation(effects))
    }

    /// Split the bar's movie domain beside the same client's callback recipients.
    pub fn with_window_and_control_bar_effects<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        operation: impl FnOnce(
            &mut crate::gui::game_window::WindowEventEffects<'_>,
            &mut crate::gui::window_video_manager::WindowVideoManager,
        ) -> R,
    ) -> R {
        self.with_window_and_control_bar_effects_and_audio(menu_world, None, operation)
    }
    pub fn with_window_event_effects_and_menu_audio<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        audio: &mut dyn crate::gui::menu_audio::MenuAudioEffects,
        operation: impl FnOnce(&mut crate::gui::game_window::WindowEventEffects<'_>) -> R,
    ) -> R {
        self.with_window_and_control_bar_effects_and_audio(menu_world, Some(audio), |effects, _| {
            operation(effects)
        })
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
        if !self.host_presents_startup() {
            self.ensure_replay_transport();
        }
        Ok(())
    }

    fn ensure_replay_transport(&mut self) {
        self.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                crate::gui::callbacks::replay_controls::create_replay_control(manager, effects)
            })
        });
    }

    fn ensure_receiving_in_game_ui(&mut self) {
        if self.subsystem_manager.in_game_ui.is_none() {
            self.set_in_game_ui_subsystem(InGameUISubsystem::default());
        }
    }

    pub(super) fn with_window_and_control_bar_effects_and_audio<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        mut audio: Option<&mut dyn crate::gui::menu_audio::MenuAudioEffects>,
        operation: impl FnOnce(
            &mut crate::gui::game_window::WindowEventEffects<'_>,
            &mut crate::gui::window_video_manager::WindowVideoManager,
        ) -> R,
    ) -> R {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        // WND callbacks can run before full subsystem initialization.
        self.ensure_receiving_in_game_ui();
        let owner = &self.window_manager_owner;
        let mut messages = Vec::new();
        let mut effects = crate::gui::game_window::WindowEventEffects {
            cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
            control_bar_observation: None,
            menu_audio: audio
                .as_mut()
                .map(|audio| &mut **audio as &mut dyn crate::gui::menu_audio::MenuAudioEffects),
            input_provenance:
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            standalone_view: None,
            client_frame: Some(self.frame),
            // Chat/UI message paths need a frame even without MenuWorldFacts.
            logic_frame: Some(menu_world.as_ref().map(|facts| facts.logic_frame).unwrap_or(0)),
            ui: self.subsystem_manager.in_game_ui.as_mut(),
            payloads: Default::default(),
            pending_window_callbacks: Default::default(),
            diplomacy_world: None,
            menus: Some(self.menu_manager.receiving_menus(self.input_authority)),
            manager: None,
            ime: Some(&mut self.ime),
            window_manager_owner: Some(owner),
            selected_window: None,
            lent_windows: Vec::new(),
            emitted_messages: &mut messages,
            pending_control_bar_clicks: None,
            campaign_manager: Some(&mut self.campaign_manager),
            main_menu: Some(&mut self.main_menu),
            menu_world,
            menu_host: Some(&mut self.menu_host),
            script_display: Some(&mut self.script_display),
            window_videos: Some(&mut self.window_videos.challenge),
            pending_main_menu_actions: Vec::new(),
        };
        let result = operation(&mut effects, &mut self.window_videos.control_bar);
        owner.complete_event_callbacks(&mut effects);
        drop(effects);
        for message in messages {
            self.message_stream.append_message_value(message);
        }
        result
    }

    pub fn with_receiving_shell<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        operation: impl FnOnce(
            &mut crate::gui::shell::base::Shell,
            &mut crate::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Option<R> {
        self.with_receiving_shell_audio(menu_world, None, operation)
    }
    pub fn with_receiving_shell_and_menu_audio<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        audio: &mut dyn crate::gui::menu_audio::MenuAudioEffects,
        operation: impl FnOnce(
            &mut crate::gui::shell::base::Shell,
            &mut crate::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Option<R> {
        self.with_receiving_shell_audio(menu_world, Some(audio), operation)
    }
    fn with_receiving_shell_audio<R>(
        &mut self,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
        mut audio: Option<&mut dyn crate::gui::menu_audio::MenuAudioEffects>,
        operation: impl FnOnce(
            &mut crate::gui::shell::base::Shell,
            &mut crate::gui::game_window::WindowEventEffects<'_>,
        ) -> R,
    ) -> Option<R> {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        let owner = &self.window_manager_owner;
        let mut messages = Vec::new();
        let mut effects = crate::gui::game_window::WindowEventEffects {
            cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
            control_bar_observation: None,
            menu_audio: audio
                .as_mut()
                .map(|audio| &mut **audio as &mut dyn crate::gui::menu_audio::MenuAudioEffects),
            input_provenance:
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            standalone_view: None,
            client_frame: Some(self.frame),
            logic_frame: menu_world.map(|facts| facts.logic_frame),
            ui: self.subsystem_manager.in_game_ui.as_mut(),
            payloads: Default::default(),
            pending_window_callbacks: Default::default(),
            diplomacy_world: None,
            menus: Some(self.menu_manager.receiving_menus(self.input_authority)),
            manager: None,
            ime: Some(&mut self.ime),
            window_manager_owner: Some(owner),
            selected_window: None,
            lent_windows: Vec::new(),
            emitted_messages: &mut messages,
            pending_control_bar_clicks: None,
            campaign_manager: Some(&mut self.campaign_manager),
            main_menu: Some(&mut self.main_menu),
            menu_world,
            menu_host: Some(&mut self.menu_host),
            script_display: Some(&mut self.script_display),
            window_videos: Some(&mut self.window_videos.challenge),
            pending_main_menu_actions: Vec::new(),
        };
        let result = owner.with_shell_effects_mut(&mut effects, operation);
        owner.complete_event_callbacks(&mut effects);
        drop(effects);
        for message in messages {
            self.message_stream.append_message_value(message);
        }
        result
    }

    /// Finish the synchronous WND event before admitting its messages to this client's stream.
    pub fn complete_window_event_messages(
        &mut self,
        mut messages: Vec<GameMessage>,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
    ) {
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        let owner = &self.window_manager_owner;
        let mut effects = crate::gui::game_window::WindowEventEffects {
            cursor_mouse: self.subsystem_manager.input_mouse.as_mut(),
            control_bar_observation: None,
            menu_audio: None,
            input_provenance:
                crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
            standalone_view: None,
            client_frame: Some(self.frame),
            logic_frame: menu_world.map(|facts| facts.logic_frame),
            ui: self.subsystem_manager.in_game_ui.as_mut(),
            payloads: Default::default(),
            pending_window_callbacks: Default::default(),
            diplomacy_world: None,
            menus: Some(self.menu_manager.receiving_menus(self.input_authority)),
            manager: None,
            ime: Some(&mut self.ime),
            window_manager_owner: Some(owner),
            selected_window: None,
            lent_windows: Vec::new(),
            emitted_messages: &mut messages,
            pending_control_bar_clicks: None,
            campaign_manager: Some(&mut self.campaign_manager),
            main_menu: Some(&mut self.main_menu),
            menu_world,
            menu_host: Some(&mut self.menu_host),
            script_display: Some(&mut self.script_display),
            window_videos: Some(&mut self.window_videos.challenge),
            pending_main_menu_actions: Vec::new(),
        };
        owner.complete_event_callbacks(&mut effects);
        drop(effects);
        for message in messages {
            self.message_stream.append_message_value(message);
        }
    }

    fn take_completed_client_messages(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        mut view: Option<&mut crate::display::view::View>,
    ) -> GameClientResult<Vec<GameMessage>> {
        let client_frame = self.frame;
        let mut standalone =
            |owner: &crate::gui::window_manager::WindowManagerOwner,
             campaign_manager: &mut crate::gui::campaign_manager::CampaignManager,
             main_menu: &mut crate::gui::shell::main_menu::MainMenu,
             menu_host: &mut crate::gui::campaign_launch_host_bridge::MenuHostMailbox,
             menus: &mut crate::gui::callbacks::menu_callbacks::MenuCallbackRecipients<'_>,
             display: &mut crate::core::script_action_handler::ScriptDisplayReceiver,
             videos: &mut crate::gui::window_video_manager::ClientWindowVideos,
             ime: &mut crate::gui::ime_manager::ImeManager,
             ui: &mut crate::core::subsystems::InGameUISubsystem,
             cursor_mouse: Option<&mut crate::input::Mouse>,
             request,
             _emitted_messages: &mut Vec<GameMessage>| {
                if let game_engine::common::message_stream::WindowInputDispatch::Camera(action) =
                    request
                {
                    return view.as_deref_mut().map(|view| {
                        game_engine::common::message_stream::WindowInputDispatchResult::Camera(
                            crate::gui::callbacks::control_bar_callbacks::apply_camera_input(
                                view, action,
                            ),
                        )
                    });
                }
                let mut pending_clicks = Vec::new();
                let mut effects = crate::gui::game_window::WindowEventEffects {
                    cursor_mouse,
                    control_bar_observation: None,
                    menu_audio: None,
                    input_provenance:
                        crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
                    standalone_view: view.as_deref_mut(),
                    client_frame: Some(client_frame),
                    logic_frame: Some(logic_frame),
                    ui: Some(ui),
                    payloads: Default::default(),
                    pending_window_callbacks: Default::default(),
                    diplomacy_world: None,
                    menus: Some(menus.reborrow()),
                    manager: None,
                    ime: Some(ime),
                    window_manager_owner: Some(owner),
                    selected_window: None,
                    lent_windows: Vec::new(),
                    emitted_messages: _emitted_messages,
                    pending_control_bar_clicks: Some(&mut pending_clicks),
                    campaign_manager: Some(campaign_manager),
                    main_menu: Some(main_menu),
                    menu_world: None,
                    menu_host: Some(menu_host),
                    script_display: Some(display),
                    window_videos: Some(&mut videos.challenge),
                    pending_main_menu_actions: Vec::new(),
                };
                if let game_engine::common::message_stream::WindowInputDispatch::Ui(action) =
                    request
                {
                    let result = owner.with_manager(|manager| {
                        crate::message_stream::meta_event::execute_ui_input_action(
                            action,
                            manager,
                            &mut effects,
                            false,
                        )
                    });
                    owner.complete_event_callbacks(&mut effects);
                    return Some(
                        game_engine::common::message_stream::WindowInputDispatchResult::Ui(result),
                    );
                }
                if matches!(request, game_engine::common::message_stream::WindowInputDispatch::RankScience(_)) {
                    return None;
                }
                let result = owner.try_with_manager(|manager| match request {
                    game_engine::common::message_stream::WindowInputDispatch::RankScience(_) => unreachable!(),
                    game_engine::common::message_stream::WindowInputDispatch::Camera(_) | game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen{..} | game_engine::common::message_stream::WindowInputDispatch::Display(_) | game_engine::common::message_stream::WindowInputDispatch::Ui(_) => {
                        unreachable!("display dispatch is completed before the window manager loan")
                    }
                    game_engine::common::message_stream::WindowInputDispatch::Mouse {
                        message,
                        x,
                        y,
                        data,
                        delta,
                    } => manager.process_mouse_event_with_delta_and_message_sink(
                        crate::gui::game_window::WindowMessage::from(message),
                        x,
                        y,
                        data as crate::gui::WindowMsgData,
                        delta,
                        &mut effects,
                    ),
                    game_engine::common::message_stream::WindowInputDispatch::Key {
                        key,
                        state,
                    } => manager.process_key_event_with_message_sink(key, state, &mut effects),
                });
                owner.complete_event_callbacks(&mut effects);
                drop(effects);
                assert!(
                    pending_clicks.is_empty(),
                    "bound ControlBar commands require a receiving native input driver"
                );
                result.map(|code| {
                    if code == crate::gui::game_window::WindowInputReturnCode::Used {
                        game_engine::common::message_stream::WindowInputDispatchResult::Used
                    } else {
                        game_engine::common::message_stream::WindowInputDispatchResult::NotUsed
                    }
                })
            };
        self.take_message_stream_with_native_input(
            playback,
            logic_frame,
            game_mode,
            &mut standalone,
        )
    }

    pub fn take_message_stream_with_native_input(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        driver: &mut NativeWindowInputDriver<'_>,
    ) -> GameClientResult<Vec<GameMessage>> {
        // This adapter is the standalone Core path. Do not reuse a prior
        // Main-host selection snapshot if one was bound before a reset.
        match self.take_message_stream_until_menu_host(
            playback,
            logic_frame,
            game_mode,
            driver,
            None,
            None,
        )? {
            game_engine::common::message_stream::PropagationProgress::Complete(messages) => {
                Ok(messages)
            }
            game_engine::common::message_stream::PropagationProgress::HostBoundary(_) => {
                Err(GameClientError::SubsystemError(
                    "menu lifecycle requires receiving host continuation".into(),
                ))
            }
        }
    }

    pub fn take_message_stream_until_menu_host(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        driver: &mut NativeWindowInputDriver<'_>,
        cursor: Option<game_engine::common::message_stream::PropagationCursor>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
    ) -> GameClientResult<game_engine::common::message_stream::PropagationProgress> {
        self.take_message_stream_until_menu_host_with_receiving_eva(
            playback,
            logic_frame,
            game_mode,
            driver,
            cursor,
            pick_view,
            None,
            None,
        )
    }

    pub fn take_message_stream_until_menu_host_with_receiving_eva(
        &mut self,
        playback: bool,
        logic_frame: u32,
        game_mode: i32,
        driver: &mut NativeWindowInputDriver<'_>,
        cursor: Option<game_engine::common::message_stream::PropagationCursor>,
        pick_view: Option<&game_engine::common::message_stream::TranslatorPickObjectView>,
        eva: Option<&mut dyn game_engine::common::message_stream::ReceivingEvaFeedback>,
        world: Option<&gamelogic::system::engine_stores::WorldServices>,
    ) -> GameClientResult<game_engine::common::message_stream::PropagationProgress> {
        let bound_world = if self.input_authority == ClientInputAuthority::StandaloneCore {
            self.visual_world.as_ref().map(|handle| std::sync::Arc::clone(handle.world_services()))
        } else {
            None
        };
        let world = world.or(bound_world.as_deref());
        self.script_display
            .bind(self.subsystem_manager.display.as_ref());
        // C++ TheInGameUI is already present when the message stream runs.
        self.ensure_receiving_in_game_ui();
        use game_engine::common::message_stream::PropagationProgress;
        let yielded = std::cell::Cell::new(false);
        let frame = self.frame;
        let native_hosted = self.input_authority == ClientInputAuthority::NativeHosted;
        let time_of_day = self.session_time_of_day;
        let weather_is_snowy = self.session_weather_is_snowy;
        let force_models_to_follow_time_of_day = self.session_force_models_to_follow_time_of_day;
        let force_models_to_follow_weather = self.session_force_models_to_follow_weather;
        let owner = &self.window_manager_owner;
        let campaign = &mut self.campaign_manager;
        let menu = &mut self.main_menu;
        let host = &mut self.menu_host;
        let mut menus = self.menu_manager.receiving_menus(self.input_authority);
        let command_map = menus.command_map;
        let display = &mut self.script_display;
        let videos = &mut self.window_videos;
        let ime = &mut self.ime;
        let ui = self
            .subsystem_manager
            .in_game_ui
            .as_mut()
            .expect("receiving InGameUI");
        let mut mouse = self.subsystem_manager.input_mouse.as_mut();
        let mut dispatch = |request,
                            emitted: &mut Vec<GameMessage>,
                            client_ui: &mut dyn std::any::Any| {
            let ui = client_ui
                .downcast_mut::<crate::core::subsystems::InGameUISubsystem>()
                .expect("GameClient passes canonical UI to its translator driver");
            if let game_engine::common::message_stream::WindowInputDispatch::OpaqueWindowAtScreen{x,y} = request {
                return owner.try_with_manager_ref(|manager| game_engine::common::message_stream::WindowInputDispatchResult::OpaqueWindow(crate::gui::window_manager::opaque_window_at_screen(manager,x,y)));
            }

            if let game_engine::common::message_stream::WindowInputDispatch::Display(action) =
                request
            {
                return crate::message_stream::meta_event::execute_display_input_action(
                    action,
                    display,
                    owner,
                    Some(&mut videos.in_game),
                )
                .map(game_engine::common::message_stream::WindowInputDispatchResult::Display);
            }
            let result = driver(
                owner,
                campaign,
                menu,
                host,
                &mut menus,
                display,
                videos,
                ime,
                ui,
                mouse.as_deref_mut(),
                request,
                emitted,
            );
            yielded.set(host.has_requests() || matches!(result, Some(game_engine::common::message_stream::WindowInputDispatchResult::RankScienceAccepted)));
            result
        };
        let mut receiving_pick_view = pick_view.cloned();
        if let Some(view) = receiving_pick_view.as_mut() {
            view.native_drawables = self.drawables.borrow_native().translator_pick_drawables();
        }
        let mut progress = self
            .message_stream
            .propagate_messages_until_host_boundary_with_receiving_eva(
                &mut dispatch,
                cursor,
                &mut || yielded.get(),
                &mut || {
                    owner.shell_is_active().map(|shell_active| {
                        game_engine::common::message_stream::TranslatorClientObservation {
                            frame,
                            logic_frame,
                            game_mode,
                            shell_active,
                            native_hosted,
                            time_of_day,
                            weather_is_snowy,
                            force_models_to_follow_time_of_day,
                            force_models_to_follow_weather,
                        }
                    })
                },
                ui,
                Some(&mut self.drawable_manager as &mut dyn std::any::Any),
                receiving_pick_view.as_ref(),
                eva,
                world.map(|world| world as &dyn std::any::Any),
                native_hosted.then_some(command_map as &dyn std::any::Any),
            )
            .map_err(|error| {
                GameClientError::SubsystemError(format!("Message stream update failed: {error}"))
            })?;
        if playback {
            if let PropagationProgress::Complete(messages) = &mut progress {
                messages.retain(|message| {
                    !is_network_command_message(message.get_type())
                        || matches!(message.get_type(), GameMessageType::LogicCRC(_))
                });
            }
        }
        Ok(progress)
    }

    pub fn pump_message_stream(
        &mut self,
        logic_frame: u32,
        game_mode: i32,
        view: Option<&mut crate::display::view::View>,
    ) -> GameClientResult<()> {
        let playback =
            game_engine::common::recorder::with_recorder(|recorder| recorder.is_playback())
                .unwrap_or(false);
        let completed_messages =
            self.take_completed_client_messages(playback, logic_frame, game_mode, view)?;
        if completed_messages.is_empty() {
            return Ok(());
        }
        // Standalone Core retains its original command queue route.
        route_commands_to_gamelogic(self, completed_messages, self.frame).map_err(|err| {
            GameClientError::SubsystemError(format!("Failed to route commands: {err}"))
        })?;
        Ok(())
    }

    /// Native Main lends the receiving command owner for this operation only.
    /// Do not also publish this batch to Core's independent player queues.
    pub fn pump_message_stream_to_receiving_owner(
        &mut self,
        recorder: &game_engine::common::recorder::Recorder,
        receive: &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
        logic_frame: u32,
        game_mode: i32,
    ) -> GameClientResult<()> {
        let completed_messages = self.take_completed_client_messages(
            recorder.is_playback(),
            logic_frame,
            game_mode,
            None,
        )?;
        if completed_messages.is_empty() {
            return Ok(());
        }
        receive(completed_messages)
    }

    pub fn admit_replay_control_visibility(&mut self, hidden: bool) {
        if self.host_presents_startup() {
            if self.window_manager_owner.with_manager_ref(|manager| manager.native_layouts_only()) {
                return;
            }
            // The GPUI shell can explicitly select the original HUD.
            if !hidden {
                self.ensure_replay_transport();
            }
        }
        self.window_manager_owner.with_manager(|manager| {
            crate::gui::callbacks::replay_controls::apply_replay_control_visibility_owned(
                manager, hidden,
            )
        });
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
    fn hosted_startup_and_reset_do_not_construct_hidden_layouts() {
        let mut client = GameClient::new_with_input_authority(
            super::ClientInputAuthority::NativeHosted,
        ).unwrap();
        client.set_host_presents_startup(true);
        let owner = client.window_manager_owner();
        owner.with_manager(|manager| {
            manager.set_native_layouts_only(true);
            manager.bind_layout_source(|path| panic!("unexpected startup layout {path}"));
        });
        client.init_display_subsystems_with_startup_content(None, &Default::default(), None).unwrap();
        client.init_receiving_in_game_ui().unwrap();
        client.admit_replay_control_visibility(true);
        client.ensure_shell_visible(None).unwrap();
        client.activate_shell_after_startup().unwrap();
        let mut audio = crate::gui::menu_audio::SilentMenuAudio::new();
        client.with_load_screen_hooks(&mut audio, |hooks| {
            hooks.ensure_background_window().unwrap();
            hooks.begin_load_screen(generals_game_domain::primitives::GAME_SHELL, false).unwrap();
            hooks.end_load_screen();
        }).unwrap();
        client.with_receiving_shell(None, |shell, effects| {
            shell.set_shell_active(true);
            shell.apply_shell_map_presentation(true, effects);
            shell.apply_shell_map_presentation(false, effects);
        }).unwrap();
        client.reset().unwrap();
        assert_eq!(owner.with_manager_ref(|manager| manager.window_count()), 0);
        assert!(client.host_presents_startup());
        // Play, rewind and leave playback without touching ReplayControl.wnd.
        client.admit_replay_control_visibility(false);
        client.admit_replay_control_visibility(false);
        client.admit_replay_control_visibility(true);
        assert_eq!(owner.with_manager_ref(|manager| manager.window_count()), 0);

        // Explicitly choosing the legacy HUD must restore its replay control.
        owner.with_manager(|manager| {
            manager.set_native_layouts_only(false);
            manager.bind_layout_source(|path| {
                assert_eq!(path, "Window/ReplayControl.wnd");
                Ok(Some(concat!(
                    "FILE_VERSION = 2;\nWINDOW\nWINDOWTYPE = USER;\n",
                    "NAME = \"ReplayControl.wnd:ParentReplayControl\";\n",
                    "STATUS = ENABLED+HIDDEN+SEE_THRU;\nEND\n",
                ).into()))
            });
        });
        client.admit_replay_control_visibility(false);
        client.admit_replay_control_visibility(false);
        assert_eq!(owner.with_manager_ref(|manager| manager.window_count()), 1);
    }

    #[test]
    fn host_legal_notice_is_localized_and_quick_start_does_not_block() {
        let make_client = || {
            let mut client = GameClient::new_with_input_authority(
                super::ClientInputAuthority::NativeHosted,
            ).unwrap();
            client.set_host_presents_startup(true);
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
    fn replay_controls_load_after_early_window_events_and_follow_the_recorder() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new_with_input_authority(
            super::ClientInputAuthority::NativeHosted,
        ).unwrap();
        // The display's IME setup lends the UI before init_game_subsystems.
        client.with_window_event_effects(None, |_| {});
        assert!(client.in_game_ui_subsystem().is_some());
        client.window_manager_owner_ref().with_manager(|manager| {
            manager.bind_layout_source(|path| {
                assert_eq!(path, "Window/ReplayControl.wnd");
                Ok(Some(concat!(
                    "FILE_VERSION = 2;\nWINDOW\nWINDOWTYPE = USER;\n",
                    "NAME = \"ReplayControl.wnd:ParentReplayControl\";\n",
                    "STATUS = ENABLED+HIDDEN+SEE_THRU;\n",
                    "SYSTEMCALLBACK = \"ReplayControlSystem\";\n",
                    "INPUTCALLBACK = \"ReplayControlInput\";\n",
                    "CHILD\nWINDOW\nWINDOWTYPE = PUSHBUTTON;\n",
                    "NAME = \"ReplayControl.wnd:ButtonPause\";\n",
                    "STATUS = ENABLED+SEE_THRU;\nEND\nEND\n",
                ).into()))
            });
        });
        client.init_receiving_in_game_ui().unwrap();
        let root = client.window_manager_owner_ref().with_manager_ref(|manager| {
            manager.find_window_by_name("ReplayControl.wnd:ParentReplayControl").unwrap()
        });
        assert!(root.borrow().is_hidden());
        client.admit_replay_control_visibility(false);
        assert!(!root.borrow().is_hidden());
        // Retail ReplayControl.wnd marks every control SEE_THRU. As in
        // GameWindowManager.cpp:1273 it paints nothing, even during playback.
        client.window_manager_owner_ref().with_manager(|manager| {
            let button = manager.find_window_by_name("ReplayControl.wnd:ButtonPause").unwrap();
            assert!(!button.borrow().is_hidden());
            let draws = std::rc::Rc::new(std::cell::Cell::new(0));
            for window in [&root, &button] {
                let draws = draws.clone();
                window.borrow_mut().set_draw_callback(move |_, _, _| draws.set(draws.get() + 1));
            }
            manager.draw_all(&mut Default::default());
            assert_eq!(draws.get(), 0);
            // A mod may supply a visible child below a transparent parent.
            button.borrow_mut().clear_status(crate::gui::game_window::WindowStatus::SEE_THRU);
            manager.draw_all(&mut Default::default());
            assert_eq!(draws.get(), 1);
        });
        client.admit_replay_control_visibility(true);
        assert!(root.borrow().is_hidden());
    }

    #[test]
    fn shell_first_load_memory_is_owned_by_the_persistent_client() {
        crate::test_support::ensure_ambient_host();
        let mut receiving = GameClient::new().unwrap();
        let peer = GameClient::new().unwrap();

        assert!(receiving.shell_game_first_load);
        assert!(peer.shell_game_first_load);
        receiving.shell_game_first_load = false;
        assert!(!receiving.shell_game_first_load);
        assert!(peer.shell_game_first_load);
    }
}

impl GameClient {
    pub fn set_ui_renderer(&mut self, renderer: crate::gui::UIRenderer) {
        if let Some(images) = &mut self.receiving_ui_images {
            images.clear_gpu_textures();
        }
        self.ui_renderer = Some(renderer);
    }
    pub fn ui_renderer(&self) -> Option<&crate::gui::UIRenderer> {
        self.ui_renderer.as_ref()
    }
    pub fn ui_renderer_mut(&mut self) -> Option<&mut crate::gui::UIRenderer> {
        self.ui_renderer.as_mut()
    }
    pub fn split_script_display_and_ui_renderer(
        &mut self,
    ) -> (
        &mut crate::core::script_action_handler::ScriptDisplayReceiver,
        Option<&mut crate::gui::UIRenderer>,
    ) {
        (&mut self.script_display, self.ui_renderer.as_mut())
    }
}

impl GameClient {
    pub fn diplomacy(&self) -> &crate::gui::callbacks::diplomacy::DiplomacyCallbacks {
        self.menu_manager.diplomacy()
    }
}

impl GameClient {
    pub fn message_boxes(&self) -> &crate::gui::callbacks::message_box::MessageBoxSystem {
        self.menu_manager.message_boxes()
    }
}
