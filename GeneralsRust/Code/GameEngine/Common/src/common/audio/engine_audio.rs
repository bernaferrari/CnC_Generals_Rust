//! Audio of one engine, for callers that hold its services and no game object.

use super::game_audio::{get_audio_manager_in, initialize_global_audio_manager};
use super::{AudioEventRts, AudioHandle, AudioManager, AudioSubmissionLocality};
use crate::common::common_services::{CommonServices, with_common_services};
use crate::common::system::critical_section::lock_or_recover;
use std::sync::Arc;

/// Use this engine's mixer. The first use creates it with its sound definitions.
pub fn with_engine_audio<R>(
    common: &Arc<CommonServices>,
    use_audio: impl FnOnce(&mut AudioManager) -> R,
) -> R {
    with_common_services(common, || {
        let audio = get_audio_manager_in(common).unwrap_or_else(initialize_global_audio_manager);
        use_audio(&mut lock_or_recover(&audio))
    })
}

/// Play a sound that belongs to no player or place, such as a button click.
pub fn play_interface_sound(common: &Arc<CommonServices>, event_name: &str) -> AudioHandle {
    with_engine_audio(common, |audio| {
        audio.add_audio_event_with_locality(
            &AudioEventRts::with_event_name(event_name),
            &AudioSubmissionLocality::without_player(),
        )
    })
}
