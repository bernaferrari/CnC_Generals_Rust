//! # UI Renderer
//!
//! WGPU-based immediate mode UI rendering system that matches the original
//! Command & Conquer Generals GUI rendering capabilities.
//!
//! Features:
//! - Immediate mode rendering with retained batching
//! - Text rendering with font support
//! - Image/texture rendering with alpha blending
//! - Window hierarchy rendering with proper Z-ordering
//! - Animation support for transitions and effects
//! - Multi-sampling anti-aliasing support
//! - Hardware-accelerated rendering on all platforms

use bytemuck::{Pod, Zeroable};
use cosmic_text::{
    Attrs, Buffer as TextBuffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, Stretch,
    Style, SwashCache, Weight, Wrap,
};
use glam::{Mat4, Vec2, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use thiserror::Error;
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, Buffer, BufferBindingType, BufferDescriptor, BufferUsages,
    Color, ColorTargetState, ColorWrites, CommandEncoder, Device, FragmentState, LoadOp,
    MultisampleState, Operations, PipelineLayoutDescriptor, PolygonMode, PrimitiveState,
    PrimitiveTopology, Queue, RenderPass, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor,
    ShaderModule, ShaderSource, ShaderStages, StoreOp, Texture, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor, TextureViewDimension, VertexBufferLayout, VertexState, VertexStepMode,
};

/// UI Renderer errors
#[derive(Error, Debug)]
pub enum UIRendererError {
    #[error("WGPU error: {0}")]
    WgpuError(String),
    #[error("Font loading error: {0}")]
    FontError(String),
    #[error("Texture loading error: {0}")]
    TextureError(String),
    #[error("Shader compilation error: {0}")]
    ShaderError(String),
    #[error("Buffer creation error: {0}")]
    BufferError(String),
    #[error("Invalid parameters: {0}")]
    InvalidParameters(String),
}

type Result<T> = std::result::Result<T, UIRendererError>;

/// Place a rasterized glyph sample into the text texture. C++
/// `FontCharsClass::Blit_Char` writes glyph pixels into its A4R4G4B4 surface;
/// the wgpu surface keeps full RGBA coverage and composites overlapping glyphs.
fn composite_glyph_pixel(dst: &mut [u8], src: [u8; 4]) {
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

struct TextCanvas {
    pixels: Vec<u8>,
    relative_quad: UIRect,
}

// CPU placement is shared by texture upload and the raster regressions.
fn prepare_text_canvas(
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

/// Vertex data for UI rendering
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct UIVertex {
    pub position: [f32; 3],  // xyz
    pub tex_coord: [f32; 2], // uv
    pub color: [f32; 4],     // rgba
}

/// Instance data for batched rendering
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct UIInstance {
    transform: [[f32; 4]; 4], // 4x4 transformation matrix
    color_modifier: [f32; 4], // rgba color modification
    texture_rect: [f32; 4],   // texture coordinates (uvst)
}

/// Uniform data for global rendering parameters
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct UIUniforms {
    view_projection: [[f32; 4]; 4], // 4x4 view-projection matrix
    screen_size: [f32; 2],          // screen width, height
    time: f32,                      // current time for animations
    _padding: f32,
}

/// Drawing command for batched rendering
#[derive(Debug, Clone)]
pub struct UIDrawCommand {
    pub vertices: Vec<UIVertex>,
    pub indices: Vec<u32>,
    pub texture: Option<Arc<TextureView>>,
    pub blend_mode: UIBlendMode,
    pub scissor_rect: Option<UIRect>,
    pub z_order: f32,
}

/// Blend modes for UI rendering
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UIBlendMode {
    Alpha,
    Additive,
    Multiply,
    Screen,
    None,
    Grayscale,
}

/// Rectangle for UI elements
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UIRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl UIRect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }

    pub fn intersects(&self, other: &UIRect) -> bool {
        self.x < other.x + other.width
            && self.x + self.width > other.x
            && self.y < other.y + other.height
            && self.y + self.height > other.y
    }
}

/// Text layout information
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    pub text: String,
    /// Pixel em height (C++ GDI: MulDiv(point, 96, 72)).
    pub font_size: f32,
    pub color: [f32; 4],
    pub bounds: UIRect,
    pub alignment: TextAlignment,
    pub vertical_alignment: VerticalAlignment,
    pub word_wrap: bool,
    pub single_line: bool,
}

/// Draws produced by the original WND callbacks during a host overlay pass.
/// Vertex indices refer to the borrowed frame buffer, never a prior frame.
pub struct WindowPaint<'a> {
    pub vertices: &'a [UIVertex],
    pub indices: &'a [u32],
    pub texture: Option<&'a TextureView>,
    pub video: Option<(u32, u32, &'a [u8])>,
    /// The resolved game font and weight must match the metrics used by WND.
    pub text: Option<(&'a TextLayout, &'a str, bool)>,
    pub blend: UIBlendMode,
    pub clip: Option<UIRect>,
}

/// A delegated callback occupies the same position as its WND paint would.
pub enum WindowOutput<'a> {
    Paint(WindowPaint<'a>),
    Control(i32),
    Image(&'a WindowImage, &'a TextureView, Option<UIRect>),
}

/// Clipped DrawImage coordinates before GPU tessellation. Both hosts use the
/// same gamma, atlas rotation and per-window opacity from the display.
pub struct WindowImage {
    pub rect: UIRect,
    pub uv: UIRect,
    pub color: [f32; 4],
    pub rotated: bool,
    pub blend: UIBlendMode,
}

impl WindowImage {
    fn vertices(&self) -> [UIVertex; 4] {
        let UIRect { x, y, width, height } = self.rect;
        let uv = self.uv;
        let (u, v, r, b) = (uv.x, uv.y, uv.x + uv.width, uv.y + uv.height);
        let coords = if self.rotated {
            [[r, v], [r, b], [u, b], [u, v]]
        } else {
            [[u, v], [r, v], [r, b], [u, b]]
        };
        let points = [[x, y], [x + width, y], [x + width, y + height], [x, y + height]];
        std::array::from_fn(|i| UIVertex {
            position: [points[i][0], points[i][1], 0.0],
            tex_coord: coords[i],
            color: self.color,
        })
    }
}

#[derive(Default)]
struct WindowProjection {
    start: Option<usize>,
    controls: Vec<(usize, i32)>,
    images: Vec<(usize, WindowImage)>,
    defer_images: bool,
    labels: Vec<(usize, TextLayout, Box<str>, bool)>,
    video: HashMap<TextureView, (u32, u32, Vec<u8>)>,
}

/// Screen-space InGameUI::postDraw output belongs to the last client update.
/// Retain it between faster host repaints without rerunning the HUD clock.
#[derive(Default)]
struct ScreenHud {
    world_epoch: u64,
    buffers: UIFrameBuffers,
    projection: WindowProjection,
}

/// Per-frame CPU-side UI command state.
///
/// The Main host updates some presentation UI (selection bars and drawable
/// icon UI) before the WGPU post-scene overlay pass starts.  Those commands
/// belong to the upcoming frame, not the previous one.  Keeping the frame
/// state separate makes that distinction explicit without borrowing the
/// renderer through a global/raw-pointer re-entry path.
#[derive(Debug, Clone)]
struct QueuedUiDraw {
    index_start: u32,
    index_count: u32,
    texture: Option<Arc<TextureView>>,
    blend_mode: UIBlendMode,
    scissor_rect: Option<UIRect>,
    z_order: f32,
}

#[derive(Default)]
struct UIFrameBuffers {
    construction: Vec<construction::Label>,
    draw_commands: Vec<UIDrawCommand>,
    queued_draws: Vec<QueuedUiDraw>,
    queued_vertices: Vec<UIVertex>,
    queued_indices: Vec<u32>,
    sorted_indices: Vec<u32>,
    vertex_data: Vec<UIVertex>,
    index_data: Vec<u32>,
    instance_data: Vec<UIInstance>,
    command_ranges: Vec<(u32, u32)>,
    open: bool,
}

impl UIFrameBuffers {
    fn try_push_draw_command(&mut self, command: UIDrawCommand) -> bool {
        if self.draw_commands.len() >= UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME {
            return false;
        }
        self.draw_commands.push(command);
        true
    }

    /// Append a quad (`4` vertices, `6` pre-offset indices) directly into the
    /// persistent frame buffers with zero heap allocations.
    #[inline]
    fn push_quad(
        &mut self,
        vertices: [UIVertex; 4],
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        if self.queued_draws.len() >= UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME {
            return;
        }
        if !UIRenderer::vertex_budget_allows(self.queued_vertices.len(), 4) {
            return;
        }
        let base_vertex = self.queued_vertices.len() as u32;
        let index_start = self.queued_indices.len() as u32;
        self.queued_vertices.extend_from_slice(&vertices);
        self.queued_indices.extend_from_slice(&[
            base_vertex,
            base_vertex + 1,
            base_vertex + 2,
            base_vertex,
            base_vertex + 2,
            base_vertex + 3,
        ]);
        self.queued_draws.push(QueuedUiDraw {
            index_start,
            index_count: 6,
            texture,
            blend_mode,
            scissor_rect: None,
            z_order,
        });
    }

    /// Append a triangle (`3` vertices, `3` pre-offset indices) with zero heap allocations.
    #[inline]
    fn push_triangle(
        &mut self,
        vertices: [UIVertex; 3],
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        if self.queued_draws.len() >= UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME {
            return;
        }
        if !UIRenderer::vertex_budget_allows(self.queued_vertices.len(), 3) {
            return;
        }
        let base_vertex = self.queued_vertices.len() as u32;
        let index_start = self.queued_indices.len() as u32;
        self.queued_vertices.extend_from_slice(&vertices);
        self.queued_indices
            .extend_from_slice(&[base_vertex, base_vertex + 1, base_vertex + 2]);
        self.queued_draws.push(QueuedUiDraw {
            index_start,
            index_count: 3,
            texture,
            blend_mode,
            scissor_rect: None,
            z_order,
        });
    }

    /// Append an arbitrary mesh directly into the persistent frame buffers with zero heap allocations.
    fn push_mesh(
        &mut self,
        positions: &[[f32; 2]],
        uvs: &[[f32; 2]],
        indices: &[u32],
        color: [f32; 4],
        texture: Option<Arc<TextureView>>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        if self.queued_draws.len() >= UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME {
            return;
        }
        if !UIRenderer::vertex_budget_allows(self.queued_vertices.len(), positions.len()) {
            return;
        }
        let base_vertex = self.queued_vertices.len() as u32;
        let index_start = self.queued_indices.len() as u32;
        self.queued_vertices
            .extend(positions.iter().zip(uvs.iter()).map(|(pos, uv)| UIVertex {
                position: [pos[0], pos[1], z_order],
                tex_coord: *uv,
                color,
            }));
        self.queued_indices
            .extend(indices.iter().map(|&idx| base_vertex + idx));
        self.queued_draws.push(QueuedUiDraw {
            index_start,
            index_count: indices.len() as u32,
            texture,
            blend_mode,
            scissor_rect: None,
            z_order,
        });
    }

    fn clear_scratch(&mut self) {
        self.vertex_data.clear();
        self.index_data.clear();
        self.sorted_indices.clear();
        self.instance_data.clear();
        self.command_ranges.clear();
    }

    fn clear_all(&mut self) {
        self.construction.clear();
        self.draw_commands.clear();
        self.queued_draws.clear();
        self.queued_vertices.clear();
        self.queued_indices.clear();
        self.clear_scratch();
    }

    /// Start a self-contained frame, dropping all previously queued work.
    fn begin_fresh(&mut self) {
        self.clear_all();
        self.open = true;
    }

    /// Start Main's post-scene overlay frame.
    ///
    /// A closed frame may already contain presentation commands emitted during
    /// the update phase.  Preserve those commands so the WND traversal can
    /// append to them.  An already-open frame was abandoned (for example by a
    /// prior UI failure), so discard it rather than leaking stale commands.
    fn begin_overlay(&mut self) {
        if self.open {
            self.clear_all();
        } else {
            self.clear_scratch();
        }
        self.open = true;
    }

    fn end(&mut self) {
        self.clear_all();
        self.open = false;
    }
}

/// Diagnostic output is bounded independently for each receiving renderer.
#[derive(Default)]
struct UiDiagnosticsState {
    empty_overlay_logs: u8,
}

impl UiDiagnosticsState {
    fn should_log_empty_overlay(&mut self) -> bool {
        if self.empty_overlay_logs >= 5 {
            return false;
        }
        self.empty_overlay_logs += 1;
        true
    }
}

/// Text alignment options
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlignment {
    Left,
    Center,
    Right,
    Justify,
}

/// Vertical text alignment
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlignment {
    Top,
    Middle,
    Bottom,
}

/// Upper bound on cached texture bind groups. Bind groups are cheap to
/// rebuild, so drop the whole cache past the cap instead of tracking LRU.
/// Normal UIs use a few dozen textures and never reach it.
const TEXTURE_BIND_GROUP_CACHE_CAP: usize = 128;

/// Upper bound on reusable per-slot video textures kept resident on `UIRenderer`.
const VIDEO_TEXTURE_CACHE_CAP: usize = 32;

/// UI Renderer - main rendering system
pub struct UIRenderer {
    native_widget_state: crate::gui::w3d_gadget_draw::NativeWidgetDrawState,
    device: Arc<Device>,
    queue: Arc<Queue>,

    solid_pipeline: RenderPipeline,
    textured_pipeline: RenderPipeline,
    textured_additive_pipeline: RenderPipeline,
    textured_grayscale_pipeline: RenderPipeline,
    text_pipeline: RenderPipeline,

    // Shader modules
    ui_shader: ShaderModule,
    text_shader: ShaderModule,

    // Bind group layouts
    uniform_bind_group_layout: BindGroupLayout,
    texture_bind_group_layout: BindGroupLayout,

    // Buffers
    vertex_buffer: Buffer,
    index_buffer: Buffer,
    instance_buffer: Buffer,
    uniform_buffer: Buffer,
    vertex_capacity: usize,
    index_capacity: usize,

    // Bind groups
    uniform_bind_group: BindGroup,
    /// Bind groups are immutable per texture view, so cache them keyed by the
    /// view (wgpu handles hash/compare by unique resource identity) and reuse
    /// across frames instead of recreating one per texture switch per frame.
    texture_bind_groups: HashMap<TextureView, BindGroup>,

    // Text rendering system. cosmic_text types are `Send + !Sync`; wrap them
    // so UIRenderer can live in `Arc<RwLock<UIRenderer>>` without a lying
    // `unsafe impl Sync`.
    font_runtime: Mutex<FontRuntime>,
    /// C++ DisplayString retains rasterized sentences. Labels are packed
    /// into shared text pages (R11); each keeps its placed quad, because the
    /// canvas may exceed the layout bounds so real glyph extents are never
    /// clipped.
    text_atlas: text_atlas::TextAtlas,
    construction_text_scale: f32,

    // Textures and samplers
    default_texture: Arc<TextureView>,
    default_texture_bind_group: BindGroup,
    /// Resident video/dynamic RGBA textures keyed by caller slot ID so
    /// streaming frames upload via `queue.write_texture` without reallocating
    /// textures, views, or bind groups every frame.
    video_textures: HashMap<u64, Arc<TextureView>>,
    linear_sampler: Sampler,
    nearest_sampler: Sampler,

    // Rendering state
    screen_size: (u32, u32),
    view_projection: Mat4,
    current_time: f32,

    // Command batching
    frame_buffers: UIFrameBuffers,
    presentation: UIFrameBuffers,
    projection: WindowProjection,
    screen_hud: Option<Box<ScreenHud>>,
    diagnostics: UiDiagnosticsState,

    // Performance statistics
    last_frame_stats: RenderStats,
}

// The actual constructor's CPU buffer boundary, before GPU allocation.
// Keep the original metrics; draw_text_with_font supplies actual text later.
fn initialize_font_text_buffer() -> TextBuffer {
    // C++ sentence/font allocation does not shape text before a face and
    // sentence are supplied (render2dsentence.cpp:25-48, 70-75, 1136-1146).
    TextBuffer::new_empty(Metrics::new(14.0, 16.0))
}

/// cosmic_text layout state. `FontSystem` / `SwashCache` / `TextBuffer` are
/// `Send + !Sync` (interior `RefCell`). UIRenderer serializes them with
/// `Mutex<FontRuntime>` instead of an `unsafe impl Sync`.
struct FontRuntime {
    font_system: FontSystem,
    swash_cache: SwashCache,
    text_buffer: TextBuffer,
    registered_fonts: HashMap<String, RegisteredFontSource>,
    registration_epoch: u64,
    registered_font_faces: HashMap<cosmic_text::fontdb::ID, Arc<super::font::MeasurementFace>>,
    measurement_fonts: super::font::FontLibrary,
}

struct RegisteredFontSource {
    // Distinct per-instance family identity gives explicitly loaded bytes
    // priority over an installed system face with the same authored name.
    family: String,
    face_ids: Vec<cosmic_text::fontdb::ID>,
}

struct RasterizedText {
    pixels: Vec<(i32, i32, [u8; 4])>,
    ink_bounds: [i32; 4],
    logical_size: (i32, i32),
}

impl FontRuntime {
    fn new(font_system: FontSystem, text_buffer: TextBuffer) -> Self {
        let mut measurement_fonts = super::font::FontLibrary::new();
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
        super::font::resolved_font_family(name).to_lowercase()
    }

    // The public renderer and CPU regressions use this same registration.
    fn load_font(&mut self, name: &str, font_data: &[u8]) -> Result<()> {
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
            let parsed = super::font::measurement_face_from_database(&database, id).ok_or_else(|| {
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

    fn registered_font(
        &mut self,
        desc: &super::font::FontDesc,
    ) -> Option<Arc<super::font::GameFont>> {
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
    fn raster_text(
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

/// Rendering performance statistics
#[derive(Debug, Clone, Default)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub vertices_rendered: u32,
    pub triangles_rendered: u32,
    pub texture_switches: u32,
    pub render_time_ms: f32,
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
    let source: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(super::font::BROWSER_FALLBACK_FONT);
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
    font_scan::load_system_fonts_parallel(&mut database);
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
    for path in super::font::font_atlas_files() {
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

pub(super) fn ui_font_system() -> FontSystem {
    let Some(services) = game_engine::common::common_services::try_common_services() else {
        return load_ui_font_system();
    };
    let shared = services.application.extension(SharedUiFontDatabase::default);
    let (locale, database) = shared.0.get_or_init(|| {
        let font_system = load_ui_font_system();
        (font_system.locale().to_string(), font_system.db().clone())
    });
    FontSystem::new_with_locale_and_db(locale.clone(), database.clone())
}

impl UIRenderer {
    /// Create a new UI renderer
    pub fn new(device: Arc<Device>, queue: Arc<Queue>, format: TextureFormat) -> Result<Self> {
        let font_system = ui_font_system();
        let text_buffer = initialize_font_text_buffer();

        // Create shader modules
        let ui_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("UI Shader"),
            source: ShaderSource::Wgsl(include_str!("shaders/ui.wgsl").into()),
        });

        let text_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Text Shader"),
            source: ShaderSource::Wgsl(include_str!("shaders/text.wgsl").into()),
        });

        // Create bind group layouts
        let uniform_bind_group_layout =
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("UI Uniform Bind Group Layout"),
                entries: &[BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let texture_bind_group_layout =
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("UI Texture Bind Group Layout"),
                entries: &[
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Float { filterable: true },
                            view_dimension: TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Sampler(SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        // Create pipeline layout
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("UI Pipeline Layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        // Create vertex buffer layout
        let vertex_buffer_layout = VertexBufferLayout {
            array_stride: std::mem::size_of::<UIVertex>() as wgpu::BufferAddress,
            step_mode: VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0, // position
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: std::mem::size_of::<[f32; 3]>() as wgpu::BufferAddress,
                    shader_location: 1, // tex_coord
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: std::mem::size_of::<[f32; 5]>() as wgpu::BufferAddress,
                    shader_location: 2, // color
                },
            ],
        };

        // Create render pipelines
        let solid_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("UI Solid Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &ui_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_buffer_layout.clone())],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &ui_shader,
                entry_point: Some("fs_solid"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let textured_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("UI Textured Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &ui_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_buffer_layout.clone())],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &ui_shader,
                entry_point: Some("fs_textured"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let textured_additive_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("UI Textured Additive Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &ui_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_buffer_layout.clone())],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &ui_shader,
                entry_point: Some("fs_textured"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let textured_grayscale_pipeline =
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("UI Textured Grayscale Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &ui_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(vertex_buffer_layout.clone())],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &ui_shader,
                    entry_point: Some("fs_disabled"),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: PrimitiveState {
                    topology: PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    polygon_mode: PolygonMode::Fill,
                    unclipped_depth: false,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });

        let text_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("UI Text Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &text_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(vertex_buffer_layout.clone())],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &text_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Create buffers
        let vertex_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("UI Vertex Buffer"),
            size: (std::mem::size_of::<UIVertex>() * 65536) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let index_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("UI Index Buffer"),
            size: (std::mem::size_of::<u32>() * 98304) as u64, // 1.5x vertex count
            usage: BufferUsages::INDEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let instance_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("UI Instance Buffer"),
            size: (std::mem::size_of::<UIInstance>() * 16384) as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("UI Uniform Buffer"),
            size: std::mem::size_of::<UIUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Create uniform bind group
        let uniform_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("UI Uniform Bind Group"),
            layout: &uniform_bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // Create default white texture
        let default_texture_data = [255u8; 4]; // White pixel
        let default_texture = device.create_texture(&TextureDescriptor {
            label: Some("UI Default Texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &default_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &default_texture_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let default_texture_view =
            Arc::new(default_texture.create_view(&TextureViewDescriptor::default()));

        // Create samplers
        let linear_sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("UI Linear Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let nearest_sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("UI Nearest Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let default_texture_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("UI Default Texture Bind Group"),
            layout: &texture_bind_group_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&default_texture_view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&linear_sampler),
                },
            ],
        });

        Ok(Self {
            native_widget_state: Default::default(),
            device,
            queue,
            solid_pipeline,
            textured_pipeline,
            textured_additive_pipeline,
            textured_grayscale_pipeline,
            text_pipeline,
            ui_shader,
            text_shader,
            uniform_bind_group_layout,
            texture_bind_group_layout,
            font_runtime: Mutex::new(FontRuntime::new(font_system, text_buffer)),
            text_atlas: text_atlas::TextAtlas::default(),
            construction_text_scale: 1.,
            texture_bind_groups: HashMap::new(),
            vertex_buffer,
            index_buffer,
            instance_buffer,
            uniform_buffer,
            vertex_capacity: 65536,
            index_capacity: 98304,
            uniform_bind_group,
            default_texture: default_texture_view,
            default_texture_bind_group,
            video_textures: HashMap::new(),
            linear_sampler,
            nearest_sampler,
            screen_size: (800, 600),
            view_projection: Mat4::IDENTITY,
            current_time: 0.0,
            frame_buffers: UIFrameBuffers::default(),
            presentation: UIFrameBuffers::default(),
            projection: WindowProjection::default(),
            screen_hud: None,
            diagnostics: UiDiagnosticsState::default(),
            last_frame_stats: RenderStats::default(),
        })
    }

    fn ensure_geometry_buffer_capacity_for(
        &mut self,
        required_vertices: usize,
        required_indices: usize,
    ) -> bool {
        // Fail-closed caps: runaway draw command storms (bad sizes / reentry)
        // previously requested multi-GB UI buffers and aborted the process
        // (wgpu Validation Error: Buffer size > max buffer size).
        const MAX_UI_INDICES: usize = 1 << 21;
        if required_vertices > Self::MAX_UI_VERTICES {
            log::error!(
                "UI vertex flood ({} > {}); clearing draw geometry to fail closed",
                required_vertices,
                Self::MAX_UI_VERTICES
            );
            self.frame_buffers.clear_all();
            return false;
        }
        if required_vertices > self.vertex_capacity {
            let new_capacity = required_vertices
                .next_power_of_two()
                .max(self.vertex_capacity * 2)
                .min(Self::MAX_UI_VERTICES);
            self.vertex_buffer = self.device.create_buffer(&BufferDescriptor {
                label: Some("UI Vertex Buffer"),
                size: (std::mem::size_of::<UIVertex>() * new_capacity) as u64,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.vertex_capacity = new_capacity;
        }

        if required_indices > MAX_UI_INDICES {
            log::error!(
                "UI index flood ({} > {}); clearing draw geometry to fail closed",
                required_indices,
                MAX_UI_INDICES
            );
            self.frame_buffers.clear_all();
            return false;
        }
        if required_indices > self.index_capacity {
            let new_capacity = required_indices
                .next_power_of_two()
                .max(self.index_capacity * 2)
                .min(MAX_UI_INDICES);
            self.index_buffer = self.device.create_buffer(&BufferDescriptor {
                label: Some("UI Index Buffer"),
                size: (std::mem::size_of::<u32>() * new_capacity) as u64,
                usage: BufferUsages::INDEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.index_capacity = new_capacity;
        }
        true
    }

    /// Set the screen size and update projection matrix
    pub fn set_screen_size(&mut self, width: u32, height: u32) {
        self.screen_size = (width, height);

        // Create orthographic projection matrix (0,0 at top-left)
        self.view_projection =
            Mat4::orthographic_rh(0.0, width as f32, height as f32, 0.0, -1.0, 1.0);
    }

    /// Set the current time for animations
    pub fn set_time(&mut self, time: f32) {
        self.current_time = time;
    }

    /// Begin a new frame
    pub fn begin_frame(&mut self) {
        self.frame_buffers.begin_fresh();
    }

    /// Begin Main's WGPU overlay pass without discarding presentation commands
    /// queued earlier in this same app frame.
    ///
    /// The normal display path should use [`Self::begin_frame`].  This variant
    /// is for Main's sole-present path, where GameClient updates selection and
    /// drawable UI before the post-scene WND traversal happens.
    pub fn begin_overlay_frame(&mut self) {
        self.frame_buffers.begin_overlay();
    }

    /// Main can present the same Client postDraw several times. Retire even
    /// an empty replacement so completed buildings immediately lose the label.
    /// Only swap queued data, leaving the GPU upload scratch on the renderer.
    pub(crate) fn finish_client_presentation(&mut self) {
        self.clear_client_presentation();
        let src = &mut self.frame_buffers;
        let dst = &mut self.presentation;
        std::mem::swap(&mut dst.construction, &mut src.construction);
        std::mem::swap(&mut dst.queued_vertices, &mut src.queued_vertices);
        std::mem::swap(&mut dst.queued_indices, &mut src.queued_indices);
        std::mem::swap(&mut dst.queued_draws, &mut src.queued_draws);
        std::mem::swap(&mut dst.draw_commands, &mut src.draw_commands);
    }

    pub(crate) fn clear_client_presentation(&mut self) {
        if !self.presentation.queued_draws.is_empty() {
            // Retained glyph quads address atlas pages. Age them only when
            // their last possible repaint is over, even at 120+ Hz.
            self.text_atlas.end_frame();
        }
        self.presentation.clear_all();
    }

    /// Replay the completed Client batch before the per-present windows,
    /// cursor and display layers. Sorting and GPUI projection mutate only
    /// the working copy, never the saved command order or texture handles.
    pub fn begin_presentation_overlay_frame(&mut self) {
        self.begin_overlay_frame();
        let src = &self.presentation;
        let dst = &mut self.frame_buffers;
        let vertex_base = dst.queued_vertices.len() as u32;
        let index_base = dst.queued_indices.len() as u32;
        let draw_base = dst.queued_draws.len();
        dst.construction.extend(src.construction.iter().cloned().map(|mut label| {
            label.first_draw += draw_base;
            label
        }));
        dst.queued_vertices.extend_from_slice(&src.queued_vertices);
        dst.queued_indices.extend(src.queued_indices.iter().map(|i| i + vertex_base));
        dst.queued_draws.extend(src.queued_draws.iter().cloned().map(|mut draw| {
            draw.index_start += index_base;
            draw
        }));
        dst.draw_commands.extend_from_slice(&src.draw_commands);
    }

    /// Enable projection for exactly this host and world. The default path
    /// queues the same calls on the normal WGPU frame.
    pub fn set_screen_hud_projection(&mut self, world_epoch: Option<u64>) {
        if self.screen_hud.as_ref().map(|hud| hud.world_epoch) != world_epoch {
            // A render-only wake may be the first frame after Ctrl+Shift+H.
            // The classic batch includes screen text that GPUI now owns.
            self.clear_client_presentation();
            self.screen_hud = world_epoch.map(|world_epoch| Box::new(ScreenHud {
                world_epoch,
                ..Default::default()
            }));
        }
    }

    /// Use the regular clipped text and quad paths, but isolate the HUD from
    /// adjacent world-space selection, floating text and animation commands.
    pub(crate) fn paint_screen_hud(&mut self, paint: impl FnOnce(&mut Self)) {
        let Some(mut hud) = self.screen_hud.take() else {
            return paint(self);
        };
        hud.buffers.clear_all();
        hud.projection.labels.clear();
        hud.projection.video.clear();
        std::mem::swap(&mut self.frame_buffers, &mut hud.buffers);
        std::mem::swap(&mut self.projection, &mut hud.projection);
        self.begin_window_projection();
        self.projection.defer_images = false;
        paint(self);
        std::mem::swap(&mut self.projection, &mut hud.projection);
        std::mem::swap(&mut self.frame_buffers, &mut hud.buffers);
        self.screen_hud = Some(hud);
    }

    /// Begin the subsequent winRepaint commands for the UI host.
    /// Earlier scene annotations and world-space effects stay on WGPU.
    pub fn begin_window_projection(&mut self) {
        self.projection.start = Some(self.frame_buffers.queued_draws.len());
        self.projection.defer_images = true;
        self.projection.controls.clear();
        self.projection.images.clear();
    }

    /// Reserve the original draw position so even a rejected sprite keeps its
    /// scissor and relative order. Only rejected sprites need GPU geometry.
    pub(crate) fn project_image(&mut self, texture: &Arc<TextureView>, image: WindowImage) -> bool {
        if self.projection.start.is_none() || !self.projection.defer_images
            || image.blend == UIBlendMode::Additive
            || image.rect.width <= 0.0 || image.rect.height <= 0.0
            || image.uv.width <= 0.0 || image.uv.height <= 0.0
        {
            return false;
        }
        let draws = &mut self.frame_buffers.queued_draws;
        if draws.len() < Self::MAX_DRAW_COMMANDS_PER_FRAME {
            let blend_mode = image.blend;
            self.projection.images.push((draws.len(), image));
            draws.push(QueuedUiDraw {
                index_start: 0,
                index_count: 0,
                texture: Some(texture.clone()),
                blend_mode,
                scissor_rect: None,
                z_order: 0.0,
            });
        }
        true
    }

    /// Consecutive controls can share a GPU command boundary. Keep their
    /// callback order, including controls before or after all ordinary draws.
    pub(crate) fn mark_projected_control(&mut self, id: i32) -> bool {
        if self.projection.start.is_none() {
            return false;
        }
        self.projection.controls.push((self.frame_buffers.queued_draws.len(), id));
        true
    }

    /// Deliver callback output in repaint order, retaining unsupported GPU
    /// resources in the original pass. Text is always owned by the host.
    pub fn project_windows(&mut self, mut accept: impl FnMut(WindowOutput<'_>) -> bool) {
        let Some(start) = self.projection.start.take() else { return };
        if let Some(hud) = &self.screen_hud {
            // Only text and the blinking military subtitle cursor are emitted
            // in the screen-space portion of postDraw. Keep their exact order.
            let mut labels = hud.projection.labels.iter().peekable();
            for (i, draw) in hud.buffers.queued_draws.iter().enumerate() {
                let offset = draw.index_start as usize;
                let text = labels.next_if(|(key, ..)| *key == i)
                    .map(|(_, layout, family, bold)| (layout, family.as_ref(), *bold));
                accept(WindowOutput::Paint(WindowPaint {
                    vertices: &hud.buffers.queued_vertices,
                    indices: &hud.buffers.queued_indices[offset..offset + draw.index_count as usize],
                    texture: draw.texture.as_deref(),
                    video: None,
                    text,
                    blend: draw.blend_mode,
                    clip: draw.scissor_rect,
                }));
            }
        }
        let buffers = &mut self.frame_buffers;
        let mut labels = self.projection.labels.iter().peekable();
        let mut controls = self.projection.controls.iter().copied().peekable();
        let mut index = 0;
        let mut images = self.projection.images.iter().peekable();
        buffers.queued_draws.retain_mut(|draw| {
            let i = index;
            index += 1;
            if i < start {
                return true;
            }
            while let Some((_, id)) = controls.next_if(|(key, _)| *key == i) {
                accept(WindowOutput::Control(id));
            }
            if let Some((_, image)) = images.next_if(|(key, _)| *key == i) {
                let texture = draw.texture.as_deref().expect("projected image has a texture");
                if accept(WindowOutput::Image(image, texture, draw.scissor_rect))
                    || !Self::vertex_budget_allows(buffers.queued_vertices.len(), 4)
                {
                    return false;
                }
                let base = buffers.queued_vertices.len() as u32;
                draw.index_start = buffers.queued_indices.len() as u32;
                draw.index_count = 6;
                buffers.queued_vertices.extend(image.vertices());
                buffers.queued_indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
                return true;
            }
            let text = labels.next_if(|(key, ..)| *key == i)
                .map(|(_, layout, family, bold)| (layout, family.as_ref(), *bold));
            let texture = draw.texture.as_deref().filter(|view| *view != self.default_texture.as_ref());
            let video = texture.and_then(|view| self.projection.video.get(view))
                .map(|(w, h, data)| (*w, *h, data.as_slice()));
            let offset = draw.index_start as usize;
            !accept(WindowOutput::Paint(WindowPaint {
                vertices: &buffers.queued_vertices,
                indices: &buffers.queued_indices[offset..offset + draw.index_count as usize],
                texture,
                video,
                text,
                blend: draw.blend_mode,
                clip: draw.scissor_rect,
            })) && text.is_none()
        });
        for (_, id) in controls {
            accept(WindowOutput::Control(id));
        }
    }

    /// Bound empty-frame diagnostics independently for each renderer.
    pub fn should_log_empty_overlay(&mut self) -> bool {
        self.diagnostics.should_log_empty_overlay()
    }

    /// Whether a UI frame is currently open and needs cleanup.
    pub fn is_frame_open(&self) -> bool {
        self.frame_buffers.open
    }

    /// GPU triangle list for a gadget fill rect (two triangles, C++ StretchRect).
    #[must_use]
    pub fn gadget_gpu_fill_rect_mesh(
        rect: UIRect,
        color: [f32; 4],
        z_order: f32,
    ) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<u32>) {
        (
            vec![
                [rect.x, rect.y, z_order],
                [rect.x + rect.width, rect.y, z_order],
                [rect.x + rect.width, rect.y + rect.height, z_order],
                [rect.x, rect.y + rect.height, z_order],
            ],
            vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            vec![color, color, color, color],
            vec![0, 1, 2, 0, 2, 3],
        )
    }

    /// Hard cap on queued gadget draws per frame. A runaway border-tile or
    /// WND re-draw loop used to push hundreds of millions of verts and get
    /// the process SIGKILL'd (code=None) mid-InGame construct.
    pub const MAX_DRAW_COMMANDS_PER_FRAME: usize = 8_192;
    pub const MAX_UI_VERTICES: usize = 1 << 20;

    /// Textured rect with an explicit blend mode (C++ `DrawImageMode`).
    pub fn draw_textured_rect_ex(
        &mut self,
        rect: UIRect,
        texture: Arc<TextureView>,
        color: [f32; 4],
        tex_rect: Option<UIRect>,
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        let tex_rect = tex_rect.unwrap_or(UIRect::new(0.0, 0.0, 1.0, 1.0));
        let vertices = [
            UIVertex {
                position: [rect.x, rect.y, z_order],
                tex_coord: [tex_rect.x, tex_rect.y],
                color,
            },
            UIVertex {
                position: [rect.x + rect.width, rect.y, z_order],
                tex_coord: [tex_rect.x + tex_rect.width, tex_rect.y],
                color,
            },
            UIVertex {
                position: [rect.x + rect.width, rect.y + rect.height, z_order],
                tex_coord: [tex_rect.x + tex_rect.width, tex_rect.y + tex_rect.height],
                color,
            },
            UIVertex {
                position: [rect.x, rect.y + rect.height, z_order],
                tex_coord: [tex_rect.x, tex_rect.y + tex_rect.height],
                color,
            },
        ];
        self.frame_buffers
            .push_quad(vertices, Some(texture), blend_mode, z_order);
    }

    /// Arbitrary textured mesh (C++ `Add_Tri` rotate-90 path).
    pub fn draw_textured_mesh(
        &mut self,
        positions: &[[f32; 2]],
        uvs: &[[f32; 2]],
        indices: &[u32],
        texture: Arc<TextureView>,
        color: [f32; 4],
        blend_mode: UIBlendMode,
        z_order: f32,
    ) {
        if positions.len() != uvs.len() || positions.is_empty() {
            return;
        }
        self.frame_buffers.push_mesh(
            positions,
            uvs,
            indices,
            color,
            Some(texture),
            blend_mode,
            z_order,
        );
    }
    #[allow(dead_code)]
    fn push_draw_command(&mut self, command: UIDrawCommand) {
        let _ = self.frame_buffers.try_push_draw_command(command);
    }

    fn vertex_budget_allows(current: usize, incoming: usize) -> bool {
        current
            .checked_add(incoming)
            .is_some_and(|total| total <= Self::MAX_UI_VERTICES)
    }

    /// Add a rectangle draw command
    pub fn draw_rect(&mut self, rect: UIRect, color: [f32; 4], z_order: f32) {
        let vertices = [
            UIVertex {
                position: [rect.x, rect.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
            UIVertex {
                position: [rect.x + rect.width, rect.y, z_order],
                tex_coord: [1.0, 0.0],
                color,
            },
            UIVertex {
                position: [rect.x + rect.width, rect.y + rect.height, z_order],
                tex_coord: [1.0, 1.0],
                color,
            },
            UIVertex {
                position: [rect.x, rect.y + rect.height, z_order],
                tex_coord: [0.0, 1.0],
                color,
            },
        ];
        self.frame_buffers
            .push_quad(vertices, None, UIBlendMode::Alpha, z_order);
    }

    /// Add a textured rectangle draw command
    pub fn draw_textured_rect(
        &mut self,
        rect: UIRect,
        texture: Arc<TextureView>,
        color: [f32; 4],
        tex_rect: Option<UIRect>,
        z_order: f32,
    ) {
        self.draw_textured_rect_ex(rect, texture, color, tex_rect, UIBlendMode::Alpha, z_order);
    }

    /// Create a transient RGBA texture for immediate use.
    pub fn create_texture_from_rgba(
        &self,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Arc<TextureView> {
        UiTextureUpload {
            device: &self.device,
            queue: &self.queue,
            default_texture: &self.default_texture,
        }
        .create_rgba(width, height, data)
    }

    /// Update a resident RGBA texture for `slot_key` in place when dimensions
    /// match, allocating a new GPU texture only on first use or size change.
    pub fn update_or_create_video_texture(
        &mut self,
        slot_key: u64,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Arc<TextureView> {
        if !self.video_textures.contains_key(&slot_key)
            && self.video_textures.len() >= VIDEO_TEXTURE_CACHE_CAP
        {
            self.video_textures.clear();
        }
        let upload = UiTextureUpload {
            device: &self.device,
            queue: &self.queue,
            default_texture: &self.default_texture,
        };
        let mut slot = self.video_textures.remove(&slot_key);
        let view = upload.update_or_create_rgba(&mut slot, width, height, data);
        if self.projection.start.is_some() {
            self.projection.video.insert((*view).clone(), (width, height, data.to_vec()));
        }
        if let Some(cached) = slot {
            self.video_textures.insert(slot_key, cached);
        }
        view
    }

    /// Draw a rectangle outline
    pub fn draw_rect_outline(
        &mut self,
        rect: UIRect,
        thickness: f32,
        color: [f32; 4],
        z_order: f32,
    ) {
        // Top edge
        self.draw_rect(
            UIRect::new(rect.x, rect.y, rect.width, thickness),
            color,
            z_order,
        );
        // Bottom edge
        self.draw_rect(
            UIRect::new(
                rect.x,
                rect.y + rect.height - thickness,
                rect.width,
                thickness,
            ),
            color,
            z_order,
        );
        // Left edge
        self.draw_rect(
            UIRect::new(rect.x, rect.y, thickness, rect.height),
            color,
            z_order,
        );
        // Right edge
        self.draw_rect(
            UIRect::new(
                rect.x + rect.width - thickness,
                rect.y,
                thickness,
                rect.height,
            ),
            color,
            z_order,
        );
    }

    /// Draw a line segment with thickness.
    pub fn draw_line(
        &mut self,
        start: Vec2,
        end: Vec2,
        thickness: f32,
        color: [f32; 4],
        z_order: f32,
    ) {
        self.draw_line_gradient(start, end, thickness, color, color, z_order);
    }

    pub fn draw_line_gradient(
        &mut self,
        start: Vec2,
        end: Vec2,
        thickness: f32,
        start_color: [f32; 4],
        end_color: [f32; 4],
        z_order: f32,
    ) {
        let dir = end - start;
        let length = dir.length();
        if length <= f32::EPSILON {
            return;
        }
        let normal = Vec2::new(-dir.y, dir.x).normalize() * (thickness * 0.5);

        let p0 = start + normal;
        let p1 = start - normal;
        let p2 = end - normal;
        let p3 = end + normal;

        let vertices = [
            UIVertex {
                position: [p0.x, p0.y, z_order],
                tex_coord: [0.0, 0.0],
                color: start_color,
            },
            UIVertex {
                position: [p1.x, p1.y, z_order],
                tex_coord: [0.0, 1.0],
                color: start_color,
            },
            UIVertex {
                position: [p2.x, p2.y, z_order],
                tex_coord: [1.0, 1.0],
                color: end_color,
            },
            UIVertex {
                position: [p3.x, p3.y, z_order],
                tex_coord: [1.0, 0.0],
                color: end_color,
            },
        ];

        self.frame_buffers.push_quad(
            vertices,
            Some(self.default_texture.clone()),
            UIBlendMode::Alpha,
            z_order,
        );
    }

    /// Draw a solid triangle.
    pub fn draw_triangle(&mut self, p0: Vec2, p1: Vec2, p2: Vec2, color: [f32; 4], z_order: f32) {
        let vertices = [
            UIVertex {
                position: [p0.x, p0.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
            UIVertex {
                position: [p1.x, p1.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
            UIVertex {
                position: [p2.x, p2.y, z_order],
                tex_coord: [0.0, 0.0],
                color,
            },
        ];

        self.frame_buffers
            .push_triangle(vertices, None, UIBlendMode::Alpha, z_order);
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
        let font_name = super::font::resolved_font_family(font_name);
        if layout.text.is_empty() || layout.bounds.width <= 0.0 || layout.bounds.height <= 0.0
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
                self.projection.labels.push((index, layout.clone(), font_name.into(), bold));
            }
            return Ok(());
        }
        let cache_key = Self::text_layout_cache_key(layout, font_name, bold);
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

        let raster = self
            .font_runtime
            .get_mut()
            .expect("UIRenderer font runtime poisoned")
            .raster_text(
                &text,
                &attrs,
                metrics,
                (canvas_width, canvas_height),
                wrap_mode,
                text_color,
            );
        let pixels = raster.pixels;
        let [min_x, min_y, max_x, max_y] = raster.ink_bounds;
        let (logical_width, logical_height) = raster.logical_size;

        if pixels.is_empty() {
            return Ok(());
        }

        let canvas = prepare_text_canvas(
            layout,
            wrap_mode,
            pixels,
            [min_x, min_y, max_x, max_y],
            (logical_width, logical_height),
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
    fn draw_text_slot(&mut self, layout: &TextLayout, slot: text_atlas::TextAtlasEntry, z_order: f32) {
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

    /// Render to a target matching the configured logical UI size.
    pub fn render(&mut self, render_pass: &mut RenderPass) -> Result<()> {
        self.render_with_target_size(render_pass, self.screen_size)
    }

    /// Render logical UI coordinates into the actual attachment extent in pixels.
    pub fn render_with_target_size(
        &mut self,
        render_pass: &mut RenderPass,
        target_size: (u32, u32),
    ) -> Result<()> {
        if target_size.0 == 0
            || target_size.1 == 0
            || (self.frame_buffers.queued_draws.is_empty()
                && self.frame_buffers.draw_commands.is_empty())
        {
            self.last_frame_stats = RenderStats::default();
            return Ok(());
        }
        self.prepare_construction_labels(target_size);
        // Update uniform buffer
        let uniforms = UIUniforms {
            view_projection: self.view_projection.to_cols_array_2d(),
            screen_size: [self.screen_size.0 as f32, self.screen_size.1 as f32],
            time: self.current_time,
            _padding: 0.0,
        };

        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[uniforms]));

        // Absorb any legacy UIDrawCommands pushed directly in tests.
        if !self.frame_buffers.draw_commands.is_empty() {
            let legacy = std::mem::take(&mut self.frame_buffers.draw_commands);
            for command in legacy {
                if !Self::vertex_budget_allows(
                    self.frame_buffers.queued_vertices.len(),
                    command.vertices.len(),
                ) {
                    break;
                }
                let base_vertex = self.frame_buffers.queued_vertices.len() as u32;
                let index_start = self.frame_buffers.queued_indices.len() as u32;
                self.frame_buffers
                    .queued_vertices
                    .extend_from_slice(&command.vertices);
                self.frame_buffers
                    .queued_indices
                    .extend(command.indices.iter().map(|&idx| base_vertex + idx));
                self.frame_buffers.queued_draws.push(QueuedUiDraw {
                    index_start,
                    index_count: command.indices.len() as u32,
                    texture: command.texture,
                    blend_mode: command.blend_mode,
                    scissor_rect: command.scissor_rect,
                    z_order: command.z_order,
                });
            }
        }

        // Batch and render commands
        let mut stats = RenderStats::default();
        #[cfg(not(target_arch = "wasm32"))]
        let start_time = crate::ClientInstant::now();
        #[cfg(target_arch = "wasm32")]
        let start_time = web_time::Instant::now();

        let needs_sort = self
            .frame_buffers
            .queued_draws
            .windows(2)
            .any(|pair| pair[0].z_order > pair[1].z_order);

        let use_sorted_indices = if needs_sort {
            self.frame_buffers.queued_draws.sort_by(|a, b| {
                a.z_order
                    .partial_cmp(&b.z_order)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            self.frame_buffers.sorted_indices.clear();
            self.frame_buffers.command_ranges.clear();
            for cmd in &self.frame_buffers.queued_draws {
                let start = self.frame_buffers.sorted_indices.len() as u32;
                let src_start = cmd.index_start as usize;
                let src_end = src_start + cmd.index_count as usize;
                self.frame_buffers
                    .sorted_indices
                    .extend_from_slice(&self.frame_buffers.queued_indices[src_start..src_end]);
                self.frame_buffers
                    .command_ranges
                    .push((start, cmd.index_count));
            }
            true
        } else {
            false
        };

        let required_vertices = self.frame_buffers.queued_vertices.len();
        let required_indices = if use_sorted_indices {
            self.frame_buffers.sorted_indices.len()
        } else {
            self.frame_buffers.queued_indices.len()
        };
        stats.vertices_rendered = required_vertices as u32;
        stats.triangles_rendered = (required_indices / 3) as u32;

        if required_vertices > 0
            && required_indices > 0
            && self.ensure_geometry_buffer_capacity_for(required_vertices, required_indices)
        {
            // Upload vertex data directly without intermediate copy.
            self.queue.write_buffer(
                &self.vertex_buffer,
                0,
                bytemuck::cast_slice(&self.frame_buffers.queued_vertices),
            );

            // Upload index data directly (sorted fast-path = zero copy!).
            let indices_slice: &[u32] = if use_sorted_indices {
                &self.frame_buffers.sorted_indices
            } else {
                &self.frame_buffers.queued_indices
            };
            self.queue
                .write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(indices_slice));

            // Render batched geometry
            render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, &self.default_texture_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);

            // Draw each command with exact index ranges (correct for non-quad primitives).
            // Keep a semantic pipeline tag rather than comparing raw pointers.
            #[derive(Clone, Copy, PartialEq, Eq)]
            enum PipelineKind {
                Solid,
                Textured,
                TexturedAdditive,
                TexturedGrayscale,
            }
            let mut current_pipeline: Option<PipelineKind> = None;
            let mut current_texture: Option<Arc<TextureView>> = None;
            let mut current_scissor: Option<(u32, u32, u32, u32)> = None;
            // R11: consecutive commands with the same pipeline, texture and
            // scissor whose index spans are contiguous become one draw; the
            // primitives keep their order, so blending is unchanged.
            type DrawKey = (PipelineKind, usize, (u32, u32, u32, u32));
            let mut pending: Option<(DrawKey, u32, u32)> = None;
            let flush = |render_pass: &mut RenderPass,
                         pending: &mut Option<(DrawKey, u32, u32)>,
                         stats: &mut RenderStats| {
                if let Some((_, start, count)) = pending.take() {
                    if count > 0 {
                        render_pass.draw_indexed(start..start + count, 0, 0..1);
                        stats.draw_calls += 1;
                    }
                }
            };

            for (cmd_idx, command) in self.frame_buffers.queued_draws.iter().enumerate() {
                let (start, count) = if use_sorted_indices {
                    self.frame_buffers.command_ranges[cmd_idx]
                } else {
                    (command.index_start, command.index_count)
                };
                let (pipeline, pipeline_kind) =
                    match (command.texture.is_some(), command.blend_mode) {
                        (true, UIBlendMode::Additive) => (
                            &self.textured_additive_pipeline,
                            PipelineKind::TexturedAdditive,
                        ),
                        (true, UIBlendMode::Grayscale) => (
                            &self.textured_grayscale_pipeline,
                            PipelineKind::TexturedGrayscale,
                        ),
                        (true, _) => (&self.textured_pipeline, PipelineKind::Textured),
                        (false, _) => (&self.solid_pipeline, PipelineKind::Solid),
                    };

                let scissor = match command.scissor_rect {
                    Some(scissor) => {
                        // UI coordinates are logical; scissors are attachment pixels.
                        let scale_x = target_size.0 as f32 / self.screen_size.0.max(1) as f32;
                        let scale_y = target_size.1 as f32 / self.screen_size.1.max(1) as f32;
                        let left = (scissor.x * scale_x).max(0.0);
                        let top = (scissor.y * scale_y).max(0.0);
                        let right = (scissor.x + scissor.width) * scale_x;
                        let bottom = (scissor.y + scissor.height) * scale_y;
                        if !(right > left && bottom > top) {
                            continue;
                        }
                        let x0 = left.floor();
                        let y0 = top.floor();
                        let x1 = right.min(target_size.0 as f32).ceil();
                        let y1 = bottom.min(target_size.1 as f32).ceil();
                        if !(x1 > x0 && y1 > y0) {
                            continue;
                        }
                        (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
                    }
                    None => (0, 0, target_size.0, target_size.1),
                };
                let texture_key = command
                    .texture
                    .as_ref()
                    .map_or(0, |texture| Arc::as_ptr(texture) as usize);
                let key: DrawKey = (pipeline_kind, texture_key, scissor);
                if let Some((pending_key, pending_start, pending_count)) = pending.as_mut() {
                    if *pending_key == key && *pending_start + *pending_count == start {
                        *pending_count += count;
                        continue;
                    }
                }
                flush(render_pass, &mut pending, &mut stats);

                if current_pipeline != Some(pipeline_kind) {
                    render_pass.set_pipeline(pipeline);
                    current_pipeline = Some(pipeline_kind);
                }

                match &command.texture {
                    Some(texture) => {
                        let texture_changed = current_texture
                            .as_ref()
                            .is_none_or(|current| !Arc::ptr_eq(current, texture));
                        if texture_changed {
                            if !self.texture_bind_groups.contains_key(texture) {
                                if self.texture_bind_groups.len() >= TEXTURE_BIND_GROUP_CACHE_CAP {
                                    self.texture_bind_groups.clear();
                                }
                                let texture_bind_group =
                                    self.device.create_bind_group(&BindGroupDescriptor {
                                        label: Some("UI Texture Bind Group"),
                                        layout: &self.texture_bind_group_layout,
                                        entries: &[
                                            BindGroupEntry {
                                                binding: 0,
                                                resource: wgpu::BindingResource::TextureView(
                                                    texture,
                                                ),
                                            },
                                            BindGroupEntry {
                                                binding: 1,
                                                resource: wgpu::BindingResource::Sampler(
                                                    &self.linear_sampler,
                                                ),
                                            },
                                        ],
                                    });
                                self.texture_bind_groups
                                    .insert(texture.as_ref().clone(), texture_bind_group);
                            }
                            let texture_bind_group = &self.texture_bind_groups[texture.as_ref()];
                            render_pass.set_bind_group(1, texture_bind_group, &[]);
                            current_texture = Some(texture.clone());
                            stats.texture_switches += 1;
                        }
                    }
                    None => {
                        if current_texture.is_some() {
                            render_pass.set_bind_group(1, &self.default_texture_bind_group, &[]);
                            current_texture = None;
                        }
                    }
                }

                if current_scissor != Some(scissor) {
                    render_pass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                    current_scissor = Some(scissor);
                }
                pending = Some((key, start, count));
            }
            flush(render_pass, &mut pending, &mut stats);
        }

        stats.render_time_ms = start_time.elapsed().as_secs_f32() * 1000.0;
        self.last_frame_stats = stats;

        Ok(())
    }

    /// End the current frame
    pub fn end_frame(&mut self) {
        self.projection.start = None;
        self.projection.controls.clear();
        self.projection.images.clear();
        self.projection.labels.clear();
        self.projection.video.clear();
        self.frame_buffers.end();
        if self.presentation.queued_draws.is_empty() {
            self.text_atlas.end_frame();
        }
    }

    /// Current screen size in pixels.
    pub fn screen_size(&self) -> (u32, u32) {
        self.screen_size
    }

    /// Access the renderer device.
    pub fn device(&self) -> &Device {
        self.device.as_ref()
    }

    /// Access the renderer queue.
    pub fn queue(&self) -> &Queue {
        self.queue.as_ref()
    }

    /// Load a font from file
    pub fn load_font(&mut self, name: &str, font_data: &[u8]) -> Result<()> {
        self.font_runtime
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .load_font(name, font_data)?;
        // A cached label may have the same authored name/size but new bytes.
        self.text_atlas.clear();
        Ok(())
    }

    /// Resolve an explicitly registered face through this renderer's owner.
    pub(super) fn registered_font(
        &mut self,
        desc: &super::font::FontDesc,
    ) -> Option<Arc<super::font::GameFont>> {
        self.font_runtime
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .registered_font(desc)
    }

    /// Get rendering statistics from the last frame
    pub fn get_stats(&self) -> &RenderStats {
        &self.last_frame_stats
    }

    /// Number of queued draw commands for the current frame before render().
    pub fn queued_draw_command_count(&self) -> usize {
        self.frame_buffers.queued_draws.len() + self.frame_buffers.draw_commands.len()
    }

    // Convenience methods for backward compatibility

    /// Draw a filled rectangle with scissor support (convenience wrapper)
    pub fn draw_rect_with_scissor(
        &mut self,
        rect: UIRect,
        color: [f32; 4],
        scissor: Option<UIRect>,
    ) -> Result<()> {
        // Modify the last draw command if we just added one
        self.draw_rect(rect, color, 0.0);
        if let Some(ref mut cmd) = self.frame_buffers.queued_draws.last_mut() {
            cmd.scissor_rect = scissor;
        }
        Ok(())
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
        let px = super::font::font_pixel_size(point_size.max(1.0) as i32) as f32;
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
        for cmd in &mut self.frame_buffers.queued_draws[first..] {
            cmd.scissor_rect = Some(scissor);
        }
        Ok(())
    }

    /// Draw text with an explicit game font and scissor support.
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
        for cmd in &mut self.frame_buffers.queued_draws[first..] {
            cmd.scissor_rect = Some(scissor);
        }
        Ok(())
    }

    /// Draw a rectangle outline with scissor support (convenience wrapper)
    pub fn draw_rect_outline_with_scissor(
        &mut self,
        rect: UIRect,
        thickness: f32,
        color: [f32; 4],
        scissor: Option<UIRect>,
    ) -> Result<()> {
        self.draw_rect_outline(rect, thickness, color, 0.0);
        // Apply scissor to the last 4 commands (the 4 edges)
        let len = self.frame_buffers.queued_draws.len();
        if len >= 4 {
            for cmd in &mut self.frame_buffers.queued_draws[len - 4..] {
                cmd.scissor_rect = scissor;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_overlay_diagnostics_do_not_share_a_process_budget() {
        crate::test_support::ensure_ambient_host();
        let mut first = UiDiagnosticsState::default();
        let mut second = UiDiagnosticsState::default();
        for _ in 0..5 {
            assert!(first.should_log_empty_overlay());
        }
        assert!(!first.should_log_empty_overlay());
        assert!(second.should_log_empty_overlay());
    }

    #[test]
    fn glyph_pixels_fill_the_uploaded_text_canvas() {
        crate::test_support::ensure_ambient_host();
        let mut pixel = [0, 0, 0, 0];
        composite_glyph_pixel(&mut pixel, [255, 255, 255, 128]);
        assert_eq!(pixel, [255, 255, 255, 128]);

        composite_glyph_pixel(&mut pixel, [0, 0, 0, 128]);
        assert_eq!(pixel, [85, 85, 85, 192]);

        composite_glyph_pixel(&mut pixel, [255, 0, 0, 0]);
        assert_eq!(pixel, [85, 85, 85, 192]);
    }

    fn rasterized_label(
        text: &str,
    ) -> (TextLayout, Vec<(i32, i32, [u8; 4])>, [i32; 4], (i32, i32)) {
        rasterized_label_with_font(text, "Arial", false)
    }

    fn rasterized_label_with_font(
        text: &str,
        family: &str,
        bold: bool,
    ) -> (TextLayout, Vec<(i32, i32, [u8; 4])>, [i32; 4], (i32, i32)) {
        let mut font_system = FontSystem::new();
        for path in super::super::font::font_atlas_files() {
            if let Ok(bytes) = std::fs::read(path) {
                let source: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes);
                font_system
                    .db_mut()
                    .load_font_source(cosmic_text::fontdb::Source::Binary(source));
            }
        }
        let layout = TextLayout {
            text: text.to_string(),
            font_size: 20.0,
            color: [1.0; 4],
            bounds: UIRect::new(30.0, 40.0, 240.0, 24.0),
            alignment: TextAlignment::Left,
            vertical_alignment: VerticalAlignment::Top,
            word_wrap: false,
            single_line: true,
        };
        let mut buffer = TextBuffer::new(&mut font_system, Metrics::new(20.0, 24.0));
        let mut buffer = buffer.borrow_with(&mut font_system);
        buffer.set_size(Some(240.0), Some(24.0));
        buffer.set_wrap(Wrap::None);
        buffer.set_text(
            text,
            &Attrs::new()
                .family(Family::Name(super::super::font::resolved_font_family(
                    family,
                )))
                .weight(if bold { Weight::BOLD } else { Weight::NORMAL }),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(true);
        let size = buffer.layout_runs().fold((0, 0), |(w, h), run| {
            (
                w.max(run.line_w.ceil() as i32),
                h.max((run.line_top + run.line_height).ceil() as i32),
            )
        });
        let mut samples = Vec::new();
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        buffer.draw(
            &mut SwashCache::new(),
            TextColor::rgba(255, 255, 255, 255),
            |x, y, _, _, color| {
                let rgba = color.as_rgba();
                if rgba[3] != 0 {
                    bounds[0] = bounds[0].min(x);
                    bounds[1] = bounds[1].min(y);
                    bounds[2] = bounds[2].max(x);
                    bounds[3] = bounds[3].max(y);
                    samples.push((x, y, rgba));
                }
            },
        );
        assert!(
            !samples.is_empty(),
            "a system font is needed for the real glyph raster regression"
        );
        (layout, samples, bounds, size)
    }


    fn nontransparent_positions(canvas: &TextCanvas) -> Vec<(i32, i32)> {
        let width = canvas.relative_quad.width as usize;
        canvas
            .pixels
            .chunks_exact(4)
            .enumerate()
            .filter_map(|(i, p)| {
                (p[3] != 0).then_some((
                    (i % width) as i32 + canvas.relative_quad.x as i32,
                    (i / width) as i32 + canvas.relative_quad.y as i32,
                ))
            })
            .collect()
    }

    #[test]
    fn label_raster_preserves_native_baseline_and_bearings() {
        crate::test_support::ensure_ambient_host();
        // C++ Store_GDI_Char keeps the native top bearing in the CharHeight cell.
        // Compare real shaped glyph coordinates with the actual upload canvas.
        for text in ["ABC", "gy", "ABCgy", "  W  "] {
            let (layout, samples, bounds, size) = rasterized_label(text);
            let mut expected: Vec<_> = samples.iter().map(|&(x, y, _)| (x, y)).collect();
            expected.sort_unstable();
            expected.dedup();
            let canvas = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
            let mut actual = nontransparent_positions(&canvas);
            actual.sort_unstable();
            assert_eq!(
                actual, expected,
                "{text:?} lost its font cell bearing or baseline"
            );
        }
    }

    #[test]
    fn label_alignment_uses_advance_and_cell_height_not_ink() {
        crate::test_support::ensure_ambient_host();
        let (mut layout, samples, bounds, size) = rasterized_label("  Wgy  ");
        layout.alignment = TextAlignment::Center;
        layout.vertical_alignment = VerticalAlignment::Middle;
        layout.bounds.height = 41.0;
        let offset = (120 - size.0 / 2, 20 - size.1 / 2);
        let mut expected: Vec<_> = samples
            .iter()
            .map(|&(x, y, _)| (x + offset.0, y + offset.1))
            .collect();
        expected.sort_unstable();
        expected.dedup();
        let canvas = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
        let mut actual = nontransparent_positions(&canvas);
        actual.sort_unstable();
        assert_eq!(actual, expected);
    }

    #[test]
    fn label_bearings_outside_layout_survive_and_cache_coordinates_stay_relative() {
        crate::test_support::ensure_ambient_host();
        let (mut layout, samples, bounds, size) = rasterized_label("ABCgy");
        layout.bounds.width = 12.0;
        layout.bounds.height = 9.0;
        layout.alignment = TextAlignment::Right;
        layout.vertical_alignment = VerticalAlignment::Bottom;
        let offset = (12 - size.0, 9 - size.1);
        let mut expected: Vec<_> = samples
            .iter()
            .map(|&(x, y, _)| (x + offset.0, y + offset.1))
            .collect();
        expected.sort_unstable();
        expected.dedup();
        let canvas = prepare_text_canvas(&layout, Wrap::None, samples.clone(), bounds, size);
        assert!(canvas.relative_quad.x < 0.0 && canvas.relative_quad.y < 0.0);
        let mut actual = nontransparent_positions(&canvas);
        actual.sort_unstable();
        assert_eq!(actual, expected);
        layout.bounds.x += 70.0;
        layout.bounds.y += 50.0;
        let moved = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
        assert_eq!(moved.relative_quad, canvas.relative_quad);
        assert_eq!(moved.pixels, canvas.pixels);
    }

    #[test]
    fn generals_bold_raster_and_measurement_resolve_the_arial_bold_face() {
        crate::test_support::ensure_ambient_host();
        let label = "fiftill";
        let (layout, samples, bounds, size) = rasterized_label_with_font(label, "Generals", true);
        let generals = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
        let (layout, samples, bounds, size) = rasterized_label_with_font(label, "Arial", true);
        let arial = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
        assert_eq!(generals.pixels, arial.pixels);
        let (layout, samples, bounds, size) = rasterized_label_with_font(label, "Arial", false);
        let regular = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
        assert_ne!(
            generals.pixels, regular.pixels,
            "real raster must distinguish bold weight"
        );
        let generals = super::super::font::GameFont::new(super::super::font::FontDesc::new(
            "Generals", 15, true,
        ))
        .unwrap();
        let arial =
            super::super::font::GameFont::new(super::super::font::FontDesc::new("Arial", 15, true))
                .unwrap();
        assert_eq!(generals.measure_text(label), arial.measure_text(label));
    }

    fn queued_command() -> UIDrawCommand {
        UIDrawCommand {
            vertices: vec![UIVertex {
                position: [0.0, 0.0, 0.0],
                tex_coord: [0.0, 0.0],
                color: [1.0, 1.0, 1.0, 1.0],
            }],
            indices: vec![0],
            texture: None,
            blend_mode: UIBlendMode::Alpha,
            scissor_rect: None,
            z_order: 0.0,
        }
    }

    #[test]
    fn ui_draw_and_vertex_budgets_reject_a_flood_at_the_boundary() {
        crate::test_support::ensure_ambient_host();
        let mut buffers = UIFrameBuffers::default();
        let mut command = queued_command();
        command.vertices.clear();
        command.indices.clear();
        buffers
            .draw_commands
            .resize(UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME - 1, command.clone());
        assert!(buffers.try_push_draw_command(command.clone()));
        assert!(!buffers.try_push_draw_command(command));
        assert_eq!(
            buffers.draw_commands.len(),
            UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME
        );

        let max = UIRenderer::MAX_UI_VERTICES;
        assert!(UIRenderer::vertex_budget_allows(max - 1, 1));
        assert!(!UIRenderer::vertex_budget_allows(max, 1));
        assert!(!UIRenderer::vertex_budget_allows(usize::MAX, 1));
    }

    #[test]
    fn overlay_frame_preserves_presentation_commands_and_resets_render_scratch() {
        crate::test_support::ensure_ambient_host();
        let mut buffers = UIFrameBuffers::default();
        buffers.draw_commands.push(queued_command());
        buffers.vertex_data.push(UIVertex {
            position: [1.0, 1.0, 0.0],
            tex_coord: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        });
        buffers.index_data.push(0);
        buffers.instance_data.push(UIInstance {
            transform: [[0.0; 4]; 4],
            color_modifier: [1.0, 1.0, 1.0, 1.0],
            texture_rect: [0.0, 0.0, 1.0, 1.0],
        });

        buffers.begin_overlay();

        assert!(buffers.open);
        assert_eq!(buffers.draw_commands.len(), 1);
        assert!(buffers.vertex_data.is_empty());
        assert!(buffers.index_data.is_empty());
        assert!(buffers.instance_data.is_empty());
    }

    #[test]
    fn overlay_frame_discards_an_abandoned_open_frame() {
        crate::test_support::ensure_ambient_host();
        let mut buffers = UIFrameBuffers::default();
        buffers.begin_fresh();
        buffers.draw_commands.push(queued_command());

        buffers.begin_overlay();

        assert!(buffers.open);
        assert!(
            buffers.draw_commands.is_empty(),
            "an already-open frame is stale rather than new presentation work"
        );
    }

    #[test]
    fn frame_end_closes_and_clears_every_buffer() {
        crate::test_support::ensure_ambient_host();
        let mut buffers = UIFrameBuffers::default();
        buffers.begin_fresh();
        buffers.draw_commands.push(queued_command());
        buffers.vertex_data.push(UIVertex {
            position: [1.0, 1.0, 0.0],
            tex_coord: [1.0, 1.0],
            color: [1.0, 1.0, 1.0, 1.0],
        });
        buffers.index_data.push(0);

        buffers.end();

        assert!(!buffers.open);
        assert!(buffers.draw_commands.is_empty());
        assert!(buffers.vertex_data.is_empty());
        assert!(buffers.index_data.is_empty());
        assert!(buffers.instance_data.is_empty());
    }
}

#[cfg(test)]
#[path = "ui_renderer/memory_font_registration_tests.rs"]
mod memory_font_registration_tests;

#[cfg(test)]
#[path = "ui_renderer/constructor_font_buffer_tests.rs"]
mod constructor_font_buffer_tests;

mod construction;

#[path = "ui_renderer/text_atlas.rs"]
mod text_atlas;

#[cfg(not(target_arch = "wasm32"))]
#[path = "ui_renderer/font_scan.rs"]
mod font_scan;

/// Immutable device service split from mutable widget cache ownership.
/// Device/queue concurrency is native WGPU service concurrency, not GUI state.
pub(crate) struct UiTextureUpload<'a> {
    device: &'a Device,
    queue: &'a Queue,
    default_texture: &'a Arc<TextureView>,
}
impl UiTextureUpload<'_> {
    fn write_rgba(&self, texture: &wgpu::Texture, width: u32, height: u32, data: &[u8]) {
        let expected_len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        let bytes_per_row = width.saturating_mul(4);
        let aligned_bytes_per_row = (bytes_per_row + 255) & !255;
        if aligned_bytes_per_row == bytes_per_row {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &data[..expected_len],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        } else {
            let mut padded = vec![0u8; aligned_bytes_per_row as usize * height as usize];
            let row_bytes = bytes_per_row as usize;
            let aligned_row_bytes = aligned_bytes_per_row as usize;
            for row in 0..height as usize {
                let src_start = row * row_bytes;
                let dst_start = row * aligned_row_bytes;
                padded[dst_start..dst_start + row_bytes]
                    .copy_from_slice(&data[src_start..src_start + row_bytes]);
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &padded,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(aligned_bytes_per_row),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    pub(crate) fn update_or_create_rgba(
        &self,
        slot: &mut Option<Arc<TextureView>>,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Arc<TextureView> {
        if width == 0 || height == 0 {
            return self.default_texture.clone();
        }
        let expected_len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if data.len() < expected_len {
            return self.default_texture.clone();
        }
        let target_extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if let Some(existing) = slot.as_ref() {
            let tex = existing.texture();
            if !Arc::ptr_eq(existing, self.default_texture)
                && tex.size() == target_extent
                && tex.format() == TextureFormat::Rgba8Unorm
                && tex.usage().contains(TextureUsages::COPY_DST)
            {
                self.write_rgba(tex, width, height, data);
                return existing.clone();
            }
        }
        let view = self.create_rgba(width, height, data);
        *slot = Some(view.clone());
        view
    }

    pub(crate) fn create_rgba(&self, width: u32, height: u32, data: &[u8]) -> Arc<TextureView> {
        if width == 0 || height == 0 {
            return self.default_texture.clone();
        }
        let expected_len = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
        if data.len() < expected_len {
            return self.default_texture.clone();
        }

        let texture = self.device.create_texture(&TextureDescriptor {
            label: Some("UI Video Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });

        self.write_rgba(&texture, width, height, data);

        Arc::new(texture.create_view(&TextureViewDescriptor::default()))
    }
}
impl UIRenderer {
    pub(crate) fn native_widget_services(
        &mut self,
    ) -> (
        &mut crate::gui::w3d_gadget_draw::NativeWidgetDrawState,
        UiTextureUpload<'_>,
    ) {
        (
            &mut self.native_widget_state,
            UiTextureUpload {
                device: &self.device,
                queue: &self.queue,
                default_texture: &self.default_texture,
            },
        )
    }
}

#[cfg(test)]
mod video_texture_reuse_tests {
    use super::*;

    fn test_device_and_queue() -> Option<(Arc<Device>, Arc<Queue>)> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            ..Default::default()
        }))
        .ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("ui-video-texture-reuse-test"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
            },
        ))
        .ok()?;
        Some((Arc::new(device), Arc::new(queue)))
    }

    #[test]
    fn construction_label_snaps_to_native_pixels_on_retained_and_projected_frames() {
        crate::test_support::ensure_ambient_host();
        let Some((device, queue)) = test_device_and_queue() else { return };
        let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
        ui.set_screen_size(2560, 1440);
        ui.draw_construction_label(Vec2::new(2151., 710.), "Building: 42%");
        ui.finish_client_presentation();
        for (scale, projected) in [(1.0_f32, false), (2., true), (1.5, true), (2., false)] {
            ui.begin_presentation_overlay_frame();
            if projected {
                ui.begin_window_projection();
                ui.project_windows(|_| panic!("world-space label projected as a window"));
            }
            ui.prepare_construction_labels(((2560. * scale) as u32, (1440. * scale) as u32));
            let buffers = &ui.frame_buffers;
            assert_eq!(buffers.queued_draws.len(), 2);
            assert!(buffers.queued_draws.iter().all(|draw| draw.texture.is_some()));
            for v in &buffers.queued_vertices {
                for coordinate in &v.position[..2] {
                    let pixel = coordinate * scale;
                    assert!((pixel - pixel.round()).abs() < 0.001);
                }
            }
            for axis in 0..2 {
                let start = buffers.queued_vertices[0];
                let end = buffers.queued_vertices[2];
                let texels = (end.tex_coord[axis] - start.tex_coord[axis]) * text_atlas::PAGE_SIZE as f32;
                let pixels = (end.position[axis] - start.position[axis]) * scale;
                assert!((pixels - texels).abs() < 0.001, "each label texel must map to one display pixel");
            }
            let left = buffers.queued_vertices[0].position[0];
            let right = buffers.queued_vertices[2].position[0];
            assert!(((left + right) * 0.5 - 2151.).abs() < 4.);
            assert!((40.0..160.0).contains(&(right - left)));
            ui.end_frame();
        }
        assert_eq!(ui.text_cache_stats().1, 3, "reuse glyphs at matching densities");
    }

    #[test]
    fn client_presentation_survives_render_only_frames_without_replaying_windows() {
        crate::test_support::ensure_ambient_host();
        let Some((device, queue)) = test_device_and_queue() else { return };
        let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
        ui.draw_text_simple("Building: 42%", Vec2::new(140., 90.), 12., [1.; 4]).unwrap();
        let label = ui.frame_buffers.queued_vertices.clone();
        assert!(!label.is_empty());
        ui.finish_client_presentation();
        for _ in 0..5 {
            ui.begin_presentation_overlay_frame();
            assert_eq!(ui.queued_draw_command_count(), 1);
            assert_eq!(ui.frame_buffers.queued_vertices[0].position, label[0].position);
            assert_eq!(ui.frame_buffers.queued_vertices[0].tex_coord, label[0].tex_coord);
            ui.begin_window_projection();
            ui.draw_rect(UIRect::new(0., 0., 20., 20.), [1.; 4], 0.);
            ui.project_windows(|_| true);
            assert_eq!(ui.queued_draw_command_count(), 1);
            ui.end_frame();
        }
        ui.finish_client_presentation();
        ui.begin_presentation_overlay_frame();
        assert_eq!(ui.queued_draw_command_count(), 0);
        ui.end_frame();

        for backend in [Some(8), None, Some(8), Some(9)] {
            ui.draw_rect(UIRect::new(0., 0., 20., 20.), [1.; 4], 0.);
            ui.finish_client_presentation();
            ui.set_screen_hud_projection(backend);
            ui.begin_presentation_overlay_frame();
            assert_eq!(ui.queued_draw_command_count(), 0, "stale HUD after switch to {backend:?}");
            ui.end_frame();
        }
    }

    #[test]
    fn cinematic_layers_project_after_hud_in_display_order_with_authored_font() {
        use crate::core::game_client::NativeDisplayOverlay;
        use crate::display::display_fx::{CopyrightOverlay, DisplayFxState};

        crate::test_support::ensure_ambient_host();
        let Some((device, queue)) = test_device_and_queue() else { return };
        let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
        ui.set_screen_size(800, 600);
        ui.begin_overlay_frame();
        ui.begin_window_projection();
        assert!(ui.mark_projected_control(31));
        let mut fx = DisplayFxState::default();
        fx.store_movie_frame(2, 2, vec![255; 16]);
        fx.set_copyright_overlay(Some(CopyrightOverlay {
            text: "Copyright".into(),
            width: 64.,
            height: 12.,
            font_size: 12.,
        }));
        fx.set_letterbox_enabled(true);
        NativeDisplayOverlay {
            fx: &mut fx,
            fade: 0.5,
            caption: Some(("Location", Some("Times New Roman - Size:16 [Bold]"))),
        }.draw(&mut ui, true);

        let mut sequence = Vec::new();
        ui.project_windows(|output| {
            match output {
                WindowOutput::Image(..) => panic!("unexpected image"),
                WindowOutput::Control(31) => sequence.push("hud"),
                WindowOutput::Control(id) => panic!("unexpected control {id}"),
                WindowOutput::Paint(draw) => {
                    if let Some((w, h, bytes)) = draw.video {
                        assert_eq!((w, h, bytes.len()), (2, 2, 16));
                        sequence.push("movie");
                    } else if let Some((layout, family, bold)) = draw.text {
                        if layout.text == "Copyright" {
                            sequence.push("copyright");
                        } else {
                            assert_eq!(layout.text, "Location");
                            assert_eq!((family, bold), ("Times New Roman", true));
                            assert_eq!((layout.bounds.width, layout.bounds.y), (780., 540.));
                            assert!(layout.word_wrap);
                            sequence.push("caption");
                        }
                    } else {
                        assert_eq!(draw.vertices[draw.indices[0] as usize].color, [0., 0., 0., 0.5]);
                        sequence.push("bar");
                    }
                }
            }
            true
        });
        assert_eq!(sequence, ["hud", "movie", "copyright", "bar", "bar", "caption"]);
        assert_eq!(ui.queued_draw_command_count(), 0);
    }

    #[test]
    fn screen_hud_keeps_clipped_text_and_cursor_across_repaints_until_update_or_world_change() {
        crate::test_support::ensure_ambient_host();
        let Some((device, queue)) = test_device_and_queue() else { return };
        let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
        let rect = UIRect::new(10., 20., 60., 30.);
        let paint = |renderer: &mut UIRenderer| {
            renderer.draw_text_simple_named_with_scissor(
                "Objective", Vec2::ZERO, 12., [1.; 4], "Times New Roman", true, rect,
            ).unwrap();
            renderer.draw_rect(rect, [0.5; 4], 0.);
            renderer.draw_text_simple("01:05", Vec2::ZERO, 10., [1.; 4]).unwrap();
        };
        ui.set_screen_hud_projection(Some(2));
        ui.draw_rect(rect, [1.; 4], 0.);
        ui.paint_screen_hud(paint);
        ui.draw_rect(rect, [1.; 4], 0.);
        for expected_world_draws in [2, 0] {
            ui.set_screen_hud_projection(Some(2));
            ui.begin_overlay_frame();
            ui.begin_window_projection();
            assert!(ui.mark_projected_control(31));
            let mut sequence = Vec::new();
            ui.project_windows(|output| {
                match output {
                    WindowOutput::Paint(draw) => {
                        if let Some((layout, family, bold)) = draw.text {
                            assert_eq!(family, if bold { "Times New Roman" } else { "Arial" });
                            assert_eq!(bold, layout.text == "Objective");
                            assert_eq!(draw.clip, bold.then_some(rect));
                            sequence.push(layout.text.clone());
                        } else {
                            assert_eq!(draw.vertices[draw.indices[0] as usize].color, [0.5; 4]);
                            sequence.push("cursor".into());
                        }
                    }
                    WindowOutput::Image(..) => panic!("unexpected image"),
                    WindowOutput::Control(id) => sequence.push(id.to_string()),
                }
                true
            });
            assert_eq!(sequence, ["Objective", "cursor", "01:05", "31"]);
            assert_eq!(ui.queued_draw_command_count(), expected_world_draws);
            ui.end_frame();
        }
        ui.paint_screen_hud(|_| {});
        ui.begin_window_projection();
        ui.project_windows(|_| panic!("expired HUD still visible"));
        ui.paint_screen_hud(paint);
        ui.set_screen_hud_projection(Some(3));
        ui.begin_window_projection();
        ui.project_windows(|_| panic!("old world HUD still visible"));
        ui.set_screen_hud_projection(None);
        ui.paint_screen_hud(|renderer| renderer.draw_rect(rect, [1.; 4], 0.));
        ui.begin_window_projection();
        ui.project_windows(|_| panic!("classic HUD should stay on WGPU"));
        assert_eq!(ui.queued_draw_command_count(), 1);
        ui.end_frame();
    }

    #[test]
    fn projected_images_keep_clip_rotation_and_only_tessellate_on_rejection() {
        use crate::display::DrawImageMode;
        use crate::display::display_fx::{DisplayDrawFacts, queue_draw_image_mesh_on};

        crate::test_support::ensure_ambient_host();
        let Some((device, queue)) = test_device_and_queue() else { return };
        let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
        let texture = ui.create_texture_from_rgba(1, 1, &[255; 4]);
        let display = DisplayDrawFacts {
            clip_region: Some([10., 0., 40., 10.]),
            ..Default::default()
        };
        let paint = |ui: &mut UIRenderer, rotated| {
            assert!(queue_draw_image_mesh_on(
                ui, &display, texture.clone(), 0., 0., 40., 20.,
                0., 0., 1., 1., [1., 1., 1., 0.5], DrawImageMode::Alpha, rotated,
            ));
        };
        ui.begin_overlay_frame();
        ui.begin_window_projection();
        paint(&mut ui, false);
        assert!(ui.mark_projected_control(7));
        paint(&mut ui, true);
        assert!(ui.frame_buffers.queued_vertices.is_empty());
        let mut order = Vec::new();
        ui.project_windows(|output| match output {
            WindowOutput::Image(image, _, None) => {
                assert_eq!(image.rect, UIRect::new(10., 0., 30., 10.));
                assert_eq!(image.color[3], 0.5);
                if image.rotated {
                    assert_eq!(image.uv, UIRect::new(0.5, 0.25, 0.5, 0.75));
                } else {
                    assert_eq!(image.uv, UIRect::new(0.25, 0., 0.75, 0.5));
                }
                order.push(if image.rotated { 2 } else { 1 });
                !image.rotated
            }
            WindowOutput::Control(id) => {
                order.push(id);
                true
            }
            _ => panic!("unexpected draw"),
        });
        assert_eq!(order, [1, 7, 2]);
        assert_eq!(ui.queued_draw_command_count(), 1);
        assert_eq!(ui.frame_buffers.queued_vertices.len(), 4);
        assert_eq!(ui.frame_buffers.queued_vertices[0].tex_coord, [1., 0.25]);
        assert_eq!(ui.frame_buffers.queued_vertices[2].tex_coord, [0.5, 1.]);
        ui.end_frame();
        ui.begin_overlay_frame();
        paint(&mut ui, true);
        assert_eq!(ui.frame_buffers.queued_vertices.len(), 6);
        ui.end_frame();
    }

    #[test]
    fn projection_keeps_world_annotations_and_only_consumes_accepted_window_draws() {
        crate::test_support::ensure_ambient_host();
        let Some((device, queue)) = test_device_and_queue() else { return };
        let mut ui = UIRenderer::new(device, queue, TextureFormat::Bgra8Unorm).unwrap();
        ui.begin_overlay_frame();
        let rect = UIRect::new(10., 20., 60., 30.);
        ui.draw_rect(rect, [1.; 4], 0.);
        ui.begin_window_projection();
        ui.draw_rect(rect, [0.5; 4], 0.);
        // Background art precedes LeftHUD, foreground art and labels follow.
        let mut windows = crate::gui::window_manager::WindowManager::new();
        let left = windows.test_create_window(None, 0, 0, 100, 100).unwrap();
        left.borrow_mut().set_radar_draw_callback();
        let command = windows.test_create_window(None, 0, 0, 100, 100).unwrap();
        let above = windows.test_create_window(None, 0, 0, 100, 100).unwrap();
        above.borrow_mut().set_status(crate::gui::game_window::WindowStatus::ABOVE);
        left.borrow_mut().set_status(crate::gui::game_window::WindowStatus::BELOW);
        let ids = [left.borrow().get_id(), command.borrow().get_id(), above.borrow().get_id()];
        let mut button = crate::gui::gadgets::button::PushButton::new(ids[1] as u32, 0, 0, 100, 100);
        button.set_inverse_clock(37, crate::gui::gadgets::Color::RED);
        command.borrow_mut().set_widget(crate::gui::game_window::WindowWidget::PushButton(button));
        let clock_armed = || {
            matches!(command.borrow().widget(), Some(crate::gui::game_window::WindowWidget::PushButton(button)) if button.clock_request().is_some())
        };
        assert!(clock_armed());
        windows.draw_all(&mut crate::gui::window_draw_context::WindowDrawContext {
            delegated_windows: &ids,
            renderer: Some(&mut ui),
            ..Default::default()
        });
        ui.draw_text_simple_named_with_scissor(
            "Build", Vec2::ZERO, 12., [1.; 4], "Generals", true, rect,
        ).unwrap();
        ui.draw_rect(rect, [0.7; 4], 0.);
        assert!(!clock_armed());
        assert!(ui.mark_projected_control(99));
        let mut positions = Vec::new();
        let mut count = 0;
        ui.project_windows(|output| {
            let draw = match output {
                WindowOutput::Image(..) => panic!("unexpected image"),
                WindowOutput::Control(id) => {
                    positions.push((count, id));
                    return true;
                }
                WindowOutput::Paint(draw) => draw,
            };
            count += 1;
            if count == 2 {
                let (label, family, bold) = draw.text.unwrap();
                assert_eq!(family, "Arial");
                assert_eq!(label.text, "Build");
                assert!(bold);
                assert_eq!(draw.clip, Some(rect));
            }
            count != 3
        });
        assert_eq!(count, 3);
        assert_eq!(positions, [(1, ids[0]), (1, ids[1]), (1, ids[2]), (3, 99)]);
        assert_eq!(ui.queued_draw_command_count(), 2);
        ui.end_frame();
        ui.begin_overlay_frame();
        ui.begin_window_projection();
        ui.project_windows(|_| panic!("prior frame leaked"));
        ui.end_frame();
    }

    #[test]
    fn update_or_create_rgba_reuses_matching_texture_and_reallocates_on_resize() {
        let Some((device, queue)) = test_device_and_queue() else {
            return;
        };
        let default_tex = device.create_texture(&TextureDescriptor {
            label: Some("default"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let default_view = Arc::new(default_tex.create_view(&TextureViewDescriptor::default()));
        let upload = UiTextureUpload {
            device: &device,
            queue: &queue,
            default_texture: &default_view,
        };

        let mut slot: Option<Arc<TextureView>> = None;
        let frame_a = vec![0x22u8; 4 * 4 * 4];
        let frame_b = vec![0x88u8; 4 * 4 * 4];
        let frame_big = vec![0xEEu8; 8 * 4 * 4];

        let first = upload.update_or_create_rgba(&mut slot, 4, 4, &frame_a);
        let second = upload.update_or_create_rgba(&mut slot, 4, 4, &frame_b);
        assert!(
            Arc::ptr_eq(&first, &second),
            "same-size refresh must update the resident GPU texture in place"
        );

        let resized = upload.update_or_create_rgba(&mut slot, 8, 4, &frame_big);
        assert!(
            !Arc::ptr_eq(&second, &resized),
            "size change must allocate a fresh GPU texture with the new extent"
        );
        assert_eq!(resized.texture().size().width, 8);
        assert_eq!(resized.texture().size().height, 4);
    }
}
