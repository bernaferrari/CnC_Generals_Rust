use log::{debug, error, info, warn};
use std::collections::HashMap;
/// Basic audio manager implementation
///
/// This provides a foundation for audio functionality that can be used
/// by the game engine through the active backend implementation.
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::resource_manager::{ResourceManager, ResourceType};
use crate::common::system::subsystem_interface::{SubsystemResult, SubsystemState};

/// Audio playback state
#[derive(Debug, Clone, PartialEq)]
pub enum AudioState {
    Stopped,
    Playing,
    Paused,
    Loading,
}

/// Audio handle for tracking playing sounds
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioHandle(u32);

impl AudioHandle {
    pub fn new(id: u32) -> Self {
        Self(id)
    }

    pub fn invalid() -> Self {
        Self(u32::MAX)
    }

    pub fn is_valid(&self) -> bool {
        self.0 != u32::MAX
    }
}

/// Audio source information
#[derive(Debug, Clone)]
pub struct AudioSource {
    pub handle: AudioHandle,
    pub resource_name: String,
    pub volume: f32,
    pub base_volume: f32,
    pub state: AudioState,
    pub position: Option<[f32; 3]>, // 3D position if applicable
    pub looping: bool,
    pub playback_elapsed: Duration,
    pub estimated_duration: Option<Duration>,
}

#[inline]
fn lock_or_recover<T: ?Sized>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// Re-export the audio manager interface trait from game_engine.rs
pub use crate::common::game_engine::AudioManagerInterface;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_test_wav(path: &std::path::Path, sample_rate: u32, samples: u32) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).expect("create wav");
        for _ in 0..samples {
            writer.write_sample(0i16).expect("write sample");
        }
        writer.finalize().expect("finalize wav");
    }

    fn unique_test_name(prefix: &str) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{}_{}.wav", prefix, now)
    }

    #[test]
    fn test_audio_handles() {
        let handle1 = AudioHandle::new(1);
        let handle2 = AudioHandle::new(2);
        let invalid = AudioHandle::invalid();

        assert!(handle1.is_valid());
        assert!(handle2.is_valid());
        assert!(!invalid.is_valid());

        assert_ne!(handle1, handle2);
        assert_eq!(invalid, AudioHandle::invalid());
    }

}
