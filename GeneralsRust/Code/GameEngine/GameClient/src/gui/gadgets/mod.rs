//! Gadget UI Control System
//!
//! This module provides the foundation for GUI gadgets in the Command & Conquer Generals
//! game client. It includes reusable UI components with consistent behavior, theming,
//! and state management.
//!
//! # Core Components
//!
//! - **Gadget Trait**: Base trait for all UI controls providing common functionality
//! - **PushButton**: Interactive buttons with click handling and visual states
//! - **StaticText**: Text display with formatting and alignment options
//! - **TextEntry**: Text input fields with validation and keyboard navigation
//! - **Slider**: Range controls for numeric value selection
//!
//! # Features
//!
//! - Consistent event handling and callback system
//! - Theming support with enabled/disabled/highlighted states
//! - Focus management and keyboard navigation
//! - Input validation and filtering
//! - Comprehensive documentation and examples

pub mod button;
pub mod checkbox;
pub mod combobox;
pub mod gadget_check_box;
pub mod gadget_combo_box;
pub mod gadget_horizontal_slider;
pub mod gadget_list_box;
pub mod gadget_progress_bar;
pub mod gadget_push_button;
pub mod gadget_radio_button;
pub mod gadget_static_text;
pub mod gadget_tab_control;
pub mod gadget_text_entry;
pub mod gadget_vertical_slider;
pub mod listbox;
pub mod progressbar;
pub mod radiobutton;
pub mod slider;
pub mod tabcontrol;
pub mod text;

pub use button::{
    ButtonAudioHook, ButtonCallback, ButtonStyle, ClockMode, PushButton, PushButtonRenderCommand,
};
pub use checkbox::{CheckBox, CheckBoxCallback, CheckBoxConfig, CheckBoxRenderCommand, CheckBoxStyle};
pub use combobox::{ComboBox, ComboBoxCallback, ComboBoxItem, ComboBoxRenderCommand};
pub use listbox::{
    ListBox, ListBoxAddEntry, ListBoxCallback, ListBoxItem, ListBoxItemData, ListBoxRenderCommand,
    ListBoxRightClick, ListBoxSelection, ListBoxTextAndColor, SelectionMode,
};
pub use progressbar::{
    ProgressBar, ProgressBarConfig, ProgressBarOrientation,
    ProgressBarRenderCommand, ProgressBarStyle,
};
pub use radiobutton::{RadioButton, RadioButtonCallback, RadioButtonGroup, RadioButtonRenderCommand};
pub use slider::{
    HorizontalSlider, SliderCallback, SliderConfig, SliderOrientation, SliderRenderCommand,
    SliderStyle, VerticalSlider,
};
pub use tabcontrol::{Tab, TabCallback, TabControl, TabControlData, TabControlRenderCommand};
pub use text::{
    StaticText, TextAlignment, TextConfig, TextEntry, TextEntryCallback, TextRenderCommand,
    ValidationMode, VerticalAlignment,
};

use std::collections::HashMap;
use std::fmt;

/// Unique identifier for gadget instances
pub type GadgetId = u32;

/// Screen coordinates and dimensions
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    /// Create a new rectangle
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Check if a point is within this rectangle
    pub fn contains_point(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && x < self.x + self.width as i32
            && y >= self.y
            && y < self.y + self.height as i32
    }

    /// Get the center point of the rectangle
    pub fn center(&self) -> (i32, i32) {
        (
            self.x + (self.width / 2) as i32,
            self.y + (self.height / 2) as i32,
        )
    }
}

/// Color representation using RGBA components
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// Create a new color from RGB components (full opacity)
    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Create a new color from RGBA components
    pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Create a darker version of this color
    pub fn darken(&self, amount: u8) -> Self {
        Self {
            r: self.r.saturating_sub(amount),
            g: self.g.saturating_sub(amount),
            b: self.b.saturating_sub(amount),
            a: self.a,
        }
    }

    /// Create a lighter version of this color
    pub fn lighten(&self, amount: u8) -> Self {
        Self {
            r: self.r.saturating_add(amount),
            g: self.g.saturating_add(amount),
            b: self.b.saturating_add(amount),
            a: self.a,
        }
    }

    /// Common color constants
    pub const BLACK: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Color = Color {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const GREEN: Color = Color {
        r: 0,
        g: 255,
        b: 0,
        a: 255,
    };
    pub const BLUE: Color = Color {
        r: 0,
        g: 0,
        b: 255,
        a: 255,
    };
    pub const TRANSPARENT: Color = Color {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
}

/// Visual state of a gadget
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GadgetState {
    /// Normal state
    Normal,
    /// Mouse is hovering over the gadget
    Hovered,
    /// Gadget is pressed/selected
    Pressed,
    /// Gadget is disabled
    Disabled,
    /// Gadget has keyboard focus
    Focused,
}

/// Mouse button identifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Key codes for keyboard input
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Tab,
    Enter,
    Escape,
    Space,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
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
    Num0,
    Num1,
    Num2,
    Num3,
    Num4,
    Num5,
    Num6,
    Num7,
    Num8,
    Num9,
    /// Character input (for text entry)
    Char(char),
}

/// Keyboard modifier keys
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl KeyModifiers {
    pub fn none() -> Self {
        Self {
            shift: false,
            ctrl: false,
            alt: false,
        }
    }
}

/// Input events that gadgets can receive
#[derive(Debug, Clone)]
pub enum InputEvent {
    /// Mouse moved to position (x, y)
    MouseMove { x: i32, y: i32 },
    /// Mouse button pressed
    MouseDown { x: i32, y: i32, button: MouseButton },
    /// Mouse button released
    MouseUp { x: i32, y: i32, button: MouseButton },
    /// Mouse entered gadget area
    MouseEnter { x: i32, y: i32 },
    /// Mouse left gadget area
    MouseLeave { x: i32, y: i32 },
    /// Mouse dragged while button is pressed
    MouseDrag { x: i32, y: i32, button: MouseButton },
    /// Mouse wheel over (x, y). Negative `delta` is C++ `GWM_WHEEL_DOWN`.
    MouseWheel { x: i32, y: i32, delta: i32 },
    /// Key pressed
    KeyDown {
        key: KeyCode,
        modifiers: KeyModifiers,
    },
    /// Key released
    KeyUp {
        key: KeyCode,
        modifiers: KeyModifiers,
    },
    /// Focus gained
    FocusGained,
    /// Focus lost
    FocusLost,
    /// Text input for text entry fields
    TextInput { text: String },
}

/// Messages that gadgets can send to their owners
#[derive(Debug, Clone)]
pub enum GadgetMessage {
    /// Gadget was clicked
    Clicked {
        gadget_id: GadgetId,
    },
    /// Gadget was right-clicked
    RightClicked {
        gadget_id: GadgetId,
    },
    /// Gadget value changed (for sliders, text fields, etc.)
    ValueChanged {
        gadget_id: GadgetId,
        value: GadgetValue,
    },
    /// Text entry editing completed
    EditingComplete {
        gadget_id: GadgetId,
        text: String,
    },
    /// Focus changed
    FocusChanged {
        gadget_id: GadgetId,
        has_focus: bool,
    },
    /// Mouse entered/left gadget
    MouseEnter {
        gadget_id: GadgetId,
    },
    MouseLeave {
        gadget_id: GadgetId,
    },
    /// Left mouse drag over gadget
    LeftDrag {
        gadget_id: GadgetId,
    },
    /// Generic message with custom data
    Custom {
        gadget_id: GadgetId,
        data: String,
    },
}

/// Values that gadgets can hold
#[derive(Debug, Clone)]
pub enum GadgetValue {
    Integer(i32),
    Float(f32),
    String(String),
    Boolean(bool),
}

impl fmt::Display for GadgetValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GadgetValue::Integer(v) => write!(f, "{}", v),
            GadgetValue::Float(v) => write!(f, "{}", v),
            GadgetValue::String(v) => write!(f, "{}", v),
            GadgetValue::Boolean(v) => write!(f, "{}", v),
        }
    }
}

/// Theme configuration for gadget appearance
#[derive(Debug, Clone)]
pub struct GadgetTheme {
    /// Colors for different states
    pub normal_color: Color,
    pub hovered_color: Color,
    pub pressed_color: Color,
    pub disabled_color: Color,
    pub focused_color: Color,

    /// Border colors
    pub border_color: Color,
    pub border_width: u32,

    /// Text colors
    pub text_color: Color,
    pub disabled_text_color: Color,

    /// Font information (simplified)
    pub font_size: u32,
}

impl Default for GadgetTheme {
    fn default() -> Self {
        Self {
            normal_color: Color::rgb(200, 200, 200),
            hovered_color: Color::rgb(220, 220, 220),
            pressed_color: Color::rgb(160, 160, 160),
            disabled_color: Color::rgb(128, 128, 128),
            focused_color: Color::rgb(180, 200, 255),
            border_color: Color::rgb(64, 64, 64),
            border_width: 1,
            text_color: Color::BLACK,
            disabled_text_color: Color::rgb(96, 96, 96),
            font_size: 12,
        }
    }
}

/// Tab navigation direction
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabDirection {
    Forward,
    Backward,
}

/// Base trait that all gadgets must implement
pub trait Gadget {
    /// Get the unique identifier for this gadget
    fn id(&self) -> GadgetId;

    /// Get the gadget's bounding rectangle
    fn bounds(&self) -> Rect;

    /// Set the gadget's position
    fn set_position(&mut self, x: i32, y: i32);

    /// Set the gadget's size
    fn set_size(&mut self, width: u32, height: u32);

    /// Get the gadget's current state
    fn state(&self) -> GadgetState;

    /// Check if the gadget is enabled
    fn is_enabled(&self) -> bool;

    /// Enable or disable the gadget
    fn set_enabled(&mut self, enabled: bool);

    /// Check if the gadget is visible
    fn is_visible(&self) -> bool;

    /// Show or hide the gadget
    fn set_visible(&mut self, visible: bool);

    /// Check if the gadget can receive focus
    fn can_focus(&self) -> bool;

    /// Check if the gadget has focus
    fn has_focus(&self) -> bool;

    /// Set focus state
    fn set_focus(&mut self, focused: bool);

    /// Handle input events
    fn handle_input(&mut self, event: &InputEvent) -> Vec<GadgetMessage>;

    /// The GUI feedback sound the last input asked for (C++ gadgets call
    /// `TheAudio->addAudioEvent`); the window layer plays it in its client's
    /// engine.
    fn take_gui_sound(&mut self) -> Option<&'static str> {
        None
    }

    /// Update gadget state (called each frame)
    fn update(&mut self, delta_time: f32);

    /// Render the gadget.
    fn render(&self, theme: &GadgetTheme);

    /// Get tooltip text if any
    fn tooltip(&self) -> Option<&str> {
        None
    }

    /// Handle tab navigation
    #[allow(unused_variables)]
    fn handle_tab(&mut self, direction: TabDirection) -> bool {
        false // Default: doesn't handle tab navigation
    }
}

/// C++ `GetDoubleClickTime()` (`GadgetListBox.cpp:43`). Cached like the retail static.
pub fn os_double_click_time_ms() -> u64 {
    static CACHED: std::sync::LazyLock<u64> = std::sync::LazyLock::new(|| {
        if cfg!(all(target_os = "macos", not(feature = "cocoa"))) {
            return 500;
        }
        // The list box clamps a zero Win32 interval to one millisecond.
        let fallback = if cfg!(windows) { 1 } else { 500 };
        game_engine::common::system::mouse::double_click_time_ms()
            .filter(|&ms| ms > 0)
            .unwrap_or(fallback)
    });
    *CACHED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rect_contains_point() {
        crate::test_support::ensure_ambient_host();
        let rect = Rect::new(10, 20, 100, 50);

        assert!(rect.contains_point(10, 20)); // Top-left corner
        assert!(rect.contains_point(50, 40)); // Center
        assert!(rect.contains_point(109, 69)); // Bottom-right inside

        assert!(!rect.contains_point(9, 20)); // Left of rect
        assert!(!rect.contains_point(110, 40)); // Right of rect
        assert!(!rect.contains_point(50, 19)); // Above rect
        assert!(!rect.contains_point(50, 70)); // Below rect
    }

    #[test]
    fn test_color_operations() {
        crate::test_support::ensure_ambient_host();
        let color = Color::rgb(100, 150, 200);

        let darker = color.darken(20);
        assert_eq!(darker.r, 80);
        assert_eq!(darker.g, 130);
        assert_eq!(darker.b, 180);

        let lighter = color.lighten(20);
        assert_eq!(lighter.r, 120);
        assert_eq!(lighter.g, 170);
        assert_eq!(lighter.b, 220);
    }

}
