use super::*;

#[cfg(feature = "game_client")]
use crate::write_or_recover;

#[cfg(feature = "game_client")]
struct SnapshotClientWorld<'a> {
    meta: &'a super::tick_meta::PublishedTickMeta,
    pres: Option<&'a crate::presentation_frame::PresentationFrame>,
}

#[cfg(feature = "game_client")]
impl game_client::core::game_client::NativeClientWorld for SnapshotClientWorld<'_> {
    fn visual_time(
        &mut self,
    ) -> game_client::core::GameClientResult<game_client::core::game_client::NativeVisualTime> {
        self.meta
            .visual_time
            .clone()
            .map_err(game_client::core::GameClientError::InvalidOperation)
    }

    fn update_orphaned_ghosts(&mut self) -> game_client::core::GameClientResult<()> {
        // Executed on SimWorker before publishing this tick snapshot.
        Ok(())
    }

    fn ambient_time_of_day(&self) -> Option<game_client::system::TimeOfDay> {
        self.meta.drawable_policy.time_of_day
    }

    fn ambient_locality(
        &mut self,
        object_id: Option<u32>,
    ) -> game_engine::common::audio::AudioSubmissionLocality {
        let source = object_id
            .and_then(|id| {
                self.pres
                    .and_then(|frame| frame.objects.by_id(crate::game_logic::ObjectId(id)))
            })
            .and_then(|object| object.owner_player_id)
            .map(|id| id as i32)
            .unwrap_or(-1);
        self.meta
            .audio_locality_by_player
            .get(&source)
            .or_else(|| self.meta.audio_locality_by_player.get(&-1))
            .copied()
            .expect("PublishedTickMeta always captures default -1 audio locality")
    }
}

#[cfg(feature = "game_client")]
struct ClientWorldLoan<'a> {
    logic: &'a mut crate::game_logic::GameLogic,
    paused: bool,
}

#[cfg(feature = "game_client")]
impl game_client::core::game_client::NativeClientWorld for ClientWorldLoan<'_> {
    fn visual_time(&mut self) -> game_client::core::GameClientResult<game_client::core::game_client::NativeVisualTime> {
        native_visual_time::observe_receiving(self.logic, self.paused, None)
            .map_err(game_client::core::GameClientError::InvalidOperation)
    }

    fn update_orphaned_ghosts(&mut self) -> game_client::core::GameClientResult<()> {
        self.logic.update_orphaned_host_fog_ghosts()
            .map_err(game_client::core::GameClientError::InvalidOperation)
    }

    fn ambient_time_of_day(&self) -> Option<game_client::system::TimeOfDay> {
        super::native_view_effects::receiving_native_drawable_policy_for(self.logic).time_of_day
    }

    fn ambient_locality(&mut self, object_id: Option<u32>) -> game_engine::common::audio::AudioSubmissionLocality {
        let source = object_id
            .and_then(|id| self.logic.host_object(crate::game_logic::ObjectId(id)))
            .and_then(|object| object.owner_player_id)
            .map(|id| id as i32)
            .unwrap_or(-1);
        self.logic.receiving_audio_locality_for_player(source)
    }
}

impl CnCGameEngine {
    /// C++ GameLogic::sendObjectDestroyed -> GameClient::destroyDrawable
    /// (GameLogic.cpp:4134-4151, GameClient.cpp:799-805): retire the direct
    /// Drawables of Objects logic destroyed since the last presentation sync
    /// before a Draw walks them, through the same native observer the sync's
    /// prune reports to. The installed frame stops listing those Objects, as
    /// C++ `GameClient::draw` only visits live Drawables. No animation or
    /// frame rebuild happens here.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_destroy_drawables_of_destroyed_objects(
        &mut self,
    ) -> Result<usize, String> {
        let logic = &self.game_logic;
        let native_owner = &mut self.render_pipeline;
        let graphics = &mut self.graphics_system;
        let dead = std::cell::RefCell::new(Vec::new());
        let retired = self
            .game_client
            .destroy_presentation_drawables_of_dead_owners(
                self.host_direct_visual_world_epoch,
                |object_id| {
                    let alive = logic
                        .host_object(crate::game_logic::ObjectId(object_id))
                        .is_some();
                    if !alive {
                        dead.borrow_mut().push(object_id);
                    }
                    alive
                },
                |mutation| native_owner.receive_native_display_mutation(mutation, None, graphics),
            )
            .map_err(|error| error.to_string())?;
        self.host_forget_destroyed_objects_in_frame(dead.into_inner());
        Ok(retired)
    }

    /// Drop Objects logic no longer has from the frame render reinstalls for
    /// every Draw (C++ `GameClient::draw` visits only live Drawables; fog
    /// ghosts are separate GhostObject draws, not the Object's Drawable).
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_forget_destroyed_objects_in_frame(
        &mut self,
        mut dead: Vec<u32>,
    ) {
        if let Some(frame) = self.last_presentation_frame.as_deref() {
            dead.extend(
                frame
                    .objects
                    .iter()
                    .map(|object| object.id.0)
                    .chain(
                        frame
                            .direct_host_drawables
                            .iter()
                            .filter(|direct| direct.resident)
                            .map(|direct| direct.object.id.0),
                    )
                    .filter(|id| {
                        self.game_logic
                            .host_object(crate::game_logic::ObjectId(*id))
                            .is_none()
                    }),
            );
        }
        if dead.is_empty() {
            return;
        }
        dead.sort_unstable();
        dead.dedup();
        let forget = |frame: &mut crate::presentation_frame::PresentationFrame| {
            frame
                .objects
                .retain(|object| dead.binary_search(&object.id.0).is_err());
            // Resident direct records outlive the ordinary row only while
            // their Object does (deferred death); a destroyed Object's
            // Drawable is gone.
            frame
                .direct_host_drawables
                .retain(|direct| {
                    !direct.resident || dead.binary_search(&direct.object.id.0).is_err()
                });
        };
        if let Some(frame) = self.last_presentation_frame.as_mut() {
            forget(std::sync::Arc::make_mut(frame));
        }
        if let Some(frame) = self.render_pipeline.presentation_frame_mut() {
            forget(frame);
        }
    }

    /// Admit logic-origin material commands only after resolving this world's
    /// current complete Drawable association. The pending command remains on
    /// its host object until the receiving owner accepts the whole batch.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_prepare_presentation_materials(
        &mut self,
    ) -> Result<Vec<game_client::core::game_client::NativeMaterialObservation>, String> {
        let Some(frame) = self.last_presentation_frame.as_deref() else {
            return Ok(Vec::new());
        };
        let pre_resolved = match self.pending_material_observations.take() {
            Some(Ok(cached)) => cached,
            Some(Err(error)) => return Err(error),
            None => super::presentation_materials::capture_from_logic(&self.game_logic, frame)?,
        };
        let (observations, acks) = super::presentation_materials::apply_to_client(
            pre_resolved,
            &mut self.game_client,
            self.host_direct_visual_world_epoch,
        )?;
        if !acks.is_empty() {
            for ack in acks {
                self.push_sim_feedback(ack);
            }
            self.drain_sim_feedback();
        }
        Ok(observations)
    }

    /// Wave 590: boot/render residual — freeze a PresentationFrame if none installed.
    /// Ensures execute never dual-reads live GameLogic mid-draw.
    #[inline]
    pub(in crate::cnc_game_engine) fn host_ensure_presentation_frame_for_render(
        &mut self,
    ) -> Result<(), String> {
        // Wave 590: boot presentation seed residual.
        if self.last_presentation_frame.is_some() {
            return Ok(());
        }
        let frame = self.host_build_presentation(false)?;
        self.last_presentation_frame = Some(frame.into());
        Ok(())
    }

    /// Freeze the receiving world when the render pipeline needs its first frame.
    #[inline]
    pub(in crate::cnc_game_engine) fn host_ensure_presentation_env_for_hints(
        &mut self,
    ) -> Result<(), String> {
        if self.render_pipeline.presentation_frame().is_some() {
            return Ok(());
        }
        let runtime_heightmap = self.presentation_runtime_heightmap_for_frame();
        let mut env_frame =
            crate::presentation_frame::PresentationFrame::try_publish(
                &mut self.game_logic,
                self.current_player_id,
                runtime_heightmap,
                false,
            )?;
        #[cfg(feature = "game_client")]
        self.host_attach_client_bridge_state(&mut env_frame, true, true);
        self.render_pipeline
            .set_presentation_frame(Some(env_frame.into()));
        Ok(())
    }

    /// Wave 600: post-presentation client residual (camera/audio/UI/popup/music).
    ///
    /// After HUD apply: non-Menu camera + SFX cleanup, InGame UI projection,
    /// script camera residual, and presentation-or-boot popup/music/movies.
    pub(in crate::cnc_game_engine) fn host_tick_post_presentation_client_residuals(
        &mut self,
        visual_dt: f32,
        dt: f32,
    ) {
        // Wave 600: post-presentation client residual.
        // C++ GameClient.cpp:560-565 — snow + Anim2D every client frame.
        self.host_update_cpp_snow_and_anim2d();
        // Update camera
        if self.current_state != GameState::Menu {
            self.update_camera(visual_dt);
        }

        // Update audio
        if self.current_state != GameState::Menu {
            self.cleanup_sound_effects();
        }
        if self.current_state == GameState::InGame {
            self.set_runtime_ui_state_projection(Screen::GameHUD);
            if let Err(err) = self.ui_manager.update(dt) {
                warn!("UI manager update failed in playing state: {}", err);
            }
        }

        // Commands already drained in the logic-frame block (before shadow).
        // Script camera requests still apply here after presentation build.
        if self.current_state == GameState::InGame {
            self.apply_pending_script_camera_requests();
        }

        // Wave 571: presentation-or-boot popup/music residual via helpers.
        if let Some(pres) = self.last_presentation_frame.clone() {
            self.apply_presentation_popup_music_residual(&pres);
            // Presentation movie residual: play via GameClient script display, then drain.
            self.apply_presentation_movie_residual(&pres);
        } else {
            self.apply_boot_popup_music_residual();
            // Wave 567: boot residual movies via helper (no presentation frame).
            self.apply_boot_movie_residual();
        }
    }

    /// Deliver each match outcome event once. The latest presentation frame
    /// supplies roster labels while the active world owns the pending events.
    pub(in crate::cnc_game_engine) fn host_broadcast_match_outcome_residuals(&mut self) {
        let world = self.host_game_logic_mut();
        let defeated_players = world.take_defeat_events();
        let alliance_events = world.take_alliance_events();
        for player_id in defeated_players {
            // Prefer presentation roster when installed (no live get_player dual-read).
            let roster = self
                .last_presentation_frame
                .as_ref()
                .and_then(|f| f.player_info(player_id).cloned());
            if let Some(player) = roster {
                let message = localization::localize_with_args(
                    "hud.message.player_defeated",
                    "{player} has been defeated!",
                    &[("player", player.name.as_str())],
                );
                info!("Player {} ({}) has been defeated", player.name, player_id);
                self.host_push_info_message(&message);
                // Wave 539: presentation freeze → HUD radar + audio (no GameLogic dual-write).
                self.notify_presentation_ui_message(&message);
            } else if self.last_presentation_frame.is_some() {
                // Wave 542: freeze installed but roster miss — fail-closed id-only
                // (no GameLogic dual-write mid-frame).
                info!("Player {} has been defeated", player_id);
            } else if let Some(player) = self.ui_player_info(player_id) {
                // Wave 237: defeat UI prefers presentation roster helper (boot residual only; no presentation freeze).
                let message = localization::localize_with_args(
                    "hud.message.player_defeated",
                    "{player} has been defeated!",
                    &[("player", player.name.as_str())],
                );
                info!("Player {} ({}) has been defeated", player.name, player_id);
                self.host_push_info_message(&message);
                // Wave 566: boot residual via notify_boot_ui_message helper.
                self.notify_boot_ui_message(&message, Some(player.team));
            } else {
                // Fail-closed id-only residual.
                info!("Player {} has been defeated", player_id);
            }
            // C++ VictoryConditions.cpp:201-214 — first local defeat
            // TheRadar->forceOn + SetInGameChatType(EVERYONE).
            if self.presentation_or_boot_local_player_id() == Some(player_id) {
                self.host_game_logic_mut().set_radar_forced(true);
                #[cfg(feature = "game_client")]
                {
                    self.game_client.set_in_game_chat_type_owned(
                        game_client::gui::callbacks::ingame_callbacks::InGameChatType::Everyone,
                        false, // This exact local player was just eliminated.
                    );
                    self.set_owned_control_bar_scheme("Observer");
                }
            }
        }

        // Wave 553: prefer presentation local_player residual when installed.
        let local_player_id = self.presentation_or_boot_local_player_id();
        let mut observer_notified = false;
        for event in alliance_events {
            let is_local = local_player_id == Some(event.player_id);
            if !is_local && local_player_id.is_some() {
                continue;
            }
            if !is_local && observer_notified {
                continue;
            }

            let (key, fallback) = match event.state {
                AllianceState::AlliedVictory if is_local => {
                    ("hud.message.allied_victory", "Your alliance has triumphed!")
                }
                AllianceState::AlliedDefeat if is_local => (
                    "hud.message.allied_defeat",
                    "Your alliance has been defeated!",
                ),
                AllianceState::AlliedVictory => (
                    "hud.message.observer_allied_victory",
                    "An alliance has won the battle.",
                ),
                AllianceState::AlliedDefeat => (
                    "hud.message.observer_allied_defeat",
                    "An alliance has been defeated.",
                ),
                AllianceState::Active => continue,
            };

            let message = localization::localize(key, fallback);
            self.host_push_info_message(&message);
            // Wave 538: when presentation freeze is installed, route radar/UI SFX
            // through HUD + audio subsystem (no GameLogic dual-write mid-frame).
            // Boot/menu residual still uses host queue/play_ui_sound.
            if self.last_presentation_frame.is_some() {
                // Wave 538/539: shared presentation UI notify residual.
                self.notify_presentation_ui_message(&message);
            } else {
                // Wave 566: boot residual via notify_boot_ui_message helper.
                let team = self.ui_player_team(event.player_id);
                self.notify_boot_ui_message(&message, team);
            }
            if !is_local {
                observer_notified = true;
            }
        }

        // C++ VictoryConditions.cpp:128-160 only sets m_endFrame +
        // m_singleAllianceRemaining. Game continues as observer; MultiplayerScripts.scb
        // MULTIPLAYER_ALLIED_VICTORY/DEFEAT drive movies/end timers. ScoreScreen comes
        // from MSG_CLEAR_GAME_DATA (QuitMenu / ScriptEngine timer), not evaluate.
        // Live leftover TheVictoryConditions is written by evaluate(); do not pause
        // or request_state_change(Victory/Defeat) via presentation_or_boot_victory_winner.
    }

    /// Wave 598: InGame HUD presentation residual.
    ///
    /// Prefers last presentation freeze for HUD/EVA/ControlBar; boot residual
    /// without freeze uses `ui_local_economy`. Also advances HUD/diplomacy/chat
    /// panels and placement cursors for the InGame state only.
    pub(in crate::cnc_game_engine) fn host_apply_ingame_hud_from_presentation(&mut self, dt: f32) {
        // Wave 598: InGame HUD presentation residual.
        if self.current_state != GameState::InGame {
            return;
        }
        // Update HUD + ControlBar selection panel from presentation when available
        // (resources + minimap + selection health). ControlBar health is snapshot-owned.
        if let Some(pres) = self.last_presentation_frame.clone() {
            let selection = pres.selected_unit_display_infos();
            self.apply_presentation_to_huds(&pres, selection.clone());
            // Presentation audio already dispatched via dispatch_audio_events_direct
            // (BuildingComplete/UnitReady/UpgradeComplete). Do not dual-play engine SFX.
            self.sync_eva_messages_from_presentation(&pres);
            #[cfg(feature = "game_client")]
            self.host_apply_presentation_control_bar(&pres, &selection);
        } else {
            // Wave 238: boot residual via ui_local_economy (no &Player dual-read).
            let (money, power, max_power) = self.ui_local_economy();
            self.game_hud_mut()
                .update_resources(money, power, max_power);
        }

        if dt.is_finite() {
            // UIManager advances this HUD once in the post-presentation pass.
            self.diplomacy_panel.update(dt);
            self.chat_panel.update(dt);
            self.sync_pending_structure_placement_cursor();
            self.sync_pending_map_command_radius_cursor();
        } else {
            warn!(
                "Skipping Game HUD update due to non-finite delta time: {}",
                dt
            );
        }
    }

    /// Complete each actual logic step before publishing the outer frame.
    pub(super) fn host_run_fast_forward_loop(
        &mut self,
        dt: f32,
        ff_steps: usize,
        headless_step_budget: Option<usize>,
    ) -> std::result::Result<bool, String> {
        // Cheap early frames can cover several seconds in one batch.
        // In a busy battle, hand control back to the UI after ~12 ms.
        // Always finish the current frame, using the same fixed logic dt.
        let seek_started = self.replay_seek_target.map(|_| std::time::Instant::now());
        for step in 0..ff_steps {
            if step != 0 && seek_started.is_some_and(|start| {
                start.elapsed() >= std::time::Duration::from_millis(12)
            }) {
                break;
            }
            if self.replay_seek_target.is_some_and(|target| self.game_logic.frame >= target) {
                self.replay_seek_target = None;
                break;
            }
            let (_, interrupted) =
                self.drive_native_command_phase(dt, headless_step_budget, false)?;
            self.dispatch_game_logic_audio_events();
            if interrupted {
                self.replay_seek_target = None;
                return Ok(true);
            }
        }
        if self.replay_seek_target.is_some_and(|target| self.game_logic.frame >= target) {
            self.replay_seek_target = None;
        }
        Ok(false)
    }

    /// Publish the completed simulation step and dispatch its client events.
    pub(in crate::cnc_game_engine) fn host_finalize_presentation_after_logic(
        &mut self,
    ) -> Result<(), String> {
        if super::sim_worker::sim_thread_requested()
            && !self.async_full_tick_eligible()
            && self.current_state == GameState::InGame
            && self.last_presentation_frame.is_some()
            && self.replay_seek_target.is_none()
            && self.golden_capture.is_none()
        {
            // Now that `GameLogic` has overlapped the previous Metal submit,
            // fence and apply the already-built `PublishedTick` from `SimWorker`.
            // The new tick's publish is submitted at the end of `drive_frame_update`
            // so it overlaps `render()`.
            let _ = self.apply_pending_sim_worker_tick()?;
            return Ok(());
        }
        self.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        // Native ControlBar pause requests are admitted once by
        // host_tick_control_bar_bridge; never poll a standalone Core UI queue.
        // Wave 589: presentation finalize residual.
        // Client particle systems are created at their authored source point
        // (FXList.cpp:580-584); presentation frames only observe them.
        let mut pres = self.host_build_sim_presentation(true)?;
        // Pre-resolve GameLogic-owned audio and tick metadata on the simulation
        // side while the previous Metal frame finishes submitting; the main/audio
        // thread consumes them without borrowing GameLogic.
        let audio_observer = self.receiving_audio_observer_target();
        let audio_packet = pres.resolve_audio_events_from_logic(&self.game_logic, audio_observer);
        let tick_meta = std::sync::Arc::new(self.capture_published_tick_meta(&pres));
        // Snapshot extraction is CPU-only. Let it run while the previous
        // Metal frame is submitted. Fence before touching shared GPU resources
        // or attaching client/render-owned presentation artifacts.
        #[cfg(target_os = "macos")]
        {
            let wait_start = self.runtime_host_update_timings.as_ref().map(|_| Instant::now());
            self.ww3d.lock().wait_for_window_submit();
            if let Some((timings, started)) = self.runtime_host_update_timings.as_mut().zip(wait_start) {
                timings.submit_wait = started.elapsed();
            }
        }
        self.host_attach_client_presentation_state(&mut pres);
        self.clear_completed_builder_sites(&pres);
        #[cfg(feature = "game_client")]
        if let Some(terrain) = self.render_pipeline.native_terrain_mut() {
            pres.observe_surface_motion(terrain);
        }
        #[cfg(gpui_menu_native)]
        self.observe_modern_damage(&pres);
        // Presentation → audio subsystem directly (no GameLogic borrow or dual-write).
        let audio_n = crate::presentation_frame::PresentationFrame::dispatch_pre_resolved_audio_events(
            self.subsystem_manager
                .get_mut::<crate::subsystem_manager::AudioManagerSubsystem>()
                .expect("initialized engine audio subsystem"),
            audio_packet,
        );
        if audio_n > 0 {
            log::trace!("presentation audio events dispatched: {audio_n}");
        }
        self.last_presentation_frame = Some(pres.into());
        self.last_tick_meta = Some(tick_meta);
        self.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        // Wave 844: keep host sim residuals current for freeze-miss peels.
        self.host_refresh_match_sim_residuals_from_logic();

        // Wave 568: InGame script FPS residual via helper.
        self.apply_ingame_script_fps_limit_residual();
        Ok(())
    }

    /// Wave 586/587: GameClient presentation shell tick residual.
    ///
    /// Host path:
    /// 1. advances client device residual from Main-injected THE_MOUSE/THE_KEYBOARD
    ///    (`update_input` = device frame bookkeeping only — **not** a second OS poll)
    /// 2. applies frozen presentation FOW/pose/cinematic residual
    /// 3. `update_presentation_shell` (local drawable modules + UI/message pump)
    ///
    /// Full `GameClient::update()` stays disconnected on purpose:
    /// - Main owns OS intake → inject_* → commands (no dual OS event ownership)
    /// - Main owns audio dispatch from PresentationFrame (no dual `update_audio`)
    /// - Main `RenderPipeline` is sole 3D present (no dual `draw_display`)
    /// - full `update()` also `finish_frame_timing` sleeps — would double-pace host frames
    /// Wave 876: `update_presentation_shell` no longer sleeps; Main sole frame pace.
    /// Dual-world registry path remains available inside GameClient when
    /// `OBJECT_REGISTRY` is populated (opt-in bridge); production host keeps it empty.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_tick_game_client_presentation_shell(&mut self) {
        if let Err(error) = self.native_display.require_shell_slot() {
            log::error!("Native Client prefix rejected: {error}");
            self.native_display.fail_shell(error);
            return;
        }
        let tick_meta = self
            .last_tick_meta
            .clone()
            .filter(|meta| meta.epoch == self.host_direct_visual_world_epoch);
        let (draw_icon_ui, lighting_owned, weather_is_snowy) = if let Some(meta) = &tick_meta {
            (meta.draw_icon_ui, Some(meta.lighting.clone()), meta.weather_is_snowy)
        } else {
            (
                self.game_logic.get_draw_icon_ui(),
                None,
                self.game_logic.weather_state().is_snowy(),
            )
        };
        self.game_client.admit_draw_icon_ui(draw_icon_ui);
        let lighting = lighting_owned
            .as_ref()
            .unwrap_or_else(|| self.game_logic.lighting_rules());
        self.game_client
            .set_session_model_environment(lighting, weather_is_snowy);
        // C++ GameLogic::update setFrame(TheGameLogic->getFrame()) before client update.
        // Extra presents with the same host frame freeze drawable/FX time.
        // The actual client frame is admitted before each logic step, including catch-up.
        // Presentation must retain the last executed frame rather than the next logic frame.
        // Wave 587: process Main-injected device state before shell UI residual.
        // inject_game_client_* already wrote this client's devices from OS events;
        // update_input only runs Keyboard/Mouse::update bookkeeping (no second OS poll).
        if let Err(err) = self.game_client.update_input() {
            log::trace!("GameClient input update failed: {err}");
        }
        if let Some(time_of_day) = self.game_client.take_requested_session_time_of_day() {
            self.push_sim_feedback(super::tick_meta::SimFeedback::SetTimeOfDay(time_of_day));
            self.drain_sim_feedback();
        }
        // Camera/script actions may have changed since the last frozen frame.
        // The receiving session owns this gate; a snapshot cannot override it.
        let presentation_time_frozen = tick_meta.as_ref().map_or_else(
            || native_visual_time::simulation_frozen(&self.game_logic, self.game_paused),
            |meta| meta.time_frozen,
        );
        let logic_frame = self.host_match_logic_frame;
        let new_logic_frame =
            logic_frame.is_some() && logic_frame != self.host_visual_logic_frame_applied;
        let visual_delta = if presentation_time_frozen {
            0.0
        } else if matches!(self.current_state, GameState::InGame | GameState::Paused) {
            let steps = match (logic_frame, self.host_visual_logic_frame_applied) {
                (Some(now), Some(prev)) if now > prev => now - prev,
                (Some(_), None) => 1,
                _ => 0,
            };
            if new_logic_frame {
                self.host_visual_logic_frame_applied = logic_frame;
            }
            steps as f32 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL
        } else {
            self.snow_anim2d_dt_for_present()
        };
        if let Err(error) = self.host_sync_presentation_direct_drawables(presentation_time_frozen) {
            self.native_display
                .fail_shell(format!("Drawable association failed: {error}"));
            return;
        }
        let material_observations = match self.host_prepare_presentation_materials() {
            Ok(observations) => observations,
            Err(error) => {
                self.native_display
                    .fail_shell(format!("Drawable material admission failed: {error}"));
                return;
            }
        };
        let (authored_visibility, delivered_synchronously) = if self
            .last_tick_meta
            .as_ref()
            .is_some_and(|meta| meta.epoch == self.host_direct_visual_world_epoch)
        {
            let needs_take = self.last_tick_meta.as_ref().is_some_and(|meta| {
                !meta.letterbox_visibility.is_empty() || meta.letterbox_delivered_synchronously
            });
            if needs_take {
                if let Some(meta) = self.last_tick_meta.as_mut().map(std::sync::Arc::make_mut) {
                    (
                        std::mem::take(&mut meta.letterbox_visibility),
                        std::mem::take(&mut meta.letterbox_delivered_synchronously),
                    )
                } else {
                    (Vec::new(), false)
                }
            } else {
                (Vec::new(), false)
            }
        } else {
            self.game_logic
                .session_view
                .take_letterbox_visibility_output()
        };
        let has_authored_visibility = delivered_synchronously || !authored_visibility.is_empty();
        for hidden in authored_visibility {
            if hidden {
                self.hide_owned_control_bar(true);
            } else {
                self.show_owned_control_bar(false);
            }
        }
        if let Some(letterbox) = self
            .last_presentation_frame
            .as_ref()
            .map(|frame| frame.cinematic_letterbox)
        {
            // Presentation cinematic letterbox residual → client display.
            let was_letterbox = self.game_client.letterbox_overlay_enabled();
            self.game_client
                .apply_presentation_cinematic_letterbox(letterbox);
            if !has_authored_visibility && was_letterbox != letterbox {
                // Display::enableLetterBox changes View's zoom limit only on
                // the transition; a manual toggle survives ordinary frames.
                self.game_logic
                    .session_view
                    .camera
                    .native_camera
                    .set_zoom_limited(!letterbox);
            }
            // Deliver a transition once; rendering never writes View height.
            if !has_authored_visibility && letterbox && !was_letterbox {
                self.hide_owned_control_bar(true);
            } else if !has_authored_visibility && !letterbox && was_letterbox {
                self.show_owned_control_bar(false);
            }
        }
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            // Military caption residual → InGameUI (duration from freeze).
            self.game_client.apply_presentation_military_caption(
                pres.military_caption.as_deref(),
                pres.military_caption_remaining_ms,
                pres.frame.0,
            );
            // Wave 1060: floating cash/text residual → InGameUI (keep vanish phase).
            let floating: Vec<(String, [f32; 3], (u8, u8, u8, u8), u32, u32)> = pres
                .floating_texts
                .iter()
                .filter(|ft| ft.is_active_at(pres.frame.0))
                .map(|ft| {
                    (
                        ft.text.clone(),
                        [ft.position.x, ft.position.y, ft.position.z],
                        ft.color_rgba,
                        ft.spawn_frame,
                        ft.timeout_frame.saturating_sub(ft.spawn_frame).max(1),
                    )
                })
                .collect();
            self.game_client
                .apply_presentation_floating_texts(&floating);
            let world_anims = pres
                .world_anims
                .iter()
                .map(|animation| animation.native())
                .collect::<Vec<_>>();
            let (promotion_template, is_paused) = if let Some(meta) = &tick_meta {
                (meta.promotion_template.as_deref(), meta.paused)
            } else {
                (
                    self.game_logic.motion_rules.enhanced().then_some(
                        self.game_logic
                            .session_view
                            .definitions
                            .rules
                            .animation_name
                            .as_str(),
                    ),
                    self.game_logic.is_paused(),
                )
            };
            self.game_client.set_grouped_promotion_template(promotion_template);
            self.game_client.apply_presentation_world_anims(
                self.host_direct_visual_world_epoch,
                pres.frame.0,
                is_paused,
                &world_anims,
            );
            let sw_timers: Vec<(String, String, bool)> =
                if !pres.superweapon_display_enabled
                    || !pres.superweapon_timers.iter().any(|t| t.unlocked)
                {
                    Vec::new()
                } else {
                    let mut text = write_or_recover(self.game_client.game_text_store());
                    pres.superweapon_timers
                        .iter()
                        .filter(|t| t.unlocked)
                        .map(|t| {
                            let key = format!("GUI:{}", t.template_name);
                            let localized = text.fetch_owned(&key);
                            let decorated = superweapon_timer_strip_name(pres, t);
                            (
                                decorated.replacen(&key, &localized, 1),
                                superweapon_countdown_text(t.remaining),
                                t.ready,
                            )
                        })
                        .collect()
                };
            self.game_client
                .apply_presentation_superweapon_timers(&sw_timers);

            // Cinematic text residual → W3DDisplay caption (not HUD chat).
            self.game_client.apply_presentation_cinematic_text(
                pres.cinematic_text.as_deref(),
                pres.cinematic_text_remaining_ms,
                pres.cinematic_font.as_deref(),
            );
            // Wave 964: selection residual for InGameUI host empty dual-world path.
            let selected = if pres.selected.len() <= 8 {
                SelectedLookup::Slice(&pres.selected)
            } else {
                let mut set =
                    game_engine::common::fast_hash::FxHashSet::with_capacity_and_hasher(
                        pres.selected.len(),
                        Default::default(),
                    );
                set.extend(pres.selected.iter().copied());
                SelectedLookup::Set(set)
            };
            let selection_unchanged = self
                .game_client
                .in_game_ui_subsystem()
                .is_some_and(|ui| {
                    presentation_selection_matches(
                        ui.presentation_selection_residual(),
                        pres,
                        &selected,
                    )
                });
            if !selection_unchanged {
                let sel_units: Vec<game_client::gui::ingame_ui::PresentationSelectedUnitResidual> =
                    if pres.selected.is_empty() {
                        Vec::new()
                    } else {
                        pres.objects
                            .iter()
                            .filter(|o| !o.destroyed && selected.contains(o.id))
                            .map(|o| {
                                let health_pct = if o.health_max > 0.0 {
                                    (o.health_current / o.health_max).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                game_client::gui::ingame_ui::PresentationSelectedUnitResidual {
                                    object_id: o.id.0,
                                    template_name: o.template_name.clone(),
                                    position: [o.position.x, o.position.y, o.position.z],
                                    health_pct,
                                    kind_names: Self::presentation_kind_names(
                                        &self.kind_name_cache,
                                        &o.kind_of,
                                    ),
                                    // Wave 1040: selection HUD legality residual.
                                    destroyed: o.destroyed,
                                    sold: o.sold,
                                    unselectable: o.unselectable,
                                    masked: o.masked,
                                    effectively_stealthed: o.effectively_stealthed,
                                    team_name: o.team.get_name().to_owned(),
                                }
                            })
                            .collect()
                    };
                self.game_client
                    .apply_presentation_selection_residual(sel_units);
            }

            // Wave 966: full unit catalog residual for host select-similar.
            // Wave 1055: reverse map object_id → control group (lowest group wins).
            let empty_hotkeys = game_engine::common::fast_hash::FxHashMap::default();
            let fallback_hotkeys: game_engine::common::fast_hash::FxHashMap<u32, i8>;
            let (object_hotkey_group, supply_box_value) = if let Some(meta) = &tick_meta {
                (&meta.object_hotkey_group, meta.supply_box_value)
            } else {
                fallback_hotkeys = if let Some(hotkey_squads) = self
                    .game_logic
                    .get_player(self.current_player_id)
                    .map(|player| &player.hotkey_squads)
                {
                    let total_entries: usize = hotkey_squads.iter().map(Vec::len).sum();
                    if total_entries == 0 {
                        Default::default()
                    } else {
                        let mut map =
                            game_engine::common::fast_hash::FxHashMap::with_capacity_and_hasher(
                                total_entries,
                                Default::default(),
                            );
                        for (group, ids) in hotkey_squads.iter().enumerate() {
                            let g = i8::try_from(group).unwrap_or(-1);
                            if g < 0 {
                                continue;
                            }
                            for id in ids {
                                map.entry(id.0).or_insert(g);
                            }
                        }
                        map
                    }
                } else {
                    empty_hotkeys
                };
                (&fallback_hotkeys, self.game_logic.supply_box_value())
            };
            if self.game_client.in_game_ui_subsystem().is_some() {
                use crate::unit_control::UnitControlSystem;
                let build_entry = |
                    o: &crate::presentation_frame::RenderableObject,
                    kind_names: std::sync::Arc<Vec<String>>,
                    hotkey_group: i8,
                    caption: &str,
                | game_client::gui::ingame_ui::PresentationUnitCatalogEntry {
                    object_id: o.id.0,
                    template_name: o.template_name.clone(),
                    team_name: o.team.get_name().to_owned(),
                    selectable: UnitControlSystem::presentation_is_selectable(o),
                    position: [o.position.x, o.position.y, o.position.z],
                    orientation: o.orientation,
                    disabled: o.disabled,
                    under_construction: o.under_construction,
                    construction_percent: o.construction_percent.clamp(0.0, 1.0),
                    max_garrison: (o.max_garrison as u32).min(u16::MAX as u32) as u16,
                    occupant_count: (o.occupant_count as u32).min(u16::MAX as u32) as u16,
                    rappeller_count: o.rappeller_count,
                    ocl_timer_seconds: o.ocl_timer_seconds,
                    sold: o.sold,
                    script_unsellable: o.script_unsellable,
                    unselectable: o.unselectable,
                    destroyed: o.destroyed,
                    masked: o.masked,
                    effectively_stealthed: o.effectively_stealthed,
                    disguised: o.disguised,
                    disguise_as_template: o.disguise_as_template.clone(),
                    disguise_as_team: o.disguise_as_team.map(|t| t.get_name().to_owned()),
                    kind_names,
                    special_power_ready: o.special_power_ready,
                    special_power_module_states: o.special_power_module_states.to_vec(),
                    airborne_target: o.airborne_target
                        || o.kind_of.iter().any(|k| k.name() == "Aircraft"),
                    shroud_status: presentation_shroud_status(o.fow_visibility),
                    slaver_object_id: o.producer_id.map(|id| id.0),
                    health_current: o.health_current,
                    health_maximum: if o.health_max > 0.0 {
                        o.health_max
                    } else {
                        1.0
                    },
                    veterancy_overlay: presentation_veterancy_overlay(o.veterancy)
                        .map(str::to_owned),
                    production_progress: o.production_queue.first().map(|p| p.progress_ratio),
                    production_template: o
                        .production_queue
                        .first()
                        .map(|p| p.template_name.clone()),
                    production_paused: o.production_paused,
                    command_set_name: if !o.command_set_name.is_empty() {
                        o.command_set_name.clone()
                    } else {
                        o.command_set_override.clone()
                    },
                    hotkey_group,
                    caption: caption.to_owned(),
                    warehouse_cash_value: (o.dock_kind
                        == crate::game_logic::DockKind::SupplyWarehouse)
                        .then(|| o.authored_warehouse_boxes.wrapping_mul(supply_box_value)),
                };
                let kind_cache = &self.kind_name_cache;
                let beacon_captions = tick_meta.as_ref().map(|meta| &meta.beacon_captions);
                let beacon_client = &self.game_logic.beacon_client;
                let mut changed = false;
                // `BasicDrawable` initializes presentation_hotkey_group = -1 and
                // presentation_sold = false, so stamping is only observable for
                // entries whose hotkey/sold values actually changed or that
                // were never stamped (replaced/pushed with non-default values).
                let mut drawable_stamps_changed = false;
                {
                    let catalog = self
                        .game_client
                        .presentation_unit_catalog_entries_mut()
                        .expect("ui subsystem presence checked above");
                    let mut write = 0usize;
                    for o in pres.objects.iter().filter(|o| !o.destroyed) {
                        let hotkey = object_hotkey_group.get(&o.id.0).copied().unwrap_or(-1);
                        let caption = if let Some(captions) = beacon_captions {
                            captions
                                .get(&crate::game_logic::ObjectId(o.id.0))
                                .map(String::as_str)
                                .unwrap_or("")
                        } else {
                            beacon_client
                                .caption(crate::game_logic::ObjectId(o.id.0))
                                .unwrap_or("")
                        };
                        if write < catalog.len() && catalog[write].object_id == o.id.0 {
                            if !catalog_entry_matches_object(
                                &catalog[write],
                                o,
                                hotkey,
                                supply_box_value,
                                caption,
                            ) {
                                changed = true;
                                if catalog[write].hotkey_group != hotkey
                                    || catalog[write].sold != o.sold
                                {
                                    drawable_stamps_changed = true;
                                }
                                let kind_names = Self::presentation_kind_names(
                                    kind_cache,
                                    &o.kind_of,
                                );
                                update_catalog_entry_in_place(
                                    &mut catalog[write],
                                    o,
                                    hotkey,
                                    supply_box_value,
                                    caption,
                                    kind_names,
                                );
                            }
                        } else {
                            let kind_names = Self::presentation_kind_names(
                                kind_cache,
                                &o.kind_of,
                            );
                            let fresh = build_entry(o, kind_names, hotkey, caption);
                            if hotkey != -1 || o.sold {
                                drawable_stamps_changed = true;
                            }
                            if write < catalog.len() {
                                catalog[write] = fresh;
                            } else {
                                catalog.push(fresh);
                            }
                            changed = true;
                        }
                        write += 1;
                    }
                    if catalog.len() != write {
                        catalog.truncate(write);
                        changed = true;
                    }
                }
                if changed {
                    self.game_client
                        .finish_presentation_unit_catalog_sync(drawable_stamps_changed);
                }
            }
            // Wave 968: local team residual for host mouseover/ownership path.
            let local_team = self.presentation_or_boot_local_team().get_name();
            let local_team_unchanged = self
                .game_client
                .in_game_ui_subsystem()
                .is_some_and(|ui| ui.presentation_local_team_name() == local_team);
            if !local_team_unchanged {
                self.game_client
                    .apply_presentation_local_team_name(local_team);
            }
        }
        // PRES_SHELL_ONLY_DRAWABLE_TICK: client modules via update_drawables_local.
        // Wave 862: presentation pose/shroud/caption residual already applied above.
        // Do not call full update_drawables — double-ticks and overwrites presentation FOW.
        // Boot/loading without freeze still uses the same shell tick (empty registry early-out).
        let frames = game_client::core::game_client::NativeParticleFrames {
            logic_frame: tick_meta
                .as_ref()
                .map_or(self.game_logic.frame, |meta| meta.frame),
            client_frame: self.game_client.get_frame(),
        };
        let native_mode = self.receiving_menu_world_facts().game_mode;
        let begin_result = if let Some(meta) = tick_meta.as_deref().filter(|m| m.draw_view.is_some()) {
            let mut world = SnapshotClientWorld {
                meta,
                pres: self.last_presentation_frame.as_deref(),
            };
            self.game_client
                .try_begin_presentation_shell_with_owned_visual_time_and_ambient(
                    visual_delta,
                    frames,
                    &material_observations,
                    native_mode,
                    &mut world,
                )
        } else {
            let mut world = ClientWorldLoan {
                logic: &mut self.game_logic,
                paused: self.game_paused,
            };
            self.game_client
                .try_begin_presentation_shell_with_owned_visual_time_and_ambient(
                    visual_delta,
                    frames,
                    &material_observations,
                    native_mode,
                    &mut world,
                )
        };
        match begin_result {
            Ok(step) => {
                if let Err(error) = self.native_display.queue_shell(
                    step,
                    material_observations,
                    self.host_direct_visual_world_epoch,
                    frames.client_frame,
                ) {
                    self.native_display.fail_shell(error);
                }
            }
            Err(error) => self
                .native_display
                .fail_shell(format!("Client prefix failed: {error}")),
        }
    }
}

#[cfg(feature = "game_client")]
enum SelectedLookup<'a> {
    Slice(&'a [crate::game_logic::ObjectId]),
    Set(game_engine::common::fast_hash::FxHashSet<crate::game_logic::ObjectId>),
}

#[cfg(feature = "game_client")]
impl SelectedLookup<'_> {
    fn contains(&self, id: crate::game_logic::ObjectId) -> bool {
        match self {
            Self::Slice(slice) => slice.contains(&id),
            Self::Set(set) => set.contains(&id),
        }
    }
}

#[cfg(feature = "game_client")]
fn presentation_shroud_status(
    v: crate::fow_rendering::ObjectVisibility,
) -> generals_sim::object::ObjectShroudStatus {
    use generals_sim::object::ObjectShroudStatus;
    if v.visibility_alpha >= 0.95 {
        ObjectShroudStatus::Clear
    } else if v.is_explored >= 0.5 || v.visibility_alpha > 0.05 {
        if v.visibility_alpha >= 0.5 {
            ObjectShroudStatus::PartialClear
        } else {
            ObjectShroudStatus::Fogged
        }
    } else {
        ObjectShroudStatus::Shrouded
    }
}

#[cfg(feature = "game_client")]
fn presentation_veterancy_overlay(
    veterancy: crate::presentation_frame::PresentationVeterancy,
) -> Option<&'static str> {
    use crate::presentation_frame::PresentationVeterancy as PV;
    match veterancy {
        PV::Veteran => Some("SSChevron1L"),
        PV::Elite => Some("SSChevron2L"),
        PV::Heroic => Some("SSChevron3L"),
        PV::Rookie => None,
    }
}

#[cfg(feature = "game_client")]
fn special_power_states_match(
    a: &[generals_presentation::SpecialPowerModulePresentationState],
    b: &[generals_presentation::SpecialPowerModulePresentationState],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(lhs, rhs)| {
            lhs.template_name == rhs.template_name
                && lhs.ready == rhs.ready
                && lhs.percent_ready.to_bits() == rhs.percent_ready.to_bits()
                && lhs.in_use == rhs.in_use
                && lhs.detonate_without_charges == rhs.detonate_without_charges
        })
}

#[cfg(feature = "game_client")]
fn presentation_selection_matches(
    existing: &[game_client::gui::ingame_ui::PresentationSelectedUnitResidual],
    pres: &crate::presentation_frame::PresentationFrame,
    selected: &SelectedLookup<'_>,
) -> bool {
    if pres.selected.is_empty() {
        return existing.is_empty();
    }
    let mut existing_iter = existing.iter();
    for o in pres
        .objects
        .iter()
        .filter(|o| !o.destroyed && selected.contains(o.id))
    {
        let Some(entry) = existing_iter.next() else {
            return false;
        };
        let health_pct = if o.health_max > 0.0 {
            (o.health_current / o.health_max).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let matches = entry.object_id == o.id.0
            && entry.template_name == o.template_name
            && entry.position[0].to_bits() == o.position.x.to_bits()
            && entry.position[1].to_bits() == o.position.y.to_bits()
            && entry.position[2].to_bits() == o.position.z.to_bits()
            && entry.health_pct.to_bits() == health_pct.to_bits()
            && entry.kind_names.len() == o.kind_of.len()
            && entry
                .kind_names
                .iter()
                .map(String::as_str)
                .eq(o.kind_of.iter().map(|k| k.name()))
            && entry.destroyed == o.destroyed
            && entry.sold == o.sold
            && entry.unselectable == o.unselectable
            && entry.masked == o.masked
            && entry.effectively_stealthed == o.effectively_stealthed
            && entry.team_name == o.team.get_name();
        if !matches {
            return false;
        }
    }
    existing_iter.next().is_none()
}

#[cfg(feature = "game_client")]
/// True when the stored entry already equals what a full catalog
/// rebuild would construct for this object.
fn catalog_entry_matches_object(
    entry: &game_client::gui::ingame_ui::PresentationUnitCatalogEntry,
    o: &crate::presentation_frame::RenderableObject,
    hotkey_group: i8,
    supply_box_value: i32,
    caption: &str,
) -> bool {
    use crate::unit_control::UnitControlSystem;
    let command_set_name = if !o.command_set_name.is_empty() {
        o.command_set_name.as_str()
    } else {
        o.command_set_override.as_str()
    };
    let health_maximum = if o.health_max > 0.0 {
        o.health_max
    } else {
        1.0
    };
    let warehouse_cash_value = (o.dock_kind == crate::game_logic::DockKind::SupplyWarehouse)
        .then(|| o.authored_warehouse_boxes.wrapping_mul(supply_box_value));
    let production_head = o.production_queue.first();
    entry.object_id == o.id.0
        && entry.template_name == o.template_name
        && entry.team_name == o.team.get_name()
        && entry.selectable == UnitControlSystem::presentation_is_selectable(o)
        && entry.position[0].to_bits() == o.position.x.to_bits()
        && entry.position[1].to_bits() == o.position.y.to_bits()
        && entry.position[2].to_bits() == o.position.z.to_bits()
        && entry.orientation.to_bits() == o.orientation.to_bits()
        && entry.disabled == o.disabled
        && entry.under_construction == o.under_construction
        && entry.construction_percent.to_bits()
            == o.construction_percent.clamp(0.0, 1.0).to_bits()
        && entry.max_garrison == (o.max_garrison as u32).min(u16::MAX as u32) as u16
        && entry.occupant_count == (o.occupant_count as u32).min(u16::MAX as u32) as u16
        && entry.rappeller_count == o.rappeller_count
        && entry.ocl_timer_seconds == o.ocl_timer_seconds
        && entry.sold == o.sold
        && entry.script_unsellable == o.script_unsellable
        && entry.unselectable == o.unselectable
        && entry.destroyed == o.destroyed
        && entry.masked == o.masked
        && entry.effectively_stealthed == o.effectively_stealthed
        && entry.disguised == o.disguised
        && entry.disguise_as_template == o.disguise_as_template
        && entry.disguise_as_team.as_deref() == o.disguise_as_team.map(|t| t.get_name())
        && entry.kind_names.len() == o.kind_of.len()
        && entry
            .kind_names
            .iter()
            .map(String::as_str)
            .eq(o.kind_of.iter().map(|k| k.name()))
        && entry.special_power_ready == o.special_power_ready
        && special_power_states_match(
            &entry.special_power_module_states,
            &o.special_power_module_states,
        )
        && entry.airborne_target
            == (o.airborne_target || o.kind_of.iter().any(|k| k.name() == "Aircraft"))
        && entry.shroud_status == presentation_shroud_status(o.fow_visibility)
        && entry.slaver_object_id == o.producer_id.map(|id| id.0)
        && entry.health_current.to_bits() == o.health_current.to_bits()
        && entry.health_maximum.to_bits() == health_maximum.to_bits()
        && entry.veterancy_overlay.as_deref() == presentation_veterancy_overlay(o.veterancy)
        && entry.production_progress.map(f32::to_bits)
            == production_head.map(|p| p.progress_ratio.to_bits())
        && entry.production_template.as_deref()
            == production_head.map(|p| p.template_name.as_str())
        && entry.production_paused == o.production_paused
        && entry.command_set_name == command_set_name
        && entry.hotkey_group == hotkey_group
        && entry.caption == caption
        && entry.warehouse_cash_value == warehouse_cash_value
}

#[inline]
fn catalog_assign_string(dst: &mut String, src: &str) {
    if dst != src {
        dst.clear();
        dst.push_str(src);
    }
}

#[inline]
fn catalog_assign_opt_string(dst: &mut Option<String>, src: Option<&str>) {
    if dst.as_deref() != src {
        *dst = src.map(str::to_owned);
    }
}

/// Mutate one catalog entry field-wise so it equals a full rebuild's output,
/// allocating only for string/vector fields whose values actually changed.
fn update_catalog_entry_in_place(
    entry: &mut game_client::gui::ingame_ui::PresentationUnitCatalogEntry,
    o: &crate::presentation_frame::RenderableObject,
    hotkey_group: i8,
    supply_box_value: i32,
    caption: &str,
    kind_names: std::sync::Arc<Vec<String>>,
) {
    use crate::unit_control::UnitControlSystem;
    catalog_assign_string(&mut entry.template_name, &o.template_name);
    catalog_assign_string(&mut entry.team_name, o.team.get_name());
    entry.selectable = UnitControlSystem::presentation_is_selectable(o);
    entry.position = [o.position.x, o.position.y, o.position.z];
    entry.orientation = o.orientation;
    entry.disabled = o.disabled;
    entry.under_construction = o.under_construction;
    entry.construction_percent = o.construction_percent.clamp(0.0, 1.0);
    entry.max_garrison = (o.max_garrison as u32).min(u16::MAX as u32) as u16;
    entry.occupant_count = (o.occupant_count as u32).min(u16::MAX as u32) as u16;
    entry.rappeller_count = o.rappeller_count;
    entry.ocl_timer_seconds = o.ocl_timer_seconds;
    entry.sold = o.sold;
    entry.script_unsellable = o.script_unsellable;
    entry.unselectable = o.unselectable;
    entry.destroyed = o.destroyed;
    entry.masked = o.masked;
    entry.effectively_stealthed = o.effectively_stealthed;
    entry.disguised = o.disguised;
    catalog_assign_opt_string(&mut entry.disguise_as_template, o.disguise_as_template.as_deref());
    catalog_assign_opt_string(
        &mut entry.disguise_as_team,
        o.disguise_as_team.map(|t| t.get_name()),
    );
    // The kind-name cache is content-keyed, so pointer equality implies value
    // equality; assigning the cached arc matches a full rebuild exactly.
    if !std::sync::Arc::ptr_eq(&entry.kind_names, &kind_names) {
        entry.kind_names = kind_names;
    }
    entry.special_power_ready = o.special_power_ready;
    if !special_power_states_match(
        &entry.special_power_module_states,
        &o.special_power_module_states,
    ) {
        entry.special_power_module_states = o.special_power_module_states.to_vec();
    }
    entry.airborne_target =
        o.airborne_target || o.kind_of.iter().any(|k| k.name() == "Aircraft");
    entry.shroud_status = presentation_shroud_status(o.fow_visibility);
    entry.slaver_object_id = o.producer_id.map(|id| id.0);
    entry.health_current = o.health_current;
    entry.health_maximum = if o.health_max > 0.0 {
        o.health_max
    } else {
        1.0
    };
    catalog_assign_opt_string(
        &mut entry.veterancy_overlay,
        presentation_veterancy_overlay(o.veterancy),
    );
    let production_head = o.production_queue.first();
    entry.production_progress = production_head.map(|p| p.progress_ratio);
    catalog_assign_opt_string(
        &mut entry.production_template,
        production_head.map(|p| p.template_name.as_str()),
    );
    entry.production_paused = o.production_paused;
    let command_set_name = if !o.command_set_name.is_empty() {
        o.command_set_name.as_str()
    } else {
        o.command_set_override.as_str()
    };
    catalog_assign_string(&mut entry.command_set_name, command_set_name);
    entry.hotkey_group = hotkey_group;
    catalog_assign_string(&mut entry.caption, caption);
    entry.warehouse_cash_value = (o.dock_kind == crate::game_logic::DockKind::SupplyWarehouse)
        .then(|| o.authored_warehouse_boxes.wrapping_mul(supply_box_value));
}


#[cfg(test)]
mod catalog_in_place_tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    fn sample_object(name: &str) -> crate::presentation_frame::RenderableObject {
        let mut logic = GameLogic::new();
        let mut t = ThingTemplate::new(name);
        t.add_kind_of(KindOf::Infantry);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert(name.into(), t);
        logic
            .create_object(name, Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
            .expect("fixture object");
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        frame
            .objects
            .iter()
            .find(|o| o.template_name == name)
            .cloned()
            .expect("fixture renderable")
    }

    fn fresh_entry(
        o: &crate::presentation_frame::RenderableObject,
        hotkey: i8,
        supply: i32,
        caption: &str,
    ) -> game_client::gui::ingame_ui::PresentationUnitCatalogEntry {
        let kind_names = std::sync::Arc::new(
            o.kind_of.iter().map(|k| k.name().to_owned()).collect::<Vec<_>>(),
        );
        let mut entry = game_client::gui::ingame_ui::PresentationUnitCatalogEntry {
            object_id: 0,
            template_name: String::new(),
            team_name: String::new(),
            selectable: false,
            position: [0.0; 3],
            orientation: 0.0,
            disabled: false,
            under_construction: false,
            construction_percent: 0.0,
            max_garrison: 0,
            occupant_count: 0,
            rappeller_count: 0,
            ocl_timer_seconds: 0,
            sold: false,
            script_unsellable: false,
            unselectable: false,
            destroyed: false,
            masked: false,
            effectively_stealthed: false,
            disguised: false,
            disguise_as_template: None,
            disguise_as_team: None,
            kind_names,
            special_power_ready: false,
            special_power_module_states: Vec::new(),
            airborne_target: false,
            shroud_status: presentation_shroud_status(o.fow_visibility),
            slaver_object_id: None,
            health_current: 0.0,
            health_maximum: 1.0,
            veterancy_overlay: None,
            production_progress: None,
            production_template: None,
            production_paused: false,
            command_set_name: String::new(),
            hotkey_group: -1,
            caption: String::new(),
            warehouse_cash_value: None,
        };
        entry.object_id = o.id.0;
        update_catalog_entry_in_place(&mut entry, o, hotkey, supply, caption, {
            std::sync::Arc::new(
                o.kind_of.iter().map(|k| k.name().to_owned()).collect::<Vec<_>>(),
            )
        });
        entry
    }

    /// In-place mutation must reach the exact state a full rebuild produces,
    /// across steady-state movement, health/veterancy drift, and disguise or
    /// production template string churn.
    #[test]
    fn in_place_update_matches_full_rebuild_across_field_changes() {
        let base = sample_object("CatalogParityUnit");
        let hotkey = 3i8;
        let supply = 75i32;
        let caption = "beacon text";
        let reference = fresh_entry(&base, hotkey, supply, caption);
        assert!(catalog_entry_matches_object(&reference, &base, hotkey, supply, caption));

        // Steady-state movement: entry starts matching, then the object moves.
        let mut moved = base.clone();
        moved.position.x += 5.0;
        moved.orientation = 0.5;
        moved.health_current -= 10.0;
        assert!(!catalog_entry_matches_object(&reference, &moved, hotkey, supply, caption));
        let mut entry = reference.clone();
        let kind_names = std::sync::Arc::new(
            moved.kind_of.iter().map(|k| k.name().to_owned()).collect::<Vec<_>>(),
        );
        update_catalog_entry_in_place(&mut entry, &moved, hotkey, supply, caption, kind_names);
        assert!(catalog_entry_matches_object(&entry, &moved, hotkey, supply, caption));
        let rebuilt = fresh_entry(&moved, hotkey, supply, caption);
        assert!(
            catalog_entry_matches_object(&entry, &moved, hotkey, supply, caption)
                && entry.template_name == rebuilt.template_name
                && entry.team_name == rebuilt.team_name
                && entry.caption == rebuilt.caption
                && entry.command_set_name == rebuilt.command_set_name
                && entry.disguise_as_template == rebuilt.disguise_as_template
                && entry.veterancy_overlay == rebuilt.veterancy_overlay
                && entry.production_template == rebuilt.production_template
                && entry.kind_names == rebuilt.kind_names,
            "in-place result must equal full rebuild"
        );

        // String churn: disguise + production template + command set.
        let mut churned = moved.clone();
        churned.disguise_as_template = Some("DisguiseTank".to_owned());
        churned.disguised = true;
        churned.command_set_name = "AltCommandSet".to_owned();
        churned.template_name = "RenamedTemplate".to_owned();
        let kind_names = std::sync::Arc::new(
            churned.kind_of.iter().map(|k| k.name().to_owned()).collect::<Vec<_>>(),
        );
        update_catalog_entry_in_place(&mut entry, &churned, hotkey, supply, caption, kind_names);
        let rebuilt = fresh_entry(&churned, hotkey, supply, caption);
        assert!(
            entry.template_name == rebuilt.template_name
                && entry.disguise_as_template == rebuilt.disguise_as_template
                && entry.disguise_as_team == rebuilt.disguise_as_team
                && entry.command_set_name == rebuilt.command_set_name
                && entry.caption == rebuilt.caption
                && entry.kind_names == rebuilt.kind_names,
            "string churn must match full rebuild"
        );
        assert!(catalog_entry_matches_object(&entry, &churned, hotkey, supply, caption));

        // Caption and hotkey residuals.
        assert!(!catalog_entry_matches_object(&entry, &churned, 4, supply, caption));
        assert!(!catalog_entry_matches_object(&entry, &churned, hotkey, supply, "other"));
    }
}
