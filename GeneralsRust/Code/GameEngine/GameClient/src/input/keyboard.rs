//! # Keyboard Input Module
//!
//! Comprehensive keyboard input handling with state tracking, key mapping,
//! and event processing for the Command & Conquer Generals Zero Hour game.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use crate::ClientInstant as Instant;
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{KeyCode as WinitKeyCode, KeyLocation, PhysicalKey};

use super::{InputStats, KeyModifiers};
use crate::system::SubsystemInterface;

/// Key codes matching the original game's key definitions
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    // Function keys
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,

    // Number row
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    Num0,

    // Letters
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,

    // Navigation keys
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,

    // Special keys
    Space,
    Enter,
    Tab,
    Backspace,
    Delete,
    Insert,
    Escape,
    Pause,
    PrintScreen,

    // Modifier keys
    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,
    LeftMeta,
    RightMeta, // Windows/Cmd key

    // Numpad
    NumPad0,
    NumPad1,
    NumPad2,
    NumPad3,
    NumPad4,
    NumPad5,
    NumPad6,
    NumPad7,
    NumPad8,
    NumPad9,
    NumPadAdd,
    NumPadSubtract,
    NumPadMultiply,
    NumPadDivide,
    NumPadDecimal,
    NumPadEnter,

    // Lock keys
    CapsLock,
    NumLock,
    ScrollLock,

    // Punctuation and symbols
    Minus,
    Plus,
    LeftBracket,
    RightBracket,
    Semicolon,
    Quote,
    Grave,
    Backslash,
    Slash,
    Comma,
    Period,

    // Unknown/unmapped key
    Unknown,
}

impl KeyCode {
    /// DirectInput identity used by the original Keyboard status-array scan.
    /// Keep this separate from Rust discriminants (also used for key names).
    /// Unknown input has no device identity and cannot arbitrate a repeat.
    const fn repeat_scan_code(self) -> Option<u8> {
        Some(match self {
            Self::F1 => 0x3b,             // DIK_F1
            Self::F2 => 0x3c,             // DIK_F2
            Self::F3 => 0x3d,             // DIK_F3
            Self::F4 => 0x3e,             // DIK_F4
            Self::F5 => 0x3f,             // DIK_F5
            Self::F6 => 0x40,             // DIK_F6
            Self::F7 => 0x41,             // DIK_F7
            Self::F8 => 0x42,             // DIK_F8
            Self::F9 => 0x43,             // DIK_F9
            Self::F10 => 0x44,            // DIK_F10
            Self::F11 => 0x57,            // DIK_F11
            Self::F12 => 0x58,            // DIK_F12
            Self::Num1 => 0x02,           // DIK_1
            Self::Num2 => 0x03,           // DIK_2
            Self::Num3 => 0x04,           // DIK_3
            Self::Num4 => 0x05,           // DIK_4
            Self::Num5 => 0x06,           // DIK_5
            Self::Num6 => 0x07,           // DIK_6
            Self::Num7 => 0x08,           // DIK_7
            Self::Num8 => 0x09,           // DIK_8
            Self::Num9 => 0x0a,           // DIK_9
            Self::Num0 => 0x0b,           // DIK_0
            Self::A => 0x1e,              // DIK_A
            Self::B => 0x30,              // DIK_B
            Self::C => 0x2e,              // DIK_C
            Self::D => 0x20,              // DIK_D
            Self::E => 0x12,              // DIK_E
            Self::F => 0x21,              // DIK_F
            Self::G => 0x22,              // DIK_G
            Self::H => 0x23,              // DIK_H
            Self::I => 0x17,              // DIK_I
            Self::J => 0x24,              // DIK_J
            Self::K => 0x25,              // DIK_K
            Self::L => 0x26,              // DIK_L
            Self::M => 0x32,              // DIK_M
            Self::N => 0x31,              // DIK_N
            Self::O => 0x18,              // DIK_O
            Self::P => 0x19,              // DIK_P
            Self::Q => 0x10,              // DIK_Q
            Self::R => 0x13,              // DIK_R
            Self::S => 0x1f,              // DIK_S
            Self::T => 0x14,              // DIK_T
            Self::U => 0x16,              // DIK_U
            Self::V => 0x2f,              // DIK_V
            Self::W => 0x11,              // DIK_W
            Self::X => 0x2d,              // DIK_X
            Self::Y => 0x15,              // DIK_Y
            Self::Z => 0x2c,              // DIK_Z
            Self::Left => 0xcb,           // DIK_LEFT
            Self::Right => 0xcd,          // DIK_RIGHT
            Self::Up => 0xc8,             // DIK_UP
            Self::Down => 0xd0,           // DIK_DOWN
            Self::Home => 0xc7,           // DIK_HOME
            Self::End => 0xcf,            // DIK_END
            Self::PageUp => 0xc9,         // DIK_PRIOR
            Self::PageDown => 0xd1,       // DIK_NEXT
            Self::Space => 0x39,          // DIK_SPACE
            Self::Enter => 0x1c,          // DIK_RETURN
            Self::Tab => 0x0f,            // DIK_TAB
            Self::Backspace => 0x0e,      // DIK_BACK
            Self::Delete => 0xd3,         // DIK_DELETE
            Self::Insert => 0xd2,         // DIK_INSERT
            Self::Escape => 0x01,         // DIK_ESCAPE
            Self::Pause => 0xc5,          // DIK_PAUSE
            Self::PrintScreen => 0xb7,    // DIK_SYSRQ
            Self::LeftShift => 0x2a,      // DIK_LSHIFT
            Self::RightShift => 0x36,     // DIK_RSHIFT
            Self::LeftCtrl => 0x1d,       // DIK_LCONTROL
            Self::RightCtrl => 0x9d,      // DIK_RCONTROL
            Self::LeftAlt => 0x38,        // DIK_LMENU
            Self::RightAlt => 0xb8,       // DIK_RMENU
            Self::LeftMeta => 0xdb,       // DIK_LWIN
            Self::RightMeta => 0xdc,      // DIK_RWIN
            Self::NumPad0 => 0x52,        // DIK_NUMPAD0
            Self::NumPad1 => 0x4f,        // DIK_NUMPAD1
            Self::NumPad2 => 0x50,        // DIK_NUMPAD2
            Self::NumPad3 => 0x51,        // DIK_NUMPAD3
            Self::NumPad4 => 0x4b,        // DIK_NUMPAD4
            Self::NumPad5 => 0x4c,        // DIK_NUMPAD5
            Self::NumPad6 => 0x4d,        // DIK_NUMPAD6
            Self::NumPad7 => 0x47,        // DIK_NUMPAD7
            Self::NumPad8 => 0x48,        // DIK_NUMPAD8
            Self::NumPad9 => 0x49,        // DIK_NUMPAD9
            Self::NumPadAdd => 0x4e,      // DIK_ADD
            Self::NumPadSubtract => 0x4a, // DIK_SUBTRACT
            Self::NumPadMultiply => 0x37, // DIK_MULTIPLY
            Self::NumPadDivide => 0xb5,   // DIK_DIVIDE
            Self::NumPadDecimal => 0x53,  // DIK_DECIMAL
            Self::NumPadEnter => 0x9c,    // DIK_NUMPADENTER
            Self::CapsLock => 0x3a,       // DIK_CAPITAL
            Self::NumLock => 0x45,        // DIK_NUMLOCK
            Self::ScrollLock => 0x46,     // DIK_SCROLL
            Self::Minus => 0x0c,          // DIK_MINUS
            Self::Plus => 0x0d,           // DIK_EQUALS
            Self::LeftBracket => 0x1a,    // DIK_LBRACKET
            Self::RightBracket => 0x1b,   // DIK_RBRACKET
            Self::Semicolon => 0x27,      // DIK_SEMICOLON
            Self::Quote => 0x28,          // DIK_APOSTROPHE
            Self::Grave => 0x29,          // DIK_GRAVE
            Self::Backslash => 0x2b,      // DIK_BACKSLASH
            Self::Slash => 0x35,          // DIK_SLASH
            Self::Comma => 0x33,          // DIK_COMMA
            Self::Period => 0x34,         // DIK_PERIOD
            Self::Unknown => return None,
        })
    }
}

impl From<WinitKeyCode> for KeyCode {
    fn from(winit_key: WinitKeyCode) -> Self {
        match winit_key {
            WinitKeyCode::F1 => KeyCode::F1,
            WinitKeyCode::F2 => KeyCode::F2,
            WinitKeyCode::F3 => KeyCode::F3,
            WinitKeyCode::F4 => KeyCode::F4,
            WinitKeyCode::F5 => KeyCode::F5,
            WinitKeyCode::F6 => KeyCode::F6,
            WinitKeyCode::F7 => KeyCode::F7,
            WinitKeyCode::F8 => KeyCode::F8,
            WinitKeyCode::F9 => KeyCode::F9,
            WinitKeyCode::F10 => KeyCode::F10,
            WinitKeyCode::F11 => KeyCode::F11,
            WinitKeyCode::F12 => KeyCode::F12,

            WinitKeyCode::Digit1 => KeyCode::Num1,
            WinitKeyCode::Digit2 => KeyCode::Num2,
            WinitKeyCode::Digit3 => KeyCode::Num3,
            WinitKeyCode::Digit4 => KeyCode::Num4,
            WinitKeyCode::Digit5 => KeyCode::Num5,
            WinitKeyCode::Digit6 => KeyCode::Num6,
            WinitKeyCode::Digit7 => KeyCode::Num7,
            WinitKeyCode::Digit8 => KeyCode::Num8,
            WinitKeyCode::Digit9 => KeyCode::Num9,
            WinitKeyCode::Digit0 => KeyCode::Num0,

            WinitKeyCode::KeyA => KeyCode::A,
            WinitKeyCode::KeyB => KeyCode::B,
            WinitKeyCode::KeyC => KeyCode::C,
            WinitKeyCode::KeyD => KeyCode::D,
            WinitKeyCode::KeyE => KeyCode::E,
            WinitKeyCode::KeyF => KeyCode::F,
            WinitKeyCode::KeyG => KeyCode::G,
            WinitKeyCode::KeyH => KeyCode::H,
            WinitKeyCode::KeyI => KeyCode::I,
            WinitKeyCode::KeyJ => KeyCode::J,
            WinitKeyCode::KeyK => KeyCode::K,
            WinitKeyCode::KeyL => KeyCode::L,
            WinitKeyCode::KeyM => KeyCode::M,
            WinitKeyCode::KeyN => KeyCode::N,
            WinitKeyCode::KeyO => KeyCode::O,
            WinitKeyCode::KeyP => KeyCode::P,
            WinitKeyCode::KeyQ => KeyCode::Q,
            WinitKeyCode::KeyR => KeyCode::R,
            WinitKeyCode::KeyS => KeyCode::S,
            WinitKeyCode::KeyT => KeyCode::T,
            WinitKeyCode::KeyU => KeyCode::U,
            WinitKeyCode::KeyV => KeyCode::V,
            WinitKeyCode::KeyW => KeyCode::W,
            WinitKeyCode::KeyX => KeyCode::X,
            WinitKeyCode::KeyY => KeyCode::Y,
            WinitKeyCode::KeyZ => KeyCode::Z,

            WinitKeyCode::ArrowLeft => KeyCode::Left,
            WinitKeyCode::ArrowRight => KeyCode::Right,
            WinitKeyCode::ArrowUp => KeyCode::Up,
            WinitKeyCode::ArrowDown => KeyCode::Down,
            WinitKeyCode::Home => KeyCode::Home,
            WinitKeyCode::End => KeyCode::End,
            WinitKeyCode::PageUp => KeyCode::PageUp,
            WinitKeyCode::PageDown => KeyCode::PageDown,

            WinitKeyCode::Space => KeyCode::Space,
            WinitKeyCode::Enter => KeyCode::Enter,
            WinitKeyCode::Tab => KeyCode::Tab,
            WinitKeyCode::Backspace => KeyCode::Backspace,
            WinitKeyCode::Delete => KeyCode::Delete,
            WinitKeyCode::Insert => KeyCode::Insert,
            WinitKeyCode::Escape => KeyCode::Escape,
            WinitKeyCode::Pause => KeyCode::Pause,
            WinitKeyCode::PrintScreen => KeyCode::PrintScreen,

            WinitKeyCode::ShiftLeft => KeyCode::LeftShift,
            WinitKeyCode::ShiftRight => KeyCode::RightShift,
            WinitKeyCode::ControlLeft => KeyCode::LeftCtrl,
            WinitKeyCode::ControlRight => KeyCode::RightCtrl,
            WinitKeyCode::AltLeft => KeyCode::LeftAlt,
            WinitKeyCode::AltRight => KeyCode::RightAlt,
            WinitKeyCode::SuperLeft => KeyCode::LeftMeta,
            WinitKeyCode::SuperRight => KeyCode::RightMeta,
            WinitKeyCode::Meta => KeyCode::LeftMeta,

            WinitKeyCode::Numpad0 => KeyCode::NumPad0,
            WinitKeyCode::Numpad1 => KeyCode::NumPad1,
            WinitKeyCode::Numpad2 => KeyCode::NumPad2,
            WinitKeyCode::Numpad3 => KeyCode::NumPad3,
            WinitKeyCode::Numpad4 => KeyCode::NumPad4,
            WinitKeyCode::Numpad5 => KeyCode::NumPad5,
            WinitKeyCode::Numpad6 => KeyCode::NumPad6,
            WinitKeyCode::Numpad7 => KeyCode::NumPad7,
            WinitKeyCode::Numpad8 => KeyCode::NumPad8,
            WinitKeyCode::Numpad9 => KeyCode::NumPad9,
            WinitKeyCode::NumpadAdd => KeyCode::NumPadAdd,
            WinitKeyCode::NumpadSubtract => KeyCode::NumPadSubtract,
            WinitKeyCode::NumpadMultiply => KeyCode::NumPadMultiply,
            WinitKeyCode::NumpadDivide => KeyCode::NumPadDivide,
            WinitKeyCode::NumpadDecimal => KeyCode::NumPadDecimal,
            WinitKeyCode::NumpadEnter => KeyCode::NumPadEnter,

            WinitKeyCode::CapsLock => KeyCode::CapsLock,
            WinitKeyCode::NumLock => KeyCode::NumLock,
            WinitKeyCode::ScrollLock => KeyCode::ScrollLock,

            WinitKeyCode::Minus => KeyCode::Minus,
            WinitKeyCode::Equal => KeyCode::Plus,
            WinitKeyCode::BracketLeft => KeyCode::LeftBracket,
            WinitKeyCode::BracketRight => KeyCode::RightBracket,
            WinitKeyCode::Semicolon => KeyCode::Semicolon,
            WinitKeyCode::Quote => KeyCode::Quote,
            WinitKeyCode::Backquote => KeyCode::Grave,
            WinitKeyCode::Backslash => KeyCode::Backslash,
            WinitKeyCode::Slash => KeyCode::Slash,
            WinitKeyCode::Comma => KeyCode::Comma,
            WinitKeyCode::Period => KeyCode::Period,

            _ => KeyCode::Unknown,
        }
    }
}

fn map_winit_key_code(winit_key: WinitKeyCode, location: KeyLocation) -> KeyCode {
    match winit_key {
        WinitKeyCode::Meta => match location {
            KeyLocation::Right => KeyCode::RightMeta,
            KeyLocation::Left | KeyLocation::Standard | KeyLocation::Numpad => KeyCode::LeftMeta,
        },
        _ => KeyCode::from(winit_key),
    }
}

/// Key state information
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    /// Key is not pressed
    Released,
    /// Key was just pressed this frame
    JustPressed,
    /// Key is held down
    Pressed,
    /// Key was just released this frame
    JustReleased,
}

impl KeyState {
    /// Check if the key is currently down (pressed or just pressed)
    pub fn is_down(self) -> bool {
        matches!(self, KeyState::Pressed | KeyState::JustPressed)
    }

    /// Check if the key was just pressed this frame
    pub fn just_pressed(self) -> bool {
        matches!(self, KeyState::JustPressed)
    }

    /// Check if the key was just released this frame
    pub fn just_released(self) -> bool {
        matches!(self, KeyState::JustReleased)
    }
}

/// C++ `Keyboard::KEY_REPEAT_DELAY` — first repeat after 10 input frames.
pub const KEY_REPEAT_DELAY: u32 = 10;
/// Original sequence backdating offset (`sequence = frame - (DELAY + 2)`).
/// This makes the next frame eligible; the C++ two-frame comment is inaccurate.
pub const KEY_REPEAT_INTERVAL: u32 = 2;

/// Complete keyboard state tracking
#[derive(Debug)]
pub struct KeyboardState {
    /// Current state of all keys
    key_states: HashMap<KeyCode, KeyState>,
    /// Input frame when each held key last updated its repeat sequence
    key_sequences: HashMap<KeyCode, u32>,
    /// Current modifier key state
    modifiers: KeyModifiers,
    /// First-repeat delay in input frames (C++ KEY_REPEAT_DELAY = 10)
    repeat_delay_frames: u32,
    /// Sequence backdating offset beyond the delay (C++ 2)
    repeat_interval_frames: u32,
    /// Input frame counter incremented by `update_repeat`
    input_frame: u32,
    /// Last key that was pressed (for hotkey detection)
    last_key_pressed: Option<KeyCode>,
}

impl KeyboardState {
    /// Create a new keyboard state
    pub fn new() -> Self {
        Self {
            key_states: HashMap::new(),
            key_sequences: HashMap::new(),
            modifiers: KeyModifiers::empty(),
            repeat_delay_frames: KEY_REPEAT_DELAY,
            repeat_interval_frames: KEY_REPEAT_INTERVAL,
            input_frame: 0,
            last_key_pressed: None,
        }
    }

    /// Update key state from input
    pub fn update_key(&mut self, key: KeyCode, pressed: bool, _timestamp: Instant) {
        let current_state = self
            .key_states
            .get(&key)
            .copied()
            .unwrap_or(KeyState::Released);

        let new_state = match (current_state, pressed) {
            (KeyState::Released, true) | (KeyState::JustReleased, true) => {
                self.key_sequences.insert(key, self.input_frame);
                self.last_key_pressed = Some(key);
                KeyState::JustPressed
            }
            (KeyState::JustPressed, true) | (KeyState::Pressed, true) => KeyState::Pressed,
            (KeyState::Pressed, false) | (KeyState::JustPressed, false) => {
                self.key_sequences.remove(&key);
                KeyState::JustReleased
            }
            (KeyState::Released, false) | (KeyState::JustReleased, false) => KeyState::Released,
        };

        self.key_states.insert(key, new_state);

        // Update modifier keys
        self.update_modifiers(key, pressed);
    }

    /// Update modifier key state
    fn update_modifiers(&mut self, key: KeyCode, pressed: bool) {
        match key {
            KeyCode::LeftShift | KeyCode::RightShift => {
                if pressed {
                    self.modifiers.insert(KeyModifiers::SHIFT);
                } else if !self.is_key_down(KeyCode::LeftShift)
                    && !self.is_key_down(KeyCode::RightShift)
                {
                    self.modifiers.remove(KeyModifiers::SHIFT);
                }
            }
            KeyCode::LeftCtrl | KeyCode::RightCtrl => {
                if pressed {
                    self.modifiers.insert(KeyModifiers::CTRL);
                } else if !self.is_key_down(KeyCode::LeftCtrl)
                    && !self.is_key_down(KeyCode::RightCtrl)
                {
                    self.modifiers.remove(KeyModifiers::CTRL);
                }
            }
            KeyCode::LeftAlt | KeyCode::RightAlt => {
                if pressed {
                    self.modifiers.insert(KeyModifiers::ALT);
                } else if !self.is_key_down(KeyCode::LeftAlt)
                    && !self.is_key_down(KeyCode::RightAlt)
                {
                    self.modifiers.remove(KeyModifiers::ALT);
                }
            }
            KeyCode::LeftMeta | KeyCode::RightMeta => {
                if pressed {
                    self.modifiers.insert(KeyModifiers::META);
                } else if !self.is_key_down(KeyCode::LeftMeta)
                    && !self.is_key_down(KeyCode::RightMeta)
                {
                    self.modifiers.remove(KeyModifiers::META);
                }
            }
            _ => {}
        }
    }

    /// Get the state of a specific key
    pub fn key_state(&self, key: KeyCode) -> KeyState {
        self.key_states
            .get(&key)
            .copied()
            .unwrap_or(KeyState::Released)
    }

    /// Check if a key is currently down
    pub fn is_key_down(&self, key: KeyCode) -> bool {
        self.key_state(key).is_down()
    }

    /// Check if a key was just pressed this frame
    pub fn is_key_just_pressed(&self, key: KeyCode) -> bool {
        self.key_state(key).just_pressed()
    }

    /// Get current modifier key state
    pub fn modifiers(&self) -> KeyModifiers {
        self.modifiers
    }

    /// Get the last key that was pressed (for hotkey detection)
    pub fn get_last_key_pressed(&self) -> Option<KeyCode> {
        self.last_key_pressed
    }

    /// Check if CTRL key is currently pressed
    pub fn is_ctrl_pressed(&self) -> bool {
        self.modifiers.contains(KeyModifiers::CTRL)
    }

    /// Check if SHIFT key is currently pressed
    pub fn is_shift_pressed(&self) -> bool {
        self.modifiers.contains(KeyModifiers::SHIFT)
    }

    /// Update key repeat handling.
    ///
    /// C++ `Keyboard::checkKeyRepeat`: first fire when
    /// `(inputFrame - sequence) > KEY_REPEAT_DELAY` (10), then the repeating
    /// key's sequence is set to `inputFrame - (DELAY + 2)` so the next fire
    /// is the very next frame. Only one key repeats per input frame, selected
    /// in original numeric scan-code order, independent of map insertion order.
    pub fn update_repeat(&mut self, _now: Instant) -> Vec<KeyCode> {
        self.input_frame = self.input_frame.wrapping_add(1);

        let candidate = self
            .key_sequences
            .iter()
            .filter(|(key, sequence)| {
                self.is_key_down(**key)
                    && self.input_frame.wrapping_sub(**sequence) > self.repeat_delay_frames
            })
            .filter_map(|(&key, _)| key.repeat_scan_code().map(|scan| (scan, key)))
            .min_by_key(|(scan, _)| *scan)
            .map(|(_, key)| key);

        let Some(key) = candidate else {
            return Vec::new();
        };

        let now = self.input_frame;
        for sequence in self.key_sequences.values_mut() {
            *sequence = now;
        }
        self.key_sequences.insert(
            key,
            now.wrapping_sub(
                self.repeat_delay_frames
                    .saturating_add(self.repeat_interval_frames),
            ),
        );
        vec![key]
    }

    /// Update state for next frame (convert Just* states to stable states)
    pub fn update_frame(&mut self) {
        for state in self.key_states.values_mut() {
            match *state {
                KeyState::JustPressed => *state = KeyState::Pressed,
                KeyState::JustReleased => *state = KeyState::Released,
                _ => {}
            }
        }
    }

    /// Get all currently pressed keys
    pub fn pressed_keys(&self) -> Vec<KeyCode> {
        self.key_states
            .iter()
            .filter(|(_, state)| state.is_down())
            .map(|(&key, _)| key)
            .collect()
    }

    /// Reset all key states
    pub fn reset(&mut self) {
        self.key_states.clear();
        self.key_sequences.clear();
        self.modifiers = KeyModifiers::empty();
        self.last_key_pressed = None;
        self.input_frame = 0;
    }
}

impl Default for KeyboardState {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Key name translation — matches C++ Keyboard::initKeyNames / getPrintableKey
// ---------------------------------------------------------------------------

/// Keyboard input handler
pub struct Keyboard {
    /// Current keyboard state
    state: KeyboardState,
    /// Input statistics
    stats: InputStats,
    /// Whether keyboard input is enabled
    enabled: bool,
    /// Text input buffer for character input
    text_input: String,
}

impl Keyboard {
    /// Create a new keyboard handler
    pub fn new() -> Self {
        Self {
            state: KeyboardState::new(),
            stats: InputStats::default(),
            enabled: true,
            text_input: String::new(),
        }
    }

    /// Enable or disable keyboard input
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.state.reset();
            self.text_input.clear();
        }
    }

    /// Check if keyboard input is enabled
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Process a winit keyboard event
    pub fn handle_key_event(&mut self, event: &KeyEvent, timestamp: Instant) -> Vec<KeyCode> {
        if !self.enabled {
            return Vec::new();
        }

        self.stats.keyboard_events += 1;
        self.stats.events_processed += 1;

        let mut events = Vec::new();

        if let PhysicalKey::Code(winit_key) = event.physical_key {
            let key = map_winit_key_code(winit_key, event.location);
            let pressed = event.state == ElementState::Pressed;

            // Update key state
            let old_state = self.state.key_state(key);
            self.state.update_key(key, pressed, timestamp);
            let new_state = self.state.key_state(key);

            // Generate events for state changes
            if old_state != new_state {
                events.push(key);
            }
        }

        events
    }

    /// Key residual from Main OS without crossing winit KeyEvent version boundaries.
    pub fn handle_key_simple(&mut self, key: KeyCode, pressed: bool) -> bool {
        if !self.enabled {
            return false;
        }
        self.stats.keyboard_events = self.stats.keyboard_events.saturating_add(1);
        self.stats.events_processed = self.stats.events_processed.saturating_add(1);
        self.state
            .update_key(key, pressed, crate::ClientInstant::now());
        true
    }

    /// Process text input
    pub fn handle_text_input(&mut self, text: &str) {
        if !self.enabled {
            return;
        }

        self.text_input.push_str(text);
        self.stats.keyboard_events += 1;
        self.stats.events_processed += 1;
    }

    /// Get current keyboard state
    pub fn state(&self) -> &KeyboardState {
        &self.state
    }

    /// Get mutable keyboard state
    pub fn state_mut(&mut self) -> &mut KeyboardState {
        &mut self.state
    }

    /// Clear held keys at a focus transition without restarting repeat time.
    /// C++ Keyboard::resetKeys preserves m_inputFrame; subsystem reset is a
    /// separate lifecycle operation. Caps-lock/platform layout parity is
    /// tracked separately from these held-key modifiers.
    pub fn reset_pressed_keys(&mut self) {
        self.state.key_states.clear();
        self.state.key_sequences.clear();
        self.state.modifiers = KeyModifiers::empty();
        self.state.last_key_pressed = None;
    }

    /// Update keyboard state for current frame
    pub fn update(&mut self) -> Vec<KeyCode> {
        if !self.enabled {
            return Vec::new();
        }

        // Handle key repeat
        let repeated_keys = self.state.update_repeat(Instant::now());

        // Update frame state
        self.state.update_frame();

        repeated_keys
    }

    /// Get input statistics
    pub fn stats(&self) -> &InputStats {
        &self.stats
    }

    /// Reset input statistics
    pub fn reset_stats(&mut self) {
        self.stats.reset();
    }

}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for Keyboard {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Initializing Keyboard subsystem");
        self.enabled = true;
        self.stats.reset();
        // C++ Keyboard::init (Keyboard.cpp:686-696) starts the input clock.
        self.state.input_frame = 0;
        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Resetting Keyboard subsystem");
        // C++ Keyboard::reset (Keyboard.cpp:700-704) is intentionally empty.
        // Held-key clearing belongs to reset_pressed_keys/resetKeys.
        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.update();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_uses_original_scan_order_then_rearms_remaining_key() {
        crate::test_support::ensure_ambient_host();
        for keys in [[KeyCode::A, KeyCode::Q], [KeyCode::Q, KeyCode::A]] {
            let mut keyboard = Keyboard::new();
            for key in keys {
                keyboard.handle_key_simple(key, true);
            }
            for _ in 0..10 {
                assert!(keyboard.update().is_empty());
            }
            // DIK_Q (0x10) precedes DIK_A (0x1e), unlike enum order.
            assert_eq!(keyboard.update(), vec![KeyCode::Q]);
            assert_eq!(keyboard.update(), vec![KeyCode::Q]);
            keyboard.handle_key_simple(KeyCode::Q, false);
            for _ in 0..10 {
                assert!(keyboard.update().is_empty());
            }
            assert_eq!(keyboard.update(), vec![KeyCode::A]);
        }
    }

    #[test]
    fn repeat_delay_survives_input_frame_wraparound() {
        crate::test_support::ensure_ambient_host();
        let mut keyboard = Keyboard::new();
        keyboard.state.input_frame = u32::MAX - 5;
        keyboard.handle_key_simple(KeyCode::NumPadEnter, true);
        for _ in 0..10 {
            assert!(keyboard.update().is_empty());
        }
        assert_eq!(keyboard.update(), vec![KeyCode::NumPadEnter]);
        assert_eq!(keyboard.state.input_frame, 5);
        assert_eq!(keyboard.update(), vec![KeyCode::NumPadEnter]);
    }

    #[test]
    fn focus_reset_clears_only_owned_keys_and_preserves_input_clock() {
        crate::test_support::ensure_ambient_host();
        let mut first = crate::core::subsystems::create_keyboard();
        let mut second = crate::core::subsystems::create_keyboard();
        first.handle_key_simple(KeyCode::LeftCtrl, true);
        first.handle_key_simple(KeyCode::A, true);
        second.handle_key_simple(KeyCode::RightShift, true);
        for _ in 0..5 {
            first.update();
        }
        assert!(!second.state().is_key_down(KeyCode::A));
        first.reset_pressed_keys();
        assert!(first.state().pressed_keys().is_empty());
        assert!(first.state().modifiers().is_empty());
        assert_eq!(first.state.input_frame, 5);
        assert!(second.state().is_key_down(KeyCode::RightShift));
        assert!(second.state().modifiers().contains(KeyModifiers::SHIFT));
        for _ in 0..20 {
            assert!(first.update().is_empty());
        }
        assert_eq!(first.state.input_frame, 25);
    }

    #[test]
    fn test_modifier_tracking() {
        crate::test_support::ensure_ambient_host();
        let mut state = KeyboardState::new();
        let now = Instant::now();

        // Test Ctrl key
        state.update_key(KeyCode::LeftCtrl, true, now);
        assert!(state.modifiers().contains(KeyModifiers::CTRL));

        state.update_key(KeyCode::LeftCtrl, false, now);
        assert!(!state.modifiers().contains(KeyModifiers::CTRL));

        // Test both shift keys
        state.update_key(KeyCode::LeftShift, true, now);
        assert!(state.modifiers().contains(KeyModifiers::SHIFT));

        state.update_key(KeyCode::RightShift, true, now);
        assert!(state.modifiers().contains(KeyModifiers::SHIFT));

        state.update_key(KeyCode::LeftShift, false, now);
        assert!(state.modifiers().contains(KeyModifiers::SHIFT)); // Right shift still down

        state.update_key(KeyCode::RightShift, false, now);
        assert!(!state.modifiers().contains(KeyModifiers::SHIFT)); // Both released
    }

    #[test]
    fn test_keyboard_creation() {
        crate::test_support::ensure_ambient_host();
        let keyboard = Keyboard::new();
        assert!(keyboard.is_enabled());
        assert_eq!(keyboard.state().pressed_keys().len(), 0);
    }

    #[test]
    fn test_keyboard_enable_disable() {
        crate::test_support::ensure_ambient_host();
        let mut keyboard = Keyboard::new();

        keyboard.set_enabled(false);
        assert!(!keyboard.is_enabled());

        keyboard.set_enabled(true);
        assert!(keyboard.is_enabled());
    }

    #[test]
    fn test_keycode_conversion() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(KeyCode::from(WinitKeyCode::KeyA), KeyCode::A);
        assert_eq!(KeyCode::from(WinitKeyCode::F1), KeyCode::F1);
        assert_eq!(KeyCode::from(WinitKeyCode::Space), KeyCode::Space);
        assert_eq!(KeyCode::from(WinitKeyCode::Escape), KeyCode::Escape);
    }

    #[test]
    fn test_meta_key_location_mapping() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            map_winit_key_code(WinitKeyCode::Meta, KeyLocation::Left),
            KeyCode::LeftMeta
        );
        assert_eq!(
            map_winit_key_code(WinitKeyCode::Meta, KeyLocation::Right),
            KeyCode::RightMeta
        );
        assert_eq!(
            map_winit_key_code(WinitKeyCode::Meta, KeyLocation::Standard),
            KeyCode::LeftMeta
        );
    }

}
