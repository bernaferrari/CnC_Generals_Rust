//! # Input Events Module
//!
//! Unified input event system that combines keyboard, mouse, gamepad,
//! and other input types into a single event stream.

use super::{
    GamepadAxis, GamepadButton, GamepadId, KeyCode, KeyModifiers, MouseButton, TouchInput,
};
use crate::ClientInstant as Instant;

/// Input event types for unified input handling
#[derive(Debug, Clone)]
pub enum InputEvent {
    // Keyboard events
    KeyPressed {
        key: KeyCode,
        modifiers: KeyModifiers,
        timestamp: Instant,
    },
    KeyReleased {
        key: KeyCode,
        modifiers: KeyModifiers,
        timestamp: Instant,
    },
    KeyRepeat {
        key: KeyCode,
        modifiers: KeyModifiers,
        timestamp: Instant,
    },
    TextInput {
        text: String,
        timestamp: Instant,
    },

    // Mouse events
    MouseMoved {
        x: f32,
        y: f32,
        delta_x: f32,
        delta_y: f32,
        timestamp: Instant,
    },
    MouseButtonPressed {
        button: MouseButton,
        x: f32,
        y: f32,
        click_count: u32,
        timestamp: Instant,
    },
    MouseButtonReleased {
        button: MouseButton,
        x: f32,
        y: f32,
        timestamp: Instant,
    },
    MouseWheel {
        delta_x: f32,
        delta_y: f32,
        timestamp: Instant,
    },
    MouseEntered {
        timestamp: Instant,
    },
    MouseLeft {
        timestamp: Instant,
    },

    // Gamepad events
    GamepadConnected {
        gamepad_id: GamepadId,
        name: String,
        timestamp: Instant,
    },
    GamepadDisconnected {
        gamepad_id: GamepadId,
        timestamp: Instant,
    },
    GamepadButtonPressed {
        gamepad_id: GamepadId,
        button: GamepadButton,
        timestamp: Instant,
    },
    GamepadButtonReleased {
        gamepad_id: GamepadId,
        button: GamepadButton,
        timestamp: Instant,
    },
    GamepadAxisChanged {
        gamepad_id: GamepadId,
        axis: GamepadAxis,
        value: f32,
        timestamp: Instant,
    },

    // Touch events (mobile platforms)
    TouchStart {
        touch: TouchInput,
        timestamp: Instant,
    },
    TouchMove {
        touch: TouchInput,
        timestamp: Instant,
    },
    TouchEnd {
        touch: TouchInput,
        timestamp: Instant,
    },
    TouchCancel {
        touch: TouchInput,
        timestamp: Instant,
    },

    // Window/system events
    WindowResized {
        width: u32,
        height: u32,
        timestamp: Instant,
    },
    WindowFocusGained {
        timestamp: Instant,
    },
    WindowFocusLost {
        timestamp: Instant,
    },
    WindowClosed {
        timestamp: Instant,
    },

    // Custom/application events
    Custom {
        event_type: String,
        data: Vec<u8>,
        timestamp: Instant,
    },
}

impl InputEvent {
    /// Get the timestamp of this event
    pub fn timestamp(&self) -> Instant {
        match self {
            InputEvent::KeyPressed { timestamp, .. }
            | InputEvent::KeyReleased { timestamp, .. }
            | InputEvent::KeyRepeat { timestamp, .. }
            | InputEvent::TextInput { timestamp, .. }
            | InputEvent::MouseMoved { timestamp, .. }
            | InputEvent::MouseButtonPressed { timestamp, .. }
            | InputEvent::MouseButtonReleased { timestamp, .. }
            | InputEvent::MouseWheel { timestamp, .. }
            | InputEvent::MouseEntered { timestamp, .. }
            | InputEvent::MouseLeft { timestamp, .. }
            | InputEvent::GamepadConnected { timestamp, .. }
            | InputEvent::GamepadDisconnected { timestamp, .. }
            | InputEvent::GamepadButtonPressed { timestamp, .. }
            | InputEvent::GamepadButtonReleased { timestamp, .. }
            | InputEvent::GamepadAxisChanged { timestamp, .. }
            | InputEvent::TouchStart { timestamp, .. }
            | InputEvent::TouchMove { timestamp, .. }
            | InputEvent::TouchEnd { timestamp, .. }
            | InputEvent::TouchCancel { timestamp, .. }
            | InputEvent::WindowResized { timestamp, .. }
            | InputEvent::WindowFocusGained { timestamp, .. }
            | InputEvent::WindowFocusLost { timestamp, .. }
            | InputEvent::WindowClosed { timestamp, .. }
            | InputEvent::Custom { timestamp, .. } => *timestamp,
        }
    }

    /// Get the event type as a string
    pub fn event_type(&self) -> InputEventType {
        match self {
            InputEvent::KeyPressed { .. } => InputEventType::KeyPressed,
            InputEvent::KeyReleased { .. } => InputEventType::KeyReleased,
            InputEvent::KeyRepeat { .. } => InputEventType::KeyRepeat,
            InputEvent::TextInput { .. } => InputEventType::TextInput,
            InputEvent::MouseMoved { .. } => InputEventType::MouseMoved,
            InputEvent::MouseButtonPressed { .. } => InputEventType::MouseButtonPressed,
            InputEvent::MouseButtonReleased { .. } => InputEventType::MouseButtonReleased,
            InputEvent::MouseWheel { .. } => InputEventType::MouseWheel,
            InputEvent::MouseEntered { .. } => InputEventType::MouseEntered,
            InputEvent::MouseLeft { .. } => InputEventType::MouseLeft,
            InputEvent::GamepadConnected { .. } => InputEventType::GamepadConnected,
            InputEvent::GamepadDisconnected { .. } => InputEventType::GamepadDisconnected,
            InputEvent::GamepadButtonPressed { .. } => InputEventType::GamepadButtonPressed,
            InputEvent::GamepadButtonReleased { .. } => InputEventType::GamepadButtonReleased,
            InputEvent::GamepadAxisChanged { .. } => InputEventType::GamepadAxisChanged,
            InputEvent::TouchStart { .. } => InputEventType::TouchStart,
            InputEvent::TouchMove { .. } => InputEventType::TouchMove,
            InputEvent::TouchEnd { .. } => InputEventType::TouchEnd,
            InputEvent::TouchCancel { .. } => InputEventType::TouchCancel,
            InputEvent::WindowResized { .. } => InputEventType::WindowResized,
            InputEvent::WindowFocusGained { .. } => InputEventType::WindowFocusGained,
            InputEvent::WindowFocusLost { .. } => InputEventType::WindowFocusLost,
            InputEvent::WindowClosed { .. } => InputEventType::WindowClosed,
            InputEvent::Custom { .. } => InputEventType::Custom,
        }
    }

}

/// Enumeration of input event types for filtering and categorization
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputEventType {
    // Keyboard
    KeyPressed,
    KeyReleased,
    KeyRepeat,
    TextInput,

    // Mouse
    MouseMoved,
    MouseButtonPressed,
    MouseButtonReleased,
    MouseWheel,
    MouseEntered,
    MouseLeft,

    // Gamepad
    GamepadConnected,
    GamepadDisconnected,
    GamepadButtonPressed,
    GamepadButtonReleased,
    GamepadAxisChanged,

    // Touch
    TouchStart,
    TouchMove,
    TouchEnd,
    TouchCancel,

    // Window
    WindowResized,
    WindowFocusGained,
    WindowFocusLost,
    WindowClosed,

    // Custom
    Custom,
}

impl std::fmt::Display for InputEventType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            InputEventType::KeyPressed => "KeyPressed",
            InputEventType::KeyReleased => "KeyReleased",
            InputEventType::KeyRepeat => "KeyRepeat",
            InputEventType::TextInput => "TextInput",
            InputEventType::MouseMoved => "MouseMoved",
            InputEventType::MouseButtonPressed => "MouseButtonPressed",
            InputEventType::MouseButtonReleased => "MouseButtonReleased",
            InputEventType::MouseWheel => "MouseWheel",
            InputEventType::MouseEntered => "MouseEntered",
            InputEventType::MouseLeft => "MouseLeft",
            InputEventType::GamepadConnected => "GamepadConnected",
            InputEventType::GamepadDisconnected => "GamepadDisconnected",
            InputEventType::GamepadButtonPressed => "GamepadButtonPressed",
            InputEventType::GamepadButtonReleased => "GamepadButtonReleased",
            InputEventType::GamepadAxisChanged => "GamepadAxisChanged",
            InputEventType::TouchStart => "TouchStart",
            InputEventType::TouchMove => "TouchMove",
            InputEventType::TouchEnd => "TouchEnd",
            InputEventType::TouchCancel => "TouchCancel",
            InputEventType::WindowResized => "WindowResized",
            InputEventType::WindowFocusGained => "WindowFocusGained",
            InputEventType::WindowFocusLost => "WindowFocusLost",
            InputEventType::WindowClosed => "WindowClosed",
            InputEventType::Custom => "Custom",
        };
        write!(f, "{}", name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_event_type_display() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(InputEventType::KeyPressed.to_string(), "KeyPressed");
        assert_eq!(InputEventType::MouseMoved.to_string(), "MouseMoved");
        assert_eq!(
            InputEventType::GamepadConnected.to_string(),
            "GamepadConnected"
        );
    }

}
