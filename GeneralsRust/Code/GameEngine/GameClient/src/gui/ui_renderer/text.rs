//! Font system initialization, glyph rasterization, CPU canvas placement, and
//! `text_atlas` integration for `UIRenderer`.

use std::collections::HashMap;
use std::sync::Arc;

use cosmic_text::{
    Attrs, Buffer as TextBuffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, Stretch,
    Style, SwashCache, Weight, Wrap,
};
use glam::Vec2;

use super::textures::UiTextureUpload;
use super::{
    Result, TextAlignment, TextLayout, UIRect, UIRenderer, UIRendererError, VerticalAlignment,
    text_atlas,
};

/// Place a rasterized glyph sample into the text texture. C++
/// `FontCharsClass::Blit_Char` writes glyph pixels into its A4R4G4B4 surface;
/// the wgpu surface keeps full RGBA coverage and composites overlapping glyphs.
pub(super) fn composite_glyph_pixel(dst: &mut [u8], src: [u8; 4]) {
    let src_a = src[3] as f32 / 255.0;
    if src_a == 0.0 {
        return;
    }
    let dst_a = dst[3] as f32 / 255.0;
    let out_a = src_a + dst_a * (1.0 - src_a);
    for channel in 0..3 {
        let color =
            (src[channel] as f32 * src_a + dst[channel] as f32 * dst_a * (1.0 - src_a)) / out_a;
        dst[channel] = color.round() as u8;
    }
    dst[3] = (out_a * 255.0).round() as u8;
}

// Cosmic-text's mask rasterization ignores the base color alpha. Apply it to
// the composed sentence instead, matching the alpha-modulated textured quad.
fn text_quad_color(color: [f32; 4]) -> [f32; 4] {
    [1.0, 1.0, 1.0, color[3].clamp(0.0, 1.0)]
}

pub(super) struct TextCanvas {
    pub(super) pixels: Vec<u8>,
    pub(super) relative_quad: UIRect,
}

// CPU placement is shared by texture upload and the raster regressions.
pub(super) fn prepare_text_canvas(
    layout: &TextLayout,
    wrap_mode: Wrap,
    pixels: Vec<(i32, i32, [u8; 4])>,
    ink_bounds: [i32; 4],
    logical_size: (i32, i32),
) -> TextCanvas {
    let [min_x, min_y, max_x, max_y] = ink_bounds;
    let canvas_width = layout.bounds.width.ceil().clamp(1.0, 2048.0) as u32;
    let canvas_height = layout.bounds.height.ceil().clamp(1.0, 512.0) as u32;
    // C++ Get_Text_Extents uses advances and CharHeight, not cropped ink.
    // Preserve the raster's bearings within that logical cell. DisplayString
    // has already centered the cell when this layout is Left/Top.
    let (text_width, text_height) = logical_size;

    // Alignment is computed against the authored bounds (C++
    // `text_x += (width / 2) - (text_width / 2)`), so overflowing text
    // spills out of the rect instead of being squeezed or clipped.
    let bounds_width = layout.bounds.width.ceil() as i32;
    let bounds_height = layout.bounds.height.ceil() as i32;
    let x_offset = match layout.alignment {
        TextAlignment::Left => 0,
        TextAlignment::Center => bounds_width / 2 - text_width / 2,
        TextAlignment::Right => bounds_width - text_width,
        TextAlignment::Justify => 0,
    };
    let y_offset = match layout.vertical_alignment {
        VerticalAlignment::Top => 0,
        VerticalAlignment::Middle => bounds_height / 2 - text_height / 2,
        VerticalAlignment::Bottom => bounds_height - text_height,
    };

    // The atlas canvas covers bounds ∪ placed-glyph-extent, like C++
    // Store_GDI_Char which measures each glyph's real bitmap
    // (GetTextExtentPoint32W) instead of guessing an advance. Wrapped
    // layouts stay bounds-fitted — wrapping is their contract.
    let (canvas_origin_x, canvas_origin_y, quad_width, quad_height) = if wrap_mode == Wrap::Word {
        (0, 0, canvas_width, canvas_height)
    } else {
        let left = (min_x + x_offset).min(0);
        let top = (min_y + y_offset).min(0);
        let right = (max_x + x_offset + 1).max(canvas_width as i32);
        let bottom = (max_y + y_offset + 1).max(canvas_height as i32);
        let width = (right - left).clamp(1, 2048);
        let height = (bottom - top).clamp(1, 512);
        (left, top, width as u32, height as u32)
    };
    let canvas_width = quad_width;
    let canvas_height = quad_height;
    let mut canvas = vec![0u8; canvas_width as usize * canvas_height as usize * 4];

    for (x, y, src) in pixels {
        let dst_x = x + x_offset - canvas_origin_x;
        let dst_y = y + y_offset - canvas_origin_y;
        if dst_x < 0 || dst_y < 0 || dst_x >= canvas_width as i32 || dst_y >= canvas_height as i32 {
            continue;
        }

        let pixel_index = (dst_y as usize * canvas_width as usize + dst_x as usize) * 4;
        let dst = &mut canvas[pixel_index..pixel_index + 4];
        composite_glyph_pixel(dst, src);
    }
    TextCanvas {
        pixels: canvas,
        relative_quad: UIRect::new(
            canvas_origin_x as f32,
            canvas_origin_y as f32,
            canvas_width as f32,
            canvas_height as f32,
        ),
    }
}

// The actual constructor's CPU buffer boundary, before GPU allocation.
// Keep the original metrics; draw_text_with_font supplies actual text later.
pub(super) fn initialize_font_text_buffer() -> TextBuffer {
    // C++ sentence/font allocation does not shape text before a face and
    // sentence are supplied (render2dsentence.cpp:25-48, 70-75, 1136-1146).
    TextBuffer::new_empty(Metrics::new(14.0, 16.0))
}

/// cosmic_text layout state. `FontSystem` / `SwashCache` / `TextBuffer` are
/// `Send + !Sync` (interior `RefCell`). UIRenderer serializes them with
/// `Mutex<FontRuntime>` instead of an `unsafe impl Sync`.
pub(super) struct FontRuntime {
    pub(super) font_system: FontSystem,
    pub(super) swash_cache: SwashCache,
    pub(super) text_buffer: TextBuffer,
    registered_fonts: HashMap<String, RegisteredFontSource>,
    registration_epoch: u64,
    registered_font_faces:
        HashMap<cosmic_text::fontdb::ID, Arc<super::super::font::MeasurementFace>>,
    measurement_fonts: super::super::font::FontLibrary,
}

struct RegisteredFontSource {
    // Distinct per-instance family identity gives explicitly loaded bytes
    // priority over an installed system face with the same authored name.
    family: String,
    face_ids: Vec<cosmic_text::fontdb::ID>,
}

pub(super) struct RasterizedText {
    pub(super) pixels: Vec<(i32, i32, [u8; 4])>,
    pub(super) ink_bounds: [i32; 4],
    pub(super) logical_size: (i32, i32),
}

impl FontRuntime {
    pub(super) fn new(font_system: FontSystem, text_buffer: TextBuffer) -> Self {
        let mut measurement_fonts = super::super::font::FontLibrary::new();
        measurement_fonts
            .init_mut()
            .expect("font measurement library initialization");
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            text_buffer,
            registered_fonts: HashMap::new(),
            registration_epoch: 0,
            registered_font_faces: HashMap::new(),
            measurement_fonts,
        }
    }

    fn registered_key(name: &str) -> String {
        super::super::font::resolved_font_family(name).to_lowercase()
    }

    // The public renderer and CPU regressions use this same registration.
    pub(super) fn load_font(&mut self, name: &str, font_data: &[u8]) -> Result<()> {
        let epoch = self.registration_epoch.checked_add(1).ok_or_else(|| {
            UIRendererError::FontError("Font registration identity exhausted".to_string())
        })?;
        let key = Self::registered_key(name);
        let family = format!("__generals_memory_font_{epoch}");
        let mut database = self.font_system.db().clone();
        let bytes: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(font_data.to_vec());
        let loaded = database.load_font_source(cosmic_text::fontdb::Source::Binary(bytes));
        if loaded.is_empty() {
            return Err(UIRendererError::FontError(
                "Memory font has no supported render faces".to_string(),
            ));
        }
        let mut face_ids = Vec::with_capacity(loaded.len());
        let mut added_faces = Vec::with_capacity(loaded.len());
        for id in loaded {
            let mut info = database
                .face(id)
                .expect("just parsed memory font face")
                .clone();
            let parsed = super::super::font::measurement_face_from_database(&database, id)
                .ok_or_else(|| {
                    UIRendererError::FontError("Memory font face is unsupported".to_string())
                })?;
            let language = info.families[0].1;
            info.families.insert(0, (family.clone(), language));
            database.remove_face(id);
            let registered_id = database.push_face_info(info);
            face_ids.push(registered_id);
            added_faces.push((registered_id, parsed));
        }
        if let Some(previous) = self.registered_fonts.get(&key) {
            for id in &previous.face_ids {
                database.remove_face(*id);
            }
        }
        // Recreate all font/match/shape caches and fallback indices over the
        // existing database plus owned Binary bytes. This does not enumerate
        // system fonts or change the constructor's native source policy.
        let font_system =
            FontSystem::new_with_locale_and_db(self.font_system.locale().to_string(), database);
        let text_buffer = TextBuffer::new_empty(self.text_buffer.metrics());
        let swash_cache = SwashCache::new();

        // Both parsers and all replacement runtime objects are ready.
        // Only the new face batch was prepared; existing maps stay owned.
        if let Some(previous) = self.registered_fonts.remove(&key) {
            for id in previous.face_ids {
                self.registered_font_faces.remove(&id);
            }
        }
        self.registered_fonts
            .insert(key, RegisteredFontSource { family, face_ids });
        self.registered_font_faces.extend(added_faces);
        self.font_system = font_system;
        self.text_buffer = text_buffer;
        self.swash_cache = swash_cache;
        self.registration_epoch = epoch;
        self.measurement_fonts.clear_cache();
        Ok(())
    }

    pub(super) fn registered_font(
        &mut self,
        desc: &super::super::font::FontDesc,
    ) -> Option<Arc<super::super::font::GameFont>> {
        if self.registered_fonts.is_empty() {
            return None;
        }
        let registered = self
            .registered_fonts
            .get(&Self::registered_key(&desc.name))?;
        let families = [cosmic_text::fontdb::Family::Name(&registered.family)];
        let id = self.font_system.db().query(&cosmic_text::fontdb::Query {
            families: &families,
            weight: if desc.bold {
                Weight::BOLD
            } else {
                Weight::NORMAL
            },
            stretch: Stretch::Normal,
            style: Style::Normal,
        })?;
        let face = self.registered_font_faces.get(&id)?;
        self.measurement_fonts.get_font_with_face(desc, face).ok()
    }

    // The actual CPU block used by draw_text_with_font, without GPU upload.
    pub(super) fn raster_text(
        &mut self,
        text: &str,
        attrs: &Attrs<'_>,
        metrics: Metrics,
        canvas_size: (u32, u32),
        wrap_mode: Wrap,
        text_color: TextColor,
    ) -> RasterizedText {
        let mut pixels = Vec::<(i32, i32, [u8; 4])>::new();
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        let mut logical_width = 0;
        let mut logical_height = 0;
        let attrs = match attrs.family {
            Family::Name(name) => self
                .registered_fonts
                .get(&Self::registered_key(name))
                .map(|source| attrs.clone().family(Family::Name(&source.family)))
                .unwrap_or_else(|| attrs.clone()),
            _ => attrs.clone(),
        };
        let mut text_buffer = self.text_buffer.borrow_with(&mut self.font_system);
        text_buffer.set_metrics(metrics);
        text_buffer.set_size(Some(canvas_size.0 as f32), Some(canvas_size.1 as f32));
        text_buffer.set_wrap(wrap_mode);
        text_buffer.set_text(text, &attrs, Shaping::Advanced, None);
        text_buffer.shape_until_scroll(true);
        for run in text_buffer.layout_runs() {
            logical_width = logical_width.max(run.line_w.ceil() as i32);
            logical_height = logical_height.max((run.line_top + run.line_height).ceil() as i32);
        }
        text_buffer.draw(&mut self.swash_cache, text_color, |x, y, _w, _h, color| {
            let rgba = color.as_rgba();
            if rgba[3] == 0 {
                return;
            }
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            pixels.push((x, y, rgba));
        });
        RasterizedText {
            pixels,
            ink_bounds: [min_x, min_y, max_x, max_y],
            logical_size: (logical_width, logical_height),
        }
    }
}

/// Read-only font face database shared by every engine of one application
/// (the multi-instance host): scanning system fonts and parsing the game's
/// font files once instead of once per instance. Each renderer still owns its
/// own `FontSystem` (shaping/match caches) over a clone of the database.
#[derive(Default)]
struct SharedUiFontDatabase(std::sync::OnceLock<(String, cosmic_text::fontdb::Database)>);

/// Browser rendering has no access to the operating system's font database.
#[cfg(target_arch = "wasm32")]
fn load_ui_font_system() -> FontSystem {
    let mut database = cosmic_text::fontdb::Database::new();
    let source: Arc<dyn AsRef<[u8]> + Send + Sync> =
        Arc::new(super::super::font::BROWSER_FALLBACK_FONT);
    database.load_font_source(cosmic_text::fontdb::Source::Binary(source));
    database.set_sans_serif_family("Inter");
    database.set_serif_family("Inter");
    FontSystem::new_with_locale_and_db("en-US".to_owned(), database)
}

/// System fonts plus the game's font files, as the UI renderer has always loaded them.
#[cfg(not(target_arch = "wasm32"))]
fn load_ui_font_system() -> FontSystem {
    // `FontSystem::new()` scans every system font file serially on this
    // thread; cosmic-text's own documentation budgets "up to a second" in
    // release and "up to ten times longer" in debug builds
    // (cosmic-text-0.19.0/src/font/system.rs:186-190). That scan is the boot
    // cost previously attributed to font-library initialization — the C++
    // library never scans at all (FontLibrary::init is empty,
    // GameFont.cpp:135-138; fonts load lazily through GDI). The scan output
    // is fully determined by its input order, so the parse fans out onto
    // scoped workers and merges in exact scan order: the database is
    // byte-identical to the serial scan, only the wall-clock changes.
    let scan_start = std::time::Instant::now();
    // Same locale resolution as cosmic-text `FontSystem::new`
    // (cosmic-text-0.19.0/src/font/system.rs:421-426).
    let locale = sys_locale::get_locale().unwrap_or_else(|| {
        log::warn!("failed to get system locale, falling back to en-US");
        String::from("en-US")
    });
    let mut database = cosmic_text::fontdb::Database::new();
    super::font_scan::load_system_fonts_parallel(&mut database);
    let scanned_faces = database.len();
    // cosmic-text overrides these three generic families after the system
    // scan (cosmic-text-0.19.0/src/font/system.rs:205-207); cursive/fantasy
    // keep whatever the scan established, exactly as in `FontSystem::new`.
    database.set_monospace_family("Noto Sans Mono");
    database.set_sans_serif_family("Open Sans");
    database.set_serif_family("DejaVu Serif");
    let mut font_system = FontSystem::new_with_locale_and_db(locale, database);
    // C++ GDI resolved font families by name (render2dsentence.cpp:1477
    // `Create_GDI_Font(font_name)`). cosmic-text defaults `Family::SansSerif`
    // to "Fira Sans" (cosmic-text-0.10.0/src/font/system.rs:64), which is not
    // installed on typical systems — glyphs then come from an arbitrary
    // fallback face with wrong advances (the Arial-10 glyph corruption).
    // Register the game's font files so `Family::Name("Arial")` resolves to
    // real Arial (the same files the measuring side prefers).
    for path in super::super::font::font_atlas_files() {
        if let Ok(bytes) = std::fs::read(&path) {
            let source: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes);
            font_system
                .db_mut()
                .load_font_source(cosmic_text::fontdb::Source::Binary(source));
        }
    }
    log::info!(
        "UI font system scan: {} system faces in {}ms",
        scanned_faces,
        scan_start.elapsed().as_millis()
    );
    font_system
}

pub(in crate::gui) fn ui_font_system() -> FontSystem {
    let Some(services) = game_engine::common::common_services::try_common_services() else {
        return load_ui_font_system();
    };
    let shared = services
        .application
        .extension(SharedUiFontDatabase::default);
    let (locale, database) = shared.0.get_or_init(|| {
        let font_system = load_ui_font_system();
        (font_system.locale().to_string(), font_system.db().clone())
    });
    FontSystem::new_with_locale_and_db(locale.clone(), database.clone())
}

fn text_layout_cache_key(layout: &TextLayout, font_name: &str, bold: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    layout.text.hash(&mut hasher);
    font_name.hash(&mut hasher);
    bold.hash(&mut hasher);
    layout.font_size.to_bits().hash(&mut hasher);
    // Opacity is applied to the completed sentence quad, not baked into
    // individual glyphs: overlapping glyphs must fade as one surface.
    for channel in &layout.color[..3] {
        channel.to_bits().hash(&mut hasher);
    }
    layout.bounds.width.to_bits().hash(&mut hasher);
    layout.bounds.height.to_bits().hash(&mut hasher);
    std::mem::discriminant(&layout.alignment).hash(&mut hasher);
    std::mem::discriminant(&layout.vertical_alignment).hash(&mut hasher);
    layout.word_wrap.hash(&mut hasher);
    layout.single_line.hash(&mut hasher);
    hasher.finish()
}

impl UIRenderer {
    /// Add a text draw command (default game font: Arial regular — the C++
    /// fallback family, render2dsentence.cpp:1481).
    pub fn draw_text(&mut self, layout: &TextLayout, z_order: f32) -> Result<()> {
        self.draw_text_with_font(layout, "Arial", false, z_order)
    }

    /// Add a text draw command with an explicit game font (C++ renders gadget
    /// text with the window's GameFont family and weight).
    pub fn draw_text_with_font(
        &mut self,
        layout: &TextLayout,
        font_name: &str,
        bold: bool,
        z_order: f32,
    ) -> Result<()> {
        // C++ `Create_GDI_Font` aliases the "Generals" family to Arial
        // (render2dsentence.cpp:1481-1486); no font family named "Generals"
        // exists in the database, so resolve it before matching.
        let font_name = super::super::font::resolved_font_family(font_name);
        if layout.text.is_empty()
            || layout.bounds.width <= 0.0
            || layout.bounds.height <= 0.0
            || layout.color[3].clamp(0.0, 1.0) == 0.0
        {
            return Ok(());
        }
        if self.projection.start.is_some() {
            // Keep the command index so subsequent scissor writes and label
            // ordering work without rasterizing a second copy into the atlas.
            let index = self.frame_buffers.queued_draws.len();
            self.draw_rect(layout.bounds, [0.; 4], z_order);
            if self.frame_buffers.queued_draws.len() > index {
                self.projection
                    .labels
                    .push((index, layout.clone(), font_name.into(), bold));
            }
            return Ok(());
        }
        let cache_key = text_layout_cache_key(layout, font_name, bold);
        if let Some(slot) = self.text_atlas.get(cache_key) {
            self.draw_text_slot(layout, slot, z_order);
            return Ok(());
        }

        let canvas_width = layout.bounds.width.ceil().max(1.0).min(2048.0) as u32;
        let canvas_height = layout.bounds.height.ceil().max(1.0).min(512.0) as u32;
        let metrics = Metrics::new(layout.font_size.max(1.0), (layout.font_size * 1.2).max(1.0));
        let wrap_mode = if layout.word_wrap && !layout.single_line {
            Wrap::Word
        } else {
            Wrap::None
        };
        let text = if layout.single_line {
            layout.text.replace('\r', "").replace('\n', " ")
        } else {
            layout.text.clone()
        };

        // C++ renders gadget text with the window's GameFont family and weight
        // (Create_GDI_Font: `CreateFont(..., bold ? FW_BOLD : FW_NORMAL, ...,
        // font_name)`, render2dsentence.cpp:1507-1512).
        let attrs = Attrs::new()
            .family(if font_name.is_empty() {
                Family::SansSerif
            } else {
                Family::Name(font_name)
            })
            .weight(if bold { Weight::BOLD } else { Weight::NORMAL })
            .stretch(Stretch::Normal)
            .style(Style::Normal);
        let text_color = TextColor::rgba(
            (layout.color[0].clamp(0.0, 1.0) * 255.0) as u8,
            (layout.color[1].clamp(0.0, 1.0) * 255.0) as u8,
            (layout.color[2].clamp(0.0, 1.0) * 255.0) as u8,
            255,
        );

        let raster = self.font_runtime.get_mut().raster_text(
            &text,
            &attrs,
            metrics,
            (canvas_width, canvas_height),
            wrap_mode,
            text_color,
        );
        if raster.pixels.is_empty() {
            return Ok(());
        }

        let canvas = prepare_text_canvas(
            layout,
            wrap_mode,
            raster.pixels,
            raster.ink_bounds,
            raster.logical_size,
        );
        let upload = UiTextureUpload {
            device: &self.device,
            queue: &self.queue,
            default_texture: &self.default_texture,
        };
        let slot = self.text_atlas.insert(
            &self.device,
            &self.queue,
            cache_key,
            canvas.relative_quad,
            &canvas.pixels,
            |width, height, pixels| upload.create_rgba(width, height, pixels),
        );
        self.draw_text_slot(layout, slot, z_order);
        Ok(())
    }

    /// Queue a cached label. The slot stores canvas offsets RELATIVE to
    /// `layout.bounds`: the same text drawn elsewhere must land at the new
    /// position (an absolute quad re-renders identical text at the first
    /// location it was rasterized at, i.e. jumping text).
    fn draw_text_slot(
        &mut self,
        layout: &TextLayout,
        slot: text_atlas::TextAtlasEntry,
        z_order: f32,
    ) {
        let quad = UIRect::new(
            layout.bounds.x + slot.quad.x,
            layout.bounds.y + slot.quad.y,
            slot.quad.width,
            slot.quad.height,
        );
        self.draw_textured_rect(
            quad,
            slot.texture,
            text_quad_color(layout.color),
            slot.uv,
            z_order,
        );
    }

    /// Text pages currently allocated and labels they (or standalone
    /// textures) hold.
    pub fn text_cache_stats(&self) -> (usize, usize) {
        (self.text_atlas.page_count(), self.text_atlas.label_count())
    }

    /// Load a font from file
    pub fn load_font(&mut self, name: &str, font_data: &[u8]) -> Result<()> {
        self.font_runtime.get_mut().load_font(name, font_data)?;
        // A cached label may have the same authored name/size but new bytes.
        self.text_atlas.clear();
        Ok(())
    }

    /// Resolve an explicitly registered face through this renderer's owner.
    pub(in crate::gui) fn registered_font(
        &mut self,
        desc: &super::super::font::FontDesc,
    ) -> Option<Arc<super::super::font::GameFont>> {
        self.font_runtime.get_mut().registered_font(desc)
    }

    /// Draw text at a position (convenience wrapper). Default game font
    /// (Arial regular — the C++ fallback family, render2dsentence.cpp:1481).
    pub fn draw_text_simple(
        &mut self,
        text: &str,
        position: Vec2,
        font_size: f32,
        color: [f32; 4],
    ) -> Result<()> {
        self.draw_text_simple_named(text, position, font_size, color, "Arial", false)
    }

    /// Draw text with an explicit game font. `font_size` is the POINT size;
    /// it is converted to the GDI pixel em here (MulDiv(point, 96, 72),
    /// render2dsentence.cpp:1492) so measure and raster agree.
    pub fn draw_text_simple_named(
        &mut self,
        text: &str,
        position: Vec2,
        point_size: f32,
        color: [f32; 4],
        font_name: &str,
        bold: bool,
    ) -> Result<()> {
        let px = super::super::font::font_pixel_size(point_size.max(1.0) as i32) as f32;
        let char_width = px * 0.6;
        let text_width = text.chars().count() as f32 * char_width;

        let layout = TextLayout {
            text: text.to_string(),
            font_size: px,
            color,
            bounds: UIRect::new(position.x, position.y, text_width, (px * 1.2).ceil()),
            alignment: TextAlignment::Left,
            vertical_alignment: VerticalAlignment::Top,
            word_wrap: false,
            single_line: true,
        };

        self.draw_text_with_font(&layout, font_name, bold, 0.0)
    }

    /// Draw text at a position with scissor support.
    pub fn draw_text_simple_with_scissor(
        &mut self,
        text: &str,
        position: Vec2,
        font_size: f32,
        color: [f32; 4],
        scissor: UIRect,
    ) -> Result<()> {
        let first = self.frame_buffers.queued_draws.len();
        self.draw_text_simple(text, position, font_size, color)?;
        self.apply_scissor_from(first, Some(scissor));
        Ok(())
    }

    /// Draw text with an explicit game font and scissor support.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_simple_named_with_scissor(
        &mut self,
        text: &str,
        position: Vec2,
        point_size: f32,
        color: [f32; 4],
        font_name: &str,
        bold: bool,
        scissor: UIRect,
    ) -> Result<()> {
        let first = self.frame_buffers.queued_draws.len();
        self.draw_text_simple_named(text, position, point_size, color, font_name, bold)?;
        self.apply_scissor_from(first, Some(scissor));
        Ok(())
    }
}
