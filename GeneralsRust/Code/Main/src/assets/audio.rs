////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Authored sound requests, coordinate conversion and volume calculations.
//! A headless match can admit events without linking a device backend.

#[cfg(feature = "game_client")]
mod playback;
#[cfg(feature = "game_client")]
pub use playback::AudioManager;

/// Audio affect types (matches C++ AudioAffect enum)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioAffect {
    Music,
    Sound,
    Sound3D,
    Speech,
    UI,
    Ambient,
}

/// Audio file formats supported by C&C Generals
#[derive(Debug, Clone, Copy)]
pub enum AudioFormat {
    WAV,
    OGG,
    MP3,
    Unknown,
}

impl AudioFormat {
    pub fn from_filename(filename: &str) -> Self {
        let filename_lower = filename.to_lowercase();
        if filename_lower.ends_with(".wav") {
            AudioFormat::WAV
        } else if filename_lower.ends_with(".ogg") {
            AudioFormat::OGG
        } else if filename_lower.ends_with(".mp3") {
            AudioFormat::MP3
        } else {
            AudioFormat::Unknown
        }
    }
}

/// Play an interface sound if the engine already has its mixer, and return the
/// handle of the sound that will be heard.
pub fn play_sound_through_the_audio(
    common: &std::sync::Arc<game_engine::common::common_services::CommonServices>,
    event_name: &str,
) -> Option<u32> {
    game_engine::common::audio::game_audio::get_audio_manager_in(common)?;
    let handle = game_engine::common::audio::play_interface_sound(common, event_name);
    // Real handles start at 1000; the topmost values are reasons for silence.
    (1000..0xFFFF_FFF0).contains(&handle).then_some(handle)
}

/// Delivery through the already selected native service with immutable
/// receiving admission facts; no Core player/object lookup for locality.
/// Attached spatial tracking remains the independent hq-4gta5s boundary.
pub(crate) fn play_admitted_sound_at(
    manager: &mut game_engine::common::audio::AudioManager,
    instance: &game_engine::common::audio::AudioInstance,
    event_name: &str,
    position_host_yup: Option<(f32, f32, f32)>,
    object: Option<&crate::game_logic::audio_dispatch_impl::AdmittedAudioObject>,
    player_index: Option<i32>,
    volume: Option<f32>,
    impact_cutoff_hz: Option<f32>,
    propagation_ms: f32,
    locality: &game_engine::common::audio::AudioSubmissionLocality,
    policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    selection: &mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
    variation_seed: Option<i32>,
) -> (Option<u32>, i32) {
    let mut event = game_engine::common::audio::AudioEventRts::new();
    event.admit_instance(instance);
    event.impact_cutoff_hz = impact_cutoff_hz;
    event.propagation_ms = propagation_ms;
    event.set_event_name(event_name.to_owned());
    if let Some(player) = player_index {
        event.set_player_index(player);
    }
    if let Some(object) = object {
        if let Some((identity, pose)) = &object.receiving {
            let position =
                game_engine::common::system::geometry::host_yup_to_cpp_zup(pose.x, pose.y, pose.z);
            event.set_receiving_object_spatial_owner(object.id, identity, position);
        } else {
            event.set_object_id(object.id);
        }
    } else if let Some((x, y, z)) = position_host_yup {
        let position = game_engine::common::system::geometry::host_yup_to_cpp_zup(x, y, z);
        event.set_position(&position);
    }
    if let Some(volume) = volume {
        event.set_volume(volume);
    }
    if let Some(seed) = variation_seed {
        // C++ copies the template-owned AudioEventRTS before playing, so the
        // persistent variation index seeds the fresh playback copy.
        event.set_playing_audio_index(seed);
    }
    let handle = manager.add_audio_event_with_policy(&event, locality, selection, policy, false);
    // GameAudio.cpp:424 already wrote the chosen index back onto this event;
    // the caller stores it as the template-slot memory for the next play.
    let written_index = event.get_playing_audio_index();
    (
        (1000..0xFFFF_FFF0).contains(&handle).then_some(handle),
        written_index,
    )
}

/// Same Miles product with an explicit listener / slider / INI snapshot.
pub fn live_gameplay_sfx_volume_with(
    event_name: &str,
    position_host_yup: Option<(f32, f32, f32)>,
    listener_leftover: game_engine::common::audio::Coord3D,
    sliders: &game_engine::common::audio::MilesVolumeSliders,
    info: Option<std::sync::Arc<game_engine::common::audio::AudioEventInfo>>,
) -> f32 {
    use game_engine::common::audio::{AudioEventRts, Coord3D, miles_get_effective_volume};

    let mut event = if let Some((x, y, z)) = position_host_yup {
        let converted = game_engine::common::system::geometry::host_yup_to_cpp_zup(x, y, z);
        let leftover = Coord3D {
            x: converted.x,
            y: converted.y,
            z: converted.z,
        };
        AudioEventRts::with_position(event_name, &leftover)
    } else {
        AudioEventRts::with_event_name(event_name)
    };
    // C++ `generatePlayInfo` with VolumeShift 0 → multiplier 1.0.
    event.set_volume_shift(1.0);
    if let Some(info) = info {
        event.set_audio_event_info(info);
    }
    miles_get_effective_volume(&event, &listener_leftover, sliders)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_gameplay_sfx_volume_applies_miles_inverse_falloff() {
        use game_engine::common::audio::{AudioEventInfo, Coord3D, MilesVolumeSliders, ST_WORLD};

        let sliders = MilesVolumeSliders::default();
        let listener = Coord3D {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let info = std::sync::Arc::new(AudioEventInfo {
            audio_name: "AmericaTankFire".to_string(),
            volume: 1.0,
            min_distance: 25.0,
            max_distance: 1000.0,
            type_field: ST_WORLD,
            ..Default::default()
        });

        let at_camera = live_gameplay_sfx_volume_with(
            "AmericaTankFire",
            Some((0.0, 0.0, 0.0)),
            listener,
            &sliders,
            Some(info.clone()),
        );
        let mid = live_gameplay_sfx_volume_with(
            "AmericaTankFire",
            Some((50.0, 0.0, 0.0)),
            listener,
            &sliders,
            Some(info.clone()),
        );
        let silent = live_gameplay_sfx_volume_with(
            "AmericaTankFire",
            Some((1000.0, 0.0, 0.0)),
            listener,
            &sliders,
            Some(info),
        );

        assert!(at_camera > mid, "near camera must be louder than mid range");
        assert!(mid > 0.0);
        assert_eq!(silent, 0.0, "C++ mutes at objDistance >= objMaxDistance");
        // 50/25 → gain 0.5; sound3DVolume default 0.75 → 0.375
        assert!((mid - 0.375).abs() < 1.0e-5);
    }

}
