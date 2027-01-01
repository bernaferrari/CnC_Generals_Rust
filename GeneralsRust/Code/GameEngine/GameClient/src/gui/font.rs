//! # Font Management System
//!
//! This module provides device-independent font management for the game client.
//! It handles font loading, caching, and provides metrics for text rendering.
//!
//! ## Features
//! - Font loading and caching system
//! - Support for different font sizes, styles, and effects
//! - Device-independent font representations
//! - Efficient font library management with reference counting
//! - Memory pool integration for optimal performance
//!
//! ## Usage
//! ```rust
//! use crate::gui::font::{FontLibrary, FontDesc};
//!
//! let mut font_library = FontLibrary::new();
//! font_library.init()?;
//!
//! let font_desc = FontDesc::new("Arial", 12, false);
//! let font = font_library.get_font(&font_desc)?;
//! ```

use crate::system::SubsystemInterface;
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use thiserror::Error;
use cosmic_text::skrifa::raw::TableProvider;
use cosmic_text::skrifa::{FontRef, MetadataProvider};

/// C++ Create_GDI_Font resolves the authored Generals alias before choosing
/// the regular or bold Arial face. Keep FontDesc itself authored for identity.
pub(super) fn resolved_font_family(name: &str) -> &str {
    if name.eq_ignore_ascii_case("Generals") {
        "Arial"
    } else {
        name
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) const BROWSER_FALLBACK_FONT: &[u8] =
    include_bytes!("tests/fixtures/fonts/Inter-Regular.ttf");

/// Zero-copy face data used for C++-compatible measurement. The face is
/// selected through the same cosmic-text/fontdb database that rasterization
/// uses, while advances stay unshaped exactly like the previous measurement
/// path (C++ GetTextExtentPoint32 does not shape or kern this sentence API).
pub(super) struct MeasurementFace {
    data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    index: u32,
    units_per_em: u16,
    ascent: i16,
    descent: i16,
    line_gap: i16,
}

pub(super) struct FaceLineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
}

pub(super) struct FaceGlyphMetrics {
    pub advance_width: f32,
}

impl MeasurementFace {
    fn new(data: Arc<dyn AsRef<[u8]> + Send + Sync>, index: u32) -> Option<Self> {
        let (units_per_em, ascent, descent, line_gap) = {
            let font = FontRef::from_index((*data).as_ref(), index).ok()?;
            let head = font.head().ok()?;
            let hhea = font.hhea().ok()?;
            (
                head.units_per_em(),
                hhea.ascender().to_i16(),
                hhea.descender().to_i16(),
                hhea.line_gap().to_i16(),
            )
        };
        Some(Self {
            data,
            index,
            units_per_em,
            ascent,
            descent,
            line_gap,
        })
    }

    fn font_ref(&self) -> Option<FontRef<'_>> {
        FontRef::from_index((*self.data).as_ref(), self.index).ok()
    }

    pub fn horizontal_line_metrics(&self, px: f32) -> Option<FaceLineMetrics> {
        if self.units_per_em == 0 {
            return None;
        }
        let scale = px / self.units_per_em as f32;
        Some(FaceLineMetrics {
            ascent: self.ascent as f32 * scale,
            descent: self.descent as f32 * scale,
            line_gap: self.line_gap as f32 * scale,
        })
    }

    pub fn lookup_glyph_index(&self, ch: char) -> u16 {
        self.font_ref()
            .and_then(|font| font.charmap().map(ch))
            .map(|glyph| glyph.to_u32() as u16)
            .unwrap_or(0)
    }

    pub fn metrics(&self, ch: char, px: f32) -> FaceGlyphMetrics {
        let advance_width = self.font_ref().map_or(0.0, |font| {
            let glyph = font
                .charmap()
                .map(ch)
                .map(|glyph| glyph.to_u32())
                .unwrap_or(0);
            let Ok(hmtx) = font.hmtx() else {
                return 0.0;
            };
            let metrics = hmtx.h_metrics();
            let fallback = metrics.last().map(|metric| metric.advance()).unwrap_or(0);
            let advance = metrics
                .get(glyph as usize)
                .map(|metric| metric.advance())
                .unwrap_or(fallback);
            advance as f32 * px / self.units_per_em.max(1) as f32
        });
        FaceGlyphMetrics { advance_width }
    }
}

pub(super) fn measurement_face_from_database(
    database: &cosmic_text::fontdb::Database,
    id: cosmic_text::fontdb::ID,
) -> Option<Arc<MeasurementFace>> {
    let face = database.face(id)?;
    let data = match &face.source {
        cosmic_text::fontdb::Source::Binary(data)
        | cosmic_text::fontdb::Source::SharedFile(_, data) => Arc::clone(data),
        cosmic_text::fontdb::Source::File(path) => {
            Arc::new(std::fs::read(path).ok()?) as Arc<dyn AsRef<[u8]> + Send + Sync>
        }
    };
    MeasurementFace::new(data, face.index).map(Arc::new)
}

fn query_measurement_face(
    database: &cosmic_text::fontdb::Database,
    family: &str,
    bold: bool,
) -> Option<Arc<MeasurementFace>> {
    let families = [cosmic_text::fontdb::Family::Name(family)];
    let id = database.query(&cosmic_text::fontdb::Query {
        families: &families,
        weight: if bold {
            cosmic_text::Weight::BOLD
        } else {
            cosmic_text::Weight::NORMAL
        },
        stretch: cosmic_text::Stretch::Normal,
        style: cosmic_text::Style::Normal,
    })?;
    measurement_face_from_database(database, id)
}

fn read_measurement_face(desc: &FontDesc) -> Option<Arc<MeasurementFace>> {
    let font_system = super::ui_renderer::ui_font_system();
    let database = font_system.db();
    let resolved = resolved_font_family(&desc.name);
    let mut families = vec![resolved];
    for fallback in ["Arial", "Liberation Sans", "DejaVu Sans"] {
        if !fallback.eq_ignore_ascii_case(resolved) {
            families.push(fallback);
        }
    }
    #[cfg(target_arch = "wasm32")]
    families.push("Inter");
    families
        .into_iter()
        .find_map(|family| query_measurement_face(database, family, desc.bold))
}

/// Parsed measurement faces shared by every engine of one application (the
/// multi-instance host), keyed by authored family and weight.
#[derive(Default)]
struct SharedMeasurementFaces(
    std::sync::Mutex<HashMap<(String, bool), Option<Arc<MeasurementFace>>>>,
);

fn load_measurement_font(desc: &FontDesc) -> Option<Arc<MeasurementFace>> {
    let Some(services) = game_engine::common::common_services::try_common_services() else {
        return read_measurement_face(desc);
    };
    let shared = services.application.extension(SharedMeasurementFaces::default);
    let mut faces = shared.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    faces
        .entry((desc.name.clone(), desc.bold))
        .or_insert_with(|| read_measurement_face(desc))
        .clone()
}

/// Win32 `MulDiv(point, 96, 72)` — point size to pixel em height at 96 dpi.
///
/// C++ parity: `FontCharsClass::Create_GDI_Font` sizes the GDI font with
/// `-MulDiv(PointSize, 96, 72)` (GeneralsMD/Code/Libraries/Source/WWVegas/
/// WW3D2/render2dsentence.cpp:1491-1492, `const int dotsPerInch = 96; // always use 96.`).
/// Arial-10 is a 13 px em, Arial-12 a 16 px em — never the bare point size.
pub fn font_pixel_size(point_size: i32) -> i32 {
    (point_size * 96 + 36) / 72
}

/// Concrete font files registered into the renderer's glyph atlas font
/// database (C++ GDI resolved the family by name; these are the same files
/// the measuring side prefers, so measure and raster share one face).
pub fn font_atlas_files() -> Vec<std::path::PathBuf> {
    let names = [
        "Arial.ttf",
        "Arial Bold.ttf",
        "arial.ttf",
        "arialbd.ttf",
        "LiberationSans-Regular.ttf",
        "LiberationSans-Bold.ttf",
        "DejaVuSans.ttf",
        "DejaVuSans-Bold.ttf",
    ];
    let dirs = candidate_font_dirs();
    let mut files = Vec::new();
    for dir in dirs {
        for name in names {
            files.push(dir.join(name));
        }
    }
    files.extend(language_font_files());
    files
}

/// Font files registered by the language INI (C++ `GlobalLanguage::init`
/// calls `AddFontResource` for every `LocalFontFile` entry
/// (GlobalLanguage.cpp:133-146) and `W3DFontLibrary::loadFontData` pairs
/// every font with the `UnicodeFontName` alternate face
/// (W3DGameFont.cpp:73-88)). Registering the same files in the renderer's
/// font database is what lets localized families and missing glyphs resolve.
fn language_font_files() -> Vec<std::path::PathBuf> {
    let __lang = crate::global_language::get_global_language_data();
    let Ok(language) = __lang.read() else {
        return Vec::new();
    };
    let mut names: Vec<String> = language.local_fonts.clone();
    if !language.unicode_font_name.is_empty() {
        names.push(language.unicode_font_name.clone());
    }

    let dirs = candidate_font_dirs();
    let mut files = Vec::new();
    for name in names {
        let name = name.trim().trim_matches('"');
        if name.is_empty() {
            continue;
        }
        // The authored entry first (C++ AddFontResource took the game-root
        // relative path), then the bare file name in every candidate dir.
        files.push(std::path::PathBuf::from(name));
        if let Some(file_name) = std::path::Path::new(name).file_name() {
            for dir in &dirs {
                files.push(dir.join(file_name));
            }
        }
    }
    files
}

fn candidate_font_dirs() -> Vec<std::path::PathBuf> {
    [
        std::path::PathBuf::from("Data/English/Fonts"),
        std::path::PathBuf::from("Data/Fonts"),
        std::path::PathBuf::from("/System/Library/Fonts/Supplemental"),
        std::path::PathBuf::from("/Library/Fonts"),
        std::path::PathBuf::from("/System/Library/Fonts"),
        std::path::PathBuf::from("C:/Windows/Fonts"),
        std::path::PathBuf::from("/usr/share/fonts/truetype"),
        std::path::PathBuf::from("/usr/share/fonts"),
    ]
    .into_iter()
    .collect()
}

#[cfg(test)]
fn candidate_font_paths(name: &str, bold: bool) -> Vec<std::path::PathBuf> {
    let name = resolved_font_family(name);
    let mut paths = Vec::new();
    let file_stem = name.replace(' ', "");
    let mut names = vec![
        format!("{}.ttf", name),
        format!("{}.otf", name),
        format!("{}.ttf", file_stem),
        format!("{}.TTF", name),
    ];
    if bold {
        // C++ sized the same family with FW_BOLD weight
        // (render2dsentence.cpp:1507), so measured advances came from the
        // bold face. The measurement adapter does not synthesize weight — prefer real bold
        // files so wrap/center math matches the rendered weight.
        names.insert(0, format!("{}Bold.ttf", name));
        names.insert(1, format!("{}-Bold.ttf", name));
        names.insert(2, format!("{} Bold.ttf", name));
    } else {
        names.push(format!("{} Bold.ttf", name));
    }
    // Windows installs Arial Bold as arialbd.ttf, rather than ArialBold.ttf.
    if name.eq_ignore_ascii_case("Arial") {
        names.insert(
            0,
            if bold { "arialbd.ttf" } else { "arial.ttf" }.to_string(),
        );
    }
    let dirs = candidate_font_dirs();
    for dir in dirs {
        for file in &names {
            paths.push(dir.join(file));
        }
        paths.push(dir.join("Arial.ttf"));
        paths.push(dir.join("arial.ttf"));
        paths.push(dir.join("LiberationSans-Regular.ttf"));
        paths.push(dir.join("DejaVuSans.ttf"));
    }
    paths
}

/// Font management errors
#[derive(Error, Debug)]
pub enum FontError {
    #[error("Font not found: {name} size {size}")]
    FontNotFound { name: String, size: i32 },
    #[error("Failed to load font data: {0}")]
    LoadError(String),
    #[error("Font library not initialized")]
    NotInitialized,
    #[error("Invalid font parameters: {0}")]
    InvalidParameters(String),
}

/// Font description structure for specifying font requirements
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontDesc {
    /// Name of the font family
    pub name: String,
    /// Point size of the font
    pub size: i32,
    /// Whether the font should be bold
    pub bold: bool,
}

impl FontDesc {
    /// Create a new font description
    ///
    /// # Arguments
    /// * `name` - Font family name
    /// * `size` - Point size of the font
    /// * `bold` - Whether the font should be bold
    pub fn new(name: &str, size: i32, bold: bool) -> Self {
        Self {
            name: name.to_string(),
            size,
            bold,
        }
    }
}

impl Default for FontDesc {
    fn default() -> Self {
        Self {
            name: "Arial".to_string(),
            size: 12,
            bold: false,
        }
    }
}

/// Font metrics for layout calculations
#[derive(Debug, Clone)]
pub struct FontMetrics {
    /// Pixel height of the font
    pub height: i32,
    /// Ascender height (baseline to top)
    pub ascent: i32,
    /// Descender height (baseline to bottom, typically negative)
    pub descent: i32,
    /// Line gap spacing
    pub line_gap: i32,
    /// Average character width
    pub average_width: i32,
    /// Maximum character width
    pub max_width: i32,
}

impl Default for FontMetrics {
    fn default() -> Self {
        Self {
            height: 12,
            ascent: 10,
            descent: -2,
            line_gap: 2,
            average_width: 8,
            max_width: 12,
        }
    }
}

/// Platform-specific font data
pub trait FontData: Send + Sync {
    /// Get font metrics
    fn get_metrics(&self) -> FontMetrics;

    /// Measure the width of a text string
    fn measure_text(&self, text: &str) -> i32;

    /// Get the font's line height
    fn get_line_height(&self) -> i32;

    /// Check if a character is supported by this font
    fn supports_char(&self, ch: char) -> bool;
}

/// Font data backed by cosmic face glyph advances (C++ GetTextExtentPoint32).
pub struct DefaultFontData {
    metrics: FontMetrics,
    desc: FontDesc,
    font: Option<Arc<MeasurementFace>>,
    /// C++ AlternateUnicodeFont — loaded once per font-data instance.
    alternate_unicode: std::sync::OnceLock<Option<Arc<MeasurementFace>>>,
}

impl DefaultFontData {
    pub fn new(desc: FontDesc) -> Self {
        let font = load_measurement_font(&desc);
        Self::with_font(desc, font)
    }

    fn with_font(desc: FontDesc, font: Option<Arc<MeasurementFace>>) -> Self {
        // C++ GDI renders point sizes at MulDiv(point, 96, 72) pixel em
        // (render2dsentence.cpp:1492); every metric below is a pixel metric
        // of that em, matching GetTextExtentPoint32/tmHeight behavior.
        let px = font_pixel_size(desc.size) as f32;
        let mut metrics = FontMetrics::default();
        if let Some(loaded) = font.as_ref() {
            if let Some(line) = loaded.horizontal_line_metrics(px) {
                metrics.ascent = line.ascent.round() as i32;
                metrics.descent = line.descent.round() as i32;
                metrics.line_gap = line.line_gap.round() as i32;
            }
            let metrics_x = loaded.metrics('x', px);
            metrics.average_width = metrics_x.advance_width.round().max(1.0) as i32;
            let metrics_m = loaded.metrics('M', px);
            metrics.max_width = metrics_m
                .advance_width
                .round()
                .max(metrics.average_width as f32) as i32;
        } else {
            metrics.ascent = (px * 0.9) as i32;
            metrics.descent = -(px * 0.21) as i32;
            metrics.average_width = (px * 0.6) as i32;
            metrics.max_width = px as i32;
        }
        // C++ `font->height = fontChar->Get_Char_Height()` = GDI tmHeight —
        // the full ascent+descent cell (W3DGameFont.cpp:71,
        // render2dsentence.cpp:1564). Line stacking also walks this cell
        // (render2dsentence.cpp:1115, 574).
        metrics.height = (metrics.ascent - metrics.descent).max(px as i32);

        Self {
            metrics,
            desc,
            font,
            alternate_unicode: std::sync::OnceLock::new(),
        }
    }

    fn alternate_unicode_font(&self) -> Option<&MeasurementFace> {
        self.alternate_unicode
            .get_or_init(load_alternate_unicode_font)
            .as_deref()
    }
}
impl FontData for DefaultFontData {
    fn get_metrics(&self) -> FontMetrics {
        self.metrics.clone()
    }

    fn measure_text(&self, text: &str) -> i32 {
        if let Some(font) = self.font.as_deref() {
            let px = font_pixel_size(self.desc.size) as f32;
            let alternate = self.alternate_unicode_font();
            let width = text
                .chars()
                .map(|ch| {
                    // C++ `Get_Char_Data` resolves glyphs the primary face
                    // lacks through `AlternateUnicodeFont`
                    // (render2dsentence.cpp:1211-1213); measure through the
                    // same fallback so widths are non-degenerate.
                    let face = if font.lookup_glyph_index(ch) != 0 {
                        Some(font)
                    } else {
                        alternate.filter(|alt| alt.lookup_glyph_index(ch) != 0)
                    };
                    face.unwrap_or(font).metrics(ch, px).advance_width
                })
                .sum::<f32>();
            return width.round().max(0.0) as i32;
        }
        text.chars().count() as i32 * self.metrics.average_width.max(1)
    }

    fn get_line_height(&self) -> i32 {
        // C++ wrapped-line pitch is CharHeight (tmHeight) — render2dsentence
        // advances rows by the cell, not by an external-leading-augmented pitch.
        self.metrics.height
    }

    fn supports_char(&self, ch: char) -> bool {
        if let Some(font) = self.font.as_deref() {
            return font.lookup_glyph_index(ch) != 0
                || self.alternate_unicode_font().is_some_and(|alt| alt.lookup_glyph_index(ch) != 0);
        }
        ch.is_ascii() || ch.is_ascii_graphic() || ch.is_whitespace()
    }
}

/// Alternate face for glyphs the primary font lacks — the C++
/// `FontCharsClass::AlternateUnicodeFont` concept: loaded from the
/// language's `UnicodeFontName` (defaulting toward broad-coverage faces),
/// same point size as the primary (W3DGameFont.cpp:73-88).
fn load_alternate_unicode_font() -> Option<Arc<MeasurementFace>> {
    let mut names: Vec<String> = Vec::new();
    let __lang = crate::global_language::get_global_language_data();
    if let Ok(language) = __lang.read() {
        if !language.unicode_font_name.is_empty() {
            names.push(language.unicode_font_name.clone());
        }
    }
    names.push("Arial Unicode MS".to_string());
    names.push("DejaVu Sans".to_string());
    names.push("Liberation Sans".to_string());
    names.push("Arial".to_string());
    for name in names {
        if let Some(font) = load_measurement_font(&FontDesc::new(&name, 12, false)) {
            return Some(font);
        }
    }
    None
}

/// Game font representation - device independent font object
pub struct GameFont {
    /// Font description
    pub desc: FontDesc,
    /// Pixel height of the font (C++ `GameFont::height` = the glyph atlas'
    /// `Get_Char_Height()` cell, W3DGameFont.cpp:71)
    pub height: i32,
    /// Platform-specific font data
    pub font_data: Box<dyn FontData>,
}

impl GameFont {
    /// Create a new GameFont with the specified description
    pub fn new(desc: FontDesc) -> Result<Self, FontError> {
        Self::with_font(desc, None)
    }

    fn with_font(desc: FontDesc, face: Option<Arc<MeasurementFace>>) -> Result<Self, FontError> {
        // C++ W3DFontLibrary::loadFontData sanity cap — "anything over 100
        // is probably wrong" (W3DGameFont.cpp:50).
        if !(1..=100).contains(&desc.size) {
            return Err(FontError::InvalidParameters(format!(
                "font point size out of range: {}",
                desc.size
            )));
        }
        let font_data = Box::new(match face {
            Some(face) => DefaultFontData::with_font(desc.clone(), Some(face)),
            None => DefaultFontData::new(desc.clone()),
        });
        // C++: `font->height = fontChar->Get_Char_Height()` (W3DGameFont.cpp:71)
        // — the pixel cell height, not the point size.
        let height = font_data.get_metrics().height;

        Ok(Self {
            desc,
            height,
            font_data,
        })
    }

    /// Get font metrics
    pub fn get_metrics(&self) -> FontMetrics {
        self.font_data.get_metrics()
    }

    /// Measure the width of text when rendered with this font
    pub fn measure_text(&self, text: &str) -> i32 {
        self.font_data.measure_text(text)
    }

    /// Get the line height for this font
    pub fn get_line_height(&self) -> i32 {
        self.font_data.get_line_height()
    }

    /// Check if this font supports a specific character
    pub fn supports_char(&self, ch: char) -> bool {
        self.font_data.supports_char(ch)
    }
}

/// Font library for managing loaded fonts
///
/// This provides a centralized system for loading, caching, and accessing fonts.
/// Fonts are cached and reference-counted to avoid duplicate loading.
// Mutable cache, traversal and statistics belong to this library. Every
// mutation requires &mut self; the legacy global accessor retains its outer
// lock, but an independently owned FontLibrary needs no interior mutability.
pub struct FontLibrary {
    /// Cache of loaded fonts, keyed by FontDesc
    font_cache: HashMap<FontDesc, Weak<GameFont>>,
    /// Insertion-ordered list of loaded fonts
    font_order: Vec<FontDesc>,
    /// Whether the library has been initialized
    initialized: bool,
    /// Statistics for debugging and monitoring
    cache_hits: u64,
    cache_misses: u64,
}

impl FontLibrary {
    /// Create a new font library
    pub fn new() -> Self {
        Self {
            font_cache: HashMap::new(),
            font_order: Vec::new(),
            initialized: false,
            cache_hits: 0,
            cache_misses: 0,
        }
    }

    /// Get a font matching the specified description
    ///
    /// This method will first check the cache, and if not found, will load
    /// the font and add it to the cache.
    ///
    /// # Arguments
    /// * `desc` - Font description specifying the desired font
    ///
    /// # Returns
    /// * `Ok(Arc<GameFont>)` - Shared reference to the font
    /// * `Err(FontError)` - If the font cannot be loaded
    pub fn get_font(&mut self, desc: &FontDesc) -> Result<Arc<GameFont>, FontError> {
        self.get_font_from_source(desc, None)
    }

    /// The caller owns the selected immutable face and its invalidation.
    /// The renderer clears this instance's cache when registration changes.
    pub(super) fn get_font_with_face(
        &mut self,
        desc: &FontDesc,
        face: &Arc<MeasurementFace>,
    ) -> Result<Arc<GameFont>, FontError> {
        self.get_font_from_source(desc, Some(face))
    }

    fn get_font_from_source(
        &mut self,
        desc: &FontDesc,
        face: Option<&Arc<MeasurementFace>>,
    ) -> Result<Arc<GameFont>, FontError> {
        if !self.initialized {
            return Err(FontError::NotInitialized);
        }

        // Validate parameters
        if desc.name.is_empty() || desc.size <= 0 {
            return Err(FontError::InvalidParameters(format!(
                "Invalid font parameters: name='{}', size={}",
                desc.name, desc.size
            )));
        }

        let cache = &mut self.font_cache;
        let order = &mut self.font_order;

        // Check if font is already cached
        if let Some(weak_font) = cache.get(desc) {
            if let Some(font) = weak_font.upgrade() {
                self.cache_hits += 1;
                return Ok(font);
            } else {
                // Weak reference is dead, remove it
                cache.remove(desc);
                order.retain(|entry| entry != desc);
            }
        }

        // Font not in cache or weak reference is dead, load it
        self.cache_misses += 1;

        let game_font = GameFont::with_font(desc.clone(), face.cloned())
            .map_err(|e| FontError::LoadError(e.to_string()))?;

        let font_arc = Arc::new(game_font);
        cache.insert(desc.clone(), Arc::downgrade(&font_arc));
        if !order.contains(desc) {
            order.push(desc.clone());
        }

        Ok(font_arc)
    }

    /// Get the first loaded font description.
    pub fn first_font_desc(&self) -> Option<FontDesc> {
        let cache = &self.font_cache;
        cache.keys().next().cloned()
    }

    /// Get all font descriptions currently loaded
    pub fn get_loaded_fonts(&self) -> Vec<FontDesc> {
        let cache = &self.font_cache;
        cache.keys().cloned().collect()
    }

    /// Get the number of fonts currently cached
    pub fn get_count(&self) -> usize {
        let order = &self.font_order;
        order.len()
    }

    /// Clean up dead weak references from the cache
    pub fn cleanup_cache(&mut self) {
        let cache = &mut self.font_cache;
        cache.retain(|_, weak_ref| weak_ref.strong_count() > 0);
        let order = &mut self.font_order;
        order.retain(|desc| {
            cache
                .get(desc)
                .map(|weak_ref| weak_ref.strong_count() > 0)
                .unwrap_or(false)
        });
    }

    /// Get cache statistics
    pub fn get_cache_stats(&self) -> (u64, u64) {
        let hits = self.cache_hits;
        let misses = self.cache_misses;
        (hits, misses)
    }

    /// Clear all fonts from the cache
    pub fn clear_cache(&mut self) {
        let cache = &mut self.font_cache;
        cache.clear();
        let order = &mut self.font_order;
        order.clear();
    }

    /// C++-style font lookup by name/size/bold.
    pub fn get_font_by_name(
        &mut self,
        name: &str,
        point_size: i32,
        bold: bool,
    ) -> Result<Arc<GameFont>, FontError> {
        let desc = FontDesc::new(name, point_size, bold);
        self.get_font(&desc)
    }

    /// C++ FontLibrary::linkFont prepends new allocations to the list head.
    pub fn first_font(&mut self) -> Option<Arc<GameFont>> {
        self.cleanup_cache();
        let order = &self.font_order;
        let desc = order.last()?.clone();
        self.get_font(&desc).ok()
    }

    /// Return the next font after the provided font description.
    pub fn next_font(&mut self, current: &FontDesc) -> Option<Arc<GameFont>> {
        self.cleanup_cache();
        let order = &self.font_order;
        let index = order.iter().position(|desc| desc == current)?;
        let next = order.get(index.checked_sub(1)?)?.clone();
        self.get_font(&next).ok()
    }
}

impl Default for FontLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for FontLibrary {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.init_mut()
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.reset_mut()
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.update_mut()
    }
}

impl FontLibrary {
    /// Initialize the font library (mutable version for direct initialization)
    pub fn init_mut(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Initializing font library");

        // In a real implementation, this would initialize platform-specific
        // font loading systems (DirectWrite, FreeType, etc.)
        self.initialized = true;

        log::info!("Font library initialized successfully");
        Ok(())
    }

    /// Reset the font library (mutable version)
    pub fn reset_mut(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Resetting font library");

        self.clear_cache();
        self.cache_hits = 0;
        self.cache_misses = 0;

        log::info!("Font library reset successfully");
        Ok(())
    }

    /// Update the font library (mutable version)
    pub fn update_mut(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        // Periodic cleanup of dead weak references
        self.cleanup_cache();
        Ok(())
    }

    /// Shutdown the font library
    pub fn shutdown(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Shutting down font library");

        let (hits, misses) = self.get_cache_stats();
        log::info!(
            "Font library cache stats - Hits: {}, Misses: {}",
            hits,
            misses
        );

        self.clear_cache();
        self.initialized = false;

        log::info!("Font library shutdown completed");
        Ok(())
    }
}

/// Font library handle: live GameClient field, else cfg(test) TLS, else ephemeral.
#[cfg(test)]
thread_local! {
    static TEST_FONT_LIBRARY: std::cell::RefCell<Option<std::sync::Arc<std::sync::Mutex<FontLibrary>>>> =
        const { std::cell::RefCell::new(None) };
}

fn font_library_handle() -> std::sync::Arc<std::sync::Mutex<FontLibrary>> {
    #[cfg(test)]
    {
        return TEST_FONT_LIBRARY.with(|slot| {
            slot.borrow_mut()
                .get_or_insert_with(|| {
                    std::sync::Arc::new(std::sync::Mutex::new(FontLibrary::new()))
                })
                .clone()
        });
    }
    #[cfg(not(test))]
    {
        std::sync::Arc::new(std::sync::Mutex::new(FontLibrary::new()))
    }
}

/// Handle to the font library for this client (or test/ephemeral fallback).
pub fn get_font_library() -> std::sync::Arc<std::sync::Mutex<FontLibrary>> {
    font_library_handle()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generals_bold_measurement_uses_the_same_real_face_as_arial_bold() {
        crate::test_support::ensure_ambient_host();
        // C++ resolves Generals -> Arial before selecting FW_BOLD.
        let generals = DefaultFontData::new(FontDesc::new("Generals", 20, true));
        let arial = DefaultFontData::new(FontDesc::new("Arial", 20, true));
        let regular = DefaultFontData::new(FontDesc::new("Arial", 20, false));
        assert!(
            generals.font.is_some() && arial.font.is_some() && regular.font.is_some(),
            "real regular/bold fonts are required for this weight parity regression"
        );
        let label = "fiftill";
        let bold_width = arial.measure_text(label);
        assert_ne!(
            bold_width,
            regular.measure_text(label),
            "fixture must distinguish real font weights"
        );
        assert_eq!(
            generals.measure_text(label),
            bold_width,
            "Generals bold must measure through the same face the renderer uses"
        );
        assert_eq!(
            generals.desc.name, "Generals",
            "authored identity is retained"
        );
    }

    #[test]
    fn generals_family_resolution_keeps_authored_identity_and_windows_bold_path() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(resolved_font_family("Generals"), "Arial");
        assert_eq!(resolved_font_family("generals"), "Arial");
        assert_eq!(resolved_font_family("Courier New"), "Courier New");
        let bold = candidate_font_paths("Generals", true);
        let regular = candidate_font_paths("Generals", false);
        assert!(
            bold.iter()
                .any(|path| path == std::path::Path::new("C:/Windows/Fonts/arialbd.ttf"))
        );
        assert!(
            regular
                .iter()
                .any(|path| path == std::path::Path::new("C:/Windows/Fonts/arial.ttf"))
        );
        let generals = GameFont::new(FontDesc::new("Generals", 15, false)).unwrap();
        let arial = GameFont::new(FontDesc::new("Arial", 15, false)).unwrap();
        assert_eq!(
            generals.measure_text("PLAY GAME"),
            arial.measure_text("PLAY GAME")
        );
        assert_eq!(generals.desc.name, "Generals");
    }

    #[test]
    fn test_font_desc_creation() {
        crate::test_support::ensure_ambient_host();
        let desc = FontDesc::new("Arial", 12, false);
        assert_eq!(desc.name, "Arial");
        assert_eq!(desc.size, 12);
        assert!(!desc.bold);
    }

    #[test]
    fn test_font_desc_default() {
        crate::test_support::ensure_ambient_host();
        let desc = FontDesc::default();
        assert_eq!(desc.name, "Arial");
        assert_eq!(desc.size, 12);
        assert!(!desc.bold);
    }

    #[test]
    fn test_game_font_creation() {
        crate::test_support::ensure_ambient_host();
        let desc = FontDesc::new("Times New Roman", 14, true);
        let font = GameFont::new(desc.clone()).unwrap();
        assert_eq!(font.desc, desc);
        // C++ GameFont::height = Get_Char_Height() pixel cell (W3DGameFont.cpp:71),
        // always >= the MulDiv(point, 96, 72) pixel em.
        assert_eq!(font.height, font.get_metrics().height);
        assert!(font.height >= font_pixel_size(14));
    }

    #[test]
    fn test_font_library_init() {
        crate::test_support::ensure_ambient_host();
        let mut library = FontLibrary::new();
        assert!(library.init().is_ok());
        assert!(library.initialized);
    }

    #[test]
    fn test_font_library_get_font_before_init() {
        crate::test_support::ensure_ambient_host();
        let mut library = FontLibrary::new();
        let desc = FontDesc::new("Arial", 12, false);
        let result = library.get_font(&desc);
        assert!(matches!(result, Err(FontError::NotInitialized)));
    }

    #[test]
    fn test_font_library_get_font_invalid_params() {
        crate::test_support::ensure_ambient_host();
        let mut library = FontLibrary::new();
        library.init().unwrap();

        let desc = FontDesc::new("", 12, false);
        let result = library.get_font(&desc);
        assert!(matches!(result, Err(FontError::InvalidParameters(_))));

        let desc = FontDesc::new("Arial", 0, false);
        let result = library.get_font(&desc);
        assert!(matches!(result, Err(FontError::InvalidParameters(_))));
    }

    #[test]
    fn test_font_library_caching() {
        crate::test_support::ensure_ambient_host();
        let mut library = FontLibrary::new();
        library.init().unwrap();

        let desc = FontDesc::new("Arial", 12, false);

        // First call should be a cache miss
        let font1 = library.get_font(&desc).unwrap();
        let (hits, misses) = library.get_cache_stats();
        assert_eq!(hits, 0);
        assert_eq!(misses, 1);

        // Second call should be a cache hit
        let font2 = library.get_font(&desc).unwrap();
        let (hits, misses) = library.get_cache_stats();
        assert_eq!(hits, 1);
        assert_eq!(misses, 1);

        // Should be the same Arc
        assert!(Arc::ptr_eq(&font1, &font2));
    }

    #[test]
    fn test_font_metrics() {
        crate::test_support::ensure_ambient_host();
        let desc = FontDesc::new("Arial", 16, false);
        let font = GameFont::new(desc).unwrap();
        let metrics = font.get_metrics();

        assert!(metrics.height >= font_pixel_size(16));
        assert!(metrics.ascent > 0);
        assert!(metrics.descent <= 0);
        assert!(metrics.average_width > 0);
    }

    #[test]
    fn test_text_measurement() {
        crate::test_support::ensure_ambient_host();
        let desc = FontDesc::new("Arial", 12, false);
        let font = GameFont::new(desc).unwrap();

        let width1 = font.measure_text("Hello");
        let width2 = font.measure_text("Hello World");

        assert!(width1 > 0);
        assert!(width2 > width1);
    }

    #[test]
    fn test_font_library_cleanup() {
        crate::test_support::ensure_ambient_host();
        let mut library = FontLibrary::new();
        library.init().unwrap();

        let desc = FontDesc::new("Arial", 12, false);

        {
            let _font = library.get_font(&desc).unwrap();
            assert_eq!(library.get_count(), 1);
        } // font goes out of scope here

        library.cleanup_cache();
        assert_eq!(library.get_count(), 0);
    }

    #[test]
    fn test_font_library_reset() {
        crate::test_support::ensure_ambient_host();
        let mut library = FontLibrary::new();
        library.init().unwrap();

        let desc = FontDesc::new("Arial", 12, false);
        let _font = library.get_font(&desc).unwrap();

        assert_eq!(library.get_count(), 1);
        let (hits, misses) = library.get_cache_stats();
        assert!(misses > 0);

        library.reset().unwrap();

        assert_eq!(library.get_count(), 0);
        let (hits, misses) = library.get_cache_stats();
        assert_eq!(hits, 0);
        assert_eq!(misses, 0);
    }

    #[test]
    fn test_global_font_library() {
        crate::test_support::ensure_ambient_host();
        let library_handle = get_font_library();
        let mut library = library_handle.lock().unwrap_or_else(|e| e.into_inner());
        assert!(library.init().is_ok());

        let desc = FontDesc::new("Arial", 12, false);
        let font = library.get_font(&desc).unwrap();
        assert_eq!(font.desc.name, "Arial");
    }
}

#[cfg(test)]
#[path = "font/owned_library_api_tests.rs"]
mod owned_library_api_tests;

#[cfg(test)]
mod cpp_head_traversal_tests;
