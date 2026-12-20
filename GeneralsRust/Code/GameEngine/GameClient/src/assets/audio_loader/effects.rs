//! The environmental effects bus for non-spatial sound assets.
use super::{AudioAssetType, AudioEnvironment};
use game_engine::common::audio::{AudioEffect, SimpleReverb};
use parking_lot::Mutex;
use rodio::mixer::{self, Mixer, MixerSource};
use rodio::{ChannelCount, SampleRate, Source};
use std::sync::Arc;
use std::time::Duration;

const STEREO: ChannelCount = match ChannelCount::new(2) {
    Some(count) => count,
    None => panic!("stereo channel count is non-zero"),
};

pub(super) fn has_environment(category: AudioAssetType) -> bool {
    !matches!(
        category,
        AudioAssetType::Music | AudioAssetType::Voice | AudioAssetType::UI
    )
}

pub(super) fn connect(
    output: &Mixer,
    rate: SampleRate,
    settings: Arc<Mutex<Option<AudioEnvironment>>>,
) -> Mixer {
    let (input, source) = mixer::mixer(STEREO, rate);
    let bus = EffectsBus {
        source,
        settings,
        coefficients: None,
        reverb: SimpleReverb::new(0, rate.get() as f32),
        low: [0.0; 2],
        high: [0.0; 2],
        right: None,
    };
    output.add(bus.periodic_access(Duration::from_millis(10), EffectsBus::refresh));
    input
}

#[derive(Clone, Copy, PartialEq)]
struct Coefficients {
    low: Option<f32>,
    high: Option<f32>,
    wet: f32,
    feedback: f32,
    damping: f32,
}

struct EffectsBus {
    source: MixerSource,
    settings: Arc<Mutex<Option<AudioEnvironment>>>,
    coefficients: Option<Coefficients>,
    reverb: SimpleReverb,
    low: [f32; 2],
    high: [f32; 2],
    right: Option<f32>,
}

impl EffectsBus {
    fn refresh(&mut self) {
        let sample_rate = self.source.sample_rate().get() as f32;
        let pole = |freq: f32| {
            let freq = freq.clamp(20.0, sample_rate * 0.49);
            1.0 - (-std::f32::consts::TAU * freq / sample_rate).exp()
        };
        let coefficients = self
            .settings
            .lock()
            .as_ref()
            .map(|environment| Coefficients {
                low: (environment.low_pass_cutoff < 19_950.0)
                    .then(|| pole(environment.low_pass_cutoff)),
                high: (environment.high_pass_cutoff > 25.0)
                    .then(|| pole(environment.high_pass_cutoff)),
                wet: environment.reverb_density.clamp(0.0, 1.0),
                feedback: (environment.reverb_time / 5.0).clamp(0.0, 0.95),
                damping: environment.reverb_decay.clamp(0.0, 1.0),
            });
        if coefficients != self.coefficients {
            if let Some(coefficients) = coefficients {
                self.reverb.set_parameter("wet_level", coefficients.wet);
                self.reverb
                    .set_parameter("dry_level", 1.0 - coefficients.wet);
                self.reverb.set_parameter("feedback", coefficients.feedback);
                self.reverb.set_parameter("damping", coefficients.damping);
            }
            self.coefficients = coefficients;
        }
    }
}

impl Iterator for EffectsBus {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        // Keep the bus receiving between clips so the room tail can decay.
        let mut frame = [
            self.source.next().unwrap_or_default(),
            self.source.next().unwrap_or_default(),
        ];
        if let Some(coefficients) = self.coefficients {
            for (channel, sample) in frame.iter_mut().enumerate() {
                if let Some(low) = coefficients.low {
                    self.low[channel] += low * (*sample - self.low[channel]);
                    *sample = self.low[channel];
                }
                if let Some(high) = coefficients.high {
                    self.high[channel] += high * (*sample - self.high[channel]);
                    *sample -= self.high[channel];
                }
            }
            let [left, right] = &mut frame;
            self.reverb
                .process(std::slice::from_mut(left), std::slice::from_mut(right));
        }
        self.right = Some(frame[1]);
        Some(frame[0])
    }
}

impl Source for EffectsBus {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        STEREO
    }

    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    #[test]
    fn effects_bus_accepts_sound_after_idle_and_keeps_its_room_tail() {
        let rate = SampleRate::new(8_000).unwrap();
        let environment = AudioEnvironment {
            reverb_density: 1.0,
            ..Default::default()
        };
        let (output, mut callback) = mixer::mixer(STEREO, rate);
        let settings = Arc::new(Mutex::new(Some(environment)));
        let effects = connect(&output, rate, Arc::clone(&settings));
        assert!(callback.by_ref().take(2_048).all(|sample| sample == 0.0));

        // Wet-only output is silent at first, then receives the delayed impulse
        // even though the single stereo frame has already left the inner mixer.
        effects.add(SamplesBuffer::new(STEREO, rate, vec![1.0, 0.0]));
        let tail = callback.by_ref().take(1_024).collect::<Vec<_>>();
        assert_eq!(tail[0], 0.0);
        assert!(tail.iter().step_by(2).any(|value| *value > 0.0));
        assert!(tail.iter().skip(1).step_by(2).all(|value| *value == 0.0));

        *settings.lock() = None;
        let _ = callback.by_ref().take(1_024).last();
        effects.add(SamplesBuffer::new(STEREO, rate, vec![0.5, 0.25]));
        assert_eq!(callback.by_ref().take(2).collect::<Vec<_>>(), [0.5, 0.25]);
    }
}
