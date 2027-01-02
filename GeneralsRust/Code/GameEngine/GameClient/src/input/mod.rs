//! # Input Module
//!
//! Comprehensive input system providing keyboard, mouse, and gamepad support
//! with modern async patterns and cross-platform compatibility.
//!
//! ## Features
//!
//! - Cross-platform input handling using winit for window events
//! - Gamepad support via gilrs crate
//! - Key mapping and binding system
//! - Input event filtering and processing
//! - State tracking for all input devices
//! - Configurable key repeat and mouse sensitivity
//! - Touch input support (mobile platforms)
//!
//! ## Architecture
//!
//! The input system is built around several main components:
//! - [`InputManager`] - Central coordinator for all input operations
//! - [`Keyboard`] - Keyboard state and event handling
//! - [`Mouse`] - Mouse state, movement, and button tracking
//! - [`GamepadManager`] - Gamepad detection and input processing
//! - [`InputEvent`] - Unified event system for all input types

pub mod events;
pub mod gamepad;
pub mod keyboard;
pub mod mouse;

use bitflags::bitflags;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use crate::ClientInstant as Instant;
use thiserror::Error;

use crate::system::SubsystemInterface;

// Re-export main types for convenience
pub use events::{InputEvent, InputEventType};
pub use gamepad::{GamepadAxis, GamepadButton, GamepadId};
pub use keyboard::{KeyCode, KeyState, Keyboard, KeyboardState};
pub use mouse::{CursorTooltipState, Mouse, MouseButton, MouseCursor, MouseDelta, MouseState};

/// Input device capabilities
bitflags! {
}

/// Key binding system for mapping keys to actions
#[derive(Debug, Clone)]
pub struct KeyBinding {
    /// Primary key for this action
    pub primary_key: KeyCode,

    /// Alternative key for this action
    pub secondary_key: Option<KeyCode>,

    /// Required modifiers (Ctrl, Alt, Shift)
    pub modifiers: KeyModifiers,

    /// Action identifier
    pub action: String,

    /// Whether this binding is enabled
    pub enabled: bool,
}

impl KeyBinding {
    pub fn new(action: impl Into<String>, primary_key: KeyCode) -> Self {
        Self {
            primary_key,
            secondary_key: None,
            modifiers: KeyModifiers::empty(),
            action: action.into(),
            enabled: true,
        }
    }

    pub fn with_modifiers(mut self, modifiers: KeyModifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    /// Check if the given key and modifiers match this binding
    pub fn matches(&self, key: KeyCode, modifiers: KeyModifiers) -> bool {
        if !self.enabled {
            return false;
        }

        let key_matches = key == self.primary_key || (self.secondary_key == Some(key));

        key_matches && modifiers == self.modifiers
    }
}

/// Key modifier flags
bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct KeyModifiers: u8 {
        const SHIFT = 0b00000001;
        const CTRL = 0b00000010;
        const ALT = 0b00000100;
        const META = 0b00001000; // Windows/Command key
    }
}

/// Touch input data (for mobile platforms)
#[derive(Debug, Clone, Copy)]
pub struct TouchInput {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub phase: TouchPhase,
}

/// Touch input phase
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

/// Input statistics for debugging and optimization
#[derive(Debug, Default)]
pub struct InputStats {
    pub events_processed: u64,
    pub keyboard_events: u64,
    pub mouse_events: u64,
    pub gamepad_events: u64,
    pub touch_events: u64,
    pub events_dropped: u64,
    pub last_reset: Option<Instant>,
}

impl InputStats {
    pub fn reset(&mut self) {
        self.events_processed = 0;
        self.keyboard_events = 0;
        self.mouse_events = 0;
        self.gamepad_events = 0;
        self.touch_events = 0;
        self.events_dropped = 0;
        self.last_reset = Some(Instant::now());
    }

}

