//! Render pipeline construction, shared descriptor builders, and dispatch tables.

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use super::decal_mesh::{DecalVertex, SHADOW_ADDITIVE_DECAL_TYPE, SHADOW_DECAL_TYPE};
use super::{
    FieldShader, PARTICLE_ALPHA_SHADER, ParticleShaderType, ParticleVertex,
    particle_multiply_color_blend, volumetric_pass,
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BillboardVertex {
    position: [f32; 2],
    tex_coord: [f32; 2],
}

/// Shared descriptor context for all particle, decal, and heat-haze pipelines.
struct PipelineContext<'a> {
    device: &'a wgpu::Device,
    layout: &'a wgpu::PipelineLayout,
    surface_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
}

struct PipelineSpec<'a> {
    label: &'a str,
    vs: &'a wgpu::ShaderModule,
    vs_entry: &'a str,
    buffers: &'a [Option<wgpu::VertexBufferLayout<'a>>],
    fs: &'a wgpu::ShaderModule,
    fs_entry: &'a str,
    blend: Option<wgpu::BlendState>,
    topology: wgpu::PrimitiveTopology,
    depth_write: bool,
}

impl PipelineContext<'_> {
    fn create(&self, spec: PipelineSpec<'_>) -> wgpu::RenderPipeline {
        self.device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(spec.label),
                layout: Some(self.layout),
                vertex: wgpu::VertexState {
                    module: spec.vs,
                    entry_point: Some(spec.vs_entry),
                    buffers: spec.buffers,
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: spec.fs,
                    entry_point: Some(spec.fs_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.surface_format,
                        blend: spec.blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: spec.topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: self.depth_format,
                    depth_write_enabled: Some(spec.depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
    }
}

/// GPU resources produced while building [`ParticlePipelines`].
pub(super) struct PipelineResources {
    pub(super) pipelines: ParticlePipelines,
    pub(super) texture_bind_group_layout: wgpu::BindGroupLayout,
    pub(super) billboard_buffer: wgpu::Buffer,
    pub(super) volumetric: volumetric_pass::VolumetricPass,
}

/// All full-resolution particle, decal, and heat-haze pipelines.
pub(super) struct ParticlePipelines {
    // Luminous / additive family
    additive: wgpu::RenderPipeline,
    field: wgpu::RenderPipeline,
    flame: wgpu::RenderPipeline,
    burst: wgpu::RenderPipeline,
    fireball: wgpu::RenderPipeline,
    ripple: wgpu::RenderPipeline,
    glow: wgpu::RenderPipeline,
    spark: wgpu::RenderPipeline,
    wave: wgpu::RenderPipeline,
    combustion: wgpu::RenderPipeline,
    signal: wgpu::RenderPipeline,
    beacon: wgpu::RenderPipeline,
    point: wgpu::RenderPipeline,
    trail_additive: wgpu::RenderPipeline,
    volume_glow: wgpu::RenderPipeline,
    radiance: wgpu::RenderPipeline,

    // Straight-alpha / soft family
    alpha: wgpu::RenderPipeline,
    plume: wgpu::RenderPipeline,
    dust_front: wgpu::RenderPipeline,
    crown: wgpu::RenderPipeline,
    column: wgpu::RenderPipeline,
    grit: wgpu::RenderPipeline,
    grain: wgpu::RenderPipeline,
    soil: wgpu::RenderPipeline,
    spray: wgpu::RenderPipeline,
    frost: wgpu::RenderPipeline,
    oil: wgpu::RenderPipeline,
    fragment: wgpu::RenderPipeline,
    puff: wgpu::RenderPipeline,
    trail_alpha: wgpu::RenderPipeline,
    foam: wgpu::RenderPipeline,

    // Alpha-test / cutout (depth-writing and read-only depth variants)
    cutout: wgpu::RenderPipeline,
    alpha_test: wgpu::RenderPipeline,
    read_only_alpha_test: wgpu::RenderPipeline,
    read_only_cutout: wgpu::RenderPipeline,

    // Multiply / soot family
    soot: wgpu::RenderPipeline,
    multiply: wgpu::RenderPipeline,

    // Decals & heat haze
    decal: wgpu::RenderPipeline,
    decal_modulate: wgpu::RenderPipeline,
    decal_additive: wgpu::RenderPipeline,
    heat_haze: wgpu::RenderPipeline,
    heat_detail: wgpu::RenderPipeline,
}

fn create_uniform_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Particle Uniform Bind Group Layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn create_texture_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Particle Texture Bind Group Layout"),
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
    })
}

fn build_billboard_buffer(device: &wgpu::Device) -> wgpu::Buffer {
    // Circumscribe the shader's support with a triangle strip. The
    // corners outside it contribute exactly zero, even at peak curl.
    let vertex = |[x, y]: [f32; 2]| BillboardVertex {
        position: [x, y],
        tex_coord: [x + 0.5, 0.5 - y],
    };
    let mut billboard_vertices = vec![
        vertex([-0.5, -0.5]),
        vertex([0.5, -0.5]),
        vertex([-0.5, 0.5]),
        vertex([0.5, 0.5]),
    ];
    // Circumscribed octagon for every rounded field, including soil.
    let inset = 0.21;
    billboard_vertices.extend([
        [-inset, -0.5], [inset, -0.5],
        [-0.5, -inset], [0.5, -inset],
        [-0.5, inset], [0.5, inset],
        [-inset, 0.5], [inset, 0.5],
    ].map(vertex));
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Billboard Vertex Buffer"),
        contents: bytemuck::cast_slice(&billboard_vertices),
        usage: wgpu::BufferUsages::VERTEX,
    })
}

const PARTICLE_INSTANCE_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: std::mem::offset_of!(ParticleVertex, position) as u64,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: std::mem::offset_of!(ParticleVertex, size) as u64,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: std::mem::offset_of!(ParticleVertex, color) as u64,
        shader_location: 2,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: std::mem::offset_of!(ParticleVertex, uv_rect) as u64,
        shader_location: 3,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: std::mem::offset_of!(ParticleVertex, rotation) as u64,
        shader_location: 4,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: std::mem::offset_of!(ParticleVertex, alpha) as u64,
        shader_location: 5,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: std::mem::offset_of!(ParticleVertex, billboard) as u64,
        shader_location: 8,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: std::mem::offset_of!(ParticleVertex, contact_plane) as u64,
        shader_location: 9,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: std::mem::offset_of!(ParticleVertex, ceiling_plane) as u64,
        shader_location: 10,
    },
];

const BILLBOARD_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 0,
        shader_location: 6,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 8,
        shader_location: 7,
    },
];

const DECAL_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: std::mem::offset_of!(DecalVertex, position) as u64,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x4,
        offset: std::mem::offset_of!(DecalVertex, color) as u64,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: std::mem::offset_of!(DecalVertex, uv) as u64,
        shader_location: 2,
    },
];

const HEAT_HAZE_ATTRIBUTES: &[wgpu::VertexAttribute] = &[
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 12,
        shader_location: 1,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: 20,
        shader_location: 2,
    },
];

fn add_blend(src_factor: wgpu::BlendFactor, dst_factor: wgpu::BlendFactor) -> wgpu::BlendComponent {
    wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation: wgpu::BlendOperation::Add,
    }
}

impl ParticlePipelines {
    pub(super) fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> PipelineResources {
        let uniform_bind_group_layout = create_uniform_bind_group_layout(device);
        let texture_bind_group_layout = create_texture_bind_group_layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Particle Pipeline Layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let vertex_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Vertex Shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../../shaders/surface_lights.wgsl"),
                    include_str!("../shaders/particle_view.wgsl"),
                    "\n",
                    include_str!("../shaders/particle_vertex.wgsl"),
                )
                .into(),
            ),
        });
        let additive_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Additive Fragment Shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../shaders/particle_contact.wgsl"),
                    "\n",
                    include_str!("../shaders/particle_volume.wgsl"),
                    include_str!("../shaders/particle_additive.wgsl"),
                )
                .into(),
            ),
        });
        let alpha_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Alpha Fragment Shader"),
            source: wgpu::ShaderSource::Wgsl(PARTICLE_ALPHA_SHADER.into()),
        });
        let alpha_test_fragment_shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Particle Alpha Test Fragment Shader"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("../shaders/particle_alpha_test.wgsl").into(),
                ),
            });
        let multiply_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Multiply Fragment Shader"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../../shaders/surface_lights.wgsl"),
                    include_str!("../shaders/particle_view.wgsl"),
                    "\n",
                    include_str!("../shaders/particle_multiply.wgsl"),
                )
                .into(),
            ),
        });
        let decal_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Decal Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/decal.wgsl").into()),
        });
        let heat_haze_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Heat Haze Shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("../shaders/particle_heat_haze.wgsl").into(),
            ),
        });

        let vertex_buffer_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ParticleVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: PARTICLE_INSTANCE_ATTRIBUTES,
        };
        let billboard_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BillboardVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: BILLBOARD_ATTRIBUTES,
        };
        let billboard_buffer = build_billboard_buffer(device);

        let volumetric = volumetric_pass::VolumetricPass::new(
            device, queue,
            volumetric_pass::VolumetricPipelineInputs {
                particle_pipeline_layout: &pipeline_layout,
                particle_view_layout: &uniform_bind_group_layout,
                vertex_shader: &vertex_shader,
                alpha_fragment_shader: &alpha_fragment_shader,
                additive_fragment_shader: &additive_fragment_shader,
                billboard_layout: &billboard_layout,
                vertex_buffer_layout: &vertex_buffer_layout,
                surface_format,
                depth_format,
            },
        );

        let particle_buffers = [Some(billboard_layout), Some(vertex_buffer_layout)];
        let decal_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<DecalVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: DECAL_ATTRIBUTES,
        })];
        let heat_haze_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<crate::effects::heat_haze::HeatHazeGpuVertex>()
                as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: HEAT_HAZE_ATTRIBUTES,
        })];

        let ctx = PipelineContext {
            device,
            layout: &pipeline_layout,
            surface_format,
            depth_format,
        };

        use wgpu::BlendFactor::{One, OneMinusDst, OneMinusSrcAlpha, SrcAlpha, Zero};
        use wgpu::PrimitiveTopology::{TriangleList, TriangleStrip};

        // Particles never write depth so overlapping translucent layers remain blend-ordered.
        let luminous = |label, vs_entry, fs_entry, color| {
            let blend = Some(wgpu::BlendState {
                color,
                alpha: add_blend(One, One),
            });
            ctx.create(PipelineSpec {
                label,
                vs: &vertex_shader,
                vs_entry,
                buffers: &particle_buffers,
                fs: &additive_fragment_shader,
                fs_entry,
                blend,
                topology: TriangleStrip,
                depth_write: false,
            })
        };
        let additive = |label, vs, fs| luminous(label, vs, fs, add_blend(SrcAlpha, One));
        let screen = |label, vs, fs| luminous(label, vs, fs, add_blend(OneMinusDst, One));
        let alpha = |label, vs_entry, fs_entry| {
            ctx.create(PipelineSpec {
                label,
                vs: &vertex_shader,
                vs_entry,
                buffers: &particle_buffers,
                fs: &alpha_fragment_shader,
                fs_entry,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                topology: TriangleStrip,
                depth_write: false,
            })
        };
        let alpha_test = |vs_entry, fs_entry, depth_write| {
            ctx.create(PipelineSpec {
                label: "Particle Alpha Test Pipeline",
                vs: &vertex_shader,
                vs_entry,
                buffers: &particle_buffers,
                fs: &alpha_test_fragment_shader,
                fs_entry,
                blend: None,
                topology: TriangleStrip,
                depth_write,
            })
        };
        let multiply = |vs_entry, fs_entry| {
            let blend = Some(wgpu::BlendState {
                color: particle_multiply_color_blend(),
                alpha: wgpu::BlendComponent::OVER,
            });
            ctx.create(PipelineSpec {
                label: "Particle Multiply Pipeline",
                vs: &vertex_shader,
                vs_entry,
                buffers: &particle_buffers,
                fs: &multiply_fragment_shader,
                fs_entry,
                blend,
                topology: TriangleStrip,
                depth_write: false,
            })
        };
        let heat = |fs_entry| {
            ctx.create(PipelineSpec {
                label: "Heat Haze Pipeline",
                vs: &heat_haze_shader,
                vs_entry: "vs_main",
                buffers: &heat_haze_buffers,
                fs: &heat_haze_shader,
                fs_entry,
                // Bent air is still the same scene. Its alpha says how much
                // of the surface smoke has left in sight, so keep that.
                blend: Some(wgpu::BlendState {
                    alpha: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::Zero,
                        dst_factor: wgpu::BlendFactor::One,
                        operation: wgpu::BlendOperation::Add,
                    },
                    ..wgpu::BlendState::ALPHA_BLENDING
                }),
                topology: TriangleList,
                depth_write: false,
            })
        };
        let decal = |label, blend| {
            ctx.create(PipelineSpec {
                label,
                vs: &decal_shader,
                vs_entry: "vs_main",
                buffers: &decal_buffers,
                fs: &decal_shader,
                fs_entry: "fs_main",
                blend: Some(blend),
                topology: TriangleList,
                depth_write: false,
            })
        };

        let pipelines = Self {
            // Fireballs also absorb background light so their hot folds remain
            // visible over bright snow. Small bursts use the same premultiplied coverage.
            additive: additive("Particle Additive Pipeline", "vs_main", "fs_main"),
            fireball: luminous(
                "Fireball",
                "vs_fireball",
                "fs_fireball",
                add_blend(One, OneMinusSrcAlpha),
            ),
            burst: luminous(
                "Impact burst",
                "vs_burst",
                "fs_burst",
                add_blend(One, OneMinusSrcAlpha),
            ),
            flame: screen("Flame", "vs_flame", "fs_flame"),
            ripple: additive("Ripple", "vs_field", "fs_ripple"),
            radiance: additive("Ground radiance", "vs_radiance", "fs_radiance"),
            field: additive("Ground field", "vs_field", "fs_field"),
            glow: additive("Glow", "vs_field", "fs_glow"),
            spark: additive("Spark", "vs_field", "fs_spark"),
            wave: additive("Wave", "vs_field", "fs_wave"),
            combustion: screen("Combustion", "vs_field", "fs_combustion"),
            signal: additive("Signal", "vs_field", "fs_signal"),
            point: additive("Point", "vs_point", "fs_point"),
            beacon: additive("Beacon", "vs_field", "fs_beacon"),
            trail_additive: additive("Emissive trail", "vs_hot_trail", "fs_trail"),
            volume_glow: additive("Volume glow", "vs_main", "fs_volume_glow"),

            alpha: alpha("Particle Alpha Pipeline", "vs_main", "fs_main"),
            column: alpha("Column", "vs_cloud", "fs_column"),
            crown: alpha("Crown", "vs_cloud", "fs_crown"),
            dust_front: alpha("DustFront", "vs_cloud", "fs_dust_front"),
            plume: alpha("Plume", "vs_plume", "fs_plume"),
            soil: alpha("Suspended soil", "vs_scatter", "fs_soil"),
            grain: alpha("Soil grains", "vs_scatter", "fs_grain"),
            grit: alpha("Grit", "vs_scatter", "fs_grit"),
            spray: alpha("Spray", "vs_soft", "fs_spray"),
            frost: alpha("Frost", "vs_soft", "fs_frost"),
            oil: alpha("Oil", "vs_soft", "fs_oil"),
            fragment: alpha("Fragment", "vs_soft", "fs_fragment"),
            puff: alpha("Puff", "vs_puff", "fs_puff"),
            trail_alpha: alpha("Smoke trail", "vs_trail", "fs_trail"),
            foam: alpha("Foam", "vs_soft", "fs_foam"),

            alpha_test: alpha_test("vs_main", "fs_main", true),
            cutout: alpha_test("vs_soft", "fs_cutout", true),
            // Debris shares the soft particle pass with smoke. Its sampled depth
            // attachment must remain read-only for every pipeline in that pass.
            read_only_alpha_test: alpha_test("vs_main", "fs_main", false),
            read_only_cutout: alpha_test("vs_soft", "fs_cutout", false),

            multiply: multiply("vs_main", "fs_main"),
            soot: multiply("vs_soft", "fs_soot"),

            heat_haze: heat("fs_main"),
            heat_detail: heat("fs_detail"),

            decal: decal("Decal Pipeline", wgpu::BlendState::ALPHA_BLENDING),
            decal_modulate: decal(
                "Decal Modulate Pipeline",
                wgpu::BlendState {
                    color: particle_multiply_color_blend(),
                    alpha: add_blend(Zero, One),
                },
            ),
            // WW3D SC_ADDITIVE uses ONE/ONE. Shadow.h supplies the opacity-scaled
            // packed diffuse components.
            decal_additive: decal(
                "Decal Additive Pipeline",
                wgpu::BlendState {
                    color: add_blend(One, One),
                    alpha: add_blend(One, One),
                },
            ),
        };

        PipelineResources {
            pipelines,
            texture_bind_group_layout,
            billboard_buffer,
            volumetric,
        }
    }

    pub(super) fn point(&self) -> &wgpu::RenderPipeline {
        &self.point
    }

    pub(super) fn select_full_res(
        &self,
        shader_type: ParticleShaderType,
        field: FieldShader,
        soil_cloud: bool,
        solid_grains: bool,
        has_depth: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        let pipeline = match shader_type {
            ParticleShaderType::Invalid => return None,
            ParticleShaderType::Additive => match field {
                FieldShader::Point { .. } => &self.point,
                FieldShader::Beacon { .. } => &self.beacon,
                FieldShader::Trail => &self.trail_additive,
                FieldShader::VolumeGlow => &self.volume_glow,
                FieldShader::Glow { .. } => &self.glow,
                FieldShader::Spark { .. } => &self.spark,
                FieldShader::Wave { .. } => &self.wave,
                FieldShader::Combustion { .. } => &self.combustion,
                FieldShader::Signal { .. } => &self.signal,
                FieldShader::Fireball => &self.fireball,
                FieldShader::Burst { .. } => &self.burst,
                FieldShader::Flame { .. } => &self.flame,
                FieldShader::Ripple { .. } => &self.ripple,
                FieldShader::Mist { .. } => &self.field,
                FieldShader::Radiance { .. } => &self.radiance,
                _ => &self.additive,
            },
            ParticleShaderType::Alpha => match field {
                FieldShader::Trail => &self.trail_alpha,
                FieldShader::Column => &self.column,
                FieldShader::Crown => &self.crown,
                FieldShader::DustFront => &self.dust_front,
                FieldShader::Plume { .. } if soil_cloud => &self.soil,
                FieldShader::Plume { .. } => &self.plume,
                FieldShader::Grit { .. } if solid_grains => &self.grain,
                FieldShader::Grit { .. } => &self.grit,
                FieldShader::Puff { .. } => &self.puff,
                FieldShader::Spray { .. } => &self.spray,
                FieldShader::Frost { .. } => &self.frost,
                FieldShader::Oil { .. } => &self.oil,
                FieldShader::Fragment { .. } => &self.fragment,
                FieldShader::Foam { .. } => &self.foam,
                _ => &self.alpha,
            },
            ParticleShaderType::AlphaTest => match (has_depth, field) {
                (_, FieldShader::Grit { .. }) if solid_grains => &self.grain,
                (true, FieldShader::Cutout { .. }) => &self.read_only_cutout,
                (true, _) => &self.read_only_alpha_test,
                (false, FieldShader::Cutout { .. }) => &self.cutout,
                (false, _) => &self.alpha_test,
            },
            ParticleShaderType::Multiply => match field {
                FieldShader::Soot { .. } => &self.soot,
                _ => &self.multiply,
            },
        };
        Some(pipeline)
    }

    pub(super) fn select_decal(&self, shadow_type: u32) -> &wgpu::RenderPipeline {
        if shadow_type == SHADOW_ADDITIVE_DECAL_TYPE {
            &self.decal_additive
        } else if shadow_type == SHADOW_DECAL_TYPE {
            &self.decal_modulate
        } else {
            &self.decal
        }
    }

    pub(super) fn select_heat_haze(&self, enhanced: bool) -> &wgpu::RenderPipeline {
        if enhanced {
            &self.heat_detail
        } else {
            &self.heat_haze
        }
    }
}
