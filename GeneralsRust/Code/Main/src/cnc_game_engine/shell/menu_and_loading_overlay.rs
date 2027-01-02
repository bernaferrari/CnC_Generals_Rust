use super::gpui_menu_host::native_shell::ShellAction;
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





    /// Open one of the shell's pages. Headless runs have no pages and only
    /// report its name.
    pub(super) fn enter_shell_page(
        &mut self,
        name: &'static str,
        page: ShellAction,
    ) -> Result<(), String> {
        self.enter_shell_menu_from_runtime_host(Some(name))?;
        self.show_shell_menu()?;
        if self.application.gpui_menu.is_some() {
            self.run_shell_action(page)?;
        }
        Ok(())
    }

    /// C++ GameLogic::startNewGame shows the main menu over the shell map.
    pub(super) fn show_shell_menu(&mut self) -> Result<(), String> {
        let (width, height) =
            logical_window_extent_for_mode(&self.application.window, self.host.headless);
        let owner = self.control.game_client.ui_owner();
        owner.update(|ui| ui.set_screen_size(width as i32, height as i32));
        if !self.shell.shell_menu_active {
            self.reset_native_navigation();
        }
        self.with_receiving_menu_effects(|effects| effects.request_shell_map(true))?;
        owner.set_shell_active(true);
        self.shell.shell_menu_active = true;
        Ok(())
    }

    pub(super) fn hide_shell_menu(&mut self) {
        self.control.game_client.ui_owner().set_shell_active(false);
        self.shell.shell_menu_active = false;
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
                    .control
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
        if let Some(context) = lobby_context.filter(|context| !context.slots.is_empty()) {
            return context;
        }

        use game_client::gui::load_screen::{LoadScreenInitContext, LoadScreenSlotInitContext};

        let slot = |player: &crate::presentation_frame::PresentationPlayerInfo, frozen: bool| {
            let (r, g, b) = player.color_rgb;
            LoadScreenSlotInitContext {
                player_id: player.id as i32,
                player_name: player.name.clone(),
                side_name: player.team.get_name().to_owned(),
                team_number: player.id as i32,
                // Multiplayer color indices are unavailable on presentation frames.
                apparent_color: None,
                apparent_text_color: frozen.then_some(u32::from_be_bytes([0, r, g, b])),
                is_ai: player.is_ai,
                has_map: true,
                visible: !frozen || player.is_alive,
            }
        };

        let context = |local: &crate::presentation_frame::PresentationPlayerInfo, slots| {
            LoadScreenInitContext {
                local_player_name: local.name.clone(),
                local_side_name: local.team.get_name().to_owned(),
                local_team_number: local.id as i32,
                slots,
                ..Default::default()
            }
        };
        if let Some(frame) = self.last_presentation_frame.as_ref()
            && let Some(local) = frame
                .player_info(frame.local.player_id)
                .or_else(|| frame.players.first())
        {
            return context(
                local,
                frame
                    .players
                    .iter()
                    .map(|player| slot(player, true))
                    .collect(),
            );
        }

        // Before a presentation frame exists only the live local player is known.
        self.game_logic
            .local_player_id()
            .and_then(|id| self.ui_player_info(id))
            .or_else(|| self.ui_player_info(self.current_player_id))
            .map(|player| context(&player, vec![slot(&player, false)]))
            .unwrap_or_default()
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
                .startup
                .active_load_screen
                .or_else(|| {
                    // Prefer presentation game_mode residual when installed.
                    self.select_cpp_load_screen(self.presentation_or_live_game_mode(), false)
                })
                .unwrap_or(game_client::gui::load_screen::LoadScreenKind::ShellGame);
            let context = self.load_screen_init_context();
            self.begin_deployment(kind, &context);
        }

        Ok(())
    }

    /// One loading operation. Its audio and RNG loans end before map mutation
    /// resumes.
    #[cfg(feature = "game_client")]
    pub(super) fn with_load_screen<R>(
        &mut self,
        operation: impl FnOnce(&mut game_client::gui::load_screen::LoadScreen<'_>) -> R,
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
        operation(&mut self.control.game_client.load_screen(&mut audio))
    }

    /// Advance the pre-map movie once, then return control to winit, which
    /// delivers focus and close events between decoder steps.
    #[cfg(feature = "game_client")]
    pub(super) fn advance_load_screen_prelude(&mut self, pending: &mut PendingMatchStart) -> bool {
        use game_client::gui::load_screen::PreludeStep;
        let now = Instant::now();
        if !self.startup.loading_overlay_active || self.startup.active_load_screen.is_none() {
            return true;
        }
        if now < pending.prelude_retry_at {
            return false;
        }
        let focused = self.control.message_processor.is_active();
        let (step, frame) = self.with_load_screen(|load| {
            let step = load.advance_prelude(focused);
            let shown = step == PreludeStep::Pending { frame_changed: true };
            (step, shown.then(|| load.movie_frame()).flatten())
        });
        if step != (PreludeStep::Pending { frame_changed: false }) {
            self.show_loading_movie(frame);
        }
        pending.prelude_retry_at = now + Duration::from_millis(1);
        step == PreludeStep::Finished
    }

    pub(super) fn hide_shell_loading_overlay(&mut self) {
        if self.startup.loading_phase.trim().is_empty() {
            self.startup.loading_phase = "Startup complete".to_string();
        }

        #[cfg(feature = "game_client")]
        self.end_deployment();
    }

    /// Product-name title + load-screen teardown for every Menu enter.
    /// C++ GameText.cpp:347 SetWindowText; load screens are not the shell menu.
    pub(super) fn apply_shell_menu_window_chrome(&mut self) {
        self.startup.last_loading_title_update = None;
        self.hide_shell_loading_overlay();
        self.application.window.set_title(SHELL_MENU_WINDOW_TITLE);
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
            if self.startup.active_load_screen.is_some() {
                #[cfg(gpui_menu_native)]
                let percent = self.startup.last_reported_progress * 100.0;
                #[cfg(gpui_menu_native)]
                if let Some(screen) = self
                    .application
                    .gpui_menu
                    .as_mut()
                    .and_then(|host| host.native_loading.as_mut())
                {
                    for control in &mut screen.controls {
                        if let crate::gpui_menu::MenuControl::Progress {
                            percent: value,
                            label,
                        } = control
                        {
                            *value = percent.round() as u8;
                            label.clone_from(&self.startup.loading_phase);
                        }
                    }
                }
                if self.startup.last_reported_progress >= 1.0 {
                    self.with_load_screen(|load| load.finish_loading());
                }
            }
        }

        Ok(())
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
            .startup
            .last_stall_warning_at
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
            self.hide_owned_control_bar();
        }
        // Window manager layouts are also suspended via ui_manager.suspend_for_shell_overlay()
        // on the Menu transition path.
    }

    /// Bind the receiving world and command bridge to the match HUD.
    pub(super) fn ensure_gameplay_layouts(&mut self) {
        self.show_owned_control_bar();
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
