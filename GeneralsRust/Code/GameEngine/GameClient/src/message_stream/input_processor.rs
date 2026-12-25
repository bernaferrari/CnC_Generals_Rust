//! Input Processor - Complete integration of input handling
//!
//! This module orchestrates the full input → selection → command flow:
//! 1. Raw mouse/keyboard input from hardware
//! 2. Selection handling (box select, click select, control groups)
//! 3. Command generation (move, attack, etc.)
//! 4. Message stream injection
//!
//! Architecture matches C++ InGameUI.cpp message processing pipeline

use log::{debug, info, warn};
use std::collections::{HashMap, HashSet, VecDeque};
use crate::ClientInstant as Instant;

use super::game_message::*;
use super::message_stream::{GameMessageDisposition, GameMessageTranslator};
use super::selection_xlat::SelectionTranslator;
use super::translators::CommandTranslator;

use crate::input::{KeyCode, KeyModifiers, KeyboardState, MouseButton, MouseState};

const KEY_STATE_UP: u32 = 0x0001;
const KEY_STATE_DOWN: u32 = 0x0002;
const KEY_STATE_CONTROL: u32 = 0x0004 | 0x0008;
const KEY_STATE_SHIFT: u32 = 0x0010 | 0x0020 | 0x0400;
const KEY_STATE_ALT: u32 = 0x0040 | 0x0080;

/// Input event from hardware
/// Port of C++ input message types
#[derive(Debug, Clone)]
pub enum InputEvent {
    // Mouse events
    MouseMove {
        x: f32,
        y: f32,
        timestamp: Instant,
    },
    MouseButtonDown {
        button: MouseButton,
        x: f32,
        y: f32,
        timestamp: Instant,
    },
    MouseButtonUp {
        button: MouseButton,
        x: f32,
        y: f32,
        timestamp: Instant,
    },
    MouseScroll {
        delta_x: f32,
        delta_y: f32,
        timestamp: Instant,
    },

    // Keyboard events
    KeyDown {
        key: KeyCode,
        modifiers: KeyModifiers,
        timestamp: Instant,
    },
    KeyUp {
        key: KeyCode,
        modifiers: KeyModifiers,
        timestamp: Instant,
    },
    KeyRepeat {
        key: KeyCode,
        modifiers: KeyModifiers,
        timestamp: Instant,
    },

    // Special events
    FocusGained,
    FocusLost,
}

/// Input processor configuration
/// Matches C++ InGameUI configuration
#[derive(Debug, Clone)]
pub struct InputProcessorConfig {
    /// Enable/disable input processing
    pub enabled: bool,

    /// Mouse sensitivity (1.0 = normal)
    pub mouse_sensitivity: f32,

    /// Double-click time window (milliseconds)
    pub double_click_time_ms: u32,

    /// Drag tolerance (pixels)
    pub drag_tolerance: i32,

    /// Maximum selection count
    pub max_selection_count: usize,

    /// Enable alternate mouse mode
    pub alternate_mouse_mode: bool,

    /// Enable debug logging
    pub debug_logging: bool,
}

impl Default for InputProcessorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mouse_sensitivity: 1.0,
            double_click_time_ms: 500,
            drag_tolerance: 5,
            max_selection_count: 40,
            alternate_mouse_mode: false,
            debug_logging: false,
        }
    }
}

/// Complete input processing pipeline
/// Integrates C++ InGameUI, SelectionTranslator, and the canonical command translator.
pub struct InputProcessor {
    // Configuration
    config: InputProcessorConfig,

    // Input state
    mouse_state: MouseState,
    keyboard_state: KeyboardState,

    // Translators
    selection_translator: SelectionTranslator,
    command_translator: CommandTranslator,

    // Message queue (for generated messages)
    message_queue: VecDeque<GameMessage>,

    // Performance tracking
    events_processed: u64,
    messages_generated: u64,
    last_update_time: Instant,
}

impl InputProcessor {
    /// Create a new input processor
    pub fn new(config: InputProcessorConfig) -> Self {
        Self {
            config,
            mouse_state: MouseState::new(),
            keyboard_state: KeyboardState::new(),
            selection_translator: SelectionTranslator::new(),
            command_translator: CommandTranslator::new(),
            message_queue: VecDeque::new(),
            events_processed: 0,
            messages_generated: 0,
            last_update_time: Instant::now(),
        }
    }

    /// Clear all input state (on focus loss)
    fn clear_input_state(&mut self) {
        self.mouse_state.reset();
        self.keyboard_state.reset();
        self.message_queue.clear();
    }

    /// Update input processor (called every frame)
    /// Port of C++ InGameUI::Update() input section
    pub fn update(&mut self) {
        // Update mouse state
        self.mouse_state.update_frame();

        // Update keyboard state
        self.keyboard_state.update_frame();

        // Update performance tracking
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_update_time);

        if elapsed.as_secs() >= 1 {
            if self.config.debug_logging {
                debug!(
                    "Input processor: {} events/sec, {} messages/sec",
                    self.events_processed, self.messages_generated
                );
            }

            self.events_processed = 0;
            self.messages_generated = 0;
            self.last_update_time = now;
        }
    }

    /// Get current mouse position
    pub fn mouse_position(&self) -> (f32, f32) {
        self.mouse_state.position()
    }

    /// Check if key is down
    pub fn is_key_down(&self, key: KeyCode) -> bool {
        self.keyboard_state.is_key_down(key)
    }

    /// Enable/disable input processing
    pub fn set_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;

        if !enabled {
            self.clear_input_state();
        }
    }

    /// Get statistics
    pub fn get_statistics(&self) -> InputProcessorStatistics {
        InputProcessorStatistics {
            events_processed: self.events_processed,
            messages_generated: self.messages_generated,
            mouse_position: self.mouse_state.position(),
            keys_pressed: self.keyboard_state.pressed_keys().len() as u32,
        }
    }

    /// Access selection translator directly
    pub fn selection_translator(&self) -> &SelectionTranslator {
        &self.selection_translator
    }

    /// Access command translator directly
    pub fn command_translator(&self) -> &CommandTranslator {
        &self.command_translator
    }

}

/// Input processor statistics
#[derive(Debug, Clone)]
pub struct InputProcessorStatistics {
    pub events_processed: u64,
    pub messages_generated: u64,
    pub mouse_position: (f32, f32),
    pub keys_pressed: u32,
}

#[cfg(test)]
mod tests {
    use crate::test_support::with_receiving_ui;

    use super::*;
    use std::sync::Mutex;

    static LOCAL_PLAYER_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn noop_window_query(_x: i32, _y: i32, _ui: &mut crate::message_stream::ReceivingUi<'_>) -> bool {
        false
    }

}
