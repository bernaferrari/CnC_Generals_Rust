// GameClient update loop, input/audio/drawable ticks, and post-draw UI.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

impl GameClient {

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
