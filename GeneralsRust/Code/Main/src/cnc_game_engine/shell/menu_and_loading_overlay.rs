impl CnCGameEngine {
    pub(super) fn enter_shell_menu_from_runtime_host(
        &mut self,
        override_screen: Option<&'static str>,
    ) -> Result<(), String> {
        self.set_runtime_host_ui_screen_override(override_screen);
        self.control.ui_manager.suspend_for_shell_overlay();
        // Shell residual — presentation peels treat FOW shell bypass as true.
        self.match_view.in_shell = Some(true);
        if self.transition.current_state != GameState::Menu {
            self.request_state_change(GameState::Menu);
        }
        Ok(())
    }

    pub(super) fn enter_shell_screen_from_runtime_host(
        &mut self,
        override_screen: Option<&'static str>,
        layout_file: &'static str,
    ) -> Result<(), String> {
        self.enter_shell_menu_from_runtime_host(override_screen)?;
        #[cfg(feature = "game_client")]
        {
            // GENERALS_RUNTIME_HOST_WND=0 keeps soft UI override without shell push.
            // Executable smoke defaults to WND=1 so ButtonStart residual can run.
            if self.application.command_line.use_runtime_host_wnd() {
                self.show_shell_menu()?;
                let push_result = self
                    .with_receiving_menu_shell(|shell, effects| {
                        shell.push(layout_file, false, effects)
                    })?
                    .ok_or_else(|| "runtime host shell push has no receiving Shell".to_string())?;
                push_result.map_err(|err| {
                    format!("Runtime host failed to push shell screen {layout_file}: {err}")
                })?;
            } else {
                log::debug!(
                    "Runtime host soft shell screen {override_screen:?} (shell/WND push disabled)"
                );
            }
        }
        Ok(())
    }

    pub(super) fn enter_shell_options_from_runtime_host(&mut self) -> Result<(), String> {
        self.enter_shell_menu_from_runtime_host(Some("Options"))?;
        #[cfg(feature = "game_client")]
        {
            self.show_shell_menu()?;
            self.with_receiving_menu_shell(|shell, effects| {
                let layout = shell.get_options_layout(true).ok_or_else(|| {
                    "Runtime host failed to create shell options layout".to_string()
                })?;
                layout.run_init_with_effects(None, effects).map_err(|err| {
                    format!("Runtime host failed to init shell options layout: {err}")
                })?;
                layout.hide_with_effects(false, effects);
                layout.bring_forward_with_effects(effects);
                Ok::<(), String>(())
            })?
            .ok_or_else(|| "runtime host options require a receiving Shell".to_string())??;
        }
        Ok(())
    }

    pub(super) fn loading_visual_phase(elapsed_seconds: f32) -> (&'static str, f32) {
        if elapsed_seconds < 1.0 {
            ("Initializing engine", (elapsed_seconds / 1.0) * 0.15)
        } else if elapsed_seconds < 4.0 {
            (
                "Loading map data",
                0.15 + ((elapsed_seconds - 1.0) / 3.0) * 0.30,
            )
        } else if elapsed_seconds < 10.0 {
            (
                "Spawning world objects",
                0.45 + ((elapsed_seconds - 4.0) / 6.0) * 0.35,
            )
        } else {
            (
                "Finalizing startup",
                0.80 + ((elapsed_seconds - 10.0) / 6.0).clamp(0.0, 1.0) * 0.15,
            )
        }
    }

    pub(super) fn gameplay_ui_active(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            // Menu/shell transitions can run before InGameUI is installed.
            self.game_logic.script_input_enabled()
                && self
                    .control.game_client
                    .in_game_ui_subsystem()
                    .map(|ui| ui.get_input_enabled())
                    .unwrap_or(false)
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    #[cfg(feature = "game_client")]
    pub(super) fn load_screen_game_mode(
        mode: GameMode,
    ) -> game_client::gui::load_screen::LoadScreenGameMode {
        match mode {
            GameMode::SinglePlayer => {
                game_client::gui::load_screen::LoadScreenGameMode::SinglePlayer
            }
            GameMode::Skirmish => game_client::gui::load_screen::LoadScreenGameMode::Skirmish,
            GameMode::Multiplayer => game_client::gui::load_screen::LoadScreenGameMode::Multiplayer,
            GameMode::Replay => game_client::gui::load_screen::LoadScreenGameMode::Replay,
            GameMode::Internet => game_client::gui::load_screen::LoadScreenGameMode::Internet,
            GameMode::Lan => game_client::gui::load_screen::LoadScreenGameMode::Lan,
            GameMode::Shell => game_client::gui::load_screen::LoadScreenGameMode::Shell,
            GameMode::None => game_client::gui::load_screen::LoadScreenGameMode::None,
        }
    }

    #[cfg(feature = "game_client")]
    pub(super) fn select_cpp_load_screen(
        &self,
        mode: GameMode,
        loading_save_game: bool,
    ) -> Option<game_client::gui::load_screen::LoadScreenKind> {
        let (has_current_campaign, current_campaign_is_challenge) = {
            let campaign_manager = self.control.game_client.campaign_manager();
            campaign_manager
                .get_current_campaign()
                .map(|campaign| (true, campaign.is_challenge_campaign()))
                .unwrap_or((false, false))
        };

        game_client::gui::load_screen::select_load_screen(
            game_client::gui::load_screen::LoadScreenRequest {
                mode: Self::load_screen_game_mode(mode),
                loading_save_game,
                has_current_campaign,
                current_campaign_is_challenge,
            },
        )
    }

    #[cfg(feature = "game_client")]
    pub(super) fn prepare_cpp_load_screen_for_mode(
        &mut self,
        mode: GameMode,
        loading_save_game: bool,
    ) {
        self.startup.active_load_screen = self.select_cpp_load_screen(mode, loading_save_game);
    }

    #[cfg(feature = "game_client")]
    pub(super) fn load_screen_init_context(
        &self,
    ) -> game_client::gui::load_screen::LoadScreenInitContext {
        // Prefer presentation game_mode residual when installed.
        let lobby_context = match self.presentation_or_live_game_mode() {
            GameMode::Lan | GameMode::Multiplayer => Some({
                let setup_handle = self.control.game_client.lan_setup();

                let setup = lock_or_recover(&setup_handle);
                game_client::gui::load_screen::load_screen_init_context_from_lobby(
                    setup.game_info(),
                    self.control.game_client.challenge_generals(),
                )
            }),
            GameMode::Skirmish => Some({
                let setup_handle = self.control.game_client.skirmish_setup();

                let setup = lock_or_recover(&setup_handle);
                game_client::gui::load_screen::load_screen_init_context_from_lobby(
                    setup.lobby(),
                    self.control.game_client.challenge_generals(),
                )
            }),
            _ => None,
        };
        if let Some(context) = lobby_context {
            if !context.slots.is_empty() {
                return context;
            }
        }

        // Prefer full presentation roster when installed (InGame residual);
        // live get_player only boot/menu when no frame.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            if !frame.players.is_empty() {
                let local = frame
                    .player_info(frame.local.player_id)
                    .or_else(|| frame.players.first());
                let mut context = game_client::gui::load_screen::LoadScreenInitContext::default();
                if let Some(local) = local {
                    context.local_player_name = local.name.clone();
                    context.local_side_name = local.team.get_name().to_string();
                    context.local_team_number = local.id as i32;
                }
                context.slots = frame
                    .players
                    .iter()
                    .map(|player| {
                        // apparent_color is multiplayer color *index* (progress bar art).
                        // Fail-closed: index not frozen on presentation — leave None.
                        // apparent_text_color is packed 0x00RRGGBB from frozen color_rgb.
                        let (r, g, b) = player.color_rgb;
                        let text_color = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                        game_client::gui::load_screen::LoadScreenSlotInitContext {
                            player_id: player.id as i32,
                            player_name: player.name.clone(),
                            side_name: player.team.get_name().to_string(),
                            team_number: player.id as i32,
                            apparent_color: None,
                            apparent_text_color: Some(text_color),
                            is_ai: player.is_ai,
                            has_map: true,
                            visible: player.is_alive,
                        }
                    })
                    .collect();
                return context;
            }
        }

        // Boot load-screen roster via ui_player_info (presentation-first helper).
        let player = self
            .game_logic
            .local_player_id()
            .and_then(|id| self.ui_player_info(id))
            .or_else(|| self.ui_player_info(self.current_player_id));

        if let Some(player) = player {
            let slot = game_client::gui::load_screen::LoadScreenSlotInitContext {
                player_id: player.id as i32,
                player_name: player.name.clone(),
                side_name: player.team.get_name().to_string(),
                team_number: player.id as i32,
                apparent_color: None,
                apparent_text_color: None,
                is_ai: player.is_ai,
                has_map: true,
                visible: true,
            };
            let mut context = game_client::gui::load_screen::LoadScreenInitContext::default();
            context.local_player_name = slot.player_name.clone();
            context.local_side_name = slot.side_name.clone();
            context.local_team_number = slot.team_number;
            context.slots = vec![slot];
            context
        } else {
            game_client::gui::load_screen::LoadScreenInitContext::default()
        }
    }

    pub(super) fn ensure_shell_loading_overlay(&mut self) -> Result<(), String> {
        if self.startup.loading_phase.trim().is_empty() {
            self.startup.loading_phase = DEFAULT_LOADING_PHASE.to_string();
        }
        self.set_runtime_ui_state_projection(Screen::Loading);

        #[cfg(feature = "game_client")]
        {
            if self.startup.loading_overlay_active {
                return Ok(());
            }

            let kind = self
                .startup.active_load_screen
                .or_else(|| {
                    // Prefer presentation game_mode residual when installed.
                    self.select_cpp_load_screen(self.presentation_or_live_game_mode(), false)
                })
                .unwrap_or(game_client::gui::load_screen::LoadScreenKind::ShellGame);
            let mut context = self.load_screen_init_context();
            if self.host.headless
                && kind == game_client::gui::load_screen::LoadScreenKind::ShellGame
            {
                // Headless hosts have no visible window; never sleep 3s on an
                // invisible legal splash screen.
                context.show_legal_page = false;
            }
            self.initialize_shell_loading_overlay(kind, &context)?;
        }

        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn initialize_shell_loading_overlay(
        &mut self,
        kind: game_client::gui::load_screen::LoadScreenKind,
        context: &game_client::gui::load_screen::LoadScreenInitContext,
    ) -> Result<(), String> {
        #[cfg(gpui_menu_native)]
        {
            self.end_native_deployment();
            if self.begin_native_deployment(kind, context) {
                self.startup.active_load_screen = Some(kind);
                self.startup.loading_overlay_active = true;
                return Ok(());
            }
        }
        self.startup.active_load_screen = Some(kind);
        // GameWindowManagerScript scales against the live logical display size.
        let (logical_w, logical_h) =
            logical_window_extent_for_mode(&self.application.window, self.host.headless);
        self.control.game_client.window_manager_owner().with_manager(|manager| {
            manager.set_screen_size(logical_w as i32, logical_h as i32);
        });
        let result = self.with_native_load_screen_presentation(|load, pump| {
            if load.init(kind, context, pump)? {
                Ok(())
            } else {
                Err(format!("Failed to create {kind:?} receiving load-screen layout"))
            }
        });
        if result.is_err() {
            self.with_receiving_load_screen_audio(|runtime| {
                game_client::gui::load_screen::reset_load_screen(kind, runtime)
            });
            self.startup.active_load_screen = None;
        } else {
            self.startup.loading_overlay_active = true;
            info!("Loading screen overlay created as {:?}", kind);
        }
        result
    }

    /// One loading UI operation; the canonical client state survives between
    /// calls, while audio/RNG/device loans end before map mutation resumes.
    #[cfg(feature = "game_client")]
    pub(super) fn with_receiving_load_screen_audio<R>(
        &mut self,
        operation: impl FnOnce(&mut game_client::gui::load_screen::LoadScreenOperation<'_>) -> R,
    ) -> R {
        let world = self.game_logic.host_mut();
        let locality = world.receiving_audio_locality_for_player(-1);
        let view = super::audio_view::CompletedAudioView::capture(world);
        let mut audio = self.sound.menu_audio.lend(
            &mut world.view.session_view.audio_random,
            world.queued_audio_events.policy(),
            locality,
            view,
        );
        let mut load = self.control.game_client.load_screen_runtime_mut(&mut audio);
        operation(&mut load)
    }

    #[cfg(feature = "game_client")]
    fn with_native_load_screen_presentation<R>(
        &mut self,
        operation: impl FnOnce(
            &mut game_client::gui::load_screen::LoadScreenOwner<'_>,
            &mut game_client::gui::load_screen::LoadScreenPresentationPump<'_>,
        ) -> Result<R, String>,
    ) -> Result<R, String> {
        self.sound.menu_audio.require_bound()?;
        let world = self.game_logic.host_mut();
        let locality = world.receiving_audio_locality_for_player(-1);
        let view = super::audio_view::CompletedAudioView::capture(world);
        let mut audio = self.sound.menu_audio.lend(
            &mut world.view.session_view.audio_random,
            world.queued_audio_events.policy(),
            locality,
            view,
        );
        let logical_size =
            logical_window_extent_for_mode(&self.application.window, self.host.headless);
        let (mut load, _default_pump) = self.control.game_client.split_load_screen_services(&mut audio);
        if !load.has_renderer() {
            return Err("native load screen has no receiving UI renderer".into());
        }
        let mut surface = self.render.render_pipeline.borrow_native_load_surface();
        #[cfg(gpui_menu_native)]
        let gpui_presents = self.application.gpui_menu.as_ref().is_some_and(|host| {
            host.native_loading.is_some() || host.restore.as_ref().is_some_and(|restore| restore.loading())
        });
        let mut present = |services: game_client::gui::load_screen::LoadScreenDrawServices<'_>| {
            // The pump completed callbacks before this presentation boundary.
            // GPUI already owns the restore frame, including the saved artwork.
            #[cfg(gpui_menu_native)]
            if gpui_presents {
                return Ok(());
            }
            let renderer = services
                .renderer
                .ok_or_else(|| "native load screen has no receiving UI renderer".to_owned())?;
            renderer.set_screen_size(logical_size.0, logical_size.1);
            let mut draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                renderer,
                services.windows,
                services.display.fx().draw_facts(),
                services.mouse,
                services.ime,
            )
            .for_load_screen();
            #[cfg(gpui_menu_native)]
            if let Some(video) = self.application.gpui_menu.as_mut().and_then(|host| {
                host.loading_video_surface(self.startup.active_load_screen, services.windows)
            }) {
                draw = draw.with_gpui_surface(video, &[]);
            }
            surface.present(&mut |frame, radar| draw.flush(frame, radar))
        };
        let mut pump =
            game_client::gui::load_screen::LoadScreenPresentationPump::for_native(&mut present);
        operation(&mut load, &mut pump)
    }

    /// Advance the pre-map movie once, then return control to winit. C++ pumps
    /// OS events between decoder steps; re-entering winit from a blocking
    /// callback cannot preserve that lifecycle on macOS.
    #[cfg(feature = "game_client")]
    pub(super) fn advance_cpp_load_screen_prelude(
        &mut self,
        pending: &mut PendingMatchStart,
    ) -> Result<bool, String> {
        use game_client::gui::load_screen::{
            LoadScreenKind, LoadScreenPreludeStepResult, advance_load_screen_prelude_with_pump,
            pump_load_screen_prelude_presentation_with_pump,
        };
        if !self.startup.loading_overlay_active {
            return Ok(true);
        }
        let Some(kind) = self.startup.active_load_screen else {
            return Ok(true);
        };
        let now = Instant::now();
        if now < pending.prelude_retry_at {
            return Ok(false);
        }
        let focused = self.control.message_processor.is_active();
        let step = self.with_native_load_screen_presentation(|load, pump| {
            advance_load_screen_prelude_with_pump(kind, focused, Some(pump), load.runtime_mut())
        })?;
        let (finished, presentation_needed) = match step {
            LoadScreenPreludeStepResult::Pending {
                retry_after,
                presentation_needed,
            } => {
                pending.prelude_retry_at = now + retry_after;
                (false, presentation_needed)
            }
            LoadScreenPreludeStepResult::Finished {
                presentation_needed,
                ..
            } => (true, presentation_needed),
        };
        if presentation_needed {
            self.with_native_load_screen_presentation(|load, pump| {
                pump_load_screen_prelude_presentation_with_pump(
                    kind,
                    Some(pump),
                    load.runtime_mut(),
                )
            })?;
        }
        #[cfg(gpui_menu_native)]
        if (presentation_needed || finished)
            && matches!(kind, LoadScreenKind::SinglePlayer | LoadScreenKind::Challenge)
            && self.application.gpui_menu.as_ref().is_some_and(|host| host.native_loading.is_some())
        {
            let frame = if finished {
                None
            } else {
                self.with_receiving_load_screen_audio(|runtime| {
                    game_client::gui::load_screen::mission_movie_frame(kind, runtime)
                })
            };
            if let Some(host) = self.application.gpui_menu.as_mut() {
                host.loading_video.capture_native(kind, frame);
            }
        }
        Ok(finished)
    }

    pub(super) fn hide_shell_loading_overlay(&mut self) {
        if self.startup.loading_phase.trim().is_empty() {
            self.startup.loading_phase = "Startup complete".to_string();
        }

        #[cfg(feature = "game_client")]
        {
            #[cfg(gpui_menu_native)]
            if self.end_native_deployment() {
                self.startup.active_load_screen = None;
                self.startup.loading_overlay_active = false;
                return;
            }
            // Do not early-return on a stale `loading_overlay_active` flag.
            // Timeout Loading→Menu and failed overlay init can leave
            // ShellGameLoadScreen.wnd (92%) stacked over MainMenu.
            let owner = self.control.game_client.window_manager_owner();
            if let Some(kind) = self.startup.active_load_screen.take() {
                self.with_receiving_load_screen_audio(|runtime| {
                    game_client::gui::load_screen::reset_load_screen(kind, runtime)
                });
            }
            for kind in [
                game_client::gui::load_screen::LoadScreenKind::ShellGame,
                game_client::gui::load_screen::LoadScreenKind::SinglePlayer,
                game_client::gui::load_screen::LoadScreenKind::Challenge,
                game_client::gui::load_screen::LoadScreenKind::Multiplayer,
                game_client::gui::load_screen::LoadScreenKind::GameSpy,
                game_client::gui::load_screen::LoadScreenKind::MapTransfer,
            ] {
                self.with_receiving_load_screen_audio(|runtime| {
                    game_client::gui::load_screen::reset_load_screen(kind, runtime)
                });
            }
            self.startup.loading_overlay_active = false;
        }
    }

    /// Product-name title + load-screen teardown for every Menu enter.
    /// C++ GameText.cpp:347 SetWindowText; load screens are not the shell menu.
    pub(super) fn apply_shell_menu_window_chrome(&mut self) {
        self.startup.last_loading_title_update = None;
        self.hide_shell_loading_overlay();
        self.application.window.set_title(SHELL_MENU_WINDOW_TITLE);
    }

    /// C++ parity: Shell::push("Menus/MainMenu.wnd") + Shell::doPush()
    /// GameLogic::startNewGame() line 2198: TheShell->push("Menus/MainMenu.wnd")
    /// when m_gameMode == GAME_SHELL && screenCount == 0.
    pub(super) fn show_shell_menu(&mut self) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        {
            let (logical_w, logical_h) =
                logical_window_extent_for_mode(&self.application.window, self.host.headless);
            self.control.game_client
                .window_manager_owner()
                .with_manager(|manager| manager.set_screen_size(logical_w as i32, logical_h as i32));

            let native = self.control.game_client.host_presents_startup();
            #[cfg(gpui_menu_native)]
            if native && !self.shell.shell_menu_active {
                self.reset_native_navigation();
            }
            let screens = self
                .with_receiving_menu_shell(|shell, effects| -> Result<usize, String> {
                    game_client::system::SubsystemInterface::init(shell)
                        .map_err(|err| format!("Shell subsystem init failed: {err}"))?;
                    shell.show_shell_map(true, effects);
                    if !native && shell.get_screen_count() == 0 {
                        shell
                            .push("Menus/MainMenu.wnd", false, effects)
                            .map_err(|err| format!("Shell::push MainMenu failed: {err}"))?;
                    } else if let Some(top) = shell.top() {
                        top.hide_with_effects(false, effects);
                        top.bring_forward_with_effects(effects);
                    }
                    let screens = shell.get_screen_count();
                    if !native && screens == 0 {
                        return Err("Shell::push returned Ok but screen stack is empty".into());
                    }
                    shell.set_shell_active(true);
                    Ok(screens)
                })?
                .ok_or_else(|| "Shell activation has no receiving Shell".to_string())??;
            self.shell.shell_menu_active = true;
            if native {
                let roots = self.control.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
                    manager.get_window_list().iter().map(|root| root.borrow().get_name().to_owned()).collect::<Vec<_>>()
                });
                info!("Native GPUI shell activated (layouts={screens}, WND roots={roots:?})");
            } else {
                info!("Shell menu activated from Menus/MainMenu.wnd (screens={screens})");
            }
        }
        Ok(())
    }

    pub(super) fn hide_shell_menu(&mut self) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        {
            if !self.shell.shell_menu_active {
                return Ok(());
            }
            self.with_receiving_menu_shell(|shell, effects| shell.hide_shell(effects))?
                .ok_or_else(|| "Shell hide has no receiving Shell".to_string())?
                .map_err(|err| format!("Failed to hide shell menu: {err}"))?;
            self.shell.shell_menu_active = false;
        }
        Ok(())
    }

    pub(super) fn log_startup_health_summary(&mut self) {
        if self.startup.health_summary_logged {
            return;
        }

        if self.startup.stall_events == 0 {
            info!("Startup health: all checks succeeded (progress=100%, stalls=0, render_boot=ok)");
        } else {
            info!(
                "Startup health: completed with {} transient stalls (max_stall={:.2}s), no fatal startup errors",
                self.startup.stall_events,
                self.startup.max_stall_duration.as_secs_f32()
            );
        }

        self.startup.health_summary_logged = true;
    }

    pub(super) fn update_shell_loading_progress(
        &mut self,
        progress: f32,
        phase: Option<&str>,
    ) -> Result<(), String> {
        self.startup.last_reported_progress = progress.clamp(0.0, 1.0);
        if let Some(phase) = phase {
            let phase = phase.trim();
            if !phase.is_empty() {
                self.startup.loading_phase = phase.to_string();
            }
        }

        #[cfg(feature = "game_client")]
        {
            if let Some(kind) = self.startup.active_load_screen {
                let percent = self.startup.last_reported_progress * 100.0;
                #[cfg(gpui_menu_native)]
                if let Some(screen) = self.application.gpui_menu.as_mut().and_then(|host| host.native_loading.as_mut()) {
                    for control in &mut screen.controls {
                        if let crate::gpui_menu::MenuControl::Progress { percent: value, label } = control {
                            *value = percent.round() as u8;
                            label.clone_from(&self.startup.loading_phase);
                        }
                    }
                }
                self.with_native_load_screen_presentation(|load, pump| {
                    game_client::gui::load_screen::update_load_screen_with_pump(
                        kind,
                        percent,
                        Some(pump),
                        load.runtime_mut(),
                    )
                })?;
            }
        }

        Ok(())
    }

    /// Deliver the C++ load-screen frame work synchronously while map loading
    /// borrows `self.game_logic`. The caller retains the last progress/phase
    /// and updates the existing engine fields after that borrow ends.
    #[cfg(feature = "game_client")]
    pub(super) fn pump_cpp_load_screen_progress(
        presentation_pump: &mut game_client::gui::load_screen::LoadScreenPresentationPump<'_>,
        kind: game_client::gui::load_screen::LoadScreenKind,
        progress: f32,
        runtime: &mut game_client::gui::load_screen::LoadScreenOperation<'_>,
    ) -> Result<(), String> {
        let progress = progress.clamp(0.0, 1.0);
        game_client::gui::load_screen::update_load_screen_with_pump(
            kind,
            progress * 100.0,
            Some(presentation_pump),
            runtime,
        )
    }

    pub(super) fn observe_startup_progress(
        &mut self,
        progress: f32,
        phase: &str,
    ) -> Result<(), String> {
        let progress = progress.clamp(0.0, 1.0);
        if progress > self.startup.last_reported_progress + 0.001 {
            self.startup.last_reported_progress = progress;
            self.startup.last_progress_change_at = Instant::now();
            self.startup.last_stall_warning_at = None;
            return Ok(());
        }

        let stalled_for = self.startup.last_progress_change_at.elapsed();
        let stall_threshold = Self::startup_stall_warning_threshold(progress, phase);
        if stalled_for < Duration::from_secs(2) || stalled_for < stall_threshold {
            return Ok(());
        }

        let should_warn = self
            .startup.last_stall_warning_at
            .map(|last| last.elapsed() >= Duration::from_secs(2))
            .unwrap_or(true);
        if !should_warn {
            return Ok(());
        }

        self.startup.stall_events = self.startup.stall_events.saturating_add(1);
        self.startup.max_stall_duration = self.startup.max_stall_duration.max(stalled_for);
        if stalled_for >= Duration::from_secs(8) {
            warn!(
                "Startup progress stalled at {:.0}% in phase '{}' for {:.2}s (game_state={:?})",
                progress * 100.0,
                phase,
                stalled_for.as_secs_f32(),
                self.transition.current_state
            );
        } else {
            debug!(
                "Startup progress waiting at {:.0}% in phase '{}' for {:.2}s (game_state={:?})",
                progress * 100.0,
                phase,
                stalled_for.as_secs_f32(),
                self.transition.current_state
            );
        }
        self.startup.last_stall_warning_at = Some(Instant::now());

        Ok(())
    }

    pub(super) fn startup_stall_warning_threshold(progress: f32, phase: &str) -> Duration {
        let phase = phase.trim().to_ascii_lowercase();
        if phase.contains("priming shell simulation") {
            Duration::from_secs(25)
        } else if phase.contains("initializing asset manager")
            || phase.contains("loading map data")
            || phase.contains("spawning world objects")
            || phase.contains("finalizing startup")
        {
            Duration::from_secs(20)
        } else {
            let _ = progress;
            Duration::from_secs(12)
        }
    }

    /// Hide in-game layouts when returning to shell menus (C++ HideControlBar parity).
    pub(super) fn hide_gameplay_layouts(&mut self) {
        info!(
            "hide_gameplay_layouts: ControlBar / in-game layout teardown (shell overlay owns UI)"
        );
        #[cfg(feature = "game_client")]
        {
            self.hide_owned_control_bar(true);
        }
        // Window manager layouts are also suspended via ui_manager.suspend_for_shell_overlay()
        // on the Menu transition path.
    }

    /// Ensure ControlBar / in-game layout is available when entering gameplay.
    ///
    /// C++ `ShowControlBar` loads ControlBar.wnd. This is **not** a silent no-op:
    /// it resolves retail assets, validates them, and attempts a window load when
    /// the client GUI is available. Missing assets are logged honestly.
    pub(super) fn ensure_gameplay_layouts(&mut self) {
        #[cfg(feature = "gpui-menu")]
        if self.control.control_bar.native_hud() {
            // Bind the receiving world and command bridge without loading a layout.
            self.show_owned_control_bar(true);
            return;
        }
        #[cfg(feature = "game_client")]
        let window_manager_owner = self.control.game_client.window_manager_owner();
        // C++ ShowControlBar: resolve + validate + load into TheWindowManager
        // when assets present. Ready-gate window_count is the live instance.
        #[cfg(feature = "game_client")]
        let honesty = {
            let facts = self.receiving_menu_world_facts();
            self.control.game_client
                .with_window_event_effects(Some(facts), |effects| {
                    crate::gameplay_layout::control_bar_layout_report_with_owner(true, effects)
                })
        };
        #[cfg(not(feature = "game_client"))]
        let honesty = crate::gameplay_layout::control_bar_layout_report(true);
        let report = crate::gameplay_layout::format_control_bar_report(&honesty);
        match &honesty.status {
            crate::gameplay_layout::GameplayLayoutStatus::Ready { path, loaded } => {
                info!(
                    "ensure_gameplay_layouts: {} (path={}, loaded={}, windows={})",
                    report, path, loaded, honesty.window_count
                );
                // Windowed InGame: materialise ControlBar.wnd into TheWindowManager
                // only when the ControlBar parent gadget is missing. Leftover
                // MainMenu/Skirmish window_count must not skip the load.
                // Headless smoke hosts skip the live bar for speed; a golden
                // capture presents exactly what a windowed player sees.
                #[cfg(feature = "game_client")]
                if !self.host.headless || self.host.golden_capture.is_some() {
                    if crate::gameplay_layout::control_bar_parent_is_live_with_owner(
                        &window_manager_owner,
                    ) {
                        info!("ensure_gameplay_layouts: ControlBar parent already live ({path})");
                    } else {
                        let facts = self.receiving_menu_world_facts();
                        let loaded =
                            self.control.game_client
                                .with_window_event_effects(Some(facts), |effects| {
                                    crate::gameplay_layout::materialise_live_control_bar_with_owner(
                                        effects,
                                    )
                                });
                        if loaded {
                            info!(
                                "ensure_gameplay_layouts: TheWindowManager ControlBar live=true path={path}"
                            );
                        } else {
                            error!(
                                "ensure_gameplay_layouts: TheWindowManager ControlBar live=false path={path} searched={:?}",
                                crate::gameplay_layout::CONTROL_BAR_CANDIDATES
                            );
                        }
                    }
                    self.show_owned_control_bar(true);
                    // C++ GameLogic.cpp:2233 setControlBarSchemeByPlayer(local)
                    // then ShowControlBar switches DEFAULT (ControlBarCallback.cpp:489).
                    if crate::gameplay_layout::control_bar_parent_is_live_with_owner(
                        &window_manager_owner,
                    ) {
                        let side =
                            crate::gameplay_layout::control_bar_local_player_side(&self.game_logic);
                        self.set_owned_control_bar_scheme(&side);
                    }
                }
            }
            crate::gameplay_layout::GameplayLayoutStatus::AssetsUnavailable { searched } => {
                error!(
                    "ensure_gameplay_layouts: ControlBar assets unavailable (searched {:?}). {}",
                    searched, report
                );
            }
            crate::gameplay_layout::GameplayLayoutStatus::LoadFailed { path, error } => {
                error!(
                    "ensure_gameplay_layouts: ControlBar load failed path={} error={} ({})",
                    path, error, report
                );
            }
        }
        // C++ InGameUI::createControlBar + ShowControlBar always leave
        // ControlBarParent on TheWindowManager. Disk-probe Ready/miss must
        // not skip the archive resolver when the live parent is still gone.
        #[cfg(feature = "game_client")]
        if (!self.host.headless || self.host.golden_capture.is_some())
            && !crate::gameplay_layout::control_bar_parent_is_live_with_owner(&window_manager_owner)
        {
            let facts = self.receiving_menu_world_facts();
            let loaded = self
                .control.game_client
                .with_window_event_effects(Some(facts), |effects| {
                    crate::gameplay_layout::materialise_live_control_bar_with_owner(effects)
                });
            if loaded {
                info!(
                    "ensure_gameplay_layouts: ControlBarParent materialised on live WM after enter"
                );
                self.show_owned_control_bar(true);
            } else {
                error!(
                    "ensure_gameplay_layouts: ControlBarParent missing on live WM after InGame enter; searched={:?}",
                    crate::gameplay_layout::CONTROL_BAR_CANDIDATES
                );
            }
        }
    }

    pub(super) fn to_engine_timing(clock: ClockFrameTiming, frame_start: Instant) -> FrameTiming {
        let sync_time = clock.total_time.as_millis() as u32;
        let previous_sync_time = sync_time.saturating_sub(clock.delta_time.as_millis() as u32);
        FrameTiming {
            frame_number: clock.frame_number,
            delta_time: clock.delta_time,
            total_time: clock.total_time,
            fps: if clock.delta_time.as_secs_f32() > 0.0 {
                1.0 / clock.delta_time.as_secs_f32()
            } else {
                0.0
            },
            frame_start,
            sync_time,
            previous_sync_time,
        }
    }
}
