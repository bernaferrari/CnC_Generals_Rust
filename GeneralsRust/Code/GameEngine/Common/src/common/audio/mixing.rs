//! Advanced Audio Mixing and Effects System
//!
//! This module provides high-quality audio mixing and real-time effects processing:
//! - Multi-channel mixing with dynamic range compression
//! - Real-time audio effects (reverb, EQ, distortion, etc.)
//! - Audio bus system for organized mixing
//! - Dynamic range compression and limiting
//! - Crossfading and smooth transitions
//! - Audio quality scaling based on performance

use generals_game_domain::math::PortableMath as _;
use parking_lot::{Mutex, RwLock};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(feature = "audio")]
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use crate::common::audio::{AudioHandle, Bool, Real, UnsignedInt};
use generals_game_domain::audio::AudioAffect;

/// Audio quality levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioQuality {
    /// Low quality for performance
    Low = 0,
    /// Medium quality (default)
    Medium = 1,
    /// High quality for best audio experience
    High = 2,
    /// Ultra quality for audiophiles
    Ultra = 3,
}

/// Audio effect trait for real-time processing
pub trait AudioEffect: Send + Sync {
    /// Get unique effect ID
    fn get_id(&self) -> UnsignedInt;

    /// Get effect name
    fn get_name(&self) -> &str;

    /// Check if effect is enabled
    fn is_enabled(&self) -> bool;

    /// Enable or disable the effect
    fn set_enabled(&mut self, enabled: bool);

    /// Process audio samples
    fn process(&mut self, left: &mut [f32], right: &mut [f32]);

    /// Get effect parameters
    fn get_parameters(&self) -> HashMap<String, f32>;

    /// Set effect parameter
    fn set_parameter(&mut self, name: &str, value: f32);

    /// Reset effect state
    fn reset(&mut self);

    /// Get effect latency in samples
    fn get_latency(&self) -> usize {
        0
    }
}

#[derive(Debug, Clone, Copy)]
pub enum FilterType {
    HighPass,
    LowPass,
    BandPass,
    Peak,
    HighShelf,
    LowShelf,
}

/// Reverb effect using a simple reverb algorithm
pub struct SimpleReverb {
    id: UnsignedInt,
    enabled: bool,
    room_size: f32,
    damping: f32,
    wet_level: f32,
    dry_level: f32,
    delay_lines: Vec<DelayLine>,
    all_pass_filters: Vec<AllPassFilter>,
}

struct DelayLine {
    buffer: Vec<f32>,
    read_pos: usize,
    write_pos: usize,
    feedback: f32,
    damped: f32,
}

struct AllPassFilter {
    buffer: Vec<f32>,
    read_pos: usize,
    write_pos: usize,
    feedback: f32,
}

impl SimpleReverb {
    pub fn new(id: UnsignedInt, sample_rate: f32) -> Self {
        let mut reverb = Self {
            id,
            enabled: true,
            room_size: 0.5,
            damping: 0.5,
            wet_level: 0.3,
            dry_level: 0.7,
            delay_lines: Vec::new(),
            all_pass_filters: Vec::new(),
        };

        // Initialize delay lines with different lengths for stereo spread
        let delay_lengths = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        for &length in &delay_lengths {
            let adjusted_length = (length as f32 * sample_rate / 44100.0) as usize;
            reverb.delay_lines.push(DelayLine {
                buffer: vec![0.0; adjusted_length.max(1)],
                read_pos: 0,
                write_pos: 0,
                feedback: 0.84,
                damped: 0.0,
            });
        }

        // Initialize all-pass filters
        let allpass_lengths = [556, 441, 341, 225];
        for &length in &allpass_lengths {
            let adjusted_length = (length as f32 * sample_rate / 44100.0) as usize;
            reverb.all_pass_filters.push(AllPassFilter {
                buffer: vec![0.0; adjusted_length.max(1)],
                read_pos: 0,
                write_pos: 0,
                feedback: 0.5,
            });
        }

        reverb
    }
}

impl AudioEffect for SimpleReverb {
    fn get_id(&self) -> UnsignedInt {
        self.id
    }
    fn get_name(&self) -> &str {
        "Simple Reverb"
    }
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let input_left = *l;
            let input_right = *r;

            // Process through delay lines (simplified reverb)
            let mut reverb_left = 0.0;
            let mut reverb_right = 0.0;

            for (i, delay_line) in self.delay_lines.iter_mut().enumerate() {
                let delay_output = delay_line.buffer[delay_line.read_pos];

                if i % 2 == 0 {
                    reverb_left += delay_output;
                } else {
                    reverb_right += delay_output;
                }

                // Write input + feedback to delay line
                let input_sample = if i % 2 == 0 { input_left } else { input_right };
                delay_line.damped += (1.0 - self.damping) * (delay_output - delay_line.damped);
                delay_line.buffer[delay_line.write_pos] =
                    input_sample + delay_line.damped * delay_line.feedback;

                delay_line.read_pos = (delay_line.read_pos + 1) % delay_line.buffer.len();
                delay_line.write_pos = (delay_line.write_pos + 1) % delay_line.buffer.len();
            }

            // Apply wet/dry mix
            *l = input_left * self.dry_level + reverb_left * self.wet_level * 0.125;
            *r = input_right * self.dry_level + reverb_right * self.wet_level * 0.125;
        }
    }

    fn get_parameters(&self) -> HashMap<String, f32> {
        let mut params = HashMap::new();
        params.insert("room_size".to_string(), self.room_size);
        params.insert("damping".to_string(), self.damping);
        params.insert("wet_level".to_string(), self.wet_level);
        params.insert("dry_level".to_string(), self.dry_level);
        params
    }

    fn set_parameter(&mut self, name: &str, value: f32) {
        match name {
            "room_size" => self.room_size = value.clamp(0.0, 1.0),
            "damping" => self.damping = value.clamp(0.0, 1.0),
            "feedback" => {
                for line in &mut self.delay_lines {
                    line.feedback = value.clamp(0.0, 0.95);
                }
            }
            "wet_level" => self.wet_level = value.clamp(0.0, 1.0),
            "dry_level" => self.dry_level = value.clamp(0.0, 1.0),
            _ => {}
        }
    }

    fn reset(&mut self) {
        for delay_line in &mut self.delay_lines {
            delay_line.buffer.fill(0.0);
            delay_line.damped = 0.0;
            delay_line.read_pos = 0;
            delay_line.write_pos = 0;
        }

        for allpass in &mut self.all_pass_filters {
            allpass.buffer.fill(0.0);
            allpass.read_pos = 0;
            allpass.write_pos = 0;
        }
    }
}

/// Dynamic range compressor
pub struct Compressor {
    id: UnsignedInt,
    enabled: bool,
    threshold: f32,
    ratio: f32,
    attack: f32,
    release: f32,
    knee: f32,
    makeup_gain: f32,
    envelope: f32,
    sample_rate: f32,
}

impl Compressor {
    pub fn new(id: UnsignedInt, sample_rate: f32) -> Self {
        Self {
            id,
            enabled: true,
            threshold: -12.0, // dB
            ratio: 4.0,
            attack: 0.003,    // 3ms
            release: 0.100,   // 100ms
            knee: 2.0,        // dB
            makeup_gain: 0.0, // dB
            envelope: 0.0,
            sample_rate,
        }
    }

    fn db_to_linear(&self, db: f32) -> f32 {
        10.0_f32.p_powf(db / 20.0)
    }

    fn linear_to_db(&self, linear: f32) -> f32 {
        20.0 * linear.abs().max(1e-6).p_log10()
    }
}

impl AudioEffect for Compressor {
    fn get_id(&self) -> UnsignedInt {
        self.id
    }
    fn get_name(&self) -> &str {
        "Compressor"
    }
    fn is_enabled(&self) -> bool {
        self.enabled
    }
    fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let attack_coeff = (-1.0 / (self.attack * self.sample_rate)).p_exp();
        let release_coeff = (-1.0 / (self.release * self.sample_rate)).p_exp();
        let makeup_linear = self.db_to_linear(self.makeup_gain);

        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            // Calculate input level (peak of both channels)
            let input_level = l.abs().max(r.abs());
            let input_db = self.linear_to_db(input_level);

            // Calculate compression
            let mut gain_db = 0.0;

            if input_db > self.threshold {
                let over_threshold = input_db - self.threshold;

                // Soft knee
                if over_threshold < self.knee {
                    let ratio_factor = over_threshold / self.knee;
                    gain_db = -over_threshold * ratio_factor * (1.0 - 1.0 / self.ratio);
                } else {
                    gain_db = -over_threshold * (1.0 - 1.0 / self.ratio);
                }
            }

            let target_gain = self.db_to_linear(gain_db);

            // Envelope follower
            let coeff = if target_gain < self.envelope {
                attack_coeff
            } else {
                release_coeff
            };
            self.envelope = target_gain + (self.envelope - target_gain) * coeff;

            // Apply compression and makeup gain
            *l *= self.envelope * makeup_linear;
            *r *= self.envelope * makeup_linear;
        }
    }

    fn get_parameters(&self) -> HashMap<String, f32> {
        let mut params = HashMap::new();
        params.insert("threshold".to_string(), self.threshold);
        params.insert("ratio".to_string(), self.ratio);
        params.insert("attack".to_string(), self.attack);
        params.insert("release".to_string(), self.release);
        params.insert("knee".to_string(), self.knee);
        params.insert("makeup_gain".to_string(), self.makeup_gain);
        params
    }

    fn set_parameter(&mut self, name: &str, value: f32) {
        match name {
            "threshold" => self.threshold = value.clamp(-60.0, 0.0),
            "ratio" => self.ratio = value.clamp(1.0, 20.0),
            "attack" => self.attack = value.clamp(0.001, 0.1),
            "release" => self.release = value.clamp(0.01, 5.0),
            "knee" => self.knee = value.clamp(0.0, 10.0),
            "makeup_gain" => self.makeup_gain = value.clamp(-20.0, 20.0),
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.envelope = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio_quality() {
        assert_eq!(AudioQuality::Low.get_quality_multiplier(), 0.5);
        assert_eq!(AudioQuality::Medium.get_quality_multiplier(), 1.0);
        assert_eq!(AudioQuality::High.get_quality_multiplier(), 1.5);
        assert_eq!(AudioQuality::Ultra.get_quality_multiplier(), 2.0);
    }

    #[test]
    fn test_compressor_creation() {
        let compressor = Compressor::new(2, 44100.0);
        assert_eq!(compressor.get_id(), 2);
        assert_eq!(compressor.get_name(), "Compressor");
        assert!(compressor.is_enabled());
        assert_eq!(compressor.threshold, -12.0);
        assert_eq!(compressor.ratio, 4.0);
    }
}
