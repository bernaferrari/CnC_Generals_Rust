// Port of GeneralsMD/Code/GameEngine/Source/GameClient/GUI/GameFont.cpp
// and GeneralsMD/Code/GameEngine/Include/GameClient/GameFont.h
//
// C++ had:
//   class GameFont  — lightweight font record (name, pointSize, height, bold, fontData, next)
//   class FontLibrary : SubsystemInterface — linked-list manager with getFont/firstFont/nextFont/getCount
//   TheFontLibrary global singleton
//
// Rust already has the full implementation in gui/font.rs (FontLibrary, GameFont, FontDesc,
// FontMetrics, FontData trait, DefaultFontData). This file provides C++-style compat wrappers.

use std::sync::{Arc, Mutex, MutexGuard};

use super::font::{FontDesc, FontMetrics, GameFont, get_font_library};

#[inline]
fn lock_or_recover<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    match lock.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// ---------------------------------------------------------------------------
// FontLibrary global singleton accessor  (C++: TheFontLibrary)
// ---------------------------------------------------------------------------

/// C++ parity: `TheFontLibrary` singleton accessor.
/// In C++ this was `extern FontLibrary *TheFontLibrary`.
/// The Rust implementation is already provided by `get_font_library()` in font.rs.
pub use super::font::get_font_library as the_font_library;

// ---------------------------------------------------------------------------
// FontLibrary lifecycle — mirrors C++ FontLibrary::init / reset / update
// ---------------------------------------------------------------------------

/// C++ parity: `FontLibrary::init()`.
pub fn init() -> Result<(), Box<dyn std::error::Error>> {
    lock_or_recover(&get_font_library()).init_mut()
}

/// C++ parity: `FontLibrary::reset()` — deletes all cached fonts.
pub fn reset() -> Result<(), Box<dyn std::error::Error>> {
    lock_or_recover(&get_font_library()).reset_mut()
}

/// C++ parity: `FontLibrary::update()` — periodic maintenance.
/// In C++ this was a no-op. In Rust we clean up dead weak references.
pub fn update() -> Result<(), Box<dyn std::error::Error>> {
    lock_or_recover(&get_font_library()).update_mut()
}

// ---------------------------------------------------------------------------
// FontLibrary linked-list traversal — mirrors C++ FontLibrary traversal
// ---------------------------------------------------------------------------
// C++ stored fonts in an intrusive linked list (GameFont::next).
// Rust uses an insertion-ordered Vec + HashMap cache, but the traversal API
// is preserved for parity.

/// C++ parity: `FontLibrary::getFont(name, pointSize, bold)`.
/// Searches the library for an existing match, loading a new font if needed.
pub fn get_font(name: &str, point_size: i32, bold: bool) -> Option<Arc<GameFont>> {
    lock_or_recover(&get_font_library())
        .get_font_by_name(name, point_size, bold)
        .ok()
}

/// C++ parity: `FontLibrary::firstFont()` — returns the first loaded font.
pub fn first_font() -> Option<Arc<GameFont>> {
    lock_or_recover(&get_font_library()).first_font()
}

/// C++ parity: `FontLibrary::nextFont(font)` — returns the font after `desc`.
/// In C++ this followed the `next` pointer on the linked list.
/// Rust follows the same newest-first traversal through the owned order list.
pub fn next_font(desc: &FontDesc) -> Option<Arc<GameFont>> {
    lock_or_recover(&get_font_library()).next_font(desc)
}

/// C++ parity: `FontLibrary::getCount()` — number of unique fonts loaded.
pub fn get_count() -> usize {
    lock_or_recover(&get_font_library()).get_count()
}

// ---------------------------------------------------------------------------
// FontLibrary management — mirrors C++ linkFont / unlinkFont / deleteAllFonts
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// GameFont property accessors — mirrors C++ GameFont public fields
// ---------------------------------------------------------------------------
// C++ GameFont fields:
//   AsciiString nameString;
//   Int          pointSize;
//   Int          height;
//   void*        fontData;  (device-specific)
//   Bool         bold;
//   GameFont*    next;      (library list linkage)

/// C++ parity: `GameFont::nameString` accessor.
#[inline]
pub fn font_name(font: &GameFont) -> &str {
    &font.desc.name
}

/// C++ parity: `GameFont::pointSize` accessor.
#[inline]
pub fn font_point_size(font: &GameFont) -> i32 {
    font.desc.size
}

/// C++ parity: `GameFont::height` accessor — pixel height of the font.
#[inline]
pub fn font_height(font: &GameFont) -> i32 {
    font.height
}

/// C++ parity: `GameFont::bold` accessor.
#[inline]
pub fn font_is_bold(font: &GameFont) -> bool {
    font.desc.bold
}

// ---------------------------------------------------------------------------
// Text measurement — mirrors C++ Win32 text measurement functions
// ---------------------------------------------------------------------------
// C++ used GetTextExtentPoint32 / GDI metrics for character and text width.
// The Rust FontData trait provides measure_text() which is the equivalent.

/// C++ parity: line height — the vertical spacing between lines of text.
#[inline]
pub fn get_line_height(font: &GameFont) -> i32 {
    font.get_line_height()
}

/// C++ parity: check if the font supports a given character.
#[inline]
pub fn supports_char(font: &GameFont, ch: char) -> bool {
    font.supports_char(ch)
}

// ---------------------------------------------------------------------------
// FontDesc helpers — C++ parity for constructing font lookup keys
// ---------------------------------------------------------------------------

/// Get the FontDesc from a loaded GameFont.
#[inline]
pub fn font_desc(font: &GameFont) -> &FontDesc {
    &font.desc
}
