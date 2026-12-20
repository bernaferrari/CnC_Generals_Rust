use super::*;
use glam::Mat4;
use std::sync::Arc;
use wgpu::util::DeviceExt;

use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{
    MAX_TEXTURE_STAGE_GROUPS, TEXTURES_PER_GROUP,
};

/// Vertex layout a W3D material pipeline is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VertexLayoutKind {
    Rigid,
    Skinned,
}

/// UV Texture Transform Uniform - GPU-side representation for texture coordinate transforms
/// Maps to WGSL UVTransformUniform struct in shaders
/// C++ Reference: w3dmtl.cpp lines 514-558 (texture mapper parameters)
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct UVTransformUniform {
    /// Mapper type ID (0=UV, 4=LinearOffset, 7=Grid, 8=Rotate, 9=SineLinearOffset, etc.)
    pub mapper_type: u32,
    /// Generic integer arguments for mapper-specific parameters
    pub mapper_args: [i32; 4],
    /// Float arguments for advanced mapper control
    pub mapper_float_args: [f32; 4],
    /// Current animation time in seconds
    pub animation_time: f32,
    /// Padding for alignment (256-bit boundary requirement for GPU uniforms)
    pub _pad: [f32; 3],
}

impl Default for UVTransformUniform {
    fn default() -> Self {
        Self {
            mapper_type: 0, // UV mapper (pass-through)
            mapper_args: [0, 0, 0, 0],
            mapper_float_args: [1.0, 1.0, 0.0, 0.0],
            animation_time: 0.0,
            _pad: [0.0, 0.0, 0.0],
        }
    }
}

const FLOAT_SIZE: wgpu::BufferAddress = std::mem::size_of::<f32>() as wgpu::BufferAddress;
const NORMAL_OFFSET: wgpu::BufferAddress = 3 * FLOAT_SIZE;
const UV0_OFFSET: wgpu::BufferAddress = 6 * FLOAT_SIZE;
const UV_STRIDE: wgpu::BufferAddress = 2 * FLOAT_SIZE;
const UV1_OFFSET: wgpu::BufferAddress = UV0_OFFSET + UV_STRIDE;
const UV2_OFFSET: wgpu::BufferAddress = UV1_OFFSET + UV_STRIDE;
const UV3_OFFSET: wgpu::BufferAddress = UV2_OFFSET + UV_STRIDE;
const REGULAR_VERTEX_STRIDE: wgpu::BufferAddress = 14 * FLOAT_SIZE;
const REGULAR_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 6] = [
    wgpu::VertexAttribute {
        offset: 0,
        shader_location: 0,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: NORMAL_OFFSET,
        shader_location: 1,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: UV0_OFFSET,
        shader_location: 2,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: UV1_OFFSET,
        shader_location: 3,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: UV2_OFFSET,
        shader_location: 4,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: UV3_OFFSET,
        shader_location: 5,
        format: wgpu::VertexFormat::Float32x2,
    },
];

const BONE_INDICES_OFFSET: wgpu::BufferAddress = UV0_OFFSET + UV_STRIDE * 4;
const BONE_WEIGHTS_OFFSET: wgpu::BufferAddress =
    BONE_INDICES_OFFSET + std::mem::size_of::<[u32; 4]>() as wgpu::BufferAddress;
const SKINNED_VERTEX_STRIDE: wgpu::BufferAddress = REGULAR_VERTEX_STRIDE
    + std::mem::size_of::<[u32; 4]>() as wgpu::BufferAddress
    + std::mem::size_of::<[f32; 4]>() as wgpu::BufferAddress;
const SKINNED_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 8] = [
    wgpu::VertexAttribute {
        offset: 0,
        shader_location: 0,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: NORMAL_OFFSET,
        shader_location: 1,
        format: wgpu::VertexFormat::Float32x3,
    },
    wgpu::VertexAttribute {
        offset: UV0_OFFSET,
        shader_location: 2,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: UV1_OFFSET,
        shader_location: 3,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: UV2_OFFSET,
        shader_location: 4,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: UV3_OFFSET,
        shader_location: 5,
        format: wgpu::VertexFormat::Float32x2,
    },
    wgpu::VertexAttribute {
        offset: BONE_INDICES_OFFSET,
        shader_location: 6,
        format: wgpu::VertexFormat::Uint32x4,
    },
    wgpu::VertexAttribute {
        offset: BONE_WEIGHTS_OFFSET,
        shader_location: 7,
        format: wgpu::VertexFormat::Float32x4,
    },
];

const REGULAR_VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: REGULAR_VERTEX_STRIDE,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &REGULAR_VERTEX_ATTRIBUTES,
};

const SKINNED_VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: SKINNED_VERTEX_STRIDE,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &SKINNED_VERTEX_ATTRIBUTES,
};

#[derive(Debug, Clone)]
pub struct ShaderApplyResources {
    pub pipeline: Arc<wgpu::RenderPipeline>,
    pub camera_buffer: Arc<wgpu::Buffer>,
    pub camera_bind_group: Arc<wgpu::BindGroup>,
    pub model_buffer: Arc<wgpu::Buffer>,
    pub model_bind_group: Arc<wgpu::BindGroup>,
    pub bone_buffer: Option<Arc<wgpu::Buffer>>,
    pub bone_bind_group: Option<Arc<wgpu::BindGroup>>,
    /// UV texture transform uniform buffer
    pub uv_transform_buffer: Arc<wgpu::Buffer>,
    /// UV texture transform bind group
    pub uv_transform_bind_group: Arc<wgpu::BindGroup>,
    pub texture_bind_groups: Vec<Arc<wgpu::BindGroup>>,
    pub texture_stage_mask: u32,
}

impl ShaderApplyResources {
    /// Update UV transform buffer with mapper data
    /// Call before apply_to_render_pass when a material with mappers is used
    pub fn update_uv_transform(
        &self,
        queue: &wgpu::Queue,
        mapper_type: u32,
        mapper_args: &[i32; 4],
        mapper_float_args: &[f32; 4],
        animation_time: f32,
    ) {
        let uv_transform = UVTransformUniform {
            mapper_type,
            mapper_args: *mapper_args,
            mapper_float_args: *mapper_float_args,
            animation_time,
            _pad: [0.0, 0.0, 0.0],
        };
        queue.write_buffer(
            &self.uv_transform_buffer,
            0,
            bytemuck::cast_slice(&[uv_transform]),
        );
    }

    pub fn apply_to_render_pass<'a>(&'a self, render_pass: &mut wgpu::RenderPass<'a>) {
        render_pass.set_pipeline(&self.pipeline);
        render_pass.set_bind_group(0, &*self.camera_bind_group, &[]);
        render_pass.set_bind_group(1, &*self.model_bind_group, &[]);
        // skinned.wgsl @group(2) is BoneUniform (4096) + UV. Non-skinned @group(2) is UV only.
        if let Some(ref bone_bind_group) = self.bone_bind_group {
            render_pass.set_bind_group(2, &**bone_bind_group, &[]);
        } else {
            render_pass.set_bind_group(2, &*self.uv_transform_bind_group, &[]);
        }
        let mut bind_group_index = 3;
        for texture_bind_group in &self.texture_bind_groups {
            render_pass.set_bind_group(bind_group_index, &**texture_bind_group, &[]);
            bind_group_index += 1;
        }
    }
}

impl ShaderClass {
    /// Prepare shader resources
    pub fn apply(
        &self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera_matrix: &Mat4,
        model_matrix: &Mat4,
        bone_matrices: Option<&[Mat4]>,
        texture: Option<&wgpu::TextureView>,
        sampler: Option<&wgpu::Sampler>,
    ) -> ShaderApplyResources {
        self.prepare_resources_with_topology(
            device,
            config,
            VertexLayoutKind::Rigid,
            1,
            wgpu::PrimitiveTopology::TriangleList,
            camera_matrix,
            model_matrix,
            bone_matrices,
            texture,
            sampler,
        )
    }

    pub fn apply_with_topology(
        &self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        camera_matrix: &Mat4,
        model_matrix: &Mat4,
        bone_matrices: Option<&[Mat4]>,
        texture: Option<&wgpu::TextureView>,
        sampler: Option<&wgpu::Sampler>,
        primitive_topology: wgpu::PrimitiveTopology,
    ) -> ShaderApplyResources {
        self.prepare_resources_with_topology(
            device,
            config,
            VertexLayoutKind::Rigid,
            1,
            primitive_topology,
            camera_matrix,
            model_matrix,
            bone_matrices,
            texture,
            sampler,
        )
    }

    pub fn prepare_resources(
        &self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        vertex_layout: VertexLayoutKind,
        sample_count: u32,
        camera_matrix: &Mat4,
        model_matrix: &Mat4,
        bone_matrices: Option<&[Mat4]>,
        texture: Option<&wgpu::TextureView>,
        sampler: Option<&wgpu::Sampler>,
    ) -> ShaderApplyResources {
        self.prepare_resources_with_topology(
            device,
            config,
            vertex_layout,
            sample_count,
            wgpu::PrimitiveTopology::TriangleList,
            camera_matrix,
            model_matrix,
            bone_matrices,
            texture,
            sampler,
        )
    }

    pub fn prepare_resources_with_topology(
        &self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        vertex_layout: VertexLayoutKind,
        sample_count: u32,
        primitive_topology: wgpu::PrimitiveTopology,
        camera_matrix: &Mat4,
        model_matrix: &Mat4,
        bone_matrices: Option<&[Mat4]>,
        texture: Option<&wgpu::TextureView>,
        sampler: Option<&wgpu::Sampler>,
    ) -> ShaderApplyResources {
        let pipeline = Arc::new(self.create_pipeline_with_topology(
            device,
            config,
            vertex_layout,
            sample_count,
            primitive_topology,
        ));

        let camera_uniform = *camera_matrix;
        let camera_buffer = Arc::new(device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("Camera Uniform Buffer"),
                contents: bytemuck::cast_slice(&[camera_uniform]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        ));

        let model_uniform = *model_matrix;
        let model_buffer = Arc::new(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Model Uniform Buffer"),
                contents: bytemuck::cast_slice(&[model_uniform]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            }),
        );

        // Create UV transform uniform buffer with default mapper settings
        let uv_transform = UVTransformUniform::default();
        let uv_transform_buffer = Arc::new(device.create_buffer_init(
            &wgpu::util::BufferInitDescriptor {
                label: Some("UV Transform Uniform Buffer"),
                contents: bytemuck::cast_slice(&[uv_transform]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            },
        ));

        let camera_bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Camera Bind Group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        }));

        let model_bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Model Bind Group"),
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: model_buffer.as_entire_binding(),
            }],
        }));

        let use_skinned_layout = matches!(vertex_layout, VertexLayoutKind::Skinned)
            || matches!(self.determine_shader_type(), ShaderType::Skinned);

        // Non-skinned: group 2 is UV only. Skinned: group 2 is bones (4096) + UV.
        // Never bind the 64-byte UV buffer as the skinned group-2 layout.
        let uv_transform_bind_group = if use_skinned_layout {
            let uv_only_layout =
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Skinned UV-only Layout (unused at draw)"),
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
            Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("UV Transform Bind Group"),
                layout: &uv_only_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uv_transform_buffer.as_entire_binding(),
                }],
            }))
        } else {
            Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("UV Transform Bind Group"),
                layout: &pipeline.get_bind_group_layout(2),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uv_transform_buffer.as_entire_binding(),
                }],
            }))
        };

        let (bone_buffer, bone_bind_group) = if use_skinned_layout {
            let identity_matrices =
                crate::rendering::wgpu_renderer::bone_palette::bone_palette_mats(
                    bone_matrices.unwrap_or(&[]),
                );
            let buffer = Arc::new(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Bone Storage Buffer"),
                    contents: bytemuck::cast_slice(&identity_matrices),
                    usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                }),
            );
            let bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Bone+UV Bind Group"),
                layout: &pipeline.get_bind_group_layout(2),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: uv_transform_buffer.as_entire_binding(),
                    },
                ],
            }));
            (Some(buffer), Some(bind_group))
        } else {
            (None, None)
        };

        let mut texture_bind_groups = Vec::new();
        if let (Some(tex_view), Some(tex_sampler)) = (texture, sampler) {
            // skinned.wgsl and opaque.wgsl both start textures at @group(3).
            let bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Texture Bind Group"),
                layout: &pipeline.get_bind_group_layout(3),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(tex_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(tex_sampler),
                    },
                ],
            }));
            texture_bind_groups.push(bind_group);
        }

        ShaderApplyResources {
            pipeline,
            camera_buffer,
            camera_bind_group,
            model_buffer,
            model_bind_group,
            bone_buffer,
            bone_bind_group,
            uv_transform_buffer,
            uv_transform_bind_group,
            texture_bind_groups,
            texture_stage_mask: 0,
        }
    }

    /// Create WGPU render pipeline from shader settings
    pub fn create_pipeline(
        &self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        vertex_layout: VertexLayoutKind,
        sample_count: u32,
    ) -> wgpu::RenderPipeline {
        self.create_pipeline_with_topology(
            device,
            config,
            vertex_layout,
            sample_count,
            wgpu::PrimitiveTopology::TriangleList,
        )
    }

    pub fn create_pipeline_with_topology(
        &self,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        vertex_layout: VertexLayoutKind,
        sample_count: u32,
        primitive_topology: wgpu::PrimitiveTopology,
    ) -> wgpu::RenderPipeline {
        // Load appropriate WGSL shader based on shader type
        let shader_source = match self.determine_shader_type() {
            ShaderType::Opaque => crate::rendering::shader_system::OPAQUE_MESH_SOURCE,
            ShaderType::Alpha => crate::rendering::shader_system::ALPHA_MESH_SOURCE,
            ShaderType::Additive => include_str!("../additive.wgsl"),
            ShaderType::Decal => include_str!("../decal.wgsl"),
            ShaderType::Line => include_str!("../line.wgsl"),
            ShaderType::Skinned => crate::rendering::shader_system::SKINNED_MESH_SOURCE,
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let use_skinned_layout = matches!(vertex_layout, VertexLayoutKind::Skinned)
            || matches!(self.determine_shader_type(), ShaderType::Skinned);

        // Configure blend state
        let blend_state = self.create_blend_state();

        // Configure depth stencil
        let depth_stencil = self.create_depth_stencil_state();

        // Create bind group layouts
        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Camera Bind Group Layout"),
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

        let model_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Model Bind Group Layout"),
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

        let mut bind_group_layouts = vec![&camera_bind_group_layout, &model_bind_group_layout];

        // skinned.wgsl @group(2): bones + uv_transform
        let bone_bind_group_layout = if use_skinned_layout {
            Some(
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Bone+UV Bind Group Layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                }),
            )
        } else {
            None
        };

        if let Some(ref bone_layout) = bone_bind_group_layout {
            bind_group_layouts.push(bone_layout);
        }

        let mut texture_group_layouts = Vec::new();
        for _group_index in 0..MAX_TEXTURE_STAGE_GROUPS {
            let mut entries = Vec::with_capacity(TEXTURES_PER_GROUP * 3);
            for i in 0..TEXTURES_PER_GROUP {
                let binding_base = (i * 3) as u32;
                entries.push(wgpu::BindGroupLayoutEntry {
                    binding: binding_base,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                });
                entries.push(wgpu::BindGroupLayoutEntry {
                    binding: binding_base + 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::Cube,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                });
                entries.push(wgpu::BindGroupLayoutEntry {
                    binding: binding_base + 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                });
            }
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("WW3D Texture Stage Layout"),
                entries: &entries,
            });
            texture_group_layouts.push(layout);
        }

        for layout in &texture_group_layouts {
            bind_group_layouts.push(layout);
        }

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Render Pipeline Layout"),
            bind_group_layouts: &bind_group_layouts
                .iter()
                .copied()
                .map(Some)
                .collect::<Vec<_>>(),
            immediate_size: 0,
        });

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Render Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(if use_skinned_layout {
                    SKINNED_VERTEX_LAYOUT
                } else {
                    REGULAR_VERTEX_LAYOUT
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(blend_state),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: primitive_topology,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: if self.get_cull_mode() == CullModeType::Enable {
                    Some(wgpu::Face::Back)
                } else {
                    None
                },
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            depth_stencil: Some(depth_stencil),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })
    }

    /// Determine shader type based on settings
    pub(super) fn determine_shader_type(&self) -> ShaderType {
        if self.is_skinned() {
            return ShaderType::Skinned;
        }

        // Check blend modes for transparency types
        if self.get_src_blend_func() == SrcBlendFuncType::SrcAlpha
            && self.get_dst_blend_func() == DstBlendFuncType::InvSrcAlpha
        {
            ShaderType::Alpha
        } else if self.get_src_blend_func() == SrcBlendFuncType::One
            && self.get_dst_blend_func() == DstBlendFuncType::One
        {
            ShaderType::Additive
        } else if self.get_depth_compare() == DepthCompareType::Always
            && self.get_depth_mask() == DepthMaskType::Disable
        {
            // Decal-like rendering (no depth testing/writing)
            ShaderType::Decal
        } else {
            ShaderType::Opaque
        }
    }

    /// Determine if this shader should use skinned mesh rendering
    pub fn is_skinned(&self) -> bool {
        self.get_npatch_enable() == NPatchType::Enable
    }

    /// Check if shader uses additive blending
    ///
    /// C++ Reference: sphereobj.cpp line 571
    /// bool is_additive = (SphereShader.Get_Dst_Blend_Func() == ShaderClass::DSTBLEND_ONE);
    ///
    /// Returns true if destination blend mode is ONE (additive blending)
    pub fn is_additive_blend(&self) -> bool {
        self.get_dst_blend_func() == DstBlendFuncType::One
    }

    /// Create blend state from shader settings
    fn create_blend_state(&self) -> wgpu::BlendState {
        let src_factor = self.src_blend_to_wgpu();
        let dst_factor = self.dst_blend_to_wgpu();

        wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            },
        }
    }

    /// Create depth stencil state from shader settings
    fn create_depth_stencil_state(&self) -> wgpu::DepthStencilState {
        wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(self.get_depth_mask() == DepthMaskType::Enable),
            depth_compare: Some(self.depth_compare_to_wgpu()),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }
    }

    /// Convert src blend to WGPU
    fn src_blend_to_wgpu(&self) -> wgpu::BlendFactor {
        match self.get_src_blend_func() {
            SrcBlendFuncType::Zero => wgpu::BlendFactor::Zero,
            SrcBlendFuncType::One => wgpu::BlendFactor::One,
            SrcBlendFuncType::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
            SrcBlendFuncType::InvSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
            _ => wgpu::BlendFactor::One,
        }
    }

    /// Convert dst blend to WGPU
    fn dst_blend_to_wgpu(&self) -> wgpu::BlendFactor {
        match self.get_dst_blend_func() {
            DstBlendFuncType::Zero => wgpu::BlendFactor::Zero,
            DstBlendFuncType::One => wgpu::BlendFactor::One,
            DstBlendFuncType::SrcColor => wgpu::BlendFactor::Src,
            DstBlendFuncType::InvSrcColor => wgpu::BlendFactor::OneMinusSrc,
            DstBlendFuncType::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
            DstBlendFuncType::InvSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
            _ => wgpu::BlendFactor::Zero,
        }
    }

    /// Convert depth compare to WGPU
    fn depth_compare_to_wgpu(&self) -> wgpu::CompareFunction {
        match self.get_depth_compare() {
            DepthCompareType::Never => wgpu::CompareFunction::Never,
            DepthCompareType::Less => wgpu::CompareFunction::Less,
            DepthCompareType::Equal => wgpu::CompareFunction::Equal,
            DepthCompareType::Lequal => wgpu::CompareFunction::LessEqual,
            DepthCompareType::Greater => wgpu::CompareFunction::Greater,
            DepthCompareType::Notequal => wgpu::CompareFunction::NotEqual,
            DepthCompareType::Gequal => wgpu::CompareFunction::GreaterEqual,
            DepthCompareType::Always => wgpu::CompareFunction::Always,
            _ => wgpu::CompareFunction::LessEqual,
        }
    }
}
