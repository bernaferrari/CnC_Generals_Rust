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
            let (effect, opacity) = if u.conditions.enhanced_models {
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

/// C++ `Drawable::drawIconUI` health bar (`Drawable.cpp:2738-2754` via
/// `computeHealthRegion` `:2661-2704` + `drawHealthBar` `:3825-3937`): a
/// screen-space bar above each selected or moused-over drawable. The frozen
/// presentation carries Object::getHealthBoxPosition's height and
/// getHealthBoxDimensions's width; the driving camera supplies C++ getZoom.
/// Width scales by 1 / zoom, height remains 3 pixels, and the anchor must be
/// inside the tactical frustum (View::worldToScreen).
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
        game_engine::common::ini::get_global_data().map(|data| data.read().diagnostics.show_object_health);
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

    use crate::presentation_frame::{HealthBars, RenderableObject};

    // A hint can survive a camera jump or loss of vision by one frame.
    // Apply the same privacy checks to both the indexed and full-frame paths.
    let visible = |o: &RenderableObject| {
        !o.drawable_hidden && !o.destroyed && !o.construction.sold && !o.stealth.masked && o.occupants.contained_by.is_none()
            && !o.vision.fow_visibility.fully_obscures_drawable()
            && !frame.local_viewer_hides_stealthed(o)
    };
    let candidates = if frame.scene.health_bars == HealthBars::Hover {
        // Hover has at most one bar. Reuse the frame's index, skipping the
        // entire roster (and index construction) when the pointer is clear.
        let Some(row) = hovered_id.and_then(|id| {
            frame.objects.matching(crate::game_logic::ObjectId(id), visible)
        }) else {
            return (Vec::new(), 0);
        };
        std::slice::from_ref(row)
    } else {
        frame.objects.as_slice()
    };
    for object in candidates {
        if frame.scene.health_bars != HealthBars::Hover {
            let requested = hovered_id == Some(object.id.0)
                || object.selected
                || (frame.scene.health_bars != HealthBars::Selected
                    && (object.is_unit || object.is_structure)
                    && !object.stealth.disguised
                    && (frame.scene.health_bars == HealthBars::Always
                        || object.health_current < object.health_max));
            if !requested || !visible(object) {
                continue;
            }
        }
        // C++ bails when maxHealth == 0 or health == 0 (`Drawable.cpp:3860`).
        if object.health_max <= 0.0
            || object.health_current <= 0.0
            || object.bounds.health_box_width <= 0.0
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
            host_model_condition_has(object.visual.model_condition_bits, MC_BIT_REALLYDAMAGED);
        let damaged = host_model_condition_has(object.visual.model_condition_bits, MC_BIT_DAMAGED);
        // C++ `isDisabled() && !isDisabledByType(DISABLED_HELD)` (`:3872`);
        let disabled_not_held = object.disables.disabled && !object.disables.held;
        let (fill, outline) = generals_presentation::hud::health_bar_colors(
            ratio,
            object.construction.under_construction || disabled_not_held,
            really_damaged,
            damaged,
        );

        let (fill, outline) = if frame.scene.high_contrast && !object.construction.under_construction && !disabled_not_held {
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
            object_position.y + object.bounds.health_box_z_offset,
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
        let bar_w = object.bounds.health_box_width / camera_zoom;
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
mod selection_renderer_cache_tests;

#[cfg(test)]
mod presentation_selection_tests;

#[cfg(test)]
mod selection_shader_tests;
