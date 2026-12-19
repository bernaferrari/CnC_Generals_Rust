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

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
// Kept in module scope for untouched `ui_renderer/construction.rs` (`use super::*;`).
use cosmic_text::{Attrs, Color as TextColor, Family, Metrics, Weight, Wrap};
// Kept in module scope for untouched `ui_renderer/*_tests.rs` (`use super::*;`).
#[cfg(test)]
use cosmic_text::{Buffer as TextBuffer, FontSystem, Stretch, Style};
use glam::{Mat4, Vec2};
use parking_lot::Mutex;
use thiserror::Error;
use wgpu::{
    BindGroup, BindGroupLayout, Buffer, BufferUsages, Device, Queue, Sampler, ShaderModule,
    TextureFormat, TextureView,
};

mod construction;
mod draw;
#[cfg(not(target_arch = "wasm32"))]
#[path = "ui_renderer/font_scan.rs"]
mod font_scan;
mod pipelines;
mod projection;
mod text;
#[path = "ui_renderer/text_atlas.rs"]
mod text_atlas;
mod textures;

#[cfg(test)]
#[path = "ui_renderer/constructor_font_buffer_tests.rs"]
mod constructor_font_buffer_tests;
#[cfg(test)]
#[path = "ui_renderer/memory_font_registration_tests.rs"]
mod memory_font_registration_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod video_texture_reuse_tests;

use self::draw::{UIFrameBuffers, UiDiagnosticsState};
use self::pipelines::{
    INITIAL_INDEX_CAPACITY, INITIAL_VERTEX_CAPACITY, MAX_UI_INDICES, UiGpuResources, UiPipelines,
    grow_geometry_buffer,
};
use self::projection::{ScreenHud, WindowProjection};
#[cfg(test)]
use self::text::RasterizedText;
pub(super) use self::text::ui_font_system;
use self::text::{FontRuntime, initialize_font_text_buffer};
// `composite_glyph_pixel` is imported by untouched `ui_renderer/construction.rs` via `use super::*;`.
use self::text::composite_glyph_pixel;
pub(crate) use self::textures::UiTextureUpload;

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

/// Vertex data for UI rendering
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct UIVertex {
    pub position: [f32; 3],  // xyz
    pub tex_coord: [f32; 2], // uv
    pub color: [f32; 4],     // rgba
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

/// Rendering performance statistics
#[derive(Debug, Clone, Default)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub vertices_rendered: u32,
    pub triangles_rendered: u32,
    pub texture_switches: u32,
    pub render_time_ms: f32,
}

/// UI Renderer - main rendering system
pub struct UIRenderer {
    pub(super) native_widget_state: crate::gui::w3d_gadget_draw::NativeWidgetDrawState,
    pub(super) device: Arc<Device>,
    pub(super) queue: Arc<Queue>,

    pub(super) pipelines: UiPipelines,

    // Shader modules
    ui_shader: ShaderModule,
    text_shader: ShaderModule,

    // Bind group layouts
    uniform_bind_group_layout: BindGroupLayout,
    pub(super) texture_bind_group_layout: BindGroupLayout,

    // Buffers
    pub(super) vertex_buffer: Buffer,
    pub(super) index_buffer: Buffer,
    instance_buffer: Buffer,
    pub(super) uniform_buffer: Buffer,
    pub(super) vertex_capacity: usize,
    pub(super) index_capacity: usize,

    // Bind groups
    pub(super) uniform_bind_group: BindGroup,
    /// Bind groups are immutable per texture view, so cache them keyed by the
    /// view (wgpu handles hash/compare by unique resource identity) and reuse
    /// across frames instead of recreating one per texture switch per frame.
    pub(super) texture_bind_groups: HashMap<TextureView, BindGroup>,

    // Text rendering system. cosmic_text types are `Send + !Sync`; wrap them
    // so UIRenderer can live in `Arc<RwLock<UIRenderer>>` without a lying
    // `unsafe impl Sync`.
    pub(super) font_runtime: Mutex<FontRuntime>,
    /// C++ DisplayString retains rasterized sentences. Labels are packed
    /// into shared text pages (R11); each keeps its placed quad, because the
    /// canvas may exceed the layout bounds so real glyph extents are never
    /// clipped.
    pub(super) text_atlas: text_atlas::TextAtlas,
    pub(super) construction_text_scale: f32,

    // Textures and samplers
    pub(super) default_texture: Arc<TextureView>,
    pub(super) default_texture_bind_group: BindGroup,
    /// Resident video/dynamic RGBA textures keyed by caller slot ID so
    /// streaming frames upload via `queue.write_texture` without reallocating
    /// textures, views, or bind groups every frame.
    pub(super) video_textures: HashMap<u64, Arc<TextureView>>,
    pub(super) linear_sampler: Sampler,
    nearest_sampler: Sampler,

    // Rendering state
    pub(super) screen_size: (u32, u32),
    pub(super) view_projection: Mat4,
    pub(super) current_time: f32,

    // Command batching
    pub(super) frame_buffers: UIFrameBuffers,
    pub(super) presentation: UIFrameBuffers,
    pub(super) projection: WindowProjection,
    pub(super) screen_hud: Option<Box<ScreenHud>>,
    diagnostics: UiDiagnosticsState,

    // Performance statistics
    pub(super) last_frame_stats: RenderStats,
}

impl UIRenderer {
    /// Hard cap on queued gadget draws per frame. A runaway border-tile or
    /// WND re-draw loop used to push hundreds of millions of verts and get
    /// the process SIGKILL'd (code=None) mid-InGame construct.
    pub const MAX_DRAW_COMMANDS_PER_FRAME: usize = 8_192;
    pub const MAX_UI_VERTICES: usize = 1 << 20;

    /// Create a new UI renderer
    pub fn new(device: Arc<Device>, queue: Arc<Queue>, format: TextureFormat) -> Result<Self> {
        let font_system = ui_font_system();
        let text_buffer = initialize_font_text_buffer();
        let gpu = UiGpuResources::new(&device, &queue, format);

        Ok(Self {
            native_widget_state: Default::default(),
            device,
            queue,
            pipelines: gpu.pipelines,
            ui_shader: gpu.ui_shader,
            text_shader: gpu.text_shader,
            uniform_bind_group_layout: gpu.uniform_bind_group_layout,
            texture_bind_group_layout: gpu.texture_bind_group_layout,
            font_runtime: Mutex::new(FontRuntime::new(font_system, text_buffer)),
            text_atlas: text_atlas::TextAtlas::default(),
            construction_text_scale: 1.,
            texture_bind_groups: HashMap::new(),
            vertex_buffer: gpu.vertex_buffer,
            index_buffer: gpu.index_buffer,
            instance_buffer: gpu.instance_buffer,
            uniform_buffer: gpu.uniform_buffer,
            vertex_capacity: INITIAL_VERTEX_CAPACITY,
            index_capacity: INITIAL_INDEX_CAPACITY,
            uniform_bind_group: gpu.uniform_bind_group,
            default_texture: gpu.default_texture,
            default_texture_bind_group: gpu.default_texture_bind_group,
            video_textures: HashMap::new(),
            linear_sampler: gpu.linear_sampler,
            nearest_sampler: gpu.nearest_sampler,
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

    pub(super) fn ensure_geometry_buffer_capacity_for(
        &mut self,
        required_vertices: usize,
        required_indices: usize,
    ) -> bool {
        // Fail-closed caps: runaway draw command storms (bad sizes / reentry)
        // previously requested multi-GB UI buffers and aborted the process
        // (wgpu Validation Error: Buffer size > max buffer size).
        if required_vertices > Self::MAX_UI_VERTICES {
            log::error!(
                "UI vertex flood ({} > {}); clearing draw geometry to fail closed",
                required_vertices,
                Self::MAX_UI_VERTICES
            );
            self.frame_buffers.clear_all();
            return false;
        }
        grow_geometry_buffer(
            &self.device,
            &mut self.vertex_buffer,
            &mut self.vertex_capacity,
            required_vertices,
            Self::MAX_UI_VERTICES,
            std::mem::size_of::<UIVertex>(),
            "UI Vertex Buffer",
            BufferUsages::VERTEX | BufferUsages::COPY_DST,
        );

        if required_indices > MAX_UI_INDICES {
            log::error!(
                "UI index flood ({} > {}); clearing draw geometry to fail closed",
                required_indices,
                MAX_UI_INDICES
            );
            self.frame_buffers.clear_all();
            return false;
        }
        grow_geometry_buffer(
            &self.device,
            &mut self.index_buffer,
            &mut self.index_capacity,
            required_indices,
            MAX_UI_INDICES,
            std::mem::size_of::<u32>(),
            "UI Index Buffer",
            BufferUsages::INDEX | BufferUsages::COPY_DST,
        );
        true
    }

    pub(super) fn vertex_budget_allows(current: usize, incoming: usize) -> bool {
        current
            .checked_add(incoming)
            .is_some_and(|total| total <= Self::MAX_UI_VERTICES)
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
    /// The normal display path should use [`Self::begin_frame`]. This variant
    /// is for Main's sole-present path, where GameClient updates selection and
    /// drawable UI before the post-scene WND traversal happens.
    pub fn begin_overlay_frame(&mut self) {
        self.frame_buffers.begin_overlay();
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

    /// Get rendering statistics from the last frame
    pub fn get_stats(&self) -> &RenderStats {
        &self.last_frame_stats
    }

    /// Number of queued draw commands for the current frame before render().
    pub fn queued_draw_command_count(&self) -> usize {
        self.frame_buffers.queued_draws.len() + self.frame_buffers.draw_commands.len()
    }
}
