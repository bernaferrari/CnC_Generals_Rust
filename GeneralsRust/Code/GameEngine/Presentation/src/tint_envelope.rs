//! Renderer-independent continuation and update logic for Drawable tint envelopes.

use serde::{Deserialize, Serialize};

/// Signed Drawable color operations authored by a logic update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawableColorWrite {
    Tint([f32; 3]),
    Flash {
        color: [f32; 3],
        decay_frames: u32,
        attack_frames: u32,
        sustain_frames: u32,
    },
}

/// EMPUpdate.cpp:45–56, 120–134. The tint is signed and intentionally
/// unclamped. After the flash starts the existing envelope advances alone.
pub fn emp_color_write(
    frame: u32,
    fade_frame: u32,
    die_frame: u32,
    start_color: [f32; 3],
    end_color: [f32; 3],
) -> Option<DrawableColorWrite> {
    let saturate =
        |color: [f32; 3], factor: f32| color.map(|channel| channel * factor - factor * 0.5);
    match frame.cmp(&fade_frame) {
        std::cmp::Ordering::Less => Some(DrawableColorWrite::Tint(saturate(start_color, 2.0))),
        std::cmp::Ordering::Equal => Some(DrawableColorWrite::Flash {
            color: saturate(end_color, 5.0),
            decay_frames: 9999,
            attack_frames: die_frame.wrapping_sub(fade_frame),
            sustain_frames: 1,
        }),
        std::cmp::Ordering::Greater => None,
    }
}

/// 3D vector for positions, rotations, and colors
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vector3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }

    pub fn one() -> Self {
        Self::new(1.0, 1.0, 1.0)
    }
}

pub const SUSTAIN_INDEFINITELY: u32 = 0xfffffffe;

const FADE_RATE_EPSILON: f32 = 0.001;

fn vec_length(v: Vector3) -> f32 {
    (v.x * v.x + v.y * v.y + v.z * v.z).sqrt()
}

fn vec_sub(a: Vector3, b: Vector3) -> Vector3 {
    Vector3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn vec_add(a: Vector3, b: Vector3) -> Vector3 {
    Vector3::new(a.x + b.x, a.y + b.y, a.z + b.z)
}

fn vec_scale(v: Vector3, s: f32) -> Vector3 {
    Vector3::new(v.x * s, v.y * s, v.z * s)
}

/// Tint envelope for color animation effects (converted from C++ TintEnvelope)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TintEnvelope {
    pub attack_rate: Vector3,
    pub decay_rate: Vector3,
    pub peak_color: Vector3,
    pub current_color: Vector3,
    pub sustain_counter: u32,
    pub state: EnvelopeState,
    pub is_effective: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum EnvelopeState {
    Rest,
    Attack,
    Decay,
    Sustain,
}

impl Default for TintEnvelope {
    fn default() -> Self {
        Self::new()
    }
}

impl TintEnvelope {
    pub fn new() -> Self {
        Self {
            attack_rate: Vector3::zero(),
            decay_rate: Vector3::zero(),
            peak_color: Vector3::zero(),
            current_color: Vector3::zero(),
            sustain_counter: 0,
            state: EnvelopeState::Rest,
            is_effective: false,
        }
    }

    pub fn play(
        &mut self,
        peak_color: Vector3,
        attack_frames: u32,
        decay_frames: u32,
        sustain_frames: u32,
    ) {
        // C++ TintEnvelope::play + setAttackFrames/setDecayFrames.
        // Attack rate is (peak - current) / frames so signed peaks fade in
        // from the live color. Decay rate is -peak / frames and is *added*
        // during Decay. Completion uses vector length, not per-channel >=.
        self.peak_color = peak_color;
        self.set_attack_frames(attack_frames);
        self.set_decay_frames(decay_frames);
        self.state = EnvelopeState::Attack;
        self.sustain_counter = sustain_frames;
        self.is_effective = true;
        if vec_length(vec_sub(self.current_color, self.peak_color)) <= FADE_RATE_EPSILON {
            self.state = EnvelopeState::Sustain;
        }
    }

    fn set_attack_frames(&mut self, frames: u32) {
        let recip = 1.0 / frames.max(1) as f32;
        self.attack_rate = vec_scale(vec_sub(self.peak_color, self.current_color), recip);
    }

    fn set_decay_frames(&mut self, frames: u32) {
        let recip = -1.0 / frames.max(1) as f32;
        self.decay_rate = vec_scale(self.peak_color, recip);
    }

    pub fn sustain(&mut self) {
        self.state = EnvelopeState::Sustain;
    }

    pub fn release(&mut self) {
        self.state = EnvelopeState::Decay;
    }

    pub fn rest(&mut self) {
        self.state = EnvelopeState::Rest;
        self.current_color = Vector3::zero();
        self.is_effective = false;
    }

    pub fn color(&self) -> Vector3 {
        self.current_color
    }

    pub fn update(&mut self) {
        match self.state {
            EnvelopeState::Rest => {
                self.current_color = Vector3::zero();
                self.is_effective = false;
            }
            EnvelopeState::Decay => {
                let decay_len = vec_length(self.decay_rate);
                let current_len = vec_length(self.current_color);
                if decay_len > current_len || current_len <= FADE_RATE_EPSILON {
                    self.state = EnvelopeState::Rest;
                    self.is_effective = false;
                } else {
                    self.current_color = vec_add(self.decay_rate, self.current_color);
                    self.is_effective = true;
                }
            }
            EnvelopeState::Attack => {
                let delta = vec_sub(self.current_color, self.peak_color);
                let delta_len = vec_length(delta);
                if vec_length(self.attack_rate) > delta_len || delta_len <= FADE_RATE_EPSILON {
                    if self.sustain_counter != 0 {
                        self.state = EnvelopeState::Sustain;
                    } else {
                        self.state = EnvelopeState::Decay;
                    }
                } else {
                    self.current_color = vec_add(self.attack_rate, self.current_color);
                    self.is_effective = true;
                }
            }
            EnvelopeState::Sustain => {
                if self.sustain_counter == SUSTAIN_INDEFINITELY {
                    // C++ SUSTAIN_INDEFINITELY stays until release().
                } else if self.sustain_counter > 0 {
                    self.sustain_counter -= 1;
                } else {
                    self.release();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DrawableColorWrite, emp_color_write};

    #[test]
    fn emp_tints_before_the_attack_then_leaves_the_flash_running() {
        let sample = |frame| emp_color_write(frame, 102, 114, [0., 0.5, 1.], [1., 0., 0.25]);
        assert_eq!(sample(101), Some(DrawableColorWrite::Tint([-1., 0., 1.])));
        assert_eq!(
            sample(102),
            Some(DrawableColorWrite::Flash {
                color: [2.5, -2.5, -1.25],
                decay_frames: 9999,
                attack_frames: 12,
                sustain_frames: 1,
            })
        );
        assert_eq!(sample(103), None);
        assert_eq!(sample(114), None);
    }

    #[test]
    fn emp_flash_duration_uses_unsigned_frame_subtraction() {
        let fade = u32::MAX - 1;
        assert_eq!(
            emp_color_write(fade, fade, 2, [0.; 3], [0.5; 3]),
            Some(DrawableColorWrite::Flash {
                color: [0.; 3],
                decay_frames: 9999,
                attack_frames: 4,
                sustain_frames: 1,
            })
        );
    }
}
