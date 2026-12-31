//! The command dispatcher releases native field loans only at source lifecycle
//! operations, then resumes the same admitted list on its receiving Engine.
use super::dispatch::LastNewGameIdentity;
use super::*;

// Only metadata changed by the source preparation prefix. A rejected native
// roster/descriptor must not publish a prepared mode or consume its pending map.
struct SourcePreparationBefore {
    mode: GameMode,
    logic_base_seed: u32,
    logic_rng_seed_words: [u32; 6],
    application_map_fallback: Option<String>,
    session_difficulty: Option<crate::ai::AIDifficulty>,
    script_difficulty: generals_game_domain::AIDifficulty,
    fps_limiter: super::fps_limiter::FpsLimiterState,
    fps_limiter_last_tick: Option<Instant>,
    pending_file: String,
    map_name: String,
    identity: Option<LastNewGameIdentity>,
    #[cfg(feature = "game_client")]
    background_image: Option<bool>,
}

#[cfg(feature = "game_client")]
fn create_source_background_layout(
    manager: &mut game_client::gui::window_manager::WindowManager,
    filename: &str,
    effects: &mut game_client::gui::game_window::WindowEventEffects<'_>,
) -> game_client::gui::game_window::WindowResult<
    std::rc::Rc<std::cell::RefCell<game_client::gui::window_manager::WindowLayout>>,
> {
    let (layout, _) = manager.create_layout_with_windows(filename, effects)?;
    if layout.borrow().get_first_window().is_none() {
        manager.destroy_layout(&layout, effects);
        return Err(game_client::gui::game_window::WindowError::InvalidWindow);
    }
    layout.borrow().hide(manager, false);
    layout.borrow_mut().bring_forward(manager);
    Ok(layout)
}

enum NativeLogicOperation {
    Begin { elapsed: f32, budget: Option<usize> },
    Resume(
        crate::game_logic::NativeTickContinuation,
        crate::game_logic::NativeCommandCompletion,
    ),
}

impl CnCGameEngine {
    pub(super) fn consume_legacy_pending_map_for_recorded_new_game(
        message: &game_engine::common::message_stream::GameMessage,
    ) {
        if message.owned_new_game_map().is_none() {
            // Older recorder launch producers communicate this map through
            // pending_file. A request with its own map must leave that shared
            // slot untouched; Replay admission still uses Recorder::GameInfo.
            Self::take_application_new_game_map();
        }
    }

    pub(super) fn receiving_recorded_start_request(
        &mut self,
        dispatch: StartupNewGameDispatch,
    ) -> Option<HostStartRequest> {
        let recorder = self.game_logic.timing.replay_pending.recorder_owned();
        if !recorder.is_playback() {
            warn!("Rejecting native Replay start without its receiving admitted header/reader");
            return None;
        }
        let info = recorder.get_game_info().clone();
        let original_mode = recorder.get_game_mode();
        let mut config = match crate::skirmish_config::replay_admission::config_from_recorded_info(
            &info,
            self.game_logic.definitions.player_setup.player_template_definitions.as_ref(),
            self.game_logic.definitions.player_setup.multiplayer_definitions.as_deref(),
        ) {
            Ok(config) => config,
            Err(error) => {
                warn!("Cannot admit recorded slots: {error}");
                return None;
            }
        };
        if let Some(lobby) = config.as_mut() {
            for slot in &mut lobby.slots {
                if !slot.is_human && slot.ai_difficulty.is_some()
                    && matches!(slot.player_name.as_str(), "GUI:EasyAI" | "GUI:MediumAI" | "GUI:HardAI")
                {
                    let (name, found) = self.receiving_game_text(&slot.player_name);
                    if found {
                        slot.player_name = name;
                    }
                }
            }
        }
        if config.is_none() && original_mode != 0 {
            warn!(
                "Replay has no participant slots; authored-side-only replay admission remains unsupported (original mode {original_mode})"
            );
            return None;
        }
        if info.map.trim().is_empty() {
            warn!("Rejecting replay without recorded map");
            return None;
        }
        let faction = config
            .as_ref()
            .map(crate::skirmish_config::local_faction_from_config)
            .unwrap_or_else(|| "USA".into());
        let mut request =
            HostStartRequest::without_player_template(GameMode::Replay, faction, info.map, config);
        request.game_info_starting_cash = Some(info.starting_cash);
        request.difficulty_code = Some(dispatch.difficulty_code);
        request.recorder_dispatch = Some(dispatch);
        Some(request)
    }

    /// Shell scripts use the offered interval. A paced match advances one fixed
    /// step per admission even when the renderer presents faster than 30 Hz.
    /// Only an unpaced inline match takes elapsed time from the display clock.
    pub(super) fn native_logic_elapsed(
        dt: f32,
        timing: Option<&FrameTiming>,
        shell: bool,
        paced: bool,
    ) -> f32 {
        if shell {
            dt
        } else if paced {
            generals_sim::time::LOGIC_FRAME_TIMESTEP
        } else {
            timing.map_or(dt, FrameTiming::delta_seconds)
        }
    }

    /// All UI/renderer/clock loans end before this method returns an owned action.
    fn borrow_native_command_phase(
        &mut self,
        shell: bool,
        operation: NativeLogicOperation,
    ) -> crate::game_logic::NativeTickProgress {
        if self.pause.game_paused {
            assert!(matches!(operation, NativeLogicOperation::Begin { .. }));
            return crate::game_logic::NativeTickProgress::Complete(Default::default());
        }
        if self.game_logic.is_paused() {
            self.game_logic.set_paused(false);
        }
        self.with_command_receivers(!shell, |logic, effects, before, after| {
            match operation {
                NativeLogicOperation::Begin { elapsed, budget } => logic.begin_native_logic_tick(
                    elapsed, budget, effects, before, after,
                ),
                NativeLogicOperation::Resume(cursor, completion) => logic.resume_native_logic_tick(
                    cursor, completion, effects, before, after,
                ),
            }
        })
    }

    /// Input can flush commands between fixed ticks. Construction callbacks
    /// receive the same services but never advance the simulation clock.
    pub(super) fn host_apply_command_pipeline_op(
        &mut self,
        op: crate::game_logic::CommandPipelineOp,
    ) -> bool {
        self.with_command_receivers(false, |logic, mut effects, _, _| {
            logic.apply_command_pipeline_op_with_effects(op, &mut effects)
        })
    }

    /// The receivers borrow disjoint fields of this engine only for the
    /// dispatch. No reference can escape into a paused script or next tick.
    fn with_command_receivers<R>(
        &mut self,
        observe_match: bool,
        dispatch: impl FnOnce(
            &mut crate::game_logic::GameLogic,
            crate::game_logic::ScriptPresentationEffects<'_>,
            &mut dyn FnMut(u32) -> Option<u32>,
            &mut dyn FnMut(&mut crate::game_logic::GameLogic),
        ) -> R,
    ) -> R {
        #[cfg(feature = "game_client")]
        let receiving_callback_observation = self.receiving_control_bar_callback_observation();
        let gather = observe_match.then(|| {
            (self.host_physical_gather_evidence_eligible(), self.local_player_id_for_ui())
        });
        let pending_gather_attempts = &mut self.orders.pending_physical_gather_attempts;
        let tracked_carriers = &mut self.orders.physical_gather_carrier_ids;
        let playability = &mut self.host.interactive_playability;
        #[cfg(feature = "game_client")]
        let window_manager_owner = self.control.game_client.window_manager_owner();
        #[cfg(feature = "game_client")]
        let mut script_window_messages = Vec::new();
        #[cfg(feature = "game_client")]
        let (
            mut client_frame,
            snow,
            presence,
            command_hints,
            script_window_effects,
            script_window_stream,
            script_game_text,
        ) = self
            .control.game_client
            .split_frame_snow_drawable_script_ui_and_hints(&mut script_window_messages);
        #[cfg(feature = "game_client")]
        let cinematic_window = &self.application.window;
        #[cfg(feature = "game_client")]
        let mut cinematic_cursor = |visible| cinematic_window.set_cursor_visible(visible);
        #[cfg(feature = "game_client")]
        let cinematic_input = super::mouse::CinematicInputLoan {
            local_player: self.current_player_id,
            modes: &mut self.camera.look_at_modes,
            selected: &mut self.selection.selected_objects,
            selected_receipt: &mut self.local.selected_ids,
            presentation: &mut self.last_presentation_frame,
            rotating: &mut self.pointer.is_mmb_rotating,
            rotate_anchor: &mut self.pointer.mmb_anchor,
            scrolling: &mut self.pointer.is_rmb_scrolling,
            scroll_anchor: &mut self.pointer.rmb_scroll_anchor,
            held: [
                &mut self.camera.rotate_left_held,
                &mut self.camera.rotate_right_held,
                &mut self.camera.zoom_in_held,
                &mut self.camera.zoom_out_held,
            ],
            waypoint: &mut self.orders.sticky_waypoint_mode,
            dragging: &mut self.selection.is_dragging,
            selection_start: &mut self.selection.selection_start,
            selection_screen: &mut self.selection.selection_start_screen,
            cursor_visible: &mut cinematic_cursor,
        };
        #[cfg(feature = "game_client")]
        let mut ui = super::control_bar_viewport::NativeScriptUi::new(
            snow,
            &mut self.control.control_bar,
            window_manager_owner,
        )
        .with_cinematic_input(cinematic_input)
        .with_game_text(script_game_text)
        .with_window_effects(
            {
                let mut effects = script_window_effects;
                effects.admit_control_bar_callback_observation(receiving_callback_observation);
                effects
            },
            script_window_stream,
        )
        .with_command_hints(command_hints, client_frame.frame())
        .with_menu_audio_receipts(&self.sound.menu_audio);
        let mut audio =
            super::native_audio_effects::NativeAudioService::receiving(&mut self.application.subsystem_manager);
        #[cfg(feature = "game_client")]
        let (poses, terrain) = self
            .render.render_pipeline
            .borrow_native_installed_poses_and_terrain();
        #[cfg(feature = "game_client")]
        let policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        #[cfg(feature = "game_client")]
        let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
        #[cfg(feature = "game_client")]
        let mut view = super::native_view_effects::NativeRendererViewEffects::new(
            poses,
            &mut self.render.graphics_system,
            presence,
            self.render.host_direct_visual_world_epoch,
            self.current_player_id,
            policy,
            &mut retirement,
        );
        #[cfg(feature = "game_client")]
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(self.application.application_assets.as_ref()),
            script_events: None,
            partition: None,
            pose_triggers: None,
            audio: audio.as_mut().map(|service| service.receiver()),
            terrain: terrain
                .map(|terrain| terrain as &mut dyn crate::game_logic::NativeTerrainEffects),
            ui: Some(&mut ui),
            #[cfg(feature = "game_client")]
            headless_particles: None,
            view: Some(&mut view),
        };
        #[cfg(not(feature = "game_client"))]
        let effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(self.application.application_assets.as_ref()),
            audio: audio.as_mut().map(|service| service.receiver()),
            ..Default::default()
        };
        #[cfg(feature = "game_client")]
        let travel = (&mut self.effects.world_environment, self.current_player_id);
        let mut observe = |logic: &mut crate::game_logic::GameLogic| {
            #[cfg(feature = "game_client")]
            travel.0.observe_travel_tick(logic, travel.1);
            if let Some((gather_eligible, local_player_id)) = gather {
                Self::host_drain_physical_gather_dropoffs(
                    &mut *logic,
                    gather_eligible,
                    local_player_id,
                    pending_gather_attempts,
                    tracked_carriers,
                    playability,
                );
                logic.complete_presentation_observations();
            }
        };
        #[cfg(feature = "game_client")]
        let mut before = |frame| {
            client_frame.set_frame(frame);
            Some(client_frame.frame())
        };
        #[cfg(not(feature = "game_client"))]
        let mut before = |_| None;
        dispatch(&mut self.game_logic, effects, &mut before, &mut observe)
    }

    fn capture_source_preparation(&self) -> Result<SourcePreparationBefore, String> {
        let global = game_engine::common::global_data::read();
        Ok(SourcePreparationBefore {
            mode: self.game_logic.game_mode(),
            logic_base_seed: self.game_logic.timing.logic_base_seed,
            logic_rng_seed_words: self.game_logic.timing.logic_random.seed_words(),
            application_map_fallback: self.transition.application_map_fallback.clone(),
            session_difficulty: self.game_logic.scenario.scripting.session_difficulty,
            script_difficulty: self
                .game_logic
                .script_interpreter()
                .ok_or("Cannot prepare NewGame without the receiving interpreter")?
                .frame()
                .difficulty,
            fps_limiter: self.clock.fps_limiter,
            fps_limiter_last_tick: self.clock.fps_limiter_last_tick,
            pending_file: global.files.pending_file.clone(),
            map_name: global.writable.map_name.clone(),
            identity: self.last_new_game_identity(),
            #[cfg(feature = "game_client")]
            background_image: self
                .transition.source_new_game_background
                .as_ref()
                .and_then(|layout| layout.borrow().get_first_window())
                .map(|window| {
                    window
                        .borrow()
                        .get_status()
                        .contains(game_client::gui::game_window::WindowStatus::IMAGE)
                }),
        })
    }

    fn reject_source_preparation(&mut self, before: SourcePreparationBefore) -> Result<(), String> {
        self.transition.last_new_game_identity = before.identity;
        self.game_logic.prepare_native_command_mode(before.mode);
        self.game_logic.scenario.scripting.session_difficulty = before.session_difficulty;
        let difficulty = self
            .game_logic
            .script_interpreter()
            .ok_or("Cannot restore NewGame difficulty without the receiving interpreter")
            .map(|scripts| scripts.frame_mut().difficulty = before.script_difficulty);
        {
            self.clock.fps_limiter = before.fps_limiter;
            self.clock.fps_limiter_last_tick = before.fps_limiter_last_tick;
            let mut global = game_engine::common::global_data::write();
            global.files.pending_file = before.pending_file;
            global.writable.map_name = before.map_name;
        }
        #[cfg(feature = "game_client")]
        match before.background_image {
            None => self.destroy_source_new_game_background(),
            Some(image) => {
                if let Some(window) = self
                    .transition.source_new_game_background
                    .as_ref()
                    .and_then(|layout| layout.borrow().get_first_window())
                {
                    if image {
                        window
                            .borrow_mut()
                            .set_status(game_client::gui::game_window::WindowStatus::IMAGE);
                    } else {
                        window
                            .borrow_mut()
                            .clear_status(game_client::gui::game_window::WindowStatus::IMAGE);
                    }
                }
            }
        }
        // Restore the existing receiving stream in place. Cloning a
        // SessionRandom handle would share its atomic state; replacing the
        // handle would break any operation-local borrower retained by this
        // engine. Restore only after rejection cleanup callbacks have run.
        self.game_logic.timing.logic_base_seed = before.logic_base_seed;
        self.game_logic
            .timing.logic_random
            .set_seed_words(before.logic_rng_seed_words);
        self.transition.application_map_fallback = before.application_map_fallback;
        difficulty?;
        warn!(
            "Rejected native NewGame admission; prior receiving mode/difficulty/RNG/map state retained"
        );
        Ok(())
    }

    pub(super) fn prepare_receiving_source_new_game(
        &mut self,
        message: &game_engine::common::message_stream::GameMessage,
    ) -> Result<bool, String> {
        self.require_native_world_boundary("prepare source NewGame")
            .map_err(|error| error.to_string())?;
        let Some(dispatch) = Self::startup_new_game_dispatch_from_message(message) else {
            return Ok(false);
        };
        if message.skirmish_launch().is_some_and(|descriptor| {
            !descriptor.matches_new_game(
                dispatch.game_mode_code,
                dispatch.difficulty_code,
                dispatch.rank_points,
                dispatch.max_fps,
            )
        }) {
            warn!("Rejecting NewGame whose owned lobby descriptor mismatches its payload");
            return Ok(false);
        }
        let before = self.capture_source_preparation()?;
        let outcome = self.prepare_source_start(message, dispatch);
        if !matches!(outcome, Ok(true)) {
            self.reject_source_preparation(before)?;
        }
        outcome
    }

    fn prepare_source_start(
        &mut self,
        message: &game_engine::common::message_stream::GameMessage,
        dispatch: StartupNewGameDispatch,
    ) -> Result<bool, String> {
        if let Some(descriptor) = message.skirmish_launch() {
            // The exact preceding ClearGameData has finished in this cursor.
            // Seed before BlankWindow/other NewGame preparation callbacks.
            self.game_logic
                .set_logic_random_seed(descriptor.game_info.seed as u32);
        }
        // Dispatch.cpp407–419 applies optional FPS before prepareNewGame.
        if let Some(max_fps) = dispatch.max_fps {
            self.clock.fps_limiter.apply_new_game(max_fps);
        }
        // prepareNewGame: interpreter difficulty, background, mode, pending map,
        // rank, hideShell. startNewGame(FALSE) then parks actual map loading.
        self.game_logic
            .prepare_native_command_difficulty(dispatch.difficulty_code);
        #[cfg(feature = "game_client")]
        if !self.control.game_client.host_presents_startup() {
            if self.transition.source_new_game_background.is_none() {
                let mut created = None;
                let facts = self.receiving_menu_world_facts();
                let receiving_callback_observation =
                    self.receiving_control_bar_callback_observation();
                self.control.game_client
                    .with_window_event_effects(Some(facts), |effects| {
                        effects
                            .admit_control_bar_callback_observation(receiving_callback_observation);
                        created = Some(effects.with_manager(|manager, effects| {
                            create_source_background_layout(
                                manager,
                                "Menus/BlankWindow.wnd",
                                effects,
                            )
                        }));
                    });
                match created {
                    Some(Ok(layout)) => self.transition.source_new_game_background = Some(layout),
                    Some(Err(error)) => {
                        warn!("Cannot prepare native NewGame: Menus/BlankWindow.wnd: {error}");
                        return Ok(false);
                    }
                    None => {
                        warn!(
                            "Cannot prepare native NewGame: receiving WindowManager unavailable for Menus/BlankWindow.wnd"
                        );
                        return Ok(false);
                    }
                }
            }
            let root = self
                .transition.source_new_game_background
                .as_ref()
                .and_then(|layout| layout.borrow().get_first_window());
            let Some(root) = root else {
                warn!(
                    "Cannot prepare native NewGame: required Menus/BlankWindow.wnd has no first window"
                );
                return Ok(false);
            };
            root.borrow_mut()
                .clear_status(game_client::gui::game_window::WindowStatus::IMAGE);
        }
        self.game_logic
            .prepare_native_command_mode(dispatch.game_mode);
        let request = if let Some(descriptor) = message.shell_map_launch() {
            // The descriptor belongs to this exact command and survives a prior clear.
            self.game_logic.set_logic_random_seed(descriptor.seed);
            Some(self.source_shell_map_start_request(dispatch, descriptor)?)
        } else if let Some(descriptor) = message.skirmish_launch() {
            Some(self.source_skirmish_start_request(dispatch, descriptor)?)
        } else if dispatch.game_mode == GameMode::Replay {
            // Header/map/slots belong to this same live receiving Recorder.
            // Keep legacy pending-file intake only for messages without an
            // exact request-owned map.
            Self::consume_legacy_pending_map_for_recorded_new_game(message);
            self.receiving_recorded_start_request(dispatch)
        } else {
            self.build_start_request_from_pending_globals_at_source_with_map(
                Some(dispatch),
                true,
                message.campaign_launch(),
                message.owned_new_game_map().map(str::to_owned),
            )
        };
        let Some(request) = request else {
            return Ok(false);
        };
        let started = self.host_start_game_from_command_phase(request)?;
        if started {
            self.update_last_new_game_dispatch(dispatch);
        }
        Ok(started)
    }

    pub(super) fn destroy_source_new_game_background(&mut self) {
        #[cfg(feature = "game_client")]
        if let Some(layout) = self.transition.source_new_game_background.take() {
            let facts = self.receiving_menu_world_facts();
            let receiving_callback_observation = self.receiving_control_bar_callback_observation();
            self.control.game_client
                .with_window_event_effects(Some(facts), |effects| {
                    effects.admit_control_bar_callback_observation(receiving_callback_observation);
                    effects
                        .with_manager(|manager, effects| manager.destroy_layout(&layout, effects));
                });
        }
    }

    /// C++ processCommandList dispatches synchronously. The native reset has no
    /// live GameLogic/UI/renderer borrows; remaining admitted messages are owned
    /// by the private cursor, outside the subsystem reset list.
    pub(in crate::cnc_game_engine) fn resume_native_command_phase_from_worker(
        &mut self,
        cursor: crate::game_logic::NativeTickContinuation,
    ) -> std::result::Result<(crate::game_logic::SimTimingSnapshot, bool), String> {
        self.finish_native_command_phase(
            false,
            crate::game_logic::NativeTickProgress::CommandBoundary(cursor),
        )
    }

    pub(super) fn drive_native_command_phase(
        &mut self,
        dt: f32,
        budget: Option<usize>,
        shell: bool,
    ) -> std::result::Result<(crate::game_logic::SimTimingSnapshot, bool), String> {
        if let Some(error) = self.game_logic.team_creation_error() {
            return Err(error.to_string());
        }
        let elapsed = Self::native_logic_elapsed(
            dt,
            self.clock.last_frame_timing.as_ref(),
            shell,
            self.clock.render_limit.paced(),
        );
        let progress = self.borrow_native_command_phase(
            shell,
            NativeLogicOperation::Begin { elapsed, budget },
        );
        self.finish_native_command_phase(shell, progress)
    }

    // The continuation already owns the admitted interval and remaining budget.
    fn finish_native_command_phase(
        &mut self,
        shell: bool,
        mut progress: crate::game_logic::NativeTickProgress,
    ) -> std::result::Result<(crate::game_logic::SimTimingSnapshot, bool), String> {
        use crate::game_logic::{NativeCommandAction, NativeCommandCompletion, NativeTickProgress};
        let mut interrupted = false;
        let mut last_clear_score = false;
        loop {
            if let Some(error) = self.game_logic.team_creation_error() {
                return Err(error.to_string());
            }
            match progress {
                NativeTickProgress::Failed(error) => return Err(error.to_string()),
                NativeTickProgress::Complete(snapshot) => {
                    if !self.pause.game_paused {
                        self.host_stamp_sim_timing_from_snapshot(snapshot);
                    }
                    if interrupted
                        && self.transition.pending_match_start.is_none()
                        && self.game_logic.game_mode() == GameMode::None
                    {
                        self.transition_to_state(GameState::Menu)?;
                        if last_clear_score {
                            self.set_runtime_host_ui_screen_override(Some("ScoreScreen"));
                        }
                    }
                    return Ok((snapshot, interrupted));
                }
                NativeTickProgress::CommandBoundary(mut cursor) => {
                    let completion = match cursor
                        .take_action()
                        .map_err(|error| error.to_string())?
                    {
                        NativeCommandAction::ClearGameData => {
                            last_clear_score = !matches!(
                                self.game_logic.game_mode(),
                                GameMode::None | GameMode::Shell
                            );
                            let reset_performed = self.clear_receiving_game_data(true)?;
                            if self.is_quitting() {
                                return Err("ClearGameData rejected a terminal native owner".into());
                            }
                            interrupted |= reset_performed;
                            NativeCommandCompletion::Cleared { reset_performed }
                        }
                        NativeCommandAction::PrepareNewGame(message) => {
                            let prepared = self.prepare_receiving_source_new_game(&message)?;
                            if self.is_quitting() {
                                return Err("NewGame rejected a terminal native owner".into());
                            }
                            interrupted |= prepared;
                            NativeCommandCompletion::NewGamePrepared { prepared }
                        }
                    };
                    progress = self.borrow_native_command_phase(
                        shell,
                        NativeLogicOperation::Resume(cursor, completion),
                    );
                }
            }
        }
    }
}

#[cfg(all(test, feature = "game_client"))]
mod source_background_tests {
    use super::*;

    #[test]
    fn actual_source_background_creation_rejects_missing_and_empty_layouts() {
        let directory = tempfile::tempdir().unwrap();
        let mut receiving = game_client::gui::window_manager::WindowManager::new();
        let missing = directory.path().join("SourceMissingBlankWindow-501.wnd");
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            assert!(
                create_source_background_layout(
                    &mut receiving,
                    missing.to_str().unwrap(),
                    effects,
                )
                .is_err()
            );
            assert_eq!(receiving.window_count(), 0);
            let empty = directory.path().join("SourceEmptyBlankWindow-501.wnd");
            std::fs::write(&empty, "FILE_VERSION = 2;\n").unwrap();
            assert!(matches!(
                create_source_background_layout(
                    &mut receiving,
                    empty.to_str().unwrap(),
                    effects,
                ),
                Err(game_client::gui::game_window::WindowError::InvalidParameter)
            ));
            assert_eq!(receiving.window_count(), 0);
            assert_eq!(receiving.root_window_count(), 0);
        });
    }
}
