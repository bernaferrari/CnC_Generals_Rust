impl CnCGameEngine {
    pub(super) fn showing_rewind(&self) -> bool {
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        { self.rewind.showing() }
        #[cfg(not(all(feature = "game_client", not(target_arch = "wasm32"))))]
        { false }
    }

    /// Both simulation drivers must submit live or replayed orders before
    /// advancing the same logic tick.
    pub(super) fn issue_tick_orders(&mut self) {
        if !self.showing_rewind() {
            self.issue_ready_orders();
            self.issue_repeat_training();
        }
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        self.rewind_orders();
    }


    pub fn update_with_timing(&mut self, timing: &FrameTiming) -> Result<(), String> {
        if self.golden_logic_frozen() {
            return Ok(());
        }
        if matches!(self.transition.current_state, GameState::Menu | GameState::Loading) {
            // C++ shell/loading progression is driven by the engine's fixed update cadence, not
            // by renderer timing. WW3D timing can remain effectively stuck during startup/menu
            // and starve shell scripts/model streaming if we trust it here.
            self.update_with_frame_clock()?;
            return Ok(());
        }
        let dt = self.apply_frame_timing(*timing);
        self.update_internal(dt)?;
        self.finish_display_after_update()?;
        Ok(())
    }

    /// Advance simulation using the internal fallback clock (no WW3D timing).
    pub fn update_with_frame_clock(&mut self) -> Result<(), String> {
        const SHELL_MENU_STEP: Duration = Duration::from_nanos(33_333_333);
        if self.golden_logic_frozen() {
            return Ok(());
        }

        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.shell.menu_loading_last_tick);
        self.shell.menu_loading_last_tick = now;
        self.shell.menu_loading_tick_accumulator =
            (self.shell.menu_loading_tick_accumulator + elapsed).min(Duration::from_millis(250));

        if self.shell.menu_loading_tick_accumulator < SHELL_MENU_STEP {
            self.finish_display_after_update()?;
            return Ok(());
        }
        // C++ GameClient/TransitionHandler update once per logic frame (~30Hz).
        // A 220ms–1.4s Menu stall used to consume only one 33ms step, so
        // Difficulty FLASH never reached Easy unhide. Drain a bounded catch-up.
        let mut steps = 0u32;
        let catchup_started = Instant::now();
        while self.shell.menu_loading_tick_accumulator >= SHELL_MENU_STEP && steps < 8 {
            if self.golden_remaining_logic_steps() == Some(0) {
                break;
            }
            // One slow shell step must not be repeated eight times in the same
            // present. That catch-up used to turn a ~100ms tick into a ~900ms
            // update and the next frame then caught up again.
            if steps > 0 && catchup_started.elapsed() > Duration::from_millis(12) {
                break;
            }
            self.shell.menu_loading_tick_accumulator -= SHELL_MENU_STEP;
            steps += 1;
            let clock_timing = self.clock.frame_clock.advance_fixed(SHELL_MENU_STEP);
            let timing = Self::to_engine_timing(clock_timing, Instant::now());
            let dt = self.apply_frame_timing(timing);
            self.update_internal(dt)?;
            // Each actual catch-up update completes its Client continuation
            // before the next update, preserving every scheduled logic step.
            self.finish_display_after_update()?;
        }
        Ok(())
    }

    pub fn update(&mut self, dt: f32) -> Result<(), String> {
        let delta = Duration::from_secs_f32(dt.max(0.0));
        let clock_timing = self.clock.frame_clock.advance_fixed(delta);
        let timing = Self::to_engine_timing(clock_timing, Instant::now());
        let adjusted_dt = self.apply_frame_timing(timing);
        self.update_internal(adjusted_dt)?;
        self.finish_display_after_update()?;
        Ok(())
    }

    pub(super) fn finish_display_after_update(&mut self) -> Result<(), String> {
        // The camera continuation is serializable only after the Client shell
        // is consumed, including updates for which no GPU draw is requested.
        self.complete_native_display_step()?;
        self.tick_autosave();
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        self.tick_rewind();
        Ok(())
    }

    pub(super) fn apply_frame_timing(&mut self, timing: FrameTiming) -> f32 {
        if matches!(self.transition.current_state, GameState::Menu | GameState::Loading) {
            // Shell/loading frame cadence is managed by update_with_frame_clock() and event-loop
            // pacing. Running gameplay script FPS spin-waits here can stall the UI thread.
            self.clock.fps_limiter_last_tick = None;
        } else {
            self.apply_script_frame_limit();
        }
        self.record_frame_timing(timing)
    }

    pub(super) fn record_frame_timing(&mut self, timing: FrameTiming) -> f32 {
        NetworkClock::override_with_duration(timing.total_time);
        let dt = timing.delta_seconds().max(0.0);
        self.clock.last_frame_timing = Some(timing);
        let incoming_frame = timing.frame_number as u32;
        self.clock.frame_counter = if incoming_frame > self.clock.frame_counter {
            incoming_frame
        } else {
            self.clock.frame_counter.saturating_add(1)
        };
        if timing.fps > 0.0 {
            self.clock.fps = timing.fps;
        } else if dt > 0.0 {
            self.clock.fps = 1.0 / dt;
        }
        dt
    }

    /// Get current game state
    pub fn get_state(&self) -> GameState {
        self.transition.current_state
    }

    /// Request state transition - will be applied at next update cycle
    /// Matches C++ GameEngine::setQuitting() pattern for deferred state changes
    pub fn request_state_change(&mut self, new_state: GameState) {
        if new_state == self.transition.current_state || self.transition.pending_state == Some(new_state) {
            return;
        }

        info!(
            "State transition requested: {:?} -> {:?}",
            self.transition.current_state, new_state
        );
        self.transition.pending_state = Some(new_state);
    }

    pub fn is_state_change_pending(&self, state: GameState) -> bool {
        self.transition.pending_state == Some(state)
    }

    /// Process pending state transitions
    /// Called at beginning of update cycle to handle state changes
    pub(super) fn process_state_transitions(&mut self) -> Result<(), String> {
        if let Some(new_state) = self.transition.pending_state.take() {
            self.transition_to_state(new_state)?;
        }
        Ok(())
    }

    /// Execute state transition with proper setup/cleanup
    /// Matches C++ GameEngine reset() and initialization patterns
    /// Via `host_transition_to_state`.
    pub(super) fn transition_to_state(&mut self, new_state: GameState) -> Result<(), String> {
        // Thin wrapper — residual via host helper.
        self.host_transition_to_state(new_state)?;
        Ok(())
    }

    /// Execute state transition with proper setup/cleanup
    /// Matches C++ GameEngine reset() and initialization patterns
    pub(super) fn host_transition_to_state(&mut self, new_state: GameState) -> Result<(), String> {
        self.host_transition_with_load_setup(new_state, |engine| {
            engine.ensure_shell_loading_overlay()?;
            engine.update_shell_loading_progress(0.0, Some("Loading assets..."))
        })
    }

    /// The receiving roster installs its loading screen after the outgoing world resets.
    pub(super) fn enter_loading_without_screen(&mut self, phase: &str) -> Result<(), String> {
        self.host_transition_with_load_setup(GameState::Loading, |engine| {
            if engine.transition.current_state != GameState::Loading {
                engine.hide_shell_loading_overlay();
            }
            engine.update_shell_loading_progress(0.0, Some(phase))
        })
    }

    fn host_transition_with_load_setup(
        &mut self,
        new_state: GameState,
        setup_loading: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        if new_state == GameState::Exiting {
            self.abandon_startup_load_worker();
        }
        // Host residual helper.
        let old_state = self.transition.current_state;

        info!("State transition: {:?} -> {:?}", old_state, new_state);

        // Exit current state
        match old_state {
            GameState::Menu => {
                debug!("Exiting Menu state");
                // C++ GameLogic::startNewGame GAME_SHELL (GameLogic.cpp:2195-2203)
                // never hideShell / MainMenuShutdown. Menu→Menu after shell-map
                // apply must keep MainMenu.wnd.
                if new_state != GameState::Menu {
                    #[cfg(feature = "game_client")]
                    {
                        self.host.campaign_map_override = None;
                    }
                    self.hide_shell_menu()?;
                }
            }
            GameState::Loading => {
                debug!("Exiting Loading state");
                self.hide_shell_loading_overlay();
            }
            GameState::InGame => {
                debug!("Exiting InGame state");
                // Could pause audio, save state, etc.
            }
            GameState::Paused => {
                debug!("Exiting Paused state");
            }
            GameState::Victory | GameState::Defeat => {
                debug!("Exiting end-of-match screen state");
            }
            GameState::Exiting => {
                debug!("Already exiting");
            }
            GameState::Initializing => {}
        }

        // Enter new state
        match new_state {
            GameState::Menu => {
                info!("Entering Menu state — transition_to_state start");
                // Latch Menu *before* show_shell_menu so status/control can observe
                // Menu even if MainMenu.wnd init / map-cache work is slow. Without
                // this, a hang inside MainMenuInit leaves state stuck at Loading and
                // windowed inject never runs.
                self.transition.current_state = GameState::Menu;
                // C++ GameText.cpp SetWindowText(ApplicationHWnd) uses the product
                // name. Boot writes "Loading {phase} (92%)" from update_startup_loading;
                // timeout Loading→Menu never reached host_finalize_startup_map_load,
                // so the load-screen title and ShellGame overlay stayed up.
                self.apply_shell_menu_window_chrome();
                // C++ shell menus keep the shell map simulation alive behind the UI.
                self.host_set_paused(false);
                self.shell.active_menu_shell_hook = None;
                info!("Menu transition: calling hide_gameplay_layouts");
                self.hide_gameplay_layouts();
                self.control.ui_manager.suspend_for_shell_overlay();
                self.set_runtime_ui_state_projection(Screen::MainMenu);
                info!("Menu transition: calling prime_subsystems_before_menu_transition");
                self.prime_subsystems_before_menu_transition()?;
                if self.is_quitting() {
                    return Ok(());
                }
                self.show_shell_menu()?;
                info!("Menu transition: prime_subsystems done. transition_to_state complete.");
                self.shell.last_slow_menu_tick_log = None;
            }
            GameState::Loading => {
                info!("Entering Loading state");
                setup_loading(self)?;
                self.control.ui_manager.suspend_for_shell_overlay();
                self.set_runtime_ui_state_projection(Screen::Loading);
                self.shell.last_slow_menu_tick_log = None;
            }
            GameState::InGame => {
                info!("Entering InGame state");
                self.outcome.ingame_entered_at = Some(Instant::now());
                self.host_set_paused(false);
                #[cfg(feature = "game_client")]
                {
                    if let Err(error) = self.with_receiving_menu_shell(|shell, effects| {
                        shell.hide_with_effects(true, effects);
                        shell.set_shell_active(false);
                    }) {
                        log::warn!("receiving Shell hide failed: {error}");
                    }
                    self.control.game_client
                        .window_manager_owner()
                        .with_manager(|manager| {
                            for name in [
                                "SkirmishGameOptionsMenu.wnd:SkirmishGameOptionsMenuParent",
                                "MainMenu.wnd:MainMenuParent",
                            ] {
                                if let Some(window) = manager.find_window_by_name(name) {
                                    let _ = manager.hide_window(&window, true);
                                }
                            }
                        });
                    self.shell.shell_menu_active = false;
                }
                self.ensure_gameplay_layouts();
                self.control.ui_manager
                    .transition_to_screen(crate::ui::Screen::GameHUD);
                self.set_runtime_ui_state_projection(Screen::GameHUD);
                self.host.ui_screen_override = None;
            }
            GameState::Paused => {
                info!("Entering Paused state");
                // Freeze game logic, show pause menu
                self.host_set_paused(true);
                self.control.ui_manager
                    .transition_to_screen(crate::ui::Screen::PauseMenu);
                self.set_runtime_ui_state_projection(Screen::PauseMenu);
            }
            GameState::Exiting => {
                info!("Entering Exiting state - beginning shutdown");
            }
            GameState::Victory => {
                info!("Entering Victory state - match won");
                self.host_set_paused(true);
                if self.control.ui_manager.current_screen() != Some(crate::ui::Screen::Victory) {
                    self.control.ui_manager
                        .show_match_result(true, self.current_player_id);
                }
                self.set_runtime_ui_state_projection(Screen::Victory);
            }
            GameState::Defeat => {
                info!("Entering Defeat state - match lost");
                self.host_set_paused(true);
                if self.control.ui_manager.current_screen() != Some(crate::ui::Screen::Victory) {
                    self.control.ui_manager
                        .show_match_result(false, self.current_player_id);
                }
                self.set_runtime_ui_state_projection(Screen::Victory);
            }
            GameState::Initializing => {
                info!("Entering Initializing state");
            }
        }

        self.transition.current_state = new_state;
        if matches!(new_state, GameState::Menu | GameState::Loading) {
            self.shell.menu_loading_tick_accumulator = Duration::ZERO;
            self.shell.menu_loading_last_tick = Instant::now();
        }
        if new_state == GameState::Menu {
            self.shell.menu_enter_frame = Some(self.current_startup_logic_frame());
            self.shell.last_shell_prewarm_log = None;
            self.shell.shell_prewarm_completion_logged = false;
        } else {
            self.shell.menu_enter_frame = None;
            self.shell.shell_ui_enqueued_frame = None;
            self.shell.active_menu_shell_hook = None;
            self.shell.last_shell_prewarm_log = None;
            self.shell.shell_prewarm_completion_logged = false;
        }
        Ok(())
    }

    /// Check if engine should quit
    /// Matches C++ GameEngine::isQuitting()
    pub fn is_quitting(&self) -> bool {
        self.transition.current_state == GameState::Exiting
    }

    pub(super) fn network_frame_data_ready_gate(
        &mut self,
        multiplayer_session_active: bool,
    ) -> Option<bool> {
        if !multiplayer_session_active {
            // C++ startup leaves `TheNetwork` unset until a live multiplayer session exists.
            return None;
        }

        let has_network_backend = crate::network::has_active_network_interface();
        if !has_network_backend {
            return None;
        }

        let frame_ready = crate::network::active_session_frame_data_ready().unwrap_or(true);

        let manager = &mut self.application.subsystem_manager;
        if manager.get::<NetworkSubsystem>().is_none() {
            let mut network = NetworkSubsystem::new();
            if let Err(err) = <NetworkSubsystem as SubsystemInterface>::init(&mut network) {
                warn!(
                    "Failed to lazily initialize the network subsystem during multiplayer gating: {}",
                    err
                );
                return Some(false);
            }
            let _ = manager.add_subsystem(network);
        }

        if let Some(network) = manager.get_mut::<NetworkSubsystem>() {
            network.set_session_state(true, frame_ready);
            Some(network.is_frame_data_ready())
        } else {
            Some(frame_ready)
        }
    }

    pub(super) fn should_update_game_logic_frame(
        game_paused: bool,
        network_frame_data_ready: Option<bool>,
    ) -> bool {
        match network_frame_data_ready {
            Some(frame_ready) => frame_ready,
            None => !game_paused,
        }
    }

    pub(super) fn update_runtime_subsystems(&mut self, dt: f32) -> Result<(), String> {
        // Both logic and presentation have queued their world cues. Probe
        // once per mixer update, before lending the world to the input phase.
        if let Some(audio) = self.application.subsystem_manager.get_mut::<crate::subsystem_manager::AudioManagerSubsystem>() {
            audio.capture_acoustics(&self.game_logic);
        }
        #[cfg(feature = "game_client")]
        {
            let timing = self.clock.last_frame_timing;
            let mut resume = None;
            loop {
                let facts = self.receiving_menu_world_facts();
                let (progress, steps, rank_action) =
                    self.with_receiving_client_translation(|client, phases, manager| {
                        manager.update_all_receiving_client(
                            dt,
                            timing.as_ref(),
                            client,
                            facts,
                            resume.take(),
                            phases,
                        )
                    })?;
                if let Some(action) = rank_action {
                    self.apply_receiving_rank_science_action(action)?;
                }
                match progress {
                    Ok(crate::subsystem_manager::ReceivingClientUpdateProgress::HostBoundary(
                        cursor,
                    )) => {
                        for step in steps {
                            step.complete(self)?;
                        }
                        let reset = self.complete_receiving_menu_host_requests()?;
                        if self.is_quitting() {
                            break;
                        }
                        resume = Some(if reset {
                            cursor.after_world_reset()
                        } else {
                            cursor
                        });
                    }
                    Ok(crate::subsystem_manager::ReceivingClientUpdateProgress::Complete(
                        messages,
                    )) => {
                        self.game_logic.timing.replay_pending.receive_client_messages(messages);
                        for step in steps {
                            step.complete(self)?;
                        }
                        break;
                    }
                    Err(error) => return Err(error.to_string()),
                }
            }
        }
        #[cfg(not(feature = "game_client"))]
        {
            if let Some(timing) = self.last_frame_timing {
                if let Err(error) = self
                    .subsystem_manager
                    .update_all_with_timing(&timing, &mut self.game_logic.session_view.audio_random)
                {
                    error!("Error updating subsystems: {error}");
                }
            } else if let Err(error) = self
                .subsystem_manager
                .update_all(dt, &mut self.game_logic.session_view.audio_random)
            {
                error!("Error updating subsystems: {error}");
            }
        }
        Ok(())
    }

    pub(super) fn prime_subsystems_before_menu_transition(&mut self) -> Result<(), String> {
        let started = Instant::now();
        let mut max_step = Duration::ZERO;
        let mut steps = 0usize;

        // Particle-slot init can fail during boot; Menu message translation still
        // requires a receiving InGameUI. Install a default shell UI if missing.
        #[cfg(feature = "game_client")]
        if self.control.game_client.in_game_ui_subsystem().is_none() {
            self.control.game_client.set_in_game_ui_subsystem(
                game_client::core::subsystems::InGameUISubsystem::default(),
            );
        }

        // Keep warmup bounded. This should absorb one-time startup work, not become a new stall.
        while steps < 2 && started.elapsed() < Duration::from_millis(900) {
            let step_started = Instant::now();
            self.update_runtime_subsystems(0.0)?;
            let elapsed = step_started.elapsed();
            max_step = max_step.max(elapsed);
            steps += 1;

            if elapsed < Duration::from_millis(50) {
                break;
            }
        }

        info!(
            "Shell subsystem warmup before menu: steps={} elapsed={:?} max_step={:?}",
            steps,
            started.elapsed(),
            max_step
        );
        Ok(())
    }

    pub(super) fn update_internal(&mut self, dt: f32) -> Result<(), String> {
        let dt = dt.max(0.);
        let Some(visual_dt) = self.prepare_game_tick(dt)? else { return Ok(()) };
        self.update_game_tick(dt, visual_dt)
    }

    /// Host commands (including save, pause and restart) are translated while
    /// the real world is present, before either executor takes its next step.
    pub(super) fn prepare_game_tick(&mut self, dt: f32) -> Result<Option<f32>, String> {
        self.host.update_timings = (self.host.active && !self.host.headless)
            .then(super::runtime::RuntimeUpdateTimings::default);
        // Process any pending state transitions first
        self.process_state_transitions()?;

        // Early exit if we're shutting down
        if self.is_quitting() {
            return Ok(None);
        }

        let visual_dt = dt * self.presentation_or_boot_visual_speed().max(0.0);
        #[cfg(gpui_menu_native)]
        {
            self.tick_native_credits()?;
            self.tick_native_score()?;
            if self.transition.current_state == GameState::Menu && self.application.gpui_menu.is_some() {
                self.tick_lan()?;
            }
        }

        // Diagnostic: log first few Menu update_internal calls
        if matches!(self.transition.current_state, GameState::Menu) && self.shell.menu_world_frames_rendered < 5 {
            debug!(
                "update_internal: Menu state, about to call update_runtime_subsystems (menu_frame={})",
                self.shell.menu_world_frames_rendered
            );
        }
        // C++ parity: radar/audio/client/message/network/cd updates happen each frame.
        self.update_runtime_subsystems(dt)?;
        if self.is_quitting() {
            return Ok(None);
        }
        // A Control Bar click belongs to the world visible when the click was
        // made.  Drain it before a same-frame PopupSaveLoad request can swap
        // the authoritative world underneath it.
        #[cfg(feature = "game_client")]
        self.host_tick_control_bar_bridge();
        // OptionsMenu owns its retail checkbox WND; Main owns the live camera
        // input path. Drain preference updates after the callback unwinds and
        // before state-specific camera work observes them.
        #[cfg(feature = "game_client")]
        self.host_tick_options_bridge();
        // `ControlBar.wnd:LeftHUD` is also part of the retail Control Bar.
        // Its WND callback queues typed geometry/provenance, while Main owns
        // the WGPU minimap/FOW conversion and the authoritative world order.
        #[cfg(feature = "game_client")]
        self.host_tick_minimap_bridge();
        // PopupSaveLoad owns the retail WND sequence, but Main owns the only
        // Rust snapshot world.  Drain requests after input/UI callbacks have
        // unwound, before the frame's state-specific work observes a load.
        #[cfg(feature = "game_client")]
        self.host_tick_popup_save_load_bridge();
        // C++ `ToggleQuitMenu` owns the visible WND, while Main owns the only
        // offline simulation.  Reconcile after popup callbacks have unwound so
        // a real QuitMenu ButtonReturn/Exit/Restart cannot leave host time
        // paused (or running) independently of the rendered WND.
        #[cfg(feature = "game_client")]
        self.host_tick_quit_menu_bridge()?;
        // C++ ScriptEngine.cpp:5514-5518 appends MSG_CLEAR_GAME_DATA when the
        // end-game timer expires. QuitMenu Exit uses the same message. Consume
        // it here so scripted VICTORY/DEFEAT actually ends the live match even
        // when QuitMenu is not the poster.
        self.host_consume_dispatch_messages();
        if self.host_consume_clear_game_data()? {
            return Ok(None);
        }
        if self.transition.current_state == GameState::InGame && self.game_logic.game_mode() == GameMode::None
        {
            // C++ GameLogic::update does not run a GAME_NONE world. A failed
            // synchronous replay header can leave the native shell/score layout
            // visible while the host was previously InGame. Keep the client
            // phase alive without a second reset or fabricated world.
            if let Err(error) = self.host_tick_menu_client(visual_dt, dt) {
                error!("Native shell simulation failed: {error}");
                return Err(error);
            }
            return Ok(None);
        }
        if matches!(self.transition.current_state, GameState::Menu) && self.shell.menu_world_frames_rendered < 5 {
            debug!(
                "update_internal: Menu state, update_runtime_subsystems done, entering state match"
            );
        }
        // State-based update logic - matches C++ GameEngine::update() conditional updates
        match self.transition.current_state {
            GameState::Menu => {
                // First-run C++ hides the dropdown until CHAR/mouse. If the
                // player is staring at terrain with no chrome, reveal after
                // ~1.5s so Single Player / Skirmish become visible.
                #[cfg(feature = "game_client")]
                if self.shell.menu_world_frames_rendered == 45 {
                    let _ = self.with_receiving_menu_effects(|effects| {
                        game_client::gui::reveal_main_menu_first_input_like_cpp(effects)
                    });
                }
                // Menu client residual via host helper.
                match self.host_tick_menu_client(visual_dt, dt) {
                    Ok(true) => return Ok(None),
                    Ok(false) => {}
                    Err(error) => {
                        error!("Native shell simulation failed: {error}");
                        return Err(error);
                    }
                }
                return Ok(None);
            }
            GameState::Loading => {
                #[cfg(all(feature = "network", feature = "game_client"))]
                if let Some(session) = self.live_multiplayer.as_mut()
                    && session.is_waiting_for_players()
                {
                    return match session.poll_loading() {
                        Ok(false) => Ok(()),
                        Ok(true) => self.transition_to_state(GameState::InGame),
                        Err(error) => self.leave_lan_game(error),
                    }.map(|()| None);
                }
                // Loading client residual via host helper.
                if let Err(err) = self.host_tick_loading_client() {
                    error!("Startup loading failed: {}", err);
                    return Err(err.to_string());
                }
                return Ok(None);
            }
            GameState::Paused => {
                // Paused client residual via host helper.
                self.host_tick_paused_client(visual_dt, dt);
                return Ok(None);
            }
            GameState::InGame => {
                // Full update - continue below
            }
            GameState::Exiting => {
                // Exiting: no updates needed
                return Ok(None);
            }
            GameState::Victory | GameState::Defeat => {
                // Endgame client residual via host helper.
                self.host_tick_endgame_client(visual_dt, dt);
                return Ok(None);
            }
            GameState::Initializing => {
                return Ok(None);
            }
        }

        Ok(Some(visual_dt))
    }

    pub(super) fn planning_frozen(&self) -> bool {
        // A planning pause keeps the command/UI path live, freezing only offline steps.
            #[cfg(gpui_menu_native)]
            let planning = self.live_multiplayer.is_none()
                && self.replay.seek_target.is_none()
                && self.application.gpui_menu.as_ref().is_some_and(|h| {
                    h.hud_enabled && (h.freeze || h.fork_prompt)
                        && (h.modern_camera || self.presentation_or_boot_in_replay_game())
                });
            #[cfg(not(gpui_menu_native))]
            let planning = false;
        #[cfg(all(feature = "game_client", not(target_arch = "wasm32")))]
        let planning = planning || self.rewind_holds();
        planning
    }

    /// Write this side's view of the world, one line per object, so that the
    /// files of two players can be compared to find what differed first.
    #[cfg(all(feature = "network", feature = "game_client"))]
    fn record_mismatch(&self, slot: u8) -> String {
        let mut reason = "The players' games no longer match, so the match was stopped.".to_owned();
        let path = std::path::Path::new("crashes")
            .join(format!("mismatch-player{slot}-frame{}.txt", self.game_logic.timing.frame));
        let written = std::fs::create_dir_all("crashes")
            .and_then(|()| std::fs::write(&path, self.game_logic.mismatch_report()));
        match written {
            Ok(()) => reason.push_str(&format!(" Details: {}", path.display())),
            Err(error) => warn!("Could not write {}: {error}", path.display()),
        }
        reason
    }

    fn update_game_tick(&mut self, dt: f32, visual_dt: f32) -> Result<(), String> {
        // Full update cycle for InGame state (matches C++ GameEngine::update())
        if self.live_multiplayer.is_some() {
            let mut incoming_chat = Vec::new();
            let mut executed_frame = None;
            let mut out_of_sync_now = false;
            let mut local_slot = 0u8;
            if let Some(session) = self.live_multiplayer.as_mut() {
                if let Err(err) = session.poll() {
                    warn!("Live multiplayer poll error: {err}");
                }
                local_slot = session.local_player_id();
                incoming_chat = session.drain_incoming_chat();
                executed_frame = session.pop_executed_frame();
                out_of_sync_now = session.is_out_of_sync();
            }
            for line in incoming_chat {
                let sender_name = self
                    .game_logic
                    .get_player(u32::from(line.sender_id))
                    .map(|p| p.name.clone())
                    .unwrap_or_else(|| format!("Player {}", line.sender_id));
                // C++ ConnectionManager.cpp:599-612: DisconnectChat routes to
                // TheDisconnectMenu->showChat, never to the in-game chat panel.
                if line.is_disconnect {
                    let formatted = format!("[{sender_name}] {}", line.message);
                    #[cfg(feature = "game_client")]
                    self.control.game_client.show_disconnect_chat(&formatted);
                    #[cfg(not(feature = "game_client"))]
                    let _ = formatted;
                    continue;
                }
                // C++ ConnectionManager.cpp:639-652: enforce target_mask,
                // observer visibility, and mute flags before displaying chat.
                #[cfg(feature = "game_client")]
                let (local_is_observer, sender_is_observer, sender_is_muted) = {
                    let lan = self.control.game_client.lan_setup();
                    let guard = crate::lock_or_recover(&lan);
                    let info = guard.game_info();
                    let local_obs = info
                        .get_slot(usize::from(local_slot))
                        .is_some_and(|s| s.is_observer());
                    let sender_slot = info.get_slot(usize::from(line.sender_id));
                    let sender_obs = sender_slot.is_some_and(|s| s.is_observer());
                    let sender_muted = sender_slot.is_some_and(|s| s.is_muted());
                    (local_obs, sender_obs, sender_muted)
                };
                #[cfg(not(feature = "game_client"))]
                let (local_is_observer, sender_is_observer, sender_is_muted) = (false, false, false);
                if !crate::live_multiplayer::should_display_incoming_chat(
                    local_slot,
                    local_is_observer,
                    sender_is_observer,
                    sender_is_muted,
                    line.target_mask,
                ) {
                    continue;
                }
                let target = if line.target_mask == 0xFF {
                    crate::ui::ChatTarget::All
                } else {
                    crate::ui::ChatTarget::Allies
                };
                self.control.chat_panel
                    .add_player_message(&sender_name, &line.message, target);
                self.host_push_info_message(&format!("{sender_name}: {}", line.message));
            }
            #[cfg(all(feature = "network", feature = "game_client"))]
            if out_of_sync_now {
                // Two worlds that disagree never agree again: anything played
                // from here on would be a different match on each computer.
                let reason = self.record_mismatch(local_slot);
                return self.leave_lan_game(reason);
            }
            if let Some(exec_frame) = executed_frame {
                // Inject synchronized peer commands directly into GameLogic's
                // command queue (bypassing host_queue_command so they are not
                // re-broadcast over UDP).
                for command in exec_frame.commands {
                    let _ = self.game_logic.apply_command_pipeline_op(
                        crate::game_logic::CommandPipelineOp::Queue { command },
                    );
                }
                for slot in exec_frame.destroy_players {
                    let _ = self.game_logic.apply_command_pipeline_op(
                        crate::game_logic::CommandPipelineOp::Queue {
                            command: crate::command_system::GameCommand {
                                command_type: crate::command_system::CommandType::SelfDestruct {
                                    transfer_to_ally: false,
                                },
                                player_id: u32::from(slot),
                                command_id: 0,
                                timestamp: std::time::SystemTime::UNIX_EPOCH,
                                selected_units: Vec::new(),
                                modifier_keys: crate::command_system::ModifierKeys::default(),
                            },
                        },
                    );
                }
                // Advance exactly one deterministic fixed logic frame matching
                // the executed network frame.
                let fixed_dt = game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
                if let Err(error) = self.host_run_ingame_logic_presentation_frame(fixed_dt) {
                    error!("Native simulation/presentation could not be published: {error}");
                    return Err(error);
                }
                let crc = self.game_logic.logic_crc();
                if let Some(session) = self.live_multiplayer.as_mut() {
                    if let Err(err) = session.submit_logic_crc_if_due(exec_frame.frame, crc) {
                        warn!("Failed to broadcast live multiplayer LogicCRC: {err}");
                    }
                    if let Err(err) = session.seal_future_frame(exec_frame.frame) {
                        warn!("Failed to seal future multiplayer frame: {err}");
                    }
                }
            }
        } else {
            // C++ parity gate:
            //   (Network == NULL && !isGamePaused()) || (Network && Network->isFrameDataReady()).
            let network_frame_data_ready =
                self.network_frame_data_ready_gate(self.host_is_in_multiplayer_game());
            if self.clock.frame_counter.is_multiple_of(30) {
                info!(
                    "ingame_logic_gate paused={} gl_paused={} net={:?} dt={:.4} logic_frame={} pres_frame={}",
                    self.pause.game_paused,
                    self.game_logic.is_paused(),
                    network_frame_data_ready,
                    dt,
                    // Fail-closed: boot residual frame, no live dual-read.
                    self.presentation_or_boot_logic_frame(),
                    self.last_presentation_frame
                        .as_ref()
                        .map(|p| p.frame.0)
                        .unwrap_or(u32::MAX),
                );
            }

            if !self.planning_frozen() && Self::should_update_game_logic_frame(self.pause.game_paused, network_frame_data_ready) {
                self.issue_tick_orders();
                // Host InGame logic+shadow+presentation residual via helper.
                if let Err(error) = self.host_run_ingame_logic_presentation_frame(dt) {
                    error!("Native simulation/presentation could not be published: {error}");
                    return Err(error);
                }
                self.game_logic.settle_ground_units();
            }
        }

        self.finish_game_tick(visual_dt, dt)
    }

    pub(super) fn finish_game_tick(&mut self, visual_dt: f32, dt: f32) -> Result<(), String> {
        // A ClearGameData or NewGame command can leave gameplay mid-tick.
        // The destination screen owns input and UI from that point on.
        if matches!(self.transition.current_state, GameState::Menu | GameState::Loading | GameState::Exiting) {
            return Ok(());
        }
        let hud_started = self.host.update_timings.is_some().then(Instant::now);
        // InGame HUD presentation residual via host helper.
        self.host_apply_ingame_hud_from_presentation(dt);
        // Post-HUD camera/audio/UI/popup-music residual via host helper.
        self.host_tick_post_presentation_client(visual_dt, dt);
        // defeat/alliance/victory broadcast residual via host helper.
        self.host_broadcast_match_outcome();
        if let Some((timings, started)) = self.host.update_timings.as_mut().zip(hud_started) {
            timings.hud_and_post_update = started.elapsed();
        }
        Ok(())
    }
}
