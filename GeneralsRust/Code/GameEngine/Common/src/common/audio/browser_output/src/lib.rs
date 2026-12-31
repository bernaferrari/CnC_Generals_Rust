//! Web Audio device acquisition for browser clients. The game creates a
//! device only during an input callback and shares it across music, effects
//! and movie playback.

#![cfg(all(target_arch = "wasm32", target_os = "unknown"))]

pub use rodio;
use rodio::{DeviceSinkBuilder, MixerDeviceSink};
use std::sync::Arc;

/// An application opens one output synchronously from its browser input callback.
#[derive(Clone)]
pub struct BrowserAudioOutput {
    device: Arc<MixerDeviceSink>,
}

impl BrowserAudioOutput {
    /// Call directly from a trusted click or key callback, before yielding.
    pub fn open_from_user_gesture() -> Result<Self, String> {
        let mut device = DeviceSinkBuilder::open_default_sink()
            .map_err(|error| format!("Cannot open browser audio: {error}"))?;
        device.log_on_drop(false);
        Ok(Self {
            device: Arc::new(device),
        })
    }

    /// Share the device that the browser unlocked for this application.
    pub fn device(&self) -> &Arc<MixerDeviceSink> {
        &self.device
    }
}
