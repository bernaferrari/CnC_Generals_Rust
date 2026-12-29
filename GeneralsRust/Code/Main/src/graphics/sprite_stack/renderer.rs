//! Instanced nearest-neighbor WGPU sprite-stack renderer.
//!
//! Renders every Generals object as a vertical stack of horizontal 2D pixel-art
//! slices using **1 instance per object** and **1 draw call per unique model
//! strip** (`draw(0..6 * slice_count, start..end)`).
//!
//! Uses two pipelines sharing the exact same shader and instance buffer:
//! - `opaque_pipeline` (`depth_write_enabled = true`) for solid units/buildings
//! - `translucent_pipeline` (`depth_write_enabled = false`) for ghosts/stealth/translucent objects
//!
//! Works identically on Desktop (Metal/Vulkan/DX12) and Chrome WebGPU, with
//! zero per-frame texture or bind-group allocations once strips are cached.

use super::slicer::SlicedSpriteStrip;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

pub const SPRITE_STACK_WGSL: &str = r#"
struct CameraAndLight {
    view_proj: mat4x4<f32>,
    sun_dir_intensity: vec4<f32>,
    sun_color: vec4<f32>,
    ambient_color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> scene: CameraAndLight;

@group(1) @binding(0)
var slice_strip: texture_2d<f32>;
@group(1) @binding(1)
var slice_sampler: sampler;

struct InstanceIn {
    @location(0) model_col0: vec4<f32>,
    @location(1) model_col1: vec4<f32>,
    @location(2) model_col2: vec4<f32>,
    @location(3) model_col3: vec4<f32>,
    @location(4) bounds_min_slices: vec4<f32>,
    @location(5) bounds_max_fow: vec4<f32>,
    @location(6) house_color: vec4<f32>,
    @location(7) tint_opacity: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) corner_uv: vec2<f32>,
    @location(1) @interpolate(flat) slice_meta: vec2<u32>,
    @location(2) height_frac: f32,
    @location(3) fow_alpha: f32,
    @location(4) house_color: vec4<f32>,
    @location(5) tint_opacity: vec4<f32>,
    @location(6) @interpolate(flat) local_sun: vec3f,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    inst: InstanceIn,
) -> VsOut {
    let layer = vertex_index / 6u;
    let corner_idx = vertex_index % 6u;

    // Two CCW triangles covering [0, 1] x [0, 1].
    var corner = vec2<f32>(0.0, 0.0);
    switch corner_idx {
        case 0u: { corner = vec2<f32>(0.0, 0.0); }
        case 1u: { corner = vec2<f32>(1.0, 0.0); }
        case 2u: { corner = vec2<f32>(1.0, 1.0); }
        case 3u: { corner = vec2<f32>(0.0, 0.0); }
        case 4u: { corner = vec2<f32>(1.0, 1.0); }
        default: { corner = vec2<f32>(0.0, 1.0); }
    }

    let slice_count_u = max(u32(inst.bounds_min_slices.w + 0.5), 1u);
    // Any animated part can present its stack edge-on. Reslice the
    // same atlas along X or Z without storing a second texture.
    let side = inst.model_col0.w;
    let planes = select(slice_count_u, u32(abs(side)), side != 0.0);
    let bridge = layer >= planes;
    let idx = layer % planes;
    let depth = (f32(idx) + select(0.5, 1.0, bridge)) / f32(planes);
    let center = (f32(idx) + 0.5) / f32(planes);
    var pos = vec3f(corner.x, depth, corner.y);
    var uvw = vec3f(corner.x, center, corner.y);
    if side > 0.0 {
        pos = vec3f(depth, corner.y, corner.x);
        uvw = vec3f(center, corner.y, corner.x);
    } else if side < 0.0 {
        pos = vec3f(corner.x, corner.y, depth);
        uvw = vec3f(corner.x, corner.y, center);
    }
    let local_pos = mix(inst.bounds_min_slices.xyz, inst.bounds_max_fow.xyz, pos);
    let model = mat4x4<f32>(
        vec4f(inst.model_col0.xyz, 0.0),
        vec4f(inst.model_col1.xyz, 0.),
        vec4f(inst.model_col2.xyz, 0.),
        inst.model_col3,
    );
    let world_pos = model * vec4<f32>(local_pos, 1.0);

    var out: VsOut;
    out.clip_position = scene.view_proj * world_pos;
    // Batches share the largest plane count. Degenerate surplus quads.
    if layer >= 2u * planes - 1u || (bridge && inst.model_col1.w > 0.) {
        out.clip_position = vec4f(0., 0., 0., 1.);
    }
    out.corner_uv = uvw.xz;
    out.slice_meta = vec2<u32>(u32(inst.model_col2.w), slice_count_u);
    out.height_frac = uvw.y;
    out.fow_alpha = inst.bounds_max_fow.w;
    out.house_color = inst.house_color;
    out.tint_opacity = inst.tint_opacity;
    let sun = -scene.sun_dir_intensity.xyz;
    let axes = mat3x3f(model[0].xyz, model[1].xyz, model[2].xyz);
    let scale2 = vec3f(dot(axes[0], axes[0]), dot(axes[1], axes[1]), dot(axes[2], axes[2]));
    out.local_sun = (sun * axes) * inverseSqrt(max(scale2, vec3f(0.000001)));
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Exact fragment-stage integer texel load inside the slice tile prevents cross-tile bleed.
    let dims = textureDimensions(slice_strip);
    let slice_count = max(in.slice_meta.y, 1u);
    let slice_w = max(dims.x / slice_count, 1u);
    let slice_h = max(dims.y, 1u);
    let px = min(u32(clamp(in.corner_uv.x, 0.0, 0.9999) * f32(slice_w)), slice_w - 1u);
    let py = min(u32(clamp(in.corner_uv.y, 0.0, 0.9999) * f32(slice_h)), slice_h - 1u);
    let slice_idx = min(u32(in.height_frac * f32(slice_count)), slice_count - 1u);
    let tx = min(slice_idx * slice_w + px, dims.x - 1u);
    let texel = textureLoad(slice_strip, vec2<i32>(i32(tx), i32(py)), 0);
    if texel.a < 0.5 {
        discard;
    }

    var albedo = texel.rgb;

    let surface = u32(round(texel.a * 255.0));
    if in.house_color.a > 0.5 && (surface & 64u) != 0u {
        let lum = clamp(dot(albedo, vec3f(0.299, 0.587, 0.114)) * 1.18, 0.36, 1.16);
        // Let the underlying value show through the paint, especially on
        // bright faction bands at a grazing angle.
        albedo = mix(in.house_color.rgb, vec3f(0.44), 0.12) * min(lum, 0.98);
    }

    // Decode the exposed faces in object space. The same cached strip
    // responds to the map sun as a chassis, wheel or turret turns.
    let bits = vec3u(surface) >> vec3u(0u, 2u, 4u);
    let n = vec3f((bits >> vec3u(1u)) & vec3u(1u)) - vec3f(bits & vec3u(1u));
    let normal = n * inverseSqrt(max(1.0, dot(n,n)));
    let facing = dot(normal, in.local_sun);
    let open = f32((surface >> 3u) & 1u);
    let bevel = saturate(dot(n,n) - 1.0);
    let sky = vec3f(0.72, 0.86, 1.0) * scene.ambient_color.rgb;
    let diffuse = 0.43 + 0.47 * max(facing, 0.) + 0.26 * open;
    let light = sky * (0.98 + 0.30 * open) + scene.sun_color.rgb * diffuse;
    let ao = 0.85 + 0.15 * in.height_frac;
    let edge = bevel * (0.017 + 0.045 * max(facing, 0.)) * scene.sun_color.rgb;
    let bounce = sky * 0.12 * (1.0 - albedo.g);
    var lit = albedo * clamp(light, vec3f(0.16), vec3f(1.47)) * ao + edge + bounce;

    // Subpixel joints frequently change exposed voxel faces. Wrap their
    // diffuse response and avoid treating local joint Y as world height.
    if in.slice_meta.x != 0u {
        let cloth = sky * 1.12 + scene.sun_color.rgb * (0.73 + 0.16 * facing);
        lit = albedo * clamp(cloth, vec3f(0.22), vec3f(1.4)) + bounce;
    }

    // Apply status/selection tint and Fog of War visibility dimming.
    let fow = clamp(in.fow_alpha, 0.0, 1.0);
    let final_rgb = clamp(lit * in.tint_opacity.rgb * (0.35 + 0.65 * fow), vec3<f32>(0.0), vec3<f32>(1.0));
    let final_a = clamp(in.tint_opacity.a * fow, 0.0, 1.0);
    return vec4<f32>(final_rgb, final_a);
}
"#;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct CameraAndLightUniform {
    pub view_proj: [[f32; 4]; 4],
    pub sun_dir_intensity: [f32; 4],
    pub sun_color: [f32; 4],
    pub ambient_color: [f32; 4],
}

/// Per-object GPU instance payload (128 bytes — 1 record renders all N slices!).
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct SpriteStackInstance {
    /// Affine column padding carries signed side plane count (+X, -Z, zero for Y).
    pub model_col0: [f32; 4],
    pub model_col1: [f32; 4],
    pub model_col2: [f32; 4],
    pub model_col3: [f32; 4],
    /// `[bounds_min.x, bounds_min.y, bounds_min.z, slice_count as f32]`
    pub bounds_min_slices: [f32; 4],
    /// `[bounds_max.x, bounds_max.y, bounds_max.z, fow_alpha]`
    pub bounds_max_fow: [f32; 4],
    /// `[r, g, b, enabled]`
    pub house_color: [f32; 4],
    /// `[tint_r, tint_g, tint_b, opacity]`
    pub tint_opacity: [f32; 4],
}

impl SpriteStackInstance {
    pub fn new(
        world_transform: Mat4,
        bounds_min: [f32; 3],
        bounds_max: [f32; 3],
        slice_count: u32,
        fow_alpha: f32,
        house_color: Option<[f32; 3]>,
        tint_rgb: [f32; 3],
        opacity: f32,
    ) -> Self {
        let cols = world_transform.to_cols_array_2d();
        let hc = match house_color {
            Some([r, g, b]) => [r, g, b, 1.0],
            None => [0.0, 0.0, 0.0, 0.0],
        };
        Self {
            model_col0: cols[0],
            model_col1: cols[1],
            model_col2: cols[2],
            model_col3: cols[3],
            bounds_min_slices: [
                bounds_min[0],
                bounds_min[1],
                bounds_min[2],
                slice_count as f32,
            ],
            bounds_max_fow: [bounds_max[0], bounds_max[1], bounds_max[2], fow_alpha],
            house_color: hc,
            tint_opacity: [tint_rgb[0], tint_rgb[1], tint_rgb[2], opacity],
        }
    }
}

// The W row of a perspective projection gives the view direction.
// Orthographic projections use the depth row instead.
fn side_planes(inst: &SpriteStackInstance, vp: Mat4, [width, depth]: [u32; 2]) -> f32 {
    let mut eye = vp.row(3).truncate();
    if eye.length_squared() < 1e-10 {
        eye = vp.row(2).truncate();
    }
    let facing = |col: [f32; 4]| {
        glam::Vec4::from_array(col).truncate().normalize_or_zero().dot(eye).abs()
    };
    let (x, y, z) = (facing(inst.model_col0), facing(inst.model_col1), facing(inst.model_col2));
    if y >= 0.65 * x.max(z) {
        0.0
    } else if x >= z {
        width as f32
    } else {
        -(depth as f32)
    }
}

#[cfg(test)]
#[test]
fn vehicle_reslicing_follows_rotating_parts() {
    let make = |matrix| SpriteStackInstance::new(matrix, [0.; 3], [1.; 3], 8, 1., None, [1.; 3], 1.);
    let quarter = std::f32::consts::FRAC_PI_2;
    let eye = Mat4::IDENTITY;
    assert_eq!(side_planes(&make(eye), eye, [64, 28]), -28.);
    assert_eq!(side_planes(&make(Mat4::from_rotation_y(quarter)), eye, [64, 28]), 64.);
    assert_eq!(side_planes(&make(eye), Mat4::from_rotation_x(quarter), [64, 28]), 0.);
}

/// GPU-resident cached 2D slice strip texture + bind group for one model mesh.
pub struct GpuSpriteStrip {

    pub _texture: wgpu::Texture,
    pub bind_group: Arc<wgpu::BindGroup>,
    pub slice_count: u32,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    /// CPU alpha plane kept in lockstep with the uploaded pixels for cursor and
    /// drag picking. One byte per texel avoids retaining unused color channels.
    pub alpha: Arc<Vec<u8>>,
    pub slice_width: u32,
    pub slice_height: u32,
}

/// One batched GPU draw call (all live instances sharing the same model strip).
#[derive(Clone)]
pub struct SpriteDrawBatch {
    pub bind_group: Arc<wgpu::BindGroup>,
    pub slice_count: u32,
    pub instances: Range<u32>,
}

/// Immutable per-frame command bundle passed into the scene pass.
pub struct PreparedSpriteFrame {
    pub opaque_pipeline: Arc<wgpu::RenderPipeline>,
    pub translucent_pipeline: Arc<wgpu::RenderPipeline>,
    pub scene_bg: Arc<wgpu::BindGroup>,
    pub instance_buffer: Arc<wgpu::Buffer>,
    pub opaque_batches: Vec<SpriteDrawBatch>,
    pub translucent_batches: Vec<SpriteDrawBatch>,
}

impl PreparedSpriteFrame {
    pub fn total_batches(&self) -> usize {
        self.opaque_batches.len() + self.translucent_batches.len()
    }

    /// Record all sprite-stacked objects (opaque first, translucent/ghost second) into the scene pass.
    pub fn record(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        viewport: (f32, f32, f32, f32),
        frame_size: (u32, u32),
    ) {
        if self.opaque_batches.is_empty() && self.translucent_batches.is_empty() {
            return;
        }
        let (fb_w, fb_h) = frame_size;
        if fb_w == 0 || fb_h == 0 {
            return;
        }
        let vp_x = viewport.0.clamp(0.0, fb_w as f32);
        let vp_y = viewport.1.clamp(0.0, fb_h as f32);
        let vp_w = viewport.2.clamp(1.0, (fb_w as f32 - vp_x).max(1.0));
        let vp_h = viewport.3.clamp(1.0, (fb_h as f32 - vp_y).max(1.0));
        let sc_x = (vp_x.floor() as u32).min(fb_w.saturating_sub(1));
        let sc_y = (vp_y.floor() as u32).min(fb_h.saturating_sub(1));
        let sc_w = (vp_w.ceil() as u32).min(fb_w - sc_x).max(1);
        let sc_h = (vp_h.ceil() as u32).min(fb_h - sc_y).max(1);

        render_pass.set_viewport(vp_x, vp_y, vp_w, vp_h, 0.0, 1.0);
        render_pass.set_scissor_rect(sc_x, sc_y, sc_w, sc_h);
        render_pass.set_bind_group(0, Some(self.scene_bg.as_ref()), &[]);
        render_pass.set_vertex_buffer(0, self.instance_buffer.slice(..));

        if !self.opaque_batches.is_empty() {
            render_pass.set_pipeline(self.opaque_pipeline.as_ref());
            for batch in &self.opaque_batches {
                render_pass.set_bind_group(1, Some(batch.bind_group.as_ref()), &[]);
                render_pass.draw(0..((2 * batch.slice_count - 1) * 6), batch.instances.clone());
            }
        }

        if !self.translucent_batches.is_empty() {
            render_pass.set_pipeline(self.translucent_pipeline.as_ref());
            for batch in &self.translucent_batches {
                render_pass.set_bind_group(1, Some(batch.bind_group.as_ref()), &[]);
                render_pass.draw(0..(batch.slice_count * 6), batch.instances.clone());
            }
        }
    }
}

fn create_sprite_pipeline(
    device: &wgpu::Device,
    label: &str,
    pipeline_layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    depth_write: bool,
) -> Arc<wgpu::RenderPipeline> {
    let stride = std::mem::size_of::<SpriteStackInstance>() as u64;
    let blend = (!depth_write).then_some(wgpu::BlendState::ALPHA_BLENDING);
    Arc::new(
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: stride,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 16,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 32,
                            shader_location: 2,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 48,
                            shader_location: 3,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 64,
                            shader_location: 4,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 80,
                            shader_location: 5,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 96,
                            shader_location: 6,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                        wgpu::VertexAttribute {
                            offset: 112,
                            shader_location: 7,
                            format: wgpu::VertexFormat::Float32x4,
                        },
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        }),
    )
}

/// Owned GPU state for the sprite-stack renderer (zero globals).
pub struct SpriteStackGpu {
    opaque_pipeline: Arc<wgpu::RenderPipeline>,
    translucent_pipeline: Arc<wgpu::RenderPipeline>,
    scene_buffer: Arc<wgpu::Buffer>,
    last_scene_uniform_bytes: Option<[u8; std::mem::size_of::<CameraAndLightUniform>()]>,
    scene_bg: Arc<wgpu::BindGroup>,
    strip_bgl: wgpu::BindGroupLayout,
    nearest_sampler: wgpu::Sampler,
    strips: HashMap<String, GpuSpriteStrip>,
    instance_buffer: Option<Arc<wgpu::Buffer>>,
    instance_capacity: usize,
    opaque_staging: BTreeMap<String, Vec<SpriteStackInstance>>,
    translucent_staging: BTreeMap<String, Vec<SpriteStackInstance>>,
    flat_instances: Vec<SpriteStackInstance>,
}

impl SpriteStackGpu {
    pub fn new(
        device: &wgpu::Device,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite_stack_wgsl"),
            source: wgpu::ShaderSource::Wgsl(SPRITE_STACK_WGSL.into()),
        });

        let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite_stack_scene_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let strip_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite_stack_strip_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let scene_buffer = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite_stack_scene_uniform"),
            size: std::mem::size_of::<CameraAndLightUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));

        let scene_bg = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite_stack_scene_bg"),
            layout: &scene_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buffer.as_entire_binding(),
            }],
        }));

        // Nearest-neighbor filtering preserves crisp voxel pixel-art edges!
        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite_stack_nearest_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite_stack_pipeline_layout"),
            bind_group_layouts: &[Some(&scene_bgl), Some(&strip_bgl)],
            immediate_size: 0,
        });

        let opaque_pipeline = create_sprite_pipeline(
            device,
            "sprite_stack_opaque_pipeline",
            &pipeline_layout,
            &shader,
            color_format,
            depth_format,
            true,
        );
        let translucent_pipeline = create_sprite_pipeline(
            device,
            "sprite_stack_translucent_pipeline",
            &pipeline_layout,
            &shader,
            color_format,
            depth_format,
            false,
        );

        Self {
            opaque_pipeline,
            translucent_pipeline,
            scene_buffer,
            last_scene_uniform_bytes: None,
            scene_bg,
            strip_bgl,
            nearest_sampler,
            strips: HashMap::new(),
            instance_buffer: None,
            instance_capacity: 0,
            opaque_staging: BTreeMap::new(),
            translucent_staging: BTreeMap::new(),
            flat_instances: Vec::new(),
        }
    }

    pub fn has_strip(&self, key: &str) -> bool {
        self.strips.contains_key(key)
    }

    pub fn get_strip(&self, key: &str) -> Option<&GpuSpriteStrip> {
        self.strips.get(key)
    }

    pub fn cached_strip_count(&self) -> usize {
        self.strips.len()
    }

    /// Upload a newly sliced or disk-loaded 2D horizontal slice strip to GPU once.
    /// Returns `None` if dimensions exceed device limits or buffer size does not match.
    pub fn upload_strip(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: String,
        strip: &SlicedSpriteStrip,
    ) -> Option<&GpuSpriteStrip> {
        let width = strip.meta.strip_width();
        let height = strip.meta.strip_height();
        let max_dim = device.limits().max_texture_dimension_2d;
        let expected_len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if width == 0
            || height == 0
            || width > max_dim
            || height > max_dim
            || strip.rgba.len() != expected_len
        {
            log::warn!(
                "SpriteStackGpu: refusing invalid strip '{}' ({}x{}, bytes={}, limit={})",
                key,
                width,
                height,
                strip.rgba.len(),
                max_dim
            );
            return None;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sprite_stack_strip_tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Match Generals' non-sRGB swapchain pass-through (avoids c^2.2 double-darkening).
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &super::surface::pack(strip),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite_stack_strip_bg"),
            layout: &self.strip_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                },
            ],
        }));

        let gpu_strip = GpuSpriteStrip {

            _texture: texture,
            bind_group,
            slice_count: strip.meta.slice_count,
            bounds_min: strip.meta.bounds_min,
            bounds_max: strip.meta.bounds_max,
            alpha: Arc::new(strip.rgba.as_chunks::<4>().0.iter().map(|pixel| pixel[3]).collect()),
            slice_width: strip.meta.slice_width,
            slice_height: strip.meta.slice_height,
        };
        Some(self.strips.entry(key).or_insert(gpu_strip))
    }

    pub fn clear_frame_queue(&mut self) {
        for list in self.opaque_staging.values_mut() {
            list.clear();
        }
        for list in self.translucent_staging.values_mut() {
            list.clear();
        }
        self.flat_instances.clear();
    }

    pub fn push_instance(&mut self, key: &str, instance: SpriteStackInstance, translucent: bool) {
        let map = if translucent {
            &mut self.translucent_staging
        } else {
            &mut self.opaque_staging
        };
        if let Some(list) = map.get_mut(key) {
            list.push(instance);
        } else {
            map.insert(key.to_owned(), vec![instance]);
        }
    }

    /// Upload all queued instances in one contiguous write and produce opaque + translucent batches.
    pub fn prepare_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        view_proj: Mat4,
        sun_dir: Vec3,
        sun_color: Vec3,
        ambient_color: Vec3,
    ) -> Option<PreparedSpriteFrame> {
        self.flat_instances.clear();
        let mut opaque_batches = Vec::new();
        let mut translucent_batches = Vec::new();

        for (staging, batches, translucent) in [
            (&self.opaque_staging, &mut opaque_batches, 0.),
            (&self.translucent_staging, &mut translucent_batches, 1.),
        ] {
            for (key, list) in staging {
                if list.is_empty() { continue; }
                let Some(strip) = self.strips.get(key) else { continue };
                let start = self.flat_instances.len() as u32;
                let grid = [strip.slice_width, strip.slice_height];
                let mut planes = 0;
                self.flat_instances.extend(list.iter().copied().map(|mut instance| {
                    let side = side_planes(&instance, view_proj, grid);
                    instance.model_col0[3] = side;
                    instance.model_col1[3] = translucent;
                    planes = planes.max(if side == 0. { strip.slice_count } else { side.abs() as u32 });
                    instance
                }));
                batches.push(SpriteDrawBatch {
                    bind_group: Arc::clone(&strip.bind_group),
                    slice_count: planes,
                    instances: start..self.flat_instances.len() as u32,
                });
            }
        }

        if self.flat_instances.is_empty() {
            return None;
        }

        let uniform = CameraAndLightUniform {
            view_proj: view_proj.to_cols_array_2d(),
            sun_dir_intensity: [sun_dir.x, sun_dir.z, sun_dir.y, 1.0],
            sun_color: [sun_color.x, sun_color.y, sun_color.z, 1.0],
            ambient_color: [ambient_color.x, ambient_color.y, ambient_color.z, 1.0],
        };
        let uniform_bytes = bytemuck::bytes_of(&uniform);
        if self
            .last_scene_uniform_bytes
            .as_ref()
            .map(|b| b.as_slice())
            != Some(uniform_bytes)
        {
            queue.write_buffer(self.scene_buffer.as_ref(), 0, uniform_bytes);
            let mut copy = [0u8; std::mem::size_of::<CameraAndLightUniform>()];
            copy.copy_from_slice(uniform_bytes);
            self.last_scene_uniform_bytes = Some(copy);
        }

        let needed = self.flat_instances.len();
        if self.instance_buffer.is_none() || needed > self.instance_capacity {
            let cap = needed.next_power_of_two().max(64);
            let byte_size = (cap * std::mem::size_of::<SpriteStackInstance>()) as u64;
            self.instance_buffer = Some(Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprite_stack_instance_buffer"),
                size: byte_size,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })));
            self.instance_capacity = cap;
        }

        let buffer = Arc::clone(self.instance_buffer.as_ref()?);
        queue.write_buffer(
            buffer.as_ref(),
            0,
            bytemuck::cast_slice(&self.flat_instances),
        );

        Some(PreparedSpriteFrame {
            opaque_pipeline: Arc::clone(&self.opaque_pipeline),
            translucent_pipeline: Arc::clone(&self.translucent_pipeline),
            scene_bg: Arc::clone(&self.scene_bg),
            instance_buffer: buffer,
            opaque_batches,
            translucent_batches,
        })
    }
}
