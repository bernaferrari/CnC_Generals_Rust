//! Helpers to build and cache bind groups for camera/model/bones/textures
use crate::core::error::Result;
use crate::material_system::MaterialPassClass;
use crate::render_object_system::{FogSettings, RenderInfoClass};
use crate::rendering::frame_uniform_arena::{FrameUniformArena, FrameUniformSlice};
use crate::rendering::lighting_system::{LightClass, LightEnvironmentClass, LightType};
use crate::rendering::shadow_system::live_cascade_shadow::LiveCascadeShadowMap;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use ww3d_gpu::device::GpuDevice;

#[derive(Debug, Clone)]
pub struct CameraBinds {
    pub buffer: Arc<wgpu::Buffer>,
    pub bind_group: Arc<wgpu::BindGroup>,
}

#[derive(Debug, Clone)]
pub struct ModelBinds {
    pub model_buffer: Arc<wgpu::Buffer>,
    pub lighting_buffer: Arc<wgpu::Buffer>,
    pub bind_group: Arc<wgpu::BindGroup>,
    /// Dynamic offsets of the model and lighting uniforms in their arena pages.
    pub offsets: [u32; 2],
}

/// Model bind groups shared across draws (renderer plan R5): one per
/// (pipeline, model arena page, lighting arena page); each draw only
/// changes the dynamic offsets.
pub type ModelGroupCache = std::collections::HashMap<(usize, usize, usize, usize), CachedModelGroup>;

/// Weak page owners prevent their allocation addresses being reused while a
/// cached bind group still names them, without extending arena lifetimes.
pub struct CachedModelGroup {
    model_page: std::sync::Weak<wgpu::Buffer>,
    lighting_page: std::sync::Weak<wgpu::Buffer>,
    extra_page: Option<std::sync::Weak<wgpu::Buffer>>,
    bind_group: Arc<wgpu::BindGroup>,
}

impl CachedModelGroup {
    pub(crate) fn pages_alive(&self) -> bool {
        self.model_page.strong_count() != 0
            && self.lighting_page.strong_count() != 0
            && self.extra_page.as_ref().is_none_or(|p| p.strong_count() != 0)
    }
}

/// Single-buffer dynamic uniform bind groups shared across draws & frames (R5):
/// one per `(pipeline, slot, arena_page)` for Camera (group 0) and rigid UV
/// transform (group 2); each draw only updates the dynamic offset.
pub type SingleDynamicGroupCache =
    std::collections::HashMap<(usize, u32, usize), CachedSingleDynamicGroup>;

pub struct CachedSingleDynamicGroup {
    page: std::sync::Weak<wgpu::Buffer>,
    bind_group: Arc<wgpu::BindGroup>,
}

impl CachedSingleDynamicGroup {
    pub(crate) fn page_alive(&self) -> bool {
        self.page.strong_count() != 0
    }
}

#[derive(Debug, Clone)]
pub struct DynamicUniformBind {
    pub buffer: Arc<wgpu::Buffer>,
    pub bind_group: Arc<wgpu::BindGroup>,
    pub offset: u32,
    pub created: bool,
}

#[derive(Debug, Clone)]
pub struct BonesBinds {
    pub buffer: Arc<wgpu::Buffer>,
    pub bind_group: Arc<wgpu::BindGroup>,
}

#[derive(Debug, Clone)]
pub struct TextureBinds {
    pub bind_group: Arc<wgpu::BindGroup>,
}

#[derive(Debug, Clone)]
pub struct ColorBinds {
    pub bind_group: Arc<wgpu::BindGroup>,
}

#[derive(Debug, Clone)]
pub struct UVTransformBinds {
    pub buffer: Arc<wgpu::Buffer>,
    pub bind_group: Arc<wgpu::BindGroup>,
}

#[derive(Debug, Clone)]
pub struct SkinnedGroup2Binds {
    pub bones_buffer: Arc<wgpu::Buffer>,
    pub uv_transform_buffer: Arc<wgpu::Buffer>,
    pub bind_group: Arc<wgpu::BindGroup>,
    pub offset: u32,
    pub created: bool,
}

pub struct WgpuMaterialBinds;

const MAX_LIGHTS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CameraUniform {
    view_proj: Mat4,
    view: Mat4,
    projection: Mat4,
    eye_position: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ModelUniform {
    model: Mat4,
    normal_matrix: Mat4,
    texture_stage_mask: [u32; 4],
    texture_stage_uv_map: [u32; 4],
    material_diffuse: [f32; 4],
    material_specular: [f32; 4],
    material_emissive: [f32; 4],
    material_overrides: [f32; 4],
    // Fog-of-war visibility fields (Week 7 rendering integration)
    visibility_alpha: f32,   // 0.0 (hidden) to 1.0 (fully visible)
    visibility_falloff: f32, // Gradient strength for smooth transitions
    is_explored: f32,        // 1.0 = explored territory, 0.0 = unexplored
    visibility_pad: f32,     // Padding for alignment (12-byte boundary)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct PackedLight {
    direction: [f32; 4],
    color: [f32; 4],
    position_range: [f32; 4],
    spot_params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LightingUniform {
    ambient_color: [f32; 4],
    fog_color: [f32; 4],
    fog_params: [f32; 4],
    light_meta: [f32; 4],
    lights: [PackedLight; MAX_LIGHTS],
    /// Material-scaled ambient RGB for a colored Drawable's lit additive pass.
    /// The existing shader families bind only the prefix through `lights`.
    drawable_additive_ambient: [f32; 4],
}

const _: () = {
    assert!(std::mem::offset_of!(LightingUniform, lights) == 64);
    assert!(std::mem::offset_of!(LightingUniform, drawable_additive_ambient) == 576);
    assert!(std::mem::size_of::<LightingUniform>() == 592);
};

/// UV Texture Transform Uniform - GPU-side representation for texture coordinate transforms
/// Valid only for the arena allocations of one render pass. Keep the
/// pipeline alive so a replacement cannot inherit an incompatible layout.
pub(crate) struct PassUvBinding {
    pipeline: wgpu::RenderPipeline,
    slot: u32,
    uniform: UVTransformUniform,
    binding: DynamicUniformBind,
}

/// Maps to WGSL UVTransformUniform struct in shaders
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct UVTransformUniform {
    /// Mapper metadata packed into one vec4-equivalent for std140-compatible uniform layout.
    /// x = mapper type ID (0=UV, 4=LinearOffset, 7=Grid, 8=Rotate, 9=SineLinearOffset, etc.)
    pub mapper_meta: [u32; 4],
    /// Generic integer arguments for mapper-specific parameters
    pub mapper_args: [i32; 4],
    /// Float arguments for advanced mapper control
    pub mapper_float_args: [f32; 4],
    /// Animation parameters packed into vec4-equivalent.
    /// x = current animation time in seconds.
    pub animation: [f32; 4],
}

impl Default for UVTransformUniform {
    fn default() -> Self {
        Self {
            mapper_meta: [0, 0, 0, 0], // UV mapper (pass-through)
            mapper_args: [0, 0, 0, 0],
            mapper_float_args: [1.0, 1.0, 0.0, 0.0],
            animation: [0.0, 0.0, 0.0, 0.0],
        }
    }
}

impl WgpuMaterialBinds {
    fn camera_uniform(render_info: &RenderInfoClass) -> CameraUniform {
        let camera = &render_info.camera;
        let eye = camera.get_position();
        CameraUniform {
            view_proj: camera.get_cached_view_projection_matrix(),
            view: camera.get_cached_view_matrix(),
            projection: camera.get_cached_projection_matrix(),
            // Mesh shaders read the eye from xyz only. Keep the classic
            // fourth lane at one and include detail in the camera cache key.
            eye_position: [eye.x, eye.y, eye.z, match (camera.surface_detail, camera.night_lighting) {
                (false, _) => 1.0,
                (true, false) => 2.0,
                (true, true) => 3.0,
            }],
        }
    }

    /// Contents hash of the camera uniform `camera` would upload.
    pub fn camera_contents_hash(render_info: &RenderInfoClass) -> u64 {
        content_hash(bytemuck::bytes_of(&Self::camera_uniform(render_info)))
    }

    /// Contents hash of the UV-transform uniform for `material_pass`.
    pub fn uv_transform_contents_hash(
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
    ) -> u64 {
        content_hash(bytemuck::bytes_of(&build_uv_transform_uniform(
            material_pass,
            animation_time,
        )))
    }

    /// Persistent dynamic-offset UV transform bind group cached per `(pipeline, slot, arena_page)`.
    pub(crate) fn uv_transform_dynamic(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
        arena: &mut FrameUniformArena,
        group_cache: &mut SingleDynamicGroupCache,
        previous: &mut Option<PassUvBinding>,
        instances: &Arc<wgpu::Buffer>,
    ) -> Result<DynamicUniformBind> {
        let uniform = build_uv_transform_uniform(material_pass, animation_time);
        // Identical uniforms otherwise receive different offsets and force
        // Metal to rebind the same data on every rigid mesh.
        if let Some(last) = previous.as_ref()
            && last.slot == slot
            && &last.pipeline == pipeline
            && bytemuck::bytes_of(&last.uniform) == bytemuck::bytes_of(&uniform)
        {
            return Ok(last.binding.clone());
        }
        let slice = arena.allocate(gpu, bytemuck::bytes_of(&uniform), 256)?;
        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            slot,
            Arc::as_ptr(&slice.buffer) as usize,
        );
        let binding_size =
            std::num::NonZeroU64::new(std::mem::size_of::<UVTransformUniform>() as u64);
        let (bind_group, created) = match group_cache.get(&key) {
            Some(group) => (Arc::clone(&group.bind_group), false),
            None => {
                let group = Arc::new(gpu.wgpu_device().create_bind_group(
                    &wgpu::BindGroupDescriptor {
                        label: Some("UV Transform Dynamic BG"),
                        layout: &pipeline.get_bind_group_layout(slot),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: slice.buffer.as_ref(),
                                    offset: 0,
                                    size: binding_size,
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: instances.as_entire_binding(),
                            },
                        ],
                    },
                ));
                group_cache.insert(
                    key,
                    CachedSingleDynamicGroup {
                        page: Arc::downgrade(&slice.buffer),
                        bind_group: Arc::clone(&group),
                    },
                );
                (group, true)
            }
        };
        let binding = DynamicUniformBind {
            buffer: Arc::clone(&slice.buffer),
            bind_group,
            offset: slice.offset as u32,
            created: false,
        };
        *previous = Some(PassUvBinding {
            pipeline: pipeline.clone(),
            slot,
            uniform,
            binding: binding.clone(),
        });
        Ok(DynamicUniformBind { created, ..binding })
    }

    /// Stage `CameraUniform` once per render pass so every mesh draw shares one
    /// arena slice and zero redundant 256-byte uploads occur.
    pub fn allocate_camera_slice(
        gpu: &GpuDevice,
        arena: &mut FrameUniformArena,
        render_info: &RenderInfoClass,
    ) -> Result<FrameUniformSlice> {
        let uniform = Self::camera_uniform(render_info);
        arena.allocate(gpu, bytemuck::bytes_of(&uniform), 256)
    }

    /// Bind an already-staged `CameraUniform` slice using the cached dynamic
    /// bind group for `(pipeline, slot, arena_page)`.
    pub fn camera_dynamic_from_slice(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        slice: &FrameUniformSlice,
        group_cache: &mut SingleDynamicGroupCache,
    ) -> DynamicUniformBind {
        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            slot,
            Arc::as_ptr(&slice.buffer) as usize,
        );
        let binding_size = std::num::NonZeroU64::new(std::mem::size_of::<CameraUniform>() as u64);
        let (bind_group, created) = match group_cache.get(&key) {
            Some(group) => (Arc::clone(&group.bind_group), false),
            None => {
                let group = Arc::new(gpu.wgpu_device().create_bind_group(
                    &wgpu::BindGroupDescriptor {
                        label: Some("Camera Dynamic BG"),
                        layout: &pipeline.get_bind_group_layout(slot),
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: slice.buffer.as_ref(),
                                offset: 0,
                                size: binding_size,
                            }),
                        }],
                    },
                ));
                group_cache.insert(
                    key,
                    CachedSingleDynamicGroup {
                        page: Arc::downgrade(&slice.buffer),
                        bind_group: Arc::clone(&group),
                    },
                );
                (group, true)
            }
        };
        DynamicUniformBind {
            buffer: Arc::clone(&slice.buffer),
            bind_group,
            offset: slice.offset as u32,
            created,
        }
    }

    /// Persistent dynamic-offset Camera bind group cached per `(pipeline, slot, arena_page)`.
    pub fn camera_dynamic(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        arena: &mut FrameUniformArena,
        render_info: &RenderInfoClass,
        group_cache: &mut SingleDynamicGroupCache,
    ) -> Result<DynamicUniformBind> {
        let slice = Self::allocate_camera_slice(gpu, arena, render_info)?;
        Ok(Self::camera_dynamic_from_slice(
            gpu,
            pipeline,
            slot,
            &slice,
            group_cache,
        ))
    }

    /// UV-transform uniform in the frame arena (no per-draw buffer creation).
    pub fn uv_transform_in_arena(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
        arena: &mut FrameUniformArena,
    ) -> Result<UVTransformBinds> {
        let uniform = build_uv_transform_uniform(material_pass, animation_time);
        let slice = arena.allocate(gpu, bytemuck::bytes_of(&uniform), 256)?;
        let bind_group = gpu
            .wgpu_device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("UV Transform Bind Group"),
                layout: &pipeline.get_bind_group_layout(slot),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(slice.as_binding()),
                }],
            });
        Ok(UVTransformBinds {
            buffer: Arc::clone(&slice.buffer),
            bind_group: Arc::new(bind_group),
        })
    }

    pub fn camera(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        arena: &mut FrameUniformArena,
        render_info: &RenderInfoClass,
    ) -> Result<CameraBinds> {
        let uniform = Self::camera_uniform(render_info);

        let slice = arena.allocate(gpu, bytemuck::bytes_of(&uniform), 256)?;
        let bind_group = gpu
            .wgpu_device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Camera BG"),
                layout: &pipeline.get_bind_group_layout(slot),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(slice.as_binding()),
                }],
            });
        Ok(CameraBinds {
            buffer: Arc::clone(&slice.buffer),
            bind_group: Arc::new(bind_group),
        })
    }

    pub fn model(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        model: &Mat4,
        render_info: &RenderInfoClass,
        texture_stage_mask: u8,
        cube_stage_mask: u32,
        texture_stage_hints: u32,
        texture_alpha_mask: u32,
        texture_stage_uv_bits: u32,
        construction_front: Option<f32>,
        material_diffuse: [f32; 4],
        material_specular: [f32; 4],
        material_emissive: [f32; 4],
        material_overrides: [f32; 4],
        drawable_additive_ambient: Vec3,
        arena: &mut FrameUniformArena,
        // FOW visibility parameters (optional)
        visibility_alpha: Option<f32>,
        visibility_falloff: Option<f32>,
        is_explored: Option<f32>,
        live_csm: Option<&LiveCascadeShadowMap>,
        group_cache: &mut ModelGroupCache,
    ) -> Result<ModelBinds> {
        let normal_matrix = model.inverse().transpose();
        let stage_mask_u32 = texture_stage_mask as u32;
        let cube_mask_u32 = cube_stage_mask;
        let stage_info = [
            stage_mask_u32,
            texture_stage_hints,
            texture_alpha_mask,
            cube_mask_u32,
        ];
        let model_uniform = ModelUniform {
            model: *model,
            normal_matrix,
            texture_stage_mask: stage_info,
            // Reuse the spare lanes without changing the model uniform ABI.
            texture_stage_uv_map: [
                texture_stage_uv_bits,
                construction_front.unwrap_or_default().to_bits(),
                u32::from(construction_front.is_some()),
                if cube_stage_mask & (1 << 15) != 0 {
                    render_info.camera.reef_level(model.w_axis.x, model.w_axis.z)
                        .unwrap_or(f32::NEG_INFINITY).to_bits()
                } else { 0 },
            ],
            material_diffuse,
            material_specular,
            material_emissive,
            material_overrides,
            // Use provided FOW visibility values or defaults
            visibility_alpha: visibility_alpha.unwrap_or(1.0),
            visibility_falloff: visibility_falloff.unwrap_or(1.0),
            is_explored: is_explored.unwrap_or(1.0),
            visibility_pad: 0.0,
        };

        let lighting_uniform = build_lighting_uniform(render_info, drawable_additive_ambient);

        let model_slice = arena.allocate(gpu, bytemuck::bytes_of(&model_uniform), 256)?;
        let lighting_slice = arena.allocate(gpu, bytemuck::bytes_of(&lighting_uniform), 256)?;

        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            Arc::as_ptr(&model_slice.buffer) as usize,
            Arc::as_ptr(&lighting_slice.buffer) as usize,
            0,
        );
        let model_size = std::num::NonZeroU64::new(std::mem::size_of::<ModelUniform>() as u64);
        let lighting_size =
            std::num::NonZeroU64::new(std::mem::size_of_val(&lighting_uniform) as u64);
        let bind_group = match group_cache.get(&key) {
            Some(group) => Arc::clone(&group.bind_group),
            None => {
                let dummy_csm;
                let csm = match live_csm {
                    Some(existing) => existing,
                    None => {
                        dummy_csm = LiveCascadeShadowMap::dummy(gpu.wgpu_device());
                        &dummy_csm
                    }
                };
                let group = Arc::new(gpu.wgpu_device().create_bind_group(
                    &wgpu::BindGroupDescriptor {
                        label: Some("Model BG"),
                        layout: &pipeline.get_bind_group_layout(slot),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: model_slice.buffer.as_ref(),
                                    offset: 0,
                                    size: model_size,
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: lighting_slice.buffer.as_ref(),
                                    offset: 0,
                                    size: lighting_size,
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: csm.uniform_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(&csm.view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::Sampler(&csm.sampler),
                            },
                        ],
                    },
                ));
                group_cache.insert(key, CachedModelGroup {
                    model_page: Arc::downgrade(&model_slice.buffer),
                    lighting_page: Arc::downgrade(&lighting_slice.buffer),
                    extra_page: None,
                    bind_group: Arc::clone(&group),
                });
                group
            }
        };

        Ok(ModelBinds {
            model_buffer: Arc::clone(&model_slice.buffer),
            lighting_buffer: Arc::clone(&lighting_slice.buffer),
            bind_group,
            offsets: [model_slice.offset as u32, lighting_slice.offset as u32],
        })
    }

    pub fn bones(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        bones: &[Mat4],
        arena: &mut FrameUniformArena,
    ) -> Result<BonesBinds> {
        let packed = crate::rendering::wgpu_renderer::bone_palette::bone_palette_bytes(bones);
        let slice = arena.allocate(gpu, &packed, 256)?;
        let bind_group = gpu
            .wgpu_device()
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Bones BG"),
                layout: &pipeline.get_bind_group_layout(slot),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(slice.as_binding()),
                }],
            });
        Ok(BonesBinds {
            buffer: Arc::clone(&slice.buffer),
            bind_group: Arc::new(bind_group),
        })
    }

    pub fn skinned_group2(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        bones: &[Mat4],
        instance_stride: u32,
        anim_library: &Arc<wgpu::Buffer>,
        palette_len_override: Option<u32>,
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
        arena: &mut FrameUniformArena,
        group_cache: &mut ModelGroupCache,
    ) -> Result<SkinnedGroup2Binds> {
        let identity = [Mat4::IDENTITY];
        let bones = if bones.is_empty() { &identity } else { bones };
        let packed: &[u8] = bytemuck::cast_slice(bones);
        // Align to sizeof(mat4x4<f32>) = 64 bytes so `bone_base = offset / 64`
        // addresses the exact palette start inside the whole-page storage view.
        let bones_slice = arena.allocate(gpu, packed, 64)?;
        let bone_count = palette_len_override
            .unwrap_or((packed.len() / std::mem::size_of::<Mat4>()).max(1) as u32);
        let bone_base = (bones_slice.offset / std::mem::size_of::<Mat4>() as u64) as u32;
        let mut uv_uniform = build_uv_transform_uniform(material_pass, animation_time);
        uv_uniform.mapper_meta[1] = bone_count;
        uv_uniform.mapper_meta[2] = bone_base;
        uv_uniform.mapper_meta[3] = instance_stride;
        let uv_slice = arena.allocate(gpu, bytemuck::bytes_of(&uv_uniform), 256)?;

        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            Arc::as_ptr(&bones_slice.buffer) as usize,
            Arc::as_ptr(&uv_slice.buffer) as usize,
            Arc::as_ptr(anim_library) as usize,
        );
        let uv_size = std::num::NonZeroU64::new(std::mem::size_of::<UVTransformUniform>() as u64);
        let (bind_group, created) = match group_cache.get(&key) {
            Some(group) => (Arc::clone(&group.bind_group), false),
            None => {
                let group = Arc::new(gpu.wgpu_device().create_bind_group(
                    &wgpu::BindGroupDescriptor {
                        label: Some("Skinned Group2 BG"),
                        layout: &pipeline.get_bind_group_layout(slot),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: bones_slice.buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: uv_slice.buffer.as_ref(),
                                    offset: 0,
                                    size: uv_size,
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: anim_library.as_entire_binding(),
                            },
                        ],
                    },
                ));
                group_cache.insert(
                    key,
                    CachedModelGroup {
                        model_page: Arc::downgrade(&bones_slice.buffer),
                        lighting_page: Arc::downgrade(&uv_slice.buffer),
                        extra_page: Some(Arc::downgrade(anim_library)),
                        bind_group: Arc::clone(&group),
                    },
                );
                (group, true)
            }
        };

        Ok(SkinnedGroup2Binds {
            bones_buffer: Arc::clone(&bones_slice.buffer),
            uv_transform_buffer: Arc::clone(&uv_slice.buffer),
            bind_group,
            offset: uv_slice.offset as u32,
            created,
        })
    }

    /// Group 2 for a GPU-culled indirect rigid batch: the dense visible
    /// instance span replaces the uniform transform, with the batch base in
    /// `mapper_meta.z` and stride mode 2 in `mapper_meta.w`.
    pub fn rigid_group2_indirect(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        instances: &Arc<wgpu::Buffer>,
        out_base_mat4: u32,
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
        arena: &mut FrameUniformArena,
        group_cache: &mut ModelGroupCache,
    ) -> Result<DynamicUniformBind> {
        let mut uniform = build_uv_transform_uniform(material_pass, animation_time);
        uniform.mapper_meta[2] = out_base_mat4;
        uniform.mapper_meta[3] = 2;
        let slice = arena.allocate(gpu, bytemuck::bytes_of(&uniform), 256)?;
        let binding_size =
            std::num::NonZeroU64::new(std::mem::size_of::<UVTransformUniform>() as u64);
        // The batch base rides in the uniform slice (dynamic offset at draw
        // time), so the bind group is stable per (pipeline, page, instances)
        // across frames once the persistent buffers are warm.
        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            Arc::as_ptr(&slice.buffer) as usize,
            Arc::as_ptr(instances) as usize,
            0usize,
        );
        let (bind_group, created) = match group_cache.get(&key) {
            Some(group) => (Arc::clone(&group.bind_group), false),
            None => {
                let group = Arc::new(gpu.wgpu_device().create_bind_group(
                    &wgpu::BindGroupDescriptor {
                        label: Some("Rigid Indirect Group2 BG"),
                        layout: &pipeline.get_bind_group_layout(slot),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: slice.buffer.as_ref(),
                                    offset: 0,
                                    size: binding_size,
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: instances.as_entire_binding(),
                            },
                        ],
                    },
                ));
                group_cache.insert(
                    key,
                    CachedModelGroup {
                        model_page: Arc::downgrade(&slice.buffer),
                        lighting_page: Arc::downgrade(instances),
                        extra_page: None,
                        bind_group: Arc::clone(&group),
                    },
                );
                (group, true)
            }
        };
        Ok(DynamicUniformBind {
            buffer: Arc::clone(&slice.buffer),
            bind_group,
            offset: slice.offset as u32,
            created,
        })
    }

    /// Group 2 for a GPU-culled indirect skinned batch: bones binds the dense
    /// visible instance span directly (same stride-2 header layout as the
    /// arena-packed path), with the batch base in `mapper_meta.z`.
    #[allow(clippy::too_many_arguments)]
    pub fn skinned_group2_indirect(
        gpu: &GpuDevice,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        visible_instances: &Arc<wgpu::Buffer>,
        out_base_mat4: u32,
        palette_len: u32,
        anim_library: &Arc<wgpu::Buffer>,
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
        arena: &mut FrameUniformArena,
        group_cache: &mut ModelGroupCache,
    ) -> Result<DynamicUniformBind> {
        let mut uniform = build_uv_transform_uniform(material_pass, animation_time);
        uniform.mapper_meta[1] = palette_len;
        uniform.mapper_meta[2] = out_base_mat4;
        uniform.mapper_meta[3] = 2;
        let slice = arena.allocate(gpu, bytemuck::bytes_of(&uniform), 256)?;
        let binding_size =
            std::num::NonZeroU64::new(std::mem::size_of::<UVTransformUniform>() as u64);
        let key = (
            pipeline as *const wgpu::RenderPipeline as usize,
            Arc::as_ptr(&slice.buffer) as usize,
            Arc::as_ptr(visible_instances) as usize,
            Arc::as_ptr(anim_library) as usize,
        );
        let (bind_group, created) = match group_cache.get(&key) {
            Some(group) => (Arc::clone(&group.bind_group), false),
            None => {
                let group = Arc::new(gpu.wgpu_device().create_bind_group(
                    &wgpu::BindGroupDescriptor {
                        label: Some("Skinned Indirect Group2 BG"),
                        layout: &pipeline.get_bind_group_layout(slot),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: visible_instances.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: slice.buffer.as_ref(),
                                    offset: 0,
                                    size: binding_size,
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: anim_library.as_entire_binding(),
                            },
                        ],
                    },
                ));
                group_cache.insert(
                    key,
                    CachedModelGroup {
                        model_page: Arc::downgrade(&slice.buffer),
                        lighting_page: Arc::downgrade(visible_instances),
                        extra_page: Some(Arc::downgrade(anim_library)),
                        bind_group: Arc::clone(&group),
                    },
                );
                (group, true)
            }
        };
        Ok(DynamicUniformBind {
            buffer: Arc::clone(&slice.buffer),
            bind_group,
            offset: slice.offset as u32,
            created,
        })
    }

    pub fn vertex_colors(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        diffuse_buffer: &wgpu::Buffer,
        illumination_buffer: &wgpu::Buffer,
    ) -> ColorBinds {
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Vertex Colors BG"),
            layout: &pipeline.get_bind_group_layout(slot),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: diffuse_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: illumination_buffer.as_entire_binding(),
                },
            ],
        });
        ColorBinds {
            bind_group: Arc::new(bind_group),
        }
    }

    /// Create UV transform bind group from material pass mapper data
    /// This enables animated texture mappers to work in the GPU shader
    pub fn uv_transform(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        slot: u32,
        material_pass: Option<&MaterialPassClass>,
        animation_time: f32,
    ) -> Result<UVTransformBinds> {
        let uniform = build_uv_transform_uniform(material_pass, animation_time);

        let buffer = Arc::new(
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("UV Transform Uniform Buffer"),
                contents: bytemuck::cast_slice(&[uniform]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            }),
        );

        let bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("UV Transform Bind Group"),
            layout: &pipeline.get_bind_group_layout(slot),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        }));

        Ok(UVTransformBinds { buffer, bind_group })
    }
}

fn build_uv_transform_uniform(
    material_pass: Option<&MaterialPassClass>,
    animation_time: f32,
) -> UVTransformUniform {
    if let Some(pass) = material_pass {
        UVTransformUniform {
            mapper_meta: [pass.get_mapper_id(), 0, 0, 0],
            mapper_args: [
                pass.get_mapper_arg(0),
                pass.get_mapper_arg(1),
                pass.get_mapper_arg(2),
                pass.get_mapper_arg(3),
            ],
            mapper_float_args: pass.mapper_float_args(),
            animation: [animation_time, 0.0, 0.0, 0.0],
        }
    } else {
        UVTransformUniform::default()
    }
}

fn build_lighting_uniform(
    render_info: &RenderInfoClass,
    drawable_additive_ambient: Vec3,
) -> LightingUniform {
    let default_ambient = Vec3::splat(0.2);
    let fog_defaults = FogSettings {
        enabled: false,
        color: Vec3::ZERO,
        start: 1_000_000.0,
        end: 1_000_001.0,
    };

    let mut ambient = default_ambient;
    let mut lights = [PackedLight::zeroed(); MAX_LIGHTS];
    let mut light_count: usize = 0;

    if let Some(environment) = render_info.lighting.as_ref() {
        ambient = environment.ambient;
        if environment.output_light_count() > 0 {
            // C++ DX8Wrapper::Set_Light_Environment: processed output lights,
            // not the raw scene LightClass list.
            let count = environment.output_light_count().min(4).min(MAX_LIGHTS);
            for index in 0..count {
                lights[index] = pack_output_light(environment, index);
            }
            light_count = count;
        } else {
            for light in &environment.lights {
                if light_count == MAX_LIGHTS {
                    break;
                }
                if !light.enabled {
                    continue;
                }

                lights[light_count] = pack_light(light);
                light_count += 1;
            }
        }
    }

    let fog = render_info.fog_settings().copied().unwrap_or(fog_defaults);

    LightingUniform {
        ambient_color: vec3_to_array(ambient, 1.0),
        fog_color: vec3_to_array(fog.color, 1.0),
        fog_params: [fog.start, fog.end, if fog.enabled { 1.0 } else { 0.0 }, 0.0],
        light_meta: [light_count as f32, 0.0, 0.0, 0.0],
        lights,
        drawable_additive_ambient: vec3_to_array(drawable_additive_ambient, 0.0),
    }
}

/// Compare only the lighting data actually consumed by the mesh shader.
pub(crate) fn same_draw_lighting(a: &LightEnvironmentClass, b: &LightEnvironmentClass) -> bool {
    if a.ambient != b.ambient || a.drawable_material_ambient() != b.drawable_material_ambient() {
        return false;
    }
    let count = a.output_light_count().min(4);
    if count != b.output_light_count().min(4) {
        return false;
    }
    if count == 0 {
        return a.lights.is_empty() && b.lights.is_empty();
    }
    (0..count).all(|i| {
        bytemuck::bytes_of(&pack_output_light(a, i)) == bytemuck::bytes_of(&pack_output_light(b, i))
    })
}

fn pack_output_light(environment: &LightEnvironmentClass, index: usize) -> PackedLight {
    let mut packed = PackedLight::zeroed();
    if environment.is_point_light(index) {
        let diffuse = environment.point_diffuse(index);
        let ambient = environment.point_ambient(index);
        let center = environment.point_center(index);
        let outer = environment.point_outer_radius(index);
        let inner = environment.point_inner_radius(index);
        let atten1 = if (inner - outer).abs() < 1e-5 {
            0.0
        } else {
            0.1 / inner.max(1e-5)
        };
        let atten2 = if outer.abs() > 1e-5 {
            8.0 / (outer * outer)
        } else {
            0.0
        };
        packed.color = [diffuse.x, diffuse.y, diffuse.z, 1.0];
        packed.position_range = [center.x, center.y, center.z, outer.max(0.001)];
        packed.spot_params = [ambient.x, ambient.y, atten1, atten2];
        packed.direction = [0.0, 0.0, 0.0, 1.0];
        return packed;
    }
    let diffuse = environment.get_output_light_diffuse(index);
    // C++ negates the camera-space direction into D3DLIGHT8::Direction.
    let dir = -environment.get_output_light_direction(index);
    packed.color = [diffuse.x, diffuse.y, diffuse.z, 1.0];
    packed.direction = [dir.x, dir.y, dir.z, 0.0];
    if index == 0 {
        packed.spot_params = [1.0, 1.0, 1.0, 0.0];
    }
    packed
}

fn pack_light(light: &LightClass) -> PackedLight {
    let mut packed = PackedLight::zeroed();
    let forward = light.direction.normalize_or_zero();
    let color = light.color * light.intensity;
    packed.color = [
        color.x,
        color.y,
        color.z,
        light.attenuation.constant.max(0.0001),
    ];
    packed.position_range = [
        light.position.x,
        light.position.y,
        light.position.z,
        light.range.max(0.001),
    ];
    packed.spot_params = [
        light.inner_cone_angle.cos(),
        light.outer_cone_angle.cos(),
        light.attenuation.linear,
        light.attenuation.quadratic,
    ];

    let (dir, light_type_value) = match light.light_type {
        LightType::Directional => (forward, 0.0),
        LightType::Point => (Vec3::ZERO, 1.0),
        LightType::Spot => (forward, 2.0),
    };

    packed.direction = [dir.x, dir.y, dir.z, light_type_value];
    packed
}

fn vec3_to_array(vec: Vec3, w: f32) -> [f32; 4] {
    [vec.x, vec.y, vec.z, w]
}

fn content_hash(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}
