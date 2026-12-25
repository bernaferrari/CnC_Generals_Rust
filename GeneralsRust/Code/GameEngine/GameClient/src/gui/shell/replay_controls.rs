// FILE: replay_controls.rs
// Author: Bryan Cleveland - December 2001 (original C++), Rust port
// Description: GUI Control box for the playback controls
//
// Ported from: GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GUICallbacks/ReplayControls.cpp

use std::any::Any;

/// Window message data - generic container for message parameters
pub type WindowMsgData = Box<dyn Any>;

/// Represents a game window in the UI system
pub struct GameWindow {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl GameWindow {
    pub fn new(id: u32, name: String) -> Self {
        GameWindow {
            id,
            name,
            visible: true,
            enabled: true,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        }
    }

}

/// Replay playback controls state
pub struct ReplayControls {
    parent_window: Option<GameWindow>,
    is_playing: bool,
    is_paused: bool,
    current_frame: u32,
    total_frames: u32,
    playback_speed: f32,
}

impl ReplayControls {
    pub fn new() -> Self {
        ReplayControls {
            parent_window: None,
            is_playing: false,
            is_paused: false,
            current_frame: 0,
            total_frames: 0,
            playback_speed: 1.0,
        }
    }

    /// Initialize the replay controls
    pub fn init(&mut self, parent: GameWindow) {
        self.parent_window = Some(parent);
        self.is_playing = false;
        self.is_paused = false;
        self.current_frame = 0;
        self.playback_speed = 1.0;
    }

    /// Update the replay controls.
    ///
    /// When playing and not paused, advances the current frame counter by the playback speed.
    /// C++ ReplayControls delegates to the game logic's frame-advance loop; this Rust port
    /// tracks the logical frame position and signals completion when reaching total_frames.
    pub fn update(&mut self, delta_time: f32) {
        if self.is_playing && !self.is_paused {
            // At 30 logic FPS, one frame = 1/30s. Advance by speed * delta frames.
            let frames_to_advance = (self.playback_speed * delta_time * 30.0).round() as u32;
            if frames_to_advance > 0 {
                let new_frame = self.current_frame.saturating_add(frames_to_advance);
                self.current_frame = if self.total_frames > 0 {
                    new_frame.min(self.total_frames)
                } else {
                    new_frame
                };

                if self.total_frames > 0 && self.current_frame >= self.total_frames {
                    self.is_playing = false;
                    self.is_paused = true;
                }
            }
        }
    }

    /// Start playback
    pub fn play(&mut self) {
        self.is_playing = true;
        self.is_paused = false;
    }

    /// Pause playback
    pub fn pause(&mut self) {
        self.is_paused = true;
    }

    /// Stop playback
    pub fn stop(&mut self) {
        self.is_playing = false;
        self.is_paused = false;
        self.current_frame = 0;
    }

    /// Get current playback state
    pub fn is_playing(&self) -> bool {
        self.is_playing && !self.is_paused
    }

    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    pub fn get_current_frame(&self) -> u32 {
        self.current_frame
    }

    pub fn get_total_frames(&self) -> u32 {
        self.total_frames
    }

}

impl Default for ReplayControls {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_replay_controls_playback() {
        crate::test_support::ensure_ambient_host();
        let mut controls = ReplayControls::new();

        controls.play();
        assert!(controls.is_playing());
        assert!(!controls.is_paused());

        controls.pause();
        assert!(!controls.is_playing());
        assert!(controls.is_paused());

        controls.stop();
        assert!(!controls.is_playing());
        assert!(!controls.is_paused());
        assert_eq!(controls.get_current_frame(), 0);
    }

}
