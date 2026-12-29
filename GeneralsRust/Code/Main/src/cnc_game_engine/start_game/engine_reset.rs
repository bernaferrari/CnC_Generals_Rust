//! Engine/subsystem reset, match teardown, return-to-menu shell transition,
//! victory screen presentation, and pending renderer attachment draining.

use std::sync::Arc;
use std::time::Duration;

use glam::Vec3;
use log::{info, warn};

use super::super::camera_height::CameraHeight;
use super::super::types::logical_window_extent_for_mode;
use super::super::{
    CnCGameEngine, FrameClock, GameHUD, GameState, NativeBoundaryFailure, NetworkClock,
    ResourceManager,
};
use crate::subsystem_manager::GameResultsQueueSubsystem;

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn drain_renderer_attachments(&mut self) {
        // No production code registers attachment listeners. Consume the owned
        // renderer's records here instead of retaining a process-wide hook API.
        for record in self.render.render_pipeline.drain_pending_attachments() {
            log::trace!(
                "Attachment generated: {} (parent {})",
                record.name,
                record.parent_label
            );
            log::trace!(
                "Attachment dispatch with no listeners: {} (parent {})",
                record.name,
                record.parent_label
            );
        }
    }

    pub(in crate::cnc_game_engine) fn debug_show_victory(&mut self, winner: Option<u32>) {
        info!("Debug: showing victory screen (winner: {:?})", winner);
        self.show_victory_screen(winner);
    }

    fn show_victory_screen(&mut self, winner: Option<u32>) {
        if let Some(entered) = self.outcome.ingame_entered_at
            && entered.elapsed() < Duration::from_secs(15)
        {
            log::info!(
                "suppress victory {}ms after InGame enter",
                entered.elapsed().as_millis()
            );
            return;
        }
        let summary = self.presentation_or_boot_victory_summary(winner);
        let queued_summary = summary.clone();
        self.outcome.victory_summary = Some(summary.clone());
        if let Err(err) = self
            .application.subsystem_manager
            .get_mut::<GameResultsQueueSubsystem>()
            .ok_or_else(|| anyhow::anyhow!("GameResultsQueue is not initialized"))
            .and_then(|subsystem| subsystem.queue_mut().enqueue(queued_summary))
        {
            warn!("Failed to enqueue victory summary: {err}");
        }
        self.pause.game_paused = true;
        self.outcome.match_over = true;
        match winner {
            Some(id) if id == self.current_player_id => {
                self.control.ui_manager.set_victory_with_summary(id, Some(summary));
                self.request_state_change(GameState::Victory);
            }
            Some(_) => {
                self.control.ui_manager.set_defeat_with_summary(Some(summary));
                self.request_state_change(GameState::Defeat);
            }
            None => {
                self.control.ui_manager.set_draw_with_summary(Some(summary));
                // Draw freezes with Defeat (no separate Draw state).
                self.request_state_change(GameState::Defeat);
            }
        }
    }

    /// C++ `GameEngine::reset` (`GameEngine.cpp:685-711`).
    /// BlankWindow.wnd covers the previous map/UI while subsystems reset;
    /// multiplayer tears down `TheNetwork`.
    pub(in crate::cnc_game_engine) fn host_game_engine_reset(
        &mut self,
    ) -> Result<(), NativeBoundaryFailure> {
        self.host_game_engine_reset_with_recorder(true, true)
    }

    /// The admitted file was opened after the old world's actual clear. The
    /// native loading presentation must not close it a second time.
    pub(in crate::cnc_game_engine) fn host_reset_for_admitted_replay_start(
        &mut self,
    ) -> Result<(), NativeBoundaryFailure> {
        self.host_game_engine_reset_with_recorder(false, true)
    }

    /// ClearGameData pushes its score layout before reset. C++ GameClient::reset
    /// does not reset Shell; only the next admitted start removes the old stack.
    pub(in crate::cnc_game_engine) fn host_reset_for_clear_game_data(
        &mut self,
    ) -> Result<(), NativeBoundaryFailure> {
        self.host_game_engine_reset_with_recorder(true, false)
    }

    fn host_game_engine_reset_with_recorder(
        &mut self,
        reset_recorder: bool,
        reset_shell: bool,
    ) -> Result<(), NativeBoundaryFailure> {
        self.require_native_world_boundary("Engine reset")?;
        self.orders.planned_orders = Default::default();
        // Source Client/UI reset captures defaults from outgoing map rules
        // before GlobalData overrides disappear.
        self.game_logic.view.session_view.camera.settings =
            self.game_logic.view.session_view.camera.settings.reset_seed();
        info!("GameEngine::reset — resetting subsystems and retiring the previous match");

        #[cfg(feature = "game_client")]
        let blank_layout = if self.control.game_client.host_presents_startup() {
            None
        } else {
            use game_client::gui::game_window::WindowStatus;
            self.control.game_client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| {
                    manager
                        .create_layout_with_windows("Menus/BlankWindow.wnd", effects)
                        .ok()
                        .map(|(layout, _)| {
                            layout.borrow().hide_with_manager(manager, false);
                            manager.bring_layout_forward(&layout.borrow());
                            if let Some(window) = layout.borrow().get_first_window() {
                                window.borrow_mut().clear_status(WindowStatus::IMAGE);
                            }
                            layout
                        })
                })
            })
        };

        let delete_network = self.host_is_in_multiplayer_game();
        if let Some(mut session) = self.live_multiplayer.take() {
            session.quit_and_shutdown(None);
        }
        if reset_recorder {
            // Reverse source subsystem reset reaches Recorder before GameLogic.
            self.reset_receiving_recorder_at_engine_boundary();
            #[cfg(feature = "game_client")]
            self.control.game_client
                .window_manager_owner()
                .with_manager(|manager| {
                    game_client::gui::callbacks::replay_controls::hide_replay_controls_owned(
                        manager, false,
                    );
                });
        }

        // Retire this world's popup while its UI and pause owner still exist.
        #[cfg(feature = "game_client")]
        self.host_invalidate_active_popup_for_world_boundary();

        #[cfg(feature = "game_client")]
        let reset_result = self
            .application.subsystem_manager
            .reset_all_receiving_client(&mut self.control.game_client);
        #[cfg(not(feature = "game_client"))]
        let reset_result = self.subsystem_manager.reset_all();
        if let Err(err) = reset_result {
            warn!("GameEngine::reset TheSubsystemList->resetAll failed: {err}");
        }
        #[cfg(feature = "game_client")]
        self.sound.menu_audio.reset();

        #[cfg(feature = "game_client")]
        self.reset_native_filter_selection();
        #[cfg(feature = "game_client")]
        self.control.control_bar.discard_pending_command_clicks();
        #[cfg(feature = "game_client")]
        {
            if let Err(error) = self.control.game_client.reset() {
                self.transition.pending_state = None;
                self.transition.current_state = GameState::Exiting;
                return Err(NativeBoundaryFailure::InstalledWorld(format!(
                    "GameEngine::reset could not reset the receiving GameClient: {error}"
                )));
            }
            // GameClient.cpp destroys Drawables before GameLogic begins Object
            // teardown. Retire the matching renderer constructor receipts now.
            let (_, _, client_drawables) = self.control.game_client.split_frame_snow_and_drawable_owner();
            if let Err(error) = self
                .render.render_pipeline
                .retire_native_drawables_after_client_reset(&client_drawables)
            {
                self.transition.pending_state = None;
                self.transition.current_state = GameState::Exiting;
                return Err(NativeBoundaryFailure::InstalledWorld(format!(
                    "GameEngine::reset could not complete the receiving Client/renderer boundary: {error}"
                )));
            }
        }
        // Clear the presentation bridge belonging to this engine's world even
        // if a save/load candidate is temporarily the ambient active world.
        gamelogic::helpers::ClientVisualHandle::new(Arc::clone(
            &self.host_game_logic().services.world_services,
        ))
        .clear_visual_state_for_reset();

        #[cfg(not(feature = "game_client"))]
        let _ = reset_shell;
        // Tear the shell stack down with the engine on match start so stale
        // menu windows cannot draw over InGame or swallow world clicks.
        #[cfg(feature = "game_client")]
        if reset_shell {
            match self.with_receiving_menu_shell(|shell, effects| shell.reset_receiving(effects)) {
                Ok(Some(Ok(()))) => {}
                Ok(Some(Err(error))) => {
                    warn!("GameEngine::reset receiving Shell reset failed: {error}")
                }
                Ok(None) => warn!("GameEngine::reset has no receiving Shell loan"),
                Err(error) => warn!("GameEngine::reset receiving Shell callback failed: {error}"),
            }
        }

        if delete_network {
            // C++ GameEngine.cpp:699-704 `delete TheNetwork`.
            crate::network::clear_active_network_interface();
        }

        #[cfg(feature = "game_client")]
        if let Some(layout) = blank_layout {
            self.control.game_client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| manager.destroy_layout(&layout, effects))
            });
        }
        Ok(())
    }

    fn reset_match_state(&mut self) -> Result<(), NativeBoundaryFailure> {
        info!("Resetting gameplay state after match completion");
        // C++ GameLogicDispatch / GameState / PopupSaveLoad call
        // TheGameEngine->reset() before tearing down match state.
        self.host_game_engine_reset()?;
        self.reset_match_state_after_engine_reset()
    }

    pub(in crate::cnc_game_engine) fn reset_match_state_after_engine_reset(
        &mut self,
    ) -> Result<(), NativeBoundaryFailure> {
        self.require_native_world_boundary("match reset suffix")?;
        self.transition.pending_match_start = None;
        self.destroy_source_new_game_background();
        self.drain_renderer_attachments();

        self.host_reset_game_logic()?;
        self.resource_manager = ResourceManager::new();

        // Path grid rebuild is owned by GameLogic on map load/reset.
        self.selection.selected_objects.clear();
        self.release_gameplay_keys();
        self.pointer.mouse_position = (0.0, 0.0);
        self.pointer.mouse_cursor_seen = false;

        self.pointer.mouse_world_position = Vec3::ZERO;
        self.selection.selection_start = None;
        self.clear_look_at_host_modes();
        self.pointer.rmb_scroll_anchor = None;
        self.pointer.is_rmb_scrolling = false;
        self.pointer.rmb_scroll_started_physically = false;
        self.pointer.rmb_deselect_down_at = None;
        self.pointer.rmb_deselect_down_screen = None;
        self.pointer.rmb_deselect_down_camera = None;

        for sink in &self.sound.sound_effects {
            sink.stop();
        }
        self.sound.sound_effects.clear();
        if let Some(sink) = self.sound.background_music.take() {
            sink.stop();
        }

        self.outcome.match_over = false;
        self.pause.game_paused = false;
        self.outcome.victory_summary = None;
        self.control.ui_manager.clear_victory_screen();
        self.overlays.diagnostics_overlay = None;

        self.clock.frame_counter = 0;
        self.clock.fps = 0.0;
        self.clock.last_frame_timing = None;
        self.clock.frame_clock = FrameClock::new();
        NetworkClock::clear_override();

        *self.game_hud_mut() = GameHUD::new();
        let (hud_w, hud_h) =
            logical_window_extent_for_mode(&self.application.window, self.host.headless);
        self.game_hud_mut().resize(hud_w, hud_h);

        self.game_logic.view.session_view.camera.camera_position = Vec3::new(0.0, 200.0, 200.0);
        self.game_logic.view.session_view.target = Vec3::new(0.0, 0.0, 0.0);
        self.game_logic
            .view.session_view
            .camera
            .scripted_camera_constraint_widen = None;
        self.game_logic.view.session_view.camera.camera_fx_pitch = 1.0;
        self.game_logic.view.session_view.camera.invalidate_constraints();
        self.game_logic.view.session_view.camera.camera_zoom = 1.0;
        self.game_logic.view.session_view.camera.camera_zoom_target = None;
        self.game_logic.view.session_view.camera.camera_zoom_start =
            self.game_logic.view.session_view.camera.camera_zoom;
        self.game_logic.view.session_view.camera.camera_zoom_duration = 0.0;
        self.game_logic.view.session_view.camera.camera_zoom_frame = 0;
        self.game_logic.view.session_view.camera.camera_zoom_ease_in = 0.0;
        self.game_logic.view.session_view.camera.camera_zoom_ease_out = 0.0;
        self.game_logic.view.session_view.impulse.offset = Vec3::ZERO;
        self.game_logic.view.session_view.camera.camera_shake_rotation = Vec3::ZERO;
        self.game_logic.view.session_view.impulse.intensity = 0.0;
        self.game_logic.view.session_view.impulse.cosine = 0.0;
        self.game_logic.view.session_view.impulse.sine = 0.0;
        self.game_logic
            .view.session_view
            .camera
            .script_camera_shakers
            .clear();
        self.clock.fps_limiter.reset_game();
        self.clock.fps_limiter_last_tick = None;
        self.startup.fps_rollback = None;
        self.game_logic.view.session_view.camera.camera_slave_mode = None;
        let defaults = Self::startup_camera_defaults_for(&self.game_logic);
        self.game_logic.view.session_view.camera.native_camera = CameraHeight::new(
            defaults.camera_height,
            defaults.pitch_degrees,
            defaults.yaw_degrees,
        );
        self.game_logic.view.session_view.camera.camera_pitch_radians = 0.0;
        self.game_logic.view.session_view.camera.camera_yaw_radians = 0.0;
        self.game_logic.view.session_view.camera.camera_pitch_target = None;
        self.game_logic
            .view.session_view
            .camera
            .rotation_registers
            .finish();
        if let Err(error) = self.set_native_camera_transform() {
            log::error!("camera transform: {error}");
        }
        self.rebuild_tactical_projection();
        Ok(())
    }

    pub(in crate::cnc_game_engine) fn return_to_main_menu_after_match(
        &mut self,
    ) -> Result<(), String> {
        let aborted_load = self.transition.current_state == GameState::Loading;
        self.reset_match_state()
            .map_err(|error| error.to_string())?;
        if aborted_load {
            // GameLogicDispatch.cpp: clearGameData(FALSE) sets GAME_NONE after
            // reset. Otherwise showShellMap can clear the abandoned LAN game
            // a second time and open a score screen for an unplayed match.
            self.game_logic.finish_clear_game_data_after_reset();
            self.render.render_pipeline.set_presentation_frame(None);
        }
        self.transition_to_state(GameState::Menu)
    }
}
