//! Tint envelopes, fade mode, locomotor/wheel info, and related snapshot.

pub use generals_presentation::drawable_archive::{FadingMode, LocoInfo, WheelInfo};
pub use generals_presentation::tint_envelope::{EnvelopeState, SUSTAIN_INDEFINITELY, TintEnvelope};

pub const DEFAULT_TINT_COLOR_FADE_RATE: f32 = 0.6;
pub const DEF_ATTACK_FRAMES: u32 = 1;
pub const DEF_SUSTAIN_FRAMES: u32 = 1;
pub const DEF_DECAY_FRAMES: u32 = 4;
pub const VERY_TRANSPARENT_MATERIAL_PASS_OPACITY: f32 = 0.001;
pub const MATERIAL_PASS_OPACITY_FADE_SCALAR: f32 = 0.8;
pub const DRAWABLE_FRAMES_PER_FLASH: u32 = 15;

pub(crate) fn snap_denorm(value: f32) -> f32 {
    if value > -1e-20 && value < 1e-20 {
        0.0
    } else {
        value
    }
}

pub(crate) fn envelope_state_to_u8(state: EnvelopeState) -> u8 {
    match state {
        EnvelopeState::Rest => 0,
        EnvelopeState::Attack => 1,
        EnvelopeState::Decay => 2,
        EnvelopeState::Sustain => 3,
    }
}

pub(crate) fn envelope_state_from_u8(value: u8) -> EnvelopeState {
    match value {
        1 => EnvelopeState::Attack,
        2 => EnvelopeState::Decay,
        3 => EnvelopeState::Sustain,
        _ => EnvelopeState::Rest,
    }
}
