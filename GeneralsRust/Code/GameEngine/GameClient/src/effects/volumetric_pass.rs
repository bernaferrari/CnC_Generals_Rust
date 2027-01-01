//! Reduced-resolution volumetric rendering pass for Enhanced atmospheric particles.
//!
//! Classic frames and non-volumetric enhanced layers (sparks, grit, solid
//! debris, tracers, point bursts, crisp impact cores) continue to render at
//! full resolution. Expensive soft volumetric layers (`Plume`, `Column`,
//! `Crown`, `DustFront`, `Fireball`, and `VolumeGlow`) render into a reusable
//! viewport-scaled `Rgba16Float` premultiplied accumulation target
//! depth-tested against a closest-depth reduced-res `Depth32Float` proxy, then
//! composite back into the full-res scene via a depth-aware bilateral upsample
//! and Beer-Lambert optical-thickness tone map (`shaders/volumetric_composite.wgsl`).
//!
//! All GPU targets, pipelines, and bind groups live on [`VolumetricPass`]
//! (owned per [`super::ParticleRenderer`]) with zero process statics or TLS.
//! Frames with zero volumetric particles (or when disabled) skip allocating,
//! clearing, downsampling, and compositing completely.

use bytemuck::{Pod, Zeroable};

use super::{FieldShader, ParticleShaderType, ParticleUniforms, ParticleVertex};
use glam::{Mat4, UVec2, Vec2, Vec3, Vec4, Vec4Swizzles};

/// Offscreen premultiplied volumetric accumulation format (preserves HDR fire
/// and glow values without intermediate 8-bit clipping).
pub(super) const VOLUMETRIC_COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Offscreen closest-depth proxy format matching `texture_depth_2d` bindings.
pub(super) const VOLUMETRIC_DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

const DEFAULT_DEPTH_EDGE_MIN: f32 = 0.015;
const DEFAULT_DEPTH_EDGE_MAX: f32 = 0.05;

/// Soft media only. At 4K a 3x3 footprint still gives a 1280x720 light
/// field. Keep the scale tied to the viewport, never to transient particle
/// counts or frame time, so an explosion cannot trigger a resize or shimmer.
fn volume_stride((w, h): (u32, u32)) -> u32 {
    if w.min(h) >= 2160 { 3 } else { 2 }
}

pub(super) fn volume_resolution(size: (u32, u32)) -> (u32, u32) {
    let stride = volume_stride(size);
    (size.0.div_ceil(stride).max(1), size.1.div_ceil(stride).max(1))
}

/// Whether a resolved enhanced particle batch routes through the reduced-res
/// volumetric pass. Classic batches and sharp/solid effects always stay full-res.
pub(super) fn is_volumetric_field(shader_type: ParticleShaderType, field: FieldShader) -> bool {
    match (shader_type, field) {
        (
            ParticleShaderType::Alpha,
            FieldShader::Plume { .. }
            | FieldShader::Column
            | FieldShader::Crown
            | FieldShader::DustFront,
        ) => true,
        (ParticleShaderType::Additive, FieldShader::Fireball | FieldShader::VolumeGlow) => true,
        _ => false,
    }
}

/// Compute reduced-res scissor rect covering `clip` and an optional 1-texel margin
/// for bilateral depth/color taps at clip boundaries.
pub(super) fn volume_clip(
    clip: [u32; 4],
    full_size: (u32, u32),
    volume_size: (u32, u32),
    margin: u32,
) -> Option<[u32; 4]> {
    let x0 = clip[0].min(full_size.0);
    let y0 = clip[1].min(full_size.1);
    let x1 = clip[0].saturating_add(clip[2]).min(full_size.0);
    let y1 = clip[1].saturating_add(clip[3]).min(full_size.1);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let stride = volume_stride(full_size);
    let hx0 = (x0 / stride).saturating_sub(margin).min(volume_size.0);
    let hy0 = (y0 / stride).saturating_sub(margin).min(volume_size.1);
    let hx1 = x1.div_ceil(stride).saturating_add(margin).min(volume_size.0);
    let hy1 = y1.div_ceil(stride).saturating_add(margin).min(volume_size.1);
    if hx1 <= hx0 || hy1 <= hy0 {
        return None;
    }
    Some([hx0, hy0, hx1 - hx0, hy1 - hy0])
}

/// One bit per screen tile. A tile is visited once even under hundreds of
/// overlapping puffs. Only the depth proxy and the bilateral resolve use this
/// mask. The actual particles retain their original geometry and blend order.
const SIDE: u32 = 32;

pub(super) struct VolumeCoverage {
    clip: Mat4,
    sun: Vec4,
    pub shadow_count: usize,
    shadows: [CloudShadow; MAX_SHADOWS],
    right: Vec4,
    up: Vec4,
    horizontal_squared: Vec4,
    vertical_squared: Vec4,
    pad: Vec2,
    pub rows: [u32; 32],
}

impl VolumeCoverage {
    pub(super) fn new(camera: &ParticleUniforms, half: (u32, u32)) -> Self {
        let view = Mat4::from_cols_array_2d(&camera.view_matrix);
        let clip = Mat4::from_cols_array_2d(&camera.projection_matrix) * view;
        let basis = view.transpose();
        let (side, height) = if camera.source_z_up != 0 {
            (clip.y_axis, clip.z_axis)
        } else {
            (clip.z_axis, clip.y_axis)
        };
        Self {
            clip,
            sun: Vec4::ZERO,
            shadows: [CloudShadow::zeroed(); MAX_SHADOWS],
            shadow_count: 0,
            horizontal_squared: clip.x_axis * clip.x_axis + side * side,
            vertical_squared: height * height,
            right: (clip * basis.x_axis.with_w(0.)).abs(),
            up: (clip * basis.y_axis.with_w(0.)).abs(),
            // Two reduced-resolution texels cover the bilateral footprint,
            // including the depth taps beyond the final occupied texel.
            pad: 2. * SIDE as f32 / Vec2::new(half.0 as f32, half.1 as f32),
            rows: [0; 32],
        }
    }

    pub(super) fn set_sun(&mut self, sun: [f32; 4]) {
        self.sun = Vec4::from_array(sun);
    }

    /// Bound the final uploaded geometry, including composed impacts. Use
    /// clip-space intervals so asymmetric projections and near-plane crossings
    /// cannot underestimate the footprint.
    fn ellipsoid_extent(&self, radii: Vec2) -> Vec4 {
        let squared = self.horizontal_squared * (radii.x * radii.x)
            + self.vertical_squared * (radii.y * radii.y);
        Vec4::from_array(squared.to_array().map(f32::sqrt))
    }

    /// Mask for an actual world-space ellipsoid, without sprite lift or
    /// a square billboard around it. The clip bounds include perspective.
    pub(super) fn ellipsoid_rows(&mut self, center: Vec3, radii: Vec2) -> [u32; 32] {
        let center = self.clip * center.extend(1.);
        let extent = self.ellipsoid_extent(radii);
        self.rows.fill(0);
        self.cover(center - extent, center + extent);
        self.rows
    }

    /// Sprite visibility follows the entire ray from the eye, including gas
    /// nearer than the camera's clip plane. Use direction vectors for both
    /// ends so projection jitter and world translation cancel identically.
    pub(super) fn ray_rows(&mut self, from_eye: Vec3, radii: Vec2) -> [u32; 32] {
        let center = (self.clip * from_eye.extend(0.)).with_z(0.);
        let extent = self.ellipsoid_extent(radii).with_z(0.);
        self.rows.fill(0);
        self.cover(center - extent, center + extent);
        self.rows
    }

    pub(super) fn ray_tile(&self, from_eye: Vec3) -> Option<usize> {
        let p = self.clip * from_eye.extend(0.);
        if !p.is_finite() || p.w <= 0. || p.xy().abs().max_element() > p.w {
            return None;
        }
        let tile = ((p.xy() / p.w + 1.) * (0.5 * SIDE as f32)).as_uvec2()
            .min(UVec2::splat(SIDE - 1));
        Some((tile.y * SIDE + tile.x) as usize)
    }

    pub(super) fn tube_rows(&mut self, from: Vec3, to: Vec3, radius: f32) -> [u32; 32] {
        let (a, b) = (self.clip * from.extend(1.), self.clip * to.extend(1.));
        let extent = self.ellipsoid_extent(Vec2::splat(radius));
        self.rows.fill(0);
        self.cover(a.min(b) - extent, a.max(b) + extent);
        self.rows
    }

    pub(super) fn include(&mut self, v: &ParticleVertex, field: FieldShader, soil: bool) {
        let center = self.clip * Vec3::from(v.position).extend(1.);
        // vs_plume expands authored smoke by at most 1 + .16 + .38 + .19.
        let spread = if matches!(field, FieldShader::Plume { .. }) { 1.73 } else { 1. };
        let size = Vec2::from(v.size).abs() * spread;
        // The projected support along each clip axis bounds both the
        // silhouette and the depth range, including edge-on steam layers.
        let mut extent = if v.billboard > 0.5 && !soil && field != FieldShader::VolumeGlow {
            self.ellipsoid_extent(size * 0.5)
        } else if v.billboard > 0.5 {
            let corner = if v.rotation == 0. { 0.5 } else { std::f32::consts::FRAC_1_SQRT_2 };
            (self.right * size.x + self.up * size.y) * corner
        } else {
            // A ground-aligned effect can follow a sloping support.
            let radius = size.max_element() * std::f32::consts::FRAC_1_SQRT_2;
            (self.clip.x_axis.abs() + self.clip.y_axis.abs() + self.clip.z_axis.abs()) * radius
        };
        if v.contact_plane[3] < 1. {
            // Both vs_field and vs_scatter may lift the center off the ground.
            extent += self.clip.z_axis.abs() * (size.y * 0.20).min(15.);
        }
        let _ = self.cover(center - extent, center + extent);
        if !soil && v.billboard > 0.5 && self.sun.z > 0.05 && self.sun.w > 0.
            && matches!(field, FieldShader::Crown | FieldShader::Column | FieldShader::Plume { .. })
        {
            self.cast(v, center);
        }
    }

    // Approximate the low-frequency extinction only. Keep the strongest
    // broad lobes and fade small or evaporating parcels out continuously.
    fn cast(&mut self, v: &ParticleVertex, center: Vec4) {
        let [w, h] = v.size;
        let mass = v.alpha * v.color[3] * v.uv_rect[3];
        if w <= 30. || h <= 5. || mass <= 0.08 { return; }
        let strength = ((w - 30.) / 40.).min(1.) * (mass - 0.08).min(1.)
            * self.sun.w * (self.sun.z * 3.).min(1.) * 0.125;
        let mut slot = self.shadow_count;
        if slot == MAX_SHADOWS {
            let mut weakest = strength;
            for (i, s) in self.shadows.iter().enumerate() {
                if s.center_strength[3] < weakest {
                    slot = i;
                    weakest = s.center_strength[3];
                }
            }
            if slot == MAX_SHADOWS { return; }
        }
        let radius = Vec3::new(w, w, h) * 0.48;
        let reach = (w * 2.).min(250.);
        let end = center - self.clip * (self.sun.truncate() * reach).extend(0.);
        let squared = self.horizontal_squared * radius.x.powi(2)
            + self.vertical_squared * radius.z.powi(2);
        let span = Vec4::from_array(squared.to_array().map(f32::sqrt));
        let Some(rect) = self.cover(center.min(end) - span, center.max(end) + span) else { return };
        self.shadows[slot] = CloudShadow {
            center_strength: Vec3::from(v.position).extend(strength).to_array(),
            inverse_reach: radius.recip().extend(reach.recip()).to_array(),
            rect,
        };
        self.shadow_count = self.shadow_count.max(slot + 1);
    }

    fn cover(&mut self, lo: Vec4, hi: Vec4) -> Option<[f32; 4]> {
        if !lo.is_finite() || !hi.is_finite() || (lo.w <= 0. && hi.w > 0.) {
            self.rows.fill(u32::MAX);
            return None;
        }
        if hi.w <= 0. || hi.z < 0. || lo.z > hi.w {
            return None;
        }
        let lower = lo.xy();
        let upper = hi.xy();
        let scale = 0.5 * SIDE as f32;
        let min = (lower / lo.w).min(lower / hi.w).max(Vec2::NEG_ONE);
        let max = (upper / lo.w).max(upper / hi.w).min(Vec2::ONE);
        let a = (min + 1.) * scale - self.pad;
        let b = (max + 1.) * scale + self.pad;
        let start = a.floor().as_uvec2().min(UVec2::splat(SIDE));
        let end = b.ceil().as_uvec2().min(UVec2::splat(SIDE));
        if start.x >= end.x || start.y >= end.y {
            return None;
        }
        let bits = (u32::MAX << start.x) & (u32::MAX >> (SIDE - end.x));
        for row in &mut self.rows[start.y as usize..end.y as usize] {
            *row |= bits;
        }
        min.cmplt(max).all().then_some([min.x, min.y, max.x, max.y])
    }
}

const MAX_SHADOWS: usize = 24;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
struct CloudShadow {
    center_strength: [f32; 4],
    inverse_reach: [f32; 4],
    rect: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(super) struct VolumetricParams {
    pub sizes: [u32; 4],
    pub depth_edge: [f32; 4],
    pub rows: [u32; 32],
    inverse_clip: [[f32; 4]; 4],
    sun: [f32; 4],
    shadows: [CloudShadow; MAX_SHADOWS],
}

impl VolumetricParams {
    pub(super) fn new(
        full_size: (u32, u32),
        volume_size: (u32, u32),
        coverage: VolumeCoverage,
    ) -> Self {
        let inverse = if coverage.shadow_count == 0 { Mat4::IDENTITY } else { coverage.clip.inverse() };
        Self {
            sizes: [full_size.0, full_size.1, volume_size.0, volume_size.1],
            rows: coverage.rows,
            inverse_clip: inverse.to_cols_array_2d(),
            sun: coverage.sun.to_array(),
            shadows: coverage.shadows,
            depth_edge: [DEFAULT_DEPTH_EDGE_MIN, DEFAULT_DEPTH_EDGE_MAX, volume_stride(full_size) as f32, 0.0],
        }
    }
}

pub(super) struct VolumetricPipelines {
    pub plume: wgpu::RenderPipeline,
    pub soil: wgpu::RenderPipeline,
    pub column: wgpu::RenderPipeline,
    pub crown: wgpu::RenderPipeline,
    pub dust_front: wgpu::RenderPipeline,
    pub fireball: wgpu::RenderPipeline,
    pub volume_glow: wgpu::RenderPipeline,
}

pub(super) struct VolumetricTargets {
    pub full_size: (u32, u32),
    pub opaque_depth_format: wgpu::TextureFormat,
    pub opaque_depth: wgpu::Texture,
    pub uniform_buffer: wgpu::Buffer,
    #[cfg(test)]
    pub half_color: wgpu::Texture,
    pub half_color_view: wgpu::TextureView,
    pub half_depth_view: wgpu::TextureView,
    pub particle_view_bind_group: wgpu::BindGroup,
    pub downsample_bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    pub composite_bind_group: wgpu::BindGroup,
}

pub(super) struct VolumetricPass {
    enabled: bool,
    pipelines: VolumetricPipelines,
    downsample_pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    particle_view_layout: wgpu::BindGroupLayout,
    eddies: wgpu::TextureView,
    repeating: wgpu::Sampler,
    linear: wgpu::Sampler,
    nearest: wgpu::Sampler,
    downsample_layout: wgpu::BindGroupLayout,
    composite_layout: wgpu::BindGroupLayout,
    params_buffer: wgpu::Buffer,
    last_params: Option<VolumetricParams>,
    targets: Option<VolumetricTargets>,
    #[cfg(test)]
    target_allocations: usize,
    #[cfg(test)]
    bind_group_rebuilds: usize,
}

pub(super) struct VolumetricPipelineInputs<'a> {
    pub particle_pipeline_layout: &'a wgpu::PipelineLayout,
    pub particle_view_layout: &'a wgpu::BindGroupLayout,
    pub vertex_shader: &'a wgpu::ShaderModule,
    pub alpha_fragment_shader: &'a wgpu::ShaderModule,
    pub additive_fragment_shader: &'a wgpu::ShaderModule,
    pub billboard_layout: &'a wgpu::VertexBufferLayout<'a>,
    pub vertex_buffer_layout: &'a wgpu::VertexBufferLayout<'a>,
    pub surface_format: wgpu::TextureFormat,
    pub depth_format: wgpu::TextureFormat,
}

impl VolumetricPass {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inputs: VolumetricPipelineInputs<'_>,
    ) -> Self {
        // One immutable 128 KiB lattice for the main view and its reflections.
        // Four independent channels interpolate together in one hardware fetch.
        // This is material detail only. Never consume simulation randomness.
        use wgpu::util::DeviceExt;
        const SIDE: u32 = 32;
        let mut seed = 0x93a8_d5c1_u32;
        let lattice: Vec<u32> = (0..SIDE.pow(3)).map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed.to_le()
        }).collect();
        let eddies = device.create_texture_with_data(queue, &wgpu::TextureDescriptor {
            label: Some("Airborne material lattice"),
            size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: SIDE },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        }, wgpu::util::TextureDataOrder::LayerMajor, bytemuck::cast_slice(&lattice))
            .create_view(&Default::default());
        let repeating = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Trilinear airborne material"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let composite_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Volumetric Composite Shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("shaders/volumetric_composite.wgsl").into(),
            ),
        });

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: if binding == 3 { wgpu::ShaderStages::VERTEX_FRAGMENT } else { wgpu::ShaderStages::FRAGMENT },
            ty,
            count: None,
        };
        let depth_tex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let color_tex = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let uniform_entry = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };

        let downsample_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Volumetric Downsample Bind Group Layout"),
            entries: &[entry(2, depth_tex), entry(3, uniform_entry)],
        });
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Volumetric Composite Bind Group Layout"),
            entries: &[
                entry(0, color_tex),
                entry(1, depth_tex),
                entry(2, depth_tex),
                entry(3, uniform_entry),
                entry(4, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(5, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering)),
            ],
        });

        let downsample_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Volumetric Downsample Pipeline Layout"),
                bind_group_layouts: &[Some(&downsample_layout)],
                immediate_size: 0,
            });
        let composite_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Volumetric Composite Pipeline Layout"),
                bind_group_layouts: &[Some(&composite_layout)],
                immediate_size: 0,
            });

        let downsample_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Volumetric Depth Downsample Pipeline"),
            layout: Some(&downsample_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_covered"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_downsample_depth"),
                targets: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: VOLUMETRIC_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let premul_over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let straight_to_premul = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let additive_into_premul = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };

        // The scene keeps in its alpha how much of a surface is still in sight.
        // The finishing pass shades corners from depth, where smoke is missing,
        // and used to draw every hidden leaf and ledge on top of the cloud.
        let over_scene = wgpu::BlendState {
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, ..premul_over.alpha },
            ..premul_over
        };

        let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Volumetric Composite Pipeline"),
            layout: Some(&composite_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_covered"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_composite"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: inputs.surface_format,
                    blend: Some(over_scene),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: inputs.depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let make_volumetric_pipeline =
            |label, fs_module, vs, fs, blend| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(inputs.particle_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: inputs.vertex_shader,
                        entry_point: Some(vs),
                        buffers: &[
                            Some(inputs.billboard_layout.clone()),
                            Some(inputs.vertex_buffer_layout.clone()),
                        ],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: fs_module,
                        entry_point: Some(fs),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: VOLUMETRIC_COLOR_FORMAT,
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleStrip,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: VOLUMETRIC_DEPTH_FORMAT,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::LessEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState::default(),
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                })
            };

        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Sun through airborne material"),
            layout: Some(&downsample_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &composite_shader,
                entry_point: Some("vs_shadow"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_shadow"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: VOLUMETRIC_COLOR_FORMAT,
                    blend: Some(premul_over),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: VOLUMETRIC_DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        let pipelines = VolumetricPipelines {
            plume: make_volumetric_pipeline(
                "Volumetric Plume",
                inputs.alpha_fragment_shader,
                "vs_plume",
                "fs_plume",
                straight_to_premul,
            ),
            soil: make_volumetric_pipeline(
                "Volumetric Soil",
                inputs.alpha_fragment_shader,
                "vs_scatter",
                "fs_soil",
                straight_to_premul,
            ),
            column: make_volumetric_pipeline(
                "Volumetric Column",
                inputs.alpha_fragment_shader,
                "vs_cloud",
                "fs_column",
                straight_to_premul,
            ),
            crown: make_volumetric_pipeline(
                "Volumetric Crown",
                inputs.alpha_fragment_shader,
                "vs_cloud",
                "fs_crown",
                straight_to_premul,
            ),
            dust_front: make_volumetric_pipeline(
                "Volumetric DustFront",
                inputs.alpha_fragment_shader,
                "vs_cloud",
                "fs_dust_front",
                straight_to_premul,
            ),
            fireball: make_volumetric_pipeline(
                "Volumetric Fireball",
                inputs.additive_fragment_shader,
                "vs_fireball",
                "fs_fireball",
                premul_over,
            ),
            volume_glow: make_volumetric_pipeline(
                "Volumetric Glow",
                inputs.additive_fragment_shader,
                "vs_main",
                "fs_volume_glow",
                additive_into_premul,
            ),
        };

        let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Volumetric Composite Params"),
            size: std::mem::size_of::<VolumetricParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            enabled: true,
            pipelines,
            downsample_pipeline,
            shadow_pipeline,
            composite_pipeline,
            particle_view_layout: inputs.particle_view_layout.clone(),
            eddies,
            repeating,
            linear: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Volume reconstruction"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            nearest: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Volume depth gather"),
                ..Default::default()
            }),
            downsample_layout,
            composite_layout,
            params_buffer,
            last_params: None,
            targets: None,
            #[cfg(test)]
            target_allocations: 0,
            #[cfg(test)]
            bind_group_rebuilds: 0,
        }
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled
    }

    #[cfg(test)]
    pub(super) fn target_allocations(&self) -> usize {
        self.target_allocations
    }

    #[cfg(test)]
    pub(super) fn bind_group_rebuilds(&self) -> usize {
        self.bind_group_rebuilds
    }

    #[cfg(test)]
    pub(super) fn targets_half_color(&self) -> Option<&wgpu::Texture> {
        self.targets.as_ref().map(|t| &t.half_color)
    }

    pub(super) fn select_pipeline(
        &self,
        shader_type: ParticleShaderType,
        field: FieldShader,
        soil_cloud: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        match (shader_type, field) {
            (ParticleShaderType::Alpha, FieldShader::Plume { .. }) if soil_cloud => {
                Some(&self.pipelines.soil)
            }
            (ParticleShaderType::Alpha, FieldShader::Plume { .. }) => Some(&self.pipelines.plume),
            (ParticleShaderType::Alpha, FieldShader::Column) => Some(&self.pipelines.column),
            (ParticleShaderType::Alpha, FieldShader::Crown) => Some(&self.pipelines.crown),
            (ParticleShaderType::Alpha, FieldShader::DustFront) => {
                Some(&self.pipelines.dust_front)
            }
            (ParticleShaderType::Additive, FieldShader::Fireball) => {
                Some(&self.pipelines.fireball)
            }
            (ParticleShaderType::Additive, FieldShader::VolumeGlow) => {
                Some(&self.pipelines.volume_glow)
            }
            _ => None,
        }
    }

    fn make_depth_view(texture: &wgpu::Texture) -> wgpu::TextureView {
        texture.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        })
    }

    fn make_downsample_bind_group(
        &self,
        device: &wgpu::Device,
        opaque_depth_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Volumetric Downsample Bind Group"),
            layout: &self.downsample_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(opaque_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.params_buffer.as_entire_binding(),
                },
            ],
        })
    }

    fn make_composite_bind_group(
        &self,
        device: &wgpu::Device,
        half_color_view: &wgpu::TextureView,
        half_depth_view: &wgpu::TextureView,
        opaque_depth_view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Volumetric Composite Bind Group"),
            layout: &self.composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(half_color_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(half_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(opaque_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.linear),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.nearest),
                },
            ],
        })
    }

    pub(super) fn make_particle_view_bind_group(
        &self,
        device: &wgpu::Device,
        uniform_buffer: &wgpu::Buffer,
        depth: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Particle view, scene depth and material"),
            layout: &self.particle_view_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.eddies),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.repeating),
                },
            ],
        })
    }

    /// Ensure reduced-res color/depth targets and bind groups match `opaque_depth`.
    /// Steady-state same-size frames perform zero texture allocations and zero
    /// bind-group rebuilds.
    pub(super) fn ensure_targets(
        &mut self,
        device: &wgpu::Device,
        opaque_depth: &wgpu::Texture,
        uniform_buffer: &wgpu::Buffer,
    ) -> &VolumetricTargets {
        let full_size = (opaque_depth.width().max(1), opaque_depth.height().max(1));
        let opaque_depth_format = opaque_depth.format();
        let needs_alloc = self.targets.as_ref().is_none_or(|t| {
            t.full_size != full_size || t.opaque_depth_format != opaque_depth_format
        });

        if !needs_alloc {
            let depth_changed = self
                .targets
                .as_ref()
                .is_some_and(|t| &t.opaque_depth != opaque_depth);
            let uniform_changed = self
                .targets
                .as_ref()
                .is_some_and(|t| &t.uniform_buffer != uniform_buffer);
            if depth_changed || uniform_changed {
                let opaque_depth_view = Self::make_depth_view(opaque_depth);
                let (downsample_bg, composite_bg, particle_bg) = {
                    let t = self.targets.as_ref().expect("volumetric targets present");
                    let ds = depth_changed
                        .then(|| self.make_downsample_bind_group(device, &opaque_depth_view));
                    let cp = depth_changed.then(|| {
                        self.make_composite_bind_group(
                            device,
                            &t.half_color_view,
                            &t.half_depth_view,
                            &opaque_depth_view,
                        )
                    });
                    let pv = uniform_changed.then(|| {
                        self.make_particle_view_bind_group(
                            device,
                            uniform_buffer,
                            &t.half_depth_view,
                        )
                    });
                    (ds, cp, pv)
                };
                if let Some(t) = self.targets.as_mut() {
                    if let (Some(ds), Some(cp)) = (downsample_bg, composite_bg) {
                        t.opaque_depth = opaque_depth.clone();
                        t.downsample_bind_group = ds;
                        t.composite_bind_group = cp;
                        #[cfg(test)]
                        {
                            self.bind_group_rebuilds += 1;
                        }
                    }
                    if let Some(pv) = particle_bg {
                        t.uniform_buffer = uniform_buffer.clone();
                        t.particle_view_bind_group = pv;
                        #[cfg(test)]
                        {
                            self.bind_group_rebuilds += 1;
                        }
                    }
                }
            }
            return self.targets.as_ref().expect("volumetric targets present");
        }

        let volume_size = volume_resolution(full_size);
        let extent = wgpu::Extent3d {
            width: volume_size.0,
            height: volume_size.1,
            depth_or_array_layers: 1,
        };
        let half_color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Volumetric Half-Res Color"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VOLUMETRIC_COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let half_color_view = half_color.create_view(&wgpu::TextureViewDescriptor::default());

        let half_depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Volumetric Half-Res Depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: VOLUMETRIC_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let half_depth_view = Self::make_depth_view(&half_depth);
        let opaque_depth_view = Self::make_depth_view(opaque_depth);

        let particle_view_bind_group =
            self.make_particle_view_bind_group(device, uniform_buffer, &half_depth_view);
        let downsample_bind_group = self.make_downsample_bind_group(device, &opaque_depth_view);
        let composite_bind_group =
            self.make_composite_bind_group(device, &half_color_view, &half_depth_view, &opaque_depth_view);

        #[cfg(test)]
        {
            self.target_allocations += 1;
            self.bind_group_rebuilds += 1;
        }
        self.targets = Some(VolumetricTargets {
            full_size,
            opaque_depth_format,
            opaque_depth: opaque_depth.clone(),
            uniform_buffer: uniform_buffer.clone(),
            #[cfg(test)]
            half_color,
            half_color_view,
            shadow_bind_group: self.make_downsample_bind_group(device, &half_depth_view),
            half_depth_view,
            particle_view_bind_group,
            downsample_bind_group,
            composite_bind_group,
        });
        self.targets.as_ref().expect("volumetric targets created")
    }

    #[cfg(test)]
    pub(super) fn covered_tiles(&self) -> u32 {
        self.last_params.map_or(0, |params| params.rows.iter().map(|row| row.count_ones()).sum())
    }

    pub(super) fn write_params(&mut self, queue: &wgpu::Queue, params: VolumetricParams) {
        if self.last_params != Some(params) {
            queue.write_buffer(&self.params_buffer, 0, bytemuck::bytes_of(&params));
            self.last_params = Some(params);
        }
    }

    pub(super) fn record_depth_downsample(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        depth_clip: [u32; 4],
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let Some(targets) = self.targets.as_ref() else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Volumetric depth downsample"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &targets.half_depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes,
            multiview_mask: None,
        });
        pass.set_scissor_rect(depth_clip[0], depth_clip[1], depth_clip[2], depth_clip[3]);
        pass.set_pipeline(&self.downsample_pipeline);
        pass.set_bind_group(0, &targets.downsample_bind_group, &[]);
        pass.draw(0..6, 0..SIDE * SIDE);
    }

    pub(super) fn pass_attachments(
        &self,
    ) -> Option<(&wgpu::TextureView, &wgpu::TextureView, &wgpu::BindGroup)> {
        self.targets.as_ref().map(|t| {
            (
                &t.half_color_view,
                &t.half_depth_view,
                &t.particle_view_bind_group,
            )
        })
    }

    pub(super) fn shade_receivers(&self, pass: &mut wgpu::RenderPass<'_>, count: usize) {
        if count == 0 { return; }
        let targets = self.targets.as_ref().expect("volume targets");
        pass.set_pipeline(&self.shadow_pipeline);
        pass.set_bind_group(0, &targets.shadow_bind_group, &[]);
        pass.draw(0..6, 0..count as u32);
    }

    pub(super) fn composite(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(targets) = self.targets.as_ref() else {
            return;
        };
        pass.set_pipeline(&self.composite_pipeline);
        pass.set_bind_group(0, &targets.composite_bind_group, &[]);
        pass.draw(0..6, 0..SIDE * SIDE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_tiles_follow_the_camera_and_conservatively_cover_near_plane_crossings() {
        let camera = ParticleUniforms {
            view_matrix: Mat4::look_at_rh(Vec3::X * 5., Vec3::ZERO, Vec3::Y).to_cols_array_2d(),
            projection_matrix: Mat4::perspective_rh(1., 2., 0.1, 100.).to_cols_array_2d(),
            ..Default::default()
        };
        let mut coverage = VolumeCoverage::new(&camera, (1920, 1080));
        let mut v = ParticleVertex { position: [10., 0., 0.], ..Default::default() };
        coverage.include(&v, FieldShader::Column, false);
        assert_eq!(coverage.rows, [0; 32]);
        v.position = [0., 0., 0.];
        coverage.include(&v, FieldShader::Column, false);
        assert_ne!(coverage.rows[16] & (1 << 16), 0);
        assert_eq!(coverage.rows[0], 0);
        v.billboard = 0.;
        v.position = [5., 0., 0.];
        coverage.include(&v, FieldShader::DustFront, false);
        assert_eq!(coverage.rows, [u32::MAX; 32]);
    }

    #[test]
    fn gas_tiles_follow_flat_clouds_and_reset_between_bodies() {
        let camera = ParticleUniforms {
            view_matrix: Mat4::look_at_rh(Vec3::X * 5., Vec3::ZERO, Vec3::Z).to_cols_array_2d(),
            projection_matrix: Mat4::perspective_rh(1., 2., 0.1, 100.).to_cols_array_2d(),
            source_z_up: 1,
            ..Default::default()
        };
        let mut coverage = VolumeCoverage::new(&camera, (1280, 720));
        let sphere = coverage.ellipsoid_rows(Vec3::ZERO, Vec2::splat(1.));
        let sheet = coverage.ellipsoid_rows(Vec3::ZERO, Vec2::new(1., 0.05));
        assert_eq!(sphere[16], sheet[16]);
        assert_ne!(sheet[16] & (1 << 16), 0);
        assert!(sheet.iter().filter(|&&r| r != 0).count() < sphere.iter().filter(|&&r| r != 0).count());
        assert_eq!(coverage.ellipsoid_rows(Vec3::X * 5., Vec2::ONE), [u32::MAX; 32]);
        assert_eq!(coverage.ellipsoid_rows(Vec3::X * 10., Vec2::ONE), [0; 32]);
    }

    #[test]
    fn volumetric_composite_shader_validates() {
        let module = naga::front::wgsl::parse_str(include_str!("shaders/volumetric_composite.wgsl"))
            .expect("volumetric_composite.wgsl parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("volumetric_composite.wgsl validates");
        for entry in ["vs_covered", "fs_downsample_depth", "vs_shadow", "fs_shadow", "fs_composite"] {
            assert!(
                module.entry_points.iter().any(|e| e.name == entry),
                "missing entry point {entry}"
            );
        }
    }

    #[test]
    fn volume_resolution_uses_ceil_and_minimum_one() {
        assert_eq!(volume_resolution((3840, 2160)), (1280, 720));
        assert_eq!(volume_resolution((2161, 3842)), (721, 1281));
        assert_eq!(volume_resolution((3840, 1600)), (1920, 800));
        assert_eq!(volume_resolution((1921, 1081)), (961, 541));
        assert_eq!(volume_resolution((1, 1)), (1, 1));
        assert_eq!(volume_resolution((0, 0)), (1, 1));
    }

    #[test]
    fn volume_clip_covers_partial_footprints_and_depth_halo() {
        let size = (3841, 2161);
        let target = volume_resolution(size);
        assert_eq!(volume_clip([2, 4, 2, 2], size, target, 0), Some([0, 1, 2, 1]));
        assert_eq!(volume_clip([3840, 2160, 1, 1], size, target, 1), Some([1279, 719, 2, 2]));
    }

    #[test]
    fn volume_clip_clamps_and_pads_margin() {
        assert_eq!(
            volume_clip([10, 12, 100, 80], (256, 256), (128, 128), 0),
            Some([5, 6, 50, 40])
        );
        assert_eq!(
            volume_clip([1, 1, 10, 10], (65, 33), (33, 17), 1),
            Some([0, 0, 7, 7])
        );
        assert_eq!(volume_clip([300, 0, 10, 10], (256, 256), (128, 128), 0), None);
        assert_eq!(volume_clip([0, 0, 0, 10], (256, 256), (128, 128), 0), None);
    }

    #[test]
    fn volumetric_classification_keeps_classic_and_sharp_effects_full_res() {
        use ParticleShaderType::*;
        assert!(is_volumetric_field(Alpha, FieldShader::Plume { motion: 1.0, density: 1.0 }));
        assert!(is_volumetric_field(Alpha, FieldShader::Column));
        assert!(is_volumetric_field(Alpha, FieldShader::Crown));
        assert!(is_volumetric_field(Alpha, FieldShader::DustFront));
        assert!(is_volumetric_field(Additive, FieldShader::Fireball));
        assert!(is_volumetric_field(Additive, FieldShader::VolumeGlow));

        assert!(!is_volumetric_field(Alpha, FieldShader::Classic));
        assert!(!is_volumetric_field(Additive, FieldShader::Classic));
        assert!(!is_volumetric_field(AlphaTest, FieldShader::Classic));
        assert!(!is_volumetric_field(Multiply, FieldShader::Classic));
        assert!(!is_volumetric_field(Additive, FieldShader::Burst { motion: 1.0, density: 1.0 }));
        assert!(!is_volumetric_field(Additive, FieldShader::Spark { motion: 1.0, density: 1.0 }));
        assert!(!is_volumetric_field(Additive, FieldShader::Point { motion: 1.0, density: 1.0 }));
        assert!(!is_volumetric_field(Additive, FieldShader::Glow { motion: 1.0, density: 1.0 }));
        assert!(!is_volumetric_field(Additive, FieldShader::Trail));
        assert!(!is_volumetric_field(Alpha, FieldShader::Grit { motion: 1.0, density: 1.0 }));
        assert!(!is_volumetric_field(Alpha, FieldShader::Fragment { motion: 1.0, density: 1.0 }));
        assert!(!is_volumetric_field(AlphaTest, FieldShader::Cutout { motion: 1.0, density: 1.0 }));
    }

    #[test]
    fn volumetric_params_layout_matches_wgsl() {
        assert_eq!(std::mem::size_of::<VolumetricParams>(), 32 + 128 + 80 + 48 * MAX_SHADOWS);
        assert_eq!(std::mem::align_of::<VolumetricParams>(), 4);
    }
}
