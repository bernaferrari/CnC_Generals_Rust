use super::*;

#[cfg(feature = "game_client")]
use {
    super::render_ui_presentation::NameCache,
    super::tick_meta::{self, PublishedTickMeta},
    crate::presentation_frame::RenderableObject,
    crate::write_or_recover,
    game_client::core::game_client::{GameClient, NativeClientWorld, NativeParticleFrames},
};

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
            .audio_locality(source)
            .unwrap_or(self.meta.default_audio_locality)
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
        let native_owner = &mut self.render.render_pipeline;
        let graphics = &mut self.render.graphics_system;
        let dead = std::cell::RefCell::new(Vec::new());
        let retired = self
            .control.game_client
            .destroy_presentation_drawables_of_dead_owners(
                self.render.host_direct_visual_world_epoch,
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
                            .poses.direct_host_drawables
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
                .poses.direct_host_drawables
                .retain(|direct| {
                    !direct.resident || dead.binary_search(&direct.object.id.0).is_err()
                });
        };
        if let Some(frame) = self.last_presentation_frame.as_mut() {
            forget(std::sync::Arc::make_mut(frame));
        }
        if let Some(frame) = self.render.render_pipeline.presentation_frame_mut() {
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
        let epoch = self.render.host_direct_visual_world_epoch;
        let published = self.simulation.last_tick_meta.as_mut()
            .and_then(|meta| PublishedTickMeta::take_materials(meta, frame, epoch));
        let pre_resolved = match published {
            Some(batch) => batch?,
            None => {
                let logic = self.game_logic.try_host().ok_or("Material fallback requires host control")?;
                super::presentation_materials::capture_from_logic(logic, frame)?
            }
        };
        let (observations, acks) = super::presentation_materials::apply_to_client(
            pre_resolved,
            &mut self.control.game_client,
            epoch,
        )?;
        if !acks.is_empty() {
            for ack in acks {
                self.push_sim_feedback(ack);
            }
            self.drain_sim_feedback();
        }
        Ok(observations)
    }

    /// boot/render residual — freeze a PresentationFrame if none installed.
    /// Ensures execute never dual-reads live GameLogic mid-draw.
    #[inline]
    pub(in crate::cnc_game_engine) fn host_ensure_presentation_frame_for_render(
        &mut self,
    ) -> Result<(), String> {
        // Boot presentation seed.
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
        if self.render.render_pipeline.presentation_frame().is_some() {
            return Ok(());
        }
        let mut env_frame =
            crate::presentation_frame::PresentationFrame::try_preview_for_hints(
                &mut self.game_logic,
                self.current_player_id,
            )?;
        #[cfg(feature = "game_client")]
        {
            env_frame.dynamic_lights = self.control.game_client.dynamic_lights().to_vec();
        }
        self.render.render_pipeline
            .set_presentation_frame(Some(env_frame.into()));
        Ok(())
    }

    /// Post-presentation client (camera/audio/UI/popup/music).
    ///
    /// After HUD apply: non-Menu camera + SFX cleanup, InGame UI projection,
    /// script camera residual, and presentation-or-boot popup/music/movies.
    pub(in crate::cnc_game_engine) fn host_tick_post_presentation_client(
        &mut self,
        visual_dt: f32,
        dt: f32,
    ) {
        // Post-presentation client.
        // C++ GameClient.cpp:560-565 — snow + Anim2D every client frame.
        self.host_update_cpp_snow_and_anim2d();
        // Update camera
        if self.transition.current_state != GameState::Menu {
            self.update_camera(visual_dt);
        }

        if self.transition.current_state == GameState::InGame {
            self.set_runtime_ui_state_projection(Screen::GameHUD);
            if let Err(err) = self.control.ui_manager.update(dt) {
                warn!("UI manager update failed in playing state: {}", err);
            }
        }

        // Commands already drained in the logic-frame block (before shadow).
        // Script camera requests still apply here after presentation build.
        if self.transition.current_state == GameState::InGame {
            self.apply_pending_script_camera_requests();
        }

        if let Some(pres) = self.last_presentation_frame.clone() {
            let pause = pres.messages.pending_popup_messages.last()
                .map(|popup| (popup.pause, popup.pause_music));
            self.host_reconcile_active_popup_pause(pause);
            self.apply_presentation_movie(&pres);
        }
    }

    /// Deliver each match outcome event once. The latest presentation frame
    /// supplies roster labels while the active world owns the pending events.
    pub(in crate::cnc_game_engine) fn host_broadcast_match_outcome(&mut self) {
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
                // Presentation freeze → HUD radar + audio (no GameLogic dual-write).
                self.notify_presentation_ui_message(&message);
            } else if self.last_presentation_frame.is_some() {
                // Freeze installed but roster miss — fail-closed id-only
                // (no GameLogic dual-write mid-frame).
                info!("Player {} has been defeated", player_id);
            } else if let Some(player) = self.ui_player_info(player_id) {
                // Defeat UI prefers presentation roster helper (boot residual only; no presentation freeze).
                let message = localization::localize_with_args(
                    "hud.message.player_defeated",
                    "{player} has been defeated!",
                    &[("player", player.name.as_str())],
                );
                info!("Player {} ({}) has been defeated", player.name, player_id);
                self.host_push_info_message(&message);
                // Boot residual via notify_boot_ui_message helper.
                self.notify_boot_ui_message(&message, Some(player.team));
            } else {
                // Fail-closed id-only.
                info!("Player {} has been defeated", player_id);
            }
            // C++ VictoryConditions.cpp:201-214 — first local defeat
            // TheRadar->forceOn + SetInGameChatType(EVERYONE).
            if self.presentation_or_boot_local_player_id() == Some(player_id) {
                self.host_game_logic_mut().set_radar_forced(true);
                #[cfg(feature = "game_client")]
                {
                    self.reset_control_bar_for_local_player();
                }
            }
        }

        // Prefer presentation local_player residual when installed.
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
            // When presentation freeze is installed, route radar/UI SFX
            // through HUD + audio subsystem (no GameLogic dual-write mid-frame).
            // Boot/menu residual still uses host queue/play_ui_sound.
            if self.last_presentation_frame.is_some() {
                // Shared presentation UI notify.
                self.notify_presentation_ui_message(&message);
            } else {
                // Boot residual via notify_boot_ui_message helper.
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

    /// InGame HUD presentation.
    ///
    /// Prefers last presentation freeze for HUD/EVA/ControlBar; boot residual
    /// without freeze uses `ui_local_economy`. Also advances HUD/diplomacy/chat
    /// panels and placement cursors for the InGame state only.
    pub(in crate::cnc_game_engine) fn host_apply_ingame_hud_from_presentation(&mut self, dt: f32) {
        // InGame HUD presentation.
        if self.transition.current_state != GameState::InGame {
            return;
        }
        // Update HUD + ControlBar selection panel from presentation when available
        // (resources + minimap + selection health). ControlBar health is snapshot-owned.
        if let Some(pres) = self.last_presentation_frame.clone() {
            self.apply_presentation_to_huds(&pres, pres.selection_rows());
            // Presentation audio already dispatched via dispatch_audio_events_direct
            // (BuildingComplete/UnitReady/UpgradeComplete). Do not dual-play engine SFX.
            self.sync_eva_messages_from_presentation(&pres);
            #[cfg(feature = "game_client")]
            self.host_apply_presentation_control_bar(&pres);
        } else {
            // Boot residual via ui_local_economy (no &Player dual-read).
            let (money, power, max_power) = self.ui_local_economy();
            self.game_hud_mut()
                .update_resources(money, power, max_power);
        }

        if dt.is_finite() {
            // UIManager advances this HUD once in the post-presentation pass.
            self.control.diplomacy_panel.update(dt);
            self.control.chat_panel.update(dt);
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
        let seek_started = self.replay.seek_target.map(|_| crate::platform::MonotonicInstant::now());
        for step in 0..ff_steps {
            if step != 0 && seek_started.is_some_and(|start| {
                start.elapsed() >= std::time::Duration::from_millis(12)
            }) {
                break;
            }
            if self.replay.seek_target.is_some_and(|target| self.game_logic.timing.frame >= target) {
                self.replay.seek_target = None;
                break;
            }
            let (_, interrupted) =
                self.drive_native_command_phase(dt, headless_step_budget, false)?;
            self.dispatch_game_logic_audio_events();
            if interrupted {
                self.replay.seek_target = None;
                return Ok(true);
            }
        }
        if self.replay.seek_target.is_some_and(|target| self.game_logic.timing.frame >= target) {
            self.replay.seek_target = None;
        }
        Ok(false)
    }

    /// Publish the completed simulation step and dispatch its client events.
    pub(in crate::cnc_game_engine) fn host_finalize_presentation_after_logic(
        &mut self,
    ) -> Result<(), String> {
        self.host_finalize_with_receipts(Default::default())
    }

    pub(in crate::cnc_game_engine) fn host_finalize_with_receipts(
        &mut self,
        receipts: crate::cnc_game_engine::sim_worker::DeferredPresentation,
    ) -> Result<(), String> {
        self.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        // Presentation finalize.
        // Client particle systems are created at their authored source point
        // (FXList.cpp:580-584); presentation frames only observe them.
        let mut pres = self.host_build_sim_presentation(true)?;
        // Pre-resolve GameLogic-owned audio and tick metadata on the simulation
        // side while the previous Metal frame finishes submitting; the main/audio
        // thread consumes them without borrowing GameLogic.
        let audio_observer = self.receiving_audio_observer_target();
        let mut audio_packet = pres.resolve_audio_events_from_logic(&self.game_logic, audio_observer);
        if self.replay.seek_target.is_some() {
            audio_packet.retain_seek_controls();
        }
        // Earlier sounds have already been dispatched in tick order.
        receipts.attach(&mut pres);
        let tick_meta = std::sync::Arc::new(self.capture_published_tick_meta(&pres)?);
        // Snapshot extraction is CPU-only. Let it run while the previous
        // Metal frame is submitted. Fence before touching shared GPU resources
        // or attaching client/render-owned presentation artifacts.
        #[cfg(target_os = "macos")]
        {
            let wait_start = self.host.update_timings.as_ref().map(|_| Instant::now());
            self.render.ww3d.lock().wait_for_window_submit();
            if let Some((timings, started)) = self.host.update_timings.as_mut().zip(wait_start) {
                timings.submit_wait = started.elapsed();
            }
        }
        self.host_attach_client_presentation_state(&mut pres);
        self.clear_completed_builder_sites(&pres);
        #[cfg(gpui_menu_native)]
        self.observe_modern_damage(&pres);
        // Presentation → audio subsystem directly (no GameLogic borrow or dual-write).
        let audio_n = self.dispatch_presentation_audio(audio_packet)?;
        if audio_n > 0 {
            log::trace!("presentation audio events dispatched: {audio_n}");
        }
        self.last_presentation_frame = Some(pres.into());
        self.simulation.last_tick_meta = Some(tick_meta);
        self.render.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        // Keep host sim residuals current for freeze-miss peels.
        self.host_refresh_match_sim_from_logic();

        // InGame script FPS residual via helper.
        self.apply_ingame_script_fps_limit();
        Ok(())
    }

    /// Main owns event intake, audio, presentation and frame pacing. Run the
    /// client prefix once, then let the display consume its prepared shell.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_tick_game_client_presentation_shell(&mut self) {
        if let Err(error) = self.prepare_client_shell() {
            self.application.native_display.fail_shell(error);
        }
    }
}

#[cfg(feature = "game_client")]
impl CnCGameEngine {
    fn prepare_client_shell(&mut self) -> Result<(), String> {
        self.application
            .native_display
            .require_shell_slot()
            .inspect_err(|error| {
                log::error!("Native Client prefix rejected: {error}");
            })?;
        let epoch = self.render.host_direct_visual_world_epoch;
        let frozen = self.update_shell_input(epoch);
        let delta = self.presentation_delta(frozen);
        self.host_sync_presentation_direct_drawables(frozen)
            .map_err(|error| format!("Drawable association failed: {error}"))?;
        let materials = self
            .host_prepare_presentation_materials()
            .map_err(|error| format!("Drawable material admission failed: {error}"))?;
        self.sync_cinematic_letterbox(epoch);

        let meta = self
            .simulation
            .last_tick_meta
            .as_deref()
            .filter(|m| self.last_presentation_frame.as_ref().is_some_and(|frame| m.matches(frame, epoch)));
        if let Some(frame) = self.last_presentation_frame.as_deref() {
            let (template, paused) = match meta {
                Some(m) => (m.promotion_template.as_deref(), m.paused),
                None => (
                    tick_meta::promotion_template(&self.game_logic),
                    self.game_logic.is_paused(),
                ),
            };
            apply_frame_overlays(
                &mut self.control.game_client,
                frame,
                epoch,
                template,
                paused,
            );
        }

        let frames = NativeParticleFrames {
            logic_frame: meta.map_or(self.game_logic.timing.frame, |m| m.frame),
            client_frame: self.control.game_client.get_frame(),
        };
        let mode = self.receiving_menu_world_facts().game_mode;
        let mut snapshot;
        let mut live;
        let world: &mut dyn NativeClientWorld =
            if let Some(meta) = meta.filter(|m| m.has_render_snapshot()) {
                snapshot = SnapshotClientWorld {
                    meta,
                    pres: self.last_presentation_frame.as_deref(),
                };
                &mut snapshot
            } else {
                live = ClientWorldLoan {
                    logic: &mut self.game_logic,
                    paused: self.pause.game_paused,
                };
                &mut live
            };
        let step = self
            .control
            .game_client
            .try_begin_presentation_shell_with_owned_visual_time_and_ambient(
                delta, frames, &materials, mode, world,
            )
            .map_err(|error| format!("Client prefix failed: {error}"))?;
        self.application
            .native_display
            .queue_shell(step, materials, epoch, frames.client_frame)
    }

    // Input was already injected by Main. Only advance device bookkeeping.
    fn update_shell_input(&mut self, epoch: u64) -> bool {
        let meta = self
            .simulation
            .last_tick_meta
            .as_deref()
            .filter(|m| self.last_presentation_frame.as_ref().is_some_and(|frame| m.matches(frame, epoch)));
        let (icons, lighting, snow) = match meta {
            Some(m) => (m.draw_icon_ui, &m.lighting, m.weather_is_snowy),
            None => (
                self.game_logic.get_draw_icon_ui(),
                self.game_logic.lighting_rules(),
                self.game_logic.weather_state().is_snowy(),
            ),
        };
        let client = &mut self.control.game_client;
        client.admit_draw_icon_ui(icons);
        client.set_session_model_environment(lighting, snow);
        if let Err(err) = client.update_input() {
            log::trace!("GameClient input update failed: {err}");
        }
        let frozen = meta.map(|m| m.time_frozen);
        frozen.unwrap_or_else(|| {
            native_visual_time::simulation_frozen(&self.game_logic, self.pause.game_paused)
        })
    }

    fn presentation_delta(&mut self, frozen: bool) -> f32 {
        if frozen {
            return 0.0;
        }
        if !matches!(
            self.transition.current_state,
            GameState::InGame | GameState::Paused
        ) {
            return self.snow_anim2d_dt_for_present();
        }
        // Repeated presents never advance effects. A rewind resets the baseline.
        let Some(now) = self.match_view.logic_frame else {
            return 0.0;
        };
        let steps = self
            .effects
            .host_visual_logic_frame_applied
            .replace(now)
            .map_or(1, |prev| now.saturating_sub(prev));
        steps as f32 * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL
    }

    fn sync_cinematic_letterbox(&mut self, epoch: u64) {
        let (visibility, delivered) = match self
            .simulation
            .last_tick_meta
            .as_mut()
            .filter(|m| self.last_presentation_frame.as_ref().is_some_and(|frame| m.matches(frame, epoch)))
        {
            Some(meta) => PublishedTickMeta::take_letterbox_output(meta),
            None => self
                .game_logic
                .view
                .session_view
                .take_letterbox_visibility_output(),
        };
        let authored = delivered || !visibility.is_empty();
        for hidden in visibility {
            self.set_letterbox_bar_hidden(hidden);
        }
        let Some(frame) = self.last_presentation_frame.as_deref() else {
            return;
        };
        let enabled = frame.captions.cinematic_letterbox;
        let client = &mut self.control.game_client;
        let previous = client.letterbox_overlay_enabled();
        client.apply_presentation_cinematic_letterbox(enabled);
        // Authored commands own their transitions. Manual zoom survives ordinary frames.
        if !authored && previous != enabled {
            self.game_logic
                .view
                .session_view
                .camera
                .native_camera
                .set_zoom_limited(!enabled);
            self.set_letterbox_bar_hidden(enabled);
        }
    }

    fn set_letterbox_bar_hidden(&mut self, hidden: bool) {
        if hidden {
            self.hide_owned_control_bar();
        } else {
            self.show_owned_control_bar();
        }
    }
}

#[cfg(feature = "game_client")]
fn apply_frame_overlays(
    client: &mut GameClient,
    pres: &crate::presentation_frame::PresentationFrame,
    epoch: u64,
    promotion_template: Option<&str>,
    is_paused: bool,
) {
    // Military caption residual → InGameUI (duration from freeze).
    client.apply_presentation_military_caption(
        pres.captions.military_caption.as_deref(),
        pres.captions.military_caption_remaining_ms,
        pres.frame.0,
    );
    // Floating cash/text residual → InGameUI (keep vanish phase).
    let floating: Vec<_> = pres
        .effects
        .floating_texts
        .iter()
        .filter(|ft| ft.is_active_at(pres.frame.0))
        .map(|ft| {
            game_client::gui::ingame_ui::FloatingText {
                text: ft.text.clone(),
                position: ft.position.to_array(),
                color: ft.color_rgba,
                spawn_frame: ft.spawn_frame,
                timeout_frames: ft.timeout_frame.saturating_sub(ft.spawn_frame).max(1),
            }
        })
        .collect();
    client.set_floating_texts(floating);
    let world_anims = pres
        .effects
        .world_anims
        .iter()
        .map(|animation| animation.native())
        .collect::<Vec<_>>();
    client.set_grouped_promotion_template(promotion_template);
    client.apply_presentation_world_anims(epoch, pres.frame.0, is_paused, &world_anims);
    let mut unlocked = pres
        .indicators
        .superweapon_timers
        .iter()
        .filter(|timer| timer.unlocked)
        .peekable();
    let timers = if pres.indicators.superweapon_display_enabled && unlocked.peek().is_some() {
        let mut text = write_or_recover(client.game_text_store());
        unlocked
            .map(|timer| {
                let key = format!("GUI:{}", timer.template_name);
                let localized = text.fetch_owned(&key);
                let decorated = superweapon_timer_strip_name(pres, timer);
                game_client::gui::ingame_ui::SuperweaponTimer {
                    name: decorated.replacen(&key, &localized, 1),
                    countdown: superweapon_countdown_text(timer.remaining),
                    ready: timer.ready,
                }
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    client.set_superweapon_timers(timers);
    // Cinematic text residual → W3DDisplay caption (not HUD chat).
    client.apply_presentation_cinematic_text(
        pres.captions.cinematic_text.as_deref(),
        pres.captions.cinematic_text_remaining_ms,
        pres.captions.cinematic_font.as_deref(),
    );
}

#[cfg(feature = "game_client")]
pub(in crate::cnc_game_engine) fn presentation_shroud_status(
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
