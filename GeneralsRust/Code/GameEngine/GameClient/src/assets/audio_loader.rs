//! # Advanced Audio System
//!
//! Decoded asset cache and instance-owned Rodio playback.

use glam::Vec3;
use rodio::{
    Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source, buffer::SamplesBuffer,
    mixer::Mixer, source::ChannelVolume,
};
#[path = "audio_loader/effects.rs"]
mod effects;

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use thiserror::Error;

use super::{AssetError, AssetHandle};

/// Audio loading and processing errors
#[derive(Error, Debug)]
pub enum AudioError {
    #[error("Audio format not supported: {format} for file {path}")]
    UnsupportedFormat { path: String, format: String },
    #[error("Audio decoding failed: {path} - {error}")]
    DecodingFailed { path: String, error: String },
    #[error("Audio engine error: {0}")]
    EngineError(String),
    #[error("Track creation failed: {0}")]
    TrackFailed(String),
    #[error("Effect processing failed: {effect} - {error}")]
    EffectFailed { effect: String, error: String },
    #[error("Audio streaming error: {0}")]
    StreamingError(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Audio format types supported
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioFormat {
    Wav,
    Mp3,
    Ogg,
    Flac,
    M4A,
    Custom(u32), // For C&C specific formats
}

impl AudioFormat {
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_lowercase().as_str() {
            "wav" => Self::Wav,
            "mp3" => Self::Mp3,
            "ogg" => Self::Ogg,
            "flac" => Self::Flac,
            "m4a" => Self::M4A,
            _ => Self::Custom(0),
        }
    }
}

/// Audio asset type categories
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioAssetType {
    Music,
    SoundEffect,
    Voice,
    Ambient,
    UI,
    Weapon,
    Vehicle,
    Environment,
}

/// Audio quality settings
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AudioQuality {
    Low,    // 22kHz, mono/stereo
    Medium, // 44kHz, stereo
    High,   // 48kHz, stereo/5.1
    Ultra,  // 96kHz, 7.1 surround
}

impl AudioQuality {
    pub fn sample_rate(self) -> u32 {
        match self {
            Self::Low => 22050,
            Self::Medium => 44100,
            Self::High => 48000,
            Self::Ultra => 96000,
        }
    }

    pub fn channels(self) -> u16 {
        match self {
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 6,
            Self::Ultra => 8,
        }
    }
}

/// Audio playback state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
    Fading,
    Streaming,
}

/// 3D audio settings
#[derive(Debug, Clone)]
pub struct Audio3DSettings {
    pub position: Vec3,
    pub velocity: Vec3,
    pub orientation: Vec3,
    pub min_distance: f32,
    pub max_distance: f32,
    pub rolloff_factor: f32,
    pub doppler_factor: f32,
    pub cone_inner_angle: f32,
    pub cone_outer_angle: f32,
    pub cone_outer_gain: f32,
}

impl Default for Audio3DSettings {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            orientation: Vec3::new(0.0, 0.0, -1.0),
            min_distance: 25.0,
            max_distance: 100.0,
            rolloff_factor: 1.0,
            doppler_factor: 1.0,
            cone_inner_angle: 360.0,
            cone_outer_angle: 360.0,
            cone_outer_gain: 0.0,
        }
    }
}

/// Audio listener settings (camera/player position)
#[derive(Debug, Clone)]
pub struct AudioListener {
    pub position: Vec3,
    pub velocity: Vec3,
    pub forward: Vec3,
    pub up: Vec3,
    pub gain: f32,
}

impl Default for AudioListener {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            forward: Vec3::new(0.0, 0.0, -1.0),
            up: Vec3::new(0.0, 1.0, 0.0),
            gain: 1.0,
        }
    }
}

/// Environmental audio effects
#[derive(Debug, Clone)]
pub struct AudioEnvironment {
    pub name: String,
    pub reverb_time: f32,
    pub reverb_decay: f32,
    pub reverb_density: f32,
    pub air_absorption: f32,
    pub echo_delay: f32,
    pub echo_feedback: f32,
    pub low_pass_cutoff: f32,
    pub high_pass_cutoff: f32,
}

impl Default for AudioEnvironment {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            reverb_time: 1.0,
            reverb_decay: 0.5,
            reverb_density: 0.7,
            air_absorption: 0.0,
            echo_delay: 0.0,
            echo_feedback: 0.0,
            low_pass_cutoff: 20000.0,
            high_pass_cutoff: 20.0,
        }
    }
}

/// Audio asset metadata
#[derive(Debug, Clone)]
pub struct AudioAsset {
    pub handle: AssetHandle,
    pub path: PathBuf,
    pub name: String,
    pub format: AudioFormat,
    pub asset_type: AudioAssetType,
    pub duration: Duration,
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: u16,
    pub file_size: u64,
    pub is_looping: bool,
    pub is_streaming: bool,
    pub quality: AudioQuality,
    pub tags: Vec<String>,

    // 3D audio properties
    pub spatial_settings: Option<Audio3DSettings>,

    // Playback settings
    pub volume: f32,
    pub pitch: f32,
    pub priority: AudioAssetPriority,

    // Performance data
    pub load_time: Duration,
    pub last_played: Option<Instant>,
    pub play_count: u64,
}

/// Audio priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AudioAssetPriority {
    Critical = 0, // UI sounds, essential game audio
    High = 1,     // Player actions, important effects
    Normal = 2,   // General sound effects
    Low = 3,      // Ambient sounds
    Lowest = 4,   // Optional background audio
}

/// Audio loading settings
#[derive(Debug, Clone)]
pub struct AudioLoadSettings {
    pub asset_type: AudioAssetType,
    pub quality: AudioQuality,
    pub enable_streaming: bool,
    pub enable_3d: bool,
    pub spatial_settings: Option<Audio3DSettings>,
    pub volume: f32,
    pub pitch: f32,
    pub looping: bool,
    pub preload: bool,
}

impl Default for AudioLoadSettings {
    fn default() -> Self {
        Self {
            asset_type: AudioAssetType::SoundEffect,
            quality: AudioQuality::Medium,
            enable_streaming: false,
            enable_3d: false,
            spatial_settings: None,
            volume: 1.0,
            pitch: 1.0,
            looping: false,
            preload: false,
        }
    }
}

/// Audio playback instance
pub struct AudioInstance {
    pub id: u64,
    pub asset_handle: AssetHandle,
    pub state: PlaybackState,
    pub volume: f32,
    pub pitch: f32,
    pub position: Option<Vec3>,
    pub start_time: Instant,
    pub fade_target: Option<f32>,
    pub fade_duration: Option<Duration>,
    voice: Player,
    category: AudioAssetType,
    spatial: Option<SpatialVoice>,
}

impl std::fmt::Debug for AudioInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioInstance")
            .field("id", &self.id)
            .field("asset_handle", &self.asset_handle)
            .field("state", &self.state)
            .field("volume", &self.volume)
            .field("pitch", &self.pitch)
            .field("position", &self.position)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct SpatialVoice {
    position: Vec3,
    min_distance: f32,
    max_distance: f32,
    gains: Arc<Mutex<[f32; 2]>>,
}

impl SpatialVoice {
    fn update(&self, listener: &AudioListener) {
        let delta = self.position - listener.position;
        let relative_distance = ((delta.length() - self.min_distance)
            / (self.max_distance - self.min_distance))
            .clamp(0.0, 1.0);
        // Match the authored linear distance curve in decibels.
        let gain = if relative_distance < 1.0 {
            10.0_f32.powf(-3.0 * relative_distance)
        } else {
            0.0
        };
        let right = listener.forward.cross(listener.up).normalize_or_zero();
        let pan = right.dot(delta.normalize_or_zero()) * 0.375;
        *self.gains.lock() =
            [gain * (0.625 - pan), gain * (0.625 + pan)];
    }
}

struct AudioOutput {
    device: MixerDeviceSink,
    effects: Mixer,
}

impl AudioOutput {
    fn open(environment: Arc<Mutex<Option<AudioEnvironment>>>) -> Result<Self, AudioError> {
        let mut device = DeviceSinkBuilder::open_default_sink()
            .map_err(|err| AudioError::EngineError(format!("Cannot open asset audio: {err}")))?;
        device.log_on_drop(false);
        let effects = effects::connect(device.mixer(), device.config().sample_rate(), environment);
        Ok(Self { device, effects })
    }
}

/// Loaded audio: asset metadata, the path index used for cache hits, and the
/// decoded samples playback consumes. One cell so a load publishes all three
/// maps together.
struct AudioStore {
    assets: HashMap<AssetHandle, Arc<AudioAsset>>,
    index: HashMap<PathBuf, AssetHandle>,
    sound_data: HashMap<AssetHandle, SamplesBuffer>,
}

impl AudioStore {
    fn new() -> Self {
        Self {
            assets: HashMap::new(),
            index: HashMap::new(),
            sound_data: HashMap::new(),
        }
    }
}

/// Cohesive audio cache, live playback voices, and telemetry updated under one lock.
struct AudioState {
    /// Loaded assets: metadata, path index and decoded sound data.
    // THREAD: producer→consumer handoff — load tasks write, play tasks read.
    store: AudioStore,
    /// Live playback instances keyed by instance id.
    // THREAD: play/stop/pause run on tokio audio tasks, `is_sound_playing` is
    // polled on the game thread.
    active_instances: HashMap<u64, AudioInstance>,
    /// Cumulative telemetry counters.
    // THREAD: incremented by concurrent load/play tasks, read by `get_stats`.
    stats: AudioStats,
}

impl AudioState {
    fn new() -> Self {
        Self {
            store: AudioStore::new(),
            active_instances: HashMap::new(),
            stats: AudioStats::default(),
        }
    }
}

/// Complete Audio System
pub struct AudioLoader {
    // Open an output on first playback. Decode and cache operations need no device.
    output: Mutex<Option<AudioOutput>>,

    /// Loaded assets, live playback instances, and cumulative telemetry.
    state: RwLock<AudioState>,

    /// Monotonic instance-id source (`fetch_add` — no lock needed).
    instance_counter: AtomicU64,

    listener: AudioListener,

    // Environmental effects
    environment: Arc<Mutex<Option<AudioEnvironment>>>,
    environments: HashMap<String, AudioEnvironment>,

    // Configuration
    config: AudioConfig,
}

/// Audio system configuration
#[derive(Debug, Clone)]
pub struct AudioConfig {
    pub master_volume: f32,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub voice_volume: f32,
    pub ui_volume: f32,
    pub quality: AudioQuality,
    pub max_concurrent_sounds: u32,
    pub enable_3d_audio: bool,
    pub enable_environmental_effects: bool,
    pub streaming_buffer_size: u32,
    pub cache_size_mb: u32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            music_volume: 0.8,
            sfx_volume: 1.0,
            voice_volume: 1.0,
            ui_volume: 1.0,
            quality: AudioQuality::Medium,
            max_concurrent_sounds: 64,
            enable_3d_audio: true,
            enable_environmental_effects: true,
            streaming_buffer_size: 4096,
            cache_size_mb: 128,
        }
    }
}

/// Audio system statistics
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct AudioStats {
    pub total_assets: u64,
    pub memory_used_mb: f32,
    pub active_instances: u32,
    pub total_played: u64,
    pub streaming_instances: u32,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub average_load_time_ms: f32,
    pub peak_concurrent_sounds: u32,
}

impl AudioLoader {
    /// Create new audio loader
    pub fn new() -> Result<Self, AudioError> {
        let config = AudioConfig::default();

        // Create predefined environments
        let mut environments = HashMap::new();

        environments.insert(
            "outdoor".to_string(),
            AudioEnvironment {
                name: "Outdoor".to_string(),
                reverb_time: 0.2,
                reverb_decay: 0.1,
                reverb_density: 0.1,
                air_absorption: 0.1,
                ..Default::default()
            },
        );

        environments.insert(
            "indoor".to_string(),
            AudioEnvironment {
                name: "Indoor".to_string(),
                reverb_time: 1.5,
                reverb_decay: 0.7,
                reverb_density: 0.8,
                air_absorption: 0.05,
                ..Default::default()
            },
        );

        environments.insert(
            "cave".to_string(),
            AudioEnvironment {
                name: "Cave".to_string(),
                reverb_time: 3.0,
                reverb_decay: 0.9,
                reverb_density: 1.0,
                air_absorption: 0.02,
                echo_delay: 0.5,
                echo_feedback: 0.3,
                ..Default::default()
            },
        );

        Ok(Self {
            output: Mutex::new(None),
            state: RwLock::new(AudioState::new()),
            instance_counter: AtomicU64::new(1),
            listener: AudioListener::default(),
            environment: Arc::default(),
            environments,
            config,
        })
    }

    /// Load audio asset from data
    pub fn load_audio_asset(
        &self,
        data: &[u8],
        path: &Path,
        settings: AudioLoadSettings,
    ) -> Result<AssetHandle, AudioError> {
        self.decode_and_cache_audio(data, path, settings)
    }

    pub(super) fn decode_and_cache_audio(
        &self,
        data: &[u8],
        path: &Path,
        settings: AudioLoadSettings,
    ) -> Result<AssetHandle, AudioError> {
        let start_time = Instant::now();
        let handle = AssetHandle::new();

        // Check cache
        if let Some(cached_handle) = {
            let mut state = self.state.write();
            if let Some(cached_handle) = state.store.index.get(path).copied() {
                state.stats.cache_hits += 1;
                Some(cached_handle)
            } else {
                None
            }
        } {
            return Ok(cached_handle);
        }

        log::info!("Loading audio asset: {}", path.display());

        // Detect audio format
        let format =
            AudioFormat::from_extension(path.extension().and_then(|e| e.to_str()).unwrap_or(""));

        let streaming = settings.enable_streaming && data.len() > 1024 * 1024;
        if streaming && matches!(format, AudioFormat::Custom(_)) {
            return Err(AudioError::UnsupportedFormat {
                path: path.display().to_string(),
                format: format!("{format:?}"),
            });
        }
        let sound_data = Self::decode(data, path)?;
        let duration = sound_data.total_duration().unwrap_or_default();
        let sample_rate = sound_data.sample_rate().get();
        let channels = sound_data.channels().get();
        // The decoder reports the actual audio layout. The compatibility metadata
        // still describes bit depth in terms of the original PCM asset where known.
        let bit_depth = if format == AudioFormat::Wav
            && data.len() >= 36
            && data.get(12..16) == Some(b"fmt ")
        {
            u16::from_le_bytes([data[34], data[35]])
        } else {
            16
        };

        // Create audio asset
        let audio_asset = AudioAsset {
            handle,
            path: path.to_path_buf(),
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string(),
            format,
            asset_type: settings.asset_type,
            duration,
            sample_rate,
            channels,
            bit_depth,
            file_size: data.len() as u64,
            is_looping: settings.looping,
            is_streaming: streaming,
            quality: settings.quality,
            tags: Vec::new(),
            spatial_settings: settings.spatial_settings,
            volume: settings.volume,
            pitch: settings.pitch,
            priority: AudioAssetPriority::Normal,
            load_time: start_time.elapsed(),
            last_played: None,
            play_count: 0,
        };

        let asset_arc = Arc::new(audio_asset);

        // Publish metadata, path index, decoded data, and stats as one step.
        {
            let mut state = self.state.write();
            if let Some(&winner) = state.store.index.get(path) {
                return Ok(winner);
            }
            state.store.assets.insert(handle, asset_arc);
            state.store.index.insert(path.to_path_buf(), handle);
            state.store.sound_data.insert(handle, sound_data);
            let stats = &mut state.stats;
            stats.cache_misses += 1;
            stats.total_assets += 1;
            stats.memory_used_mb += (data.len() as f32) / (1024.0 * 1024.0);

            let total_time = stats.average_load_time_ms * (stats.total_assets - 1) as f32;
            stats.average_load_time_ms =
                (total_time + start_time.elapsed().as_millis() as f32) / stats.total_assets as f32;
        }

        log::info!(
            "Audio asset loaded: {} ({:.2} MB, {:.0} ms)",
            path.display(),
            data.len() as f32 / (1024.0 * 1024.0),
            start_time.elapsed().as_millis()
        );

        Ok(handle)
    }

    pub(super) fn forget_decoded_audio(&self, path: &Path) {
        let mut state = self.state.write();
        if let Some(handle) = state.store.index.remove(path) {
            state.store.sound_data.remove(&handle);
            if let Some(asset) = state.store.assets.remove(&handle) {
                state.stats.memory_used_mb = (state.stats.memory_used_mb
                    - asset.file_size as f32 / (1024.0 * 1024.0))
                    .max(0.0);
            }
        }
    }

    fn decode(data: &[u8], path: &Path) -> Result<SamplesBuffer, AudioError> {
        let source = Decoder::try_from(Cursor::new(data.to_vec())).map_err(|err| {
            AudioError::DecodingFailed {
                path: path.display().to_string(),
                error: err.to_string(),
            }
        })?;
        let channels = source.channels();
        let rate = source.sample_rate();
        // Rodio also accepts streams that change rate; cache uniform PCM.
        let samples: Vec<_> =
            rodio::source::UniformSourceIterator::new(source, channels, rate).collect();
        if samples.is_empty() || samples.len() as u64 > u64::MAX / 1_000_000_000 {
            return Err(AudioError::DecodingFailed {
                path: path.display().to_string(),
                error: "Decoded audio has an invalid length".into(),
            });
        }
        Ok(SamplesBuffer::new(channels, rate, samples))
    }

    /// Play audio asset
    pub fn play_sound(
        &self,
        asset_handle: AssetHandle,
        volume: Option<f32>,
        pitch: Option<f32>,
        position: Option<Vec3>,
    ) -> Result<u64, AudioError> {
        self.play_decoded_sound(asset_handle, volume, pitch, position)
    }

    pub(super) fn play_decoded_sound(
        &self,
        asset_handle: AssetHandle,
        volume: Option<f32>,
        pitch: Option<f32>,
        position: Option<Vec3>,
    ) -> Result<u64, AudioError> {
        // Look the asset and its decoded data up in one pass.
        let (asset, sound_data, instance_id) = {
            let state = self.state.read();
            let asset = state
                .store
                .assets
                .get(&asset_handle)
                .cloned()
                .ok_or_else(|| AudioError::EngineError("Asset not found".to_string()))?;

            // Generate instance ID
            let instance_id = self.instance_counter.fetch_add(1, Ordering::Relaxed) + 1;

            let sound_data = state
                .store
                .sound_data
                .get(&asset_handle)
                .cloned()
                .ok_or_else(|| AudioError::EngineError("Sound data not found".to_string()))?;
            (asset, sound_data, instance_id)
        };

        let spatial = position.map(|position| {
            let settings = asset.spatial_settings.as_ref().cloned().unwrap_or_default();
            let min_distance = settings.min_distance.max(1.0);
            let spatial = SpatialVoice {
                position,
                min_distance,
                max_distance: settings
                    .max_distance
                    .max(min_distance + f32::EPSILON * min_distance),
                gains: Arc::default(),
            };
            spatial.update(&self.listener);
            spatial
        });
        let volume = volume.unwrap_or(asset.volume);
        let pitch = pitch.unwrap_or(asset.pitch);
        if !volume.is_finite()
            || !pitch.is_finite()
            || pitch <= 0.0
            || position.is_some_and(|position| !position.is_finite())
        {
            return Err(AudioError::EngineError(
                "Invalid asset playback parameters".into(),
            ));
        }
        let gain = self.gain(volume, asset.asset_type, spatial.is_some());
        let voice = {
            let mut slot = self.output.lock();
            if slot.is_none() {
                *slot = Some(AudioOutput::open(Arc::clone(&self.environment))?);
            }
            let output = slot.as_ref().expect("asset audio output initialized");
            let mixer = if spatial.is_none() && effects::has_environment(asset.asset_type) {
                &output.effects
            } else {
                output.device.mixer()
            };
            Self::queue_voice(
                mixer,
                sound_data,
                gain,
                pitch,
                asset.is_looping,
                spatial.as_ref(),
            )
        };
        let instance = AudioInstance {
            id: instance_id,
            asset_handle,
            state: PlaybackState::Playing,
            volume,
            pitch,
            position,
            start_time: Instant::now(),
            fade_target: None,
            fade_duration: None,
            voice,
            category: asset.asset_type,
            spatial,
        };

        {
            let mut state = self.state.write();
            state.active_instances.insert(instance_id, instance);
            let active_count = state.active_instances.len() as u32;
            state.stats.active_instances = active_count;
            state.stats.total_played += 1;
            state.stats.peak_concurrent_sounds =
                state.stats.peak_concurrent_sounds.max(active_count);
        }

        log::debug!("Playing sound: {} (instance {})", asset.name, instance_id);
        Ok(instance_id)
    }

    fn queue_voice(
        mixer: &Mixer,
        source: SamplesBuffer,
        gain: f32,
        pitch: f32,
        looping: bool,
        spatial: Option<&SpatialVoice>,
    ) -> Player {
        let (voice, queue) = Player::new();
        voice.set_volume(gain);
        // Set rate in the source before publishing its format to the mixer.
        let source = source.speed(pitch);
        if looping {
            Self::append_voice(&voice, source.repeat_infinite(), spatial);
        } else {
            Self::append_voice(&voice, source, spatial);
        }
        mixer.add(queue);
        voice
    }

    fn append_voice(
        voice: &Player,
        source: impl Source + Send + 'static,
        spatial: Option<&SpatialVoice>,
    ) {
        if let Some(spatial) = spatial {
            let gains = Arc::clone(&spatial.gains);
            let initial = *gains.lock();
            voice.append(
                ChannelVolume::new(source, initial.to_vec()).periodic_access(
                    Duration::from_millis(10),
                    move |source| {
                        let [left, right] = *gains.lock();
                        source.set_volume(0, left);
                        source.set_volume(1, right);
                    },
                ),
            );
        } else {
            voice.append(source);
        }
    }

    fn gain(&self, volume: f32, category: AudioAssetType, spatial: bool) -> f32 {
        let category_gain = if spatial {
            1.0
        } else {
            match category {
                AudioAssetType::Music => self.config.music_volume,
                AudioAssetType::Voice => self.config.voice_volume,
                AudioAssetType::UI => self.config.ui_volume,
                _ => self.config.sfx_volume,
            }
        };
        volume.max(0.0) * self.config.master_volume * category_gain
    }

    /// Stop playing sound instance
    pub fn stop_sound(&self, instance_id: u64) -> Result<(), AudioError> {
        let removed = {
            let mut state = self.state.write();
            let instance = state.active_instances.remove(&instance_id);
            if instance.is_some() {
                state.stats.active_instances = state.stats.active_instances.saturating_sub(1);
            }
            instance
        };
        if let Some(instance) = removed {
            instance.voice.stop();

            log::debug!("Stopped sound instance: {}", instance_id);
            Ok(())
        } else {
            Err(AudioError::EngineError(
                "Sound instance not found".to_string(),
            ))
        }
    }

    /// Pause a playing sound instance.
    pub fn pause_sound(&self, instance_id: u64) -> Result<(), AudioError> {
        if let Some(instance) = self
            .state
            .write()
            .active_instances
            .get_mut(&instance_id)
        {
            instance.state = PlaybackState::Paused;
            instance.voice.pause();
            log::debug!("Paused sound instance: {}", instance_id);
            Ok(())
        } else {
            Err(AudioError::EngineError(
                "Sound instance not found".to_string(),
            ))
        }
    }

    /// Resume a paused sound instance.
    pub fn resume_sound(&self, instance_id: u64) -> Result<(), AudioError> {
        if let Some(instance) = self
            .state
            .write()
            .active_instances
            .get_mut(&instance_id)
        {
            instance.state = PlaybackState::Playing;
            instance.voice.play();
            log::debug!("Resumed sound instance: {}", instance_id);
            Ok(())
        } else {
            Err(AudioError::EngineError(
                "Sound instance not found".to_string(),
            ))
        }
    }

    pub fn is_sound_playing(&self, instance_id: u64) -> bool {
        self.state
            .read()
            .active_instances
            .get(&instance_id)
            .is_some_and(|instance| !instance.voice.empty())
    }

    /// Update the gain of a playing sound instance.
    pub fn set_sound_volume(&self, instance_id: u64, volume: f32) -> Result<(), AudioError> {
        let mut state = self.state.write();
        let instance = state
            .active_instances
            .get_mut(&instance_id)
            .ok_or_else(|| AudioError::EngineError("Sound instance not found".to_string()))?;

        let volume = volume.clamp(0.0, 1.0);
        instance.volume = volume;

        instance
            .voice
            .set_volume(self.gain(volume, instance.category, instance.spatial.is_some()));

        Ok(())
    }

    /// Update 3D listener position
    pub fn update_listener(&mut self, position: Vec3, forward: Vec3, up: Vec3) {
        self.listener.position = position;
        self.listener.forward = forward;
        self.listener.up = up;

        let state = self.state.read();
        for instance in state.active_instances.values() {
            if let Some(spatial) = &instance.spatial {
                spatial.update(&self.listener);
            }
        }
    }

    /// Update 3D sound position
    pub fn update_sound_position(
        &self,
        instance_id: u64,
        position: Vec3,
    ) -> Result<(), AudioError> {
        if let Some(instance) = self
            .state
            .write()
            .active_instances
            .get_mut(&instance_id)
        {
            instance.position = Some(position);

            if let Some(spatial) = instance.spatial.as_mut() {
                spatial.position = position;
                spatial.update(&self.listener);
            }
            Ok(())
        } else {
            Err(AudioError::EngineError(
                "Sound instance not found".to_string(),
            ))
        }
    }

    /// Set environmental audio effects
    pub fn set_environment(&mut self, environment_name: &str) -> Result<(), AudioError> {
        let Some(environment) = self.environments.get(environment_name).cloned() else {
            return Err(AudioError::EffectFailed {
                effect: environment_name.to_string(),
                error: "Environment not found".to_string(),
            });
        };

        *self.environment.lock() = Some(environment);
        log::info!("Set audio environment: {}", environment_name);
        Ok(())
    }

    /// Update audio system (call every frame)
    pub fn update(&self) -> Result<(), AudioError> {
        let mut state = self.state.write();
        state
            .active_instances
            .retain(|_, instance| !instance.voice.empty());
        state.stats.active_instances = state.active_instances.len() as u32;

        Ok(())
    }

    /// Get audio statistics
    pub fn get_stats(&self) -> AudioStats {
        self.state.read().stats.clone()
    }

    fn apply_voice_gains(&self) {
        let state = self.state.read();
        for instance in state.active_instances.values() {
            instance.voice.set_volume(self.gain(
                instance.volume,
                instance.category,
                instance.spatial.is_some(),
            ));
        }
    }

    /// Set master volume
    pub fn set_master_volume(&mut self, volume: f32) {
        self.config.master_volume = volume.clamp(0.0, 1.0);
        self.apply_voice_gains();
    }

    /// Set category volumes
    pub fn set_category_volume(&mut self, category: AudioAssetType, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        match category {
            AudioAssetType::Music => self.config.music_volume = volume,
            AudioAssetType::SoundEffect => self.config.sfx_volume = volume,
            AudioAssetType::Voice => self.config.voice_volume = volume,
            AudioAssetType::UI => self.config.ui_volume = volume,
            _ => {}
        }

        self.apply_voice_gains();
    }

    /// Cleanup audio resources
    pub fn cleanup(&self) {
        // Stop all active instances
        let instance_ids: Vec<u64> = self
            .state
            .read()
            .active_instances
            .keys()
            .cloned()
            .collect();
        for id in instance_ids {
            let _ = self.stop_sound(id);
        }

        // Clear all caches including sound data
        {
            let mut state = self.state.write();
            state.store.assets.clear();
            state.store.index.clear();
            state.store.sound_data.clear();
        }

        log::info!("Audio system cleanup complete");
    }
}

impl From<AudioError> for AssetError {
    fn from(err: AudioError) -> Self {
        match err {
            AudioError::Io(io_err) => AssetError::Io(io_err),
            _ => AssetError::LoadingFailed {
                path: "audio_asset".to_string(),
                error: err.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_decode_and_mixer_preserve_ima_audio_and_loop_points() {
        let loader = AudioLoader::new().unwrap();
        let path = Path::new("ima_mono.wav");
        let contents = include_bytes!("../../../Common/src/common/audio/fixtures/ima_mono.wav");
        let settings = AudioLoadSettings::default();
        let id = loader
            .decode_and_cache_audio(contents, path, settings.clone())
            .unwrap();
        assert_eq!(
            loader
                .decode_and_cache_audio(contents, path, settings)
                .unwrap(),
            id
        );
        assert!(loader.output.lock().is_none());

        let state = loader.state.read();
        let pcm = state.store.sound_data[&id].clone();
        let decoded = pcm.clone().collect::<Vec<_>>();
        assert!(decoded.iter().any(|sample| sample.abs() > 0.01));
        let (mixer, mut callback) = rodio::mixer::mixer(pcm.channels(), pcm.sample_rate());
        let voice = AudioLoader::queue_voice(&mixer, pcm, 0.5, 1.0, true, None);
        let played = callback
            .by_ref()
            .take(decoded.len() * 2)
            .collect::<Vec<_>>();
        assert_eq!(
            played,
            decoded
                .iter()
                .cycle()
                .take(decoded.len() * 2)
                .map(|sample| sample * 0.5)
                .collect::<Vec<_>>()
        );
        voice.stop();
    }

    #[test]
    fn spatial_gain_tracks_listener_orientation_and_distance() {
        let voice = SpatialVoice {
            position: Vec3::X * 25.0,
            min_distance: 25.0,
            max_distance: 100.0,
            gains: Arc::default(),
        };
        let mut listener = AudioListener::default();
        voice.update(&listener);
        assert_eq!(*voice.gains.lock(), [0.25, 1.0]);
        listener.forward = Vec3::Z;
        voice.update(&listener);
        assert_eq!(*voice.gains.lock(), [1.0, 0.25]);
        listener.position = -Vec3::X * 75.0;
        voice.update(&listener);
        assert_eq!(*voice.gains.lock(), [0.0, 0.0]);
    }

    #[test]
    fn test_audio_format_detection() {
        assert_eq!(AudioFormat::from_extension("wav"), AudioFormat::Wav);
        assert_eq!(AudioFormat::from_extension("mp3"), AudioFormat::Mp3);
        assert_eq!(AudioFormat::from_extension("ogg"), AudioFormat::Ogg);
    }

    #[test]
    fn test_audio_quality_settings() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(AudioQuality::Low.sample_rate(), 22050);
        assert_eq!(AudioQuality::Medium.sample_rate(), 44100);
        assert_eq!(AudioQuality::High.sample_rate(), 48000);
        assert_eq!(AudioQuality::Ultra.sample_rate(), 96000);
    }

    #[test]
    fn test_audio_3d_settings() {
        crate::test_support::ensure_ambient_host();
        let settings = Audio3DSettings::default();
        assert_eq!(settings.max_distance, 100.0);
        assert_eq!(settings.rolloff_factor, 1.0);
        assert_eq!(settings.doppler_factor, 1.0);
    }
}
