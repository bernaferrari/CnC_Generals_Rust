////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! GameAudio - Main audio system manager
//! Westwood Studios Pacific
//! Converted to Rust

use generals_game_domain::math::PortableMath as _;
mod admission;
mod hooks;
mod mixer_control;
mod playback;
mod audio_length;
mod music_tracks;
mod locality_limits;
mod playing_list;
mod registry;
mod requests;
#[cfg(any(target_arch = "wasm32", feature = "native-playback"))]
mod rodio_hook;
pub use hooks::{
    music_repeats_source_infinitely, register_audio_locality_resolver,
    register_audio_view_resolver, register_sound_playback_hook, should_play_locally_for_players,
    sound_playback_hook_registered,
};
pub(crate) use hooks::with_sound_playback_hook;
use hooks::{
    affect_has, audio_view_resolver, event_matches_audio_affect, report_play_failure_once,
    report_play_failure_once_in,
};
#[cfg(test)]
use hooks::{play_failure_report_reason_for_tests, reset_play_failure_reports_for_tests};
pub use registry::{AudioSettings, MiscAudio};
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-playback"),
    all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")
))]
mod movie_pcm;
#[cfg(not(any(
    all(not(target_arch = "wasm32"), feature = "native-playback"),
    all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")
)))]
mod movie_pcm {
    /// No output can be installed without a playback backend.
    pub(super) enum MoviePcmOutput {}
    impl MoviePcmOutput {
        pub(super) fn open(&self, _: u32, _: u8, _: f32) -> Option<MoviePcmVoice> {
            match *self {}
        }
    }

    pub enum MoviePcmVoice {}
    impl MoviePcmVoice {
        pub fn enqueue(&mut self, _: Vec<f32>) { match *self {} }
        pub fn set_gain(&mut self, _: f32) { match *self {} }
        pub fn has_pending_samples(&self) -> bool { match *self {} }
        pub fn discard(&mut self) { match *self {} }
    }
}
pub use movie_pcm::MoviePcmVoice;
mod animation_bridge;
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
mod browser;
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
pub use browser::{BrowserAudioContent, BrowserAudioOutput};
#[cfg(all(not(target_arch = "wasm32"), feature = "native-playback"))]
pub use rodio_hook::{
    install_prewarmed_rodio_sink, register_rodio_playback_hook, spawn_rodio_default_sink_prewarm,
};
pub use animation_bridge::{
    get_audio_manager_in, get_global_audio_manager, initialize_global_audio_manager, load_audio_event_inis,
    register_animation_sound_library,
};
use crate::common::random_value::RandomState;
use animation_bridge::{
    apply_loaded_audio_settings_to_manager, read_audio_settings_from_game_fs, AnimatedSoundBridge,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "native-playback"))]
use rodio_hook::get_rodio_stream_handle;
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-playback"),
    all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")
))]
use rodio_hook::{wav_channel_count, CachedAudioBytes, RodioPlaybackHook, RodioSinkState, RodioVoice};
#[cfg(target_arch = "wasm32")]
use rodio_hook::{register_wasm_playback_hook, WasmPlaybackHook};

use super::audio_paths::AudioPathSettings;
use crate::common::audio::{
    audio_event_rts::{
        miles_event_world_position, miles_get_effective_volume, miles_positional_gain,
        miles_positional_ranges, AudioEventInfo, AudioEventRts, AudioHandle, AudioInstance, AudioPriority,
        AudioType, Coord3D, MilesVolumeSliders, ObjectId, PortionToPlay, AC_INTERRUPT, AC_LOOP,
        ST_GLOBAL,
    },
    audio_request::{AudioRequest, RequestType},
    game_music::create_music_manager,
    game_sounds::{create_sound_manager, PlayNowAudioQueries},
    rodio_spatial::{miles_initial_slider_volume, miles_slider_volume, stereo_pan},
};
use crate::common::game_common::MSEC_PER_LOGICFRAME_REAL;
use generals_game_domain::audio::AudioAffect;
use crate::common::system::file::FileAccess;
use crate::common::system::file_system::get_file_system;
use glam::Mat4;
use hound::WavReader;
use indexmap::IndexMap;
use lewton::inside_ogg::OggStreamReader;
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
use generals_browser_audio::rodio;
#[cfg(any(
    all(not(target_arch = "wasm32"), feature = "native-playback"),
    all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")
))]
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source, SpatialPlayer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use ww3d_animation::{initialize_animated_sound_mgr, set_sound_library, SoundLibraryBridge};
use ww3d_core::errors::{W3DError, W3DResult};

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

// Type aliases
pub type AsciiString = String;
pub type Real = f32;
pub type Bool = bool;
pub type Int = i32;
pub type UnsignedInt = u32;

/// Hook for routing AudioEventRts playback to the active client audio backend.
pub trait SoundPlaybackHook: Send + Sync {
    fn play(&self, event: &AudioEventRts) -> Result<(), String>;
    fn play_with_visibility(&self, event: &AudioEventRts, _on_screen: bool) -> Result<(), String> {
        self.play(event)
    }
    fn stop(&self, handle: AudioHandle);
    fn pause(&self, handle: AudioHandle);
    fn resume(&self, handle: AudioHandle);
    fn is_playing(&self, handle: AudioHandle) -> bool;
    fn set_listener_position(&self, _position: &Coord3D) {}
    /// C++ `AIL_set_3D_orientation` (`MilesAudioManager.cpp:2630`).
    fn set_listener_orientation(&self, _orientation: &Coord3D) {}
    fn set_event_volume(&self, _event: &AudioEventRts) {}
    /// C++ `AIL_set_*_volume` used by `processFadingList` / `adjustPlayingVolume`.
    fn set_sink_volume(&self, _handle: AudioHandle, _volume: Real) {}
    /// C++ `INFINITE_LOOP_COUNT - AIL_stream_loop_count` for currently playing music.
    fn music_loop_count(&self, _handle: AudioHandle) -> Int {
        0
    }
    fn is_sink_paused(&self, _handle: AudioHandle) -> bool {
        false
    }
}

// SOUND_PLAYBACK_HOOK → SystemStores.sound_playback_hook

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioLocalityRelationship {
    Allies,
    Enemies,
    Neutral,
}

/// Resolver for C++ shouldPlayLocally-style player/team checks.
pub trait AudioLocalityResolver: Send + Sync {
    fn get_local_player_index(&self) -> Option<Int>;
    fn get_observer_look_at_player_index(&self) -> Option<Int> {
        None
    }
    fn is_player_active(&self, player_index: Int) -> Bool;
    fn player_exists(&self, player_index: Int) -> Bool;
    fn has_default_team(&self, player_index: Int) -> Bool;
    fn get_relationship_to_local_team(
        &self,
        source_player_index: Int,
        local_player_index: Int,
    ) -> AudioLocalityRelationship;
}

/// Player facts frozen by the driving instance before audio submission.
/// No player or object lookup is needed while the audio manager admits the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioSubmissionLocality {
    owning_player_index: Int,
    owning_player_exists: Bool,
    local_player_index: Option<Int>,
    local_player_active: Bool,
    observer_look_at: Option<Int>,
    local_exists_and_has_team: Bool,
    relationship_to_local: AudioLocalityRelationship,
    position_shroud_clear: Option<bool>,
}

impl AudioSubmissionLocality {
    /// Window cues have no gameplay player. The device still applies the
    /// authored player restrictions, including the ST_UI exception.
    pub fn without_player() -> Self {
        Self {
            owning_player_index: -1,
            owning_player_exists: false,
            local_player_index: None,
            local_player_active: false,
            observer_look_at: None,
            local_exists_and_has_team: false,
            relationship_to_local: AudioLocalityRelationship::Neutral,
            position_shroud_clear: None,
        }
    }

    /// Carry the driving world's cell observation with a queued submission.
    pub fn with_position_shroud_clear(mut self, clear: Option<bool>) -> Self {
        self.position_shroud_clear = clear;
        self
    }

    pub fn from_resolver(owning_player_index: Int, resolver: &dyn AudioLocalityResolver) -> Self {
        let owning_player_exists = resolver.player_exists(owning_player_index);
        let Some(mut local_player_index) = resolver.get_local_player_index() else {
            return Self {
                owning_player_index,
                owning_player_exists,
                local_player_index: None,
                local_player_active: false,
                observer_look_at: resolver.get_observer_look_at_player_index(),
                local_exists_and_has_team: false,
                relationship_to_local: AudioLocalityRelationship::Neutral,
                position_shroud_clear: None,
            };
        };
        let local_player_active = resolver.is_player_active(local_player_index);
        if !local_player_active {
            if let Some(observer) = resolver.get_observer_look_at_player_index() {
                local_player_index = observer;
            }
        }
        let local_exists_and_has_team = resolver.player_exists(local_player_index)
            && resolver.has_default_team(local_player_index);
        let relationship_to_local =
            resolver.get_relationship_to_local_team(owning_player_index, local_player_index);
        Self {
            owning_player_index,
            owning_player_exists,
            local_player_index: Some(local_player_index),
            local_player_active,
            observer_look_at: resolver.get_observer_look_at_player_index(),
            local_exists_and_has_team,
            relationship_to_local,
            position_shroud_clear: None,
        }
    }

    fn should_play_locally(&self, event_info: &AudioEventInfo) -> Bool {
        should_play_locally_for_players(
            event_info.type_field,
            event_info.sound_type == AudioType::Music,
            self.owning_player_index,
            self.owning_player_exists,
            self.local_player_index,
            self.local_player_active,
            self.observer_look_at,
            self.local_exists_and_has_team,
            self.relationship_to_local,
        )
    }
}

enum AudioSubmission<'a> {
    Ambient(Option<Int>),
    StaticFx(&'a crate::common::common_services::CommonServices),
    Explicit(&'a AudioSubmissionLocality),
    Receiving(&'a AudioSubmissionLocality, &'a AudioInstance),
}

// AUDIO_LOCALITY_RESOLVER → SystemStores.audio_locality_resolver

/// Resolver for C++ TheTacticalView and TheTerrainLogic access needed by AudioManager::update().
pub trait AudioViewResolver: Send + Sync {
    fn get_tactical_view_position(&self) -> Coord3D;
    fn get_tactical_view_angle(&self) -> Real;
    fn get_3d_camera_position(&self) -> Coord3D;
    fn get_ground_height(&self, x: Real, y: Real) -> Real;
    /// C++ `MilesAudioManager::isOnScreen` via `TheTacticalView->worldToScreen`.
    fn is_world_position_on_screen(&self, pos: &Coord3D) -> bool {
        let cam = self.get_3d_camera_position();
        let ground = self.get_tactical_view_position();
        let mut look_x = ground.x - cam.x;
        let mut look_y = ground.y - cam.y;
        let mut look_z = ground.z - cam.z;
        let look_len = (look_x * look_x + look_y * look_y + look_z * look_z).sqrt();
        if look_len < 0.001 {
            let angle = self.get_tactical_view_angle();
            look_x = -angle.p_sin();
            look_y = angle.p_cos();
            look_z = 0.0;
        } else {
            look_x /= look_len;
            look_y /= look_len;
            look_z /= look_len;
        }
        let to_x = pos.x - cam.x;
        let to_y = pos.y - cam.y;
        let to_z = pos.z - cam.z;
        let to_len = (to_x * to_x + to_y * to_y + to_z * to_z).sqrt();
        if to_len < 0.001 {
            return true;
        }
        let dot = (to_x * look_x + to_y * look_y + to_z * look_z) / to_len;
        dot > 0.64
    }
}

include!("game_audio_view.rs");

// Audio system constants
const MAX_HW_PROVIDERS: usize = 4;
const NUM_VOLUME_TYPES: usize = 4;
use super::audio_event_rts::{ST_ALLIES, ST_ENEMIES, ST_EVERYONE, ST_PLAYER, ST_UI, ST_WORLD};

/// Forward declaration for managers
pub trait MusicManager: Send + Sync {
    fn add_audio_event(&mut self, event: AudioEventRts);
    fn remove_audio_event(&mut self, handle: AudioHandle);
}

pub trait SoundManager: Send + Sync {
    fn add_audio_event(&mut self, event: AudioEventRts) -> Result<(), String>;
    fn can_play_now(&self, event: &AudioEventRts) -> bool;
    fn can_play_now_checked(
        &self,
        event: &mut AudioEventRts,
        queries: &PlayNowAudioQueries,
    ) -> bool {
        let _ = (event, queries);
        false
    }
    fn can_play_now_checked_lazy(
        &self,
        event: &mut AudioEventRts,
        queries: &PlayNowAudioQueries,
        violates_limit: &mut dyn FnMut(&mut AudioEventRts) -> bool,
        _shroud_clear: Option<&mut dyn FnMut(&Coord3D) -> bool>,
    ) -> bool {
        let mut queries = *queries;
        queries.violates_limit = violates_limit(event);
        self.can_play_now_checked(event, &queries)
    }
    fn post_process_load(&mut self) {}
    fn update(&mut self) {}
    fn reset(&mut self) {}
    fn set_listener_position(&mut self, _position: &Coord3D) {}
    fn configure_sample_capacity(&mut self, _samples_2d: UnsignedInt, _samples_3d: UnsignedInt) {}
    fn notify_of_2d_sample_start(&mut self);
    fn notify_of_3d_sample_start(&mut self);
    fn notify_of_2d_sample_completion(&mut self);
    fn notify_of_3d_sample_completion(&mut self);
    fn get_available_samples(&self) -> Int;
    fn get_available_3d_samples(&self) -> Int;
    fn stop_all_sounds(&mut self) {
        // Default: no-op. Concrete implementations should clear their playing sound lists.
    }
    fn cleanup_completed_sounds(&mut self) {
        // Default: no-op. Concrete implementations should prune finished sounds.
    }
}

/// C++ `MilesAudioManager` fading-list entry (`m_fadingAudio` / `m_framesFaded`).
struct FadingAudio {
    event: AudioEventRts,
    frames_faded: UnsignedInt,
}

/// The main audio manager - the life of audio
///
/// When audio is requested to play, it is done so in the following manner:
/// 1) An AudioEventRts is created on the stack.
/// 2) Its guts are copied from elsewhere (for instance, a ThingTemplate, or MiscAudio).
/// 3) It is added to TheAudio via TheAudio.add_audio_event(...)
///
/// The return value from add_audio_event can be saved in case the sound needs to loop and/or be
/// terminated at some point.
pub struct AudioManager {
    /// C++ `GameAudioRandomValue` stream owned by this audio manager.
    audio_random: RandomState,
    /// Optional receiving backend. Absence retains the legacy installed backend.
    playback_recipient: playback::PlaybackRecipient,
    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    browser_audio_content: Option<Arc<BrowserAudioContent>>,
    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    browser_play_failures: browser::FailureLog,
    movie_pcm_output: Option<movie_pcm::MoviePcmOutput>,
    // Settings and configuration
    audio_settings: AudioSettings,
    misc_audio: MiscAudio,

    // Managers
    music_manager: Option<Box<dyn MusicManager + Send + Sync>>,
    sound_manager: Option<Box<dyn SoundManager + Send + Sync>>,

    // State
    listener_position: Coord3D,
    listener_orientation: Coord3D,
    fading_audio: Vec<FadingAudio>,
    audio_requests: Vec<AudioRequest>,
    active_audio_events: IndexMap<AudioHandle, AudioEventRts>,
    music_tracks: Vec<AsciiString>,
    current_music_track: AsciiString,

    // Audio event registry
    all_audio_event_info: HashMap<AsciiString, Arc<AudioEventInfo>>,
    /// Per-manager audio file duration cache (was process FILE_LENGTH_CACHE).
    file_length_cache: parking_lot::Mutex<HashMap<AsciiString, Real>>,
    audio_handle_pool: AudioHandle,
    adjusted_volumes: Vec<(AsciiString, Real)>,
    /// C++ `MilesAudioManager::m_audioForcePlayed` (briefing HAUDIO list).
    audio_force_played: Vec<AudioEventRts>,

    // Volume controls
    /// Listener preference, independent of script fades and playback pauses.
    muted_music_instances: Vec<Weak<()>>,
    music_volume: Real,
    sound_volume: Real,
    sound_3d_volume: Real,
    speech_volume: Real,

    script_music_volume: Real,
    script_sound_volume: Real,
    script_sound_3d_volume: Real,
    script_speech_volume: Real,

    system_music_volume: Real,
    system_sound_volume: Real,
    system_sound_3d_volume: Real,
    system_speech_volume: Real,
    zoom_volume: Real,

    silent_audio_event: AudioEventRts,
    saved_values: Option<[Real; NUM_VOLUME_TYPES]>,

    // State flags
    speech_on: Bool,
    sound_on: Bool,
    sound_3d_on: Bool,
    music_on: Bool,
    volume_has_changed: Bool,
    hardware_accel: Bool,
    surround_speakers: Bool,
    music_playing_from_cd: Bool,
    disallow_speech: Bool,
}

impl Default for AudioManager {
    fn default() -> Self {
        Self::new()
    }
}

pub const AHSV_NO_SOUND: AudioHandle = 0x0000_0000;
pub const AHSV_ERROR: AudioHandle = 0xFFFF_FFFF;
pub const AHSV_NOT_FOR_LOCAL: AudioHandle = 0xFFFF_FFFE;
pub const AHSV_MUTED: AudioHandle = 0xFFFF_FFFD;
pub const AHSV_STOP_THE_MUSIC: AudioHandle = 0xFFFF_FFF0;
pub const AHSV_STOP_THE_MUSIC_FADE: AudioHandle = 0xFFFF_FFF1;
const AHSV_FIRST_HANDLE: AudioHandle = 1000;

#[cfg(test)]
mod audio_settings_archive_tests {
    use super::*;
    use crate::common::system::big_file_system::BigArchiveBackend;
    use crate::common::system::file_system::FileSystemBackend as _;
    use crate::common::system::local_file_system::LocalFileSystem;
    use crate::common::system::subsystem_interface::SubsystemInterface as CommonSubsystemInterface;

    /// Replicate the boot mount for installations that ship only BIG archives.
    pub(super) fn mount_retail_audio_archive() -> bool {
        use crate::common::system::install_layout::{find_file_case_insensitive, zh_install_roots};
        let Some(assets) = zh_install_roots()
            .into_iter()
            .find(|root| find_file_case_insensitive(root, "INIZH.big").is_some())
        else {
            return false;
        };
        let file_system = get_file_system();
        let mut guard = file_system.lock().expect("FileSystem lock");
        let local: &mut LocalFileSystem = guard.ensure_backend(LocalFileSystem::new);
        local.add_search_path(&assets);
        let big: &mut BigArchiveBackend = guard.ensure_backend(BigArchiveBackend::new);
        big.add_search_path(&assets);
        big.reset();
        guard.clear_cache();
        CommonSubsystemInterface::init(&mut *guard).expect("mount retail audio assets");
        true
    }

    /// (c) When the loose AudioSettings.ini fails to parse, the retail
    /// archive copy (INIZH.big `Data\INI\AudioSettings.ini`) must drive the
    /// live mix values instead of the compiled defaults.
    #[test]
    fn archived_audio_settings_apply_retail_mix_values() {
        if !mount_retail_audio_archive() {
            eprintln!("skipping: no retail INIZH.big");
            return;
        }
        load_audio_event_inis();

        let settings = crate::common::ini::ini_audio_settings::get_audio_settings()
            .expect("AudioSettings must be parsed (loose or archived)");
        let settings = settings.read();
        // Retail AudioSettings.ini (INIZH.big): SampleCount2D = 4,
        // SampleCount3D = 25, StreamCount = 3.
        assert_eq!(settings.sample_count_2d, 4);
        assert_eq!(settings.sample_count_3d, 25);
        assert_eq!(settings.stream_count, 3);
        assert_eq!(settings.sounds_extension, "wav");
    }
}

#[cfg(test)]
#[path = "game_audio_owned_view_tests.rs"]
mod owned_audio_view_tests;

#[cfg(test)]
#[path = "scoped_receipt_reset_tests.rs"]
mod scoped_receipt_reset_tests;

#[cfg(test)]
#[path = "script_audio_owner_tests.rs"]
mod script_audio_owner_tests;
