// GameClient update loop, input/audio/drawable ticks, and post-draw UI.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

impl GameClient {
    /// Native Main supplies script output through its receiving driver. Only
    /// the standalone Core path consumes the original Core script latch.
    fn apply_core_script_display_state(&mut self) {
        if self.input.authority == ClientInputAuthority::StandaloneCore {
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                apply_pending_script_display_state(ui, self.subsystem_manager.input_mouse.as_mut());
            }
        }
    }

    /// Updates the game client - main game loop entry point.
    ///
    /// C++ parity: frame sequence matches `GameClient::update()` (GameClient.cpp:489-752).
    pub fn update(
        &mut self,
        logic_frame: u32,
        game_mode: i32,
        view: &mut crate::display::view::View,
    ) -> GameClientResult<()> {
        self.update_with_window_owner(logic_frame, game_mode, view)
    }

    fn update_with_window_owner(
        &mut self,
        logic_frame: u32,
        game_mode: i32,
        view: &mut crate::display::view::View,
    ) -> GameClientResult<()> {
        if !self.initialized {
            return Err(GameClientError::InvalidOperation(
                "GameClient not initialized".to_string(),
            ));
        }

        let current_time = Instant::now();
        let elapsed = current_time
            .saturating_duration_since(self.timing.last_update_time)
            .as_secs_f32();
        self.timing.last_update_time = current_time;

        // GameLogic owns admission of the client frame (GameLogic.cpp:3593-3596).
        // Presenting or updating UI never advances simulation time.
        // Classic Core entry only. Native Main supplies both owning clocks to
        // update_presentation_shell_with_particle_frames without this lookup.
        let frames = NativeParticleFrames {
            logic_frame,
            client_frame: self.frame,
        };

        self.create_frame_tick_message()?;
        self.drain_network_bridge_chat(logic_frame);
        self.update_startup_movies()?;
        if self.startup_movies_active() {
            self.update_startup_movie_display()?;
            self.timing.rendered_object_count = 0;
            self.finish_frame_timing(current_time);
            return Ok(());
        }
        // C++ applies the draw-module dynamic-light override when the module
        // binds, before any client visual tick can render the Drawable. The
        // world-owned state is idempotent, so applying it here also catches
        // bindings that happened outside presentation admission.
        self.apply_receives_dynamic_light_states();
        self.ensure_shell_visible(None)?;
        let freeze_time = self.should_freeze_visual_time();
        let mut visual_delta = if freeze_time {
            0.0
        } else {
            elapsed.min(SECONDS_PER_LOGICFRAME_REAL)
        };
        let visual_speed = self.script_runtime().visual_speed_multiplier;
        visual_delta = if visual_speed <= 0 {
            0.0
        } else {
            visual_delta * visual_speed as f32
        };
        // C++ GameClient.cpp:560-565 — snow + Anim2D before input.
        self.update_cpp_snow_and_anim2d(visual_delta, frames.logic_frame);
        // C++ GameClient.cpp:587-597 — camera follows first selected drawable.
        self.update_camera_tracking_drawable(view);

        // C++ GameLogicDispatch.cpp:1801-1825 — the logic-side replay command
        // dispatch validates and publishes MSG_SET_REPLAY_CAMERA into the
        // owning world; the pose applies here because the tactical view, the
        // mouse and the look-at recency are receiving-client state.
        self.apply_pending_replay_camera(view);

        // C++ lines 612-619: window manager and video player update BEFORE drawables
        self.update_pre_draw_ui()?;

        // Host/presentation residual: Main owns OS WindowEvent→commands and sole
        // RenderPipeline 3D present. When OBJECT_REGISTRY is empty, skip dual-world
        // shroud bind and dual Display DRAW present.
        let host_presentation_path = OBJECT_REGISTRY.is_empty();
        self.update_orphaned_w3d_ghosts_if_unfrozen(freeze_time);
        if host_presentation_path {
            // Shared THE_MOUSE/THE_KEYBOARD may still be polled for shell widgets;
            // Main remains command authority. Prefer local drawable modules only.
            self.update_drawables_local(visual_delta, frames)?;
            // Wave 1022: catalog shroud residual on presentation shell tick path.
            self.update_drawable_visibility(self.local_player_id())?;
            if self.should_skip_visual_updates_for_no_draw() {
                self.timing.rendered_object_count = 0;
                self.finish_frame_timing(current_time);
                return Ok(());
            }
            self.update_effects(visual_delta)?;
            self.apply_core_script_display_state();
            self.update_display_only()?;
            self.update_native_draw_particle_phase(freeze_time, frames, true)?;
            // No draw_display — Main RenderPipeline is sole present path.
            self.draw_drawable_icon_ui();
            self.draw_presentation_selection_residual();
            // C++ TheInGameUI->update message/superweapon drains before postDraw.
            self.drain_logic_hud_messages(frames.logic_frame);
            self.apply_queued_weapon_recoils();
            for drawable in self.drawables.drawable_map.values_mut() {
                if let Some(basic) = drawable
                    .as_any_mut()
                    .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
                {
                    basic.integrate_recoil_visual();
                }
            }
            self.sync_superweapon_strip_from_logic();
            let _ = self.draw_live_ingame_hud(frames.logic_frame);

            self.update_display_string_manager()?;
            self.update_post_draw_ui(None, Some(frames.logic_frame), None)?;
            self.process_beacon_notifications(frames.logic_frame)?;
            self.pump_message_stream(frames.logic_frame, game_mode, Some(view))?;
            self.timing.rendered_object_count = 0;
            self.finish_frame_timing(current_time);
            return Ok(());
        }

        // Dual-world residual: full C++-ordered client tick with registry bind.
        // C++ lines 560-584: keyboard, mouse, Anim2D, Eva
        self.update_input()?;
        self.update_audio()?;

        // C++ lines 660-700: shroud check per-drawable then updateDrawable()
        self.update_drawables(visual_delta, frames)?;
        if self.should_skip_visual_updates_for_no_draw() {
            self.timing.rendered_object_count = 0;
            self.finish_frame_timing(current_time);
            return Ok(());
        }

        // C++ line 721: terrain visual, C++ line 726: display UPDATE
        self.update_effects(visual_delta)?;
        self.apply_core_script_display_state();
        self.update_display_only()?;
        self.update_native_draw_particle_phase(freeze_time, frames, false)?;

        // W3DDisplay.cpp:1730-1835 — freeze/sync/updateViews/particles before DRAW GPU.
        self.run_dual_world_cpu_phases();

        // C++ line 735: TheDisplay->DRAW()
        self.draw_display()?;

        self.draw_drawable_icon_ui();
        self.draw_presentation_selection_residual();
        // C++ TheInGameUI->update message/superweapon drains before postDraw.
        self.drain_logic_hud_messages(frames.logic_frame);
        self.sync_superweapon_strip_from_logic();
        let _ = self.draw_live_ingame_hud(frames.logic_frame);

        // C++ line 740: DisplayStringManager update
        self.update_display_string_manager()?;

        // C++ lines 744-751: Shell and InGameUI AFTER draw
        self.update_post_draw_ui(None, Some(frames.logic_frame), None)?;

        self.process_beacon_notifications(frames.logic_frame)?;
        self.pump_message_stream(frames.logic_frame, game_mode, Some(view))?;

        self.timing.rendered_object_count = 0;

        self.finish_frame_timing(current_time);
        Ok(())
    }

    /// Compatibility observation for standalone Core entrypoints. A bound
    /// visual world supplies its own script/pause bits; only ownerless legacy
    /// clients fall back to the active-world facades.
    fn legacy_visual_time_observation(&self) -> NativeVisualTime {
        let view = &self.tactical_view;
        let frozen = (view.is_time_frozen() && !view.is_camera_movement_finished())
            || self.legacy_script_time_frozen_debug()
            || self.legacy_script_time_frozen_script()
            || self.legacy_game_paused();
        NativeVisualTime {
            frozen,
            visual_speed: self.script_runtime().visual_speed_multiplier as f32,
        }
    }

    fn legacy_script_time_frozen_debug(&self) -> bool {
        if let Some(visual_world) = self.visual_world.as_ref() {
            return generals_presentation::client_ports::ClientScriptStatePort::is_time_frozen_debug(
                visual_world,
            );
        }
        TheScriptEngine::is_time_frozen_debug()
    }

    fn legacy_script_time_frozen_script(&self) -> bool {
        if let Some(visual_world) = self.visual_world.as_ref() {
            return generals_presentation::client_ports::ClientScriptStatePort::is_time_frozen_script(
                visual_world,
            );
        }
        TheScriptEngine::is_time_frozen_script()
    }

    fn legacy_game_paused(&self) -> bool {
        if let Some(visual_world) = self.visual_world.as_ref() {
            return generals_presentation::client_ports::ClientSessionStatePort::is_game_paused(
                visual_world,
            );
        }
        TheGameLogic::is_game_paused()
    }

    fn finish_frame_timing(&self, frame_start: Instant) {
        let script_fps_limit = self.script_runtime().fps_limit;
        let target_frame_duration = if script_fps_limit > 0 {
            Duration::from_secs_f64(1.0 / script_fps_limit as f64)
        } else {
            self.timing.target_frame_duration
        };
        let frame_elapsed = frame_start.elapsed();
        if frame_elapsed < target_frame_duration {
            thread::sleep(target_frame_duration - frame_elapsed);
        }
    }
}

include!("impl_update/input_audio_and_local_drawables.rs");
include!("impl_update/presentation_drawable_sync.rs");
include!("impl_update/presentation_hud_and_overlays.rs");
include!("impl_update/presentation_shell_and_effects.rs");
include!("impl_update/startup_and_ui_updates.rs");

#[cfg(test)]
#[path = "native_visual_time_tests.rs"]
mod native_visual_time_tests;

#[cfg(test)]
#[path = "native_fullscreen_movie_tests.rs"]
mod native_fullscreen_movie_tests;
