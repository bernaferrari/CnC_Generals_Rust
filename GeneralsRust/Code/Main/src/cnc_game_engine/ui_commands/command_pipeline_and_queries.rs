impl CnCGameEngine {
    /// Input may flush commands before the next fixed step. Lend the same
    /// actual UI here so construction callbacks retain their original phase.
    pub(super) fn host_apply_command_pipeline_op(
        &mut self,
        op: crate::game_logic::CommandPipelineOp,
    ) -> bool {
        #[cfg(feature = "game_client")]
        let receiving_callback_observation = self.receiving_control_bar_callback_observation();
        #[cfg(feature = "game_client")]
        let window_manager_owner = self.game_client.window_manager_owner();
        #[cfg(feature = "game_client")]
        let mut script_window_messages = Vec::new();
        #[cfg(feature = "game_client")]
        let (frame, snow, presence, command_hints, script_window_effects, script_window_stream, script_game_text) =
            self.game_client
                .split_frame_snow_drawable_script_ui_and_hints(&mut script_window_messages);
        #[cfg(feature = "game_client")]
        let cinematic_window = &self.window;
        #[cfg(feature = "game_client")]
        let mut cinematic_cursor = |visible| cinematic_window.set_cursor_visible(visible);
        #[cfg(feature = "game_client")]
        let cinematic_input = super::mouse::CinematicInputLoan {
            local_player: self.current_player_id,
            modes: &mut self.look_at_modes,
            selected: &mut self.selected_objects,
            selected_receipt: &mut self.host_match_selected_ids,
            presentation: &mut self.last_presentation_frame,
            rotating: &mut self.is_mmb_rotating,
            rotate_anchor: &mut self.mmb_anchor,
            scrolling: &mut self.is_rmb_scrolling,
            scroll_anchor: &mut self.rmb_scroll_anchor,
            held: [
                &mut self.camera_rotate_left_held,
                &mut self.camera_rotate_right_held,
                &mut self.camera_zoom_in_held,
                &mut self.camera_zoom_out_held,
            ],
            waypoint: &mut self.sticky_waypoint_mode,
            dragging: &mut self.is_dragging,
            selection_start: &mut self.selection_start,
            selection_screen: &mut self.selection_start_screen,
            cursor_visible: &mut cinematic_cursor,
        };
        #[cfg(feature = "game_client")]
        let mut ui = super::control_bar_viewport::NativeScriptUi::new(
            snow,
            &mut self.control_bar,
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
        .with_command_hints(command_hints, frame.frame())
        .with_menu_audio_receipts(&self.menu_audio);
        let mut audio =
            super::native_audio_effects::NativeAudioService::receiving(&mut self.subsystem_manager);
        #[cfg(feature = "game_client")]
        let (poses, terrain) = self
            .render_pipeline
            .borrow_native_installed_poses_and_terrain();
        #[cfg(feature = "game_client")]
        let policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        #[cfg(feature = "game_client")]
        let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
        #[cfg(feature = "game_client")]
        let mut view = super::native_view_effects::NativeRendererViewEffects::new(
            poses,
            &mut self.graphics_system,
            presence,
            self.host_direct_visual_world_epoch,
            self.current_player_id,
            policy,
            &mut retirement,
        );
        #[cfg(feature = "game_client")]
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(self.application_assets.as_ref()),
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
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(self.application_assets.as_ref()),
            audio: audio.as_mut().map(|service| service.receiver()),
            ..Default::default()
        };
        self.game_logic
            .apply_command_pipeline_op_with_effects(op, &mut effects)
    }

    /// Legacy/test-only explicit command drain with Command SFX feedback.
    ///
    /// Real user input must use [`Self::host_admit_user_command`] instead:
    /// C++ admits translated commands at input time but executes them only in
    /// the logic-frame command phase. Keep this drain for tests and runtime
    /// harnesses that intentionally exercise the pre-cutover synchronous path.
    pub(super) fn host_process_commands_with_command_sound(&mut self) {
        // Wave 576/870/914/915/918/932: process + Command SFX via command-pipeline authority.
        // Empty queue skips process dual-write and Command SFX (no has_pending dual-read).
        if !self
            .host_apply_command_pipeline_op(crate::game_logic::CommandPipelineOp::ProcessIfNeeded)
        {
            return;
        }
        self.play_sound_effect(SoundType::Command);
        // Skip mid-command stamp when presentation freeze owns clocks.
        if self.last_presentation_frame.is_none() {
            self.host_stamp_sim_timing_residuals();
        }
    }

    /// Wave 584: host queue-command residual (no immediate process flush).
    #[inline]
    pub(super) fn host_queue_command(&mut self, command: crate::command_system::GameCommand) {
        if let Some(session) = self.live_multiplayer.as_ref() {
            if let Err(err) = session.send_game_command(&command) {
                warn!("Failed to broadcast live multiplayer command: {err}");
            }
            return;
        }
        // Wave 584/872/874/916/932: host queue residual via command-pipeline authority.
        // Queue-only path does not stamp sim timing — process/tick residuals own clocks.
        let _ = self
            .game_logic
            .apply_command_pipeline_op(crate::game_logic::CommandPipelineOp::Queue { command });
    }

    /// C++ input-translation voice feedback (`pickAndPlayUnitVoiceResponse`).
    /// It observes the receiving UI selection while the local input is
    /// translated, never the deferred authoritative command-phase execution.
    /// Replay/network/AI execution does not pass through this admission seam.

    fn host_play_input_command_voice(&mut self, command: &crate::command_system::GameCommand) {
        use crate::command_system::CommandType;
        if command.player_id != self.local_player_id_for_ui() {
            return;
        }
        let selected = self.ui_selected_ids(command.player_id);
        if selected.is_empty() {
            return;
        }
        match &command.command_type {
            CommandType::MoveTo { .. } | CommandType::AttackMoveTo { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, false, None, false);
            }
            CommandType::DoSalvage { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, false, None, true);
            }
            CommandType::ForceMoveTo { destination } => {
                self.game_logic.queue_input_move_voice(
                    &selected,
                    false,
                    Some(*destination),
                    false,
                );
            }
            CommandType::AddWaypoint { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, true, None, false);
            }
            CommandType::GetRepaired { .. } | CommandType::GetHealed { .. } => {
                self.game_logic
                    .queue_input_move_voice(&selected, false, None, false);
            }
            CommandType::AttackObject { target_id } => {
                self.game_logic
                    .queue_input_attack_object_voice(&selected, *target_id, false);
            }
            CommandType::ForceAttackObject { target_id } => {
                self.game_logic
                    .queue_input_attack_object_voice(&selected, *target_id, true);
            }
            CommandType::ForceAttackGround { .. } => {
                self.game_logic
                    .queue_input_force_attack_ground_voice(&selected);
            }
            CommandType::Guard { .. } => {
                self.game_logic.queue_input_guard_voice(&selected);
            }
            _ => {}
        }
    }

    /// Admit one real user command without executing it.
    ///
    /// This is the input-time-safe half of the C++ seam: validation, cursor or
    /// target arming, UI selection mirroring, feedback, and single-use greying
    /// may happen synchronously at the callsite, while authoritative command
    /// execution waits for the logic-frame command phase.
    #[inline]
    pub(super) fn host_admit_user_command(&mut self, command: crate::command_system::GameCommand) {
        self.admit_order(command, self.modern_shift_order());
    }

    fn admit_order(&mut self, command: crate::command_system::GameCommand, append: bool) {
        self.host_play_input_command_voice(&command);
        if let Some(command) = self.plan_user_order(command, append) {
            self.queue_ground_order(command);
        }
    }

    /// Legacy/test-only: queue a GameCommand then flush with Command SFX.
    #[inline]
    pub(super) fn host_queue_and_process_command(
        &mut self,
        command: crate::command_system::GameCommand,
    ) {
        // Legacy synchronous residual retained for tests/runtime harnesses.
        self.host_queue_command(command);
        self.host_process_commands_with_command_sound();
    }

    /// Legacy/test-only: queue + process without Command SFX.
    /// Real user input belongs on [`Self::host_admit_user_command`].
    #[inline]
    pub(super) fn host_queue_and_process_command_silent(
        &mut self,
        command: crate::command_system::GameCommand,
    ) {
        // Wave 576/578/871/914/918/922/932: silent queue+process via command-pipeline authority.
        // Skip mid-command stamp when presentation freeze owns clocks.
        let processed = self.host_apply_command_pipeline_op(
            crate::game_logic::CommandPipelineOp::QueueAndProcess { command },
        );
        if processed && self.last_presentation_frame.is_none() {
            self.host_stamp_sim_timing_residuals();
        }
    }

    /// Effective C++ `InGameUI::m_inputEnabled`. Main keeps a script-side
    /// mirror plus the receiving client subsystem; either one being false must
    /// close gameplay input routing.
    pub(super) fn host_effective_input_enabled(&self) -> bool {
        #[cfg(feature = "game_client")]
        {
            self.game_logic.script_input_enabled()
                && self
                    .game_client
                    .in_game_ui_subsystem()
                    .map(|ui| ui.get_input_enabled())
                    .unwrap_or(true)
        }
        #[cfg(not(feature = "game_client"))]
        {
            self.game_logic.script_input_enabled()
        }
    }

    /// Clear Main-owned latched input modes on the enabled→disabled edge.
    /// This is the host half of C++ InGameUI::setInputEnabled; unlike script
    /// cinematic DisableInput it must not deselect the player's units.
    fn host_clear_modes_for_input_disable(&mut self) {
        self.meta_force_attack_held = false;
        self.meta_force_move_held = false;
        self.sticky_waypoint_mode = false;
        self.camera_rotate_left_held = false;
        self.camera_rotate_right_held = false;
        self.camera_zoom_in_held = false;
        self.camera_zoom_out_held = false;

        self.is_dragging = false;
        self.selection_start = None;
        self.selection_start_screen = None;
        self.left_click_release_behavior = LeftMouseReleaseBehavior::Selection;
        self.lmb_context_started_physically = false;

        // Disabled input must not leave scroll/rotate gestures latched when
        // their button release is swallowed by the gameplay-input gate.
        self.stop_rmb_lookat_scroll();
        self.rmb_scroll_started_physically = false;
        self.is_mmb_rotating = false;
        self.mmb_anchor = None;
    }

    /// Set both Rust mirrors of the single C++ InGameUI input bit.
    pub(super) fn host_set_input_enabled(&mut self, enabled: bool) {
        let was_enabled = self.host_effective_input_enabled();
        self.game_logic.set_script_input_enabled(enabled);
        #[cfg(feature = "game_client")]
        if let Some(ui) = self.game_client.in_game_ui_subsystem_mut() {
            ui.set_input_enabled(enabled);
        }
        if was_enabled && !enabled {
            self.host_clear_modes_for_input_disable();
        }
    }

    /// C++ GameLogic::setGamePaused input/mouse memory. Only a pause edge
    /// captures memory; repeated unpause calls must not overwrite or resurrect
    /// input that was disabled before the first pause.
    fn host_apply_pause_input_transition(&mut self, paused: bool) {
        if paused {
            self.pause_input_enabled_memory = self.host_effective_input_enabled();
            #[cfg(feature = "game_client")]
            {
                self.pause_mouse_visible_memory = self
                    .game_client
                    .input_mouse()
                    .map(|mouse| mouse.get_visibility())
                    .unwrap_or(true);
                if let Some(mouse) = self.game_client.input_mouse_mut() {
                    mouse.set_visibility(true);
                    mouse.set_cursor(game_client::input::MouseCursor::Arrow);
                }
            }
            if self.pause_input_enabled_memory {
                self.host_set_input_enabled(false);
            }
            return;
        }

        #[cfg(feature = "game_client")]
        if let Some(mouse) = self.game_client.input_mouse_mut() {
            mouse.set_visibility(self.pause_mouse_visible_memory);
        }
        if self.pause_input_enabled_memory {
            self.host_set_input_enabled(true);
        }
    }


    pub(super) fn host_set_paused(&mut self, paused: bool) {
        self.host_set_paused_with_music(paused, true);
    }

    pub(super) fn host_set_paused_with_music(&mut self, paused: bool, pause_music: bool) {
        // Wave 575/601/867/892/913/933: pause residual via session-control authority.
        // Engine.game_paused and GameLogic.is_paused must stay one flag like C++
        // GameEngine.cpp:749. The residual skip only avoids rewriting the host
        // latch; the session-control op must still land or a leftover quit/load
        // pause pins logic_frame at 0 while status reports paused=false.
        let pause_edge = self.game_paused != paused;
        if pause_edge {
            self.game_paused = paused;
        }
        self.host_game_logic_mut()
            .apply_session_control_op(crate::game_logic::SessionControlOp::SetPaused {
                paused,
                pause_music,
            })
            .expect("pause session operation cannot fail");
        if pause_edge {
            self.host_apply_pause_input_transition(paused);
        }

        // Compose freeze residual without dual-read when presentation freeze owns
        // script time (InGame). Boot path still probes live is_time_frozen once.
        let script_frozen = if let Some(pres) = self.last_presentation_frame.as_ref() {
            pres.time_frozen_for_simulation
        } else {
            // Wave 902: fail-closed boot residual (no is_time_frozen dual-read).
            false
        };
        self.host_match_time_frozen = Some(script_frozen || paused);
    }

    pub(super) fn boot_local_player_id_from_host(&self) -> u32 {
        // Wave 574/892/897: prefer stamped host_match_local_player_id before host residual.
        if let Some(id) = self.host_match_local_player_id {
            return id;
        }
        // Wave 897: host current_player_id residual (no player_exists/min_player dual-read).
        self.current_player_id
    }

    /// Local/human player id for UI command issue. Prefers presentation freeze.
    /// Wave 574: boot path via `boot_local_player_id_from_host`.
    /// Wave 607: via `host_local_player_id_for_ui`.
    pub(super) fn local_player_id_for_ui(&self) -> u32 {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_local_player_id_for_ui()
    }

    /// Local/human player id for UI command issue. Prefers presentation freeze.
    /// Wave 574: boot path via `boot_local_player_id_from_host`.
    pub(super) fn host_local_player_id_for_ui(&self) -> u32 {
        // Wave 607: host UI residual helper.
        // Wave 240/555: presentation freeze owns local player residual when installed.
        if self.last_presentation_frame.is_some() {
            return self
                .presentation_or_boot_local_player_id()
                .unwrap_or(self.current_player_id);
        }
        // Wave 574: boot residual via shared host probe helper.
        self.boot_local_player_id_from_host()
    }

    /// Local team for UI. Prefers presentation freeze.
    /// Wave 607: via `host_local_team_for_ui`.
    pub(super) fn local_team_for_ui(&self) -> crate::game_logic::Team {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_local_team_for_ui()
    }

    /// Local team for UI. Prefers presentation freeze.
    pub(super) fn host_local_team_for_ui(&self) -> crate::game_logic::Team {
        // Wave 607: host UI residual helper.
        // Wave 240/555: via presentation_or_boot_local_team helper.
        self.presentation_or_boot_local_team()
    }

    /// Wave 573: boot residual player roster probe (no presentation freeze).
    /// Shared by `ui_player_info` and `presentation_or_boot_diplomacy_players`.
    pub(super) fn boot_player_info_from_host(
        &self,
        player_id: u32,
    ) -> Option<crate::presentation_frame::PresentationPlayerInfo> {
        // Wave 573/897: prefer stamped diplomacy residual / presentation freeze.
        if let Some(players) = self.host_match_diplomacy_players.as_ref() {
            return players.iter().find(|p| p.id == player_id).cloned();
        }
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            return pres.players.iter().find(|p| p.id == player_id).cloned();
        }
        // Wave 897: fail-closed boot default (no dual-read).
        let _ = player_id;
        None
    }

    pub(super) fn ui_player_info(
        &self,
        player_id: u32,
    ) -> Option<crate::presentation_frame::PresentationPlayerInfo> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_player_info(player_id)
    }

    /// Wave 234/549: player roster probe prefers presentation freeze.
    /// When freeze is installed, missing player_info fails closed (no host
    /// player_* dual-read mid-frame). Boot residual without freeze unchanged.
    /// Wave 573: boot path via `boot_player_info_from_host`.
    pub(super) fn host_ui_player_info(
        &self,
        player_id: u32,
    ) -> Option<crate::presentation_frame::PresentationPlayerInfo> {
        // Wave 607/846: host UI residual helper.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            // Wave 549: presentation freeze owns player roster residual — even if miss.
            return frame.player_info(player_id).cloned();
        }
        if let Some(players) = self.host_match_diplomacy_players.as_ref() {
            return players.iter().find(|p| p.id == player_id).cloned();
        }
        // Wave 573: boot residual via shared host probe helper.
        self.boot_player_info_from_host(player_id)
    }

    #[inline]
    /// Wave 607: via `host_ui_player_team`.
    pub(super) fn ui_player_team(&self, player_id: u32) -> Option<crate::game_logic::Team> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_player_team(player_id)
    }

    #[inline]
    pub(super) fn host_ui_player_team(&self, player_id: u32) -> Option<crate::game_logic::Team> {
        // Wave 607: host UI residual helper.
        self.ui_player_info(player_id).map(|p| p.team)
    }

    #[inline]
    /// Wave 607: via `host_ui_player_name`.
    pub(super) fn ui_player_name(&self, player_id: u32) -> Option<String> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_player_name(player_id)
    }

    #[inline]
    pub(super) fn host_ui_player_name(&self, player_id: u32) -> Option<String> {
        // Wave 607: host UI residual helper.
        self.ui_player_info(player_id).map(|p| p.name)
    }

    #[inline]
    /// Wave 575: local team name via presentation_or_boot_local_team (freeze prefer).
    /// Wave 607: via `host_ui_local_player_team_name`.
    pub(super) fn ui_local_player_team_name(&self) -> Option<String> {
        // Wave 607: thin wrapper — UI residual via host helper.
        self.host_ui_local_player_team_name()
    }

    #[inline]
    /// Wave 575: local team name via presentation_or_boot_local_team (freeze prefer).
    pub(super) fn host_ui_local_player_team_name(&self) -> Option<String> {
        // Wave 607: host UI residual helper.
        // Wave 575: prefer presentation-or-boot local team residual.
        Some(
            self.presentation_or_boot_local_team()
                .get_name()
                .to_string(),
        )
    }

    /// Native wheel, HAG easing and reset observe this session's current script
    /// default, including actions admitted after the last presentation frame.
    pub(super) fn ui_script_default_camera_max_height(&self) -> f32 {
        self.host_ui_script_default_camera_max_height()
    }

    pub(super) fn host_ui_script_default_camera_max_height(&self) -> f32 {
        // Wave 607: native operation adapter; completed frames remain UI outputs.
        self.game_logic.script_default_camera_max_height()
    }

    pub(super) fn ui_script_default_camera_pitch(&self) -> f32 {
        self.host_ui_script_default_camera_pitch()
    }

    pub(super) fn host_ui_script_default_camera_pitch(&self) -> f32 {
        // Wave 609: native reset observes the receiving session's current default.
        self.game_logic.script_default_camera_pitch()
    }

    /// Wave 609: via `host_ui_selection_seed_id`.
    pub(super) fn ui_selection_seed_id(&self) -> Option<crate::game_logic::ObjectId> {
        // Wave 609: thin wrapper — UI/presentation residual via host helper.
        self.host_ui_selection_seed_id()
    }

    pub(super) fn host_ui_selection_seed_id(&self) -> Option<crate::game_logic::ObjectId> {
        // Wave 609/850: host UI/presentation residual helper.
        // Wave 215/544: when a presentation freeze is installed, empty selection
        // seed fails closed (no host player_selected_objects dual-read mid-frame).
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            if let Some(id) = frame.selected.first().copied() {
                return Some(id);
            }
            if let Some(id) = frame.selection_ids_for_consumers().first().copied() {
                return Some(id);
            }
            // Wave 544: presentation freeze owns selection seed residual — even if empty.
            return None;
        }
        if let Some(id) = self.selected_objects.first().copied() {
            return Some(id);
        }
        // Wave 850/905: host-stamped selection residual before fail-closed boot.
        if let Some(ids) = self.host_match_selected_ids.as_ref() {
            return ids.first().copied();
        }
        None
    }

    /// Wave 234: local science purchase points prefer presentation freeze.
    /// Wave 610: via `host_ui_local_science_purchase_points`.
    pub(super) fn ui_local_science_purchase_points(&self) -> i32 {
        // Wave 610: thin wrapper — residual via host helper.
        self.host_ui_local_science_purchase_points()
    }

    /// Wave 234: local science purchase points prefer presentation freeze.
    pub(super) fn host_ui_local_science_purchase_points(&self) -> i32 {
        // Wave 610/868: host residual helper.
        // Presentation freeze first, then host-stamped residual, then boot probe.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            return frame.local_science_purchase_points();
        }
        if let Some(v) = self.host_match_local_science_purchase_points {
            return v;
        }
        // Wave 905: fail-closed boot default (no player_science dual-read).
        0
    }

    /// Wave 238: local economy prefers presentation freeze.
    /// Wave 609: via `host_ui_local_economy`.
    pub(super) fn ui_local_economy(
        &self,
    ) -> (
        i32, /*money*/
        i32, /*power*/
        i32, /*max_power*/
    ) {
        // Wave 609: thin wrapper — UI/presentation residual via host helper.
        self.host_ui_local_economy()
    }

    /// Wave 238: local economy prefers presentation freeze.
    pub(super) fn host_ui_local_economy(
        &self,
    ) -> (
        i32, /*money*/
        i32, /*power*/
        i32, /*max_power*/
    ) {
        // Wave 609: host UI/presentation residual helper.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            let money = frame.local_supplies as i32;
            let power = frame.local_power;
            let max_power = frame.local_power_produced.max(0);
            return (money, power, max_power);
        }
        // Wave 905: fail-closed boot default (no player_economy dual-read).
        (0, 0, 0)
    }

    #[inline]
    pub(super) fn ui_object_alive(&self, id: crate::game_logic::ObjectId) -> bool {
        // Presentation-only identity for InGame UI residual.
        self.presentation_ro(id)
            .is_some_and(|o| !o.destroyed && o.health_current > 0.0)
    }

    #[inline]
    pub(super) fn ui_object_is_dozer(&self, id: crate::game_logic::ObjectId) -> bool {
        // Presentation-only identity for InGame UI residual. Shares the
        // construct-builder predicate with the placement builder pick;
        // sold/disabled fail closed like alive_construct_builder_ids.
        self.presentation_ro(id).is_some_and(|o| {
            !o.destroyed
                && !o.sold
                && !o.disabled
                && o.health_current > 0.0
                && object_is_construct_builder(o)
        })
    }

    #[inline]
    pub(super) fn ui_object_can_produce(&self, id: crate::game_logic::ObjectId) -> bool {
        // Wave 215: presentation-only (no live GameLogic dual-read residual).
        self.presentation_ro(id).is_some_and(|o| {
            o.can_produce && !o.destroyed && !o.under_construction && o.health_current > 0.0
        })
    }

    #[inline]
    pub(super) fn ui_object_under_construction(&self, id: crate::game_logic::ObjectId) -> bool {
        // Wave 215: presentation-only (no live GameLogic dual-read residual).
        self.presentation_ro(id)
            .is_some_and(|o| o.under_construction && !o.destroyed && o.health_current > 0.0)
    }

    #[inline]
    pub(super) fn ui_special_power_ready(&self, id: crate::game_logic::ObjectId) -> bool {
        // Wave 215: presentation-only (no live GameLogic dual-read residual).
        self.presentation_ro(id).is_some_and(|o| {
            o.special_power_ready && !o.destroyed && o.health_current > 0.0 && !o.under_construction
        })
    }

    /// Presentation special-power type residual when ready.
    #[inline]
    pub(super) fn ui_special_power_type_if_ready(
        &self,
        id: crate::game_logic::ObjectId,
    ) -> Option<crate::command_system::SpecialPowerType> {
        // Presentation-only identity for InGame UI residual.
        let o = self.presentation_ro(id)?;
        if o.destroyed || o.health_current <= 0.0 {
            return None;
        }
        o.special_power_ready_template_name
            .as_deref()
            .and_then(crate::command_system::special_power_type_from_template_name)
    }

    /// Wave 610: via `host_ui_selected_ids`.
    pub(super) fn ui_selected_ids(&self, player_id: u32) -> Vec<crate::game_logic::ObjectId> {
        // Wave 610: thin wrapper — residual via host helper.
        self.host_ui_selected_ids(player_id)
    }

    pub(super) fn host_ui_selected_ids(&self, player_id: u32) -> Vec<crate::game_logic::ObjectId> {
        // Wave 610: host residual helper.
        // Wave 215: presentation freeze owns InGame selection residual (fail-closed)
        // even if empty). No GameLogic get_player / player_selected_objects dual-read.
        let _ = player_id;
        crate::game_logic::host_ui_selected_ids_from_residuals(
            self.last_presentation_frame.as_deref(),
            &self.selected_objects,
            self.host_match_selected_ids.as_deref(),
        )
    }
}
