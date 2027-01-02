//! Plain values shared by the text renderer, the HUD and native pages.

/// Text alignment options
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlignment {
    Left,
    Center,
    Right,
}

/// Vertical alignment options
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlignment {
    Top,
    Center,
    Bottom,
}

/// Input validation modes for text entry
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ValidationMode {
    /// Accept all characters
    None,
    /// Only numeric characters (0-9)
    NumericOnly,
    /// Only alphanumeric characters (a-z, A-Z, 0-9)
    AlphanumericOnly,
    /// Only ASCII characters
    AsciiOnly,
}

impl ValidationMode {
    pub fn accepts(self, ch: char) -> bool {
        match self {
            Self::None => true,
            Self::NumericOnly => ch.is_ascii_digit(),
            Self::AlphanumericOnly => ch.is_alphanumeric(),
            Self::AsciiOnly => ch.is_ascii(),
        }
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

/// Packed ARGB colour.
pub type Color = u32;

/// Game font descriptor used for font resolution via the font library.
#[derive(Debug, Clone)]
pub struct GameFont {
    pub name: String,
    pub size: i32,
    pub bold: bool,
}

impl GameFont {
    pub(crate) fn to_font_desc(&self) -> crate::gui::font::FontDesc {
        crate::gui::font::FontDesc::new(&self.name, self.size, self.bold)
    }
}

