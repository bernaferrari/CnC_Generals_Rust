use generals_game_domain::math::PortableMath as _;
use super::*;
#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
use parking_lot::Mutex;
#[cfg(not(target_arch = "wasm32"))]
use crate::common::audio::audio_cache::AudioFileCache;
#[cfg(any(not(target_arch = "wasm32"), feature = "browser-audio"))]
use std::sync::atomic::{AtomicI32, Ordering};

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "../tests/rodio_voice_owner_tests.rs"]
mod rodio_voice_owner_tests;

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_rodio_default_sink_prewarm(
) -> std::thread::JoinHandle<Option<Arc<MixerDeviceSink>>> {
    std::thread::spawn(|| {
        let mut device = DeviceSinkBuilder::open_default_sink().ok()?;
        device.log_on_drop(false);
        Some(Arc::new(device))
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn install_prewarmed_rodio_sink(sink: Option<Arc<MixerDeviceSink>>) {
    let Some(sink) = sink else {
        return;
    };
    type Payload = Option<Arc<MixerDeviceSink>>;
    let services = crate::common::common_services::common_services();
    let mut slot = services.system.rodio_stream_slot.lock();
    let Some(boxed) = slot.as_mut() else {
        *slot = Some(Box::new(Some(sink) as Payload));
        return;
    };
    let payload = boxed
        .downcast_mut::<Payload>()
        .expect("rodio_stream_slot type");
    if payload.is_none() {
        *payload = Some(sink);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn get_rodio_stream_handle() -> Option<Arc<MixerDeviceSink>> {
    type Payload = Option<Arc<MixerDeviceSink>>;
    let services = crate::common::common_services::common_services();
    let mut slot = services.system.rodio_stream_slot.lock();
    let payload = slot
        .get_or_insert_with(|| Box::new(None as Payload))
        .downcast_mut::<Payload>()
        .expect("rodio_stream_slot type");
    if payload.is_none() {
        if let Ok(mut device) = DeviceSinkBuilder::open_default_sink() {
            device.log_on_drop(false);
            *payload = Some(Arc::new(device));
        }
    }
    payload.as_ref().cloned()
}
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn live_audio_file_cache() -> Arc<AudioFileCache> {
    crate::common::common_services::common_services()
        .system
        .live_audio_file_cache
        .clone()
        .downcast::<AudioFileCache>()
        .expect("live_audio_file_cache type")
}

/// C++ `AudioFileCache::openFile` stereo-positional reject (MilesAudioManager.cpp:3147-3152).
pub(super) fn wav_channel_count(data: &[u8]) -> Option<u16> {
    let fmt = crate::common::audio::audio_cache::wave_chunk(data, b"fmt ")?;
    Some(u16::from_le_bytes(fmt.get(2..4)?.try_into().ok()?))
}

/// One successful sample open. MilesAudioManager::releasePlayingAudio
/// closes it when playback ends. Failed setup and rejected samples release
/// it at the same boundary, even if the caller has changed game instances.
struct PlaybackFile {
    name: String,
    bytes: Arc<Vec<u8>>,
    #[cfg(not(target_arch = "wasm32"))]
    cache: Arc<AudioFileCache>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PlaybackFile {
    fn drop(&mut self) {
        self.cache.release_playback(&self.name, &self.bytes);
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_os = "unknown", feature = "browser-audio")))]
struct EventSource {
    samples: Box<dyn Source<Item = f32> + Send>,
    file: Option<PlaybackFile>,
}

pub(super) struct CachedAudioBytes(Arc<Vec<u8>>);

impl AsRef<[u8]> for CachedAudioBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.as_ref()
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
pub(super) enum RodioVoice {
    Flat(Player),
    Spatial(SpatialPlayer),
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl RodioVoice {
    fn append(&self, source: impl Source + Send + 'static) {
        match self {
            Self::Flat(sink) => sink.append(source),
            Self::Spatial(sink) => sink.append(source),
        }
    }

    fn append_event(&self, source: impl Source + Send + 'static, music: bool) -> Option<Arc<AtomicI32>> {
        if !music {
            self.append(source);
            return None;
        }

        // MilesAudioManager::hasMusicTrackCompleted reads the stream's remaining
        // loop count. Publish each completed pass from the mixer callback.
        const INFINITE_LOOP_COUNT: i32 = 1_000_000;
        let completed = Arc::new(AtomicI32::new(0));
        let observed = Arc::clone(&completed);
        let track = source.buffered();
        if track.clone().next().is_some() {
            let mut pass = 0;
            self.append(rodio::source::from_factory(move || {
                observed.store(pass, Ordering::Relaxed);
                if pass == INFINITE_LOOP_COUNT {
                    return None;
                }
                pass += 1;
                Some(track.clone())
            }));
        }
        Some(completed)
    }

    fn set_volume(&self, volume: f32) {
        match self {
            Self::Flat(sink) => sink.set_volume(volume),
            Self::Spatial(sink) => sink.set_volume(volume),
        }
    }

    fn stop(&self) {
        match self {
            Self::Flat(sink) => sink.stop(),
            Self::Spatial(sink) => sink.stop(),
        }
    }

    fn pause(&self) {
        match self {
            Self::Flat(sink) => sink.pause(),
            Self::Spatial(sink) => sink.pause(),
        }
    }

    fn play(&self) {
        match self {
            Self::Flat(sink) => sink.play(),
            Self::Spatial(sink) => sink.play(),
        }
    }

    fn empty(&self) -> bool {
        match self {
            Self::Flat(sink) => sink.empty(),
            Self::Spatial(sink) => sink.empty(),
        }
    }

    fn is_paused(&self) -> bool {
        match self {
            Self::Flat(sink) => sink.is_paused(),
            Self::Spatial(sink) => sink.is_paused(),
        }
    }

    fn set_stereo_pan(&self, pan: Real) {
        if let Self::Spatial(sink) = self {
            sink.set_emitter_position([pan, 0.0, -1.0]);
            sink.set_left_ear_position([-0.1, 0.0, 0.0]);
            sink.set_right_ear_position([0.1, 0.0, 0.0]);
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
#[derive(Clone, Copy)]
struct LowPassCoefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
#[derive(Clone, Copy, Default)]
struct LowPassChannelState {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

/// Frequency-selective positional occlusion.
///
/// C++ delegates this to `AIL_set_3D_sample_occlusion`; Miles/AIL does not publish
/// the exact filter topology it uses. This second-order Butterworth low-pass is the
/// correct-order approximation: the authored `LowPassCutoff` percentage selects the
/// cutoff as a fraction of the source Nyquist frequency, independently per channel.
/// The remaining gap is exact AIL filter topology/phase response, not the audible
/// frequency-selective behavior.
#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
struct MilesLowPassSource {
    input: Box<dyn Source<Item = f32> + Send>,
    coefficients: LowPassCoefficients,
    channels: Vec<LowPassChannelState>,
    channel_cursor: usize,
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl MilesLowPassSource {
    fn new(input: Box<dyn Source<Item = f32> + Send>, cutoff_fraction: f32) -> Self {
        let sample_rate = input.sample_rate().get() as f32;
        let nyquist = sample_rate * 0.5;
        let cutoff = (nyquist * cutoff_fraction.clamp(0.0, 1.0)).clamp(1.0, nyquist * 0.99);
        let omega = 2.0 * std::f32::consts::PI * cutoff / sample_rate;
        let sin_omega = omega.p_sin();
        let cos_omega = omega.p_cos();
        // Q = 1/sqrt(2) gives a maximally flat second-order Butterworth response.
        let alpha = sin_omega / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let coefficients = LowPassCoefficients {
            b0: ((1.0 - cos_omega) * 0.5) / a0,
            b1: (1.0 - cos_omega) / a0,
            b2: ((1.0 - cos_omega) * 0.5) / a0,
            a1: (-2.0 * cos_omega) / a0,
            a2: (1.0 - alpha) / a0,
        };
        let channels = vec![LowPassChannelState::default(); input.channels().get() as usize];
        Self {
            input,
            coefficients,
            channels,
            channel_cursor: 0,
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl Iterator for MilesLowPassSource {
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let input = self.input.next()?;
        if self.channel_cursor >= self.channels.len() {
            self.channel_cursor = 0;
        }
        let state = &mut self.channels[self.channel_cursor];
        let coefficients = self.coefficients;
        let output = coefficients.b0 * input + coefficients.b1 * state.x1 + coefficients.b2 * state.x2
            - coefficients.a1 * state.y1
            - coefficients.a2 * state.y2;
        state.x2 = state.x1;
        state.x1 = input;
        state.y2 = state.y1;
        state.y1 = output;
        self.channel_cursor = (self.channel_cursor + 1) % self.channels.len();
        Some(output)
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl Source for MilesLowPassSource {
    fn current_span_len(&self) -> Option<usize> {
        self.input.current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.input.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.input.sample_rate()
    }

    fn total_duration(&self) -> Option<std::time::Duration> {
        self.input.total_duration()
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
pub(super) struct RodioPlaybackHook {
    // THREAD: kept as Mutex - the hook is published as `Arc<dyn SoundPlaybackHook>`
    // (Send + Sync) and is reachable from the rodio callback thread.
    sinks: Mutex<HashMap<AudioHandle, RodioSinkState>>,
    #[cfg(not(target_arch = "wasm32"))]
    cache: Arc<AudioFileCache>,
    listener_position: Mutex<Coord3D>,
    listener_orientation: Mutex<Coord3D>,
    #[cfg(all(test, not(target_arch = "wasm32")))]
    offline_mixer: Option<rodio::mixer::Mixer>,
    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    browser: browser::BrowserPlayback,
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
pub(super) struct RodioSinkState {
    // Each voice is owned by its registry; rodio shares its internal player controls.
    sink: RodioVoice,
    file: Option<PlaybackFile>,
    base_volume: Real,
    position: Option<Coord3D>,
    min_distance: Real,
    max_distance: Real,
    completed_music_loops: Option<Arc<AtomicI32>>,
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl RodioSinkState {
    fn new(
        sink: RodioVoice,
        base_volume: Real,
        position: Option<Coord3D>,
        ranges: (Real, Real),
        completed_music_loops: Option<Arc<AtomicI32>>,
    ) -> Self {
        let (min_distance, max_distance) = ranges;
        Self {
            sink,
            file: None,
            base_volume,
            position,
            min_distance,
            max_distance,
            completed_music_loops,
        }
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl RodioPlaybackHook {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(cache: Arc<AudioFileCache>) -> Self {
        Self {
            cache,
            sinks: Mutex::new(HashMap::new()),
            listener_position: Mutex::new(Coord3D::ZERO),
            listener_orientation: Mutex::new(Coord3D {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            }),
            #[cfg(test)]
            offline_mixer: None,
        }
    }

    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    pub(super) fn with_browser(browser: browser::BrowserPlayback) -> Self {
        Self {
            sinks: Mutex::new(HashMap::new()),
            listener_position: Mutex::new(Coord3D::ZERO),
            listener_orientation: Mutex::new(Coord3D {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            }),
            browser,
        }
    }

    fn portion_filename(event: &AudioEventRts) -> &str {
        match event.get_next_play_portion() {
            PortionToPlay::Attack if !event.get_attack_filename().is_empty() => {
                event.get_attack_filename()
            }
            PortionToPlay::Decay if !event.get_decay_filename().is_empty() => {
                event.get_decay_filename()
            }
            _ => event.get_filename(),
        }
    }

    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    fn resolve_audio_data(&self, event: &AudioEventRts) -> Option<PlaybackFile> {
        for name in [Self::portion_filename(event), event.get_filename()] {
            if let Some((name, data)) = Self::read_browser_audio(&self.browser.content, name) {
                if event.is_positional_audio()
                    && wav_channel_count(&data).is_some_and(|channels| channels > 1)
                {
                    return None;
                }
                return Some(PlaybackFile { name, bytes: data });
            }
        }
        None
    }

    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    pub(super) fn read_browser_audio(
        content: &BrowserAudioContent,
        name: &str,
    ) -> Option<(String, Arc<Vec<u8>>)> {
        AudioManager::build_path_candidates(name)
            .into_iter()
            .find_map(|candidate| content.file(&candidate).map(|bytes| (candidate, bytes)))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_audio_data(&self, event: &AudioEventRts) -> Option<PlaybackFile> {
        let portion = Self::portion_filename(event);
        let fallback = event.get_filename();
        for name in std::iter::once(portion).chain((fallback != portion).then_some(fallback)) {
            let candidates = self.cache.playback_paths(name, AudioManager::build_path_candidates);
            for candidate in candidates.iter() {
                let Some(bytes) = self.cache.get_or_insert_named(candidate, || {
                    AudioManager::read_audio_candidate(candidate)
                }) else {
                    continue;
                };
                let file = PlaybackFile {
                    name: candidate.clone(),
                    bytes,
                    cache: Arc::clone(&self.cache),
                };
                if event.is_positional_audio()
                    && wav_channel_count(&file.bytes).is_some_and(|channels| channels > 1)
                {
                    return None;
                }
                return Some(file);
            }
        }
        None
    }

    fn calculate_3d_volume_falloff(
        &self,
        position: &Coord3D,
        min_distance: Real,
        max_distance: Real,
    ) -> Real {
        let listener = *self.listener_position.lock();
        let dx = position.x - listener.x;
        let dy = position.y - listener.y;
        let dz = position.z - listener.z;
        let distance = (dx * dx + dy * dy + dz * dz).sqrt();
        miles_positional_gain(distance, min_distance, max_distance)
    }

    fn effective_volume(&self, state: &RodioSinkState) -> Real {
        let base = state.base_volume;
        if let Some(pos) = state.position.as_ref() {
            base * self.calculate_3d_volume_falloff(pos, state.min_distance, state.max_distance)
        } else {
            base
        }
    }

    fn refresh_sink_volume(&self, state: &RodioSinkState) {
        state.sink.set_volume(self.effective_volume(state));
    }

    fn listener_pose(&self) -> (Coord3D, Coord3D) {
        let position = *self.listener_position.lock();
        let orientation = *self.listener_orientation.lock();
        (position, orientation)
    }

    fn refresh_positional_pan(&self, state: &RodioSinkState) {
        let Some(source) = state.position else {
            return;
        };
        let (listener, orientation) = self.listener_pose();
        let pan = stereo_pan(&listener, orientation.x, orientation.y, &source);
        state.sink.set_stereo_pan(pan);
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl RodioPlaybackHook {
    #[cfg(feature = "audio")]
    pub(super) fn decode_source(
        file_path: &str,
        audio_data: Arc<Vec<u8>>,
    ) -> Result<Box<dyn Source<Item = f32> + Send>, String> {
        if super::super::retail_adpcm::is_ima_wave(&audio_data) {
            let decoded = super::super::retail_adpcm::decode(audio_data)
                .map_err(|error| format!("Failed to decode audio file '{file_path}': {error}"))?;
            return Ok(Box::new(rodio::buffer::SamplesBuffer::new(
                std::num::NonZero::new(decoded.channels).expect("decoder validated channels"),
                std::num::NonZero::new(decoded.sample_rate).expect("decoder validated sample rate"),
                decoded.samples,
            )));
        }
        Decoder::new(Cursor::new(CachedAudioBytes(audio_data)))
            .map(|source| Box::new(source) as Box<dyn Source<Item = f32> + Send>)
            .map_err(|error| format!("Failed to decode audio file '{file_path}': {error}"))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn slider_observation(event: &AudioEventRts) -> MilesVolumeSliders {
        event.playback_slider_observation().unwrap_or_else(|| {
            get_global_audio_manager()
                .and_then(|manager| manager.try_lock().ok().map(|m| m.miles_volume_sliders()))
                .unwrap_or_default()
        })
    }

    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
    fn slider_observation(event: &AudioEventRts) -> MilesVolumeSliders {
        event.playback_slider_observation().unwrap_or_default()
    }

    fn event_source(&self, event: &AudioEventRts) -> Result<Option<EventSource>, String> {
        #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
        if std::env::var_os("GENERALS_LITE_TONES").as_deref() == Some(std::ffi::OsStr::new("1")) {
            let name = event.get_event_name();
            if event.get_audio_event_info().is_some_and(|info| info.sound_type == AudioType::SoundEffect)
                && let Some(samples) = lite_cue(name)
            {
                log::trace!(target: "sprite_lite_audio", "Synthesized {name}");
                let sample_rate = rodio::SampleRate::new(22050)
                    .ok_or_else(|| "Invalid sample rate 22050".to_string())?;
                return Ok(Some(EventSource {
                    samples: Box::new(rodio::buffer::SamplesBuffer::new(
                        rodio::ChannelCount::MIN,
                        sample_rate,
                        samples,
                    )),
                    file: None,
                }));
            }
            // Omitted speech, ambient loops and music must not open the retail archives.
            return Ok(None);
        }
        let file = self.resolve_audio_data(event).ok_or_else(|| {
            format!(
                "Could not resolve audio data for event '{}' (filename '{}')",
                event.get_event_name(),
                event.get_filename()
            )
        })?;
        #[cfg(feature = "audio")]
        let samples = Self::decode_source(&file.name, Arc::clone(&file.bytes))?;
        #[cfg(not(feature = "audio"))]
        let samples = Decoder::new(Cursor::new(CachedAudioBytes(Arc::clone(&file.bytes))))
            .map(|decoder| Box::new(decoder) as Box<dyn Source<Item = f32> + Send>)
            .map_err(|error| format!("Failed to decode audio file '{}': {error}", file.name))?;
        Ok(Some(EventSource { samples, file: Some(file) }))
    }

    fn play_with_observation(
        &self,
        event: &AudioEventRts,
        on_screen: Option<bool>,
    ) -> Result<(), String> {
        let handle = event.get_playing_handle();
        if handle == 0 {
            return Err("No handle assigned".to_string());
        }
        let Some(EventSource { samples: mut source, file }) = self.event_source(event)? else {
            return Ok(());
        };
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let stream_handle = if self.offline_mixer.is_some() {
            None
        } else {
            Some(get_rodio_stream_handle()
                .ok_or_else(|| "Audio output stream not available".to_string())?)
        };
        #[cfg(all(not(test), not(target_arch = "wasm32")))]
        let stream_handle = Some(get_rodio_stream_handle()
            .ok_or_else(|| "Audio output stream not available".to_string())?);
        let (listener, orientation) = self.listener_pose();
        // C++ Miles getEffectiveVolume reads sliders already held by
        // AudioManager::update. Never re-lock THE_AUDIO from this hook.
        let sliders = Self::slider_observation(event);
        // Initial play volume: C++ playAudioEvent omits volumeShift for
        // Music/Streaming streams (shift is re-added on later slider changes
        // via adjustPlayingVolume — see set_event_volume below).
        let volume = miles_initial_slider_volume(event, &sliders);
        let mut occlusion_low_pass = None;
        let position = event
            .is_positional_audio()
            .then(|| miles_event_world_position(event));
        if event.is_positional_audio() {
            if let Some(info) = event.get_audio_event_info() {
                if info.low_pass_freq > 0.0 {
                    #[cfg(not(target_arch = "wasm32"))]
                    let on_screen = on_screen.unwrap_or_else(|| {
                        legacy_audio_visibility(&miles_event_world_position(event))
                    });
                    #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
                    let on_screen = on_screen.unwrap_or(true);
                    if !on_screen {
                        // C++ AIL_set_3D_sample_occlusion(sample, 1.0 - m_lowPassFreq).
                        // `m_lowPassFreq` itself is the authored maximum-frequency
                        // percentage (AudioEventInfo.h:93). Occlusion is fixed for the
                        // sample lifetime and is frequency-selective, not scalar gain.
                        let cutoff = info.low_pass_freq.clamp(0.0, 1.0);
                        if cutoff < 1.0 {
                            occlusion_low_pass = Some(cutoff);
                        }
                    }
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let voice = if let Some(pos) = position.as_ref() {
            let pan = stereo_pan(&listener, orientation.x, orientation.y, pos);
            #[cfg(test)]
            let offline = self.offline_mixer.as_ref();
            #[cfg(not(test))]
            let offline: Option<&rodio::mixer::Mixer> = None;
            let spatial = if let Some(mixer) = offline {
                SpatialPlayer::connect_new(mixer, [pan, 0.0, -1.0], [-0.1, 0.0, 0.0], [0.1, 0.0, 0.0])
            } else {
                let Some(stream_handle) = stream_handle.as_ref() else {
                    log::warn!("Audio output stream not available for spatial playback");
                    return Err("Audio output stream not available".to_string());
                };
                SpatialPlayer::connect_new(
                    stream_handle.mixer(),
                    [pan, 0.0, -1.0],
                    [-0.1, 0.0, 0.0],
                    [0.1, 0.0, 0.0],
                )
            };
            RodioVoice::Spatial(spatial)
        } else {
            #[cfg(test)]
            let offline = self.offline_mixer.as_ref();
            #[cfg(not(test))]
            let offline: Option<&rodio::mixer::Mixer> = None;
            let sink = if let Some(mixer) = offline {
                Player::connect_new(mixer)
            } else {
                let Some(stream_handle) = stream_handle.as_ref() else {
                    log::warn!("Audio output stream not available for playback");
                    return Err("Audio output stream not available".to_string());
                };
                Player::connect_new(stream_handle.mixer())
            };
            RodioVoice::Flat(sink)
        };
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        let mixer = self.browser.output.device().mixer();
        #[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio"))]
        let voice = if let Some(pos) = position.as_ref() {
            let pan = stereo_pan(&listener, orientation.x, orientation.y, pos);
            RodioVoice::Spatial(SpatialPlayer::connect_new(
                mixer,
                [pan, 0.0, -1.0],
                [-0.1, 0.0, 0.0],
                [0.1, 0.0, 0.0],
            ))
        } else {
            RodioVoice::Flat(Player::connect_new(mixer))
        };
        let pitch = event.get_effective_pitch();
        // C++ MilesAudioManager::playStream (MilesAudioManager.cpp:2762-2764)
        // AIL_set_stream_loop_count(stream, INFINITE_LOOP_COUNT) for AT_Music.
        let pitch = if (pitch - 1.0).abs() > 0.01 { pitch } else { 1.0 };
        // Preserve the bass in the original recording at distance. Combine
        // this with the map's offscreen occlusion in one filter, never two.
        if let Some(hz) = event.impact_cutoff_hz.filter(|hz| hz.is_finite() && *hz > 0.) {
            let normalized = 2. * hz / source.sample_rate().get() as f32;
            if normalized < 1. {
                occlusion_low_pass = Some(normalized.min(occlusion_low_pass.unwrap_or(1.)));
            }
        }
        if let Some(cutoff) = occlusion_low_pass {
            source = Box::new(MilesLowPassSource::new(source, cutoff));
        }
        let completed_music_loops = voice.append_event(source.speed(pitch), music_repeats_source_infinitely(event));
        let (min_distance, max_distance) = miles_positional_ranges(
            event.get_audio_event_info().as_deref(),
            sliders.global_min_range,
            sliders.global_max_range,
        );
        let mut state = RodioSinkState::new(
            voice,
            volume,
            position,
            (min_distance, max_distance),
            completed_music_loops,
        );
        state.file = file;
        self.refresh_sink_volume(&state);
        self.sinks.lock().insert(handle, state);
        Ok(())
    }
}

#[cfg(any(not(target_arch = "wasm32"), all(target_arch = "wasm32", target_os = "unknown", feature = "browser-audio")))]
impl SoundPlaybackHook for RodioPlaybackHook {
    fn play(&self, event: &AudioEventRts) -> Result<(), String> {
        self.play_with_observation(event, None)
    }
    fn play_with_visibility(&self, event: &AudioEventRts, on_screen: bool) -> Result<(), String> {
        self.play_with_observation(event, Some(on_screen))
    }
    fn stop(&self, handle: AudioHandle) {
        if let Some(state) = self.sinks.lock().remove(&handle) {
            state.sink.stop();
        }
    }

    fn pause(&self, handle: AudioHandle) {
        if let Some(state) = self.sinks.lock().get(&handle) {
            state.sink.pause();
        }
    }
    fn set_listener_position(&self, position: &Coord3D) {
        *self.listener_position.lock() = *position;
        let sinks = self.sinks.lock();
        for state in sinks.values() {
            if state.position.is_some() {
                self.refresh_sink_volume(state);
                self.refresh_positional_pan(state);
            }
        }
    }

    fn set_listener_orientation(&self, orientation: &Coord3D) {
        *self.listener_orientation.lock() = *orientation;
        let sinks = self.sinks.lock();
        for state in sinks.values() {
            if state.position.is_some() {
                self.refresh_positional_pan(state);
            }
        }
    }

    fn resume(&self, handle: AudioHandle) {
        if let Some(state) = self.sinks.lock().get(&handle) {
            state.sink.play();
        }
    }

    fn is_playing(&self, handle: AudioHandle) -> bool {
        let mut sinks = self.sinks.lock();
        let Some(state) = sinks.get(&handle) else {
            return false;
        };

        let is_playing = !state.sink.empty();

        if !is_playing {
            sinks.remove(&handle);
        }

        is_playing
    }

    fn set_event_volume(&self, event: &AudioEventRts) {
        let handle = event.get_playing_handle();
        let mut sinks = self.sinks.lock();
        let Some(state) = sinks.get_mut(&handle) else {
            return;
        };

        let sliders = Self::slider_observation(event);
        state.base_volume = miles_slider_volume(event, &sliders);
        if event.is_positional_audio() {
            state.position = Some(miles_event_world_position(event));
        }
        self.refresh_sink_volume(state);
        self.refresh_positional_pan(state);
    }

    fn set_sink_volume(&self, handle: AudioHandle, volume: Real) {
        let mut sinks = self.sinks.lock();
        let Some(state) = sinks.get_mut(&handle) else {
            return;
        };
        // Miles receives the raw event × slider product as sample volume. Occlusion
        // lives in the decoded source's low-pass filter rather than in volume gain.
        state.base_volume = volume;
        state.sink.set_volume(state.base_volume);
    }

    fn music_loop_count(&self, handle: AudioHandle) -> Int {
        let sinks = self.sinks.lock();
        let Some(state) = sinks.get(&handle) else {
            return 0;
        };
        state.completed_music_loops.as_ref().map_or(0, |count| count.load(Ordering::Relaxed))
    }

    fn is_sink_paused(&self, handle: AudioHandle) -> bool {
        let sinks = self.sinks.lock();
        sinks
            .get(&handle)
            .map(|state| state.sink.is_paused())
            .unwrap_or(false)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn register_rodio_playback_hook() -> bool {
    let hook = Arc::new(RodioPlaybackHook::new(live_audio_file_cache()));
    register_sound_playback_hook(hook)
}

/// Wasm has no rodio OutputStream. Playback requests still hit this hook.
#[cfg(target_arch = "wasm32")]
pub(super) struct WasmPlaybackHook;

#[cfg(target_arch = "wasm32")]
impl SoundPlaybackHook for WasmPlaybackHook {
    fn play(&self, _event: &AudioEventRts) -> Result<(), String> {
        Err("wasm audio output is not available".to_string())
    }
    fn stop(&self, _handle: AudioHandle) {}
    fn pause(&self, _handle: AudioHandle) {}
    fn resume(&self, _handle: AudioHandle) {}
    fn is_playing(&self, _handle: AudioHandle) -> bool {
        false
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn register_wasm_playback_hook() {
    let _ = register_sound_playback_hook(Arc::new(WasmPlaybackHook));
}

/// Short, dry mono cues. Spatialization, pitch and volume stay with the normal
/// per-event mixer. The noise seed never touches the game or cosmetic RNG.
#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
fn lite_cue(event: &str) -> Option<Vec<f32>> {
    let name = event.to_ascii_lowercase();
    if name.contains("loop") || name.contains("ambient") {
        return None;
    }
    let (seconds, start, end, noise_mix, gain): (f32, f32, f32, f32, f32) =
        if name.contains("disabled") || name.contains("invalid") {
            (0.14, 330., 180., 0.02, 0.18)
        } else if name.contains("explosion") || name.contains("crash") {
            (0.52, 135., 36., 0.82, 0.52)
        } else if name.contains("impact") || name.contains("fire") || name.contains("shot") {
            (0.115, 220., 60., 0.72, 0.3)
        } else if name.contains("complete") || name.contains("upgrade") {
            (0.24, 540., 920., 0., 0.17)
        } else if name.contains("select") || name.contains("click") || name.contains("button") {
            (0.064, 870., 610., 0.045, 0.17)
        } else if name.contains("move") || name.contains("attack") {
            (0.09, 480., 650., 0.02, 0.15)
        } else {
            return None;
        };
    let count = (seconds * 22050.) as usize;
    let mut seed = 0x9185_34abu32;
    let mut low = 0.;
    let mut phase = 0.;
    Some((0..count).map(|i| {
        let u = i as f32 / (count - 1) as f32;
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        low += 0.31 * ((seed as i32 as f32 / 2147483648.) - low);
        phase += std::f32::consts::TAU / 22050. * (end + (start - end) * (1. - u).powi(3));
        let envelope = (i as f32 / 42.).min(1.) * (1. - u).powi(3);
        gain * envelope * (phase.p_sin() * (1. - noise_mix) + low * noise_mix)
    }).collect())
}

#[cfg(all(test, feature = "audio", not(target_arch = "wasm32")))]
#[test]
fn lite_cues_are_bounded_finite_and_do_not_replace_loops() {
    for name in ["GUIClick", "ExplosionDirt", "MoveStart", "UpgradeComplete", "Impact", "Invalid"] {
        let samples = lite_cue(name).unwrap();
        assert_eq!(samples[0], 0.);
        assert_eq!(samples.last(), Some(&0.));
        assert!(samples.iter().all(|v| v.abs() < 0.55));
        assert!(samples.iter().any(|v| v.abs() > 0.02));
    }
    assert!(lite_cue("GenericTankMoveLoop").is_none());
    assert!(lite_cue("Music").is_none());
}
