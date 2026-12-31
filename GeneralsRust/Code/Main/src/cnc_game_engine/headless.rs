//! Native archive validation without a window, renderer, or input translator.
//! These modules use the same records and validators as the interactive host.
mod camera_continuation;
mod camera_height;
mod display_clock;
#[path = "mouse/continuation.rs"]
mod mouse;
#[path = "native_display/continuation.rs"]
mod native_display;
#[path = "modern_orders/continuation.rs"]
mod planned_orders;

pub(crate) use camera_continuation::NativeCameraContinuation;
mod host_authority;
#[cfg(test)]
pub(crate) mod native_audio_effects;
pub(crate) mod runtime_world_stage;
pub(crate) mod save_preview;
