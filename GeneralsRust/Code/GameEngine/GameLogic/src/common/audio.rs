//! Audio system utilities

use serde::{Deserialize, Serialize};

/// Audio handle type
pub type AudioHandle = u32;

/// Time of day enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimeOfDay {
    Morning,
    Day,
    Evening,
    Night,
}

#[cfg(test)]
mod leftover_audio_event_rts_tests {
    use super::*;
    use game_engine::common::audio::{AudioEventRts, Coord3D, OwnerType};

    #[test]
    fn leftover_the_audio_missing_info_returns_ahsv_error() {
        // C++ AudioManager::addAudioEvent (GameAudio.cpp:391-396)
        let world = crate::system::engine_stores::new_world_services();
        let audio = crate::helpers::TheAudio::of(&world);
        let event = AudioEventRts::with_event_name("DefinitelyNotARealAudioEvent_hq_wlv76");
        let handle = audio.add_audio_event(&event);
        assert_eq!(
            handle,
            game_engine::common::audio::game_audio::AHSV_ERROR,
            "missing AudioEventInfo must return AHSV_Error, not a blank invented event"
        );
    }

    #[test]
    fn leftover_the_audio_length_ms_missing_info_is_zero() {
        let world = crate::system::engine_stores::new_world_services();
        let audio = crate::helpers::TheAudio::of(&world);
        let event = AudioEventRts::with_event_name("DefinitelyNotARealAudioEvent_hq_wlv76_len");
        assert_eq!(audio.get_audio_length_ms(&event), 0.0);
    }

    #[test]
    fn is_currently_playing_queries_manager_not_nonzero_handle() {
        // C++ AudioEventRTS::isCurrentlyPlaying queried TheAudio; the owner
        // facade keeps that behavior after the mirror method is removed.
        let world = crate::system::engine_stores::new_world_services();
        let audio = crate::helpers::TheAudio::of(&world);
        let mut ev = AudioEventRts::with_event_name("Afterburner");
        ev.set_playing_handle(1001);
        assert!(
            !audio.is_currently_playing(ev.get_playing_handle()),
            "nonzero handle is not playing unless the owning manager reports the sample"
        );
    }

    #[test]
    fn leftover_set_object_id_ignores_later_position() {
        // C++ AudioEventRTS::setPosition is a no-op once owner is OT_Object.
        let mut ev = AudioEventRts::with_event_name("TrainClickety");
        ev.set_object_id(42);
        ev.set_position(&Coord3D::new(10.0, 20.0, 30.0));
        assert_eq!(ev.get_owner_type(), OwnerType::Object);
        assert_eq!(ev.get_object_id(), 42);
        assert!(!ev.is_positional());
        assert_eq!(ev.position_of_audio, Coord3D::ZERO);
    }

    #[test]
    fn leftover_default_volume_is_unset() {
        // C++ AudioEventRTS default m_volume is -1 (use AudioEventInfo).
        let ev = AudioEventRts::with_event_name("Impact");
        assert_eq!(ev.volume, -1.0);
        assert!(!ev.has_caller_volume());
        let mut scaled = ev;
        scaled.set_volume(0.25);
        assert!(scaled.has_caller_volume());
    }
}
