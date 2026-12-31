#![allow(unused_imports, unused_variables, dead_code)]

//! Audio system module ported from C++ GeneralsMD/Code/GameEngine/Source/Common/Audio/
//!
//! ## C++ Parity Modules (direct ports)
//! - `audio_event_rts` — AudioEventRTS.cpp
//! - `audio_request` — AudioRequest.cpp
//! - `dynamic_audio_event_info` — DynamicAudioEventInfo.cpp
//! - `game_audio` — GameAudio.cpp (AudioManager, SoundManager, MusicManager)
//! - `game_music` — GameMusic.cpp
//! - `game_sounds` — GameSounds.cpp
//! - `game_speech` — GameSpeech.cpp
//! - `simple_player` — simpleplayer.cpp
//! - `url_launch` — urllaunch.cpp
//!
//! ## Rust-Only Modules (no C++ equivalent, gated behind `audio` feature)
//! These provide speculative abstractions for future audio engine work:
//! - `assets` — Audio asset management (no C++ counterpart)
//! - `effects` — Sound effect categorization (no C++ counterpart)
//! - `engine` — Core audio engine with rodio backend (no C++ counterpart)
//! - `mixing` — DSP mixing, EQ, reverb, compressor (no C++ counterpart)
//! - `spatial` — 3D spatial audio with HRTF (no C++ counterpart)
//! - `streaming` — Audio streaming for large files (no C++ counterpart)
//!
//! ## Note
//! The C++ audio system (5,248 lines across 9 files) is fully covered by
//! the parity modules above (totaling ~7,800 lines). The Rust-only modules
//! add ~6,700 lines of speculative audio infrastructure behind an optional
//! feature flag. Do NOT use Rust-only modules for C++ behavioral parity.

use generals_game_domain::math::PortableMath as _;
use std::sync::Arc;
use generals_game_domain::audio::AudioAffect;

// Public modules
pub mod audio_cache;
pub mod audio_event_rts;
mod audio_paths;
pub mod audio_request;

pub mod dynamic_audio_event_info;
pub mod map_ambient;
#[cfg(any(not(target_arch = "wasm32"), feature = "audio"))]
pub mod retail_adpcm;
pub mod game_audio;
pub mod game_music;
pub mod game_sounds;
pub mod game_speech;
pub mod gameplay_audio_dispatch;
pub mod rodio_spatial;
pub mod simple_player;
pub mod url_launch;

// New comprehensive audio system modules
pub mod assets; // Audio asset management and caching
#[cfg(not(target_arch = "wasm32"))]
pub mod engine; // Core audio engine with rodio backend
pub mod mixing; // Advanced audio mixing and effects
pub mod spatial; // 3D spatial audio with HRTF
pub mod streaming; // Audio streaming for large files // Sound effects management system

// Re-export commonly used types and functions
pub use audio_event_rts::{AC_ALL, AC_INTERRUPT, AC_LOOP, AudioEventInfo, AudioEventRts, AudioHandle, AudioInstance, AudioPriority, AudioType, Coord3D, MilesVolumeSliders, OwnerType, PortionToPlay, ST_ALLIES, ST_ENEMIES, ST_EVERYONE, ST_GLOBAL, ST_PLAYER, ST_SHROUDED, ST_UI, ST_WORLD, TimeOfDay, miles_get_effective_volume, miles_positional_gain, miles_positional_ranges};

pub use audio_cache::AudioFileCache;
pub use audio_request::{AudioRequest, RequestData, RequestType};

pub use dynamic_audio_event_info::{BitFlags, DynamicAudioEventInfo, OverriddenFields};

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

pub use simple_player::PlayerStatus;

pub use url_launch::{launch_url, make_escaped_url, open_local_file};

// Re-export new audio system components
#[cfg(not(target_arch = "wasm32"))]
pub use engine::{
    Audio3DParams, AudioCommand, AudioEngine, AudioEngineConfig, AudioListener, AudioResponse,
    AudioSource, AudioSourceState,
};

// Also re-export AudioQuality from mixing for convenience
pub use mixing::AudioQuality;

pub use spatial::{Direction3D, Position3D};

pub use assets::{AudioData, AudioFormat, AudioMetadata, CachePriority, SampleFormat};

pub use mixing::{AudioEffect, AudioQuality as MixingQuality, Compressor, SimpleReverb};

// Common type aliases used throughout the audio system
pub type AsciiString = String;
pub type Real = f32;
pub type Bool = bool;
pub type Int = i32;
pub type UnsignedInt = u32;
pub type TimeStamp = u64;
pub type HResult = i32;

// Common constants
pub const S_OK: HResult = 0;
pub const E_FAIL: HResult = -1;
pub const E_INVALIDARG: HResult = -2;

/// Utility function to convert decibels to linear volume
pub fn db_to_linear(db: Real) -> Real {
    if db <= -60.0 {
        0.0
    } else {
        10.0_f32.p_powf(db / 20.0)
    }
}

/// Utility function to convert linear volume to decibels
pub fn linear_to_db(linear: Real) -> Real {
    if linear <= 0.0 {
        -60.0
    } else {
        20.0 * linear.p_log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_volume_conversion() {
        // Test dB to linear conversion
        assert_eq!(db_to_linear(-60.0), 0.0);
        assert!((db_to_linear(0.0) - 1.0).abs() < 0.001);
        assert!((db_to_linear(-6.0) - 0.501).abs() < 0.01); // -6dB ≈ 0.5 linear

        // Test linear to dB conversion
        assert_eq!(linear_to_db(0.0), -60.0);
        assert!((linear_to_db(1.0) - 0.0).abs() < 0.001);
        assert!((linear_to_db(0.5) + 6.02).abs() < 0.1); // 0.5 linear ≈ -6dB
    }

}

#[cfg(test)]
mod audio_cache_owner_tests;

#[cfg(test)]
mod audio_cache_capacity_tests;

pub mod script_policy;
