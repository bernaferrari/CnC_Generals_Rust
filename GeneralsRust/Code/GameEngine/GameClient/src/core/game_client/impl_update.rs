// GameClient update loop, input/audio/drawable ticks, and post-draw UI.
// Split from `core/game_client.rs` dump. Included by `game_client/mod.rs`
// so this stays one logical `game_client` module (public API identical).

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
