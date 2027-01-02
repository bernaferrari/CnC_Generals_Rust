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

