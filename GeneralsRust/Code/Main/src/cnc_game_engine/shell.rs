#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

#[cfg(feature = "game_client")]
#[path = "shell/saved_load_screen.rs"]
pub(super) mod saved_load_screen;

impl CnCGameEngine {
    pub(super) fn enter_shell_menu_from_runtime_host(
        &mut self,
        override_screen: Option<&'static str>,
    ) -> Result<(), String> {
        self.set_runtime_host_ui_screen_override(override_screen);
        self.ui_manager.suspend_for_shell_overlay();
        // Wave 845: shell residual — presentation peels treat FOW shell bypass as true.
        self.host_match_in_shell = Some(true);
        if self.current_state != GameState::Menu {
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
            if self.command_line.use_runtime_host_wnd() {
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

    pub(super) fn ui_window_manager_has_windows(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.game_client
                .window_manager_owner()
                .with_manager_ref(|wm| wm.window_count() > 0)
        }
        #[cfg(not(feature = "game_client"))]
        {
            false
        }
    }

    pub(super) fn gameplay_ui_active(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            // Menu/shell transitions can run before InGameUI is installed.
            self.game_logic.script_input_enabled()
                && self
                    .game_client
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
            let campaign_manager = self.game_client.campaign_manager();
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
        self.active_load_screen = self.select_cpp_load_screen(mode, loading_save_game);
    }

    #[cfg(feature = "game_client")]
    pub(super) fn load_screen_init_context(
        &self,
    ) -> game_client::gui::load_screen::LoadScreenInitContext {
        // Prefer presentation game_mode residual when installed.
        let lobby_context = match self.presentation_or_live_game_mode() {
            GameMode::Lan | GameMode::Multiplayer => Some({
                let setup_handle = self.game_client.lan_setup();

                let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                game_client::gui::load_screen::load_screen_init_context_from_lobby(
                    setup.game_info(),
                    self.game_client.challenge_generals(),
                )
            }),
            GameMode::Skirmish => Some({
                let setup_handle = self.game_client.skirmish_setup();

                let setup = setup_handle.lock().unwrap_or_else(|e| e.into_inner());
                game_client::gui::load_screen::load_screen_init_context_from_lobby(
                    setup.lobby(),
                    self.game_client.challenge_generals(),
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
                    .player_info(frame.local_player_id)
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

        // Wave 237: boot load-screen roster via ui_player_info (presentation-first helper).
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
        if self.startup_loading_phase.trim().is_empty() {
            self.startup_loading_phase = DEFAULT_LOADING_PHASE.to_string();
        }
        self.set_runtime_ui_state_projection(Screen::Loading);

        #[cfg(feature = "game_client")]
        {
            if self.loading_overlay_active {
                return Ok(());
            }

            let kind = self
                .active_load_screen
                .or_else(|| {
                    // Prefer presentation game_mode residual when installed.
                    self.select_cpp_load_screen(self.presentation_or_live_game_mode(), false)
                })
                .unwrap_or(game_client::gui::load_screen::LoadScreenKind::ShellGame);
            let mut context = self.load_screen_init_context();
            if self.runtime_host_headless
                && kind == game_client::gui::load_screen::LoadScreenKind::ShellGame
            {
                // Headless hosts have no visible window; never sleep 3s on an
                // invisible legal splash screen.
                context.shell_game_did_mem_pass = false;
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
                self.active_load_screen = Some(kind);
                self.loading_overlay_active = true;
                return Ok(());
            }
        }
        self.active_load_screen = Some(kind);
        // GameWindowManagerScript scales against the live logical display size.
        let (logical_w, logical_h) =
            logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
        self.game_client.window_manager_owner().with_manager(|manager| {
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
            self.active_load_screen = None;
        } else {
            self.loading_overlay_active = true;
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
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let mut audio = self.menu_audio.lend(
            &mut self.game_logic.session_view.audio_random,
            self.game_logic.queued_audio_events.policy(),
            locality,
            view,
        );
        let mut load = self.game_client.load_screen_runtime_mut(&mut audio);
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
        self.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        let mut audio = self.menu_audio.lend(
            &mut self.game_logic.session_view.audio_random,
            self.game_logic.queued_audio_events.policy(),
            locality,
            view,
        );
        let logical_size =
            logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
        let (mut load, _default_pump) = self.game_client.split_load_screen_services(&mut audio);
        if !load.has_renderer() {
            return Err("native load screen has no receiving UI renderer".into());
        }
        let mut surface = self.render_pipeline.borrow_native_load_surface();
        #[cfg(gpui_menu_native)]
        let gpui_presents = self.gpui_menu.as_ref().is_some_and(|host| {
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
            if let Some(video) = self.gpui_menu.as_mut().and_then(|host| {
                host.loading_video_surface(self.active_load_screen, services.windows)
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
        if !self.loading_overlay_active {
            return Ok(true);
        }
        let Some(kind) = self.active_load_screen else {
            return Ok(true);
        };
        let now = Instant::now();
        if now < pending.prelude_retry_at {
            return Ok(false);
        }
        let focused = self.message_processor.is_active();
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
            && self.gpui_menu.as_ref().is_some_and(|host| host.native_loading.is_some())
        {
            let frame = if finished {
                None
            } else {
                self.with_receiving_load_screen_audio(|runtime| {
                    game_client::gui::load_screen::mission_movie_frame(kind, runtime)
                })
            };
            self.gpui_menu.as_mut().unwrap().loading_video.capture_native(kind, frame);
        }
        Ok(finished)
    }

    pub(super) fn hide_shell_loading_overlay(&mut self) {
        if self.startup_loading_phase.trim().is_empty() {
            self.startup_loading_phase = "Startup complete".to_string();
        }

        #[cfg(feature = "game_client")]
        {
            #[cfg(gpui_menu_native)]
            if self.end_native_deployment() {
                self.active_load_screen = None;
                self.loading_overlay_active = false;
                return;
            }
            // Do not early-return on a stale `loading_overlay_active` flag.
            // Timeout Loading→Menu and failed overlay init can leave
            // ShellGameLoadScreen.wnd (92%) stacked over MainMenu.
            let owner = self.game_client.window_manager_owner();
            if let Some(kind) = self.active_load_screen.take() {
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
            self.loading_overlay_active = false;
        }
    }

    /// Product-name title + load-screen teardown for every Menu enter.
    /// C++ GameText.cpp:347 SetWindowText; load screens are not the shell menu.
    pub(super) fn apply_shell_menu_window_chrome(&mut self) {
        self.last_loading_title_update = None;
        self.hide_shell_loading_overlay();
        self.window.set_title(SHELL_MENU_WINDOW_TITLE);
    }

    /// C++ parity: Shell::push("Menus/MainMenu.wnd") + Shell::doPush()
    /// GameLogic::startNewGame() line 2198: TheShell->push("Menus/MainMenu.wnd")
    /// when m_gameMode == GAME_SHELL && screenCount == 0.
    pub(super) fn show_shell_menu(&mut self) -> Result<(), String> {
        #[cfg(feature = "game_client")]
        {
            let (logical_w, logical_h) =
                logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
            self.game_client
                .window_manager_owner()
                .with_manager(|manager| manager.set_screen_size(logical_w as i32, logical_h as i32));

            let native = self.game_client.host_presents_startup();
            #[cfg(gpui_menu_native)]
            if native && !self.shell_menu_active {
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
            self.shell_menu_active = true;
            if native {
                let roots = self.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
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
            if !self.shell_menu_active {
                return Ok(());
            }
            self.with_receiving_menu_shell(|shell, effects| shell.hide_shell(effects))?
                .ok_or_else(|| "Shell hide has no receiving Shell".to_string())?
                .map_err(|err| format!("Failed to hide shell menu: {err}"))?;
            self.shell_menu_active = false;
        }
        Ok(())
    }

    pub(super) fn log_startup_health_summary(&mut self) {
        if self.startup_health_summary_logged {
            return;
        }

        if self.startup_stall_events == 0 {
            info!("Startup health: all checks succeeded (progress=100%, stalls=0, render_boot=ok)");
        } else {
            info!(
                "Startup health: completed with {} transient stalls (max_stall={:.2}s), no fatal startup errors",
                self.startup_stall_events,
                self.startup_max_stall_duration.as_secs_f32()
            );
        }

        self.startup_health_summary_logged = true;
    }

    pub(super) fn update_shell_loading_progress(
        &mut self,
        progress: f32,
        phase: Option<&str>,
    ) -> Result<(), String> {
        self.startup_last_reported_progress = progress.clamp(0.0, 1.0);
        if let Some(phase) = phase {
            let phase = phase.trim();
            if !phase.is_empty() {
                self.startup_loading_phase = phase.to_string();
            }
        }

        #[cfg(feature = "game_client")]
        {
            if let Some(kind) = self.active_load_screen {
                let percent = self.startup_last_reported_progress * 100.0;
                #[cfg(gpui_menu_native)]
                if let Some(screen) = self.gpui_menu.as_mut().and_then(|host| host.native_loading.as_mut()) {
                    for control in &mut screen.controls {
                        if let crate::gpui_menu::MenuControl::Progress { percent: value, label } = control {
                            *value = percent.round() as u8;
                            label.clone_from(&self.startup_loading_phase);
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
        if progress > self.startup_last_reported_progress + 0.001 {
            self.startup_last_reported_progress = progress;
            self.startup_last_progress_change_at = Instant::now();
            self.startup_last_stall_warning_at = None;
            return Ok(());
        }

        let stalled_for = self.startup_last_progress_change_at.elapsed();
        let stall_threshold = Self::startup_stall_warning_threshold(progress, phase);
        if stalled_for < Duration::from_secs(2) || stalled_for < stall_threshold {
            return Ok(());
        }

        let should_warn = self
            .startup_last_stall_warning_at
            .map(|last| last.elapsed() >= Duration::from_secs(2))
            .unwrap_or(true);
        if !should_warn {
            return Ok(());
        }

        self.startup_stall_events = self.startup_stall_events.saturating_add(1);
        self.startup_max_stall_duration = self.startup_max_stall_duration.max(stalled_for);
        if stalled_for >= Duration::from_secs(8) {
            warn!(
                "Startup progress stalled at {:.0}% in phase '{}' for {:.2}s (game_state={:?})",
                progress * 100.0,
                phase,
                stalled_for.as_secs_f32(),
                self.current_state
            );
        } else {
            debug!(
                "Startup progress waiting at {:.0}% in phase '{}' for {:.2}s (game_state={:?})",
                progress * 100.0,
                phase,
                stalled_for.as_secs_f32(),
                self.current_state
            );
        }
        self.startup_last_stall_warning_at = Some(Instant::now());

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
        if self.control_bar.native_hud() {
            // Bind the receiving world and command bridge without loading a layout.
            self.show_owned_control_bar(true);
            return;
        }
        #[cfg(feature = "game_client")]
        let window_manager_owner = self.game_client.window_manager_owner();
        // C++ ShowControlBar: resolve + validate + load into TheWindowManager
        // when assets present. Ready-gate window_count is the live instance.
        #[cfg(feature = "game_client")]
        let honesty = {
            let facts = self.receiving_menu_world_facts();
            self.game_client
                .with_window_event_effects(Some(facts), |effects| {
                    crate::gameplay_layout::control_bar_layout_honesty_with_owner(true, effects)
                })
        };
        #[cfg(not(feature = "game_client"))]
        let honesty = crate::gameplay_layout::control_bar_layout_honesty(true);
        let report = crate::gameplay_layout::format_control_bar_honesty(&honesty);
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
                if !self.runtime_host_headless || self.golden_capture.is_some() {
                    if crate::gameplay_layout::control_bar_parent_is_live_with_owner(
                        &window_manager_owner,
                    ) {
                        info!("ensure_gameplay_layouts: ControlBar parent already live ({path})");
                    } else {
                        let facts = self.receiving_menu_world_facts();
                        let loaded =
                            self.game_client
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
        if (!self.runtime_host_headless || self.golden_capture.is_some())
            && !crate::gameplay_layout::control_bar_parent_is_live_with_owner(&window_manager_owner)
        {
            let facts = self.receiving_menu_world_facts();
            let loaded = self
                .game_client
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

    /// C++ GameEngine.cpp:633-642 disables ShellMapOn only when MapCache lacks
    /// `m_shellMapName`. An empty boot cache must not hide a disk-resident
    /// ShellMapMD extract (hq-4yc1).
    pub(super) fn resolve_windowed_shell_map_asset(name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let exists = |name: &str| {
            #[cfg(feature = "game_client")]
            if game_client::map_util::is_map_cached_without_refresh(name) {
                return true;
            }
            crate::game_logic::find_map_file(name).is_some()
        };
        if exists(name) {
            return Some(name.to_string());
        }
        // GameData.ini uses Maps\ShellMapMD\ShellMapMD.map; the extract lives
        // under MapsZH/Maps/ShellMapMD/ShellMapMD.map. Try the leaf so a
        // disk-resident map is not treated as missing (hq-4yc1).
        let normalized = name.replace('\\', "/");
        let leaf = std::path::Path::new(&normalized)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .trim();
        if !leaf.is_empty() && exists(leaf) {
            return Some(leaf.to_string());
        }
        None
    }

    pub(super) fn startup_shell_map_asset_available(name: &str) -> bool {
        Self::resolve_windowed_shell_map_asset(name).is_some()
    }

    /// ZH MD GameData.ini `ShellMapName` used when GlobalData still has the
    /// empty Common default at windowed boot.
    pub(super) const DEFAULT_WINDOWED_SHELL_MAP: &'static str = r"Maps\ShellMapMD\ShellMapMD.map";

    /// C++ Shell::showShellMap(TRUE) starts GAME_SHELL with pending_file =
    /// ShellMapName. Windowed boot must attempt that map when the asset exists
    /// and fail-soft when it does not (hq-4yc1).
    pub(super) fn windowed_shell_map_load_decision(
        start_in_menu: bool,
        map_to_load: Option<&str>,
    ) -> bool {
        let _ = start_in_menu;
        map_to_load
            .map(|name| !name.trim().is_empty())
            .unwrap_or(false)
    }

    pub(super) fn configured_startup_shell_map() -> Option<String> {
        let global = game_engine::common::global_data::read();
        if !global.writable.shell_map_on {
            info!("configured_startup_shell_map: shell_map_on=false");
            return None;
        }
        let mut shell_map_name = global.writable.shell_map_name.clone();
        drop(global);

        if shell_map_name.trim().is_empty() {
            shell_map_name = Self::DEFAULT_WINDOWED_SHELL_MAP.to_string();
        }

        if let Some(resolved) = Self::resolve_windowed_shell_map_asset(&shell_map_name) {
            info!("configured_startup_shell_map: using {resolved}");
            let mut global = game_engine::common::global_data::write();
            if global.writable.shell_map_name.trim().is_empty() {
                global.writable.shell_map_name = shell_map_name;
            }
            return Some(resolved);
        }

        // Main GlobalData default is Generals ShellMap1. ZH GameData.ini
        // uses ShellMapMD. Remap only that stale default so a truly missing
        // override still disables shell_map_on (GameEngine.cpp:633-642).
        let zh_name = Self::DEFAULT_WINDOWED_SHELL_MAP;
        let stale_generals = shell_map_name
            .replace('\\', "/")
            .to_ascii_lowercase()
            .contains("shellmap1");
        if stale_generals {
            if let Some(resolved) = Self::resolve_windowed_shell_map_asset(zh_name) {
                let mut global = game_engine::common::global_data::write();
                global.writable.shell_map_name = zh_name.to_string();
                return Some(resolved);
            }
            if let Some(resolved) = Self::resolve_windowed_shell_map_asset("ShellMapMD") {
                let mut global = game_engine::common::global_data::write();
                global.writable.shell_map_name = zh_name.to_string();
                return Some(resolved);
            }
        }

        warn!(
            "Configured shell map '{}' was not found in map cache or on disk; starting without a shell background map",
            shell_map_name
        );
        // C++ parity (GameEngine.cpp:633-642): disable shell-map mode globally
        // when the configured shell map is missing so later UI flow sees it off.
        let mut global = game_engine::common::global_data::write();
        global.writable.shell_map_on = false;
        None
    }

    pub(super) fn current_startup_logic_frame(&self) -> u64 {
        // Use engine frame cadence for startup budgeting. Game-logic frame counters can jump
        // during long blocking startup operations, which over-ages menu startup budgets.
        self.frame_counter as u64
    }

    pub(super) fn shell_start_frame(&self) -> Option<u64> {
        // Anchor startup age to the frame where menu state became active when available.
        // Shell enqueue can happen earlier during loading and should not age out menu
        // startup budgets before first visible menu frames.
        self.menu_enter_frame.or(self.shell_ui_enqueued_frame)
    }

    pub(super) fn startup_deferred_model_load_budget(
        current_state: GameState,
        startup_frame: Option<u64>,
        current_logic_frame: u64,
    ) -> usize {
        // C++ AssetManager is async. Menu/GAME_SHELL must never flip
        // allow_sync_model_loads (budget==0) or 271 missing W3Ds beachball
        // the render thread (hq-fq1h). Non-Menu match play may sync.
        if current_state != GameState::Menu {
            return 0;
        }

        let startup_age = startup_frame
            .map(|frame| current_logic_frame.saturating_sub(frame))
            .unwrap_or(0);
        match startup_age {
            0 => 4,
            1..=2 => 8,
            3..=7 => 12,
            _ => 16,
        }
    }

    pub(super) fn maybe_trigger_deferred_caustic_warmup(&mut self) {
        let _ = self;
    }

    #[cfg(feature = "game_client")]
    pub(super) fn should_skip_world_scene_for_shell_menu(&self) -> bool {
        // C++ W3DDisplay::draw always paints the 3D scene (shell map) then UI.
        // Skipping the world after a few Menu frames left a frozen/empty terrain
        // backdrop while MainMenu buttons were still first-run hidden.
        // Loading: no 3D world. Menu and InGame: always draw.
        matches!(self.current_state, GameState::Loading)
    }

    #[cfg(not(feature = "game_client"))]
    pub(super) fn should_skip_world_scene_for_shell_menu(&self) -> bool {
        false
    }

    pub(super) fn startup_camera_defaults_for(world: &GameLogic) -> StartupCameraDefaults {
        let rules = world.session_view.camera.settings.current();
        StartupCameraDefaults {
            pitch_degrees: rules.camera_pitch,
            yaw_degrees: rules.camera_yaw,
            camera_height: rules.camera_height,
            max_camera_height: world.session_view.camera.settings.maximum(),
        }
    }

    pub(super) fn select_startup_camera_focus(
        is_shell_game: bool,
        metadata_target: Option<Vec2>,
        team_target: Option<Vec2>,
        world_center: Vec2,
    ) -> Vec2 {
        if is_shell_game {
            // C++ shell startup prefers InitialCameraPosition and only falls back to the
            // legacy W3DView seed when the waypoint is absent.
            metadata_target.unwrap_or(Vec2::new(
                87.0 * generals_sim::terrain::MAP_XY_FACTOR,
                77.0 * generals_sim::terrain::MAP_XY_FACTOR,
            ))
        } else {
            metadata_target.or(team_target).unwrap_or(world_center)
        }
    }

    /// GameLogic::startNewGame chooses a human GameSlot's start waypoint;
    /// otherwise it chooses InitialCameraPosition. A missing chosen waypoint
    /// always falls back to source coordinates (50, 50).
    pub(super) fn match_start_camera_waypoint(
        human_slot: bool,
        player_start: Option<Vec2>,
        initial_camera: Option<[f32; 3]>,
    ) -> Vec2 {
        let selected = if human_slot {
            player_start
        } else {
            initial_camera.map(Self::cpp_initial_camera_ground_focus)
        };
        selected.unwrap_or(Vec2::new(50.0, 50.0))
    }

    /// Install the new map's initial pose and discard the previous map's
    /// cached view constraints before the first native transform.
    pub(super) fn initialize_match_start_camera(
        view: &mut crate::presentation_frame::SessionView,
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
        start_waypoint: Option<Vec2>,
    ) {
        view.camera.invalidate_constraints();
        (view.target, view.camera.camera_position, view.camera.camera_zoom, view.camera.native_camera) =
            Self::bootstrap_native_camera_with_start_waypoint(
                is_shell_game, current_player_id, defaults, presentation, start_waypoint,
            );
        view.camera.camera_pitch_radians = 0.0;
        view.camera.camera_yaw_radians = 0.0;
    }

    pub(super) fn bootstrap_native_camera_for_loaded_map(
        // Wave 473: presentation freeze only — no live GameLogic dual-read.
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
    ) -> (Vec3, Vec3, f32, super::camera_height::CameraHeight) {
        Self::bootstrap_native_camera_with_start_waypoint(
            is_shell_game, current_player_id, defaults, presentation, None,
        )
    }

    pub(super) fn bootstrap_native_camera_with_start_waypoint(
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
        start_waypoint: Option<Vec2>,
    ) -> (Vec3, Vec3, f32, super::camera_height::CameraHeight) {
        const DEFAULT_VIEW_WIDTH: f32 = 640.0;
        const DEFAULT_VIEW_HEIGHT: f32 = 480.0;
        let _ = (DEFAULT_VIEW_WIDTH, DEFAULT_VIEW_HEIGHT); // retained for C++ parity docs
        let (world_min, world_max) = if let Some(pres) = presentation {
            pres.world_env.world_bounds_vec3()
        } else {
            (Vec3::new(-500.0, 0.0, -500.0), Vec3::new(500.0, 0.0, 500.0))
        };
        let world_center = Vec3::new(
            (world_min.x + world_max.x) * 0.5,
            (world_min.y + world_max.y) * 0.5,
            (world_min.z + world_max.z) * 0.5,
        );
        // The map waypoint retains C++ coordinates: X/Y ground and Z height.
        // Script camera requests are already in the Rust X/Z-ground basis.
        // C++ GameLogic::startNewGame sends the waypoint to W3DView::lookAt,
        // which queries terrain at (pos.x, pos.y).
        let metadata_initial_camera =
            presentation.and_then(|pres| pres.world_env.initial_camera_position);
        let metadata_target = metadata_initial_camera
            .map(Self::cpp_initial_camera_ground_focus)
            .or_else(|| {
                presentation
                    .and_then(|pres| pres.camera_focus)
                    .map(|focus| Vec2::new(focus[0], focus[2]))
            });

        let clamp_focus_to_world = |focus: Vec2| {
            Vec2::new(
                focus.x.clamp(world_min.x, world_max.x),
                focus.y.clamp(world_min.z, world_max.z),
            )
        };
        let team_target = if let Some(pres) = presentation {
            // Wave 223/458: frozen local team base; no live get_player/team_base dual-read.
            pres.local_team_base_position
                .map(|pos| Vec2::new(pos.x, pos.z))
        } else {
            None
        };
        let focus_2d = clamp_focus_to_world(start_waypoint.unwrap_or_else(|| {
            Self::select_startup_camera_focus(
                is_shell_game,
                metadata_target,
                team_target,
                Vec2::new(world_center.x, world_center.z),
            )
        }));

        // Match C++ W3DView::lookAt(): unlike the old 2D View::lookAt(), the W3D path writes the
        // requested world coordinate directly into m_pos and builds the camera transform from that.
        let terrain_target = Vec3::new(focus_2d.x, 0.0, focus_2d.y);
        // Wave 473: sample heights from presentation freeze only.
        let (camera_anchor_ground_height, terrain_height_max) =
            Self::sample_startup_camera_heights(terrain_target, world_center.y, presentation);
        let mut native_camera = super::camera_height::CameraHeight::new(
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        native_camera.initialize_map(
            camera_anchor_ground_height,
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        // GameLogic start: initHeightForMap, default View angles, default zoom,
        // then enable adjustment. The fixed basis is never derived from the eye.
        let zoom =
            native_camera.set_zoom_to_default(terrain_height_max, defaults.max_camera_height);
        native_camera.set_adjustment_enabled(true);
        native_camera
            .set_zoom_limited(!presentation.is_some_and(|frame| frame.cinematic_letterbox));
        let (camera_position, _) = native_camera.basis().pose(terrain_target, zoom, 0.0, 0.0);
        // View::m_pos is logical ground position (lookAt forces source Z=0).
        // The ground-level render look point belongs only to basis.pose.
        let camera_target = terrain_target;
        info!(
            "Startup camera bootstrap: raw_initial={:?} requested_focus_2d={:?} target={:?} position={:?} ground_height={:.2} terrain_height_max={:.2} zoom={:.2}",
            metadata_initial_camera,
            focus_2d,
            camera_target,
            camera_position,
            camera_anchor_ground_height,
            terrain_height_max,
            zoom,
        );

        (camera_target, camera_position, zoom, native_camera)
    }

    /// Pose-only convenience for fixtures; production retains the map owner.
    pub(super) fn bootstrap_camera_for_loaded_map(
        is_shell_game: bool,
        current_player_id: u32,
        defaults: StartupCameraDefaults,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
    ) -> (Vec3, Vec3, f32) {
        let (target, eye, zoom, _) = Self::bootstrap_native_camera_for_loaded_map(
            is_shell_game,
            current_player_id,
            defaults,
            presentation,
        );
        (target, eye, zoom)
    }

    pub(super) fn cpp_initial_camera_ground_focus(position: [f32; 3]) -> Vec2 {
        Vec2::new(position[0], position[1])
    }

    pub(super) fn sample_startup_camera_heights(
        // Wave 473: presentation height grid only — no live GameLogic dual-read.
        terrain_target: Vec3,
        fallback_ground_height: f32,
        presentation: Option<&crate::presentation_frame::PresentationFrame>,
    ) -> (f32, f32) {
        // W3DView::initHeightForMap caps only the center used by the fixed
        // camera basis. getHeightAroundPos retains all five raw terrain heights.
        // BaseHeightMap owns coordinate clipping; playable bounds must not move
        // an outlying sample onto a different cell before that query.
        let sample = |x, z| {
            presentation
                .and_then(|pres| pres.world_env.sample_camera_terrain_height(x, z))
                .or(Some(fallback_ground_height))
        };
        let center = sample(terrain_target.x, terrain_target.z).unwrap();
        let terrain_height_max =
            super::camera_height::height_around(terrain_target, sample).unwrap();
        (
            if center > 120.0 { 120.0 } else { center },
            terrain_height_max,
        )
    }

    pub(super) fn compute_default_camera_zoom_from_heights(
        ground_height: f32,
        terrain_height_max: f32,
        defaults: StartupCameraDefaults,
        max_height_scale: f32,
    ) -> f32 {
        let camera_offset_z = ground_height + defaults.camera_height.max(0.0);
        // Match C++ W3DView::setDefaultView()/setZoomToDefault():
        // maxHeight is a scale on GlobalData.maxCameraHeight, and angle does not participate.
        let desired_height =
            terrain_height_max + (defaults.max_camera_height * max_height_scale.max(0.0)).max(0.0);
        if camera_offset_z.abs() > f32::EPSILON {
            desired_height / camera_offset_z
        } else {
            1.0
        }
    }

    pub(super) fn compute_default_camera_zoom_for_target(
        &self,
        target: Vec3,
        max_height_scale: f32,
    ) -> f32 {
        let defaults = Self::startup_camera_defaults_for(&self.game_logic);
        let terrain_height_max = self
            .native_camera_terrain_height_around(target)
            .unwrap_or(target.y);
        // ResetCamera asks for a destination zoom, without changing the map
        // basis or desired HAG. Script max-height is a View multiplier.
        self.game_logic
            .session_view
            .camera
            .native_camera
            .default_zoom(
                terrain_height_max,
                defaults.max_camera_height * max_height_scale,
            )
    }

    pub(super) fn write_startup_debug_state(&self) {
        let _ = self;
    }

    pub(super) fn emit_startup_load_progress(
        sender: &mpsc::Sender<StartupLoadMessage>,
        progress: f32,
        phase: &str,
    ) {
        let _ = sender.send(StartupLoadMessage::Progress {
            progress: progress.clamp(0.0, 0.995),
            phase: phase.to_string(),
        });
    }

    pub(super) fn spawn_startup_map_load(
        application_assets: Arc<std::sync::Mutex<crate::assets::manager::AssetManager>>,
        mut simulation_rules: super::startup_definition_source::StartupSimulationRules,
        receiving_object_sources: Arc<super::object_ini_boot::ObjectSourceSnapshot>,
        start_in_menu: bool,
        map_to_load: Option<String>,
        map_requested_from_cli: bool,
        map_requested_from_initial_file: bool,
        replay_to_load: Option<String>,
        replay_requested_from_cli: bool,
        player_name: Option<String>,
        camera_rule_base: game_engine::common::ini::ini_game_data::CameraContentRules,
        camera_clip_base: game_engine::common::ini::ini_game_data::CameraClipRules,
        camera_shake_base: game_engine::common::ini::ini_game_data::CameraShakeRules,
        camera_movement_base: game_engine::common::ini::ini_game_data::CameraMovementRules,
        camera_input_base: game_engine::common::ini::ini_game_data::CameraInputRules,
        ocl_application_base: Arc<generals_sim::object_creation_list::ObjectCreationListDefinitions>,
        terrain_definition_seed: Arc<game_engine::common::ini::ini_terrain::TerrainTypes>,
        armor_definition_seed: Arc<generals_sim::armor::ArmorDefinitions>,
        mut recorder_inputs: game_engine::common::recorder::RecorderOwnerInputs,
    ) -> StartupLoadState {
        let (sender, receiver) = mpsc::channel();
        let (worker_owner, worker_signal) = super::startup_worker_owner::worker_pair();
        // Re-bind Common / World / Main services on the worker. TLS does not
        // cross threads; INI registration and asset lookups panic without them.
        let worker_common = game_engine::common::common_services::try_common_services();
        let worker_world = gamelogic::system::engine_stores::try_active_services()
            .unwrap_or_else(gamelogic::system::engine_stores::new_world_services);
        let worker_main = crate::main_services::try_main_services();
        // The driving application already admitted these immutable paths before
        // Options IO. Carry that same Recorder input into the worker; later
        // match resets retain the directory and update only map/seed.
        let prepare_world = Arc::clone(&worker_world);
        let prepare = move || {
            Self::emit_startup_load_progress(&sender, 0.03, "Preparing startup archive access");
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || -> std::result::Result<StartupPreparedLoadResult, String> {
                    let worker_stop_if_abandoned = || worker_signal.validate();
                    worker_stop_if_abandoned()?;
                    let mut start_in_menu = start_in_menu;
                    let mut map_to_load = map_to_load;
                    let replay_startup_requested = replay_to_load.is_some();
                    Self::emit_startup_load_progress(&sender, 0.14, "Startup archives ready");

                    let extract_uncaptured_ini_text = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                        if let Some(text) = Self::read_startup_ini_from_disk(virtual_path) {
                            return Ok(Some(text));
                        }
                        super::startup_definition_source::read_optional_text(
                            &application_assets,
                            virtual_path,
                        )
                    };

                    // Capture every startup catalog and CRC input once. The serial
                    // chain used to extract each text lazily and then re-extract it
                    // for the init-table CRC; the immutable bundle serves both.
                    let input_capture_timer = super::boot::BootStageTimer::start("worker.input_capture");
                    let startup_input_paths = super::startup_ini_inputs::startup_ini_input_paths({
                        let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
                        format!("Data/{}/CommandMap.ini", language.as_str())
                    });
                    let startup_inputs = Arc::new(
                        super::startup_ini_inputs::StartupIniInputs::capture(
                            &startup_input_paths,
                            &extract_uncaptured_ini_text,
                        ),
                    );
                    input_capture_timer.finish();

                    // The init-table CRC consumes only immutable texts: overlap it
                    // with the catalog chain and join at the original publish point.
                    // The lane keeps the crate-source preference and the exact
                    // loose-file-first then archive fallback for uncaptured paths.
                    #[cfg(not(target_arch = "wasm32"))]
                    let ini_crc_lane = {
                        let crc_inputs = Arc::clone(&startup_inputs);
                        let crc_object_sources = Arc::clone(&receiving_object_sources);
                        let crc_assets = Arc::clone(&application_assets);
                        std::thread::spawn(move || {
                            let mut read_error = None;
                            let crc = super::ini_crc_boot::calculate_game_engine_ini_crc_with_object_sources(
                                |path| {
                                    if let Some((_, text)) = crc_object_sources
                                        .crate_sources()
                                        .iter()
                                        .find(|(source, _)| source == path)
                                    {
                                        return Some(text.clone());
                                    }
                                    let extracted = if let Some(entry) = crc_inputs.lookup(path) {
                                        entry
                                    } else if let Some(text) = Self::read_startup_ini_from_disk(path) {
                                        Ok(Some(text))
                                    } else {
                                        super::startup_definition_source::read_optional_text(
                                            &crc_assets,
                                            path,
                                        )
                                    };
                                    match extracted {
                                        Ok(text) => text,
                                        Err(error) => {
                                            read_error.get_or_insert(error);
                                            None
                                        }
                                    }
                                },
                                crc_object_sources.sources(),
                            );
                            (crc, read_error)
                        })
                    };

                    let extract_ini_text_from_archives = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                        if let Some(entry) = startup_inputs.lookup(virtual_path) {
                            return entry;
                        }
                        extract_uncaptured_ini_text(virtual_path)
                    };

                    // C++ parity: force eager initialization of the lazy stores/managers that
                    // the original boot path expects to exist before game-session setup.
                    worker_stop_if_abandoned()?;
                    let bootstrap_timer = super::boot::BootStageTimer::start("worker.bootstrap");
                    game_engine::common::ini::initialize_ini_systems();

                    Self::emit_startup_load_progress(
                        &sender,
                        0.145,
                        "Preloading weather settings",
                    );
                    Self::preload_startup_weather_inis();
                    Self::emit_startup_load_progress(
                        &sender,
                        0.15,
                        "Water and weather settings ready",
                    );

                    {
                        // C++ TheFunctionLexicon->init() validates the callback
                        // tables at boot. No production reader keeps the lexicon,
                        // so the validation runs on a startup-local instance.
                        let mut lexicon =
                            game_engine::common::system::function_lexicon::FunctionLexicon::new();
                        if let Err(err) = game_engine::common::system::SubsystemInterface::init(&mut lexicon) {
                            warn!("FunctionLexicon init failed during startup bootstrap: {err}. Continuing without function lexicon.");
                        }
                    }

                    // These bootstrap calls are required for startup parity. Any panic in this
                    // section is caught by the outer startup worker guard and treated as fatal.
                    game_engine::common::ini::init_rank_info_store();
                    bootstrap_timer.finish();

                    // C++ parity: GameEngine.cpp:398 — load Science.ini (Default + override)
                    // into the global ScienceStore via the general INI block parser.
                    {
                        let science_timer = super::boot::BootStageTimer::start("worker.science_parse");
                        for sci_path in ["Data/INI/Default/Science.ini", "Data/INI/Science.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(sci_path)? {
                                let mut ini = game_engine::common::ini::INI::new();
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => info!("Loaded science definitions from {}", sci_path),
                                    Err(err) => warn!("Failed parsing Science.ini '{}': {}", sci_path, err),
                                }
                            }
                        }
                        science_timer.finish();
                    }

                    let rank_timer = super::boot::BootStageTimer::start("worker.rank_parse");

                    // C++ parity: GameEngine.cpp:427 — load Rank.ini into TheRankInfoStore.
                    // No Default/ prefix variant exists for Rank.ini.
                    {
                        if let Some(content) = extract_ini_text_from_archives("Data/INI/Rank.ini")? {
                            let mut ini = game_engine::common::ini::INI::new();
                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                Ok(()) => {
                                    // The INI loader filled this CommonServices' catalog.
                                    let loader = game_engine::common::common_services::common_services();
                                    let store = loader.ini.rank.read();
                                    if store.is_empty() {
                                        warn!("Rank.ini loaded 0 rank definitions — continuing without rank data");
                                    }
                                }
                                Err(err) => {
                                    warn!("Failed parsing Rank.ini: {}", err);
                                }
                            }
                        } else {
                            warn!("Rank.ini not found in archives — continuing without rank data");
                        }
                    }
                    rank_timer.finish();

                    // C++ parity: GameEngine.cpp:428 — load PlayerTemplate.ini (Default + override)
                    {
                        let player_template_legacy_timer = super::boot::BootStageTimer::start("worker.player_template_legacy_parse");
                        for pt_path in ["Data/INI/Default/PlayerTemplate.ini", "Data/INI/PlayerTemplate.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(pt_path)? {
                                let mut ini = game_engine::common::ini::INI::new();
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => info!("Loaded player template definitions from {}", pt_path),
                                    Err(err) => warn!("Failed parsing PlayerTemplate.ini '{}': {}", pt_path, err),
                                }
                            }
                        }
                        player_template_legacy_timer.finish();
                    }

                    // Multiplayer definitions were admitted once by boot before
                    // spawning this worker. Re-parsing appends StartingMoney choices.

                    // GameEngine.cpp400 Terrain.ini application definitions were parsed
                    // once at driving application admission, before this worker.
                    // Keep this phase's owned input, without ambient publication.
                    let terrain_definitions = Arc::clone(&terrain_definition_seed);

                    // Boot admitted Roads.ini into the receiving session before
                    // this worker started; it must not republish another catalog.

                    let player_template_owned_timer = super::boot::BootStageTimer::start("worker.player_template_owned");
                    let science_names = {
                        let facts = application_assets
                            .lock()
                            .map_err(|_| "Cannot admit science definitions: asset manager poisoned")?
                            .science_facts_snapshot()
                            .ok_or("Receiving Object admission requires initialized application Science definitions")?;
                        std::sync::Arc::new(facts)
                    };
                    // C++ GameEngine.cpp:428 loads Default then retail PlayerTemplate.
                    // The catalog and its name identities belong to this startup.
                    let mut player_templates = game_engine::common::rts::player_template::PlayerTemplateStore::new_owned();
                    let mut loaded_player_templates = false;
                    for path in ["Data/INI/Default/PlayerTemplate.ini", "Data/INI/PlayerTemplate.ini"] {
                        if let Some(content) = extract_ini_text_from_archives(path)? {
                            player_templates.apply_source(&content, game_engine::common::ini::INILoadType::Overwrite)
                                .map_err(|error| format!("Cannot admit PlayerTemplate definitions from {path}: {error}"))?;
                            loaded_player_templates = true;
                        }
                    }
                    if loaded_player_templates {
                        simulation_rules.admit_player_template_definitions(player_templates);
                    }
                    player_template_owned_timer.finish();
                    let mut startup_actions =
                        game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default();

                    // C++ parity: GameEngine.cpp:439 — load FXList.ini (Default + override)
                    {
                        let fxlist_timer = super::boot::BootStageTimer::start("worker.fxlist_parse");
                        for fxl_path in ["Data/INI/Default/FXList.ini", "Data/INI/FXList.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(fxl_path)? {
                                #[cfg(feature = "game_client")]
                                simulation_rules.admit_fx_ini_text(&content)
                                    .map_err(|error| format!("Cannot admit FX definitions from {fxl_path}: {error}"))?;
                                let mut ini = game_engine::common::ini::INI::new();
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => info!("Loaded FX list definitions from {}", fxl_path),
                                    Err(err) => warn!("Failed parsing FXList.ini '{}': {}", fxl_path, err),
                                }
                            }
                        }
                        fxlist_timer.finish();
                    }

                    // C++ parity: GameEngine.cpp:440 — load Weapon.ini into TheWeaponStore.
                    // No Default/ prefix variant exists for Weapon.ini.
                    worker_stop_if_abandoned()?;
                    let weapon_timer = super::boot::BootStageTimer::start("worker.weapon_parse");
                    game_engine::common::ini::ini_weapon::initialize_weapon_store();
                    {
                        if let Some(content) = extract_ini_text_from_archives("Data/INI/Weapon.ini")? {
                            let mut ini = game_engine::common::ini::INI::new();
                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                Ok(()) => info!("Loaded weapon definitions from Data/INI/Weapon.ini"),
                                Err(err) => return Err(format!("Failed parsing Weapon.ini: {err}")),
                            }
                        } else {
                            return Err("Required Weapon.ini source is missing".into());
                        }
                    }
                    weapon_timer.finish();

                    // C++ GameEngine.cpp:443 loads Default then retail SpecialPower.
                    // Build this application's catalog before admitting Objects.
                    {
                        let special_power_timer = super::boot::BootStageTimer::start("worker.special_power_actions");
                        let mut loaded_any_special_power = false;
                        for sp_path in [
                            "Data/INI/Default/SpecialPower.ini",
                            "Data/INI/SpecialPower.ini",
                        ] {
                            if let Some(content) = extract_ini_text_from_archives(sp_path)? {
                                match startup_actions.apply_source_with_load_type(
                                    &content,
                                    &science_names,
                                    game_engine::common::ini::INILoadType::Overwrite,
                                ) {
                                    Ok(()) => {
                                        loaded_any_special_power = true;
                                    }
                                    Err(err) => {
                                        return Err(format!("Failed parsing special power definitions from '{sp_path}': {err}"));
                                    }
                                }
                            }
                        }
                        if !loaded_any_special_power {
                            return Err("Required SpecialPower.ini definitions are missing".into());
                        }
                        special_power_timer.finish();
                    }

                    let damage_fx_timer = super::boot::BootStageTimer::start("worker.damage_fx_parse");
                    game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store();
                    game_engine::common::damage_fx::initialize_damage_fx_store();

                    // C++ parity: GameEngine.cpp:444 — load DamageFX.ini into TheDamageFXStore.
                    // No Default/ prefix variant exists for DamageFX.ini.
                    {
                        if let Some(content) = extract_ini_text_from_archives("Data/INI/DamageFX.ini")? {
                            let count = simulation_rules.admit_damage_fx_ini_text(&content)?;
                            if count == 0 {
                                warn!("DamageFX.ini loaded 0 session definitions");
                            }
                            let mut ini = game_engine::common::ini::INI::new();
                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                Ok(()) => {
                                    if let Some(store) = game_engine::common::ini::ini_damage_fx::get_damage_fx_store() {
                                        if store.get_damage_fx_names().is_empty() {
                                            warn!("DamageFX.ini loaded 0 definitions — continuing without damage FX data");
                                        }
                                    }
                                }
                                Err(err) => {
                                    warn!("Failed parsing DamageFX.ini: {}", err);
                                }
                            }
                        } else {
                            warn!("DamageFX.ini not found in archives — continuing without damage FX data");
                        }
                    }
                    damage_fx_timer.finish();

                    game_engine::common::system::build_assistant::init_build_assistant();

                    // Armor.ini was parsed into the driving application's immutable
                    // receiving catalog before worker admission. Never seed a global store.

                    // C++ parity: GameEngine.cpp:442 — TheLocomotorStore loads
                    // Default/Locomotor.ini then Locomotor.ini from archives.
                    {
                        let locomotor_timer = super::boot::BootStageTimer::start("worker.locomotor_parse");
                        let mut loaded_any_locomotor = false;
                        let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
                        for loco_path in [
                            "Data/INI/Default/Locomotor.ini",
                            "Data/INI/Locomotor.ini",
                        ] {
                            if let Some(content) = extract_ini_text_from_archives(loco_path)? {
                                match locomotors.apply_source(&content) {
                                    Ok(count) => {
                                        loaded_any_locomotor |= count > 0;
                                    }
                                    Err(load_err) => {
                                        warn!(
                                            "Failed parsing locomotor templates from '{}': {}",
                                            loco_path, load_err
                                        );
                                    }
                                }
                            }
                        }
                        if !loaded_any_locomotor {
                            warn!("Locomotor bootstrap loaded 0 templates from archives — relying on hardcoded defaults");
                            locomotors = crate::game_logic::locomotor_bootstrap::default_host_locomotor_store();
                        } else {
                            crate::game_logic::locomotor_bootstrap::seed_missing_host_locomotors(&mut locomotors);
                        }
                        simulation_rules.admit_locomotor_definitions(locomotors);
                        locomotor_timer.finish();
                    }

                    // C++ GameEngine.cpp:468 reserves the three veterancy bits,
                    // then parses Default/Upgrade.ini followed by Upgrade.ini.
                    // Admit exactly the catalog loaded by this application. If
                    // no archive supplied definitions, use its extracted sources
                    // in the same order without reparsing an already loaded set.
                    let upgrade_timer = super::boot::BootStageTimer::start("worker.upgrade_admission");
                    let upgrades = application_assets
                        .lock()
                        .map_err(|_| "Cannot admit upgrade definitions: asset manager poisoned")?
                        .upgrade_definitions_snapshot();
                    if let Some(upgrades) = upgrades {
                        simulation_rules.admit_upgrade_definitions(upgrades);
                    }
                    let upgrade_ini_loaded = simulation_rules.upgrade_definitions().count() > 3;
                    if !upgrade_ini_loaded {
                        for upgrade_path in ["Data/INI/Default/Upgrade.ini", "Data/INI/Upgrade.ini"] {
                            if let Some(content) = extract_ini_text_from_archives(upgrade_path)? {
                                match simulation_rules.admit_upgrade_ini_text(&content) {
                                    Ok(()) => info!("Loaded upgrade definitions from {}", upgrade_path),
                                    Err(err) => warn!("Failed parsing Upgrade.ini '{}': {}", upgrade_path, err),
                                }
                            }
                        }
                    }
                    upgrade_timer.finish();

                    // C++ parity: GameEngine.cpp:480 — AIData.ini after Upgrade, before Crate.
                    let aidata_timer = super::boot::BootStageTimer::start("worker.aidata_parse");
                    let startup_ai_baseline = {
                        let mut draft = game_engine::common::ini::ini_ai_data::AIDataStore::default();
                        let mut loaded_any = false;
                        for ai_path in Self::startup_ai_data_ini_paths() {
                            if let Some(content) = extract_ini_text_from_archives(ai_path)? {
                                let mut ini = game_engine::common::ini::INI::new();
                                ini.set_owned_ai_data_store_target(draft);
                                ini.set_receiving_science_names(std::sync::Arc::clone(&science_names));
                                let result = ini.with_inline_source(&content, |ini| ini.parse_current_file());
                                draft = ini.take_owned_ai_data_store_target()
                                    .expect("startup owns its AIData draft");
                                match result {
                                    Ok(()) => {
                                        info!("Loaded AIData from {}", ai_path);
                                        loaded_any = true;
                                    }
                                    Err(err) => warn!(
                                        "Failed parsing AIData.ini '{}': {}",
                                        ai_path, err
                                    ),
                                }
                            }
                        }
                        if !loaded_any {
                            for ai_path in Self::startup_ai_data_ini_paths() {
                                let mut ini = game_engine::common::ini::INI::new();
                                ini.set_owned_ai_data_store_target(draft);
                                ini.set_receiving_science_names(std::sync::Arc::clone(&science_names));
                                let result = ini.load(ai_path, game_engine::common::ini::INILoadType::Overwrite);
                                draft = ini.take_owned_ai_data_store_target()
                                    .expect("startup owns its AIData draft");
                                match result {
                                    Ok(()) => info!("Preloaded AIData INI: {}", ai_path),
                                    Err(err) => warn!("Failed to preload AIData INI '{}': {}", ai_path, err),
                                }
                            }
                        }
                        let baseline = draft.get_active().cloned().unwrap_or_default();
                        info!("AIData EnableRepulsors={} (C++ TAiData::m_enableRepulsors)", baseline.enable_repulsors);
                        baseline
                    };
                    aidata_timer.finish();

                    // GameEngine.cpp:483 admits the CrateData rows from
                    // these mixed files in the receiving match, after Default.
                    let crate_timer = super::boot::BootStageTimer::start("worker.crate_parse");
                    let mut crates = game_engine::common::ini::ParsedCrateSystem::new();
                    for (path, content) in receiving_object_sources.crate_sources() {
                        crates.apply_mixed_source(content).map_err(|error| format!("{path}: {error}"))?;
                    }
                    *prepare_world.common().ini.crate_system.write() = crates;
                    crate_timer.finish();

                    // Parse each actual Object declaration once, preserving the existing
                    // Default/Object + current-directory + nested archive source order.
                    // System.ini is already in this list; no synthetic tracer replay.
                    // SpecialPower is admitted before Objects (GameEngine.cpp443),
                    // while command buttons/sets are admitted later below.
                    // The command catalog lane clones the post-SpecialPower action
                    // definitions and applies the same Default/retail CommandButton
                    // then CommandSet order the serial chain admits after Object
                    // admission. Neither the typed nor the legacy command parses
                    // allocate shared name keys nor touch Object-admission stores,
                    // so the lane safely overlaps Object admission; its catalog is
                    // only committed at the original sequence point below. The
                    // CommandMap lane writes only the disjoint meta-map store.
                    // Both lanes rebind the exact worker service owners: TLS does
                    // not cross threads, and generic INI parsing reads ambient
                    // registries. wasm32 keeps the original serial path below.
                    #[cfg(not(target_arch = "wasm32"))]
                    let command_catalog_lane = {
                        let lane_inputs = Arc::clone(&startup_inputs);
                        let lane_assets = Arc::clone(&application_assets);
                        let lane_sciences = std::sync::Arc::clone(&science_names);
                        let lane_common = game_engine::common::common_services::try_common_services();
                        let lane_world = Arc::clone(&prepare_world);
                        let lane_main = crate::main_services::try_main_services();
                        let mut lane_actions = startup_actions.clone();
                        std::thread::spawn(move || {
                            let lane_work = move || -> std::result::Result<(
                                game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
                                bool,
                                bool,
                            ), String> {
                                let extract = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                                    if let Some(entry) = lane_inputs.lookup(virtual_path) {
                                        return entry;
                                    }
                                    if let Some(text) = Self::read_startup_ini_from_disk(virtual_path) {
                                        return Ok(Some(text));
                                    }
                                    super::startup_definition_source::read_optional_text(
                                        &lane_assets,
                                        virtual_path,
                                    )
                                };
                                let button_timer = super::boot::BootStageTimer::start("worker.command_button_lane_parse");
                                let mut command_buttons_parsed = false;
                                for button_path in [
                                    "Data/INI/Default/CommandButton.ini",
                                    "Data/INI/CommandButton.ini",
                                ] {
                                    if let Some(content) = extract(button_path)? {
                                        if let Err(err) = lane_actions.apply_source_with_load_type(
                                            &content,
                                            &lane_sciences,
                                            game_engine::common::ini::INILoadType::Overwrite,
                                        ) {
                                            return Err(format!("Failed admitting receiving CommandButton.ini '{button_path}': {err}"));
                                        }
                                        let mut ini = game_engine::common::ini::INI::new();
                                        ini.set_receiving_science_names(std::sync::Arc::clone(&lane_sciences));
                                        match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                            Ok(()) => {
                                                command_buttons_parsed = true;
                                                info!("Loaded command button definitions from {}", button_path);
                                            }
                                            Err(err) => {
                                                return Err(format!("Failed parsing CommandButton.ini '{button_path}': {err}"));
                                            }
                                        }
                                    }
                                }
                                button_timer.finish();
                                let set_timer = super::boot::BootStageTimer::start("worker.command_set_lane_parse");
                                let mut command_sets_parsed = false;
                                if command_buttons_parsed {
                                    for set_path in ["Data/INI/Default/CommandSet.ini", "Data/INI/CommandSet.ini"] {
                                        if let Some(content) = extract(set_path)? {
                                            if let Err(err) = lane_actions.apply_source_with_load_type(
                                                &content,
                                                &lane_sciences,
                                                game_engine::common::ini::INILoadType::Overwrite,
                                            ) {
                                                return Err(format!("Failed admitting receiving CommandSet.ini '{set_path}': {err}"));
                                            }
                                            let mut ini = game_engine::common::ini::INI::new();
                                            match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                                Ok(()) => {
                                                    command_sets_parsed = true;
                                                    info!("Loaded command set definitions from {}", set_path);
                                                }
                                                Err(err) => {
                                                    return Err(format!("Failed parsing CommandSet.ini '{set_path}': {err}"));
                                                }
                                            }
                                        }
                                    }
                                }
                                set_timer.finish();
                                Ok((lane_actions, command_buttons_parsed, command_sets_parsed))
                            };
                            let _common_scope = lane_common.map(
                                game_engine::common::common_services::CommonServicesScope::from_services,
                            );
                            gamelogic::system::engine_stores::with_world_services(&lane_world, || {
                                if let Some(services) = lane_main.as_ref() {
                                    crate::main_services::with_main_services(services, lane_work)
                                } else {
                                    lane_work()
                                }
                            })
                        })
                    };

                    #[cfg(not(target_arch = "wasm32"))]
                    let command_map_lane = {
                        let lane_inputs = Arc::clone(&startup_inputs);
                        let lane_assets = Arc::clone(&application_assets);
                        let lane_common = game_engine::common::common_services::try_common_services();
                        let lane_world = Arc::clone(&prepare_world);
                        let lane_main = crate::main_services::try_main_services();
                        std::thread::spawn(move || {
                            let lane_work = move || -> std::result::Result<Vec<String>, String> {
                                let extract = |virtual_path: &str| -> std::result::Result<Option<String>, String> {
                                    if let Some(entry) = lane_inputs.lookup(virtual_path) {
                                        return entry;
                                    }
                                    if let Some(text) = Self::read_startup_ini_from_disk(virtual_path) {
                                        return Ok(Some(text));
                                    }
                                    super::startup_definition_source::read_optional_text(
                                        &lane_assets,
                                        virtual_path,
                                    )
                                };
                                let map_timer = super::boot::BootStageTimer::start("worker.command_map_lane_parse");
                                // C++ loads "Data\{language}\CommandMap.ini" then
                                // "Data\INI\CommandMap.ini" in this exact order.
                                let mut command_map_sources = Vec::new();
                                game_engine::common::ini::ini_command_map::init_meta_map();
                                let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
                                let lang_path = format!("Data/{}/CommandMap.ini", language.as_str());
                                for cmd_path in &[lang_path.as_str(), "Data/INI/CommandMap.ini", "Data/INI/CommandMapDebug.ini", "Data/INI/CommandMapDemo.ini"] {
                                    if let Some(content) = extract(cmd_path)? {
                                        let mut ini = game_engine::common::ini::INI::new();
                                        match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                            Ok(()) => info!("Loaded command map from {}", cmd_path),
                                            Err(err) => warn!("Failed parsing CommandMap.ini '{}': {}", cmd_path, err),
                                        }
                                        command_map_sources.push(content);
                                    }
                                }
                                map_timer.finish();
                                Ok(command_map_sources)
                            };
                            let _common_scope = lane_common.map(
                                game_engine::common::common_services::CommonServicesScope::from_services,
                            );
                            gamelogic::system::engine_stores::with_world_services(&lane_world, || {
                                if let Some(services) = lane_main.as_ref() {
                                    crate::main_services::with_main_services(services, lane_work)
                                } else {
                                    lane_work()
                                }
                            })
                        })
                    };

                    let object_admission_timer = super::boot::BootStageTimer::start("worker.object_admission");
                    let mut receiving_module_content=receiving_object_sources.admit_with_catalogs(science_names,std::sync::Arc::new(startup_actions))?;
                    let total_loaded = receiving_module_content.module_content().admitted_templates().count();
                    let compatibility_view = receiving_module_content.module_content().compatibility_template_view();
                    info!("Bootstrapped {} receiving object templates from ordered archive sources", total_loaded);
                    object_admission_timer.finish();

                    {
                        let crc_timer = super::boot::BootStageTimer::start("worker.ini_crc");
                        // The lane started right after input capture; the join
                        // preserves the original publish sequence point and fatal
                        // extraction-error propagation. wasm32 keeps the original
                        // serial computation at this point.
                        #[cfg(not(target_arch = "wasm32"))]
                        let (crc, read_error) = match ini_crc_lane.join() {
                            Ok(joined) => joined,
                            Err(payload) => std::panic::resume_unwind(payload),
                        };
                        #[cfg(target_arch = "wasm32")]
                        let (crc, read_error) = {
                            let mut read_error = None;
                            let crc = super::ini_crc_boot::calculate_game_engine_ini_crc_with_object_sources(
                                |path| {
                                    if let Some((_, text)) = receiving_object_sources
                                        .crate_sources()
                                        .iter()
                                        .find(|(source, _)| source == path)
                                    {
                                        return Some(text.clone());
                                    }
                                    match extract_ini_text_from_archives(path) {
                                        Ok(text) => text,
                                        Err(error) => {
                                            read_error.get_or_insert(error);
                                            None
                                        }
                                    }
                                },
                                receiving_object_sources.sources(),
                            );
                            (crc, read_error)
                        };
                        if let Some(error) = read_error {
                            return Err(error);
                        }
                        recorder_inputs.ini_crc = crc;
                        super::ini_crc_boot::publish_ini_crc(crc);
                        info!("GameEngine init-table INI CRC: {crc:08X}");
                        crc_timer.finish();
                    }

                    // C++ ControlBar data is a paired catalog: CommandSet entries
                    // refer to CommandButton entries, whose UNIT_BUILD `Object =`
                    // field is the authoritative producible template identity.
                    // Load it after Object INI so the GameLogic bridge can retain
                    // typed thing-template references instead of name heuristics.
                    // The lane did the parse work beside Object admission; this join
                    // is the original post-Object sequence point. Committing the
                    // lane-built catalog reproduces the exact final state of the
                    // per-source serial admissions, and lane errors surface exactly
                    // where the serial chain raised them. wasm32 keeps the serial
                    // admission path inline.
                    let command_commit_timer = super::boot::BootStageTimer::start("worker.command_catalog_commit");
                    #[cfg(not(target_arch = "wasm32"))]
                    let (command_buttons_parsed, command_sets_parsed) = {
                        let (action_catalog, buttons_parsed, sets_parsed) = match command_catalog_lane.join() {
                            Ok(joined) => joined?,
                            Err(payload) => std::panic::resume_unwind(payload),
                        };
                        receiving_module_content.admit_action_catalog(action_catalog);
                        (buttons_parsed, sets_parsed)
                    };
                    #[cfg(target_arch = "wasm32")]
                    let (command_buttons_parsed, command_sets_parsed) = {
                        let mut command_buttons_parsed = false;
                        for button_path in [
                            "Data/INI/Default/CommandButton.ini",
                            "Data/INI/CommandButton.ini",
                        ] {
                            if let Some(content) = extract_ini_text_from_archives(button_path)? {
                                if let Err(err) = receiving_module_content.admit_command_source(&content) {
                                    return Err(format!("Failed admitting receiving CommandButton.ini '{button_path}': {err}"));
                                }
                                let mut ini = game_engine::common::ini::INI::new();
                                ini.set_receiving_science_names(receiving_module_content.module_content().science_facts());
                                match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                    Ok(()) => {
                                        command_buttons_parsed = true;
                                        info!("Loaded command button definitions from {}", button_path);
                                    }
                                    Err(err) => {
                                        return Err(format!("Failed parsing CommandButton.ini '{button_path}': {err}"));
                                    }
                                }
                            }
                        }
                        let mut command_sets_parsed = false;
                        if command_buttons_parsed {
                            for set_path in ["Data/INI/Default/CommandSet.ini", "Data/INI/CommandSet.ini"] {
                                if let Some(content) = extract_ini_text_from_archives(set_path)? {
                                    if let Err(err) = receiving_module_content.admit_command_source(&content) {
                                        return Err(format!("Failed admitting receiving CommandSet.ini '{set_path}': {err}"));
                                    }
                                    let mut ini = game_engine::common::ini::INI::new();
                                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                        Ok(()) => {
                                            command_sets_parsed = true;
                                            info!("Loaded command set definitions from {}", set_path);
                                        }
                                        Err(err) => {
                                            return Err(format!("Failed parsing CommandSet.ini '{set_path}': {err}"));
                                        }
                                    }
                                }
                            }
                        }
                        (command_buttons_parsed, command_sets_parsed)
                    };
                    command_commit_timer.finish();

                    let control_bar_bridge_timer = super::boot::BootStageTimer::start("worker.control_bar_bridge_refresh");
                    if command_buttons_parsed && command_sets_parsed {
                        // GameClient reads this bridge for the same live
                        // CommandSet buttons shown to the player; Main's
                        // production authorization reads its typed UNIT_BUILD
                        // identities through the bridge as well.
                        if let Err(err) = gamelogic::control_bar::refresh_control_bar_bridge_for_world(
                            &prepare_world,
                            Some(simulation_rules.upgrade_definitions()),
                        ) {
                            warn!(
                                "Failed to refresh parsed ControlBar bridge; production catalog unavailable: {}",
                                err
                            );
                        }
                    } else {
                        return Err("Required CommandButton/CommandSet sources are missing".into());
                    }
                    control_bar_bridge_timer.finish();

                    // C++ parity: GameEngine.cpp:500-501 — load CommandMap.ini (language-specific + fallback).
                    // C++ loads "Data\{language}\CommandMap.ini" then "Data\INI\CommandMap.ini".
                    let command_map_timer = super::boot::BootStageTimer::start("worker.command_map_parse");
                    #[cfg(not(target_arch = "wasm32"))]
                    let command_map_sources = match command_map_lane.join() {
                        Ok(joined) => joined?,
                        Err(payload) => std::panic::resume_unwind(payload),
                    };
                    #[cfg(target_arch = "wasm32")]
                    let command_map_sources = {
                        let mut command_map_sources = Vec::new();
                        game_engine::common::ini::ini_command_map::init_meta_map();
                        {
                            let language = game_engine::common::ini::ini_webpage_url::get_registry_language();
                            let lang_path = format!("Data/{}/CommandMap.ini", language.as_str());
                            for cmd_path in &[lang_path.as_str(), "Data/INI/CommandMap.ini", "Data/INI/CommandMapDebug.ini", "Data/INI/CommandMapDemo.ini"] {
                                if let Some(content) = extract_ini_text_from_archives(cmd_path)? {
                                    let mut ini = game_engine::common::ini::INI::new();
                                    match ini.with_inline_source(&content, |ini| ini.parse_current_file()) {
                                        Ok(()) => info!("Loaded command map from {}", cmd_path),
                                        Err(err) => warn!("Failed parsing CommandMap.ini '{}': {}", cmd_path, err),
                                    }
                                    command_map_sources.push(content);
                                }
                            }
                        }
                        command_map_sources
                    };
                    command_map_timer.finish();

                    worker_stop_if_abandoned()?;
                    let game_logic_new_game_timer = super::boot::BootStageTimer::start("worker.game_logic_new_game");
                    Self::emit_startup_load_progress(&sender, 0.18, "Creating game session");
                    let weapons = application_assets
                        .lock()
                        .map_err(|_| "Cannot admit initial weapon definitions: asset manager poisoned")?
                        .weapon_definitions_snapshot();
                    // Rank.ini was parsed on the startup worker's Common owner.
                    // Admit its effective authored rows into the newly created
                    // match; that match must not consult the worker's active TLS.
                    let startup_ranks = prepare_world.common().ini.rank.read().clone();
                    let mut game_logic = GameLogic::in_application(&prepare_world.common().application);
                    *game_logic.world_services.common().ini.rank.write() = startup_ranks;
                    game_logic.bind_application_assets(Arc::clone(&application_assets));
                    simulation_rules.admit_locomotors_before_objects(&mut game_logic)?;
                    game_logic.admit_startup_content(
                        crate::assets::ReceivingStartupContent::from_admitted(receiving_module_content, weapons)
                    )?;
                    // Remaining legacy prerequisite/build-variation readers observe only
                    // an accepted detached view. Native plans move with their exact owner.
                    *game_engine::common::thing::thing_factory::get_thing_factory()
                        .map_err(|_| "Thing factory compatibility publication lock poisoned".to_owned())? =
                        Some(compatibility_view);
                    game_logic.admit_terrain_definitions(terrain_definitions)?;
                    game_logic.admit_armor_definitions(Arc::clone(&armor_definition_seed));
                    recorder_inputs.seed = game_logic.logic_base_seed;
                    game_logic.replay_pending.reset_recorder_owned(recorder_inputs);
                    game_logic.seed_ocl_application_definitions(ocl_application_base);
                    game_logic.admit_camera_application_clip(camera_clip_base);
                    game_logic.admit_camera_application_movement(camera_movement_base);
                    game_logic.admit_camera_application_input(camera_input_base);
                    game_logic.admit_camera_application_shake(camera_shake_base)?;
                    game_logic.admit_camera_application_rules(camera_rule_base)?;
                    simulation_rules.admit(&mut game_logic)?;
                    // Explicit engine-content admission before this session loads a map.
                    game_logic.set_ai_definition_base(startup_ai_baseline);
                    Self::emit_startup_load_progress(&sender, 0.22, "Priming object templates");

                    // The original initial-file message and receiving Recorder messages
                    // belong to this startup request, never the live application stream.
                    let mut startup_messages = Vec::new();
                    if map_requested_from_initial_file {
                        startup_messages.push(super::startup_worker_owner::initial_file_message());
                        #[cfg(feature="game_client")]
                        game_logic.seed_fx_random(0);
                        game_logic.set_logic_random_seed(0);
                    }

                    if let Some(replay_to_load) = replay_to_load.as_ref() {
                        Self::emit_startup_load_progress(
                            &sender,
                            0.24,
                            "Starting replay playback",
                        );

                        // The actual admitted file belongs to this candidate and
                        // moves with it through StartupLoadResult, without re-open.
                        let replay_to_play = replay_to_load.to_ascii_lowercase();
                        match game_logic.playback_replay_owned(replay_to_play) {
                            Ok((true, _)) => {
                                map_to_load = Some(game_logic.replay_pending.recorder_owned().get_game_info().map.clone());
                            }
                            Ok((false, _)) => warn!("Receiving Recorder rejected startup replay '{}'", replay_to_load),
                            Err(error) => warn!("Receiving replay bootstrap failed for '{}': {}", replay_to_load, error),
                        }
                    }

                    worker_stop_if_abandoned()?;
                    startup_messages.extend(game_logic.replay_pending.take_lifecycle_messages_owned());
                    let mut startup_new_game =
                        Self::startup_new_game_dispatch_from_messages(&startup_messages);
                    if let Some(dispatch) = startup_new_game.as_mut() {
                        if let Some(requested) = dispatch.max_fps {
                            // Dispatch.cpp applies the engine rate before prepareNewGame.
                            // Ask the receiving engine to update its owned limiter at
                            // that exact point; the reply supplies the same resolved
                            // value to candidate GameLogic construction.
                            let (reply, resolved) = mpsc::sync_channel(0);
                            sender.send(StartupLoadMessage::ApplyFpsLimit(
                                super::fps_limiter::StartupFpsLimitRequest { requested, reply },
                            ))
                                .map_err(|_| "receiving engine dropped startup FPS request".to_owned())?;
                            let resolved_rate = loop {
                                match resolved.recv_timeout(Duration::from_millis(50)) {
                                    Ok(rate) => break rate,
                                    Err(mpsc::RecvTimeoutError::Timeout) => worker_stop_if_abandoned()?,
                                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                                        return Err("receiving engine did not resolve startup FPS request".to_owned());
                                    }
                                }
                            };
                            dispatch.max_fps = Some(resolved_rate);
                        }
                    }

                    if replay_startup_requested && startup_new_game.is_none() {
                        warn!(
                            "Startup replay did not emit a queued NewGame message; falling back to menu startup"
                        );
                        start_in_menu = true;
                        map_to_load = None;
                    }

                    let startup_mode = Self::resolve_startup_mode_from_dispatch(
                        &mut start_in_menu,
                        &mut map_to_load,
                        startup_new_game,
                        replay_startup_requested,
                    );

                    if replay_startup_requested && !start_in_menu && map_to_load.is_none() {
                        warn!(
                            "Startup replay did not resolve a playable map; falling back to menu startup"
                        );
                        start_in_menu = true;
                    }

                    worker_stop_if_abandoned()?;
                    let default_starting_cash = game_engine::common::global_data::read().default_starting_cash as u32;
                    let mut game_info_starting_cash = None;
                    if replay_startup_requested && !start_in_menu {
                        // The seed was admitted at playbackFile, before NewGame.
                        // Do not restart its streams after intervening work.
                        let info = game_logic.replay_pending.recorder_owned().get_game_info();
                        let replay_cash = info.starting_cash;
                        game_info_starting_cash = Some(replay_cash);
                    }
                    let (difficulty, rank, max_fps) = startup_new_game
                        .map(|dispatch| (dispatch.difficulty_code, dispatch.rank_points, dispatch.max_fps.unwrap_or(30)))
                        .unwrap_or((1, 0, 30));
                    if startup_mode == GameMode::Replay {
                        // GameLogic.cpp selects this actual Recorder's GameInfo
                        // before constructing sides; the reader stays in this candidate.
                        let recorder = game_logic.replay_pending.recorder_owned();
                        let recorded = recorder.get_game_info().clone();
                        let original_mode = recorder.get_game_mode();
                        match crate::skirmish_config::replay_admission::config_from_recorded_info(&recorded, game_logic.player_template_definitions.as_ref(), game_logic.multiplayer_definitions.as_deref())? {
                            Some(config) => {
                                crate::skirmish_config::apply_skirmish_config_for_mode(
                                    &mut game_logic, &config, GameMode::Replay,
                                )?;
                            }
                            None if original_mode == 0 => {
                                game_logic.start_new_game_with_recorder_payload(
                                    GameMode::Replay, difficulty, rank, max_fps,
                                )?;
                                // Closed lobby rows preserve the campaign's authored sides.
                                game_logic.clear_all_players();
                            }
                            None => return Err(format!(
                                "Replay original mode {original_mode} has no occupied GameInfo slots"
                            )),
                        }
                    } else {
                        game_logic.start_new_game_with_recorder_payload(startup_mode, difficulty, rank, max_fps)?;
                    }
                    Self::admit_startup_simulation_inputs(&mut game_logic, startup_new_game);
                    game_logic.admit_new_game_starting_cash(game_info_starting_cash, default_starting_cash);

                    game_logic_new_game_timer.finish();
                    Self::emit_startup_load_progress(&sender, 0.24, "Startup catalogs ready");
                    Ok(StartupPreparedLoadResult {
                        default_starting_cash,
                        game_logic,
                        command_map_sources,
                        request: StartupMapAdmissionRequest { map_to_load, player_name },
                        start_in_menu,
                        map_requested_from_cli,
                        replay_requested: replay_startup_requested,
                    })
                },
            ))
            .map_err(|panic_payload| {
                if let Some(message) = panic_payload.downcast_ref::<&str>() {
                    format!("startup map load panicked: {message}")
                } else if let Some(message) = panic_payload.downcast_ref::<String>() {
                    format!("startup map load panicked: {message}")
                } else {
                    "startup map load panicked with non-string payload".to_string()
                }
            })
            .and_then(|inner| inner);

            let _ = sender.send(StartupLoadMessage::Prepared(result));
        };
        let run = move || {
            let _common_scope = worker_common.map(
                game_engine::common::common_services::CommonServicesScope::from_services,
            );
            gamelogic::system::engine_stores::with_world_services(&worker_world, || {
                if let Some(services) = worker_main.as_ref() {
                    crate::main_services::with_main_services(services, prepare);
                } else {
                    prepare();
                }
            });
        };
        #[cfg(not(target_arch = "wasm32"))]
        thread::spawn(run);
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(async move {
            run();
        });

        StartupLoadState::InProgress {
            _worker_owner: worker_owner,
            receiver,
            started_at: Instant::now(),
            last_worker_progress: 0.0,
            last_worker_phase: None,
            last_worker_logged_bucket: 0,
        }
    }

    /// Finish semantic map construction on the driving native thread.
    /// Worker preparation moved this exact GameLogic; no world or device is cloned.
    fn admit_prepared_startup_map_load(
        &mut self,
        prepared: StartupPreparedLoadResult,
    ) -> Result<StartupLoadResult> {
        let shell_map_admission_timer = super::boot::BootStageTimer::start("shell.map_admission");
        if let Err(reason) = self.rejected_native_worlds.validate_admission() {
            // Prepared worker output has no native births yet. Its metadata
            // owner can drop without replaying failed native destructors.
            return Err(anyhow::Error::msg(reason));
        }
        let StartupPreparedLoadResult {
            default_starting_cash,
            mut game_logic,
            command_map_sources,
            request:
                StartupMapAdmissionRequest {
                    map_to_load,
                    player_name,
                },
            mut start_in_menu,
            map_requested_from_cli,
            replay_requested: replay_startup_requested,
        } = prepared;
        let mut loaded_map_name = None;
        let mut native_map = super::map_native_admission::NativeMapCandidate::with_epoch(
            self.next_native_world_epoch(),
        );
        // C++ Shell::showShellMap(TRUE) (Shell.cpp:448-466) starts
        // GAME_SHELL with m_shellMapName even on the main menu.
        // Windowed boot used to skip ShellMapMD so Menu could paint;
        // load fail-soft instead (hq-4yc1). Missing assets still skip.
        if let Some(map_to_load) = map_to_load
            .as_ref()
            .filter(|_| {
                Self::windowed_shell_map_load_decision(start_in_menu, map_to_load.as_deref())
            })
            .cloned()
        {
            self.update_shell_loading_progress(0.24, Some("Loading map data"))
                .map_err(anyhow::Error::msg)?;
            // Same detached host world; native constructors run on the driving
            // thread against this candidate's actual owners and application services.
            #[cfg(feature = "game_client")]
            let map_loaded = {
                use crate::game_logic::NativeMapAdmission;
                let policy =
                    super::native_view_effects::receiving_native_drawable_policy_for(&game_logic);
                game_logic.require_native_drawable_owner();
                let window = &self.window;
                let load_kind = self.active_load_screen;
                self.menu_audio
                    .require_bound()
                    .map_err(anyhow::Error::msg)?;
                let audio_locality = game_logic.receiving_audio_locality_for_player(-1);
                let audio_view = super::audio_view::CompletedAudioView::capture(&game_logic);
                let menu_audio = &mut self.menu_audio;
                let map_text = self.game_client.ensure_game_text_store();
                let game_client = std::cell::RefCell::new(&mut self.game_client);
                let control_bar = &mut self.control_bar;
                let mut rank_ui = |event| {
                    super::map_native_admission::deliver_map_rank_ui(&game_client, control_bar, event)
                };
                if game_client.borrow().ui_renderer().is_none() {
                    return Err(anyhow::anyhow!("startup loading UI renderer unavailable"));
                }
                let (draw_services, mut surface) = self
                    .render_pipeline
                    .borrow_native_draw_services_and_load_surface();
                let mut present =
                    |services: game_client::gui::load_screen::LoadScreenDrawServices<'_>| {
                        let renderer = services
                            .renderer
                            .ok_or_else(|| "startup loading UI renderer unavailable".to_owned())?;
                        let mut draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                            renderer,
                            services.windows,
                            services.display.fx().draw_facts(),
                            services.mouse,
                            services.ime,
                        )
                        .for_load_screen();
                        surface.present(&mut |frame, radar| draw.flush(frame, radar))
                    };
                let mut pump =
                    game_client::gui::load_screen::LoadScreenPresentationPump::for_native(
                        &mut present,
                    );
                let mut retirement =
                    game_client::core::game_client::NativeParticleRetirementService;
                let mut attempt = native_map
                    .attempt(
                        draw_services,
                        &mut self.graphics_system,
                        self.current_player_id,
                        policy,
                        &mut retirement,
                        super::map_native_admission::receiving_candidate_audio(
                            &self.subsystem_manager,
                        ),
                    )
                    .map_err(anyhow::Error::msg)?
                    .with_pristine_bones(self.application_assets.as_ref())
                    .with_game_text(map_text)
                    .with_rank_ui(&mut rank_ui);
                // C++ updates the load bar without a full present on every MapReader
                // stage. Throttle GPU presents — under load each present was ~2–13s
                // and dominated Lone Eagle "Fast legacy sync" stage timers.
                let mut last_load_present = Instant::now()
                    .checked_sub(std::time::Duration::from_secs(1))
                    .unwrap_or_else(Instant::now);
                let mut last_load_progress = -1.0f32;
                let loaded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    game_logic.load_map_with_progress_and_native_checked(
                        &map_to_load,
                        |audio_random, audio_policy, progress, phase| {
                            let progress = progress.clamp(0.0, 0.995);
                            window.set_title(&format!(
                                "Command & Conquer Generals Zero Hour - Loading {phase} ({:.0}%)",
                                progress * 100.0
                            ));
                            let progress_jumped = (progress - last_load_progress).abs() >= 0.02;
                            let present_due = last_load_present.elapsed()
                                >= std::time::Duration::from_millis(100);
                            if let Some(kind) = load_kind {
                                if progress_jumped || present_due {
                                    let mut audio = menu_audio.lend(
                                        audio_random,
                                        audio_policy,
                                        audio_locality,
                                        audio_view,
                                    );
                                    let mut client = game_client.borrow_mut();
                                    let (mut load_owner, _default_pump) =
                                        client.split_load_screen_services(&mut audio);
                                    Self::pump_cpp_load_screen_progress(
                                        &mut pump,
                                        kind,
                                        progress,
                                        load_owner.runtime_mut(),
                                    )?;
                                    last_load_present = Instant::now();
                                    last_load_progress = progress;
                                    window.request_redraw();
                                }
                            }
                            Ok(())
                        },
                        Some(&mut attempt),
                    )
                }));
                match loaded {
                    Ok(Ok(true)) => Ok(true),
                    Ok(Ok(false)) => Ok(false),
                    Ok(Err(error)) => Err(error),
                    Err(panic) => {
                        let detail = panic
                            .downcast_ref::<&str>()
                            .copied()
                            .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
                            .unwrap_or("non-string payload");
                        Err(format!("startup map load panicked: {detail}"))
                    }
                }
            };
            #[cfg(not(feature = "game_client"))]
            let map_loaded: bool = return Err(anyhow::anyhow!(
                "startup map admission requires the native GameClient owner"
            ));
            #[cfg(feature = "game_client")]
            let map_loaded = match map_loaded {
                Ok(loaded) => loaded,
                Err(reason) => {
                    // The attempt loan ended above. A completed cleanup leaves
                    // no native actors; failed/partial cleanup preserves this
                    // exact pair, without retrying unwound callbacks.
                    if !native_map.retirement_complete() {
                        self.rejected_native_worlds.retain(
                            Some(Box::new(game_logic)),
                            native_map,
                            reason.clone(),
                        );
                    }
                    return Err(anyhow::Error::msg(reason));
                }
            };
            if !map_loaded {
                if replay_startup_requested && !start_in_menu {
                    // This worker owns the failed candidate only. Close its
                    // actual file before admitting the shell fallback; no old
                    // running session or native GUI is touched by candidate IO.
                    game_logic.replay_pending.stop_playback_owned();
                    game_logic.replay_pending.take_lifecycle_messages_owned();
                    let seed = game_logic.logic_base_seed;
                    game_logic
                        .replay_pending
                        .reset_recorder_for_match_owned(String::new(), seed);
                }
                if start_in_menu {
                    warn!(
                        "Failed to load shell map '{}'; continuing startup without a shell background map",
                        map_to_load
                    );
                    game_logic.clearGameData();
                } else if map_requested_from_cli {
                    warn!(
                        "Failed to load startup map '{}'; falling back to menu startup",
                        map_to_load
                    );
                    game_logic.start_new_game(GameMode::Shell).map_err(anyhow::Error::msg)?;
                    game_logic.admit_new_game_starting_cash(None, default_starting_cash);
                    start_in_menu = true;
                } else {
                    warn!(
                        "Failed to load startup map '{}'; falling back to menu startup with empty scene",
                        map_to_load
                    );
                    game_logic.start_new_game(GameMode::Shell).map_err(anyhow::Error::msg)?;
                    game_logic.admit_new_game_starting_cash(None, default_starting_cash);
                    start_in_menu = true;
                }
            } else {
                loaded_map_name = Some(map_to_load);
            }
        } else {
            self.update_shell_loading_progress(0.24, Some("Skipping shell map load"))
                .map_err(anyhow::Error::msg)?;
            if start_in_menu {
                info!(
                    "No shell background map available; entering menu without a shell background map"
                );
            }
        }

        if let Some(player_name) = player_name.as_deref() {
            if game_logic.set_player_name(0, player_name) {
                info!("Set local player name to '{}'", player_name);
            } else {
                warn!("Failed to apply player name '{}'", player_name);
            }
        }

        if start_in_menu && game_logic.isInShellGame() {
            // C++ ticks GAME_SHELL on the main loop. Two worker
            // update_shell_with_budget steps were hanging minutes
            // (pathfinding/scripts + ASSET_MANAGER) and never sent
            // Complete, so TerrainVisual never installed.
            self.update_shell_loading_progress(0.968, Some("Priming shell simulation"))
                .map_err(anyhow::Error::msg)?;
            info!("Startup shell simulation warmup deferred to Menu ticks");
        }

        self.update_shell_loading_progress(0.984, Some("Finalizing startup data"))
            .map_err(anyhow::Error::msg)?;

        // Rejected attempts were explicitly retired before their empty owners move.
        shell_map_admission_timer.finish();
        Ok(StartupLoadResult {
            native_map,
            default_starting_cash,
            game_logic,
            command_map_sources,
            loaded_map_name,
            start_in_menu,
            map_requested_from_cli,
            replay_requested: replay_startup_requested,
        })
    }

    /// Wave 610: via `host_finalize_startup_map_load`.
    pub(super) fn finalize_startup_map_load(&mut self, result: StartupLoadResult) -> Result<()> {
        // Wave 610: thin wrapper — residual via host helper.
        self.host_finalize_startup_map_load(result)
    }

    /// Load shell drawables before `GameState::Menu`. The worker must not take
    /// the asset-manager lock (that hung startup). The menu model budget stays
    /// at least 4 for anything this pass misses.
    fn preload_shell_drawable_models(&mut self) -> Result<()> {
        let names = self.host_game_logic().live_drawable_model_names();
        if names.is_empty() {
            return Ok(());
        }
        self.update_shell_loading_progress(0.997, Some("Loading shell models"))
            .map_err(anyhow::Error::msg)?;
        let shell_prewarm_timer = super::boot::BootStageTimer::start("shell.w3d_prewarm");
        let loaded_models = {
            let Ok(mut manager) = self.application_assets.lock() else {
                warn!("Shell model preload skipped: asset manager lock poisoned");
                return Ok(());
            };
            let mut loaded_models = Vec::new();
            for name in &names {
                match manager.load_w3d_model(name) {
                    Ok(model) => loaded_models.push((name.clone(), model)),
                    Err(err) => {
                        warn!("Shell model preload failed for '{name}': {err}");
                    }
                }
            }
            loaded_models
        };
        let found = loaded_models.len();
        for (name, model) in loaded_models {
            let key = crate::assets::mesh_asset_resolve::canonical_model_key(&name);
            if key.is_empty() {
                continue;
            }
            self.graphics_system.cache_model(key, model);
        }
        info!(
            "Preloaded {found}/{} shell W3Ds into the graphics cache before the menu present",
            names.len()
        );
        shell_prewarm_timer.finish();
        Ok(())
    }

    pub(super) fn host_finalize_startup_map_load(
        &mut self,
        result: StartupLoadResult,
    ) -> Result<()> {
        // Wave 610: host residual helper.
        self.update_shell_loading_progress(0.995, Some("Finalizing startup"))
            .map_err(anyhow::Error::msg)?;
        self.default_starting_cash = result.default_starting_cash;
        if !result.start_in_menu {
            if let Some(map) = result
                .loaded_map_name
                .as_deref()
                .map(str::trim)
                .filter(|map| !map.is_empty())
            {
                // A real startup match consumed its request-local map. Keep
                // the legacy later-NewGame fallback on this receiving Main;
                // a shell background is not a selected match map here.
                self.application_map_fallback = Some(map.to_string());
            }
        }
        #[cfg(feature = "game_client")]
        if result.replay_requested && !result.start_in_menu && result.loaded_map_name.is_some() {
            let seed = result.game_logic.replay_pending.recorder_owned().get_game_info().seed;
            self.game_client.seed_presentation_random(seed);
            self.game_client.particle_systems_mut().seed_presentation_random(seed);
        }
        #[cfg(feature = "game_client")]
        let command_map = {
            let mut map = game_client::message_stream::meta_event::MetaMap::default();
            for source in &result.command_map_sources {
                game_client::message_stream::meta_event::apply_command_map_source(&mut map, source)
                    .map_err(|error| anyhow::anyhow!("Cannot admit CommandMap: {error}"))?;
            }
            map
        };
        // Admit the detached worker's actual start_new_game reset only now.
        self.reset_replay_pacing_for_new_game();
        self.host_replace_game_logic(result.game_logic, result.native_map)
            .map_err(anyhow::Error::msg)?;
        #[cfg(feature = "game_client")]
        { *self.game_client.meta_map_mut() = command_map; }
        // The worker has finished PlayerTemplate/Multiplayer definitions and
        // its actual INI CRC. Admit these application observations on the UI
        // thread, not lazily on the first mouse move.
        #[cfg(feature = "game_client")]
        self.admit_replay_menu_application_metadata();
        // The boot presentation frame describes the pre-load, terrain-less
        // GameLogic instance.  Rebuild it after the worker handoff so WGPU sees
        // the retail map's decoded HeightMapData, lighting, roads, and bounds.
        self.render_pipeline.set_presentation_frame(None);
        self.last_presentation_frame = None;

        if let Some(active_map_name) = result.loaded_map_name.as_ref() {
            if result.replay_requested {
                info!("Loaded startup replay map: {}", active_map_name);
            } else if result.map_requested_from_cli {
                info!("Loaded map from command line: {}", active_map_name);
            } else if result.start_in_menu {
                info!("Loaded startup shell map: {}", active_map_name);
            } else {
                info!("Loaded startup initial-file map: {}", active_map_name);
            }

            // Wave 455: seed presentation env then apply presentation-only heightmap/skybox hints.
            // Windowed menu (hq-4yc1) must still install the C++ ShellMapMD backdrop
            // before GameState::Menu; fail-soft if later GPU setup warns.
            self.ensure_presentation_env_seeded()
                .map_err(anyhow::Error::msg)?;
            Self::apply_heightmap_hint(&mut self.render_pipeline);
            Self::apply_skybox_hint(&mut self.render_pipeline);
            self.ensure_presentation_env_seeded()
                .map_err(anyhow::Error::msg)?;
            Self::sync_render_terrain_visual(
                &mut self.game_logic,
                &mut self.render_pipeline,
                &self.graphics_system,
                &self.application_assets,
                active_map_name.as_str(),
            );
            if let Err(err) = self.reinitialize_minimap_renderer() {
                warn!(
                    "Failed to reinitialize minimap renderer: {err}. Continuing without minimap."
                );
            }
            self.ensure_presentation_env_seeded()
                .map_err(anyhow::Error::msg)?;
            Self::apply_map_lighting(&mut self.graphics_system, &mut self.render_pipeline);
            let startup_camera_defaults = Self::startup_camera_defaults_for(&self.game_logic);
            // Wave 458: prefer pipeline presentation freeze; live GameLogic only if missing.
            let startup_camera_presentation = self
                .render_pipeline
                .presentation_frame()
                .or(self.last_presentation_frame.as_deref());
            // Wave 540/552: prefer presentation fow_shell_bypass when freeze present.
            let in_shell_camera = self.shell_bypass_from_presentation(startup_camera_presentation);
            self.game_logic.session_view.camera.invalidate_constraints();
            (
                self.game_logic.session_view.target,
                self.game_logic.session_view.camera.camera_position,
                self.game_logic.session_view.camera.camera_zoom,
                self.game_logic.session_view.camera.native_camera,
            ) = Self::bootstrap_native_camera_for_loaded_map(
                in_shell_camera,
                self.current_player_id,
                startup_camera_defaults,
                startup_camera_presentation,
            );
            self.game_logic.session_view.camera.camera_pitch_radians = 0.0;
            self.game_logic.session_view.camera.camera_yaw_radians = 0.0;
            #[cfg(feature = "game_client")]
            self.initialize_receiving_replay_controls();
            let (_, render_look) = self
                .game_logic
                .session_view
                .camera
                .native_camera
                .basis()
                .pose(
                    self.game_logic.session_view.target,
                    self.game_logic.session_view.camera.camera_zoom,
                    0.0,
                    0.0,
                );
            self.game_logic.session_view.camera.view_matrix = glam::Mat4::look_at_rh(
                self.game_logic.session_view.camera.camera_position,
                render_look,
                glam::Vec3::Y,
            );
            #[cfg(feature = "game_client")]
            let terrain_warm_started = Instant::now();
            #[cfg(feature = "game_client")]
            if let Err(err) = self.render_pipeline.warm_loaded_terrain(
                &self.game_logic.session_view.camera.view_matrix,
                &self.game_logic.session_view.camera.projection_matrix,
                &self.game_client.snow_render_state(),
                crate::presentation_frame::PresentationTerrainMotion::from_logic(&self.game_logic),
            ) {
                warn!("Shell terrain warmup failed: {err}");
            } else {
                info!(
                    "Shell terrain warmup finished in {:?}",
                    terrain_warm_started.elapsed()
                );
            }
        }

        if result.start_in_menu {
            self.preload_shell_drawable_models()?;
        }

        let fallback_to_menu = result.start_in_menu
            || (result.map_requested_from_cli && result.loaded_map_name.is_none());
        if fallback_to_menu {
            // Menu must not stay in Loading after the worker completed.
            if result.map_requested_from_cli && result.loaded_map_name.is_none() {
                warn!("QuickStart map load failed; falling back to menu startup");
            }
            self.pending_shell_model_prewarm.clear();
            self.last_shell_prewarm_log = None;
            self.shell_prewarm_completion_logged = true;
            self.ui_manager.suspend_for_shell_overlay();
            self.set_runtime_ui_state_projection(Screen::MainMenu);
            let _ = self.startup_target_state.take();
            self.transition_to_state(GameState::Menu)
                .map_err(anyhow::Error::msg)?;
            self.startup_load_state = StartupLoadState::Complete;
            self.last_loading_title_update = None;
            self.update_shell_loading_progress(1.0, Some("Startup complete"))
                .map_err(anyhow::Error::msg)?;
            self.startup_last_reported_progress = 1.0;
            self.startup_last_progress_change_at = Instant::now();
            self.startup_last_stall_warning_at = None;
            self.hide_shell_loading_overlay();
            self.log_startup_health_summary();
            self.window.set_title(SHELL_MENU_WINDOW_TITLE);
            self.window.request_redraw();
            return Ok(());
        }
        let target_state = self.startup_target_state.take();

        if let Some(target_state) = target_state {
            // Apply the post-load state transition immediately so we do not render additional
            // loading/world-only frames after shell/menu resources are already initialized.
            // A CLI/initial-file startup can go straight from Loading to
            // InGame. `host_replace_game_logic` intentionally invalidated the
            // runtime direct Drawable bindings above, so hydrate a frozen
            // frame and its direct client associations before the first
            // redraw. Menu starts remain intentionally unseeded.
            if target_state == GameState::InGame {
                self.seed_presentation_after_match_start()
                    .map_err(anyhow::Error::msg)?;
            }
            self.transition_to_state(target_state)
                .map_err(anyhow::Error::msg)?;
        }
        self.startup_load_state = StartupLoadState::Complete;
        self.last_loading_title_update = None;
        self.update_shell_loading_progress(1.0, Some("Startup complete"))
            .map_err(anyhow::Error::msg)?;
        self.startup_last_reported_progress = 1.0;
        self.startup_last_progress_change_at = Instant::now();
        self.startup_last_stall_warning_at = None;
        self.hide_shell_loading_overlay();
        self.log_startup_health_summary();
        self.window.set_title(SHELL_MENU_WINDOW_TITLE);
        self.window.request_redraw();
        Ok(())
    }

    /// Drop an in-flight boot worker so a shipped `start_game_from_ui` / Menu
    /// release owns the session. The worker's later Complete is ignored.
    pub(super) fn abandon_startup_load_worker(&mut self) {
        if matches!(self.startup_load_state, StartupLoadState::InProgress { .. }) {
            // Dropping this request's owner cancels only its worker. A different
            // engine's startup remains independent, even on the same thread.
            self.startup_load_state = StartupLoadState::Complete;
            let _ = self.startup_target_state.take();
        }
        if self
            .fps_limiter
            .rollback_startup(self.startup_fps_rollback.take())
        {
            self.fps_limiter_last_tick = None;
        }
    }

    /// True when the boot overlay may release to Menu without a shell map.
    pub(super) fn startup_load_should_release_to_menu(&self) -> bool {
        let StartupLoadState::InProgress {
            started_at,
            last_worker_progress,
            ..
        } = &self.startup_load_state
        else {
            return false;
        };
        let wants_menu = self.startup_start_in_menu
            || matches!(self.startup_target_state, Some(GameState::Menu) | None);
        if !wants_menu {
            return false;
        }
        // C++ GameLogic::startNewGame(GAME_SHELL) completes the map before it
        // pushes/shows MainMenu.wnd. Exposing Menu while the worker still owns
        // ShellMapMD paints buttons over an empty black world for many seconds.
        // configured_startup_shell_map disables shell_map_on if the asset is
        // genuinely missing, so that case can still take the timeout below.
        if self.startup_start_in_menu
            && game_engine::common::global_data::read()
                .writable
                .shell_map_on
        {
            return false;
        }
        // Session create is 0.18; with no shell map, this work is optional.
        (*last_worker_progress >= 0.18 && started_at.elapsed() >= Duration::from_secs(8))
            || started_at.elapsed() >= Duration::from_secs(15)
    }

    pub(super) fn update_startup_loading(&mut self) -> Result<()> {
        let mut result: Option<std::result::Result<StartupPreparedLoadResult, String>> = None;
        let mut visual_phase = None::<String>;
        let mut visual_progress = None::<f32>;
        match &mut self.startup_load_state {
            StartupLoadState::Idle | StartupLoadState::Complete => return Ok(()),
            StartupLoadState::InProgress {
                receiver,
                started_at,
                last_worker_progress,
                last_worker_phase,
                last_worker_logged_bucket,
                ..
            } => {
                loop {
                    match receiver.try_recv() {
                        Ok(StartupLoadMessage::Progress { progress, phase }) => {
                            let clamped = progress.clamp(0.0, 0.995);
                            if clamped > *last_worker_progress {
                                *last_worker_progress = clamped;
                            }
                            if last_worker_phase.as_deref() != Some(phase.as_str()) {
                                info!(
                                    "Startup worker phase: {} ({:.0}%)",
                                    phase,
                                    (*last_worker_progress) * 100.0
                                );
                            }
                            let bucket = ((*last_worker_progress * 100.0).floor() as i32)
                                .div_euclid(10)
                                .clamp(0, 10) as u8;
                            if bucket > *last_worker_logged_bucket {
                                debug!(
                                    "Startup worker progress: {:.0}% ({})",
                                    (*last_worker_progress) * 100.0,
                                    phase
                                );
                                *last_worker_logged_bucket = bucket;
                            }
                            *last_worker_phase = Some(phase);
                        }
                        Ok(StartupLoadMessage::ApplyFpsLimit(request)) => {
                            if self.startup_fps_rollback.is_none() {
                                self.startup_fps_rollback = Some(self.fps_limiter);
                            }
                            let resolved = self.fps_limiter.apply_new_game(request.requested);
                            let _ = request.reply.send(resolved);
                        }
                        Ok(StartupLoadMessage::Prepared(complete)) => {
                            info!(
                                "Startup catalogs prepared in {:.2}s; admitting native map",
                                started_at.elapsed().as_secs_f32()
                            );
                            result = Some(complete);
                            break;
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            return Err(anyhow::anyhow!("startup load worker disconnected"));
                        }
                    }
                }

                if result.is_none() {
                    let elapsed = started_at.elapsed().as_secs_f32();
                    let (fallback_phase, fallback_progress) = Self::loading_visual_phase(elapsed);
                    let chosen_progress = (*last_worker_progress).max(fallback_progress);
                    let chosen_phase = last_worker_phase
                        .as_deref()
                        .unwrap_or(fallback_phase)
                        .to_string();
                    visual_phase = Some(chosen_phase);
                    visual_progress = Some(chosen_progress);
                }
            }
        }

        if let (Some(phase), Some(progress)) = (visual_phase, visual_progress) {
            self.update_shell_loading_progress(progress, Some(&phase))
                .map_err(anyhow::Error::msg)?;
            self.observe_startup_progress(progress, &phase)
                .map_err(anyhow::Error::msg)?;
            if self
                .last_loading_title_update
                // Avoid hammering native window-title updates during startup; on macOS these
                // updates can become expensive when issued every frame.
                .map(|last| last.elapsed() >= Duration::from_millis(350))
                .unwrap_or(true)
            {
                self.window.set_title(&format!(
                    "Command & Conquer Generals Zero Hour - Loading {phase} ({:.0}%)",
                    progress * 100.0
                ));
                self.last_loading_title_update = Some(Instant::now());
            }
            self.window.request_redraw();
            return Ok(());
        }

        match result.expect("startup completion result missing") {
            Ok(prepared) => {
                let admitted = self
                    .admit_prepared_startup_map_load(prepared)
                    .and_then(|result| self.finalize_startup_map_load(result));
                match admitted {
                    Ok(()) => {
                        self.startup_fps_rollback = None;
                        info!("Startup shell/game load completed");
                        Ok(())
                    }
                    Err(error) => {
                        if self
                            .fps_limiter
                            .rollback_startup(self.startup_fps_rollback.take())
                        {
                            self.fps_limiter_last_tick = None;
                        }
                        Err(error)
                    }
                }
            }
            Err(err) => {
                if self
                    .fps_limiter
                    .rollback_startup(self.startup_fps_rollback.take())
                {
                    self.fps_limiter_last_tick = None;
                }
                Err(anyhow::anyhow!(err))
            }
        }
    }
}
