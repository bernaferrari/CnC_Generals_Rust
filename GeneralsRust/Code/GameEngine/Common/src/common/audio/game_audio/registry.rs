//! Audio settings, MiscAudio, manager lifecycle, reset, and event catalog registry.

use super::*;

/// Speaker types for audio configuration
pub static SPEAKER_TYPES: &[&str] = &[
    "2 Speakers",
    "Headphones",
    "Surround Sound",
    "4 Speaker",
    "5.1 Surround",
    "7.1 Surround",
];


/// Audio settings configuration
#[derive(Debug, Clone)]
pub struct AudioSettings {
    pub audio_root: AsciiString,
    pub sounds_folder: AsciiString,
    pub music_folder: AsciiString,
    pub streaming_folder: AsciiString,
    pub sounds_extension: AsciiString,

    pub use_digital: Bool,
    pub use_midi: Bool,
    pub output_rate: Int,
    pub output_bits: Int,
    pub output_channels: Int,
    pub sample_count_2d: Int,
    pub sample_count_3d: Int,
    pub stream_count: Int,

    pub preferred_3d_provider: [AsciiString; 5], // 4 HW + 1 SW
    pub default_speaker_type_2d: UnsignedInt,
    pub default_speaker_type_3d: UnsignedInt,

    pub min_volume: Real,
    pub global_min_range: Int,
    pub global_max_range: Int,
    pub drawable_ambient_frames: UnsignedInt,
    pub fade_audio_frames: UnsignedInt,
    pub max_cache_size: UnsignedInt,
    pub relative_2d_volume: Real,
    pub default_sound_volume: Real,
    pub default_3d_sound_volume: Real,
    pub default_speech_volume: Real,
    pub default_music_volume: Real,
    pub microphone_desired_height_above_terrain: Real,
    pub microphone_max_percentage_between_ground_and_camera: Real,
    pub zoom_min_distance: Real,
    pub zoom_max_distance: Real,
    pub zoom_sound_volume_percentage_amount: Real,

    // User preference volumes
    pub preferred_sound_volume: Real,
    pub preferred_3d_sound_volume: Real,
    pub preferred_speech_volume: Real,
    pub preferred_music_volume: Real,
}

impl Default for AudioSettings {
    fn default() -> Self {
        AudioSettings {
            audio_root: "Data\\Audio".to_string(),
            sounds_folder: "Sounds".to_string(),
            music_folder: "Music".to_string(),
            streaming_folder: "Speech".to_string(),
            sounds_extension: "wav".to_string(),

            use_digital: true,
            use_midi: false,
            output_rate: 44100,
            output_bits: 16,
            output_channels: 2,
            sample_count_2d: 16,
            sample_count_3d: 16,
            stream_count: 8,

            preferred_3d_provider: [
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ],
            default_speaker_type_2d: 0,
            default_speaker_type_3d: 0,

            min_volume: 0.01,
            global_min_range: 25,
            global_max_range: 1000,
            drawable_ambient_frames: 30,
            fade_audio_frames: 60,
            max_cache_size: 16 * 1024 * 1024, // 16 MB
            relative_2d_volume: 1.0,
            default_sound_volume: 0.75,
            default_3d_sound_volume: 0.75,
            default_speech_volume: 0.55,
            default_music_volume: 0.55,
            microphone_desired_height_above_terrain: 200.0,
            microphone_max_percentage_between_ground_and_camera: 0.5,
            zoom_min_distance: 200.0,
            zoom_max_distance: 2000.0,
            zoom_sound_volume_percentage_amount: 0.25,

            preferred_sound_volume: 0.75,
            preferred_3d_sound_volume: 0.75,
            preferred_speech_volume: 0.55,
            preferred_music_volume: 0.55,
        }
    }
}

/// Miscellaneous audio events
#[derive(Debug, Default)]
pub struct MiscAudio {
    // This would contain predefined audio events for UI sounds, etc.
    pub ui_sounds: HashMap<String, AudioEventRts>,
}

impl AudioManager {
    /// Receive decoded movie audio on an already running application mixer.
    #[cfg(any(not(target_arch = "wasm32"), all(target_os = "unknown", feature = "browser-audio")))]
    pub fn bind_movie_pcm_mixer(&mut self, mixer: rodio::mixer::Mixer) {
        self.movie_pcm_output = Some(movie_pcm::MoviePcmOutput::from_mixer(mixer));
    }

    pub fn open_movie_pcm(&self, sample_rate: u32, channels: u8, gain: f32) -> Option<MoviePcmVoice> {
        #[cfg(any(not(target_arch = "wasm32"), all(target_os = "unknown", feature = "browser-audio")))]
        {
            if sample_rate == 0 || channels == 0 {
                return None;
            }
            let output = self.movie_pcm_output.as_ref()?;
            Some(MoviePcmVoice::new(output.mixer.clone(), sample_rate, channels, gain))
        }
        #[cfg(all(target_arch = "wasm32", not(all(target_os = "unknown", feature = "browser-audio"))))]
        {
            let _ = (sample_rate, channels, gain);
            None
        }
    }

    /// Audio stream of this manager (seeded by the owner at C++ `InitRandom`).
    pub fn audio_random_mut(&mut self) -> &mut RandomState {
        &mut self.audio_random
    }

    pub fn new() -> Self {
        AudioManager {
            audio_random: RandomState::default(),
            playback_recipient: playback::PlaybackRecipient::default(),
            #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
            browser_audio_content: None,
            #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
            browser_play_failures: Default::default(),
            #[cfg(any(not(target_arch = "wasm32"), all(target_os = "unknown", feature = "browser-audio")))]
            movie_pcm_output: None,
            audio_settings: AudioSettings::default(),
            misc_audio: MiscAudio::default(),
            music_manager: Some(create_music_manager()),
            sound_manager: Some(create_sound_manager()),
            listener_position: Coord3D::ZERO,
            listener_orientation: Coord3D {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            audio_requests: Vec::new(),
            fading_audio: Vec::new(),
            active_audio_events: IndexMap::new(),
            music_tracks: Vec::new(),
            current_music_track: String::new(),
            all_audio_event_info: HashMap::new(),
            file_length_cache: parking_lot::Mutex::new(HashMap::new()),
            audio_handle_pool: 1000, // Start at some reasonable value
            adjusted_volumes: Vec::new(),
            audio_force_played: Vec::new(),

            music_volume: 0.0,
            sound_volume: 0.0,
            sound_3d_volume: 0.0,
            speech_volume: 0.0,

            script_music_volume: 1.0,
            script_sound_volume: 1.0,
            script_sound_3d_volume: 1.0,
            script_speech_volume: 1.0,

            system_music_volume: 0.55,
            system_sound_volume: 0.75,
            system_sound_3d_volume: 0.75,
            system_speech_volume: 0.55,
            zoom_volume: 1.0,

            silent_audio_event: AudioEventRts::new(),
            saved_values: None,

            speech_on: true,
            sound_on: true,
            sound_3d_on: true,
            music_on: true,
            volume_has_changed: false,
            hardware_accel: false,
            surround_speakers: false,
            music_playing_from_cd: false,
            disallow_speech: false,
        }
    }

    /// Bind an already-owned backend without publishing a process recipient.
    /// Construction remains inert; init and update retain their existing roles.
    pub fn with_playback_hook(recipient: Box<dyn SoundPlaybackHook>) -> Self {
        let mut manager = Self::new();
        manager.playback_recipient = playback::PlaybackRecipient::owned(recipient);
        manager
    }

    pub fn init(&mut self) {
        // Initialize volumes from settings
        self.system_music_volume = self.audio_settings.preferred_music_volume;
        self.system_sound_volume = self.audio_settings.preferred_sound_volume;
        self.system_sound_3d_volume = self.audio_settings.preferred_3d_sound_volume;
        self.system_speech_volume = self.audio_settings.preferred_speech_volume;

        self.music_volume = self.system_music_volume;
        self.sound_volume = self.system_sound_volume;
        self.sound_3d_volume = self.system_sound_3d_volume;
        self.speech_volume = self.system_speech_volume;

        if let Some(sound_mgr) = &mut self.sound_manager {
            let samples_2d = self.audio_settings.sample_count_2d.max(1) as UnsignedInt;
            let samples_3d = self.audio_settings.sample_count_3d.max(1) as UnsignedInt;
            sound_mgr.configure_sample_capacity(samples_2d, samples_3d);
        }
    }

    pub fn post_process_load(&mut self) {
        if let Some(sound_mgr) = &mut self.sound_manager {
            sound_mgr.post_process_load();
        }
    }

    /// Retire receipts belonging to one receiving native owner, without
    /// resetting another session's device events, requests or script volume.
    /// Application teardown still uses reset()/shutdown for the whole service.
    pub fn retire_audio_handles(&mut self, handles: &[AudioHandle]) {
        if handles.is_empty() {
            return;
        }
        for &handle in handles {
            if let Some(event) = self.active_audio_events.shift_remove(&handle) {
                self.notify_sample_completion_if_effect(&event);
            }
            if handle >= AHSV_FIRST_HANDLE && handle < 0xFFFF_FFF0 {
                let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
            }
        }
        self.fading_audio
            .retain(|fade| !handles.contains(&fade.event.get_playing_handle()));
        self.audio_force_played
            .retain(|event| !handles.contains(&event.get_playing_handle()));
        self.audio_requests.retain(|request| {
            let handle = request.get_handle().or_else(|| {
                request
                    .get_pending_event()
                    .map(AudioEventRts::get_playing_handle)
            });
            !handle.is_some_and(|handle| handles.contains(&handle))
        });
    }

    /// A queued, playing or fading receipt still belongs to the mixer even
    /// when the playback backend has no active voice for it yet.
    pub fn contains_audio_handle(&self, handle: AudioHandle) -> bool {
        self.active_audio_events.contains_key(&handle)
            || self.pending_play_events().any(|event| event.get_playing_handle() == handle)
            || self.fading_audio.iter().any(|fade| fade.event.get_playing_handle() == handle)
            || self.audio_force_played.iter().any(|event| event.get_playing_handle() == handle)
    }

    pub fn reset(&mut self) {
        // Stop all actively playing sounds through the backend before clearing bookkeeping.
        let handles: Vec<AudioHandle> = self.active_audio_events.keys().copied().collect();
        for handle in handles {
            let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
        }
        // C++ MilesAudioManager::reset/stopAllAudioImmediately also releases
        // m_fadingAudio. These streams have already left active_audio_events.
        for fading in &self.fading_audio {
            let handle = fading.event.get_playing_handle();
            let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
        }
        let force_handles: Vec<AudioHandle> = self
            .audio_force_played
            .iter()
            .map(|event| event.get_playing_handle())
            .collect();
        for handle in force_handles {
            let _ = self.playback_recipient.with_hook(|hook| hook.stop(handle));
        }
        self.audio_force_played.clear();

        // Clear out any adjusted volumes
        self.adjusted_volumes.clear();
        self.active_audio_events.clear();
        self.fading_audio.clear();
        self.audio_requests.clear();
        self.current_music_track.clear();

        // Reset scripted volumes (C++ resets to 1.0)
        self.script_music_volume = 1.0;
        self.script_sound_volume = 1.0;
        self.script_sound_3d_volume = 1.0;
        self.script_speech_volume = 1.0;

        // Restore the final values to system defaults
        self.music_volume = self.system_music_volume;
        self.sound_volume = self.system_sound_volume;
        self.sound_3d_volume = self.system_sound_3d_volume;
        self.speech_volume = self.system_speech_volume;

        self.disallow_speech = false;
        self.volume_has_changed = true;

        if let Some(sound_mgr) = &mut self.sound_manager {
            sound_mgr.reset();
        }
        self.remove_level_specific_audio_event_infos();
    }

    pub fn get_audio_event_info(&self, event_name: &str) -> Option<Arc<AudioEventInfo>> {
        self.find_audio_event_info(event_name)
    }

    pub fn is_valid_audio_event(&self, event_to_check: &AudioEventRts) -> bool {
        if event_to_check.get_event_name().is_empty() {
            return false;
        }

        event_to_check.get_audio_event_info().is_some()
            || self
                .find_audio_event_info(event_to_check.get_event_name())
                .is_some()
    }

    pub fn new_audio_event_info(&mut self, audio_name: String) -> Option<Arc<AudioEventInfo>> {
        if self.all_audio_event_info.contains_key(&audio_name) {
            // Already exists
            return self.all_audio_event_info.get(&audio_name).cloned();
        }

        let event_info = Arc::new(AudioEventInfo {
            sound_type: AudioType::SoundEffect,
            control: 0,
            audio_name: audio_name.clone(),
            volume: 0.5,
            sounds_morning: Vec::new(),
            sounds: Vec::new(),
            sounds_night: Vec::new(),
            sounds_evening: Vec::new(),
            attack_sounds: Vec::new(),
            decay_sounds: Vec::new(),
            pitch_shift_min: 1.0,
            pitch_shift_max: 1.0,
            volume_shift: 0.0,
            min_volume: 0.0,
            limit: 0,
            loop_count: 1,
            delay_min: 0.0,
            delay_max: 0.0,
            filename: String::new(),
            sound_type_field: AudioType::SoundEffect,
            type_field: 0,
            priority: AudioPriority::Normal,
            min_distance: 0.0,
            max_distance: 100.0,
            ..Default::default()
        });

        self.all_audio_event_info
            .insert(audio_name, event_info.clone());
        Some(event_info)
    }

    pub fn find_audio_event_info(&self, event_name: &str) -> Option<Arc<AudioEventInfo>> {
        self.all_audio_event_info.get(event_name).cloned()
    }

    pub fn register_audio_event_info(&mut self, info: AudioEventInfo) {
        self.all_audio_event_info
            .insert(info.audio_name.clone(), Arc::new(info));
    }

    /// C++ `AudioManager::removeLevelSpecificAudioEventInfos` (GameAudio.cpp:854-871).
    pub fn remove_level_specific_audio_event_infos(&mut self) {
        self.all_audio_event_info
            .retain(|_, info| !info.is_level_specific());
    }

    pub(super) fn audio_paths(&self) -> AudioPathSettings {
        let paths = AudioPathSettings::from_settings(&self.audio_settings);
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        let paths = paths.with_browser_content(self.browser_audio_content.clone());
        paths
    }

    pub(super) fn report_play_failure(&mut self, event: &str, reason: &str) {
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        if self.browser_audio_content.is_some() {
            self.log_browser_play_failure(event, reason);
            return;
        }
        report_play_failure_once(event, reason);
    }

    /// Apply parsed settings to this receiving manager and initialize its mix.
    pub fn apply_receiving_audio_settings(
        &mut self,
        src: &crate::common::ini::ini_audio_settings::AudioSettings,
    ) {
        self.audio_settings.audio_root = src.audio_root.clone();
        self.audio_settings.sounds_folder = src.sounds_folder.clone();
        self.audio_settings.music_folder = src.music_folder.clone();
        self.audio_settings.streaming_folder = src.streaming_folder.clone();
        self.audio_settings.sounds_extension = src.sounds_extension.clone();
        self.audio_settings.use_digital = src.use_digital;
        self.audio_settings.use_midi = src.use_midi;
        self.audio_settings.output_rate = src.output_rate;
        self.audio_settings.output_bits = src.output_bits;
        self.audio_settings.output_channels = src.output_channels;
        self.audio_settings.sample_count_2d = src.sample_count_2d;
        self.audio_settings.sample_count_3d = src.sample_count_3d;
        self.audio_settings.stream_count = src.stream_count;
        self.audio_settings.min_volume = src.min_volume;
        self.audio_settings.global_min_range = src.global_min_range;
        self.audio_settings.global_max_range = src.global_max_range;
        self.audio_settings.drawable_ambient_frames = src.drawable_ambient_frames;
        self.audio_settings.fade_audio_frames = src.fade_audio_frames;
        self.audio_settings.max_cache_size = src.max_cache_size;
        self.audio_settings.relative_2d_volume = src.relative_2d_volume;
        self.audio_settings.default_sound_volume = src.default_sound_volume;
        self.audio_settings.default_3d_sound_volume = src.default_3d_sound_volume;
        self.audio_settings.default_speech_volume = src.default_speech_volume;
        self.audio_settings.default_music_volume = src.default_music_volume;
        self.audio_settings.preferred_sound_volume = src.preferred_sound_volume;
        self.audio_settings.preferred_3d_sound_volume = src.preferred_3d_sound_volume;
        self.audio_settings.preferred_speech_volume = src.preferred_speech_volume;
        self.audio_settings.preferred_music_volume = src.preferred_music_volume;
        self.audio_settings.microphone_desired_height_above_terrain =
            src.microphone_desired_height_above_terrain;
        self.audio_settings
            .microphone_max_percentage_between_ground_and_camera =
            src.microphone_max_percentage_between_ground_and_camera;
        self.audio_settings.zoom_min_distance = src.zoom_min_distance;
        self.audio_settings.zoom_max_distance = src.zoom_max_distance;
        self.audio_settings.zoom_sound_volume_percentage_amount =
            src.zoom_sound_volume_percentage_amount;
        self.init();
    }

    /// Apply the receiving world's parsed MiscAudio UI mappings.
    pub fn apply_receiving_misc_audio(
        &mut self,
        src: &crate::common::ini::ini_misc_audio::MiscAudio,
    ) {
        self.misc_audio.ui_sounds.clear();
        let insert =
            |map: &mut std::collections::HashMap<String, AudioEventRts>,
             name: &str,
             event: &crate::common::ini::ini_misc_audio::AudioEventRTS| {
                let event_name = event.playable_event_name();
                if !event_name.is_empty() {
                    map.insert(name.to_string(), AudioEventRts::with_event_name(event_name));
                }
            };
        insert(
            &mut self.misc_audio.ui_sounds,
            "RadarNotifyUnitUnderAttackSound",
            &src.radar_unit_under_attack_sound,
        );
        insert(
            &mut self.misc_audio.ui_sounds,
            "RadarNotifyHarvesterUnderAttackSound",
            &src.radar_harvester_under_attack_sound,
        );
        insert(
            &mut self.misc_audio.ui_sounds,
            "RadarNotifyStructureUnderAttackSound",
            &src.radar_structure_under_attack_sound,
        );
        insert(
            &mut self.misc_audio.ui_sounds,
            "RadarNotifyInfiltrationSound",
            &src.radar_infiltration_sound,
        );
    }

    pub fn get_audio_settings(&self) -> &AudioSettings {
        &self.audio_settings
    }

    pub fn get_misc_audio(&self) -> &MiscAudio {
        &self.misc_audio
    }
}
