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

/// Build leftover `AudioEventRts` for TheAudio, keeping world pose or object.
///
/// `position_host_yup` is Main Y-up `(x, height, z_ground)`. Leftover / C++
/// Coord3D is Z-up `(x, y_ground, z_height)` so Miles `playSample3D` pans.
/// `object_id` is C++ `setObjectID` — `OwnerType::Object` so leftover follows
/// the unit each frame. Object wins over a static pose (`setPosition` is a
/// no-op once the owner is `OT_Object`).
pub fn world_sfx_event(
    event_name: &str,
    position_host_yup: Option<(f32, f32, f32)>,
    object_id: Option<u32>,
) -> game_engine::common::audio::AudioEventRts {
    let mut event = game_engine::common::audio::AudioEventRts::with_event_name(event_name);
    if let Some(id) = object_id.filter(|&id| id != 0) {
        event.set_object_id(id);
    } else if let Some((x, y, z)) = position_host_yup {
        let leftover = game_engine::common::system::geometry::host_yup_to_cpp_zup(x, y, z);
        event.set_position(&leftover);
    }
    event
}

/// Leftover Miles is constructed (`THE_AUDIO`). Culled events stay silent.
pub fn leftover_the_audio_is_live() -> bool {
    game_engine::common::audio::game_audio::get_global_audio_manager().is_some()
}

/// C++ `TheAudio->addAudioEvent` (`AudioManager::addAudioEvent`, GameAudio.cpp).
///
/// Live UI/SFX play API. Routes only when Common `AudioManager` already has a
/// live handle (`get_global_audio_manager`). Special values
/// (`AHSV_NO_SOUND`/`AHSV_ERROR`/…) are treated as “no handle”.
pub fn play_sound_through_the_audio(
    audio: &gamelogic::helpers::TheAudio,
    event_name: &str,
) -> Option<u32> {
    play_sound_through_the_audio_at(audio, event_name, None, None)
}

/// Same as [`play_sound_through_the_audio`] with a world pose / object owner.
/// `audio` is the TheAudio of the engine that plays it.
pub fn play_sound_through_the_audio_at(
    audio: &gamelogic::helpers::TheAudio,
    event_name: &str,
    position_host_yup: Option<(f32, f32, f32)>,
    object_id: Option<u32>,
) -> Option<u32> {
    game_engine::common::audio::game_audio::get_global_audio_manager()?;
    let event = world_sfx_event(event_name, position_host_yup, object_id);
    let handle = audio.add_audio_event(&event);
    // C++ `AHSV_FIRST_HANDLE` is 1000; sentinels occupy the 0xFFFF_FFF0 band.
    if (1000..0xFFFF_FFF0).contains(&handle) {
        Some(handle)
    } else {
        None
    }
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

    #[test]
    fn world_sfx_event_keeps_host_pose_as_cpp_z_up() {
        use game_engine::common::audio::{Coord3D, OwnerType};
        let event = world_sfx_event("Explosion", Some((10.0, 4.0, 20.0)), None);
        assert_eq!(event.owner_type, OwnerType::Positional);
        assert_eq!(
            event.get_position().copied(),
            Some(Coord3D::new(10.0, 20.0, 4.0))
        );
        let ui = world_sfx_event("GUIClick", None, None);
        assert_eq!(ui.owner_type, OwnerType::Invalid);
        assert!(ui.get_position().is_none());
    }

    #[test]
    fn world_sfx_event_stamps_object_id_as_owner() {
        use game_engine::common::audio::{Coord3D, OwnerType};
        let event = world_sfx_event("VoiceSelect", Some((10.0, 4.0, 20.0)), Some(42));
        assert_eq!(event.owner_type, OwnerType::Object);
        assert_eq!(event.object_id, 42);
        assert_eq!(
            event.position_of_audio,
            Coord3D::ZERO,
            "C++ setPosition is a no-op once owner is OT_Object"
        );
        let zero = world_sfx_event("Explosion", Some((10.0, 4.0, 20.0)), Some(0));
        assert_eq!(zero.owner_type, OwnerType::Positional);
        assert_eq!(zero.object_id, u32::MAX);
    }

    #[test]
    fn leftover_the_audio_is_live_matches_global_manager() {
        assert_eq!(
            leftover_the_audio_is_live(),
            game_engine::common::audio::game_audio::get_global_audio_manager().is_some()
        );
    }
}
