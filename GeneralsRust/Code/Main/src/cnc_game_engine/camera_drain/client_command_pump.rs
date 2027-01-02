use super::*;

impl CnCGameEngine {
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn apply_receiving_rank_science_action(
        &mut self,
        action: game_engine::common::message_stream::ReceivingRankScienceAction,
    ) -> Result<(), String> {
        use game_engine::common::message_stream::{ReceivingRankScienceAction as Action, ReceivingRankScienceUi};
        let Some(id) = self.game_logic.local_player_id() else { return Ok(()) };
        let resets_rank = self.game_logic.get_player(id)
            .is_some_and(|player| {
                let old = player.rank_level.max(1);
                let requested = match action {
                    Action::GiveRank => old.saturating_add(1),
                    Action::TakeRank => old.saturating_sub(1).max(1),
                    _ => return false,
                };
                let count = self.game_logic.services.world_services.common().ini.gameplay_defs.read().rank.get_rank_level_count();
                count > 0 && requested.min(self.game_logic.rank_level_limit().max(1) as u32)
                    .min(count as u32) < old
            });
        let default_general_name = if resets_rank {
            Some(self.control.game_client.game_text_store().write()
                .map_err(|error| format!("receiving GameText lock poisoned: {error}"))?
                .fetch_owned("SCIENCE:GeneralName"))
        } else {
            None
        };
        let owner = self.control.game_client.window_manager_owner();
        let bar = &mut self.control.control_bar;
        let client = &mut self.control.game_client;
        self.game_logic.apply_receiving_rank_science(id, action, default_general_name, None, &mut |event| {
            match event {
                ReceivingRankScienceUi::ScienceAdded => bar.mark_ui_dirty(),
                ReceivingRankScienceUi::RankChanged { purchase_points }
                | ReceivingRankScienceUi::PurchasePointsChanged { purchase_points } => {
                    if let Some(ui) = client.in_game_ui_subsystem_mut() {
                        owner.with_manager(|manager| {
                            bar.on_receiving_player_rank_or_points_changed(manager, ui, purchase_points);
                        });
                    }
                }
            }
        })?;
        let text = match action {
            Action::AddPurchasePoint => "Adding a SciencePurchasePoint",
            Action::GrantAllSciences => "Granting all sciences!",
            Action::GiveRank => "Adding a RankLevel",
            Action::TakeRank => "Subtracting a RankLevel",
            Action::SetRank(_) | Action::AddSkillPoints(_) => return Ok(()),
        };
        if let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() {
            ui.message(text, self.game_logic.get_frame());
        }
        Ok(())
    }

    /// C++ GameClient.cpp:560-565 — TheSnowManager + TheAnim2DCollection
    /// UPDATE at the execute/logic cadence, not every 45 Hz present.
    pub(in crate::cnc_game_engine) fn host_update_cpp_snow_and_anim2d(&mut self) {
        #[cfg(feature = "game_client")]
        {
            let dt = self.snow_anim2d_dt_for_present();
            self.control.game_client
                .update_cpp_snow_and_anim2d(dt, self.game_logic.timing.frame);
        }
    }

    pub(super) fn snow_anim2d_dt_for_present(&mut self) -> f32 {
        self.snow_anim2d_dt_for_present_with_now(Instant::now)
    }

    /// The host branch observes wall time only outside a running/paused match.
    /// Keeping observation here allows deterministic tests of the real API.
    pub(super) fn snow_anim2d_dt_for_present_with_now(&mut self, now: impl FnOnce() -> Instant) -> f32 {
        if matches!(self.transition.current_state, GameState::InGame | GameState::Paused) {
            let now = self.match_view.logic_frame;
            let steps = match (now, self.effects.host_snow_logic_frame_applied) {
                (Some(now), Some(prev)) if now > prev => now - prev,
                (Some(_), None) => 1,
                _ => 0,
            };
            if now.is_some() && now != self.effects.host_snow_logic_frame_applied {
                self.effects.host_snow_logic_frame_applied = now;
            }
            return steps as f32 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
        }
        snow_anim2d_client_only_dt(&mut self.effects.host_snow_client_only_last_tick, now())
    }

    /// Route surviving client messages into the driving world's existing queue.
    /// Menu and runtime-host start paths share the native receiving boundary.
    #[cfg(all(test, feature = "game_client"))]
    pub(in crate::cnc_game_engine) fn pump_receiving_client_commands(
        client: &mut game_client::core::GameClient,
        pending: &mut crate::command_system::ReplayPendingState,
    ) -> Result<(), String> {
        let (recorder, mut receive) = pending.client_message_receiver();
        client
            .pump_message_stream_to_receiving_owner(recorder, &mut receive)
            .map_err(|error| error.to_string())
    }

    /// Lend the client, its menu audio and the subsystems to one update phase.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn with_receiving_client_phases<R>(
        &mut self,
        operation: impl FnOnce(
            &mut game_client::core::GameClient,
            &mut super::client_phases::NativeClientPhases<'_>,
            &mut crate::subsystem_manager::SubsystemManager,
        ) -> R,
    ) -> Result<R, String> {
        self.sound.menu_audio.require_bound()?;
        let locality = self.game_logic.receiving_audio_locality_for_player(-1);
        let view = super::audio_view::CompletedAudioView::capture(&self.game_logic);
        self.bind_receiving_control_bar();
        let logic = self.game_logic.host_mut();
        let mut phases = super::client_phases::NativeClientPhases {
            playback: logic.timing.replay_pending.recorder_owned().is_playback(),
            audio: self.sound.menu_audio.lend(
                &mut logic.view.session_view.audio_random,
                logic.queued_audio_events.policy(),
                locality,
                view,
            ),
        };
        Ok(operation(
            &mut self.control.game_client,
            &mut phases,
            &mut self.application.subsystem_manager,
        ))
    }

    #[cfg(feature = "game_client")]
    fn bind_receiving_control_bar(&mut self) {
        crate::presentation_frame::bind_control_bar_definitions(
            &self.game_logic,
            &mut self.control.control_bar,
        );
        self.control.control_bar.bind_logic_owner(
            Some(self.game_logic.command_definitions()),
            self.game_logic.control_bar_bridge(),
        );
    }

    /// Hand the client's queued orders to the driving world.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn pump_native_client_commands(&mut self) -> Result<(), String> {
        self.sound.menu_audio.require_bound()?;
        self.bind_receiving_control_bar();
        let pending = &mut self.game_logic.timing.replay_pending;
        let messages = self
            .control
            .game_client
            .take_client_messages(pending.recorder_owned().is_playback());
        // OptionsMenu WND callbacks can finish without queueing a message. Drain
        // their typed LOD effect before the orders are received.
        self.host_tick_options_bridge();
        self.game_logic.timing.replay_pending.receive_client_messages(messages);
        Ok(())
    }

    /// Menu GameClient shell tick + NewGame drain.
    ///
    /// Advances Main-injected device state, shell/pre/post UI, then drains
    /// MSG_NEW_GAME before receiving command propagation so WND Start reaches InGame.
    /// Returns `true` when a match start was applied (caller should `return`).
    ///
    /// Distinct from InGame `host_tick_game_client_presentation_shell` (no FOW/pose;
    /// NewGame intercept is Menu-only). Full `GameClient::update` stays disconnected.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_tick_game_client_menu_shell(
        &mut self,
    ) -> Result<bool, String> {
        // Peek/start MSG_NEW_GAME before update_input/propagateMessages
        // can destroy it. WND Skirmish Start posts here.
        if let Some(request) = self.take_pending_new_game_start_request() {
            if matches!(request.mode, GameMode::Shell) {
                info!("Menu NewGame drain: ignore GAME_SHELL (shell map already live)");
                Self::take_shell_new_game_messages_from_common_stream(
                    self.control.game_client.message_stream_mut(),
                );
            } else {
                info!(
                    "Menu NewGame drain: mode={:?} faction={} map={} skirmish={}",
                    request.mode,
                    request.faction,
                    request.map,
                    request.skirmish.is_some()
                );
                self.start_game_from_ui(request)?;
                let _ = Self::take_new_game_dispatch_from_common_stream(
                    self.control.game_client.message_stream_mut(),
                );
                return Ok(true);
            }
        }
        let early_menu_frame = self.shell.menu_world_frames_rendered < 5;
        let t0 = Instant::now();
        let snow_dt = self.snow_anim2d_dt_for_present();
        let menu_world = self.receiving_menu_world_facts();
        let lighting = self.game_logic.lighting_rules();
        let weather_is_snowy = self.game_logic.weather_state().is_snowy();
        let requested_time_of_day;
        {
            let gc = &mut self.control.game_client;
            gc.set_session_model_environment(lighting, weather_is_snowy);
            if early_menu_frame {
                debug!(
                    "Menu update_internal: calling gc.ensure_shell_visible (menu_frame={})",
                    self.shell.menu_world_frames_rendered
                );
            }
            let _ = gc.ensure_shell_visible(Some(menu_world));
            let _ = gc.create_frame_tick_message();
            if early_menu_frame {
                debug!("Menu update_internal: calling gc.update_input");
            }
            // Device bookkeeping on Main-injected state (not dual OS poll).
            let _ = gc.update_input();
            requested_time_of_day = gc.take_requested_session_time_of_day();
            // C++ GameClient.cpp:560-565 — snow + Anim2D at execute cadence.
            gc.update_cpp_snow_and_anim2d(snow_dt, self.game_logic.timing.frame);
            if early_menu_frame {
                debug!("Menu update_internal: calling gc.update_pre_draw_ui");
            }
            let locality = self.game_logic.receiving_audio_locality_for_player(-1);
            let audio_view = super::super::audio_view::CompletedAudioView::capture(&self.game_logic);
            let logic = self.game_logic.host_mut();
            let mut menu_audio = self.sound.menu_audio.lend(
                &mut logic.view.session_view.audio_random,
                logic.queued_audio_events.policy(),
                locality,
                audio_view,
            );
            let _ = gc.update_pre_draw_ui_with_menu_audio(Some(&mut menu_audio));
            // C++ GameClient.cpp:719-741 — TerrainVisual + DisplayStringManager.
            gc.update_terrain_visual();
            let _ = gc.update_display_string_manager();
            if early_menu_frame {
                debug!("Menu update_internal: calling gc.update_post_draw_ui");
            }
            let _ = gc.update_post_draw_ui(Some(menu_world), None, Some(&mut menu_audio));
        }
        if let Some(time_of_day) = requested_time_of_day {
            self.game_logic.set_receiving_time_of_day(time_of_day);
        }

        self.complete_receiving_menu_host_requests()?;
        if self.is_quitting() {
            return Ok(true);
        }

        // Peek MSG_NEW_GAME before pump so WND Start reaches InGame, then
        // deliver survivors to the current Main command owner exactly once.
        let t4 = Instant::now();
        if let Some(request) = self.take_pending_new_game_start_request() {
            if matches!(request.mode, GameMode::Shell) {
                // C++ MSG_NEW_GAME GAME_SHELL is the shell map, already applied
                // by finalize. Treating it as a match start loads Defcon6.
                info!("Menu NewGame drain: ignore GAME_SHELL (shell map already live)");
                Self::take_shell_new_game_messages_from_common_stream(
                    self.control.game_client.message_stream_mut(),
                );
            } else {
                info!(
                    "Menu NewGame drain: mode={:?} faction={} map={} skirmish={}",
                    request.mode,
                    request.faction,
                    request.map,
                    request.skirmish.is_some()
                );
                self.start_game_from_ui(request)?;
                {
                    if early_menu_frame {
                        debug!("Menu update_internal: receiving client command pump");
                    }
                    self.pump_native_client_commands()?;
                }
                let _ = Self::take_new_game_dispatch_from_common_stream(
                    self.control.game_client.message_stream_mut(),
                );
                return Ok(true);
            }
        }

        {
            if early_menu_frame {
                debug!("Menu update_internal: receiving client command pump");
            }
            self.pump_native_client_commands()?;
        }

        let t5 = Instant::now();
        let menu_gc_elapsed = t0.elapsed();
        if menu_gc_elapsed >= std::time::Duration::from_millis(50) || early_menu_frame {
            debug!(
                "Menu GC update: total={:?} newgame_scan={:?} pump_tail={:?} frame={}",
                menu_gc_elapsed,
                t4.duration_since(t0),
                t5.duration_since(t4),
                self.clock.frame_counter,
            );
        }
        Ok(false)
    }
}
