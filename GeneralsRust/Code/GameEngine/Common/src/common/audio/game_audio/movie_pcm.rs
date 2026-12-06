//! Decoded movie audio on the receiving application's existing output.

use rodio::mixer::Mixer;
use rodio::{MixerDeviceSink, Player};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;

/// One ordered PCM queue. Dropping it cancels only this clip.
pub struct MoviePcmVoice {
    mixer: Mixer,
    sink: Option<Player>,
    sample_rate: u32,
    channels: u16,
    gain: f32,
}

impl MoviePcmVoice {
    pub(super) fn new(mixer: Mixer, sample_rate: u32, channels: u8, gain: f32) -> Self {
        Self {
            mixer,
            sink: None,
            sample_rate,
            channels: u16::from(channels),
            gain,
        }
    }

    /// Submit complete interleaved sample frames in decode order.
    pub fn enqueue(&mut self, mut samples: Vec<f32>) {
        samples.truncate(samples.len() / usize::from(self.channels) * usize::from(self.channels));
        if samples.is_empty() {
            return;
        }
        let sink = self.sink.get_or_insert_with(|| {
            let sink = Player::connect_new(&self.mixer);
            sink.set_volume(self.gain);
            sink
        });
        sink.append(rodio::buffer::SamplesBuffer::new(
            NonZeroU16::new(self.channels.max(1)).expect("channels"),
            NonZeroU32::new(self.sample_rate.max(1)).expect("sample_rate"),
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
    pub(super) mixer: Mixer,
    _device: Option<Arc<MixerDeviceSink>>,
}

impl MoviePcmOutput {
    pub(super) fn from_device(device: Arc<MixerDeviceSink>) -> Self {
        Self {
            mixer: device.mixer().clone(),
            _device: Some(device),
        }
    }

    pub(super) fn from_mixer(mixer: Mixer) -> Self {
        Self {
            mixer,
            _device: None,
        }
    }
}
