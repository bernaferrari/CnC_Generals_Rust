//! Tint envelopes, fade mode, locomotor/wheel info, and related snapshot.

pub use generals_presentation::drawable_archive::{FadingMode, LocoInfo, WheelInfo};
pub use generals_presentation::tint_envelope::{EnvelopeState, SUSTAIN_INDEFINITELY, TintEnvelope};

pub const DEF_SUSTAIN_FRAMES: u32 = 1;
pub const DEF_DECAY_FRAMES: u32 = 4;
pub const VERY_TRANSPARENT_MATERIAL_PASS_OPACITY: f32 = 0.001;
pub const MATERIAL_PASS_OPACITY_FADE_SCALAR: f32 = 0.8;
pub const DRAWABLE_FRAMES_PER_FLASH: u32 = 15;

