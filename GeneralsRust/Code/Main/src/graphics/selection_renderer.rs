//! Tactical overlays for health bars, drag selection, and ground effects.
//!
//! Selection appears on the drawable through its flash envelope and above it
//! through `Drawable::drawHealthBar`. The drag marquee is the separate
//! screen-space primitive in `W3DInGameUI::drawSelectionRegion`.

use crate::presentation_frame::ShadowSource;
use glam::{Mat4, Vec2, Vec3};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use crate::platform::MonotonicInstant as Instant;
use std::time::Duration;
use wgpu::util::DeviceExt;

// ---------------------------------------------------------------------------
// Constants (C++ parity)
// ---------------------------------------------------------------------------

/// C++ `W3DInGameUI::drawSelectionRegion()` uses `drawOpenRect(..., 2.0f,
/// 0x9933FF33)`: a two-pixel, 60%-alpha green screen-space border.
const DRAG_RECT_COLOR: [f32; 4] = [0.2, 1.0, 0.2, 0.6];
const DRAG_RECT_LINE_WIDTH_PX: f32 = 2.0;

/// C++ `InGameUI::postDraw()` draws the active RMB camera anchor as two black
/// drop rectangles followed by two opaque green center rectangles.
const RMB_SCROLL_ANCHOR_DROP_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const RMB_SCROLL_ANCHOR_MAIN_COLOR: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const RMB_SCROLL_ANCHOR_HALF_SIZE_PX: f32 = 2.0;
const RMB_SCROLL_ANCHOR_RATIO: f32 = 4.0;

const TERRAIN_Y_OFFSET: f32 = 0.5;
const GROUND_FLOATS: usize = 10; // world xyz, rgba, local uv, effect
const LINE_EFFECT: f32 = 2.0;

// ---------------------------------------------------------------------------
// Selection render data
// ---------------------------------------------------------------------------
/// The same operation that the mouse translator will commit on release.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MarqueeMode {
    #[default]
    Classic,
    Replace,
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DragSelectRect {
    pub mode: MarqueeMode,
    pub start: Vec2,
    pub end: Vec2,
    pub window_width: f32,
    pub window_height: f32,
}

impl DragSelectRect {
    fn is_valid(&self) -> bool {
        self.start.is_finite()
            && self.end.is_finite()
            && self.window_width.is_finite()
            && self.window_width > 0.0
            && self.window_height.is_finite()
            && self.window_height > 0.0
    }
}

/// A C++ `InGameUI::postDraw()` RMB-scroll anchor expressed in screen pixels.
/// It remains an ephemeral Main presentation: it is derived from the
/// active input gesture, not simulation state or a savegame payload.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RmbScrollAnchorOverlay {
    pub position: Vec2,
    pub window_size: Vec2,
}

impl RmbScrollAnchorOverlay {
    /// Return an overlay only for the same condition as C++
    /// `LookAtTranslator::getRMBScrollAnchor()`: a live RMB scroll gesture
    /// with an available anchor, plus the player's DrawScrollAnchor setting.
    pub fn from_active_rmb_scroll(
        draw_anchor: bool,
        is_rmb_scrolling: bool,
        rmb_scroll_anchor: Option<(f32, f32)>,
        display_size: (f32, f32),
    ) -> Option<Self> {
        if !draw_anchor || !is_rmb_scrolling {
            return None;
        }
        let (x, y) = rmb_scroll_anchor?;
        let (width, height) = display_size;
        if !x.is_finite()
            || !y.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return None;
        }
        Some(Self {
            position: Vec2::new(x, y),
            window_size: Vec2::new(width, height),
        })
    }
}

/// Draw the border and any modern fill and modifier sign as instances of
/// the existing screen-space quad. The sign keeps group edits legible without
/// relying on colour, and moves with the drag endpoint in any direction.
fn drag_rect_screen_vertices(rect: &DragSelectRect) -> Vec<f32> {
    if !rect.is_valid() {
        return Vec::new();
    }

    let viewport_width = rect.window_width.max(1.0);
    let viewport_height = rect.window_height.max(1.0);
    let left = (rect.start.x.min(rect.end.x) / viewport_width) * 2.0 - 1.0;
    let right = (rect.start.x.max(rect.end.x) / viewport_width) * 2.0 - 1.0;
    let top = 1.0 - (rect.start.y.min(rect.end.y) / viewport_height) * 2.0;
    let bottom = 1.0 - (rect.start.y.max(rect.end.y) / viewport_height) * 2.0;
    // Pixel → clip scale is two clip units per viewport dimension.  A two
    // pixel line therefore has a half-thickness of `2 / dimension`.
    let half_width = DRAG_RECT_LINE_WIDTH_PX / viewport_width;
    let half_height = DRAG_RECT_LINE_WIDTH_PX / viewport_height;

    let color = match rect.mode {
        MarqueeMode::Classic => DRAG_RECT_COLOR,
        MarqueeMode::Replace => [0.38, 1.0, 0.72, 0.90],
        MarqueeMode::Add => [0.43, 0.86, 1.0, 0.96],
        MarqueeMode::Remove => [1.0, 0.73, 0.34, 0.96],
    };
    let mut vertices = Vec::with_capacity(8 * 8);
    if rect.mode != MarqueeMode::Classic {
        vertices.extend_from_slice(&[left, bottom, right, top]);
        vertices.extend_from_slice(&[color[0], color[1], color[2], 0.08]);
    }
    let mut push_quad = |min_x: f32, min_y: f32, max_x: f32, max_y: f32| {
        vertices.extend_from_slice(&[min_x, min_y, max_x, max_y]);
        vertices.extend_from_slice(&color);
    };

    push_quad(
        left - half_width,
        bottom - half_height,
        right + half_width,
        bottom + half_height,
    );
    push_quad(
        left - half_width,
        top - half_height,
        right + half_width,
        top + half_height,
    );
    push_quad(
        left - half_width,
        bottom - half_height,
        left + half_width,
        top + half_height,
    );
    push_quad(
        right - half_width,
        bottom - half_height,
        right + half_width,
        top + half_height,
    );
    if matches!(rect.mode, MarqueeMode::Add | MarqueeMode::Remove) {
        let viewport = Vec2::new(viewport_width, viewport_height);
        let direction = (rect.end - rect.start).signum();
        let badge = (rect.end + direction * 16. - Vec2::splat(8.))
            .clamp(Vec2::ZERO, (viewport - Vec2::splat(16.)).max(Vec2::ZERO))
            .round();
        append_screen_fill_rect_vertices(
            &mut vertices, badge, Vec2::splat(16.), viewport, [0.03, 0.08, 0.11, 0.90],
        );
        append_screen_fill_rect_vertices(
            &mut vertices, badge + Vec2::new(3., 7.), Vec2::new(10., 2.), viewport, color,
        );
        if rect.mode == MarqueeMode::Add {
            append_screen_fill_rect_vertices(
                &mut vertices, badge + Vec2::new(7., 3.), Vec2::new(2., 10.), viewport, color,
            );
        }
    }
    vertices
}

/// Append one C++ `Display::drawFillRect` equivalent in screen pixels to a
/// clip-space colored-quad vertex stream.
fn append_screen_fill_rect_vertices(
    vertices: &mut Vec<f32>,
    origin: Vec2,
    size: Vec2,
    viewport: Vec2,
    color: [f32; 4],
) {
    let left = (origin.x / viewport.x) * 2.0 - 1.0;
    let right = ((origin.x + size.x) / viewport.x) * 2.0 - 1.0;
    let top = 1.0 - (origin.y / viewport.y) * 2.0;
    let bottom = 1.0 - ((origin.y + size.y) / viewport.y) * 2.0;
    vertices.extend_from_slice(&[left, bottom, right, top]);
    vertices.extend_from_slice(&color);
}

/// Pack C++ `InGameUI.cpp:3786-3801` exactly: four filled rectangles in draw
/// order, black horizontal/vertical drop then green horizontal/vertical main.
/// The same existing screen-space quad shader that draws the selection marquee
/// consumes the resulting vertices; this adds no shader or render subsystem.
fn rmb_scroll_anchor_screen_vertices(anchor: &RmbScrollAnchorOverlay) -> Vec<f32> {
    let w = RMB_SCROLL_ANCHOR_HALF_SIZE_PX;
    let h = RMB_SCROLL_ANCHOR_HALF_SIZE_PX;
    let ratio = RMB_SCROLL_ANCHOR_RATIO;
    let position = anchor.position;
    let viewport = anchor.window_size;
    let mut vertices = Vec::with_capacity(4 * 8);

    append_screen_fill_rect_vertices(
        &mut vertices,
        Vec2::new(position.x - w * ratio - 1.0, position.y - h - 1.0),
        Vec2::new(w * 2.0 * ratio + 3.0, h * 2.0 + 3.0),
        viewport,
        RMB_SCROLL_ANCHOR_DROP_COLOR,
    );
    append_screen_fill_rect_vertices(
        &mut vertices,
        Vec2::new(position.x - w - 1.0, position.y - h * ratio - 1.0),
        Vec2::new(w * 2.0 + 3.0, h * 2.0 * ratio + 3.0),
        viewport,
        RMB_SCROLL_ANCHOR_DROP_COLOR,
    );
    append_screen_fill_rect_vertices(
        &mut vertices,
        Vec2::new(position.x - w * ratio, position.y - h),
        Vec2::new(w * 2.0 * ratio + 1.0, h * 2.0 + 1.0),
        viewport,
        RMB_SCROLL_ANCHOR_MAIN_COLOR,
    );
    append_screen_fill_rect_vertices(
        &mut vertices,
        Vec2::new(position.x - w, position.y - h * ratio),
        Vec2::new(w * 2.0 + 1.0, h * 2.0 * ratio + 1.0),
        viewport,
        RMB_SCROLL_ANCHOR_MAIN_COLOR,
    );
    vertices
}

/// Per-primitive mode for the ground shader, independent of custom cursor colors.
#[derive(Debug, Clone, Copy)]
pub enum GroundEffect {
    Shadow,
    Radius,
    Cast {
        along: Vec2,
        across: Vec2,
        shift: Vec2,
    },
}

#[derive(Debug, Clone)]
pub struct GroundCircle {
    pub effect: GroundEffect,
    pub position: Vec3,
    pub radius: f32,
    pub color: [f32; 4],
}

// ---------------------------------------------------------------------------
// WGSL shaders
// ---------------------------------------------------------------------------

// Single WGSL module: both entry points must live in the same ShaderModule
// (create_render_pipeline references vs_main + fs_main on `module`).
const SELECTION_SHADER: &str = r"
struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) local: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) vertex_color: vec4<f32>,
    @location(1) local: vec3<f32>,
};

@group(0) @binding(0) var<uniform> view_proj: mat4x4<f32>;

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.clip_position = view_proj * vec4<f32>(input.position, 1.0);
    output.vertex_color = input.color;
    output.local = input.local;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let color = input.vertex_color;
    let uv = input.local.xy;
    let radius = length(uv);
    // Use the signed coordinate for line derivatives so the two sides of a
    // subpixel stroke cannot cancel each other at its center.
    let stroke = clamp(fwidth(uv.y) * 0.5, 0.015, 0.5);
    let pixel = clamp(length(vec2<f32>(dpdx(radius), dpdy(radius))), 0.001, 0.16);
    var alpha = color.a;
    if input.local.z < -0.5 {
        // A small, feathered hull, with the long axis following the caster.
        let q = abs(uv) - vec2f(0.52, 0.34);
        let edge = length(max(q, vec2f(0.))) + min(max(q.x, q.y), 0.);
        alpha *= 1. - smoothstep(-0.14, 0.48, edge);
    } else if input.local.z > 1.5 {
        // Move and attack paths. The quad is twice the authored stroke width.
        alpha *= 1.0 - smoothstep(0.5 - stroke, 0.5 + stroke, abs(uv.y));
    } else if input.local.z > 0.5 {
        // Keep the interior readable and the entire rim inside the legal radius.
        let inset = 1.0 - radius;
        let rim = 1.0 - smoothstep(1.5 * pixel, 2.75 * pixel, inset);
        // Large scan areas can cover the whole viewport. Concentrate color
        // in a narrow inner band so the map and fog retain their contrast.
        let band = 1.0 - smoothstep(0.0, min(0.24, 24.0 * pixel), inset);
        alpha = mix(alpha * (0.105 + 0.28 * band), min(1.0, alpha * 2.0), rim)
            * smoothstep(0.0, pixel, inset);
    } else {
        // Fallback contact shadows only. Preserve the center opacity and
        // feather continuously to transparent at the authored extent.
        alpha *= 1.0 - smoothstep(0.18, 1.0, radius);
    }
    return vec4<f32>(color.rgb, alpha);
}
";

/// The drag marquee is a Display/UI primitive in C++, not terrain geometry.
/// Its vertices already arrive in clip coordinates, so this shader deliberately
/// has no camera uniform and no depth attachment.
const DRAG_RECT_SHADER: &str = r"
struct VertexInput {
    @location(0) bounds: vec4<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) vertex_color: vec4<f32>,
};

@vertex
fn vs_main(input: VertexInput, @builtin(vertex_index) i: u32) -> VertexOutput {
    var output: VertexOutput;
    let corner = array<u32, 6>(0u, 1u, 3u, 0u, 3u, 2u)[i];
    let xy = select(input.bounds.xy, input.bounds.zw, (vec2u(corner) & vec2u(1u, 2u)) != vec2u(0u));
    output.clip_position = vec4f(xy, 0.0, 1.0);
    output.vertex_color = input.color;
    return output;
}

@fragment
fn fs_main(@location(0) vertex_color: vec4<f32>) -> @location(0) vec4<f32> {
    return vertex_color;
}
";

// ---------------------------------------------------------------------------
// SelectionRenderer
// ---------------------------------------------------------------------------

#[derive(Default)]
struct SelectionDynamicBuffers {
    world_vertices: Option<(wgpu::Buffer, u64)>,
    world_indices: Option<(wgpu::Buffer, u64)>,
    last_view_proj: Option<[f32; 16]>,
    overlays: std::collections::HashMap<&'static str, (wgpu::Buffer, u64)>,
}

impl SelectionDynamicBuffers {
    fn upload<'a>(
        slot: &'a mut Option<(wgpu::Buffer, u64)>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        usage: wgpu::BufferUsages,
        label: &'static str,
        bytes: &[u8],
    ) -> &'a wgpu::Buffer {
        let required = (bytes.len() as u64).max(4);
        let needs_alloc = slot.as_ref().is_none_or(|(_, cap)| *cap < required);
        if needs_alloc {
            let cap = required.next_power_of_two().max(256);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: cap,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            *slot = Some((buffer, cap));
        }
        let (buffer, _) = slot.as_ref().expect("buffer allocated");
        queue.write_buffer(buffer, 0, bytes);
        buffer
    }
}

pub struct SelectionRenderer {
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    pipeline: wgpu::RenderPipeline,
    drag_rect_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    buffers: parking_lot::Mutex<SelectionDynamicBuffers>,
}

/// One GPU resource set per active render-pipeline device. The callbacks keep
/// their own Arc alive until submission even if a later device replaces it.
#[derive(Default)]
pub(crate) struct SelectionRendererCache {
    renderer: Option<Arc<SelectionRenderer>>,
    creations: u64,
    build_time: Duration,
}

impl SelectionRendererCache {
    pub(crate) fn get_or_create(
        &mut self,
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
    ) -> Arc<SelectionRenderer> {
        if let Some(renderer) = self.renderer.as_ref()
            && Arc::ptr_eq(&renderer.device, &device)
            && Arc::ptr_eq(&renderer.queue, &queue)
        {
            return Arc::clone(renderer);
        }

        let started = Instant::now();
        let renderer = Arc::new(SelectionRenderer::new(device, queue));
        let elapsed = started.elapsed();
        self.creations += 1;
        self.build_time += elapsed;
        log::info!(
            "Selection renderer GPU resources: creations={} latest_build={:?} total_build={:?}",
            self.creations,
            elapsed,
            self.build_time,
        );
        self.renderer = Some(Arc::clone(&renderer));
        renderer
    }

    pub(crate) fn creation_count(&self) -> u64 {
        self.creations
    }

    pub(crate) fn build_time(&self) -> Duration {
        self.build_time
    }
}

impl SelectionRenderer {
    pub fn new(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("selection_overlay_shader"),
            source: wgpu::ShaderSource::Wgsl(SELECTION_SHADER.into()),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selection_view_proj_ubo"),
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("selection_uniform_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("selection_uniform_bg"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("selection_pipeline_layout"),
            bind_group_layouts: &[Some(&uniform_bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("selection_overlay_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: (GROUND_FLOATS * size_of::<f32>()) as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x3],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: ww3d_gpu::SCENE_DEPTH_FORMAT,
                // Even fully transparent corners of a decal must leave scene depth intact.
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let drag_rect_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("selection_drag_rect_shader"),
            source: wgpu::ShaderSource::Wgsl(DRAG_RECT_SHADER.into()),
        });
        let drag_rect_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("selection_drag_rect_pipeline_layout"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
        let drag_rect_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("selection_drag_rect_pipeline"),
            layout: Some(&drag_rect_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &drag_rect_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 32,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &drag_rect_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            device,
            queue,
            pipeline,
            drag_rect_pipeline,
            uniform_buffer,
            uniform_bind_group,
            buffers: parking_lot::Mutex::new(SelectionDynamicBuffers::default()),
        }
    }

    pub fn draw(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        view_proj: &Mat4,
        ground_circles: &[GroundCircle],
        order_line_vertices: &[f32],
    ) {
        // Shadows, ground markers and orders share the same depth and blend state.
        let quads = ground_circles.len() + order_line_vertices.len() / 14;
        let mut vertices = Vec::with_capacity(quads * 4 * GROUND_FLOATS);
        let mut indices = Vec::with_capacity(quads * 6);
        for circle in ground_circles {
            Self::append_ground_circle(&mut vertices, &mut indices, circle);
        }
        Self::append_order_line_segments(&mut vertices, &mut indices, order_line_vertices);
        if indices.is_empty() {
            return;
        }
        let vertex_bytes: &[u8] = bytemuck::cast_slice(&vertices);
        let index_bytes: &[u8] = bytemuck::cast_slice(&indices);
        let mut bufs = self.buffers.lock();
        let bufs = &mut *bufs;
        let vp = view_proj.to_cols_array();
        if bufs.last_view_proj != Some(vp) {
            self.queue
                .write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&vp));
            bufs.last_view_proj = Some(vp);
        }
        let vertex_buffer = SelectionDynamicBuffers::upload(
            &mut bufs.world_vertices,
            &self.device,
            &self.queue,
            wgpu::BufferUsages::VERTEX,
            "selection_world_vertices",
            vertex_bytes,
        );
        let index_buffer = SelectionDynamicBuffers::upload(
            &mut bufs.world_indices,
            &self.device,
            &self.queue,
            wgpu::BufferUsages::INDEX,
            "selection_world_indices",
            index_bytes,
        );

        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        render_pass.set_vertex_buffer(0, vertex_buffer.slice(0..vertex_bytes.len() as u64));
        render_pass.set_index_buffer(
            index_buffer.slice(0..index_bytes.len() as u64),
            wgpu::IndexFormat::Uint32,
        );
        render_pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
    }

    // -----------------------------------------------------------------------
    // Screen-space drag rectangle
    // -----------------------------------------------------------------------

    fn draw_screen_overlay_vertices(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        vertices: &[f32],
        label: &'static str,
    ) {
        if vertices.is_empty() {
            return;
        }

        let bytes: &[u8] = bytemuck::cast_slice(vertices);
        let required = (bytes.len() as u64).max(4);
        let mut bufs = self.buffers.lock();
        let needs_alloc = bufs
            .overlays
            .get(label)
            .is_none_or(|(_, cap)| *cap < required);
        if needs_alloc {
            let cap = required.next_power_of_two().max(256);
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            bufs.overlays.insert(label, (buffer, cap));
        }
        let (vertex_buffer, _) = bufs.overlays.get(label).expect("overlay buffer allocated");
        self.queue.write_buffer(vertex_buffer, 0, bytes);

        render_pass.set_pipeline(&self.drag_rect_pipeline);
        render_pass.set_vertex_buffer(0, vertex_buffer.slice(0..bytes.len() as u64));
        debug_assert_eq!(vertices.len() % 8, 0);
        render_pass.draw(0..6, 0..(vertices.len() / 8) as u32);
    }

    fn draw_drag_rect(&self, render_pass: &mut wgpu::RenderPass<'_>, rect: &DragSelectRect) {
        let vertices = drag_rect_screen_vertices(rect);
        self.draw_screen_overlay_vertices(render_pass, &vertices, "selection_drag_rect_verts");
    }

    fn draw_rmb_scroll_anchor(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        anchor: &RmbScrollAnchorOverlay,
    ) {
        let vertices = rmb_scroll_anchor_screen_vertices(anchor);
        self.draw_screen_overlay_vertices(render_pass, &vertices, "rmb_scroll_anchor_verts");
    }

    // -----------------------------------------------------------------------
    // Filled ground effects
    // -----------------------------------------------------------------------

    fn append_ground_circle(vertices: &mut Vec<f32>, indices: &mut Vec<u32>, circle: &GroundCircle) {
        let radius = circle.radius.max(1.0);
        let center = circle.position;
        let [r, g, b, a] = circle.color;
        let y = center.y + TERRAIN_Y_OFFSET;
        let base = (vertices.len() / GROUND_FLOATS) as u32;
        let (along, across, shift, mode) = match circle.effect {
            GroundEffect::Cast {
                along,
                across,
                shift,
            } => (along, across, shift, -1.),
            GroundEffect::Shadow => (Vec2::X * radius, Vec2::Y * radius, Vec2::ZERO, 0.),
            GroundEffect::Radius => (Vec2::X * radius, Vec2::Y * radius, Vec2::ZERO, 1.),
        };
        for (u, v) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let offset = shift + along * u + across * v;
            vertices.extend_from_slice(&[
                center.x + offset.x,
                y,
                center.z + offset.y,
                r,
                g,
                b,
                a,
                u,
                v,
                mode,
            ]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Thin ground-plane quads for move/attack order line.
    fn append_order_line_segments(vertices: &mut Vec<f32>, indices: &mut Vec<u32>, packed: &[f32]) {
        const FPV: usize = 7; // x y z r g b a
        let half_width = 0.55f32 * 2.0; // include the antialiasing margin
        let y_lift = TERRAIN_Y_OFFSET + 0.2;
        let segments = packed.len() / (FPV * 2);
        for s in 0..segments {
            let base = s * FPV * 2;
            let ax = packed[base];
            let az = packed[base + 2];
            let ar = packed[base + 3];
            let ag = packed[base + 4];
            let ab = packed[base + 5];
            let aa = packed[base + 6];
            let bx = packed[base + FPV];
            let bz = packed[base + FPV + 2];
            let br = packed[base + FPV + 3];
            let bg = packed[base + FPV + 4];
            let bb = packed[base + FPV + 5];
            let ba = packed[base + FPV + 6];
            let dx = bx - ax;
            let dz = bz - az;
            let len = (dx * dx + dz * dz).sqrt();
            if len < 0.05 {
                continue;
            }
            let px = -dz / len * half_width;
            let pz = dx / len * half_width;
            let i0 = (vertices.len() / GROUND_FLOATS) as u32;
            for (x, y, z, r, g, b, a, side) in [
                (ax + px, packed[base + 1], az + pz, ar, ag, ab, aa, 1.0),
                (ax - px, packed[base + 1], az - pz, ar, ag, ab, aa, -1.0),
                (bx - px, packed[base + FPV + 1], bz - pz, br, bg, bb, ba, -1.0),
                (bx + px, packed[base + FPV + 1], bz + pz, br, bg, bb, ba, 1.0),
            ] {
                vertices.extend_from_slice(&[x, y + y_lift, z, r, g, b, a, 0.0, side, LINE_EFFECT]);
            }
            indices.extend_from_slice(&[i0, i0 + 1, i0 + 2, i0, i0 + 2, i0 + 3]);
        }
    }
}

// ---------------------------------------------------------------------------
// Public integration helpers
// ---------------------------------------------------------------------------

// Last resort for objects without an installed mesh decal or a volume.
fn cast_footprint(heading: f32, radius: f32, height: f32, lift: f32, slope: Vec2) -> GroundEffect {
    let (sin, cos) = heading.sin_cos();
    let forward = Vec2::new(cos, -sin);
    let half_cast = slope * (0.5 * height.max(0.));
    let blur = (lift * 0.035).min(radius * 0.4);
    // Project the two horizontal extents onto the dominant axis. This also
    // keeps a caster under a vertical sun aligned with its heading.
    let axis = if half_cast.length_squared() > radius * radius {
        half_cast.normalize()
    } else {
        forward
    };
    let side = axis.perp();
    GroundEffect::Cast {
        along: axis * (radius + blur + half_cast.dot(axis).abs()),
        across: side * (radius * 0.64 + blur + half_cast.dot(side).abs()),
        shift: half_cast + slope * lift,
    }
}

/// C++ `W3DVolumetricShadowManager::addShadow` (`W3DVolumetricShadow.cpp:3868`):
/// `ShadowSizeX` on a `SHADOW_VOLUME` object is the minimum sun elevation angle
/// in degrees (`m_shadowLengthScale = tan(deg * PI / 180)`).
pub(crate) fn shadow_length_scale_for_degrees(degrees: f32) -> f32 {
    if degrees.is_finite() && degrees > 0.0 && degrees < 89.9 {
        degrees.to_radians().tan()
    } else if degrees.is_finite() && degrees >= 89.9 {
        89.9_f32.to_radians().tan()
    } else {
        0.0
    }
}

/// Objects whose meshes cast stencil shadow volumes this frame (live,
/// shadows enabled, not fogged or shrouded, template `SHADOW_VOLUME`),
/// mapped to their C++ `m_shadowLengthScale` (`tan(ShadowSizeX_deg)`).
pub(crate) fn volume_shadow_caster_ids(
    inputs: &[crate::presentation_frame::UnitRenderInput],
) -> std::collections::HashMap<crate::game_logic::ObjectId, f32> {
    inputs
        .iter()
        .filter(|u| matches!(u.shadow.source, ShadowSource::Volume))
        .map(|u| (u.id, shadow_length_scale_for_degrees(u.shadow_size_x)))
        .collect()
}

/// Collect blob discs from a `PresentationFrame` snapshot.
///
/// Identity fields come only from the immutable snapshot — not a live re-read
/// of `GameLogic` objects. Projected shadows drape frozen terrain height for
/// visible Drawables with an authored non-volume shadow type.
pub fn collect_blob_shadows_from_presentation(
    frame: &crate::presentation_frame::PresentationFrame,
) -> Vec<GroundCircle> {
    if !game_engine::common::game_lod::use_shadow_decals() {
        return Vec::new();
    }
    collect_remaining_blob_shadows(frame, false, &|_, p| p)
}

fn collect_remaining_blob_shadows(
    frame: &crate::presentation_frame::PresentationFrame,
    native_shadows: bool,
    interp: &super::order_lines::InterpPoint<'_>,
) -> Vec<GroundCircle> {
    #[cfg(not(feature = "game_client"))]
    let slope = Vec2::ZERO;
    #[cfg(feature = "game_client")]
    let slope = frame.world_env.terrain_global_lights[0]
        .map(|light| Vec3::from_array(light.render_light_pos()))
        .map(|sun| game_client::terrain::terrain_visual::shadow_slope(sun))
        .unwrap_or_default();
    frame
        .unit_render_inputs_shared()
        .iter()
        .filter(|u| match u.shadow.source {
            ShadowSource::Footprint => true,
            ShadowSource::Decal(_) | ShadowSource::TerrainTree => !native_shadows && !u.shadow.contact_only,
            ShadowSource::Hidden | ShadowSource::Volume => false,
        })
        .map(|u| {
            // The temporary projected shadow approximation uses authored decal
            // size or a bounding extent. Volume casters use the stencil pass.
            let (sx, sy) = crate::game_logic::host_battlemaster::template_blob_shadow_size(
                &u.template_name,
            );
            let (ox, oy) = crate::game_logic::host_battlemaster::template_shadow_offset(
                &u.template_name,
                0.0,
                0.0,
            );
            let radius = sx.max(sy) * 0.5;
            // `-interpolate`: the disc anchor rides the blended root pose.
            let anchor = interp(u.id, u.position);
            let ground = if u.shadow_ground_y.is_finite() {
                u.shadow_ground_y
            } else {
                crate::presentation_frame::PRESENTATION_DEFAULT_GROUND_HEIGHT
            };
            let lift = (anchor.y - ground).max(0.);
            let (effect, opacity) = if u.enhanced_models {
                (
                    cast_footprint(
                        u.orientation,
                        radius.max(1.),
                        u.max_height_above_position,
                        lift,
                        slope,
                    ),
                    0.4 / (1. + 0.025 * lift),
                )
            } else {
                (GroundEffect::Shadow, 0.4)
            };
            GroundCircle {
                effect,
                // C++ ShadowOffsetX/Y are world X/Y; live Y is height so offset Y maps to Z.
                // Disc Y is frozen terrain height, never unit altitude (jets/Comanches).
                position: glam::Vec3::new(
                    anchor.x + ox,
                    ground,
                    anchor.z + oy,
                ),
                radius,
                color: [0.0, 0.0, 0.0, opacity * u.presentation_opacity],
            }
        })
        .collect()
}

/// ControlBar renders the rally flag as a separate mesh.
fn pack_rally_point_lines(_frame: &crate::presentation_frame::PresentationFrame) -> Vec<f32> {
    Vec::new()
}

/// C++ `Drawable::drawIconUI` health bar (`Drawable.cpp:2738-2754` via
/// `computeHealthRegion` `:2661-2704` + `drawHealthBar` `:3825-3937`): a
/// screen-space bar above each selected or moused-over drawable. The frozen
/// presentation carries Object::getHealthBoxPosition's height and
/// getHealthBoxDimensions's width; the driving camera supplies C++ getZoom.
/// Width scales by 1 / zoom, height remains 3 pixels, and the anchor must be
/// inside the tactical frustum (View::worldToScreen).
// ---------------------------------------------------------------------------
// ShowObjectHealth gate (C++ Drawable.cpp:3834)
// ---------------------------------------------------------------------------

/// `TheGlobalData->m_showObjectHealth` decision.
///
/// The parsed INI value leads (`Drawable.cpp:3834`; C++ constructor default
/// FALSE, `GlobalData.cpp:795`). When this install never parsed a GameData
/// block at all, `show_object_health` sits at the Rust constructor default
/// (`ini_game_data.rs:862` `false`) — not an authored value — so the live
/// default follows retail, which ships `ShowObjectHealth = Yes`
/// (`GameData.ini:25`, INIZH `Data/INI/GameData.ini:31835`). A present
/// GameData source is trusted as parsed: an authored `No` stays closed.
fn resolve_show_object_health(parsed: Option<bool>, retail_game_data_source_present: bool) -> bool {
    match parsed {
        Some(true) => true,
        Some(false) => !retail_game_data_source_present,
        None => true,
    }
}

/// Cached probe: 0 unresolved, 1 a GameData INI source resolves on this
/// install, 2 none resolves.

/// Whether any boot GameData INI source (`Data/INI/GameData.ini` or
/// `Data/INI/Default/GameData.ini`, the `bootstrap_global_data_from_ini`
/// pair) resolves from this install's extracted disk roots.
fn retail_game_data_source_present() -> bool {
    match crate::main_services::main_services().retail_game_data_probe.load(Ordering::Relaxed) {
        1 => true,
        2 => false,
        _ => {
            let present = ["Data/INI/GameData.ini", "Data/INI/Default/GameData.ini"]
                .iter()
                .any(|path| {
                    crate::cnc_game_engine::CnCGameEngine::read_startup_ini_from_disk(path)
                        .is_some()
                });
            crate::main_services::main_services().retail_game_data_probe.store(if present { 1 } else { 2 }, Ordering::Relaxed);
            present
        }
    }
}

/// Test-only override of the retail GameData probe cache (1 present,
/// 2 absent, 0 re-probe on next use).
#[cfg(test)]
fn force_retail_game_data_probe_for_tests(state: u8) {
    crate::main_services::main_services().retail_game_data_probe.store(state, Ordering::Relaxed);
}

/// Log the active ShowObjectHealth value once at InGame entry (first
/// health-bar pack of the session).
fn log_show_object_health_gate_once(open: bool) {
    let services = crate::main_services::main_services();
    if !services
        .show_object_health_gate_logged
        .swap(true, Ordering::Relaxed)
    {
        if open {
            log::info!("ShowObjectHealth gate open at InGame entry: health bars visible");
        } else {
            log::info!("ShowObjectHealth gate closed at InGame entry: GameData block sets No");
        }
    }
}

fn pack_health_bar_quads(
    frame: &crate::presentation_frame::PresentationFrame,
    view_matrix: &Mat4,
    projection_matrix: &Mat4,
    tactical_viewport: (f32, f32, f32, f32),
    display_size: (f32, f32),
    camera_zoom: f32,
    hovered_id: Option<u32>,
    interp: &super::order_lines::InterpPoint<'_>,
) -> (Vec<f32>, usize) {
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_DAMAGED, MC_BIT_REALLYDAMAGED, host_model_condition_has,
    };

    // C++ gate: TheGlobalData->m_showObjectHealth (`Drawable.cpp:3834`).
    // The parsed INI value leads; when this install never parsed a GameData
    // block the retail default (`ShowObjectHealth = Yes`, GameData.ini:25 /
    // INIZH GameData.ini:31835) applies.
    let parsed_show_object_health =
        game_engine::common::ini::get_global_data().map(|data| data.read().show_object_health);
    let show_object_health =
        resolve_show_object_health(parsed_show_object_health, retail_game_data_source_present());
    log_show_object_health_gate_once(show_object_health);
    if !show_object_health
        || display_size.0 <= 0.0
        || display_size.1 <= 0.0
        || !camera_zoom.is_finite()
        || camera_zoom <= 0.0
    {
        return (Vec::new(), 0);
    }

    let viewport = Vec2::new(display_size.0.max(1.0), display_size.1.max(1.0));
    let view_proj = *projection_matrix * *view_matrix;
    let (vp_x, vp_y, vp_w, vp_h) = tactical_viewport;
    let mut vertices = Vec::new();
    let mut selected_bars = 0;

    // C++ gate (`Drawable.cpp:3834-3835`): selected OR moused-over
    // drawables. The host feeds the mouseover id at the HintSpy boundary
    // (camera.rs `sync_ingame_mouseover_hint` → `create_mouseover_hint`,
    // C++ InGameUI.cpp:2254-2284 / impl_input.rs moused_over_drawable_id),
    // and the id shares the presentation ObjectId u32 space.

    for object in frame
        .drawable_objects()
        .filter(|o| {
            use crate::presentation_frame::HealthBars;
            // A cursor hint can survive a camera jump or loss of vision by
            // one frame. Never draw a floating bar for a hidden object.
            if o.destroyed || o.sold || o.masked || o.contained_by.is_some()
                || o.fow_visibility.fully_obscures_drawable()
                || frame.local_viewer_hides_stealthed(o)
            {
                return false;
            }
            if hovered_id == Some(o.id.0) {
                return true;
            }
            match frame.health_bars {
                HealthBars::Selected => o.selected,
                HealthBars::Hover => false,
                _ if o.selected => true,
                _ => (o.is_unit || o.is_structure)
                    && !o.disguised
                    && (frame.health_bars == HealthBars::Always || o.health_current < o.health_max),
            }
        })
    {
        // C++ bails when maxHealth == 0 or health == 0 (`Drawable.cpp:3860`).
        if object.health_max <= 0.0
            || object.health_current <= 0.0
            || object.health_box_width <= 0.0
        {
            continue;
        }
        // C++ skips force-attackable props that would otherwise flash a bar
        // on force-attack (`Drawable.cpp:3846-3849`).
        if object
            .kind_of
            .iter()
            .any(|k| matches!(k, crate::game_logic::KindOf::ForceAttackable))
        {
            continue;
        }
        let ratio = (object.health_current / object.health_max).clamp(0.0, 1.0);
        let really_damaged =
            host_model_condition_has(object.model_condition_bits, MC_BIT_REALLYDAMAGED);
        let damaged = host_model_condition_has(object.model_condition_bits, MC_BIT_DAMAGED);
        // C++ `isDisabled() && !isDisabledByType(DISABLED_HELD)` (`:3872`);
        let disabled_not_held = object.disabled && !object.disabled_held;
        let (fill, outline) = generals_presentation::hud::health_bar_colors(
            ratio,
            object.under_construction || disabled_not_held,
            really_damaged,
            damaged,
        );

        let (fill, outline) = if frame.high_contrast && !object.under_construction && !disabled_not_held {
            let fill = if ratio > 0.5 { [0.2, 0.76, 1., 1.] } else { [1., 0.57, 0.05, 1.] };
            (fill, [0.025, 0.05, 0.1, 1.])
        } else {
            (fill, outline)
        };

        // The full-window overlay shares the tactical viewport’s origin only
        // with a bottom or right HUD. Translate projected anchors once here.
        // `-interpolate`: the anchor rides the blended root pose.
        let object_position = interp(object.id, object.position);
        let anchor = Vec3::new(
            object_position.x,
            object_position.y + object.health_box_z_offset,
            object_position.z,
        );
        let clip = view_proj * anchor.extend(1.0);
        if clip.w <= 0.0 {
            continue;
        }
        let ndc = clip.truncate() / clip.w;
        // C++ computeHealthRegion returns false when worldToScreen does not
        // return WTS_INSIDE_FRUSTUM, including points beyond the clip planes.
        if !ndc.is_finite()
            || ndc.x.abs() > 1.0
            || ndc.y.abs() > 1.0
            || !(0.0..=1.0).contains(&ndc.z)
        {
            continue;
        }
        let cx = vp_x + (ndc.x * 0.5 + 0.5) * vp_w;
        let cy = vp_y + (1.0 - (ndc.y * 0.5 + 0.5)) * vp_h;
        if !cx.is_finite() || !cy.is_finite() {
            continue;
        }

        // getHealthBoxDimensions #else branch: width = MAX(20, MIN(150,
        // major+minor) * 2) frozen into `health_box_width`; height 3 px.
        let bar_w = object.health_box_width / camera_zoom;
        let bar_h = 3.0;
        // computeHealthRegion: lo = center − (width*0.45, height*0.5).
        let bar_x = cx - bar_w * 0.45;
        let bar_y = cy - bar_h * 0.5;
        let fill_color = [fill[0], fill[1], fill[2], fill[3]];
        let outline_color = [outline[0], outline[1], outline[2], outline[3]];
        // drawOpenRect outline (1 px) as four thin quads …
        push_open_rect(
            &mut vertices,
            Vec2::new(bar_x, bar_y),
            Vec2::new(bar_w, bar_h),
            1.0,
            viewport,
            outline_color,
        );
        // … then the drawFillRect inset fill, width × healthRatio.
        append_screen_fill_rect_vertices(
            &mut vertices,
            Vec2::new(bar_x + 1.0, bar_y + 1.0),
            Vec2::new(((bar_w - 2.0) * ratio).max(0.0), bar_h - 2.0),
            viewport,
            fill_color,
        );
        selected_bars += usize::from(object.selected);
    }
    (vertices, selected_bars)
}

/// Four thin quads forming a C++ `drawOpenRect` 1-px outline.
fn push_open_rect(
    vertices: &mut Vec<f32>,
    origin: Vec2,
    size: Vec2,
    thickness: f32,
    viewport: Vec2,
    color: [f32; 4],
) {
    let (x, y) = (origin.x, origin.y);
    let (w, h) = (size.x, size.y);
    let t = thickness.max(1.0);
    append_screen_fill_rect_vertices(vertices, Vec2::new(x, y), Vec2::new(w, t), viewport, color);
    append_screen_fill_rect_vertices(
        vertices,
        Vec2::new(x, y + h - t),
        Vec2::new(w, t),
        viewport,
        color,
    );
    append_screen_fill_rect_vertices(
        vertices,
        Vec2::new(x, y + t),
        Vec2::new(t, (h - 2.0 * t).max(0.0)),
        viewport,
        color,
    );
    append_screen_fill_rect_vertices(
        vertices,
        Vec2::new(x + w - t, y + t),
        Vec2::new(t, (h - 2.0 * t).max(0.0)),
        viewport,
        color,
    );
}

pub fn enqueue_selection_render(
    pipeline: &mut crate::graphics::render_pipeline::RenderPipeline,
    view_matrix: &Mat4,
    projection_matrix: &Mat4,
    drag_rect: Option<DragSelectRect>,
    rmb_scroll_anchor: Option<RmbScrollAnchorOverlay>,
    presentation: Option<&crate::presentation_frame::PresentationFrame>,
    native_shadows: bool,
    use_shadow_decals: bool,
    // Placement ghost / special-power radius / guard area residual circles.
    ground_markers: Vec<GroundCircle>,
    show_move_lines: bool,
    show_attack_lines: bool,
    // Full window pixel size, for screen-space health-bar clip conversion.
    display_size: (f32, f32),
    camera_zoom: f32,
    hovered_drawable: Option<u32>,
) {
    let view_proj = *projection_matrix * *view_matrix;

    // `-interpolate`: overlay anchors ride the same blended pose as the
    // corrected meshes; an absent flag leaves every point unchanged.
    let interp = |id: crate::game_logic::ObjectId, p: glam::Vec3| -> glam::Vec3 {
        pipeline.interpolate_object_point(id, p)
    };

    let mut ground_circles = presentation
        .filter(|_| use_shadow_decals)
        .map(|frame| collect_remaining_blob_shadows(frame, native_shadows, &interp))
        .unwrap_or_default();
    ground_circles.extend(ground_markers.into_iter().map(|mut marker| {
        let p = &mut marker.position;
        if let Some(y) = presentation.and_then(|frame| frame.world_env.sample_height(p.x, p.z)) {
            p.y = y;
        }
        marker
    }));

    // C++ Drawable::drawIconUI health bars for the selected set (Drawable.cpp
    // 2738-2754 / 3825-3937), packed for the 2D overlay pass.
    let (health_bar_vertices, selected_bars) = presentation
        .map(|frame| {
            pack_health_bar_quads(
                frame,
                view_matrix,
                projection_matrix,
                pipeline.tactical_viewport_pixel_rect(),
                display_size,
                camera_zoom,
                hovered_drawable,
                &interp,
            )
        })
        .unwrap_or_default();

    let mut order_line_vertices = Vec::new();
    if let Some(frame) = presentation {
        order_line_vertices = super::order_lines::pack_order_lines(
            &frame.objects,
            show_move_lines,
            show_attack_lines,
            &interp,
        );
        order_line_vertices.extend(pack_rally_point_lines(frame));
        // Ground overlays used to sit at sea level even on raised terrain.
        for vertex in order_line_vertices.chunks_exact_mut(7) {
            vertex[1] = frame.world_env.sample_height(vertex[0], vertex[2]).unwrap_or(0.0);
        }
    }
    pipeline.debug_last_selection_indicators = selected_bars;

    let drag_rect = drag_rect.filter(|rect| rect.is_valid());
    let rmb_scroll_anchor = rmb_scroll_anchor.filter(|anchor| {
        anchor.position.is_finite()
            && anchor.window_size.is_finite()
            && anchor.window_size.x > 0.0
            && anchor.window_size.y > 0.0
    });
    if drag_rect.is_none()
        && rmb_scroll_anchor.is_none()
        && ground_circles.is_empty()
        && order_line_vertices.is_empty()
        && health_bar_vertices.is_empty()
    {
        return;
    }

    let renderer = pipeline.selection_renderer();

    if !ground_circles.is_empty() || !order_line_vertices.is_empty() {
        let world_renderer = Arc::clone(&renderer);
        // C++ dx8wrapper Set_Viewport parity: this world-space overlay renders
        // through the SAME tactical viewport as the terrain and mesh lanes, so
        // its depth reads line up row-for-row with theirs.
        let viewport = pipeline.tactical_viewport();
        pipeline.enqueue_frame_work(ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase::DecalShadows, move |frame| {
            // Ground decals share the frame's scene pass (plan R12).
            let (x, y, width, height) = viewport.attachment_rect(frame.size());
            let render_pass = frame.scene_pass();
            render_pass.set_viewport(x, y, width, height, 0.0, 1.0);
            render_pass.set_scissor_rect(x as u32, y as u32, width as u32, height as u32);

            world_renderer.draw(
                render_pass,
                &view_proj,
                &ground_circles,
                &order_line_vertices,
            );
            Ok(())
        });
    }

    if drag_rect.is_some() || rmb_scroll_anchor.is_some() || !health_bar_vertices.is_empty() {
        // C++ draws this in W3DInGameUI's 2D pass, after the scene and before
        // window repaint. Queue it before Main queues its UI flush, so HUD
        // widgets still render over both the marquee and RMB anchor exactly as
        // in the original.
        let drag_renderer = Arc::clone(&renderer);
        pipeline.enqueue_frame_work(ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase::Overlay2D, move |frame| {
            let color_view = frame.color_view_arc();
            frame.note_render_pass();
            let encoder = frame.encoder();
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("selection drag rectangle pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view.as_ref(),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let Some(drag_rect) = drag_rect.as_ref() {
                drag_renderer.draw_drag_rect(&mut render_pass, drag_rect);
            }
            if let Some(rmb_scroll_anchor) = rmb_scroll_anchor.as_ref() {
                drag_renderer.draw_rmb_scroll_anchor(&mut render_pass, rmb_scroll_anchor);
            }
            if !health_bar_vertices.is_empty() {
                drag_renderer.draw_screen_overlay_vertices(
                    &mut render_pass,
                    &health_bar_vertices,
                    "selection_health_bar_verts",
                );
            }
            drop(render_pass);
            Ok(())
        });
    }
}

#[cfg(test)]
mod selection_renderer_cache_tests {
    use super::*;

    #[test]
    fn fallback_shadow_rotates_with_actor_and_tracks_altitude() {
        let slope = Vec2::new(0.5, 0.);
        let GroundEffect::Cast {
            along,
            across,
            shift,
        } = cast_footprint(std::f32::consts::FRAC_PI_2, 8., 4., 10., slope)
        else {
            panic!("expected projected fallback")
        };
        assert!(along.x.abs() < 0.001);
        assert!(along.dot(across).abs() < 0.001);
        assert_eq!(shift, Vec2::new(6., 0.));
    }

    #[test]
    fn ground_effects_share_one_indexed_quad_layout() {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for effect in [GroundEffect::Shadow, GroundEffect::Radius] {
            SelectionRenderer::append_ground_circle(&mut vertices, &mut indices, &GroundCircle {
                effect,
                position: Vec3::new(10.0, 8.0, 14.0),
                radius: 5.0,
                color: [0.0, 0.0, 0.0, 0.4],
            });
        }
        let line = [
            1., 2., 3., 1., 1., 1., 1.,
            9., 4., 3., 1., 1., 1., 1.,
        ];
        SelectionRenderer::append_order_line_segments(&mut vertices, &mut indices, &line);
        assert_eq!(vertices.len(), 12 * GROUND_FLOATS);
        assert_eq!(indices.len(), 18);
        for (i, vertex) in vertices.chunks_exact(GROUND_FLOATS).enumerate() {
            assert_eq!(vertex[9], (i / 4) as f32);
            assert_eq!(vertex[8].abs(), 1.0);
            if i < 8 {
                assert_eq!(vertex[0], 10.0 + 5.0 * vertex[7]);
                assert_eq!(vertex[2], 14.0 + 5.0 * vertex[8]);
            } else {
                assert_eq!(vertex[1], if i < 10 { 2.7 } else { 4.7 });
            }
        }
        for (i, quad) in indices.chunks_exact(6).enumerate() {
            assert!(quad.iter().all(|&index| index as usize / 4 == i));
        }
    }

    #[test]
    fn gpu_resources_reuse_one_device_and_rebuild_for_another() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
                .expect("headless GPU adapter");
        let make_device = || {
            let (device, queue) =
                pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                    .expect("headless GPU device");
            (Arc::new(device), Arc::new(queue))
        };

        let (device_a, queue_a) = make_device();
        let mut cache = SelectionRendererCache::default();
        assert_eq!(cache.creation_count(), 0);
        let first = cache.get_or_create(Arc::clone(&device_a), Arc::clone(&queue_a));
        for _ in 0..100 {
            let reused = cache.get_or_create(Arc::clone(&device_a), Arc::clone(&queue_a));
            assert!(Arc::ptr_eq(&first, &reused));
        }
        assert_eq!(cache.creation_count(), 1);
        assert!(cache.build_time() > Duration::ZERO);

        let (device_b, queue_b) = make_device();
        let second = cache.get_or_create(Arc::clone(&device_b), Arc::clone(&queue_b));
        assert!(!Arc::ptr_eq(&first, &second));
        assert!(Arc::ptr_eq(&second.device, &device_b));
        assert_eq!(cache.creation_count(), 2);
        // The queued callback's old Arc still retains its original resources.
        assert!(Arc::ptr_eq(&first.device, &device_a));
        eprintln!(
            "selection renderer: 2 GPU resource builds in {:?}",
            cache.build_time()
        );
    }
}

#[cfg(test)]
mod presentation_selection_tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    use crate::skirmish_config::golden_skirmish_config;
    use glam::Vec3;

    #[test]
    fn shipped_blob_shadows_use_the_frozen_presentation_pose() {
        // Criterion 2: production consumer identity from PresentationFrame.
        let mut logic = GameLogic::new();
        let cfg = golden_skirmish_config("SelPresMap");
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("SelUnit").field("Shadow = SHADOW_DECAL").kind_of("INFANTRY SELECTABLE").health(100.0).walker(),
            ],
        );
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");

        let id = logic
            .create_object("SelUnit", Team::USA, Vec3::new(12.0, 0.0, -7.0))
            .expect("unit");
        if let Some(o) = logic./* Wave 950 */ host_object_mut(id) {
            o.status.selected = true;
            o.selection_radius = 9.0;
        }
        if let Some(p) = logic.get_player_mut(0) {
            p.selected_objects = vec![id];
        }

        let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        // Flight must keep the same caster and receiver as the grounded pose.
        logic.set_fixture_object_position(id, Vec3::new(12.0, 4.0, -7.0));
        let airborne = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(!volume_shadow_caster_ids(&airborne.unit_render_inputs()).contains_key(&id));
        let flying = collect_blob_shadows_from_presentation(&airborne);
        assert_eq!(flying.len(), 1);
        assert!(matches!(flying[0].effect, GroundEffect::Cast { .. }));
        assert_eq!(
            flying[0].position.y,
            collect_blob_shadows_from_presentation(&snap)[0].position.y
        );
        // Mutate live world after snapshot — consumer must keep snapshot identity.
        logic.set_fixture_object_position(id, Vec3::new(999.0, 0.0, 999.0));
        if let Some(o) = logic.host_object_mut(id) {
            o.status.selected = false;
            o.health.current = 1.0;
        }

        let blobs = collect_blob_shadows_from_presentation(&snap);
        let inputs = snap.unit_render_inputs();
        let visible_inputs: Vec<_> = inputs
            .iter()
            .filter(|u| matches!(u.shadow.source, ShadowSource::Decal(_) | ShadowSource::Footprint))
            .collect();
        assert!(
            !blobs.is_empty(),
            "blob shadows must be drawn under unit_render_inputs poses"
        );
        assert_eq!(blobs.len(), visible_inputs.len());
        assert!(
            blobs
                .iter()
                .any(|b| (b.position.x - 12.0).abs() < 0.01 && (b.position.z + 7.0).abs() < 0.01),
            "created unit still casts a blob at snapshot XY"
        );
        assert!(
            blobs
                .iter()
                .all(|b| b.color[0] == 0.0 && b.color[3] > 0.0),
            "blob shadows are dark discs"
        );
        for (blob, unit) in blobs.iter().zip(visible_inputs.iter()) {
            let ground = snap.objects.iter().find(|o| o.id == unit.id).unwrap().ground_height;
            assert!(
                (blob.position.y - ground).abs() < 0.01,
                "blob Y must drape frozen ground_height, not unit altitude: blob={} ground={} unit={}",
                blob.position.y,
                ground,
                unit.position.y
            );
        }
        // W3D mesh lighting has no shadow term; C++ shadows are stencil
        // volumes and projected decals (W3DShadow.cpp), so the forward pass
        // samples no cascade map (asserted by the renderer crate's
        // live_cascade_shadow tests). The blob discs above are that decal pass.
    }

    #[test]
    fn blob_shadow_anchor_follows_interp_remap() {
        let mut logic = GameLogic::new();
        let cfg = golden_skirmish_config("SelInterpMap");
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("SelUnit").field("Shadow = SHADOW_DECAL").kind_of("INFANTRY SELECTABLE").health(100.0).walker(),
            ],
        );
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");
        let id = logic
            .create_object("SelUnit", Team::USA, Vec3::new(12.0, 0.0, -7.0))
            .expect("unit");
        if let Some(o) = logic.host_object_mut(id) {
            o.status.selected = true;
            o.selection_radius = 9.0;
        }
        let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let base = collect_blob_shadows_from_presentation(&snap);
        assert_eq!(base.len(), 1, "grounded infantry needs a contact shadow");
        let shift = Vec3::new(5.0, 0.0, 2.0);
        let blobs =
            collect_remaining_blob_shadows(&snap, false, &|_, p| {
                p + shift
            });
        assert_eq!(blobs.len(), base.len());
        for (blended, current) in blobs.iter().zip(base.iter()) {
            assert!((blended.position.x - (current.position.x + 5.0)).abs() < 0.01);
            assert!((blended.position.z - (current.position.z + 2.0)).abs() < 0.01);
            // Disc Y still drapes frozen terrain height, not the blended pose.
            assert!((blended.position.y - current.position.y).abs() < 0.01);
        }
    }

    #[test]
    fn airborne_blob_discs_project_to_terrain() {
        let mut logic = GameLogic::new();
        let cfg = golden_skirmish_config("AirBlobMap");
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("AirBlobJet").field("Shadow = SHADOW_DECAL").kind_of("AIRCRAFT").health(100.0),
            ],
        );
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");

        let id = logic
            .create_object("AirBlobJet", Team::USA, Vec3::new(20.0, 80.0, 15.0))
            .expect("jet");
        if let Some(o) = logic.host_object_mut(id) {
            o.status.airborne_target = true;
        }

        let mut snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        for o in &mut snap.objects {
            if o.id == id {
                o.position.y = 80.0;
                o.ground_height = 3.5;
                o.ground_height_from_terrain = true;
            }
        }
        let blobs = collect_blob_shadows_from_presentation(&snap);
        assert_eq!(blobs.len(), 1, "airborne unit still casts a ground disc");
        assert!(
            (blobs[0].position.y - 3.5).abs() < 0.01,
            "airborne blob must sit on terrain, not flight altitude: {:?}",
            blobs[0].position
        );
        assert!(
            (blobs[0].position.x - 20.0).abs() < 0.01 && (blobs[0].position.z - 15.0).abs() < 0.01,
            "blob XZ follows unit XY: {:?}",
            blobs[0].position
        );
    }

    #[test]
    fn blob_discs_hidden_under_fog_and_black_shroud() {
        use crate::fow_rendering::ObjectVisibility;
        use crate::presentation_frame::{
            PresentationDrawableShroudFacts, PresentationObjectShroudStatus,
        };

        let mut logic = GameLogic::new();
        let cfg = golden_skirmish_config("FogBlobMap");
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("FogBlobUnit").field("Shadow = SHADOW_DECAL").kind_of("INFANTRY").health(100.0).walker(),
            ],
        );
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");

        let _id = logic
            .create_object("FogBlobUnit", Team::USA, Vec3::new(8.0, 0.0, 8.0))
            .expect("unit");

        let mut snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert!(
            !collect_blob_shadows_from_presentation(&snap).is_empty(),
            "clear unit casts a blob"
        );

        for o in &mut snap.objects {
            o.fow_visibility = ObjectVisibility::VISIBLE;
            o.drawable_shroud = PresentationDrawableShroudFacts::direct_host_object(
                PresentationObjectShroudStatus::PartialClear,
                false,
            );
        }
        assert!(
            !collect_blob_shadows_from_presentation(&snap).is_empty(),
            "partial-clear still casts a blob"
        );

        for o in &mut snap.objects {
            o.fow_visibility = ObjectVisibility::FOGGED;
            o.drawable_shroud = PresentationDrawableShroudFacts::direct_host_object(
                PresentationObjectShroudStatus::Fogged,
                false,
            );
        }
        assert!(
            collect_blob_shadows_from_presentation(&snap).is_empty(),
            "fogged units must not cast blob discs"
        );

        for o in &mut snap.objects {
            o.fow_visibility = ObjectVisibility::HIDDEN;
            o.drawable_shroud = PresentationDrawableShroudFacts::direct_host_object(
                PresentationObjectShroudStatus::Shrouded,
                false,
            );
        }
        assert!(
            collect_blob_shadows_from_presentation(&snap).is_empty(),
            "black-shrouded units must not cast blob discs"
        );

        for o in &mut snap.objects {
            o.fow_visibility = ObjectVisibility::FOGGED;
            o.drawable_shroud = PresentationDrawableShroudFacts::default();
        }
        assert!(
            collect_blob_shadows_from_presentation(&snap).is_empty(),
            "FOW-alpha fog without direct shroud facts must still hide the disc"
        );
    }

    #[test]
    fn tree_draw_with_shadows_disabled_emits_no_shadow_disc() {
        use crate::fixture_content::FixtureObject;

        fn decal_object(name: &str) -> FixtureObject {
            FixtureObject::new(name)
                .field("Shadow = SHADOW_DECAL")
                .health(100.0)
        }

        let mut logic = GameLogic::new();
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                decal_object("DefaultShadowlessTree")
                    .module("Draw = W3DTreeDraw Tree\n ModelName = TestTree\nEnd"),
                decal_object("EnabledShadowTree")
                    .module("Draw = W3DTreeDraw Tree\n ModelName = TestTree\n DoShadow = Yes\nEnd"),
                decal_object("ModelDecalTree").model("TestTree"),
            ],
        );
        let cfg = golden_skirmish_config("TreeShadowMap");
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
            .expect("config");

        let default = logic
            .create_object("DefaultShadowlessTree", Team::USA, Vec3::new(10.0, 0.0, 10.0))
            .expect("default shadowless tree");
        let enabled = logic
            .create_object("EnabledShadowTree", Team::USA, Vec3::new(30.0, 0.0, 10.0))
            .expect("enabled shadow tree");
        let model = logic
            .create_object("ModelDecalTree", Team::USA, Vec3::new(50.0, 0.0, 10.0))
            .expect("model draw");
        let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let inputs = frame.unit_render_inputs();
        for id in [default, enabled, model] {
            let input = inputs.iter().find(|input| input.id == id).expect("render input");
            assert!(input.shadows_enabled && !input.fow_visibility.fully_obscures_drawable());
            assert_eq!(
                input.shadow_type_bits,
                crate::game_logic::host_enum_table_residual::SHADOW_DECAL
            );
        }

        let circles = collect_blob_shadows_from_presentation(&frame);
        let disc_at = |x: f32| {
            circles
                .iter()
                .any(|disc| (disc.position.x - x).abs() < 0.01 && (disc.position.z - 10.0).abs() < 0.01)
        };
        assert!(!disc_at(10.0), "W3DTreeDraw defaults DoShadow to No");
        assert!(disc_at(30.0), "trees with DoShadow enabled still cast a shadow");
        assert!(disc_at(50.0), "W3DModelDraw has separate decal admission");
    }

    #[test]
    fn blob_discs_hidden_when_use_shadow_decals_off() {
        let mut logic = GameLogic::new();
        let cfg = golden_skirmish_config("DecalOffBlobMap");
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("DecalOffUnit").field("Shadow = SHADOW_DECAL").kind_of("INFANTRY").health(100.0).walker(),
            ],
        );
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");
        let _id = logic
            .create_object("DecalOffUnit", Team::USA, glam::Vec3::new(4.0, 0.0, 4.0))
            .expect("unit");
        let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

        let prev = game_engine::common::global_data::read_safe()
            .map(|g| g.writable.use_shadow_decals)
            .unwrap_or(true);
        let restore = || {
            if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
                runtime.writable.use_shadow_decals = prev;
            }
        };

        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = true;
        }
        assert!(
            !collect_blob_shadows_from_presentation(&snap).is_empty(),
            "2D Shadows on still casts a blob"
        );

        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = false;
        }
        assert!(
            collect_blob_shadows_from_presentation(&snap).is_empty(),
            "C++ addShadow/renderShadows skip unit blobs when !UseShadowDecals"
        );
        restore();
    }

    #[test]
    fn disabling_volume_shadows_does_not_replace_them_with_discs() {
        let mut logic = GameLogic::new();
        let cfg = golden_skirmish_config("VolBlobMap");
        crate::fixture_content::admit_fixture_objects(
            &mut logic,
            &[
                crate::fixture_content::FixtureObject::new("VolBlobTank")
                    .field("Shadow = SHADOW_VOLUME")
                    .kind_of("VEHICLE")
                    .health(100.0)
                    .walker(),
                crate::fixture_content::FixtureObject::new("DecalShadowInfantry")
                    .field("Shadow = SHADOW_DECAL")
                    .kind_of("INFANTRY")
                    .health(100.0),
                crate::fixture_content::FixtureObject::new("NoShadowInfantry")
                    .field("Shadow = NONE")
                    .kind_of("INFANTRY")
                    .health(100.0),
            ],
        );
        crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg)
            .expect("config");
        let tank = logic
            .create_object("VolBlobTank", Team::USA, Vec3::new(4.0, 0.0, 6.0))
            .unwrap();
        logic
            .create_object("DecalShadowInfantry", Team::USA, Vec3::new(14.0, 0.0, 16.0))
            .unwrap();
        let no_shadow = logic
            .create_object("NoShadowInfantry", Team::USA, Vec3::new(24.0, 0.0, 26.0))
            .unwrap();

        let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let none = snap
            .unit_render_inputs()
            .into_iter()
            .find(|unit| unit.id == no_shadow)
            .unwrap();
        assert_eq!(
            none.shadow_type_bits,
            crate::game_logic::host_enum_table_residual::SHADOW_NONE,
        );
        let set_volumes = |enabled| {
            let mut runtime = game_engine::common::global_data::write_safe().unwrap();
            runtime.writable.use_shadow_volumes = enabled;
        };
        let previous = game_engine::common::game_lod::use_shadow_volumes();
        set_volumes(true);
        let with_volumes = collect_blob_shadows_from_presentation(&snap);
        set_volumes(false);
        let without_volumes = collect_blob_shadows_from_presentation(&snap);
        set_volumes(previous);

        assert!(volume_shadow_caster_ids(&snap.unit_render_inputs()).contains_key(&tank));
        // SHADOW_DECAL still draws with either stencil setting.
        for decals in [with_volumes, without_volumes] {
            assert_eq!(decals.len(), 1);
            assert_eq!(decals[0].position.x, 14.0);
            assert_eq!(decals[0].position.z, 16.0);
        }
    }

    #[test]
    fn health_bar_disabled_colors_follow_cpp_held_mask() {
        // Drawable.cpp:3872 exempts DISABLED_HELD, not DISABLED_FREEFALL.
        use crate::game_logic::{KindOf, ThingTemplate};
        game_engine::common::ini::ini_game_data::init_global_data();
        super::force_retail_game_data_probe_for_tests(1);
        game_engine::common::ini::get_global_data()
            .expect("GameData")
            .write()
            .show_object_health = true;

        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("HeldHealthColorUnit");
        template.set_health(100.0);
        template.add_kind_of(KindOf::Infantry);
        template.add_kind_of(KindOf::Selectable);
        logic.templates.insert(template.name.clone(), template);
        let id = logic
            .create_object("HeldHealthColorUnit", Team::USA, Vec3::ZERO)
            .expect("unit");
        let view = Mat4::look_at_rh(Vec3::new(0.0, 30.0, 80.0), Vec3::ZERO, Vec3::Y);
        let proj = Mat4::perspective_rh(1.0, 640.0 / 384.0, 1.0, 800.0);

        for (held, freefall, emp, construction, expected) in [
            (true, false, false, false, [0.25, 1.0, 0.0]),
            (false, true, false, false, [0.0, 0.75, 1.0]),
            (true, true, false, false, [0.25, 1.0, 0.0]),
            (true, false, true, false, [0.25, 1.0, 0.0]),
            (false, false, true, false, [0.0, 0.75, 1.0]),
            (true, false, false, true, [0.0, 0.75, 1.0]),
        ] {
            let object = logic.host_object_mut(id).expect("unit");
            object.status.selected = true;
            object.health.current = 75.0;
            object.health.maximum = 100.0;
            object.status.disabled_held = held;
            object.status.disabled_freefall = freefall;
            object.status.disabled_emp = emp;
            object.status.under_construction = construction;
            let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
            assert_eq!(frame.objects[0].disabled_held, held);
            let mut encoded = serde_json::to_value(&frame.objects[0]).expect("encode frame object");
            let restored: crate::presentation_frame::RenderableObject =
                serde_json::from_value(encoded.clone()).expect("decode held fact");
            assert_eq!(restored.disabled_held, held);
            encoded.as_object_mut().unwrap().remove("disabled_held");
            let older: crate::presentation_frame::RenderableObject =
                serde_json::from_value(encoded).expect("older JSON frame object");
            assert!(!older.disabled_held, "missing held fact defaults inactive");
            let (packed, selected_bars) = pack_health_bar_quads(
                &frame,
                &view,
                &proj,
                (0.0, 0.0, 640.0, 384.0),
                (640.0, 480.0),
                1.0,
                None,
                &|_, p| p,
            );
            assert_eq!(selected_bars, 1);
            assert_eq!(packed.len(), 40, "one outlined health bar");
            let fill = &packed[packed.len() - 8..];
            for channel in 0..3 {
                assert!(
                    (fill[channel + 4] - expected[channel]).abs() < 0.01,
                    "held={held} freefall={freefall} emp={emp} construction={construction}: \
                     fill RGB {:?}, expected {expected:?}",
                    &fill[4..7]
                );
            }
        }
        super::force_retail_game_data_probe_for_tests(0);
    }

    #[test]
    fn health_bar_packs_cpp_quads_when_gate_open() {
        // C++ Drawable::drawHealthBar (`Drawable.cpp:3825-3937`): one open-rect
        // outline + inset fill per selected OR moused-over drawable
        // (`:3834-3835`), gated on TheGlobalData->m_showObjectHealth.
        use crate::game_logic::{KindOf, ThingTemplate};
        game_engine::common::ini::ini_game_data::init_global_data();
        let mut logic = GameLogic::new();
        let mut t = ThingTemplate::new("SelHpUnit");
        t.set_health(80.0);
        t.add_kind_of(KindOf::Infantry);
        t.add_kind_of(KindOf::Selectable);
        logic.templates.insert("SelHpUnit".into(), t);
        let mut other = ThingTemplate::new("HoverHpUnit");
        other.set_health(90.0);
        other.add_kind_of(KindOf::Infantry);
        other.add_kind_of(KindOf::Selectable);
        logic.templates.insert("HoverHpUnit".into(), other);
        let id = logic
            .create_object("SelHpUnit", Team::USA, Vec3::new(12.0, 4.0, -7.0))
            .expect("unit");
        let hover_id = logic
            .create_object("HoverHpUnit", Team::USA, Vec3::new(24.0, 4.0, -14.0))
            .expect("hover unit");
        if let Some(o) = logic.host_object_mut(id) {
            o.status.selected = true;
            o.selection_radius = 6.0;
            o.health.current = 60.0;
            o.health.maximum = 80.0;
        }
        if let Some(o) = logic.host_object_mut(hover_id) {
            o.health.current = 45.0;
            o.health.maximum = 90.0;
        }
        let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

        let view = Mat4::look_at_rh(
            Vec3::new(12.0, 30.0, 40.0),
            Vec3::new(12.0, 4.0, -7.0),
            Vec3::Y,
        );
        let proj = Mat4::perspective_rh(1.0, 640.0 / 384.0, 1.0, 800.0);
        let pack = |snap: &PresentationFrame, hover| {
            pack_health_bar_quads(
                snap,
                &view,
                &proj,
                (0.0, 0.0, 640.0, 384.0),
                (640.0, 480.0),
                1.0,
                hover,
                &|_, p| p,
            )
        };

        // Gate closed: authored No with a GameData source present (C++
        // GlobalData.cpp:795 default stays FALSE only when authored).
        super::force_retail_game_data_probe_for_tests(1);
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().show_object_health = false;
        }
        assert!(pack(&snap, None).0.is_empty());

        // Gate open: outline (4 quads) + fill (1 quad) = 5 instances
        // x 8 floats = 40 floats for the selected unit alone.
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().show_object_health = true;
        }
        let (verts, selected_bars) = pack(&snap, None);
        assert_eq!(selected_bars, 1);
        assert_eq!(
            verts.len(),
            40,
            "outline 4 + fill 1 quads, 8 floats each"
        );
        // Moving the same viewport to the right of a left-hand HUD must
        // translate every vertex once, preserving bar dimensions and color.
        let (shifted, _) = pack_health_bar_quads(
            &snap, &view, &proj, (128.0, 0.0, 640.0, 384.0), (768.0, 480.0),
            1.0, None, &|_, p| p,
        );
        assert_eq!(shifted.len(), verts.len());
        for (a, b) in verts.chunks_exact(8).zip(shifted.chunks_exact(8)) {
            let translated_x = (b[0] + 1.0) * 384.0 - (a[0] + 1.0) * 320.0;
            assert!((translated_x - 128.0).abs() < 0.001);
            assert_eq!(a[1], b[1]);
            assert!(((b[2] + 1.0) * 384.0 - (a[2] + 1.0) * 320.0 - 128.0).abs() < 0.001);
            assert_eq!(&a[3..], &b[3..]);
        }
        // C++ Object::getHealthBoxPosition uses authored height, never bar width.
        let object = snap.objects.iter().find(|object| object.id == id).unwrap();
        let anchor = object.position + Vec3::Y * object.health_box_z_offset;
        let clip = proj * view * anchor.extend(1.0);
        let expected_top = (1.0 - (clip.y / clip.w * 0.5 + 0.5)) * 384.0 - 1.5;
        let actual_top = (1.0 - verts[3]) * 0.5 * 480.0;
        assert!(
            (actual_top - expected_top).abs() < 0.01,
            "bar must use frozen health-box height: got {actual_top}, expected {expected_top}"
        );
        // ratio 0.75 → red = 1−((0.75−0.5)/0.5) = 0.5, green = 1; the
        // not-DAMAGED modulation (`Drawable.cpp:3908-3912`) halves red and
        // averages green → fill (0.25, 1.0, 0).
        let fill = &verts[verts.len() - 8..];
        assert!((fill[4] - 0.25).abs() < 0.01, "fill red {}", fill[4]);
        assert!((fill[5] - 1.0).abs() < 0.01, "fill green {}", fill[5]);
        assert!(fill[6].abs() < 0.01, "health bars carry no blue");

        // Width follows C++ 1/zoom without changing the authored height.
        for zoom in [0.5, 1.0, 1.3] {
            let (packed, selected_bars) = pack_health_bar_quads(
                &snap,
                &view,
                &proj,
                (0.0, 0.0, 640.0, 384.0),
                (640.0, 480.0),
                zoom,
                None,
                &|_, p| p,
            );
            assert_eq!(selected_bars, 1);
            let width = (packed[2] - packed[0]) * 0.5 * 640.0;
            assert!((width - object.health_box_width / zoom).abs() < 0.01);
            let top = (1.0 - packed[3]) * 0.5 * 480.0;
            assert!((top - expected_top).abs() < 0.01);
        }
        // C++ IGNORED_IN_GUI dimensions are zero, and offscreen anchors fail
        // computeHealthRegion rather than painting partial bars at the edge.
        let mut no_bar = snap.clone();
        no_bar
            .objects
            .iter_mut()
            .find(|o| o.id == id)
            .unwrap()
            .health_box_width = 0.0;
        assert!(pack(&no_bar, None).0.is_empty());
        let mut offscreen = snap.clone();
        offscreen
            .objects
            .iter_mut()
            .find(|o| o.id == id)
            .unwrap()
            .position
            .x += 10_000.0;
        assert!(pack(&offscreen, None).0.is_empty());
        // Contract (d): a hovered NON-selected unit gets its own bar quad set
        // (Drawable.cpp:3834-3835 moused-over branch).
        let (verts, selected_bars) = pack(&snap, Some(hover_id.0));
        assert_eq!(selected_bars, 1);
        assert_eq!(
            verts.len(),
            80,
            "selected + hovered units each pack 5 quads"
        );

        // Hover alone still shows one bar when nothing is selected.
        let mut hover_only = snap.clone();
        {
            let sel = hover_only
                .objects
                .iter_mut()
                .find(|o| o.id == id)
                .expect("selected row");
            sel.selected = false;
        }
        let (hover_vertices, selected_bars) = pack(&hover_only, Some(hover_id.0));
        assert_eq!(selected_bars, 0);
        assert_eq!(
            hover_vertices.len(),
            40,
            "hover-only unit keeps its bar"
        );

        // Clearing the mouseover (INVALID_DRAWABLE_ID) removes the hover bar.
        assert!(pack(&hover_only, None).0.is_empty());

        let mut modern = snap.clone();
        modern.apply_display_preferences(3, false, false);
        assert!(pack(&modern, None).0.is_empty());
        assert_eq!(pack(&modern, Some(hover_id.0)).0.len(), 40);
        modern.apply_display_preferences(1, true, false);
        assert_eq!(pack(&modern, None).0.len(), 80);
        let row = modern.objects.iter_mut().find(|o| o.id == hover_id).unwrap();
        row.health_current = row.health_max;
        assert_eq!(pack(&modern, None).0.len(), 40);
        modern.apply_display_preferences(2, true, false);
        assert_eq!(pack(&modern, None).0.len(), 80);
        modern.objects.iter_mut().find(|o| o.id == hover_id).unwrap().fow_visibility =
            crate::fow_rendering::ObjectVisibility::FOGGED;
        assert_eq!(pack(&modern, None).0.len(), 40);

        assert_eq!(pack(&modern, Some(hover_id.0)).0.len(), 40, "stale hover cannot reveal fogged objects");

        // Retail default: an install whose boot lacks the GameData block
        // falls open to the shipped `ShowObjectHealth = Yes`
        // (GameData.ini:25 / INIZH GameData.ini:31835).
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().show_object_health = false;
        }
        super::force_retail_game_data_probe_for_tests(2);
        assert_eq!(
            pack(&snap, None).0.len(),
            40,
            "absent GameData block must fail open to the retail default"
        );

        // Restore shared state for other tests.
        super::force_retail_game_data_probe_for_tests(0);
        if let Some(data) = game_engine::common::ini::get_global_data() {
            data.write().show_object_health = false;
        }
    }

    #[test]
    fn show_object_health_default_follows_retail_when_game_data_block_absent() {
        // Parsed Yes always wins; parsed No only survives a present GameData
        // source; an absent block (or absent global) fails open to the
        // retail `ShowObjectHealth = Yes` default.
        assert!(super::resolve_show_object_health(Some(true), false));
        assert!(super::resolve_show_object_health(Some(true), true));
        assert!(
            super::resolve_show_object_health(Some(false), false),
            "no GameData source → retail default Yes (GameData.ini:25)"
        );
        assert!(
            !super::resolve_show_object_health(Some(false), true),
            "authored No stays closed (Drawable.cpp:3834 gate)"
        );
        assert!(super::resolve_show_object_health(None, false));
        assert!(super::resolve_show_object_health(None, true));
    }
}

#[cfg(test)]
mod selection_shader_tests {
    use super::{
        DRAG_RECT_COLOR, DragSelectRect, MarqueeMode, RMB_SCROLL_ANCHOR_DROP_COLOR,
        RMB_SCROLL_ANCHOR_MAIN_COLOR, RmbScrollAnchorOverlay, drag_rect_screen_vertices,
        rmb_scroll_anchor_screen_vertices,
    };
    use glam::Vec2;

    #[test]
    fn drag_marquee_is_a_two_pixel_screen_space_open_rectangle() {
        let vertices = drag_rect_screen_vertices(&DragSelectRect {
            mode: MarqueeMode::Classic,
            start: Vec2::new(100.0, 50.0),
            end: Vec2::new(300.0, 150.0),
            window_width: 400.0,
            window_height: 200.0,
        });
        // Four border quads × [bounds, rgba].
        assert_eq!(vertices.len(), 4 * 8);
        assert_eq!(&vertices[4..8], &DRAG_RECT_COLOR);
        assert!(vertices.iter().all(|value| value.is_finite()));

        // The first quad is the bottom 2px border.  In a 400×200 viewport,
        // its half-thickness is 0.005 NDC horizontally and 0.01 vertically.
        assert!((vertices[0] - -0.505).abs() < f32::EPSILON);
        assert!((vertices[1] - -0.51).abs() < f32::EPSILON);
        assert!((vertices[2] - 0.505).abs() < f32::EPSILON);
        assert!((vertices[3] - -0.49).abs() < f32::EPSILON);
    }

    #[test]
    fn modern_marquee_draws_a_light_fill_and_an_on_screen_edit_sign() {
        for mode in [MarqueeMode::Replace, MarqueeMode::Add, MarqueeMode::Remove] {
            for end in [Vec2::ZERO, Vec2::new(400., 200.)] {
                let vertices = drag_rect_screen_vertices(&DragSelectRect {
                    mode,
                    start: Vec2::new(200., 100.),
                    end,
                    window_width: 400.,
                    window_height: 200.,
                });
                let rects: Vec<_> = vertices.chunks_exact(8).collect();
                assert!(rects[0][7] > 0. && rects[0][7] <= 0.1);
                assert!(rects[1][7] > 0.8);
                if mode == MarqueeMode::Replace {
                    assert_eq!(rects.len(), 5);
                    continue;
                }
                for quad in &rects[5..] {
                    assert!(quad[..4].iter().all(|v| (-1.0..=1.0).contains(v)));
                }
                let wide = |r: &[f32]| (r[2] - r[0]) * 400. > (r[3] - r[1]) * 200.;
                assert!(wide(rects[6]));
                if mode == MarqueeMode::Add {
                    assert!(!wide(rects[7]));
                } else {
                    assert_eq!(rects.len(), 7);
                }
            }
        }
    }

    #[test]
    fn active_drag_marquee_draws_after_the_cursor_returns_inside_tolerance() {
        // SelectionXlat keeps sending hints after an active drag shrinks.
        let tiny = DragSelectRect {
            mode: MarqueeMode::Classic,
            start: Vec2::new(100.0, 50.0),
            end: Vec2::new(104.0, 50.0),
            window_width: 400.0,
            window_height: 200.0,
        };
        assert_eq!(drag_rect_screen_vertices(&tiny).len(), 4 * 8);
    }

    #[test]
    fn rmb_scroll_anchor_matches_cpp_four_rect_green_black_cross() {
        let anchor = RmbScrollAnchorOverlay::from_active_rmb_scroll(
            true,
            true,
            Some((100.0, 125.0)),
            (400.0, 300.0),
        )
        .expect("active RMB scroll has an anchor");
        let vertices = rmb_scroll_anchor_screen_vertices(&anchor);

        // Four C++ fill rectangles × [bounds, rgba].
        assert_eq!(vertices.len(), 4 * 8);
        assert_eq!(&vertices[4..8], &RMB_SCROLL_ANCHOR_DROP_COLOR);
        assert_eq!(&vertices[12..16], &RMB_SCROLL_ANCHOR_DROP_COLOR);
        assert_eq!(&vertices[20..24], &RMB_SCROLL_ANCHOR_MAIN_COLOR);
        assert_eq!(&vertices[28..32], &RMB_SCROLL_ANCHOR_MAIN_COLOR);

        // C++ first black horizontal rect: x=91, y=122, width=19, height=7.
        assert!((vertices[0] - -0.545).abs() < f32::EPSILON);
        assert!((vertices[1] - 0.14).abs() < f32::EPSILON);
        assert!((vertices[2] - -0.45).abs() < f32::EPSILON);
        assert!((vertices[3] - 0.186_666_67).abs() < 0.000_001);
    }

    #[test]
    fn rmb_scroll_anchor_requires_the_enabled_active_gesture() {
        let display_size = (400.0, 300.0);
        assert!(
            RmbScrollAnchorOverlay::from_active_rmb_scroll(
                false,
                true,
                Some((100.0, 125.0)),
                display_size,
            )
            .is_none()
        );
        assert!(
            RmbScrollAnchorOverlay::from_active_rmb_scroll(
                true,
                false,
                Some((100.0, 125.0)),
                display_size,
            )
            .is_none()
        );
        assert!(
            RmbScrollAnchorOverlay::from_active_rmb_scroll(true, true, None, display_size,)
                .is_none()
        );
        assert!(
            RmbScrollAnchorOverlay::from_active_rmb_scroll(
                true,
                true,
                Some((f32::NAN, 125.0)),
                display_size,
            )
            .is_none()
        );
    }

    /// World-space unit circles are the allowed wgpu representation
    /// change. C++ `W3DInGameUI::drawSelectionRegion` color `0x9933FF33` and
    /// 2px width stay on the 2D drag marquee; do not rewrite the overlay.
    #[test]
    fn selection_overlay_preserves_cpp_drag_color_and_documents_wgpu_circles() {
        assert_eq!(super::DRAG_RECT_COLOR, [0.2, 1.0, 0.2, 0.6]);
        assert_eq!(super::DRAG_RECT_LINE_WIDTH_PX, 2.0);
    }
}
