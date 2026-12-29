//! Host script runtime loop and script-camera behavior.
#![allow(unused_imports, non_snake_case)]
use super::*;

impl GameLogic {
    #[cfg(test)]
    pub(in crate::game_logic) fn evaluate_and_execute_scripts(&mut self, dt: f32) {
        self.evaluate_and_execute_scripts_with_effects(dt, Default::default());
    }

    pub(in crate::game_logic) fn evaluate_and_execute_scripts_with_effects(
        &mut self,
        _dt: f32,
        mut ui: crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.with_own_services_mut(|this| {
            this.evaluate_and_execute_scripts_with_effects_bound(_dt, ui)
        })
    }

    fn evaluate_and_execute_scripts_with_effects_bound(
        &mut self,
        _dt: f32,
        mut ui: crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.scenario.scripts_loaded {
            return;
        }

        // The installed ScriptActionHandler has no ScriptContext parameter.
        // Refresh its per-session local-player view at the synchronous action-walk
        // boundary so audio actions observe the same current player as this world.
        self.scenario.scripting.mission_scripts
            .set_script_local_player_id(self.local_player_id());

        self.reconcile_script_trigger_edges();

        // Increment script frame counter
        self.scenario.mission_script_counter += 1;

        // C++ GameLogic.cpp:3600 — one TheScriptEngine->UPDATE() per logic frame.
        // The interpreter remains owned and callback-visible throughout the walk.
        let mut failed = false;
        self.with_script_execution(|engine, world| {
            let mut driver = script_execution_driver::HostScriptExecutionDriver::with_effects(
                world,
                engine,
                ui.reborrow(),
            );
            if let Err(err) = driver.advance_frame() {
                failed = true;
                log::error!("ScriptEngine::update failed: {err}");
            }
        });
        // Flush requests queued outside the action walk as well.
        if let Err(error) = self.apply_script_action_requests_with_effects(None, ui) {
            failed = true;
            log::error!("script presentation effects: {error}");
        }
        if failed {
            self.scenario.scripting.mission_script_failures = self.scenario.scripting.mission_script_failures.saturating_add(1);
        }

        let now = self.get_total_play_time();
        self.scenario.scripting.script_broadcasts.retain(|msg| now <= msg.expires_at);

        if self
            .mission.cinematics.cinematic_text
            .as_ref()
            .is_some_and(|(_, expires_at)| self.get_total_play_time() > *expires_at)
        {
            self.mission.cinematics.cinematic_text = None;
            self.mission.cinematics.cinematic_font = None;
        }

        if self
            .mission.cinematics.military_caption
            .as_ref()
            .is_some_and(|(_, expires_at)| self.get_total_play_time() > *expires_at)
        {
            self.mission.cinematics.military_caption = None;
        }
    }

    pub(in crate::game_logic::game_logic) fn military_caption_duration_seconds(
        duration_ms: i32,
    ) -> f32 {
        (duration_ms as f32 / 1000.0).max(0.0)
    }
}
