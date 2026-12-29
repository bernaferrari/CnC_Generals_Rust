//! Material, texture-stage, vertex-color, camera, and projected-shroud bind
//! group helpers for [`MeshRenderManager`].

use super::super::bind_cache::StageResources;
use super::super::materials::{StageMasks, material_properties};
use super::draw_pass::{LastColorBuffer, LastMaterialBind, LastSkinnedBind};
use super::{MeshRenderManager, RenderPassResources};
use crate::material_system::{
    ColorSourceType, MaterialPassClass, TextureStageSettings, VertexMaterialClass,
};
use crate::render_object_system::{RenderInfoClass, RenderInfoOverrideFlags};
use crate::rendering::frame_uniform_arena::FrameUniformArena;
use crate::rendering::lighting_system::LightEnvironmentClass;
use crate::rendering::mesh_system::{MeshClass, sampler_descriptor_for_settings};
use crate::rendering::projected_shroud::FrozenProjectedShroudTexture;
use crate::rendering::wgpu_renderer::wgpu_material_binds::{
    ModelDraw, ModelUniform, WgpuMaterialBinds,
};
use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{
    MAX_TEXTURE_STAGES, MESH_DIFFUSE_COLOR_BINDING, MESH_MODEL_GROUP, MESH_TEXTURE_GROUP,
    MESH_UV_GROUP,
};
use glam::{Mat4, Vec3, Vec4};
use log::warn;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use ww3d_core::errors::W3DResult as W3dResult;

impl ModelDraw {
    pub(super) fn projected_shroud(
        model: Mat4,
        projection: super::ProjectedShroudProjection,
    ) -> Self {
        let [sx, sy] = projection.uv_scale;
        let [ox, oy] = projection.uv_offset;
        let [r, g, b] = projection.shroud_color;
        Self {
            slot: 1,
            additive_ambient: Vec3::ZERO,
            uniform: ModelUniform {
                model,
                normal_matrix: model.inverse().transpose(),
                // The projection shader reads UV scale/offset and tint from the material lanes.
                material_diffuse: [sx, sy, ox, oy],
                material_overrides: [r, g, b, 1.0],
                visibility_alpha: 1.0,
                visibility_falloff: 1.0,
                is_explored: 1.0,
                ..bytemuck::Zeroable::zeroed()
            },
        }
    }

    pub(super) fn surface(
        mesh: &MeshClass,
        info: &RenderInfoClass,
        stages: &StageMasks,
        stone_mask: u32,
        material: Option<&VertexMaterialClass>,
        opacity: f32,
    ) -> Self {
        let model = mesh.transform;
        let (material_diffuse, material_specular, material_emissive) =
            material_properties(material);
        let (visibility_alpha, visibility_falloff, is_explored) =
            mesh.frozen_fow_visibility().model_uniform_values();
        // Bits 13–15 select the refined stone finish, snow and grey variants.
        let cube_mask = stages.cube_mask | stone_mask;
        let reef_bits = if cube_mask & (1 << 15) != 0 {
            info.camera
                .reef_level(model.w_axis.x, model.w_axis.z)
                .unwrap_or(f32::NEG_INFINITY)
                .to_bits()
        } else {
            0
        };
        let (front, mode) = mesh
            .construction_front
            .map_or((0, 0), |(height, mode)| (height.to_bits(), mode + 1));
        Self {
            slot: MESH_MODEL_GROUP,
            additive_ambient: drawable_additive_ambient(info, material),
            uniform: ModelUniform {
                model,
                normal_matrix: model.inverse().transpose(),
                texture_stage_mask: [
                    u32::from(stages.mask),
                    stages.hints,
                    stages.alpha_mask,
                    cube_mask,
                ],
                texture_stage_uv_map: [stages.uv_channels, front, mode, reef_bits],
                material_diffuse,
                material_specular,
                material_emissive,
                material_overrides: [
                    info.alpha_override * opacity,
                    info.material_pass_alpha_override,
                    info.material_pass_emissive_override,
                    0.0,
                ],
                visibility_alpha,
                visibility_falloff,
                is_explored,
                visibility_pad: 0.0,
            },
        }
    }
}

pub(super) struct CameraDynamicBind {
    pub(super) bind_group: Arc<wgpu::BindGroup>,
    pub(super) buffer: Arc<wgpu::Buffer>,
    pub(super) offset: u32,
}

pub(super) struct SkinnedPaletteBind {
    pub(super) bind_group: Arc<wgpu::BindGroup>,
    pub(super) bones_buffer: Arc<wgpu::Buffer>,
    pub(super) uv_transform_buffer: Arc<wgpu::Buffer>,
    pub(super) offset: u32,
    pub(super) created: bool,
}

/// DX8Wrapper sets the Drawable's ambient and VertexMaterialClass applies its
/// own ambient coefficient (`dx8wrapper.cpp:3034`, `vertmaterial.cpp:920`).
pub(super) fn drawable_additive_ambient(
    render_info: &RenderInfoClass,
    vertex_material: Option<&VertexMaterialClass>,
) -> Vec3 {
    render_info
        .lighting
        .as_ref()
        .and_then(LightEnvironmentClass::drawable_material_ambient)
        .and_then(|ambient| {
            let material = vertex_material?;
            (material.use_lighting && material.ambient_color_source == ColorSourceType::Material)
                .then(|| ambient * material.ambient)
        })
        .unwrap_or(Vec3::ZERO)
}

pub(super) fn should_force_two_sided(mesh: &MeshClass, render_info: &RenderInfoClass) -> bool {
    mesh.is_decal_instance
        || render_info.override_flags.intersects(
            RenderInfoOverrideFlags::FORCE_TWO_SIDED | RenderInfoOverrideFlags::DECAL_RENDERING,
        )
}

pub(super) fn mesh_bone_palette<'a>(mesh: &'a MeshClass, identity: &'a [Mat4; 1]) -> &'a [Mat4] {
    mesh.bone_palette_view()
        .map(|view| view.matrices)
        .filter(|matrices| !matrices.is_empty())
        .unwrap_or(identity)
}

pub(super) fn apply_pass_bind_groups(
    resources: &mut RenderPassResources,
    render_pass: &mut wgpu::RenderPass<'_>,
    pipeline: Arc<wgpu::RenderPipeline>,
    camera_group: Arc<wgpu::BindGroup>,
    camera_offset: u32,
    material_group: Arc<wgpu::BindGroup>,
    uv_group: Arc<wgpu::BindGroup>,
    uv_offset: u32,
    model_group: Arc<wgpu::BindGroup>,
    model_offsets: &[u32],
) {
    resources.set_pipeline(render_pass, pipeline);
    resources.set_bind_group_with_offsets(render_pass, 0, camera_group, &[camera_offset]);
    resources.set_bind_group(render_pass, MESH_TEXTURE_GROUP, material_group);
    resources.set_bind_group_with_offsets(render_pass, MESH_UV_GROUP, uv_group, &[uv_offset]);
    resources.set_bind_group_with_offsets(
        render_pass,
        MESH_MODEL_GROUP,
        model_group,
        model_offsets,
    );
}

impl MeshRenderManager {
    pub(super) fn bind_camera_dynamic(
        &mut self,
        pipeline: &wgpu::RenderPipeline,
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<CameraDynamicBind> {
        if let Some(cached) = resources.last_camera.as_ref()
            && &cached.pipeline == pipeline
        {
            self.bind_cache.record_lookup(false);
            return Ok(CameraDynamicBind {
                bind_group: Arc::clone(&cached.bind_group),
                buffer: Arc::clone(&cached.buffer),
                offset: cached.offset,
            });
        }
        let binds = match resources.camera_slice.as_ref() {
            Some(slice) => WgpuMaterialBinds::camera_dynamic_from_slice(
                self.gpu_device.as_ref(),
                pipeline,
                0,
                slice,
                &mut self.dynamic_uniform_groups,
            ),
            None => {
                let slice = WgpuMaterialBinds::allocate_camera_slice(
                    self.gpu_device.as_ref(),
                    arena,
                    render_info,
                )?;
                let binds = WgpuMaterialBinds::camera_dynamic_from_slice(
                    self.gpu_device.as_ref(),
                    pipeline,
                    0,
                    &slice,
                    &mut self.dynamic_uniform_groups,
                );
                resources.camera_slice = Some(slice);
                binds
            }
        };
        self.bind_cache.record_lookup(binds.created);
        resources.last_camera = Some(super::draw_pass::LastCameraBind {
            pipeline: pipeline.clone(),
            bind_group: Arc::clone(&binds.bind_group),
            buffer: Arc::clone(&binds.buffer),
            offset: binds.offset,
        });
        Ok(CameraDynamicBind {
            bind_group: binds.bind_group,
            buffer: binds.buffer,
            offset: binds.offset,
        })
    }

    pub(super) fn bind_skinned_palette(
        &mut self,
        pipeline: &wgpu::RenderPipeline,
        group_index: u32,
        palette: &[Mat4],
        skin_stride: u32,
        pass: Option<&MaterialPassClass>,
        time: f32,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<SkinnedPaletteBind> {
        let binds = WgpuMaterialBinds::skinned_group2(
            self.gpu_device.as_ref(),
            pipeline,
            group_index,
            palette,
            skin_stride,
            pass,
            time,
            arena,
            &mut self.skinned_groups,
        )?;
        Ok(SkinnedPaletteBind {
            bind_group: binds.bind_group,
            bones_buffer: binds.bones_buffer,
            uv_transform_buffer: binds.uv_transform_buffer,
            offset: binds.offset,
            created: binds.created,
        })
    }

    pub(super) fn bind_pass_uv_and_textures(
        &mut self,
        mesh: &MeshClass,
        is_skinned: bool,
        pipeline: &Arc<wgpu::RenderPipeline>,
        pass: &MaterialPassClass,
        time: f32,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<(Arc<wgpu::BindGroup>, Arc<wgpu::BindGroup>, u32)> {
        let (uv_group, uv_offset) = if let Some(batch) = resources.indirect_batch {
            // GPU indirect batch: bind the dense visible
            // instance span; the compute-pass instance count drives the draw.
            let visible = Arc::clone(
                self.gpu_indirect
                    .as_ref()
                    .and_then(|indirect| indirect.visible_buffer())
                    .expect("checked above"),
            );
            let binds = WgpuMaterialBinds::group2_indirect(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                MESH_UV_GROUP,
                &visible,
                batch.out_base_mat4,
                batch.bone_count,
                Some(pass),
                time,
                arena,
                &mut self.indirect_groups,
            )?;
            self.bind_cache.record_lookup(binds.created);
            resources.retain_buffer(Arc::clone(&binds.buffer));
            resources.retain_buffer(visible);
            (binds.bind_group, binds.offset)
        } else if is_skinned {
            let identity = [Mat4::IDENTITY];
            let palette = mesh_bone_palette(mesh, &identity);
            let skin_palette = if resources.skin_stride == 0 {
                palette
            } else {
                &resources.skin_records
            };
            let uv_key = (
                pass.get_mapper_id(),
                [
                    pass.get_mapper_arg(0),
                    pass.get_mapper_arg(1),
                    pass.get_mapper_arg(2),
                    pass.get_mapper_arg(3),
                ],
                pass.mapper_float_args().map(f32::to_bits),
                time.to_bits(),
            );
            let palette_bytes = bytemuck::cast_slice::<Mat4, u8>(skin_palette);
            if resources.skin_stride == 0
                && let Some(cached) = resources.last_skinned.as_ref()
                && cached.slot == MESH_UV_GROUP
                && &cached.pipeline == pipeline.as_ref()
                && cached.uv_key == uv_key
                && cached.palette_bytes.as_slice() == palette_bytes
            {
                let bones_buffer = Arc::clone(&cached.bones_buffer);
                let uv_transform_buffer = Arc::clone(&cached.uv_transform_buffer);
                let bind_group = Arc::clone(&cached.bind_group);
                let offset = cached.offset;
                self.bind_cache.record_lookup(false);
                resources.retain_buffer(bones_buffer);
                resources.retain_buffer(uv_transform_buffer);
                (bind_group, offset)
            } else {
                let binds = self.bind_skinned_palette(
                    pipeline.as_ref(),
                    MESH_UV_GROUP,
                    skin_palette,
                    resources.skin_stride,
                    Some(pass),
                    time,
                    arena,
                )?;
                self.bind_cache.record_lookup(binds.created);
                if resources.skin_stride == 0 {
                    let cached = resources.last_skinned.get_or_insert_with(|| LastSkinnedBind {
                        pipeline: pipeline.as_ref().clone(),
                        slot: MESH_UV_GROUP,
                        uv_key,
                        palette_bytes: Vec::new(),
                        bind_group: Arc::clone(&binds.bind_group),
                        bones_buffer: Arc::clone(&binds.bones_buffer),
                        uv_transform_buffer: Arc::clone(&binds.uv_transform_buffer),
                        offset: binds.offset,
                    });
                    cached.pipeline = pipeline.as_ref().clone();
                    cached.slot = MESH_UV_GROUP;
                    cached.uv_key = uv_key;
                    cached.palette_bytes.clear();
                    cached.palette_bytes.extend_from_slice(palette_bytes);
                    cached.bind_group = Arc::clone(&binds.bind_group);
                    cached.bones_buffer = Arc::clone(&binds.bones_buffer);
                    cached.uv_transform_buffer = Arc::clone(&binds.uv_transform_buffer);
                    cached.offset = binds.offset;
                }
                resources.retain_buffer(binds.bones_buffer);
                resources.retain_buffer(binds.uv_transform_buffer);
                (binds.bind_group, binds.offset)
            }
        } else {
            let dummy = self.rigid_dummy_instances();
            let binds = WgpuMaterialBinds::uv_transform_dynamic(
                self.gpu_device.as_ref(),
                pipeline.as_ref(),
                MESH_UV_GROUP,
                Some(pass),
                time,
                arena,
                &mut self.dynamic_uniform_groups,
                &mut resources.rigid_uv,
                &dummy,
            )?;
            self.bind_cache.record_lookup(binds.created);
            resources.retain_buffer(binds.buffer);
            (binds.bind_group, binds.offset)
        };

        let vertex_colors = self.vertex_color_buffers_cached(pass, resources);
        let material_group =
            self.get_or_create_material_bind_group(pipeline, pass, vertex_colors, resources);
        let has_vertex_colors = pass
            .diffuse_vertex_colors
            .as_ref()
            .is_some_and(|colors| !colors.is_empty())
            || pass
                .illumination_vertex_colors
                .as_ref()
                .is_some_and(|colors| !colors.is_empty());
        if has_vertex_colors {
            self.stats.vertex_color_passes += 1;
        }
        Ok((material_group, uv_group, uv_offset))
    }

    pub(super) fn vertex_color_buffers_cached(
        &mut self,
        pass: &MaterialPassClass,
        resources: &mut RenderPassResources,
    ) -> [Arc<wgpu::Buffer>; 2] {
        let device = self.gpu_device.wgpu_device();
        let bind_cache = &mut self.bind_cache;
        let mut storage = |colors: &Option<Vec<Vec4>>,
                           label,
                           empty: &Arc<wgpu::Buffer>,
                           last: &mut Option<LastColorBuffer>| {
            colors
                .as_ref()
                .filter(|colors| !colors.is_empty())
                .map_or_else(|| Arc::clone(empty), |colors| {
                    let bytes = bytemuck::cast_slice::<Vec4, u8>(colors);
                    if let Some(cached) = last.as_ref()
                        && cached.bytes.as_slice() == bytes
                    {
                        return Arc::clone(&cached.buffer);
                    }
                    let buffer = bind_cache.color_buffer(bytes, || {
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some(label),
                            contents: bytes,
                            usage: wgpu::BufferUsages::STORAGE,
                        })
                    });
                    let cached = last.get_or_insert_with(|| LastColorBuffer {
                        bytes: Vec::new(),
                        buffer: Arc::clone(&buffer),
                    });
                    cached.bytes.clear();
                    cached.bytes.extend_from_slice(bytes);
                    cached.buffer = Arc::clone(&buffer);
                    buffer
                })
        };
        [
            storage(
                &pass.diffuse_vertex_colors,
                "MeshManager Diffuse Vertex Colors",
                &self.empty_vertex_color_buffer,
                &mut resources.last_diffuse_colors,
            ),
            storage(
                &pass.illumination_vertex_colors,
                "MeshManager Illumination Vertex Colors",
                &self.empty_illumination_buffer,
                &mut resources.last_illumination_colors,
            ),
        ]
    }

    pub(super) fn get_or_create_material_bind_group(
        &mut self,
        pipeline: &Arc<wgpu::RenderPipeline>,
        pass: &MaterialPassClass,
        colors: [Arc<wgpu::Buffer>; 2],
        resources: &mut RenderPassResources,
    ) -> Arc<wgpu::BindGroup> {
        if let Some(cached) = resources.last_material.as_ref()
            && Arc::ptr_eq(&cached.pipeline, pipeline)
            && Arc::ptr_eq(&cached.colors[0], &colors[0])
            && Arc::ptr_eq(&cached.colors[1], &colors[1])
            && (0..MAX_TEXTURE_STAGES).all(|stage| {
                match (cached.stages[stage].as_ref(), pass.get_texture(stage)) {
                    (None, None) => true,
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    _ => false,
                }
            })
        {
            self.bind_cache.record_lookup(false);
            return Arc::clone(&cached.bind_group);
        }
        let cached_colors = [Arc::clone(&colors[0]), Arc::clone(&colors[1])];
        let bind_group = self.create_material_bind_group(pipeline, pass, colors);
        resources.last_material = Some(LastMaterialBind {
            pipeline: Arc::clone(pipeline),
            stages: std::array::from_fn(|stage| pass.get_texture(stage).cloned()),
            colors: cached_colors,
            bind_group: Arc::clone(&bind_group),
        });
        bind_group
    }

    pub(super) fn create_projected_shroud_bind_group(
        &self,
        pipeline: &wgpu::RenderPipeline,
        projected: &FrozenProjectedShroudTexture,
    ) -> Arc<wgpu::BindGroup> {
        let layout = pipeline.get_bind_group_layout(3);
        let shroud_view = projected.texture_view();
        let shroud_sampler = projected.sampler();
        let cube_view = &self.fallback_textures.view_cube;
        let bind_group =
            self.gpu_device
                .wgpu_device()
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Projected W3D shroud texture bind group"),
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(shroud_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(cube_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(shroud_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(shroud_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(cube_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::Sampler(shroud_sampler),
                        },
                    ],
                });
        Arc::new(bind_group)
    }

    pub(super) fn material_pass_with_uv_offset(
        pass: &MaterialPassClass,
        offset: [f32; 2],
    ) -> MaterialPassClass {
        let mut pass = pass.clone();
        // C++ tread draw disables the automatic LinearOffset mapper and pushes
        // the runtime offset as custom UV state. The shader's static grid mapper
        // path is the existing per-draw uniform route for an absolute UV offset.
        pass.set_mapper_id(7);
        pass.set_mapper_arg(0, 1);
        pass.set_mapper_arg(1, 1);
        pass.set_mapper_arg(2, (offset[0] * 1000.0).round() as i32);
        pass.set_mapper_arg(3, (offset[1] * 1000.0).round() as i32);
        pass
    }

    pub(super) fn create_material_bind_group(
        &mut self,
        pipeline: &Arc<wgpu::RenderPipeline>,
        pass: &MaterialPassClass,
        colors: [Arc<wgpu::Buffer>; 2],
    ) -> Arc<wgpu::BindGroup> {
        let stages = std::array::from_fn(|stage| self.stage_resources_for(pass, stage));
        let device = self.gpu_device.wgpu_device();
        self.bind_cache.texture_group(
            pipeline,
            MESH_TEXTURE_GROUP,
            stages,
            colors,
            |stages, colors| {
                let layout = pipeline.get_bind_group_layout(MESH_TEXTURE_GROUP);
                let mut entries = Vec::with_capacity(MAX_TEXTURE_STAGES * 3 + 2);
                for (offset, stage) in stages.iter().enumerate() {
                    let binding = (offset * 3) as u32;
                    entries.extend([
                        wgpu::BindGroupEntry {
                            binding,
                            resource: wgpu::BindingResource::TextureView(&stage.view_2d),
                        },
                        wgpu::BindGroupEntry {
                            binding: binding + 1,
                            resource: wgpu::BindingResource::TextureView(&stage.view_cube),
                        },
                        wgpu::BindGroupEntry {
                            binding: binding + 2,
                            resource: wgpu::BindingResource::Sampler(&stage.sampler),
                        },
                    ]);
                }
                for (index, color) in colors.iter().enumerate() {
                    entries.push(wgpu::BindGroupEntry {
                        binding: MESH_DIFFUSE_COLOR_BINDING + index as u32,
                        resource: color.as_entire_binding(),
                    });
                }
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("MeshManager Material Bind Group"),
                    layout: &layout,
                    entries: &entries,
                })
            },
        )
    }

    pub(super) fn stage_resources_for(
        &mut self,
        pass: &MaterialPassClass,
        stage: usize,
    ) -> StageResources {
        let Some(texture) = pass.get_texture(stage) else {
            return self.fallback_stage_resources();
        };
        if let Some(gpu_texture) = texture.gpu_texture.as_ref() {
            let view = self.bind_cache.texture_view(gpu_texture, texture.gpu_view());
            return self.stage_resources(view, &texture.stage_settings);
        }
        let cached_view = if texture.raw_pixels().is_empty() && texture.dds_data().is_none() {
            self.texture_lookup_key.clear();
            self.texture_lookup_key.push_str(texture.get_name());
            self.texture_lookup_key.make_ascii_lowercase();
            self.gpu_texture_views
                .get(self.texture_lookup_key.as_str())
                .cloned()
        } else {
            self.ensure_owned_gpu_texture_view(texture)
        };
        if let Some(view) = cached_view {
            return self.stage_resources(view, &texture.stage_settings);
        }
        // W3D placeholder pass texture (name only, no pixels/view): resolve it
        // through the host-installed archive-backed provider (C++
        // WW3DAssetManager::Get_Texture parity) and upload the hydrated pixels
        // through the same first-bind path. A provider miss binds the magenta
        // missing texture (`missingtexture.cpp` / `dx8wrapper.cpp:2889`).
        match self
            .pass_texture_provider
            .as_ref()
            .and_then(|provider| provider(texture.get_name()))
        {
            Some(hydrated) => {
                if let Some(view) = self.ensure_gpu_texture_view(&hydrated) {
                    self.stage_resources(view, &hydrated.stage_settings)
                } else {
                    self.warn_fallback_bind_once(
                        texture.get_name(),
                        "hydrated payload rejected (unsupported format or undersized)",
                    );
                    self.fallback_stage_resources()
                }
            }
            None => {
                self.warn_fallback_bind_once(
                    texture.get_name(),
                    "archive miss (provider returned no texture)",
                );
                self.fallback_stage_resources()
            }
        }
    }

    fn stage_resources(
        &mut self,
        view_2d: Arc<wgpu::TextureView>,
        settings: &TextureStageSettings,
    ) -> StageResources {
        StageResources {
            view_2d,
            view_cube: self.fallback_textures.view_cube.clone(),
            sampler: self.stage_sampler(settings),
        }
    }

    /// Shared sampler for a texture stage's sampler state.
    fn stage_sampler(&mut self, settings: &TextureStageSettings) -> Arc<wgpu::Sampler> {
        let desc = sampler_descriptor_for_settings(settings, self.mesh_filter);
        let device = Arc::clone(&self.gpu_device);
        self.bind_cache
            .sampler(&desc, || device.wgpu_device().create_sampler(&desc))
    }

    /// The shared magenta missing texture. Every true miss funnels through
    /// here (see `stage_resources_for`); white is never a fallback.
    fn fallback_stage_resources(&self) -> StageResources {
        StageResources {
            view_2d: self.fallback_textures.view_2d.clone(),
            view_cube: self.fallback_textures.view_cube.clone(),
            sampler: self.default_sampler.clone(),
        }
    }

    /// Warn once per `(texture name, reason)` when a pass texture fails to
    /// resolve and the magenta missing texture is bound instead. C++ logs the
    /// miss once at the asset-manager layer; without dedup this fires per stage
    /// per frame.
    fn warn_fallback_bind_once(&mut self, texture_name: &str, reason: &'static str) {
        if self
            .fallback_bind_warnings
            .insert((texture_name.to_ascii_lowercase(), reason), ())
            .is_none()
        {
            warn!(
                "Mesh pass texture '{}' unresolved ({}); binding magenta missing texture",
                texture_name, reason
            );
        }
    }
}
