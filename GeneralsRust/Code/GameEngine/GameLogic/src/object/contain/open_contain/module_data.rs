//! OpenContain module configuration re-exports and leftover module sound helpers.

use super::super::ContainerIniParse;
use game_engine::common::audio::AudioEventRts;
use crate::common::{ObjectID, UnsignedInt};
use crate::helpers::TheAudio;
use game_engine::common::ini::INIError;

pub(in crate::object::contain) use generals_sim::object::open_contain::OPEN_CONTAIN_FIELDS;
pub use generals_sim::object::open_contain::OpenContainModuleData;
#[cfg(test)]
pub(super) use generals_sim::object::open_contain::parse_door_open_time;

pub(super) fn leftover_contain_sound_name_is_playable(name: &str) -> bool {
    !name.is_empty() && !name.eq_ignore_ascii_case("NONE")
}

/// C++ `OpenContain::doLoadSound` / `doUnloadSound` TheAudio add.
fn leftover_play_contain_module_sound(
    audio: Option<&TheAudio>,
    event_name: Option<&str>,
    object_id: ObjectID,
    now: UnsignedInt,
    last_frame: &mut UnsignedInt,
) {
    let Some(name) = event_name.filter(|n| leftover_contain_sound_name_is_playable(n)) else {
        return;
    };
    if now == *last_frame {
        return;
    }
    let mut event = AudioEventRts::with_event_name(name);
    if object_id != 0 {
        event.set_object_id(object_id);
    }
    if let Some(audio) = audio {
        audio.add_audio_event(&event);
    }
    *last_frame = now;
}

/// C++ `OpenContain::doLoadSound` — module EnterSound once per frame.
pub fn leftover_do_load_sound(
    audio: Option<&TheAudio>,
    enter_sound: Option<&str>,
    object_id: ObjectID,
    load_sounds_enabled: bool,
    now: UnsignedInt,
    last_load_sound_frame: &mut UnsignedInt,
) {
    if !load_sounds_enabled {
        return;
    }
    leftover_play_contain_module_sound(audio, enter_sound, object_id, now, last_load_sound_frame);
}

/// C++ `OpenContain::doUnloadSound` — module ExitSound once per frame.
pub fn leftover_do_unload_sound(
    audio: Option<&TheAudio>,
    exit_sound: Option<&str>,
    object_id: ObjectID,
    now: UnsignedInt,
    last_unload_sound_frame: &mut UnsignedInt,
) {
    leftover_play_contain_module_sound(audio, exit_sound, object_id, now, last_unload_sound_frame);
}

impl ContainerIniParse for OpenContainModuleData {
    fn parse_from_config(&mut self, config: &str) -> Result<(), INIError> {
        OpenContainModuleData::parse_from_config(self, config)
    }
}
