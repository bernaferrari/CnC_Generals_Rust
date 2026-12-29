//! Apply completed script action effects synchronously to the driving Main world.
//! CPP ScriptEngine.cpp:7609–7654 dispatches every action before the next action.
use super::*;
use crate::game_logic::{
    ScriptExecution, ScriptPresentationEffects,
    mission_scripts::{CameraMotionRequests, DisplayRequests, MissionScriptHooks},
};
use generals_sim::GameLogicResult;

impl GameLogic {
    /// Older output from an unmigrated callback must precede the next borrowed
    /// invocation. Drain it before any new script action can observe the UI.
    pub(super) fn deliver_pending_script_ui(
        &mut self,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let upgrade_observer = self.receiving_upgrade_tooltip_observer();
        let game_ending = ui.script_events.map_or_else(
            || self.owned_script_game_ending(),
            |recipient| recipient.is_game_ending(),
        );
        let Some(ui) = ui.ui.as_mut() else {
            return;
        };
        // Catch up detached/headless intent on the next receiving Client loan.
        ui.weather_visible(self.battle.environment.weather_state.visible);
        for enabled in std::mem::take(&mut self.view.session_view.pending_letterbox_visibility) {
            ui.letterbox(
                &mut self.view.session_view.camera,
                enabled,
                matches!(self.rules.match_rules.game_mode, GameMode::Replay),
                game_engine::common::thing::receiving_module_content::UpgradeTooltipSource::Receiving(&upgrade_observer),
                game_ending,
            );
            self.view
                .session_view
                .letterbox_visibility_delivered_since_present = true;
        }
    }

    fn admit_script_letterbox_state(&mut self, enabled: bool) {
        // W3DDisplay.cpp:2092: only a transition changes the zoom limit. This
        // runs at the authored action, before another action may move the view.
        if self.mission.cinematics.cinematic_letterbox != enabled {
            self.view
                .session_view
                .camera
                .native_camera
                .set_zoom_limited(!enabled);
        }
        self.mission.cinematics.cinematic_letterbox = enabled;
    }

    #[cfg(test)]
    pub(super) fn apply_script_action_requests(&mut self) {
        self.apply_script_action_requests_with_interpreter(None);
    }

    #[cfg(test)]
    pub(super) fn apply_script_action_requests_with_interpreter(
        &mut self,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) {
        if let Err(error) =
            self.apply_script_action_requests_with_effects(interpreter, Default::default())
        {
            log::error!("script presentation effects: {error}");
        }
    }

    pub(super) fn apply_script_action_requests_with_effects(
        &mut self,
        interpreter: Option<ScriptExecution<'_>>,
        ui: ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let hooks = &self.scenario.scripting.mission_scripts;
        if hooks.try_skip_empty_action_requests() {
            return Ok(());
        }
        let hooks = std::sync::Arc::clone(hooks);
        self.with_own_services_mut(|world| {
            hooks.flush_actions(|| match interpreter {
                Some(engine) => world.deliver_script_actions(&hooks, engine, ui),
                None => world
                    .with_script_execution(|engine, world| {
                        world.deliver_script_actions(&hooks, engine, ui)
                    })
                    .ok_or_else(|| {
                        generals_sim::GameLogicError::Configuration(
                            "script action delivery requires a receiving interpreter".into(),
                        )
                    })?,
            })
        })
    }

    /// Take each phase only when we reach it. Earlier callbacks can enqueue
    /// later effects, and unvisited phases must survive a delivery error.
    fn deliver_script_actions(
        &mut self,
        hooks: &MissionScriptHooks,
        interpreter: ScriptExecution<'_>,
        mut ui: ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let mut ui = ui.reborrow();
        ui.script_events = Some(interpreter);
        if let Some(native_ui) = ui.ui.as_deref_mut() {
            hooks.deliver_win_lose_window_actions(native_ui)?;
        } else {
            // Headless interpreter calls have no native window owner; discard
            // only these presentation requests, without retaining stale work.
            drop(hooks.drain_win_lose_window_actions());
        }
        self.apply_host_loco_set_script_requests_with_effects(&mut ui)?;

        self.drain_warehouse_script_set_values_with_effects(&mut ui);

        hooks.deliver_messages(|label| {
            self.record_script_message(resolve_text(&mut ui, label)?);
            Ok(())
        })?;
        self.deliver_script_audio(hooks);
        self.deliver_camera_focus(hooks, &mut ui)?;
        self.deliver_camera_route(hooks)?;
        self.apply_camera_motion(hooks.take_camera_motion());
        self.deliver_cinematics(hooks, interpreter, &mut ui)?;
        self.apply_script_display(hooks.take_display_requests(), &mut ui);
        self.deliver_script_popups(hooks, &mut ui)?;
        self.deliver_camera_view(hooks, &mut ui)?;
        self.deliver_script_timers(hooks, interpreter, &mut ui)?;
        self.deliver_script_overlays(hooks, &mut ui);
        Ok(())
    }

    fn broadcast_script(&mut self, text: String) {
        self.scenario
            .scripting
            .script_broadcasts
            .push(ScriptBroadcast {
                text,
                expires_at: self.get_total_play_time() + SCRIPT_BROADCAST_DURATION,
            });
    }

    fn record_script_message(&mut self, text: String) {
        self.broadcast_script(text.clone());
        self.scenario.scripting.new_script_messages.push(text);
    }

    fn deliver_script_audio(&mut self, hooks: &MissionScriptHooks) {
        let (sounds, events) = hooks.take_audio();
        for sound in sounds {
            self.play_ui_sound(&sound);
        }

        for sound in events {
            let translated = translate_audio_event(&sound.sound_name);
            let mut event = AudioEventRequest::new(translated);
            if let Some(pos) = sound.position {
                event = event.with_position(pos);
            }
            self.queue_audio_event(event);
        }
    }

    fn deliver_camera_focus(
        &mut self,
        hooks: &MissionScriptHooks,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let mut focus = hooks.take_camera_focus_requests();
        let mut moves = std::mem::take(&mut focus.moves).into_iter();
        while let Some(target) = moves.next() {
            // A rejected position can be invalid or already partially applied.
            // Discard that position only, leaving all subsequent work intact.
            if let Err(error) = self.request_camera_focus_with_effects(target, ui) {
                focus.moves = moves.collect();
                hooks.restore_focus(focus);
                return Err(error);
            }
        }
        // C++ cameraModFinalMoveTo does not alter an active rotate.
        if !focus.move_to_selection.is_empty()
            && !self.view.session_view.camera.rotation_registers.active()
            && let Some(center) = self.selected_objects_center_for_local_player()
        {
            self.view.session_view.scripted.motion.final_move_to(
                crate::presentation_frame::waypoint::Point::from_world(center),
            );
        }
        if !focus.move_home.is_empty()
            && let Some(home) = self.local_player_camera_home_position()
        {
            self.view.session_view.scripted.camera_follow_target = None;
            if let Err(error) = self.request_camera_focus_with_effects(home, ui) {
                focus.move_to_selection.clear();
                focus.move_home.clear();
                hooks.restore_focus(focus);
                return Err(error);
            }
        }
        if let Some(last) = focus.follows.pop() {
            self.set_camera_follow_object(
                (last.object_id != 0).then_some(ObjectId(last.object_id)),
            );
            if last.object_id != 0 && last.snap_to_unit {
                self.view.session_view.camera.camera_follow_snap_immediate = true;
            }
        }
        if let Some(last) = focus.tethers.pop() {
            self.set_camera_tether_object(ObjectId(last.object_id), last.snap_to_unit, last.play);
        }

        Ok(())
    }

    fn deliver_camera_route(&mut self, hooks: &MissionScriptHooks) -> GameLogicResult<()> {
        let timing = hooks.take_camera_timing_requests();
        if timing.freeze_camera_time {
            self.apply_script_camera_mod_freeze_time();
        }
        if let Some(last) = timing.final_speed {
            self.apply_script_camera_mod_final_speed_multiplier(&last);
        }
        if let Some(last) = timing.rolling_average {
            self.apply_script_camera_mod_rolling_average(&last);
        }
        if let Some(last) = timing.visual_speed {
            self.apply_visual_speed_multiplier(&last);
        }
        if let Some(last) = timing.freeze_script_time {
            self.mission.script_view.script_time_frozen_by_script = last;
        }
        if let Some(last) = timing.fps_limit {
            self.apply_set_fps_limit(&last);
        }

        let route = hooks.take_camera_route();
        if let Some(last) = route.waypoint {
            self.start_camera_move_to(last);
        }
        if let Some(last) = route.path {
            self.start_camera_path_move(last);
        }
        if let Some(last) = route.defaults {
            self.apply_script_camera_default(last)
                .map_err(generals_sim::GameLogicError::Configuration)?;
        }
        Ok(())
    }

    fn apply_camera_motion(&mut self, motion: CameraMotionRequests) {
        if let Some(last) = motion.slave {
            self.view.session_view.camera.camera_slave_mode = Some(last.clone());
            self.mission.script_view.pending_camera_slave_mode_enable = Some(last);
            self.mission.script_view.pending_camera_slave_mode_disable = false;
        }

        if motion.disable_slave {
            self.view.session_view.camera.camera_slave_mode = None;
            self.mission.script_view.pending_camera_slave_mode_enable = None;
            self.mission.script_view.pending_camera_slave_mode_disable = true;
        }

        // Retained standalone hooks meet the same receiving action boundary.
        // New borrowed ScreenShake already applied directly and queues nothing.
        for request in motion.shakes {
            self.admit_script_screen_shake(request.intensity);
        }

        self.mission
            .script_view
            .pending_camera_add_shakers
            .extend(motion.shakers);
        if let Some(last) = motion.reset {
            self.admit_camera_reset_motion(last);
        }

        if let Some(last) = motion.zoom {
            self.view.session_view.camera.install_zoom(
                last.zoom,
                last.duration_seconds,
                last.ease_in_seconds,
                last.ease_out_seconds,
            );
            self.mission.script_view.pending_camera_zoom = Some(last);
        }

        if let Some(last) = motion.pitch {
            self.view.session_view.camera.install_pitch(
                last.pitch,
                last.duration_seconds,
                last.ease_in_seconds,
                last.ease_out_seconds,
            );
            self.mission.script_view.pending_camera_pitch = Some(last);
        }

        if let Some(last) = motion.rotate {
            // C++ rotateCamera replaces any current animation. FREEZE_ANGLE only
            // pins the in-flight move/path and must not swallow later rotates.

            self.view.session_view.install_rotate(
                last.rotations,
                last.duration_seconds,
                last.ease_in_seconds,
                last.ease_out_seconds,
                self.mission.script_view.visual_speed_multiplier,
            );
            self.mission.script_view.pending_camera_rotate = Some(last);
        }

        // C++ mods apply to the in-flight animation. Drain MOVE/PATH/RESET/ROTATE
        // first so same-frame ROTATE_CAMERA + CAMERA_MOD_FREEZE_ANGLE pins yaw.
        if motion.freeze_angle {
            self.apply_script_camera_mod_freeze_angle();
        }

        if let Some(last) = motion.final_zoom {
            self.install_owned_final_zoom(last.zoom, last.ease_in, last.ease_out);
        }

        if let Some(last) = motion.final_pitch {
            self.install_owned_final_pitch(last.pitch, last.ease_in, last.ease_out);
        }

        if let Some(last) = motion.setup {
            self.view.session_view.scripted.camera_follow_target = None;
            // ScriptActions::doSetupCamera performs the original zero-ms
            // waypoint admission, then modifies that same live path in order.
            self.start_camera_move_to(CameraMoveToRequest {
                position: last.position,
                seconds: 0.,
                camera_stutter_seconds: 0.,
                ease_in_seconds: 0.,
                ease_out_seconds: 0.,
            });
            self.apply_script_camera_mod_look_toward(last.look_toward, false);
            self.install_owned_final_pitch(last.pitch, 0., 0.);
            self.install_owned_final_zoom(last.zoom, 0., 0.);
        }

        if let Some(last) = motion.waypoint
            && self.view.session_view.install_look_toward(
                self.view.session_view.target,
                last.position,
                last.duration_seconds,
                last.ease_in_seconds,
                last.ease_out_seconds,
                last.reverse_rotation,
                self.mission.script_view.visual_speed_multiplier,
            )
        {
            self.mission.script_view.pending_camera_rotate = None;
            self.mission.script_view.pending_camera_look_toward = Some(last);
        }
        if let Some(last) = motion.target {
            if let Some(position) = self
                .objects
                .get(&ObjectId(last.object_id))
                .map(|obj| obj.get_position())
            {
                self.mission.script_view.pending_camera_rotate = None;
                self.install_camera_object_tracking(
                    last.object_id,
                    last.duration_seconds,
                    last.hold_seconds,
                    last.ease_in_seconds,
                    last.ease_out_seconds,
                );
                self.mission.script_view.pending_camera_look_toward =
                    Some(CameraLookTowardWaypointRequest {
                        position,
                        duration_seconds: last.duration_seconds,
                        ease_in_seconds: last.ease_in_seconds,
                        ease_out_seconds: last.ease_out_seconds,
                        reverse_rotation: false,
                    });
            } else {
                log::warn!(
                    "Camera look toward object request ignored; object {} not found",
                    last.object_id
                );
            }
        }

        if let Some(last) = motion.look {
            self.apply_script_camera_mod_look_toward(last.position, false);
        }

        if let Some(last) = motion.final_look {
            self.apply_script_camera_mod_look_toward(last.position, true);
        }
    }

    fn deliver_cinematics(
        &mut self,
        hooks: &MissionScriptHooks,
        interpreter: ScriptExecution<'_>,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        self.deliver_pending_script_ui(ui);
        for last in hooks.drain_letterbox_events() {
            if let Some(ui) = ui.ui.as_mut() {
                let upgrade_observer = self.receiving_upgrade_tooltip_observer();
                ui.letterbox(
                    &mut self.view.session_view.camera,
                    last,
                    matches!(self.rules.match_rules.game_mode, GameMode::Replay),
                    game_engine::common::thing::receiving_module_content::UpgradeTooltipSource::Receiving(&upgrade_observer),
                    interpreter.is_game_ending(),
                );
                self.view
                    .session_view
                    .letterbox_visibility_delivered_since_present = true;
            } else {
                self.view
                    .session_view
                    .pending_letterbox_visibility
                    .push(last);
            }
            self.admit_script_letterbox_state(last);
        }
        if let Some((label, font, duration_seconds)) = hooks.drain_cinematic_text().pop() {
            let text = match resolve_text(ui, &label) {
                Ok(text) => text,
                Err(error) => {
                    hooks.restore_cinematic_text((label, font, duration_seconds));
                    return Err(error);
                }
            };
            let duration = (duration_seconds as f32).max(0.0);
            self.mission.cinematics.cinematic_text =
                Some((text, self.get_total_play_time() + duration));
            self.mission.cinematics.cinematic_font =
                if font.is_empty() { None } else { Some(font) };
        }

        Ok(())
    }

    fn apply_script_display(
        &mut self,
        display: DisplayRequests,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        if let Some(last) = display.caption {
            let duration = Self::military_caption_duration_seconds(last.duration_ms);
            self.mission.cinematics.military_caption =
                Some((last.text, self.get_total_play_time() + duration));
        }

        if let Some(movie) = display.movie {
            self.broadcast_script(format!("Movie requested: {movie}"));
            self.mission.cinematics.pending_movie = Some(movie);
        }

        if let Some(movie) = display.radar_movie {
            self.mission.cinematics.pending_radar_movie = Some(movie);
        }

        for update in display.objectives {
            self.apply_script_objective_update(update);
        }

        for effect in display.effects {
            self.broadcast_script(format!(
                "Effect '{}' at ({:.0}, {:.0}, {:.0})",
                effect.effect_type, effect.position.x, effect.position.y, effect.position.z
            ));
        }
        if let Some(enabled) = display.radar_enabled {
            self.mission.cinematics.radar_enabled = enabled;
        }

        if let Some(forced) = display.radar_forced {
            self.mission.cinematics.radar_forced = forced;
        }

        if let Some(visible) = display.weather {
            self.set_weather_visible(visible);
            if let Some(ui) = ui.ui.as_mut() {
                ui.weather_visible(visible);
            }
        }
    }

    fn deliver_script_popups(
        &mut self,
        hooks: &MissionScriptHooks,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let popups = hooks.deliver_popups(|popup| match ui.ui.as_deref_mut() {
            Some(ui) => ui.popup_message(popup),
            None => Ok(()),
        })?;
        if let Some(last) = popups.last() {
            self.mission.script_view.pending_popup_messages.clear();
            self.mission
                .script_view
                .pending_popup_messages
                .push(last.clone());
            for popup in popups {
                self.mission.cinematics.pending_music_stop |= popup.pause_music;
                self.record_script_message(popup.message);
            }
        }
        Ok(())
    }

    fn deliver_camera_view(
        &mut self,
        hooks: &MissionScriptHooks,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        // These consecutive consumers only mutate concrete view/presentation
        // values; none reenter the hook producers. Preserve the original late
        // capture boundary and guardband -> BW -> skybox -> blur effect order.
        let camera_view = hooks.take_camera_view_requests();
        if let Some(last) = camera_view.guardbands.into_iter().last() {
            self.queue_pending_view_guardband(last.x_bias, last.y_bias);
        }

        if let Some(last) = camera_view.bw_modes.into_iter().last() {
            #[cfg(feature = "game_client")]
            self.view.session_view.apply_bw(last.enabled, last.frames);
            // Compatibility notification only; GPU observes session_view.filter.
            self.mission.script_view.pending_camera_bw_mode = Some(last);
        }

        if let Some(enabled) = camera_view.skybox_enabled.into_iter().last() {
            self.mission.script_hud.script_skybox_enabled = enabled;
        }

        let mut pending = camera_view.motion_blur.into_iter();
        while let Some(request) = pending.next() {
            #[cfg(feature = "game_client")]
            let position = self.view.session_view.apply_motion_blur(&request);
            #[cfg(not(feature = "game_client"))]
            let position = match &request {
                CameraMotionBlurRequest::Jump { position, .. } => Some(*position),
                _ => None,
            };
            if let Some(position) = position {
                self.view.session_view.scripted.camera_follow_target = None;
                if let Err(error) = self.request_camera_focus_with_effects(position, ui) {
                    hooks.restore_motion_blur(pending.collect());
                    return Err(error);
                }
            }
            self.mission
                .script_view
                .pending_camera_motion_blur
                .push(request);
        }
        Ok(())
    }

    fn deliver_script_timers(
        &mut self,
        hooks: &MissionScriptHooks,
        interpreter: ScriptExecution<'_>,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        for flash in hooks.drain_cameo_flash_requests() {
            if let Some(native_ui) = ui.ui.as_deref_mut() {
                native_ui.cameo_flash(&flash.command_button_name, flash.flash_count);
            }
            let script_actions = gamelogic::helpers::ClientVisualHandle::new(
                std::sync::Arc::clone(&self.services.world_services),
            )
            .script_action_port();
            script_actions.queue_cameo_flash(&flash.command_button_name, flash.flash_count);
            self.mission
                .script_hud
                .script_cameo_flash_count
                .insert(flash.command_button_name, flash.flash_count);
        }

        let timers = &mut self.mission.script_hud.script_named_timers;
        hooks.deliver_timers(|mutation| {
            match mutation {
                NamedTimerMutation::Add {
                    name,
                    text: label,
                    countdown,
                } => {
                    let text = resolve_text(ui, label)?;
                    if let Some(native_ui) = ui.ui.as_deref_mut() {
                        native_ui.observe_named_timer_counters(timer_counters(
                            interpreter,
                            timers.keys().chain(std::iter::once(name)),
                        ));
                        native_ui.add_named_timer(name, &text, *countdown);
                    }
                    timers.insert(name.clone(), (text, *countdown));
                }
                NamedTimerMutation::Remove { name } => {
                    if let Some(native_ui) = ui.ui.as_deref_mut() {
                        native_ui.remove_named_timer(name);
                    }
                    timers.remove(name);
                }
            }
            Ok(())
        })?;
        if let Some(native_ui) = ui.ui.as_deref_mut() {
            native_ui.observe_named_timer_counters(timer_counters(interpreter, timers.keys()));
        }
        if let Some(show) = hooks.drain_named_timer_display_updates().pop() {
            if let Some(native_ui) = ui.ui.as_deref_mut() {
                native_ui.show_named_timer_display(show);
            }
            self.mission.script_hud.script_named_timer_display_shown = show;
        }

        Ok(())
    }

    fn deliver_script_overlays(
        &mut self,
        hooks: &MissionScriptHooks,
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        if let Some(enabled) = hooks.drain_superweapon_display_enabled_updates().pop() {
            #[cfg(feature = "game_client")]
            game_client::core::script_action_handler::script_set_superweapon_display_enabled(
                enabled,
            );
            self.mission.script_hud.script_superweapon_display_enabled = enabled;
        }

        for mutation in hooks.drain_superweapon_object_display_mutations() {
            match mutation {
                SuperweaponObjectDisplayMutation::Hide { object_id } => {
                    #[cfg(feature = "game_client")]
                    game_client::core::script_action_handler::script_hide_object_superweapon_display(
                        object_id as generals_game_domain::primitives::ObjectID,
                    );
                    self.mission
                        .script_hud
                        .script_superweapon_hidden_objects
                        .insert(ObjectId(object_id));
                }
                SuperweaponObjectDisplayMutation::Show { object_id } => {
                    #[cfg(feature = "game_client")]
                    game_client::core::script_action_handler::script_show_object_superweapon_display(
                        object_id as generals_game_domain::primitives::ObjectID,
                    );
                    self.mission
                        .script_hud
                        .script_superweapon_hidden_objects
                        .remove(&ObjectId(object_id));
                }
            }
        }

        for mutation in hooks.drain_named_special_power_countdown_mutations() {
            let _ = self.script_named_special_power_countdown(
                &mutation.unit_name,
                &mutation.power_name,
                mutation.op,
                mutation.seconds,
            );
        }

        if !hooks.drain_music_stop_requests().is_empty() {
            self.mission.cinematics.pending_music_stop = true;
        }

        #[cfg(feature = "game_client")]
        {
            if let Some(amount) = hooks.drain_oversize_terrain_requests().pop()
                && let Some(terrain) = ui.terrain.as_mut()
            {
                terrain.oversize_terrain(amount);
            }

            if let Some(level) = hooks.drain_border_shroud_levels().pop() {
                self.view.session_view.border_shroud_level = Some(level);
            }
        }
    }

    fn install_owned_final_zoom(&mut self, factor: f32, ease_in: f32, ease_out: f32) {
        if !self.view.session_view.scripted.motion.active
            && !self.view.session_view.camera.rotation_registers.active()
        {
            return;
        }
        // Source tests the active flags, not a positive remaining time. An
        // instant path still admits final axes after its terminal crossing;
        // scalar admission performs the original minimum-one-ms handling.
        let remaining = self.script_camera_remaining_seconds();
        let target = if self.view.session_view.scripted.motion.active {
            self.view.session_view.scripted.motion.points
                [self.view.session_view.scripted.motion.num_waypoints]
                .world()
        } else {
            self.view.session_view.target
        };
        let Some(max_zoom) = self.owned_script_camera_max_zoom_at(target) else {
            return;
        };
        let request = CameraZoomRequest {
            zoom: factor * max_zoom,
            duration_seconds: remaining.max(0.),
            ease_in_seconds: remaining * ease_in,
            ease_out_seconds: remaining * ease_out,
        };
        self.view.session_view.camera.install_zoom(
            request.zoom,
            request.duration_seconds,
            request.ease_in_seconds,
            request.ease_out_seconds,
        );
        self.mission.script_view.pending_camera_zoom = Some(request);
    }

    fn install_owned_final_pitch(&mut self, pitch: f32, ease_in: f32, ease_out: f32) {
        if !self.view.session_view.scripted.motion.active
            && !self.view.session_view.camera.rotation_registers.active()
        {
            return;
        }
        // Source tests the active flags, not a positive remaining time. An
        // instant path still admits final axes after its terminal crossing;
        // scalar admission performs the original minimum-one-ms handling.
        let remaining = self.script_camera_remaining_seconds();
        let request = CameraPitchRequest {
            pitch,
            duration_seconds: remaining.max(0.),
            ease_in_seconds: remaining * ease_in,
            ease_out_seconds: remaining * ease_out,
        };
        self.view.session_view.camera.install_pitch(
            request.pitch,
            request.duration_seconds,
            request.ease_in_seconds,
            request.ease_out_seconds,
        );
        self.mission.script_view.pending_camera_pitch = Some(request);
    }
}

fn resolve_text(ui: &mut ScriptPresentationEffects<'_>, label: &str) -> GameLogicResult<String> {
    match ui.ui.as_deref_mut() {
        Some(native_ui) => native_ui.game_text(label),
        None => Ok(label.to_owned()),
    }
}

fn timer_counters<'a>(
    interpreter: ScriptExecution<'_>,
    names: impl Iterator<Item = &'a String>,
) -> std::collections::HashMap<String, i32> {
    let frame = interpreter.interpreter().frame();
    names
        .filter_map(|name| {
            frame
                .variables
                .counter(name)
                .map(|counter| (name.clone(), counter.value))
        })
        .collect()
}

#[cfg(test)]
mod camera_focus_drain_tests;

#[cfg(test)]
mod retry_tests;

#[cfg(test)]
#[path = "script_action_effects/follow_admission_tests.rs"]
mod follow_admission_tests;
