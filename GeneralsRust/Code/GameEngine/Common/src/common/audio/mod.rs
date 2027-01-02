//! Audio events, requests and the sound, music and speech managers, ported
//! from `GameEngine/Source/Common/Audio/`.

use generals_game_domain::audio::AudioAffect;

pub mod audio_cache;
pub mod audio_event_rts;
mod audio_paths;
pub mod audio_request;

pub mod dynamic_audio_event_info;
mod engine_audio;
pub mod map_ambient;
#[cfg(any(not(target_arch = "wasm32"), feature = "audio"))]
pub mod retail_adpcm;
pub mod game_audio;
pub mod game_music;
pub mod game_sounds;
pub mod game_speech;
pub mod gameplay_audio_dispatch;
pub mod rodio_spatial;
pub mod script_policy;

pub use audio_event_rts::{AC_ALL, AC_INTERRUPT, AC_LOOP, AudioEventInfo, AudioEventRts, AudioHandle, AudioInstance, AudioPriority, AudioType, Coord3D, MilesVolumeSliders, OwnerType, PortionToPlay, ST_ALLIES, ST_ENEMIES, ST_EVERYONE, ST_GLOBAL, ST_PLAYER, ST_SHROUDED, ST_UI, ST_WORLD, TimeOfDay, miles_get_effective_volume, miles_positional_gain, miles_positional_ranges};

pub use audio_cache::AudioFileCache;
pub use audio_request::{AudioRequest, RequestData, RequestType};

pub use dynamic_audio_event_info::{BitFlags, DynamicAudioEventInfo, OverriddenFields};

pub use engine_audio::{play_interface_sound, with_engine_audio};

pub use game_audio::{
    AHSV_STOP_THE_MUSIC, AHSV_STOP_THE_MUSIC_FADE, AudioLocalityRelationship,
    AudioLocalityResolver, AudioManager, AudioSettings, AudioSubmissionLocality, MiscAudio,
    MusicManager, SoundManager, SoundPlaybackHook, load_audio_event_inis,
    music_repeats_source_infinitely, register_animation_sound_library,
    register_audio_locality_resolver, register_sound_playback_hook,
    should_play_locally_for_players, sound_playback_hook_registered,
};

pub use game_music::{MusicManagerImpl, MusicTrack, create_music_manager};
pub use gameplay_audio_dispatch::{GameplayAudioDispatch, dispatch_ui_sound};

pub use game_sounds::{
    AudioShroudResolver, PlayNowAudioQueries, SoundManagerImpl, create_sound_manager,
    register_audio_shroud_resolver, shrouded_positional_event_is_blocked,
};

pub use game_speech::{Speaker, Speech, SpeechInfo, SpeechItem, SpeechManager};

pub type AsciiString = String;
pub type Real = f32;
pub type Bool = bool;
pub type Int = i32;
pub type UnsignedInt = u32;

#[cfg(test)]
mod audio_cache_capacity_tests;
#[cfg(test)]
mod audio_cache_owner_tests;
