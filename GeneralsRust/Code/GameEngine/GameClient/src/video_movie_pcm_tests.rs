use super::*;
use generals_game_domain::audio::AudioAffect;
use rodio::mixer::{MixerSource, mixer};
use std::num::{NonZeroU16, NonZeroU32};

const CONTROL_QUANTUM: usize = 960; // 10 ms at 48000 Hz, stereo.

