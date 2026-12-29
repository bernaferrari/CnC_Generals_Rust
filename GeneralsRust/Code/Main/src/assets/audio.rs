////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

// AudioManager - Core audio management system matching C++ implementation
// This file mirrors the structure and functionality of the original C++ AudioManager

use crate::assets::archive::ArchiveFileSystem;
use anyhow::{Result, anyhow};
use log::{debug, error, info, warn};
use rodio::mixer::Mixer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::collections::{HashSet, VecDeque};
use std::io::Cursor;
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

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

/// Only direct file playback reaches the fallback mixer. Authored events and
/// music belong to the receiving world's TheAudio device.
struct EffectVoice {
    sink: Player,
    scale: f32,
}

impl EffectVoice {
    fn apply_gain(&self, gain: f32) {
        self.sink.set_volume((gain * self.scale).clamp(0.0, 1.0));
    }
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

/// Keeps the device stream on the thread that opened it while the shared
/// device owner preserves the shim handle's strong lifetime.
struct OutputStreamKeepalive {
    shutdown: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for OutputStreamKeepalive {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn spawn_output_stream_owner() -> Result<(OutputStreamKeepalive, Arc<MixerDeviceSink>)> {
    let (ready_tx, ready_rx) = mpsc::channel();
    let (shutdown_tx, shutdown_rx) = mpsc::channel();

    let thread = thread::Builder::new()
        .name("rodio-output-stream".into())
        .spawn(move || match DeviceSinkBuilder::open_default_sink() {
            Ok(mut output) => {
                output.log_on_drop(false);
                let output = Arc::new(output);
                if ready_tx.send(Ok(Arc::clone(&output))).is_err() {
                    return;
                }
                let _output = output;
                let _ = shutdown_rx.recv();
            }
            Err(err) => {
                let _ = ready_tx.send(Err(err.to_string()));
            }
        })
        .map_err(|e| anyhow!("Failed to spawn audio stream thread: {}", e))?;

    let device = match ready_rx.recv() {
        Ok(Ok(device)) => device,
        Ok(Err(err)) => {
            let _ = thread.join();
            return Err(anyhow!("Failed to initialize audio output: {}", err));
        }
        Err(_) => {
            let _ = thread.join();
            return Err(anyhow!(
                "Audio stream thread exited before reporting output device status"
            ));
        }
    };

    Ok((
        OutputStreamKeepalive {
            shutdown: Some(shutdown_tx),
            thread: Some(thread),
        },
        device,
    ))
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

/// AudioManager - Main audio management class (mirrors C++ AudioManager)
/// Handles all audio operations including music, sound effects, and voice
pub struct AudioManager {
    /// Keeps the cpal/rodio output stream alive on its owner thread.
    #[allow(dead_code)]
    output: Option<OutputStreamKeepalive>,
    device: Option<Arc<MixerDeviceSink>>,
    #[cfg(test)]
    offline_mixer: Option<Mixer>,

    sound_effects: VecDeque<EffectVoice>,
    effects_enabled: bool,

    // Global audio settings (matching C++ member variables)
    master_volume: f32,
    music_volume: f32,
    sfx_volume: f32,
    speech_volume: f32,
    ui_volume: f32,
    ambient_volume: f32,

    cleanup_accumulator: f32,
    /// TheAudio of the engine owning these assets; unbound assets have no
    /// TheAudio to route authored events through.
    engine_audio: Option<gamelogic::helpers::TheAudio>,
}

impl AudioManager {
    /// Bind the TheAudio of the engine that owns these assets.
    pub fn bind_engine_audio(&mut self, audio: gamelogic::helpers::TheAudio) {
        self.engine_audio = Some(audio);
    }

    fn play_through_engine_audio(&self, event_name: &str) -> Option<u32> {
        play_sound_through_the_audio(self.engine_audio.as_ref()?, event_name)
    }

    /// Initialize AudioManager (matches C++ constructor)
    pub fn new() -> Result<Self> {
        Ok(Self {
            // Keep construction lightweight. The original C++ startup path does not block the
            // shell on immediate device activation, and opening the host audio device here can
            // stall first-frame startup badly on some platforms.
            output: None,
            device: None,
            #[cfg(test)]
            offline_mixer: None,
            sound_effects: VecDeque::new(),
            effects_enabled: true,
            master_volume: 1.0,
            music_volume: 0.7,
            sfx_volume: 0.8,
            speech_volume: 0.8,
            ui_volume: 0.9,
            ambient_volume: 0.6,
            cleanup_accumulator: 0.0,
            engine_audio: None,
        })
    }

    fn playback_mixer(&self) -> Option<Mixer> {
        #[cfg(test)]
        if let Some(mixer) = &self.offline_mixer {
            return Some(mixer.clone());
        }
        self.device
            .as_ref()
            .map(|device| device.mixer().clone())
    }

    fn ensure_output_device(&mut self) -> Result<()> {
        if self.playback_mixer().is_some() {
            return Ok(());
        }

        let (output, device) = spawn_output_stream_owner()?;
        self.output = Some(output);
        self.device = Some(device);
        info!("Audio output device activated");
        Ok(())
    }

    /// Play sound effect (matches C++ `TheAudio->addAudioEvent`).
    ///
    /// Local archive/rodio decode is leftover and used only when Common
    /// TheAudio / AudioManager produced no live handle.
    pub fn play_sound_effect(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        sound_name: &str,
    ) -> Result<()> {
        self.play_sound_effect_scaled(archive_system, sound_name, 1.0)
    }

    /// Rodio leftover path with a Miles effective-volume scale.
    ///
    /// `volume_scale` is C++ `getEffectiveVolume` (INI Volume × 3D slider /
    /// zoom × inverse-distance). Zero mutes at max range without decoding.
    pub fn play_sound_effect_scaled(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        sound_name: &str,
        volume_scale: f32,
    ) -> Result<()> {
        self.play_sound_effect_scaled_sync(archive_system, sound_name, volume_scale)
    }

    pub(crate) fn play_sound_effect_scaled_sync(
        &mut self,
        archive_system: &mut ArchiveFileSystem,
        sound_name: &str,
        volume_scale: f32,
    ) -> Result<()> {
        if volume_scale <= 0.0 {
            return Ok(());
        }
        if self.play_through_engine_audio(sound_name).is_some() {
            return Ok(());
        }

        self.ensure_output_device()?;

        debug!("Playing sound effect: {}", sound_name);

        self.cleanup_finished_sounds();
        const MAX_VOICES: usize = 32;
        if self.sound_effects.len() >= MAX_VOICES
            && let Some(oldest) = self.sound_effects.pop_front()
        {
            oldest.sink.stop();
        }

        // Load sound from archive
        let audio_data = archive_system
            .open_file_sync(sound_name)
            .map_err(|e| anyhow!("Failed to load sound effect {}: {}", sound_name, e))?;

        // Create cursor and decoder
        let cursor = Cursor::new(audio_data);

        // Create decoder with proper noise prevention
        let source = Decoder::new(cursor)
            .map_err(|e| anyhow!("Failed to decode sound effect {}: {}", sound_name, e))?;

        // Create sink and play
        if let Some(mixer) = self.playback_mixer() {
            let sink = Player::connect_new(&mixer);
            let voice = EffectVoice {
                sink,
                scale: volume_scale,
            };
            voice.apply_gain(self.effect_gain());
            voice.sink.append(source);
            self.sound_effects.push_back(voice);
            debug!("Started playing sound effect: {}", sound_name);
        }

        Ok(())
    }

    pub fn pause_audio(&self, affect: AudioAffect) {
        if affect != AudioAffect::Music {
            for voice in &self.sound_effects {
                voice.sink.pause();
            }
        }
    }

    pub fn resume_audio(&self, affect: AudioAffect) {
        if affect != AudioAffect::Music {
            for voice in &self.sound_effects {
                voice.sink.play();
            }
        }
    }

    fn effect_gain(&self) -> f32 {
        if self.effects_enabled {
            self.sfx_volume * self.master_volume
        } else {
            0.0
        }
    }

    fn update_effect_gain(&self) {
        let gain = self.effect_gain();
        for voice in &self.sound_effects {
            voice.apply_gain(gain);
        }
    }

    pub fn set_on(&mut self, enabled: bool, affect: AudioAffect) {
        if matches!(affect, AudioAffect::Sound | AudioAffect::Sound3D) {
            self.effects_enabled = enabled;
            self.update_effect_gain();
        }
    }

    pub fn set_volume(&mut self, affect: AudioAffect, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        match affect {
            AudioAffect::Music => self.music_volume = volume,
            AudioAffect::Sound | AudioAffect::Sound3D => {
                self.sfx_volume = volume;
                self.update_effect_gain();
            }
            AudioAffect::Speech => self.speech_volume = volume,
            AudioAffect::UI => self.ui_volume = volume,
            AudioAffect::Ambient => self.ambient_volume = volume,
        }
    }

    /// Get volume for specific audio affect type (matches C++ getVolume)
    pub fn get_volume(&self, affect: AudioAffect) -> f32 {
        match affect {
            AudioAffect::Music => self.music_volume,
            AudioAffect::Sound | AudioAffect::Sound3D => self.sfx_volume,
            AudioAffect::Speech => self.speech_volume,
            AudioAffect::UI => self.ui_volume,
            AudioAffect::Ambient => self.ambient_volume,
        }
    }

    /// Set master volume (matches C++ setMasterVolume)
    pub fn set_master_volume(&mut self, volume: f32) {
        self.master_volume = volume.clamp(0.0, 1.0);

        self.update_effect_gain();
    }

    /// Get master volume (matches C++ getMasterVolume)
    pub fn get_master_volume(&self) -> f32 {
        self.master_volume
    }

    /// Stop all sounds (matches C++ stopAllSounds)
    pub fn stop_all_sounds(&mut self) {
        for voice in self.sound_effects.drain(..) {
            voice.sink.stop();
        }
    }

    fn cleanup_finished_sounds(&mut self) {
        self.sound_effects.retain(|voice| !voice.sink.empty());
    }

    /// Update audio system (matches C++ update) - call every frame
    pub fn update(&mut self) {
        self.cleanup_finished_sounds();
        self.cleanup_accumulator = 0.0;
    }

    /// Update the audio system using authoritative timing from the WW3D engine.
    pub fn update_with_time(&mut self, delta_time: f32, _total_time: f32) {
        self.cleanup_accumulator += delta_time.max(0.0);
        if self.cleanup_accumulator >= 0.016 {
            self.cleanup_finished_sounds();
            self.cleanup_accumulator = 0.0;
        }
    }

    pub(super) fn engine_audio(&self) -> Option<&gamelogic::helpers::TheAudio> {
        self.engine_audio.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}
    fn assert_sync<T: Sync>() {}

    #[test]
    fn send_sync_wrapper_is_gone_and_audio_types_are_honestly_send() {
        // The old generic wrapper marked every T as thread-safe. That type must stay gone.

        assert_send::<Player>();
        assert_sync::<Player>();
        assert_send::<Arc<MixerDeviceSink>>();
        assert_sync::<Arc<MixerDeviceSink>>();
        assert_send::<AudioManager>();
        assert_send::<OutputStreamKeepalive>();

        let manager = AudioManager::new().expect("AudioManager constructs without a device");
        assert!(manager.device.is_none());
        assert!(manager.engine_audio().is_none());
        assert!(manager.sound_effects.is_empty());
        assert_eq!(manager.get_master_volume(), 1.0);
    }

    #[test]
    fn fallback_wav_plays_only_on_its_owners_mixer() {
        let directory = tempfile::tempdir().unwrap();
        let mut wav = b"RIFF\xa4\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x80\0\0\0".to_vec();
        wav.extend([0, 0x40].repeat(64));
        let cue = directory.path().join("cue.wav");
        std::fs::write(&cue, wav).unwrap();
        let mut archive = ArchiveFileSystem::new();

        let rate = rodio::SampleRate::new(8_000).unwrap();
        let (mixer, output) = rodio::mixer::mixer(rodio::ChannelCount::MIN, rate);
        let (peer_mixer, mut peer_output) = rodio::mixer::mixer(rodio::ChannelCount::MIN, rate);
        let mut owner = AudioManager::new().unwrap();
        let mut peer = AudioManager::new().unwrap();
        owner.offline_mixer = Some(mixer);
        peer.offline_mixer = Some(peer_mixer);

        owner
            .play_sound_effect_scaled_sync(&mut archive, cue.to_str().unwrap(), 0.5)
            .unwrap();

        // Changes to the mixer preserve both mute and per-cue attenuation.
        owner.set_on(false, AudioAffect::Sound);
        owner.set_master_volume(0.25);
        assert_eq!(owner.sound_effects[0].sink.volume(), 0.0);
        owner.set_on(true, AudioAffect::Sound);
        assert!((owner.sound_effects[0].sink.volume() - 0.1).abs() < 0.001);
        owner.set_master_volume(1.0);

        // Allow the player's initial silent queue span to drain.
        let peak = output.take(4_096).map(f32::abs).fold(0.0, f32::max);
        assert!((peak - 0.2).abs() < 0.001, "scaled WAV peak was {peak}");
        assert_eq!(peer_output.next(), None);
        assert!(peer.sound_effects.is_empty());
    }

    #[test]
    fn play_sound_through_the_audio_requires_live_common_handle() {
        // C++ AudioManager::addAudioEvent (GameAudio.cpp) via TheAudio.
        // Pre-fix Main assets::audio opened its own rodio sink and never
        // consulted Common THE_AUDIO. A missing handle must not initialize
        // Miles/rodio from the UI play wrapper.
        let unbound = AudioManager::new().expect("AudioManager constructs without a device");
        assert!(
            unbound.play_through_engine_audio("UnitSelect").is_none(),
            "assets of no engine have no TheAudio to play through"
        );

        // Same addAudioEvent contract the live wrapper uses once a handle exists.
        // Local manager: no global init, no audio device startup.
        let mut audio = game_engine::common::audio::AudioManager::new();
        let before = audio.pending_play_request_count();
        let _ = audio.new_audio_event_info("UnitSelect".to_string());
        let event = game_engine::common::audio::AudioEventRts::with_event_name("UnitSelect");
        let handle = audio.add_audio_event(&event);
        assert!(
            handle >= 1000,
            "C++ AHSV_FIRST_HANDLE is 1000; got {handle}"
        );
        let after = audio.pending_play_request_count();
        assert!(
            after > before,
            "Common AudioManager must queue AR_Play (before={before}, after={after})"
        );
    }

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
