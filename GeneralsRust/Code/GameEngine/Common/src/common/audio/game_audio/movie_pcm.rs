//! Decoded movie audio on the receiving application's existing output.

#[cfg(target_arch = "wasm32")]
use generals_browser_audio::rodio;
use rodio::mixer::Mixer;
use rodio::{MixerDeviceSink, Player};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;

/// One ordered PCM queue. Dropping it cancels only this clip.
pub struct MoviePcmVoice {
    mixer: Mixer,
    sink: Option<Player>,
    sample_rate: NonZeroU32,
    channels: NonZeroU16,
    gain: f32,
}

impl MoviePcmVoice {
    /// Submit complete interleaved sample frames in decode order.
    pub fn enqueue(&mut self, mut samples: Vec<f32>) {
        let channels = usize::from(self.channels.get());
        samples.truncate(samples.len() / channels * channels);
        if samples.is_empty() {
            return;
        }
        let sink = self.sink.get_or_insert_with(|| {
            let sink = Player::connect_new(&self.mixer);
            sink.set_volume(self.gain);
            sink
        });
        sink.append(rodio::buffer::SamplesBuffer::new(
            self.channels,
            self.sample_rate,
            samples,
        ));
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain = gain;
        if let Some(sink) = self.sink.as_ref() {
            sink.set_volume(gain);
        }
    }

    pub fn has_pending_samples(&self) -> bool {
        self.sink.as_ref().is_some_and(|sink| !sink.empty())
    }

    pub fn discard(&mut self) {
        // A stopped Rodio queue must be drained by its callback before it can
        // accept another append. A seek opens a fresh voice on the same mixer.
        drop(self.sink.take());
    }
}

pub(super) struct MoviePcmOutput {
    mixer: Mixer,
    _device: Option<Arc<MixerDeviceSink>>,
}

impl MoviePcmOutput {
    pub(super) fn open(&self, sample_rate: u32, channels: u8, gain: f32) -> Option<MoviePcmVoice> {
        Some(MoviePcmVoice {
            mixer: self.mixer.clone(),
            sink: None,
            sample_rate: NonZeroU32::new(sample_rate)?,
            channels: NonZeroU16::new(u16::from(channels))?,
            gain,
        })
    }

    pub(super) fn from_device(device: Arc<MixerDeviceSink>) -> Self {
        Self {
            mixer: device.mixer().clone(),
            _device: Some(device),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn only_the_receiving_manager_can_open_and_feed_its_movie_output() {
    let _scope = crate::common::common_services::CommonServicesScope::new();
    let mut receiving = super::AudioManager::new();
    let silent = super::AudioManager::new();
    let (mixer, mut samples) = rodio::mixer::mixer(
        NonZeroU16::new(2).unwrap(),
        NonZeroU32::new(44_100).unwrap(),
    );
    receiving.movie_pcm_output = Some(MoviePcmOutput {
        mixer,
        _device: None,
    });
    assert!(silent.open_movie_pcm(44_100, 2, 1.0).is_none());
    assert!(receiving.open_movie_pcm(0, 2, 1.0).is_none());
    assert!(receiving.open_movie_pcm(44_100, 0, 1.0).is_none());

    let mut voice = receiving.open_movie_pcm(44_100, 2, 0.5).unwrap();
    voice.enqueue(vec![1.0]); // Incomplete stereo frame.
    assert!(!voice.has_pending_samples());
    voice.enqueue([0.5, -0.5].repeat(4096));
    // The player starts silently and polls its controls every 5 ms.
    // Check the stereo frames after the gain has settled.
    for _ in samples.by_ref().take(2048) {}
    assert_eq!(samples.next(), Some(0.25));
    assert_eq!(samples.next(), Some(-0.25));
    voice.discard();
    assert!(!voice.has_pending_samples());
}
