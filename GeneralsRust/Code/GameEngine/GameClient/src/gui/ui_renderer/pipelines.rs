//! WGPU shaders, layouts, pipelines, samplers, and geometry buffers for `UIRenderer`.

use bytemuck::{Pod, Zeroable};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation, BlendState,
    Buffer, BufferAddress, BufferBindingType, BufferDescriptor, BufferUsages, ColorTargetState,
    ColorWrites, Device, FilterMode, FragmentState, FrontFace, MipmapFilterMode, MultisampleState,
    PipelineLayout, PipelineLayoutDescriptor, PolygonMode, PrimitiveState, PrimitiveTopology,
    Queue, RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType,
    SamplerDescriptor, ShaderModule, ShaderModuleDescriptor, ShaderSource, ShaderStages,
    TextureFormat, TextureSampleType, TextureView, TextureViewDescriptor, TextureViewDimension,
    VertexAttribute, VertexBufferLayout, VertexFormat, VertexState, VertexStepMode,
};

use super::textures::create_rgba_texture;
use super::{UIBlendMode, UIVertex};

pub(super) const INITIAL_VERTEX_CAPACITY: usize = 65536;
pub(super) const INITIAL_INDEX_CAPACITY: usize = 98304; // 1.5x vertex count
pub(super) const INITIAL_INSTANCE_CAPACITY: usize = 16384;
pub(super) const MAX_UI_INDICES: usize = 1 << 21;

/// Instance data for batched rendering.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub(super) struct UIInstance {
    pub(super) transform: [[f32; 4]; 4], // 4x4 transformation matrix
    pub(super) color_modifier: [f32; 4], // rgba color modification
    pub(super) texture_rect: [f32; 4],   // texture coordinates (uvst)
}

/// Uniform data for global rendering parameters.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub(super) struct UIUniforms {
    pub(super) view_projection: [[f32; 4]; 4], // 4x4 view-projection matrix
    pub(super) screen_size: [f32; 2],          // screen width, height
    pub(super) time: f32,                      // current time for animations
    pub(super) _padding: f32,
}

/// Semantic tag for pipeline state deduplication during draw submission.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PipelineKind {
    Solid,
    Textured,
    TexturedAdditive,
    TexturedGrayscale,
}

/// Compiled WGPU pipelines owned by a `UIRenderer`.
pub(super) struct UiPipelines {
    solid: RenderPipeline,
    textured: RenderPipeline,
    textured_additive: RenderPipeline,
    textured_grayscale: RenderPipeline,
    #[allow(dead_code)]
    text: RenderPipeline,
}

impl UiPipelines {
    pub(super) fn select(
        &self,
        has_texture: bool,
        blend_mode: UIBlendMode,
    ) -> (&RenderPipeline, PipelineKind) {
        match (has_texture, blend_mode) {
            (true, UIBlendMode::Additive) => {
                (&self.textured_additive, PipelineKind::TexturedAdditive)
            }
            (true, UIBlendMode::Grayscale) => {
                (&self.textured_grayscale, PipelineKind::TexturedGrayscale)
            }
            (true, _) => (&self.textured, PipelineKind::Textured),
            (false, _) => (&self.solid, PipelineKind::Solid),
        }
    }
}

/// All WGPU resources created during `UIRenderer::new`.
pub(super) struct UiGpuResources {
    pub(super) pipelines: UiPipelines,
    pub(super) ui_shader: ShaderModule,
    pub(super) text_shader: ShaderModule,
    pub(super) uniform_bind_group_layout: BindGroupLayout,
    pub(super) texture_bind_group_layout: BindGroupLayout,
    pub(super) vertex_buffer: Buffer,
    pub(super) index_buffer: Buffer,
    pub(super) instance_buffer: Buffer,
    pub(super) uniform_buffer: Buffer,
    pub(super) uniform_bind_group: BindGroup,
    pub(super) default_texture: std::sync::Arc<TextureView>,
    pub(super) default_texture_bind_group: BindGroup,
    pub(super) linear_sampler: Sampler,
    pub(super) nearest_sampler: Sampler,
}

impl UiGpuResources {
    pub(super) fn new(device: &Device, queue: &Queue, format: TextureFormat) -> Self {
        let ui_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("UI Shader"),
            source: ShaderSource::Wgsl(include_str!("../shaders/ui.wgsl").into()),
        });
        let text_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Text Shader"),
            source: ShaderSource::Wgsl(include_str!("../shaders/text.wgsl").into()),
        });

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

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("UI Pipeline Layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let vertex_layout = ui_vertex_buffer_layout();
        let additive_blend = BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        };

        let pipelines = UiPipelines {
            solid: create_ui_pipeline(
                device,
                &pipeline_layout,
                &vertex_layout,
                "UI Solid Pipeline",
                &ui_shader,
                "fs_solid",
                format,
                BlendState::ALPHA_BLENDING,
            ),
            textured: create_ui_pipeline(
                device,
                &pipeline_layout,
                &vertex_layout,
                "UI Textured Pipeline",
                &ui_shader,
                "fs_textured",
                format,
                BlendState::ALPHA_BLENDING,
            ),
            textured_additive: create_ui_pipeline(
                device,
                &pipeline_layout,
                &vertex_layout,
                "UI Textured Additive Pipeline",
                &ui_shader,
                "fs_textured",
                format,
                additive_blend,
            ),
            textured_grayscale: create_ui_pipeline(
                device,
                &pipeline_layout,
                &vertex_layout,
                "UI Textured Grayscale Pipeline",
                &ui_shader,
                "fs_disabled",
                format,
                BlendState::ALPHA_BLENDING,
            ),
            text: create_ui_pipeline(
                device,
                &pipeline_layout,
                &vertex_layout,
                "UI Text Pipeline",
                &text_shader,
                "fs_main",
                format,
                BlendState::ALPHA_BLENDING,
            ),
        };

        let vertex_buffer = create_geometry_buffer(
            device,
            "UI Vertex Buffer",
            (std::mem::size_of::<UIVertex>() * INITIAL_VERTEX_CAPACITY) as u64,
            BufferUsages::VERTEX | BufferUsages::COPY_DST,
        );
        let index_buffer = create_geometry_buffer(
            device,
            "UI Index Buffer",
            (std::mem::size_of::<u32>() * INITIAL_INDEX_CAPACITY) as u64,
            BufferUsages::INDEX | BufferUsages::COPY_DST,
        );
        let instance_buffer = create_geometry_buffer(
            device,
            "UI Instance Buffer",
            (std::mem::size_of::<UIInstance>() * INITIAL_INSTANCE_CAPACITY) as u64,
            BufferUsages::VERTEX | BufferUsages::COPY_DST,
        );
        let uniform_buffer = create_geometry_buffer(
            device,
            "UI Uniform Buffer",
            std::mem::size_of::<UIUniforms>() as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );

        let uniform_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("UI Uniform Bind Group"),
            layout: &uniform_bind_group_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let default_texture_data = [255u8; 4];
        let default_tex = create_rgba_texture(
            device,
            queue,
            "UI Default Texture",
            1,
            1,
            &default_texture_data,
        );
        let default_texture =
            std::sync::Arc::new(default_tex.create_view(&TextureViewDescriptor::default()));

        let linear_sampler = create_sampler(
            device,
            "UI Linear Sampler",
            FilterMode::Linear,
            MipmapFilterMode::Linear,
        );
        let nearest_sampler = create_sampler(
            device,
            "UI Nearest Sampler",
            FilterMode::Nearest,
            MipmapFilterMode::Nearest,
        );

        let default_texture_bind_group = create_texture_bind_group(
            device,
            &texture_bind_group_layout,
            &default_texture,
            &linear_sampler,
            "UI Default Texture Bind Group",
        );

        Self {
            pipelines,
            ui_shader,
            text_shader,
            uniform_bind_group_layout,
            texture_bind_group_layout,
            vertex_buffer,
            index_buffer,
            instance_buffer,
            uniform_buffer,
            uniform_bind_group,
            default_texture,
            default_texture_bind_group,
            linear_sampler,
            nearest_sampler,
        }
    }
}

fn ui_vertex_buffer_layout() -> VertexBufferLayout<'static> {
    const ATTRIBUTES: [VertexAttribute; 3] = [
        VertexAttribute {
            format: VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0, // position
        },
        VertexAttribute {
            format: VertexFormat::Float32x2,
            offset: std::mem::size_of::<[f32; 3]>() as BufferAddress,
            shader_location: 1, // tex_coord
        },
        VertexAttribute {
            format: VertexFormat::Float32x4,
            offset: std::mem::size_of::<[f32; 5]>() as BufferAddress,
            shader_location: 2, // color
        },
    ];
    VertexBufferLayout {
        array_stride: std::mem::size_of::<UIVertex>() as BufferAddress,
        step_mode: VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }
}

#[allow(clippy::too_many_arguments)]
fn create_ui_pipeline(
    device: &Device,
    layout: &PipelineLayout,
    vertex_layout: &VertexBufferLayout<'_>,
    label: &str,
    shader: &ShaderModule,
    fragment_entry: &str,
    format: TextureFormat,
    blend: BlendState,
) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[Some(vertex_layout.clone())],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some(fragment_entry),
            targets: &[Some(ColorTargetState {
                format,
                blend: Some(blend),
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: FrontFace::Ccw,
            cull_mode: None,
            polygon_mode: PolygonMode::Fill,
            unclipped_depth: false,
            conservative: false,
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_geometry_buffer(device: &Device, label: &str, size: u64, usage: BufferUsages) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: false,
    })
}

fn create_sampler(
    device: &Device,
    label: &str,
    filter: FilterMode,
    mipmap_filter: MipmapFilterMode,
) -> Sampler {
    device.create_sampler(&SamplerDescriptor {
        label: Some(label),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter,
        ..Default::default()
    })
}

pub(super) fn create_texture_bind_group(
    device: &Device,
    layout: &BindGroupLayout,
    texture_view: &TextureView,
    sampler: &Sampler,
    label: &str,
) -> BindGroup {
    device.create_bind_group(&BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(texture_view),
            },
            BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn grow_geometry_buffer(
    device: &Device,
    buffer: &mut Buffer,
    capacity: &mut usize,
    required: usize,
    max_capacity: usize,
    elem_size: usize,
    label: &str,
    usage: BufferUsages,
) {
    if required <= *capacity {
        return;
    }
    let new_capacity = required
        .next_power_of_two()
        .max(*capacity * 2)
        .min(max_capacity);
    *buffer = create_geometry_buffer(device, label, (elem_size * new_capacity) as u64, usage);
    *capacity = new_capacity;
}
