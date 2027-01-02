//! DisplayString system for text layout and rendering.
//!
//! Provides a C++-style DisplayString with word-wrap, hotkey highlighting,
//! and basic size measurement.

use std::sync::Arc;

use glam::Vec2;

use crate::message_stream::game_message::IRegion2D;

use crate::draw_group_info::DrawGroupInfo;
use crate::game_text::GameText;

use super::font::{FontDesc, GameFont, get_font_library};
use super::ui_renderer::{UIRect, UIRenderer};

const DEFAULT_FONT_NAME: &str = "Arial";
const DEFAULT_FONT_SIZE: i32 = 12;
const DEFAULT_FONT_BOLD: bool = false;
/// Hotkey glyph placement, resolved once per layout rebuild: the wrapped
/// line the hotkey char falls on, its char index within that line, and the
/// measured prefix width used as its x offset. Caches the one measurement
/// the draw loop used to repeat every frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HotkeyPlacement {
    line: usize,
    local_char: usize,
    prefix_width: i32,
}

/// C++-style DisplayString with cached layout info.
#[derive(Clone)]
pub struct DisplayString {
    text: String,
    font: Option<Arc<GameFont>>,
    word_wrap: Option<i32>,
    word_wrap_centered: bool,
    use_hotkey: bool,
    hotkey_color: u32,
    clip_region: Option<IRegion2D>,
    cached_lines: Vec<String>,
    cached_line_widths: Vec<i32>,
    cached_line_x_offsets: Vec<i32>,
    cached_hotkey: Option<HotkeyPlacement>,
    cached_size: (i32, i32),
    dirty: bool,
}

pub trait DisplayFontSource {
    fn to_display_font(self) -> Arc<GameFont>;
    /// True when `current` already is this font. Must not build an atlas.
    fn same_as_installed(&self, _current: &GameFont) -> bool {
        false
    }
}

impl DisplayFontSource for Arc<GameFont> {
    fn to_display_font(self) -> Arc<GameFont> {
        self
    }
    fn same_as_installed(&self, current: &GameFont) -> bool {
        std::ptr::eq(current, self.as_ref())
    }
}

#[cfg(test)]
#[path = "display_string/font_identity_tests.rs"]
mod font_identity_tests;

impl DisplayFontSource for &Arc<GameFont> {
    fn to_display_font(self) -> Arc<GameFont> {
        self.clone()
    }
    fn same_as_installed(&self, current: &GameFont) -> bool {
        std::ptr::eq(current, self.as_ref())
    }
}

impl DisplayFontSource for &GameFont {
    fn same_as_installed(&self, current: &GameFont) -> bool {
        current.desc == self.desc
    }
    fn to_display_font(self) -> Arc<GameFont> {
        if let Ok(font) = get_font_library().lock().unwrap_or_else(|e| e.into_inner()).get_font(&self.desc) {
            return font;
        }
        Arc::new(
            GameFont::new(self.desc.clone())
                .or_else(|_| GameFont::new(FontDesc::default()))
                .unwrap_or_else(|_| {
                    GameFont::new(FontDesc::new(
                        DEFAULT_FONT_NAME,
                        DEFAULT_FONT_SIZE,
                        DEFAULT_FONT_BOLD,
                    ))
                    .expect("fallback font should be constructible")
                }),
        )
    }
}

impl Default for DisplayString {
    fn default() -> Self {
        Self::new()
    }
}

impl DisplayString {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            font: None,
            word_wrap: None,
            word_wrap_centered: false,
            use_hotkey: false,
            hotkey_color: 0,
            clip_region: None,
            cached_lines: Vec::new(),
            cached_line_widths: Vec::new(),
            cached_line_x_offsets: Vec::new(),
            cached_hotkey: None,
            cached_size: (0, 0),
            dirty: true,
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.text != text {
            self.text = text;
            self.dirty = true;
        }
    }

    pub fn get_text(&self) -> &str {
        &self.text
    }

    pub fn get_text_length(&self) -> usize {
        self.text.chars().count()
    }

    pub fn reset(&mut self) {
        self.text.clear();
        self.font = None;
        self.word_wrap = None;
        self.word_wrap_centered = false;
        self.use_hotkey = false;
        self.hotkey_color = 0;
        self.clip_region = None;
        self.cached_lines.clear();
        self.cached_line_widths.clear();
        self.cached_line_x_offsets.clear();
        self.cached_hotkey = None;
        self.cached_size = (0, 0);
        self.dirty = true;
    }

    pub fn set_font<F: DisplayFontSource>(&mut self, font: F) {
        if self
            .font
            .as_ref()
            .is_some_and(|current| font.same_as_installed(current))
        {
            return;
        }
        let next = font.to_display_font();
        self.font = Some(next);
        self.dirty = true;
    }

    // Shared by the real renderer path and the CPU registration regression.
    pub(super) fn refresh_registered_font(&mut self, font: Option<Arc<GameFont>>) {
        if let Some(font) = font {
            self.set_font(font);
        }
    }

    pub fn get_font(&self) -> Option<&Arc<GameFont>> {
        self.font.as_ref()
    }

    pub fn set_word_wrap(&mut self, width: i32) {
        let next = if width > 0 { Some(width) } else { None };
        if self.word_wrap == next {
            return;
        }
        self.word_wrap = next;
        self.dirty = true;
    }

    pub fn set_word_wrap_centered(&mut self, centered: bool) {
        if self.word_wrap_centered == centered {
            return;
        }
        self.word_wrap_centered = centered;
        self.dirty = true;
    }

    pub fn set_use_hotkey(&mut self, use_hotkey: bool, hotkey_color: u32) {
        if self.use_hotkey == use_hotkey && self.hotkey_color == hotkey_color {
            return;
        }
        self.use_hotkey = use_hotkey;
        self.hotkey_color = hotkey_color;
        self.dirty = true;
    }

    pub fn set_clip_region(&mut self, region: Option<IRegion2D>) {
        self.clip_region = region;
    }

    pub fn append_char(&mut self, ch: char) {
        self.text.push(ch);
        self.dirty = true;
    }

    pub fn get_width(&mut self, char_pos: i32) -> i32 {
        let text = self.visible_text();
        let count = if char_pos < 0 {
            text.chars().count()
        } else {
            char_pos as usize
        };
        let prefix: String = text.chars().take(count).collect();
        let font = self.resolve_font();
        font.measure_text(&prefix)
    }

    pub fn get_size(&mut self) -> (i32, i32) {
        self.update_layout_cache();
        self.cached_size
    }

    pub fn draw(
        &mut self,
        x: i32,
        y: i32,
        color: u32,
        drop_color: u32,
        renderer: &mut crate::gui::UIRenderer,
    ) {
        self.draw_with_drop(x, y, color, drop_color, 1, 1, renderer);
    }

    pub fn draw_with_drop(
        &mut self,
        x: i32,
        y: i32,
        color: u32,
        drop_color: u32,
        x_drop: i32,
        y_drop: i32,
        renderer: &mut crate::gui::UIRenderer,
    ) {
        self.draw_with_renderer(renderer, x, y, color, drop_color, x_drop, y_drop);
    }

    pub fn draw_with_renderer(
        &mut self,
        renderer: &mut UIRenderer,
        x: i32,
        y: i32,
        color: u32,
        drop_color: u32,
        x_drop: i32,
        y_drop: i32,
    ) {
        let registered_font = match self.font.as_ref() {
            Some(font) => renderer.registered_font(&font.desc),
            None => renderer.registered_font(&FontDesc::new(
                DEFAULT_FONT_NAME,
                DEFAULT_FONT_SIZE,
                DEFAULT_FONT_BOLD,
            )),
        };
        self.refresh_registered_font(registered_font);
        self.update_layout_cache();
        // Layout, per-line widths, centered x offsets, and hotkey placement
        // are all cached; an unchanged string redraws with no measurement
        // work at all.
        if self.cached_lines.is_empty() {
            return;
        }

        let font = self.resolve_font();
        let line_height = font.get_line_height();
        let font_name = font.desc.name.clone();
        let bold = font.desc.bold;
        let point_size = font.desc.size;
        let hotkey_placement = if self.use_hotkey {
            self.cached_hotkey
        } else {
            None
        };

        let scissor = self.clip_region.as_ref().map(|region| {
            UIRect::new(
                region.x as f32,
                region.y as f32,
                region.width as f32,
                region.height as f32,
            )
        });

        for (line_idx, (line, &x_offset)) in self
            .cached_lines
            .iter()
            .zip(self.cached_line_x_offsets.iter())
            .enumerate()
        {
            let x_line = x + x_offset;
            let y_line = y + (line_idx as i32 * line_height);
            if let Some(place) = hotkey_placement.filter(|place| place.line == line_idx) {
                // C++ WW3D2/render2dsentence.cpp:991-1005, 1101-1106 (dontBlit=true) &
                // W3DDisplayString.cpp:190-197: skip the hotkey glyph in the normal
                // line pass so it is painted once by the dedicated bold hotkey pass
                // instead of being alpha-blended twice.
                let prefix: String = line.chars().take(place.local_char).collect();
                let ch = line.chars().nth(place.local_char).unwrap_or(' ');
                let hotkey_text = ch.to_string();
                let suffix: String = line.chars().skip(place.local_char + 1).collect();
                let prefix_and_hotkey = format!("{prefix}{hotkey_text}");
                let suffix_x = x_line + font.measure_text(&prefix_and_hotkey);

                if !prefix.is_empty() {
                    if drop_color != 0 {
                        draw_text_with_scissor(
                            renderer,
                            &prefix,
                            x_line + x_drop,
                            y_line + y_drop,
                            point_size,
                            &font_name,
                            bold,
                            drop_color,
                            scissor,
                        );
                    }
                    draw_text_with_scissor(
                        renderer, &prefix, x_line, y_line, point_size, &font_name, bold, color,
                        scissor,
                    );
                }

                if drop_color != 0 {
                    draw_text_with_scissor(
                        renderer,
                        &hotkey_text,
                        x_line + place.prefix_width + x_drop,
                        y_line + y_drop,
                        font.desc.size,
                        &font.desc.name,
                        true,
                        drop_color,
                        scissor,
                    );
                }
                // C++ renders the hotkey letter with a dedicated BOLD font
                // (`m_textRendererHotKey.Set_Font(getFont(name, size, TRUE))`,
                // W3DDisplayString.cpp:276) instead of the string's weight.
                draw_text_with_scissor(
                    renderer,
                    &hotkey_text,
                    x_line + place.prefix_width,
                    y_line,
                    font.desc.size,
                    &font.desc.name,
                    true,
                    self.hotkey_color,
                    scissor,
                );

                if !suffix.is_empty() {
                    if drop_color != 0 {
                        draw_text_with_scissor(
                            renderer,
                            &suffix,
                            suffix_x + x_drop,
                            y_line + y_drop,
                            point_size,
                            &font_name,
                            bold,
                            drop_color,
                            scissor,
                        );
                    }
                    draw_text_with_scissor(
                        renderer, &suffix, suffix_x, y_line, point_size, &font_name, bold, color,
                        scissor,
                    );
                }
            } else {
                if drop_color != 0 {
                    draw_text_with_scissor(
                        renderer,
                        line,
                        x_line + x_drop,
                        y_line + y_drop,
                        point_size,
                        &font_name,
                        bold,
                        drop_color,
                        scissor,
                    );
                }

                draw_text_with_scissor(
                    renderer, line, x_line, y_line, point_size, &font_name, bold, color, scissor,
                );
            }
        }

    }

    fn resolve_font(&self) -> Arc<GameFont> {
        if let Some(font) = self.font.as_ref() {
            return font.clone();
        }

        let desc = FontDesc::new(DEFAULT_FONT_NAME, DEFAULT_FONT_SIZE, DEFAULT_FONT_BOLD);
        if let Ok(font) = get_font_library().lock().unwrap_or_else(|e| e.into_inner()).get_font(&desc) {
            return font;
        }

        Arc::new(GameFont::new(desc).unwrap_or_else(|_| {
            GameFont::new(FontDesc::default()).unwrap_or_else(|_| {
                GameFont::new(FontDesc::new(
                    DEFAULT_FONT_NAME,
                    DEFAULT_FONT_SIZE,
                    DEFAULT_FONT_BOLD,
                ))
                .expect("fallback font should be constructible")
            })
        }))
    }

    fn visible_text(&self) -> String {
        self.visible_text_with_hotkey().0
    }

    fn visible_text_with_hotkey(&self) -> (String, Option<usize>) {
        if !self.use_hotkey {
            return (self.text.clone(), None);
        }

        let mut out = String::new();
        let mut hotkey_index = None;
        let mut chars = self.text.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '&' {
                match chars.peek().copied() {
                    // C++ WW3D2/render2dsentence.cpp:846, 991-1003 (and WW3D Rust
                    // render2dsentence.rs:449-456): any `&` followed by a char
                    // > ' ' and != '\n' (including `&&`) marks that next char as
                    // the hotkey glyph; otherwise render `&` literally.
                    Some(next) if next > ' ' && next != '\n' => {
                        if hotkey_index.is_none() {
                            hotkey_index = Some(out.chars().count());
                        }
                    }
                    _ => {
                        out.push('&');
                    }
                }
            } else {
                out.push(ch);
            }
        }

        (out, hotkey_index)
    }

    fn update_layout_cache(&mut self) {
        if !self.dirty {
            return;
        }

        let font = self.resolve_font();
        let line_height = font.get_line_height();
        let (text, hotkey_index) = self.visible_text_with_hotkey();
        let mut lines = Vec::new();
        let mut line_widths = Vec::new();
        let mut max_width = 0;

        // C++ `W3DDisplayString::notifyTextChanged` applies the language
        // INI's `UseHardWordWrap` to every string's renderer
        // (W3DDisplayString.cpp:91-103).
        let __lang = crate::global_language::get_global_language_data();
        let hard_wrap = __lang
            .read()
            .map(|language| language.use_hard_wrap)
            .unwrap_or(false);

        for raw_line in text.split('\n') {
            if let Some(wrap_width) = self.word_wrap {
                self.wrap_line(
                    raw_line,
                    wrap_width,
                    &font,
                    hard_wrap,
                    &mut lines,
                    &mut line_widths,
                    &mut max_width,
                );
            } else {
                let width = font.measure_text(raw_line);
                if width > max_width {
                    max_width = width;
                }
                lines.push(raw_line.to_string());
                line_widths.push(width);
            }
        }

        // Hotkey placement (line, in-line char index, prefix width) is
        // measured once here; draw reuses it instead of re-measuring the
        // prefix every frame (C++ caches m_hotKeyPos the same way).
        let cached_hotkey = if self.use_hotkey {
            hotkey_index.and_then(|index| Self::resolve_hotkey_placement(&lines, &font, index))
        } else {
            None
        };

        // Centered x offsets are a pure function of the cached widths (C++
        // Draw_Text centering); precompute them so draw does no per-line
        // work beyond one add.
        let cached_line_x_offsets: Vec<i32> = lines
            .iter()
            .zip(&line_widths)
            .map(|(&_, &width)| {
                // C++ enters the centered builder when
                // `Centered && (WrapWidth > 0 || text contains '\n')`
                // (render2dsentence.cpp:1143) and centers each line against
                // the widest formatted line, clamped at 0
                // (render2dsentence.cpp:831-833) — not against the wrap
                // width.
                if self.word_wrap_centered && (self.word_wrap.is_some() || text.contains('\n')) {
                    ((max_width - width) / 2).max(0)
                } else {
                    0
                }
            })
            .collect();

        let height = line_height * lines.len() as i32;
        self.cached_lines = lines;
        self.cached_line_widths = line_widths;
        self.cached_line_x_offsets = cached_line_x_offsets;
        self.cached_hotkey = cached_hotkey;
        self.cached_size = (max_width, height);
        self.dirty = false;
    }

    /// Locate the line holding `hotkey_index` (a char index into the visible
    /// text) and measure its prefix once. Returns None when the index falls
    /// past the last line, mirroring the per-draw range check it replaces.
    fn resolve_hotkey_placement(
        lines: &[String],
        font: &GameFont,
        hotkey_index: usize,
    ) -> Option<HotkeyPlacement> {
        let mut char_offset = 0usize;
        for (line_idx, line) in lines.iter().enumerate() {
            let line_len = line.chars().count();
            if hotkey_index < char_offset + line_len {
                let local_char = hotkey_index - char_offset;
                let prefix: String = line.chars().take(local_char).collect();
                return Some(HotkeyPlacement {
                    line: line_idx,
                    local_char,
                    prefix_width: font.measure_text(&prefix),
                });
            }
            char_offset += line_len;
        }
        None
    }

    fn wrap_line(
        &self,
        raw_line: &str,
        wrap_width: i32,
        font: &GameFont,
        hard_wrap: bool,
        lines: &mut Vec<String>,
        line_widths: &mut Vec<i32>,
        max_width: &mut i32,
    ) {
        if raw_line.is_empty() {
            lines.push(String::new());
            line_widths.push(0);
            return;
        }
        if wrap_width <= 0 {
            let width = font.measure_text(raw_line);
            *max_width = (*max_width).max(width);
            lines.push(raw_line.to_string());
            line_widths.push(width);
            return;
        }

        // C++ WWVegas/WW3D2/render2dsentence.cpp:746-827 & :985-1065:
        // preserve original whitespace runs (leading spaces, repeated spaces,
        // tabs) verbatim instead of collapsing via split_whitespace(), and
        // wrap on `>= wrap_width` in both soft-wrap and hard-wrap modes.
        let bytes = raw_line.as_bytes();
        let mut current = String::new();
        let mut idx = 0usize;

        while idx < bytes.len() {
            if bytes[idx] == b' ' {
                // Look ahead across the contiguous non-space word following this
                // space (empty when another space or end-of-line follows).
                let word_start = idx + 1;
                let mut word_end = word_start;
                while word_end < bytes.len() && bytes[word_end] != b' ' {
                    word_end += 1;
                }
                let space_and_word = &raw_line[idx..word_end];
                if !current.is_empty() {
                    let candidate = format!("{current}{space_and_word}");
                    if font.measure_text(&candidate) >= wrap_width {
                        let width = font.measure_text(&current);
                        *max_width = (*max_width).max(width);
                        lines.push(std::mem::take(&mut current));
                        line_widths.push(width);
                        idx += 1;
                        continue;
                    }
                }
                current.push(' ');
                idx += 1;
                continue;
            }

            let word_start = idx;
            while idx < bytes.len() && bytes[idx] != b' ' {
                idx += 1;
            }
            let word = &raw_line[word_start..idx];

            // C++ `useHardWordWrap` splits a word that reaches or exceeds
            // `WrapWidth` character-by-character using `>= WrapWidth`
            // (render2dsentence.cpp:777, :1006, :1049).
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current}{word}")
            };
            if hard_wrap && font.measure_text(&candidate) >= wrap_width {
                let mut line = current;
                let mut line_width = if line.is_empty() {
                    0
                } else {
                    font.measure_text(&line)
                };
                for ch in word.chars() {
                    let ch_width = font.measure_text(&ch.to_string());
                    if !line.is_empty() && line_width + ch_width >= wrap_width {
                        *max_width = (*max_width).max(line_width);
                        lines.push(std::mem::take(&mut line));
                        line_widths.push(line_width);
                        line_width = 0;
                    }
                    line.push(ch);
                    line_width += ch_width;
                }
                current = line;
            } else {
                current = candidate;
            }
        }

        if !current.is_empty() {
            let width = font.measure_text(&current);
            *max_width = (*max_width).max(width);
            lines.push(current);
            line_widths.push(width);
        }
    }
}

fn draw_text_with_scissor(
    renderer: &mut UIRenderer,
    text: &str,
    x: i32,
    y: i32,
    point_size: i32,
    font_name: &str,
    bold: bool,
    color: u32,
    scissor: Option<UIRect>,
) {
    let color = color_to_rgba(color);
    let pos = Vec2::new(x as f32, y as f32);
    if let Some(scissor) = scissor {
        let _ = renderer.draw_text_simple_named_with_scissor(
            text,
            pos,
            point_size as f32,
            color,
            font_name,
            bold,
            scissor,
        );
    } else {
        let _ =
            renderer.draw_text_simple_named(text, pos, point_size as f32, color, font_name, bold);
    }
}

fn color_to_rgba(color: u32) -> [f32; 4] {
    let a = ((color >> 24) & 0xFF) as f32 / 255.0;
    let r = ((color >> 16) & 0xFF) as f32 / 255.0;
    let g = ((color >> 8) & 0xFF) as f32 / 255.0;
    let b = (color & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

/// The control group numbers and the formation letter drawn beside units.
#[derive(Default)]
pub struct GroupLabels {
    numerals: [DisplayString; 10],
    formation: DisplayString,
}

impl GroupLabels {
    pub fn numeral(&mut self, number: u8, info: &DrawGroupInfo) -> Option<&mut DisplayString> {
        let label = self.numerals.get_mut(usize::from(number))?;
        Some(styled(label, &format!("NUMBER:{number}"), info))
    }

    pub fn formation(&mut self, info: &DrawGroupInfo) -> &mut DisplayString {
        styled(&mut self.formation, "LABEL:FORMATION", info)
    }
}

fn styled<'a>(
    label: &'a mut DisplayString,
    text: &str,
    info: &DrawGroupInfo,
) -> &'a mut DisplayString {
    label.set_text(GameText::fetch(text));
    let desc = FontDesc::new(&info.font_name, info.font_size, info.font_is_bold);
    if let Ok(font) = get_font_library()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get_font(&desc)
    {
        label.set_font(font);
    }
    label
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::gui::font::{FontData, FontMetrics};

    /// FontData stub with a fixed per-char advance and a measure counter so
    /// tests can observe exactly when measurement happens.
    struct CountingFontData {
        char_width: i32,
        measures: Arc<AtomicU32>,
    }

    impl FontData for CountingFontData {
        fn get_metrics(&self) -> FontMetrics {
            FontMetrics::default()
        }

        fn measure_text(&self, text: &str) -> i32 {
            self.measures.fetch_add(1, Ordering::SeqCst);
            text.chars().count() as i32 * self.char_width
        }

        fn get_line_height(&self) -> i32 {
            14
        }

        fn supports_char(&self, _ch: char) -> bool {
            true
        }
    }

    fn counting_font(measures: Arc<AtomicU32>) -> Arc<GameFont> {
        Arc::new(GameFont {
            desc: FontDesc::new("Counting", 12, false),
            height: 14,
            font_data: Box::new(CountingFontData {
                char_width: 8,
                measures,
            }),
        })
    }

    #[test]
    fn layout_cache_measures_once_until_text_changes() {
        crate::test_support::ensure_ambient_host();
        let measures = Arc::new(AtomicU32::new(0));
        let mut string = DisplayString::new();
        string.set_font(counting_font(measures.clone()));
        string.set_text("alpha beta gamma");
        string.set_word_wrap(100);
        string.set_word_wrap_centered(true);

        // First layout: "alpha beta" (80px) / "gamma" (40px), two 14px lines.
        let size = string.get_size();
        assert_eq!(size, (80, 28));
        let after_layout = measures.load(Ordering::SeqCst);
        assert!(after_layout > 0);

        // Unchanged text re-measures nothing (this is the gate every draw
        // runs through first).
        assert_eq!(string.get_size(), size);
        assert_eq!(measures.load(Ordering::SeqCst), after_layout);

        // Widths and centered x offsets are cached alongside the lines.
        // C++ Build_Sentence_Centered centers each line against the widest
        // formatted line (extent.X = 80 here), clamped at 0 — not against
        // the wrap width (render2dsentence.cpp:831-833).
        assert_eq!(string.cached_line_widths, vec![80, 40]);
        assert_eq!(string.cached_line_x_offsets, vec![0, 20]);

        // New text invalidates the cache and measures exactly once more.
        string.set_text("alpha beta gamma delta");
        let _ = string.get_size();
        assert!(measures.load(Ordering::SeqCst) > after_layout);
    }

    #[test]
    fn hotkey_prefix_is_measured_at_layout_not_draw() {
        crate::test_support::ensure_ambient_host();
        let measures = Arc::new(AtomicU32::new(0));
        let mut string = DisplayString::new();
        string.set_font(counting_font(measures.clone()));
        string.set_text("Save &G&ame");
        string.set_use_hotkey(true, 0xFF00_FF00);

        // Visible text "Save Game": the hotkey 'G' sits at char 5 of line 0,
        // and its 5-char prefix measures 40px once at layout time.
        let _ = string.get_size();
        assert_eq!(
            string.cached_hotkey,
            Some(HotkeyPlacement {
                line: 0,
                local_char: 5,
                prefix_width: 40,
            })
        );
        let after_layout = measures.load(Ordering::SeqCst);
        assert!(after_layout >= 2);

        // Redrawing (and re-entering the layout gate) adds no measurements.
        assert_eq!(string.get_size(), string.cached_size);
        assert_eq!(measures.load(Ordering::SeqCst), after_layout);
    }

    #[test]
    fn hard_and_soft_word_wrap_break_at_greater_or_equal_wrap_width() {
        crate::test_support::ensure_ambient_host();
        let font = counting_font(Arc::new(AtomicU32::new(0))); // 8px per char
        let string = DisplayString::new();

        // Soft-wrap exact fit: "alpha beta" = 10 chars = 80px == wrap_width -> wraps.
        let mut lines = Vec::new();
        let mut widths = Vec::new();
        let mut max_w = 0;
        string.wrap_line("alpha beta", 80, &font, false, &mut lines, &mut widths, &mut max_w);
        assert_eq!(lines, vec!["alpha", "beta"]);
        assert_eq!(widths, vec![40, 32]);
        assert_eq!(max_w, 40);

        // Hard-wrap exact fit on a single word: "abcdefghij" = 80px == wrap_width ->
        // must break BEFORE the 10th char so line 0 stays strictly < wrap_width (72px).
        let mut h_lines = Vec::new();
        let mut h_widths = Vec::new();
        let mut h_max = 0;
        string.wrap_line("abcdefghij", 80, &font, true, &mut h_lines, &mut h_widths, &mut h_max);
        assert_eq!(h_lines, vec!["abcdefghi", "j"]);
        assert_eq!(h_widths, vec![72, 8]);
        assert_eq!(h_max, 72);

        // Hard-wrap after a space break: "ab cdefghijkl" (wrap_width = 80) wraps at the
        // space after "ab" and then splits "cdefghijkl" (80px == wrap_width) at >= 80.
        let mut h2_lines = Vec::new();
        let mut h2_widths = Vec::new();
        let mut h2_max = 0;
        string.wrap_line(
            "ab cdefghijkl",
            80,
            &font,
            true,
            &mut h2_lines,
            &mut h2_widths,
            &mut h2_max,
        );
        assert_eq!(h2_lines, vec!["ab", "cdefghijk", "l"]);
        assert_eq!(h2_widths, vec![16, 72, 8]);
        assert_eq!(h2_max, 72);
    }

    #[test]
    fn word_wrap_preserves_whitespace_runs_and_leading_spaces() {
        crate::test_support::ensure_ambient_host();
        let font = counting_font(Arc::new(AtomicU32::new(0))); // 8px per char
        let string = DisplayString::new();

        // Double space preserved verbatim (render2dsentence.cpp:746-810).
        let mut lines = Vec::new();
        let mut widths = Vec::new();
        let mut max_w = 0;
        string.wrap_line("a  b", 100, &font, false, &mut lines, &mut widths, &mut max_w);
        assert_eq!(lines, vec!["a  b"]);
        assert_eq!(widths, vec![32]);

        // Leading spaces preserved verbatim.
        let mut lead_lines = Vec::new();
        let mut lead_widths = Vec::new();
        let mut lead_max = 0;
        string.wrap_line(
            "  a  b",
            100,
            &font,
            false,
            &mut lead_lines,
            &mut lead_widths,
            &mut lead_max,
        );
        assert_eq!(lead_lines, vec!["  a  b"]);
        assert_eq!(lead_widths, vec![48]);

        // Whitespace runs preserved on both sides of a wrap break.
        let mut wrap_lines = Vec::new();
        let mut wrap_widths = Vec::new();
        let mut wrap_max = 0;
        string.wrap_line(
            "a  b c  d",
            48,
            &font,
            false,
            &mut wrap_lines,
            &mut wrap_widths,
            &mut wrap_max,
        );
        assert_eq!(wrap_lines, vec!["a  b", "c  d"]);
        assert_eq!(wrap_widths, vec![32, 32]);

        // Whitespace-only non-empty line is preserved instead of disappearing.
        let mut ws_lines = Vec::new();
        let mut ws_widths = Vec::new();
        let mut ws_max = 0;
        string.wrap_line("   ", 100, &font, false, &mut ws_lines, &mut ws_widths, &mut ws_max);
        assert_eq!(ws_lines, vec!["   "]);
        assert_eq!(ws_widths, vec![24]);
    }
}
