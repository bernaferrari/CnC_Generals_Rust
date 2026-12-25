//! Gameplay audio dispatch layer
//!
//! Thin bridge that lets GameLogic (weapon fire, unit death, EVA) trigger audio
//! playback through whatever concrete backend is registered at startup.
//!
//! Matches the C++ pattern where `TheAudio->AddAudioEvent()` is called from
//! gameplay code and the AudioManager routes it to the sound device.

use std::sync::Arc;

// ---------------------------------------------------------------------------
// Callback trait
// ---------------------------------------------------------------------------

/// Trait implemented by the concrete audio backend (registered at startup).
///
/// The methods mirror the C++ `AudioManager::addAudioEvent` entry points
/// that the game logic uses.
pub trait GameplayAudioDispatch: Send + Sync {
    /// Play a positional (3-D) sound event at the given world coordinates.
    ///
    /// `event_name` is the INI `AudioEvent` name (e.g. `"AmericaTankFire"`).
    fn play_positional_sound(&self, event_name: &str, x: f32, y: f32, z: f32);

    /// Play a 2-D / UI sound event (no world position).
    fn play_2d_sound(&self, event_name: &str);
}

// ---------------------------------------------------------------------------
// Global registration
// ---------------------------------------------------------------------------

fn with_dispatch<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&dyn GameplayAudioDispatch) -> R,
{
    let d = crate::common::common_services::common_services()
        .system
        .audio_hooks
        .lock()
        .gameplay_dispatch
        .clone();
    d.map(|d| f(d.as_ref()))
}

// ---------------------------------------------------------------------------
// Public free functions – callable from anywhere in the codebase
// ---------------------------------------------------------------------------

/// Play a UI sound (button click, menu open, etc.).
///
/// Call from UI interaction handlers.
pub fn dispatch_ui_sound(event_name: &str) {
    if event_name.is_empty() {
        return;
    }
    let _ = with_dispatch(|dispatch| {
        dispatch.play_2d_sound(event_name);
    });
}

/// Play a generic positional sound at world coordinates.
///
/// This matches C++ `TheAudio->addAudioEvent(&sound)` where `sound` is an
/// `AudioEventRTS` constructed with just a name and position (as used by
/// `SoundFXNugget::doFXPos` in FXList.cpp line 80-87).
pub fn dispatch_positional_sound(event_name: &str, x: f32, y: f32, z: f32) {
    if event_name.is_empty() {
        return;
    }
    let _ = with_dispatch(|dispatch| {
        dispatch.play_positional_sound(event_name, x, y, z);
    });
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A test dispatch that records what was played.
    struct TestDispatch {
        calls: Mutex<Vec<String>>,
    }

    impl GameplayAudioDispatch for TestDispatch {
        fn play_positional_sound(&self, event_name: &str, x: f32, y: f32, z: f32) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("3d:{}:{},{},{}", event_name, x, y, z));
        }

        fn play_2d_sound(&self, event_name: &str) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("2d:{}", event_name));
        }
    }

}
