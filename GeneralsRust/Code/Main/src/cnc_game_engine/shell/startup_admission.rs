impl CnCGameEngine {
    /// Finish semantic map construction on the driving native thread.
    /// Worker preparation moved this exact GameLogic; no world or device is cloned.
    fn admit_prepared_startup_map_load(
        &mut self,
        prepared: StartupPreparedLoadResult,
    ) -> Result<StartupLoadResult> {
        let shell_map_admission_timer = super::boot::BootStageTimer::start("shell.map_admission");
        if let Err(reason) = self.transition.rejected_native_worlds.validate_admission() {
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
        // load fail-soft instead. Missing assets still skip.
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
                let window = &self.application.window;
                let load_kind = self.startup.active_load_screen;
                self.sound.menu_audio
                    .require_bound()
                    .map_err(anyhow::Error::msg)?;
                let audio_locality = game_logic.receiving_audio_locality_for_player(-1);
                let audio_view = super::audio_view::CompletedAudioView::capture(&game_logic);
                let menu_audio = &mut self.sound.menu_audio;
                let map_text = self.control.game_client.ensure_game_text_store();
                let game_client = std::cell::RefCell::new(&mut self.control.game_client);
                let control_bar = &mut self.control.control_bar;
                let mut rank_ui = |event| {
                    super::map_native_admission::deliver_map_rank_ui(&game_client, control_bar, event)
                };
                if game_client.borrow().ui_renderer().is_none() {
                    return Err(anyhow::anyhow!("startup loading UI renderer unavailable"));
                }
                let (draw_services, mut surface) = self
                    .render.render_pipeline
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
                        &mut self.render.graphics_system,
                        self.current_player_id,
                        policy,
                        &mut retirement,
                        super::map_native_admission::receiving_candidate_audio(
                            &self.application.subsystem_manager,
                        ),
                    )
                    .map_err(anyhow::Error::msg)?
                    .with_pristine_bones(self.application.application_assets.as_ref())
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
                        self.transition.rejected_native_worlds.retain(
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
                    game_logic.timing.replay_pending.stop_playback_owned();
                    game_logic.timing.replay_pending.take_lifecycle_messages_owned();
                    let seed = game_logic.timing.logic_base_seed;
                    game_logic
                        .timing.replay_pending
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

    /// Via `host_finalize_startup_map_load`.
    pub(super) fn finalize_startup_map_load(&mut self, result: StartupLoadResult) -> Result<()> {
        // Thin wrapper — residual via host helper.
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
            let Ok(mut manager) = self.application.application_assets.lock() else {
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
            self.render.graphics_system.cache_model(key, model);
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
        // Host residual helper.
        self.update_shell_loading_progress(0.995, Some("Finalizing startup"))
            .map_err(anyhow::Error::msg)?;
        self.transition.default_starting_cash = result.default_starting_cash;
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
                self.transition.application_map_fallback = Some(map.to_string());
            }
        }
        #[cfg(feature = "game_client")]
        if result.replay_requested && !result.start_in_menu && result.loaded_map_name.is_some() {
            let seed = result.game_logic.timing.replay_pending.recorder_owned().get_game_info().seed;
            self.control.game_client.seed_presentation_random(seed);
            self.control.game_client.particle_systems_mut().seed_presentation_random(seed);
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
        { *self.control.game_client.meta_map_mut() = command_map; }
        // The worker has finished PlayerTemplate/Multiplayer definitions and
        // its actual INI CRC. Admit these application observations on the UI
        // thread, not lazily on the first mouse move.
        #[cfg(feature = "game_client")]
        self.admit_replay_menu_application_metadata();
        // The boot presentation frame describes the pre-load, terrain-less
        // GameLogic instance.  Rebuild it after the worker handoff so WGPU sees
        // the retail map's decoded HeightMapData, lighting, roads, and bounds.
        self.render.render_pipeline.set_presentation_frame(None);
        self.last_presentation_frame = None;
        self.simulation.last_tick_meta = None;
        self.simulation.sim_feedback.clear();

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

            // Seed presentation env then apply presentation-only heightmap/skybox hints.
            // Windowed menu must still install the C++ ShellMapMD backdrop
            // before GameState::Menu; fail-soft if later GPU setup warns.
            self.ensure_presentation_env_seeded()
                .map_err(anyhow::Error::msg)?;
            Self::apply_heightmap_hint(&mut self.render.render_pipeline);
            Self::apply_skybox_hint(&mut self.render.render_pipeline);
            self.ensure_presentation_env_seeded()
                .map_err(anyhow::Error::msg)?;
            Self::sync_render_terrain_visual(
                &mut self.game_logic,
                &mut self.render.render_pipeline,
                &self.render.graphics_system,
                &self.application.application_assets,
                active_map_name.as_str(),
            );
            if let Err(err) = self.reinitialize_minimap_renderer() {
                warn!(
                    "Failed to reinitialize minimap renderer: {err}. Continuing without minimap."
                );
            }
            self.ensure_presentation_env_seeded()
                .map_err(anyhow::Error::msg)?;
            Self::apply_map_lighting(&mut self.render.graphics_system, &mut self.render.render_pipeline);
            let startup_camera_defaults = Self::startup_camera_defaults_for(&self.game_logic);
            // Prefer pipeline presentation freeze; live GameLogic only if missing.
            let startup_camera_presentation = self
                .render.render_pipeline
                .presentation_frame()
                .or(self.last_presentation_frame.as_deref());
            // Prefer presentation fow_shell_bypass when freeze present.
            let in_shell_camera = self.shell_bypass_from_presentation(startup_camera_presentation);
            self.game_logic.view.session_view.camera.invalidate_constraints();
            (
                self.game_logic.view.session_view.target,
                self.game_logic.view.session_view.camera.camera_position,
                self.game_logic.view.session_view.camera.camera_zoom,
                self.game_logic.view.session_view.camera.native_camera,
            ) = Self::bootstrap_native_camera_for_loaded_map(
                in_shell_camera,
                self.current_player_id,
                startup_camera_defaults,
                startup_camera_presentation,
            );
            self.game_logic.view.session_view.camera.camera_pitch_radians = 0.0;
            self.game_logic.view.session_view.camera.camera_yaw_radians = 0.0;
            #[cfg(feature = "game_client")]
            self.initialize_receiving_replay_controls();
            let (_, render_look) = self
                .game_logic
                .view.session_view
                .camera
                .native_camera
                .basis()
                .pose(
                    self.game_logic.view.session_view.target,
                    self.game_logic.view.session_view.camera.camera_zoom,
                    0.0,
                    0.0,
                );
            self.game_logic.view.session_view.camera.view_matrix = glam::Mat4::look_at_rh(
                self.game_logic.view.session_view.camera.camera_position,
                render_look,
                glam::Vec3::Y,
            );
            #[cfg(feature = "game_client")]
            let terrain_warm_started = Instant::now();
            #[cfg(feature = "game_client")]
            if let Err(err) = self.render.render_pipeline.warm_loaded_terrain(
                &self.game_logic.view.session_view.camera.view_matrix,
                &self.game_logic.view.session_view.camera.projection_matrix,
                &self.control.game_client.snow_render_state(),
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
            self.shell.pending_shell_model_prewarm.clear();
            self.shell.last_shell_prewarm_log = None;
            self.shell.shell_prewarm_completion_logged = true;
            self.control.ui_manager.suspend_for_shell_overlay();
            self.set_runtime_ui_state_projection(Screen::MainMenu);
            let _ = self.startup.target_state.take();
            self.transition_to_state(GameState::Menu)
                .map_err(anyhow::Error::msg)?;
            self.startup.load_state = StartupLoadState::Complete;
            self.startup.last_loading_title_update = None;
            self.update_shell_loading_progress(1.0, Some("Startup complete"))
                .map_err(anyhow::Error::msg)?;
            self.startup.last_reported_progress = 1.0;
            self.startup.last_progress_change_at = Instant::now();
            self.startup.last_stall_warning_at = None;
            self.hide_shell_loading_overlay();
            self.log_startup_health_summary();
            self.application.window.set_title(SHELL_MENU_WINDOW_TITLE);
            self.application.window.request_redraw();
            return Ok(());
        }
        let target_state = self.startup.target_state.take();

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
        self.startup.load_state = StartupLoadState::Complete;
        self.startup.last_loading_title_update = None;
        self.update_shell_loading_progress(1.0, Some("Startup complete"))
            .map_err(anyhow::Error::msg)?;
        self.startup.last_reported_progress = 1.0;
        self.startup.last_progress_change_at = Instant::now();
        self.startup.last_stall_warning_at = None;
        self.hide_shell_loading_overlay();
        self.log_startup_health_summary();
        self.application.window.set_title(SHELL_MENU_WINDOW_TITLE);
        self.application.window.request_redraw();
        Ok(())
    }

    /// Drop an in-flight boot worker so a shipped `start_game_from_ui` / Menu
    /// release owns the session. The worker's later Complete is ignored.
    pub(super) fn abandon_startup_load_worker(&mut self) {
        if matches!(self.startup.load_state, StartupLoadState::InProgress { .. }) {
            // Dropping this request's owner cancels only its worker. A different
            // engine's startup remains independent, even on the same thread.
            self.startup.load_state = StartupLoadState::Complete;
            let _ = self.startup.target_state.take();
        }
        if self
            .clock.fps_limiter
            .rollback_startup(self.startup.fps_rollback.take())
        {
            self.clock.fps_limiter_last_tick = None;
        }
    }

    /// True when the boot overlay may release to Menu without a shell map.
    pub(super) fn startup_load_should_release_to_menu(&self) -> bool {
        let StartupLoadState::InProgress {
            started_at,
            last_worker_progress,
            ..
        } = &self.startup.load_state
        else {
            return false;
        };
        let wants_menu = self.startup.start_in_menu
            || matches!(self.startup.target_state, Some(GameState::Menu) | None);
        if !wants_menu {
            return false;
        }
        // C++ GameLogic::startNewGame(GAME_SHELL) completes the map before it
        // pushes/shows MainMenu.wnd. Exposing Menu while the worker still owns
        // ShellMapMD paints buttons over an empty black world for many seconds.
        // configured_startup_shell_map disables shell_map_on if the asset is
        // genuinely missing, so that case can still take the timeout below.
        if self.startup.start_in_menu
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
        match &mut self.startup.load_state {
            StartupLoadState::Complete => return Ok(()),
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
                            if self.startup.fps_rollback.is_none() {
                                self.startup.fps_rollback = Some(self.clock.fps_limiter);
                            }
                            let resolved = self.clock.fps_limiter.apply_new_game(request.requested);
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
                .startup.last_loading_title_update
                // Avoid hammering native window-title updates during startup; on macOS these
                // updates can become expensive when issued every frame.
                .map(|last| last.elapsed() >= Duration::from_millis(350))
                .unwrap_or(true)
            {
                self.application.window.set_title(&format!(
                    "Command & Conquer Generals Zero Hour - Loading {phase} ({:.0}%)",
                    progress * 100.0
                ));
                self.startup.last_loading_title_update = Some(Instant::now());
            }
            self.application.window.request_redraw();
            return Ok(());
        }

        match result.expect("startup completion result missing") {
            Ok(prepared) => {
                let admitted = self
                    .admit_prepared_startup_map_load(prepared)
                    .and_then(|result| self.finalize_startup_map_load(result));
                match admitted {
                    Ok(()) => {
                        self.startup.fps_rollback = None;
                        info!("Startup shell/game load completed");
                        Ok(())
                    }
                    Err(error) => {
                        if self
                            .clock.fps_limiter
                            .rollback_startup(self.startup.fps_rollback.take())
                        {
                            self.clock.fps_limiter_last_tick = None;
                        }
                        Err(error)
                    }
                }
            }
            Err(err) => {
                if self
                    .clock.fps_limiter
                    .rollback_startup(self.startup.fps_rollback.take())
                {
                    self.clock.fps_limiter_last_tick = None;
                }
                Err(anyhow::anyhow!(err))
            }
        }
    }
}
