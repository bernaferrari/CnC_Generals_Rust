//! CPU `bone_palette` instanced skin runs and `gpu_anim_library` GPU-sampled
//! clip/batch dispatch for [`MeshRenderManager`].

use super::material_binds::{
    apply_pass_bind_groups, drawable_additive_ambient, should_force_two_sided,
};
use super::{MeshRenderManager, RenderPassResources};
use crate::render_object_system::RenderInfoClass;
use crate::rendering::frame_uniform_arena::FrameUniformArena;
use crate::rendering::mesh_system::{
    DX8FVFCategoryContainer, MeshClass, compute_stage_masks, material_properties,
};
use crate::rendering::shader_system::shader::MaterialBlendMode;
use crate::rendering::wgpu_renderer::gpu_anim_library::{
    AnimClipDesc, AnimInstanceParams, GpuAnimDrawBatch, GpuAnimLibrary, GpuAnimOutput,
};
use crate::rendering::wgpu_renderer::wgpu_material_binds::{WgpuMaterialBinds, same_draw_lighting};
use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{
    MESH_MODEL_GROUP, MESH_UV_GROUP, VertexFormat,
};
use glam::Mat4;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use ww3d_core::errors::W3DResult as W3dResult;

/// Upper bound on packed `Mat4` elements per CPU skin batch (256 KiB).
const MAX_SKIN_BATCH_MATRICES: usize = 4096;

const EMPTY_RECENT: usize = usize::MAX;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuUvTransformUniform {
    mapper_meta: [u32; 4],
    mapper_args: [i32; 4],
    mapper_float_args: [f32; 4],
    animation: [f32; 4],
}
const _: () = assert!(std::mem::size_of::<GpuUvTransformUniform>() == 64);

fn hash_pose_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// Deduplicates bone palettes inside one packed skin batch. Uses a 4-entry LRU
/// fast path with zero hashing/allocation and upgrades to a full `HashMap`
/// when more than four distinct poses appear in the same batch.
struct PoseDedup {
    recent: [usize; 4],
    seen: HashMap<u64, usize>,
    unique_count: usize,
}

impl PoseDedup {
    fn new() -> Self {
        Self {
            recent: [EMPTY_RECENT; 4],
            seen: HashMap::new(),
            unique_count: 0,
        }
    }

    fn touch_recent(&mut self, offset: usize) {
        if let Some(pos) = self.recent.iter().position(|&s| s == offset) {
            self.recent[..=pos].rotate_right(1);
        } else {
            self.recent.rotate_right(1);
            self.recent[0] = offset;
        }
    }

    /// Find an existing pose start offset in `records` matching `pose` bit-for-bit,
    /// returning `(Some(offset), 0)` on hit or `(None, hash)` on miss.
    fn find(&mut self, records: &[Mat4], pose: &[Mat4]) -> (Option<usize>, u64) {
        let pose_len = pose.len();
        let pose_bytes = bytemuck::cast_slice::<Mat4, u8>(pose);
        for &start in &self.recent {
            if start == EMPTY_RECENT {
                continue;
            }
            let existing = bytemuck::cast_slice::<Mat4, u8>(&records[start..start + pose_len]);
            if existing == pose_bytes {
                self.touch_recent(start);
                return (Some(start), 0);
            }
        }
        if self.unique_count < 4 {
            return (None, 0);
        }
        if self.seen.is_empty() {
            for &start in &self.recent {
                if start == EMPTY_RECENT {
                    continue;
                }
                let existing = bytemuck::cast_slice::<Mat4, u8>(&records[start..start + pose_len]);
                self.seen.insert(hash_pose_bytes(existing), start);
            }
        }
        let hash = hash_pose_bytes(pose_bytes);
        if let Some(&start) = self.seen.get(&hash) {
            let existing = bytemuck::cast_slice::<Mat4, u8>(&records[start..start + pose_len]);
            if existing == pose_bytes {
                self.touch_recent(start);
                return (Some(start), hash);
            }
        }
        (None, hash)
    }

    fn record_new(&mut self, start: usize, hash: u64) {
        if self.unique_count >= 4 {
            self.seen.entry(hash).or_insert(start);
        }
        self.unique_count += 1;
        self.touch_recent(start);
    }
}

/// Store two transforms per instance followed by the distinct palettes.
/// Normals consume only XYZ, leaving `normal[3].w` free for an exact matrix
/// offset (at most 4096 for bounded runs) and `normal[0].w` for presentation
/// opacity. Reuse identical poses without rounding animation time or changing
/// the transforms of soldiers with independent controls.
pub(super) fn pack_skin_instances(meshes: &[Arc<MeshClass>], records: &mut Vec<Mat4>) {
    records.clear();
    if meshes.is_empty() {
        return;
    }
    let header = 2 * meshes.len();
    let pose_len = meshes[0].palette_matrices().len();
    records.reserve(header + pose_len.saturating_mul(meshes.len().min(4)));
    records.resize(header, Mat4::ZERO);
    let mut dedup = PoseDedup::new();
    for (i, mesh) in meshes.iter().enumerate() {
        let pose = mesh.palette_matrices();
        let (found, hash) = dedup.find(records, pose);
        let offset = found.unwrap_or_else(|| {
            let start = records.len();
            records.extend_from_slice(pose);
            dedup.record_new(start, hash);
            start
        });
        let mut normal = mesh.instance_normal_header();
        normal.w_axis.w = offset as f32;
        records[2 * i] = mesh.transform;
        records[2 * i + 1] = normal;
    }
}

/// Pack the longest compatible prefix whose deduplicated header + pose storage
/// stays within `max_matrices` (`Mat4` elements). Returns the number of packed
/// instances; clears `records` when fewer than 2 instances fit.
fn pack_skin_run_bounded(
    meshes: &[Arc<MeshClass>],
    compatible: impl Fn(&MeshClass) -> bool,
    records: &mut Vec<Mat4>,
    offsets: &mut Vec<usize>,
    max_matrices: usize,
) -> usize {
    records.clear();
    offsets.clear();
    let mut dedup = PoseDedup::new();
    for mesh in meshes {
        if !compatible(mesh) {
            break;
        }
        let pose = mesh.palette_matrices();
        let (found, hash) = dedup.find(records, pose);
        let extra_pose = if found.is_some() { 0 } else { pose.len() };
        if offsets.len() * 2 + 2 + records.len() + extra_pose > max_matrices {
            break;
        }
        let pose_offset = found.unwrap_or_else(|| {
            let start = records.len();
            records.extend_from_slice(pose);
            dedup.record_new(start, hash);
            start
        });
        offsets.push(pose_offset);
    }
    let count = offsets.len();
    if count <= 1 {
        records.clear();
        return count;
    }
    // Write each 128-byte instance header once into its final location.
    // Only the compact indices need staging while poses are deduplicated.
    let header_len = count * 2;
    let pose_len = records.len();
    records.resize(header_len + pose_len, Mat4::ZERO);
    records.copy_within(0..pose_len, header_len);
    for (i, (&offset, mesh)) in offsets.iter().zip(meshes).enumerate() {
        let mut normal = mesh.instance_normal_header();
        normal.w_axis.w = (header_len + offset) as f32;
        records[2 * i] = mesh.transform;
        records[2 * i + 1] = normal;
    }
    count
}

impl MeshRenderManager {
    /// Borrow the lazily initialized GPU animation clip library, if created.
    #[inline]
    pub fn gpu_anim_library(&self) -> Option<&GpuAnimLibrary> {
        self.gpu_anim_library.as_ref()
    }

    /// Borrow or lazily initialize the GPU animation clip library.
    #[inline]
    pub fn gpu_anim_library_mut(&mut self) -> &mut GpuAnimLibrary {
        self.gpu_anim_library.get_or_insert_with(GpuAnimLibrary::new)
    }

    /// Register a shared skeletal animation clip (deduplicated by content).
    pub fn register_gpu_anim_clip(&mut self, desc: &AnimClipDesc<'_>) -> W3dResult<u32> {
        self.gpu_anim_library_mut().register_clip(desc)
    }

    /// Assign disjoint `bone_output_offset` slots in-place, dispatch
    /// `gpu_skin_sample.wgsl` into `encoder` with instance headers enabled, and
    /// return a [`GpuAnimDrawBatch`] ready for [`Self::render_gpu_anim_batch`].
    ///
    /// Call before opening the scene [`wgpu::RenderPass`] on `encoder`. Performs
    /// zero heap allocations.
    pub fn dispatch_gpu_anim_soldiers(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        instances: &mut [AnimInstanceParams],
        bone_count: u32,
    ) -> W3dResult<Option<GpuAnimDrawBatch>> {
        if instances.is_empty() || bone_count == 0 {
            return Ok(None);
        }
        let instance_count = u32::try_from(instances.len()).map_err(|_| {
            ww3d_core::errors::W3DError::InvalidParameter(
                "GPU anim soldier instance count exceeds u32".into(),
            )
        })?;
        let header_slots = instance_count.checked_mul(2).ok_or_else(|| {
            ww3d_core::errors::W3DError::InvalidParameter(
                "GPU anim soldier header slot count overflow".into(),
            )
        })?;
        let bone_slots = instance_count.checked_mul(bone_count).ok_or_else(|| {
            ww3d_core::errors::W3DError::InvalidParameter(
                "GPU anim soldier bone slot count overflow".into(),
            )
        })?;
        let total_output_bones = header_slots.checked_add(bone_slots).ok_or_else(|| {
            ww3d_core::errors::W3DError::InvalidParameter(
                "GPU anim soldier output slot count overflow".into(),
            )
        })?;
        for (i, inst) in instances.iter_mut().enumerate() {
            inst.bone_output_offset = header_slots + (i as u32) * bone_count;
        }
        let Some(output) =
            self.dispatch_gpu_animations(encoder, instances, total_output_bones, true)?
        else {
            return Ok(None);
        };
        Ok(Some(GpuAnimDrawBatch {
            bones_buffer: output.bones_buffer,
            header_base: output.header_base,
            instance_count: output.instance_count,
            bone_count,
        }))
    }

    /// Record the `gpu_skin_sample.wgsl` compute pass into `encoder` before the
    /// opaque mesh render pass begins.
    pub fn dispatch_gpu_animations(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        instances: &[AnimInstanceParams],
        total_output_bones: u32,
        write_instance_headers: bool,
    ) -> W3dResult<Option<GpuAnimOutput>> {
        let gpu = Arc::clone(&self.gpu_device);
        self.gpu_anim_library_mut().dispatch(
            gpu.wgpu_device(),
            gpu.queue(),
            encoder,
            instances,
            total_output_bones,
            write_instance_headers,
        )
    }

    /// Draw an instanced skinned batch directly from a GPU-sampled output bone
    /// buffer produced by [`Self::dispatch_gpu_animations`] with
    /// `write_instance_headers = true`.
    ///
    /// Leaves the existing CPU `bone_palette` / `skin_stride` path untouched.
    pub fn render_gpu_anim_batch(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        template_mesh: &Arc<MeshClass>,
        batch: &GpuAnimDrawBatch,
        render_info: &RenderInfoClass,
        arena: &mut FrameUniformArena,
    ) -> W3dResult<()> {
        if batch.instance_count == 0 || batch.bone_count == 0 {
            return Ok(());
        }
        let Some(model) = template_mesh.model.as_ref() else {
            return Ok(());
        };
        let prepared = self.prepare_model(model)?;
        if !prepared.is_skinned {
            return Ok(());
        }

        let mut resources = RenderPassResources::default();
        let mesh_render_info = Self::render_info_for_mesh(template_mesh, render_info);
        let render_info = mesh_render_info.as_ref();
        let force_two_sided = should_force_two_sided(template_mesh, render_info);
        let (visibility_alpha, visibility_falloff, is_explored) =
            template_mesh.frozen_fow_visibility().model_uniform_values();

        resources.set_vertex_buffer(render_pass, 0, Arc::clone(&prepared.vertex_buffer));
        if let Some(index_buffer) = prepared.index_buffer.as_ref() {
            resources.set_index_buffer(
                render_pass,
                Arc::clone(index_buffer),
                wgpu::IndexFormat::Uint32,
            );
        }

        let gpu = Arc::clone(&self.gpu_device);
        let result = (|| {
            for pass in &prepared.material_passes {
                let stage_masks = compute_stage_masks(pass);
                let pipeline = self.pipeline_mgr.get_or_create_with_occlusion(
                    &pass.shader,
                    stage_masks.mask,
                    true,
                    render_info.lighting.is_some(),
                    render_info.fog.is_some(),
                    wgpu::PrimitiveTopology::TriangleList,
                    VertexFormat::Skinned,
                    self.color_format,
                    self.depth_format,
                    0,
                    force_two_sided,
                    None,
                );
                let camera_binds =
                    self.bind_camera_dynamic(pipeline.as_ref(), render_info, arena, &mut resources)?;
                resources.retain_buffer(Arc::clone(&camera_binds.buffer));

                let vertex_material = pass.get_vertex_material();
                let (material_diffuse, material_specular, material_emissive) =
                    material_properties(vertex_material);
                let additive_ambient = drawable_additive_ambient(render_info, vertex_material);
                // Per-instance opacity comes from the compute-written normal header.
                let material_overrides = [
                    render_info.alpha_override,
                    render_info.material_pass_alpha_override,
                    render_info.material_pass_emissive_override,
                    0.0,
                ];
                let model_binds = WgpuMaterialBinds::model(
                    self.gpu_device.as_ref(),
                    pipeline.as_ref(),
                    MESH_MODEL_GROUP,
                    &template_mesh.transform,
                    render_info,
                    stage_masks.mask,
                    stage_masks.cube_mask | prepared.stone_mask,
                    stage_masks.hints,
                    stage_masks.alpha_mask,
                    stage_masks.uv_channels,
                    template_mesh.construction_front,
                    material_diffuse,
                    material_specular,
                    material_emissive,
                    material_overrides,
                    additive_ambient,
                    arena,
                    Some(visibility_alpha),
                    Some(visibility_falloff),
                    Some(is_explored),
                    Some(&self.live_csm),
                    &mut self.model_groups,
                )?;
                resources.retain_buffer(Arc::clone(&model_binds.model_buffer));
                resources.retain_buffer(Arc::clone(&model_binds.lighting_buffer));

                let uv_uniform = GpuUvTransformUniform {
                    mapper_meta: [
                        pass.get_mapper_id(),
                        batch.bone_count,
                        batch.header_base,
                        // Compute animation uses the template's uniform fog.
                        // Bit 31 distinguishes it from CPU-packed fog headers.
                        batch.bone_count.saturating_add(2) | (1 << 31),
                    ],
                    mapper_args: [
                        pass.get_mapper_arg(0),
                        pass.get_mapper_arg(1),
                        pass.get_mapper_arg(2),
                        pass.get_mapper_arg(3),
                    ],
                    mapper_float_args: pass.mapper_float_args(),
                    animation: [render_info.time, 0.0, 0.0, 0.0],
                };
                let uv_slice = arena.allocate(
                    self.gpu_device.as_ref(),
                    bytemuck::bytes_of(&uv_uniform),
                    256,
                )?;
                let uv_group = self.gpu_anim_library_mut().get_or_create_output_group(
                    gpu.wgpu_device(),
                    pipeline.as_ref(),
                    MESH_UV_GROUP,
                    &batch.bones_buffer,
                    &uv_slice.buffer,
                    std::mem::size_of::<GpuUvTransformUniform>() as u64,
                );
                resources.retain_buffer(Arc::clone(&batch.bones_buffer));
                resources.retain_buffer(Arc::clone(&uv_slice.buffer));

                let vertex_colors = self.vertex_color_buffers_cached(pass, &mut resources);
                let material_group =
                    self.get_or_create_material_bind_group(
                        &pipeline,
                        pass,
                        vertex_colors,
                        &mut resources,
                    );

                apply_pass_bind_groups(
                    &mut resources,
                    render_pass,
                    pipeline,
                    camera_binds.bind_group,
                    camera_binds.offset,
                    material_group,
                    uv_group,
                    uv_slice.offset as u32,
                    model_binds.bind_group,
                    &model_binds.offsets,
                );
                self.issue_draw_call(&prepared, pass, render_pass, batch.instance_count);

                self.stats.material_passes += 1;
                self.stats.shader_switches += 1;
                if stage_masks.mask != 0 {
                    self.stats.texture_switches += 1;
                }
            }
            self.stats.meshes_rendered += batch.instance_count;
            Ok(())
        })();
        arena.flush(self.gpu_device.as_ref());
        result
    }

    /// Combine consecutive skins of the same opaque material or its
    /// depth-read-only fading variant while preserving established blend order.
    pub(super) fn render_skin_runs(
        &mut self,
        meshes: &[Arc<MeshClass>],
        fading: bool,
        info: &RenderInfoClass,
        pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
    ) -> W3dResult<()> {
        self.render_skin_runs_with_occlusion(meshes, Some(fading), info, pass, arena, resources, None)
    }

    /// Shared instanced skin-run driver for opaque, fading, and occlusion passes.
    /// `fading = None` matches each run's first instance opacity state so mixed
    /// occlusion slices still batch consecutive opaque and fading runs separately.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_skin_runs_with_occlusion(
        &mut self,
        mut meshes: &[Arc<MeshClass>],
        fading: Option<bool>,
        info: &RenderInfoClass,
        pass: &mut wgpu::RenderPass<'_>,
        arena: &mut FrameUniformArena,
        resources: &mut RenderPassResources,
        occlusion_mask: Option<crate::rendering::wgpu_renderer::wgpu_pipeline_manager::OcclusionMaskLayer>,
    ) -> W3dResult<()> {
        // Keep an unbatched reference path for dev GPU comparisons.
        let enabled = !cfg!(debug_assertions) || std::env::var_os("GENERALS_NO_SKIN_BATCH").is_none();
        let has_projected_shroud = occlusion_mask.is_none() && self.projected_shroud.is_some();
        while let Some(first) = meshes.first() {
            let mut count = 1;
            // GPU-culled rigid indirect batches planned before the scene pass
            // opened take precedence: one draw_indexed_indirect replaces the
            // whole run.
            if occlusion_mask.is_none()
                && fading != Some(true)
                && info.additional_material_passes.is_empty()
                && let Some(batch) = self.indirect_batch_for(first)
                && (batch.input_count as usize) <= meshes.len()
            {
                count = batch.input_count as usize;
                resources.skin_count = batch.input_count;
                resources.indirect_batch = Some(batch);
                self.stats.meshes_rendered += (count - 1) as u32;
                self.render_mesh_with_occlusion(
                    first,
                    info,
                    pass,
                    arena,
                    resources,
                    occlusion_mask,
                )?;
                resources.indirect_batch = None;
                resources.clear_skin_batch();
                meshes = &meshes[count..];
                continue;
            }
            if enabled
                && meshes.len() > 1
                && info.additional_material_passes.is_empty()
                && let Some(model) = first.model.as_ref()
                && model.is_skinned()
                && meshes[1].model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                && !self.renderer_3d.as_ref().is_some_and(|r| {
                    DX8FVFCategoryContainer::sorting_for_mesh(r, model.flags, first.get_sort_level())
                })
                && (1..=256).contains(&first.palette_matrices().len())
            {
                let stride = first.palette_matrices().len() + 2;
                let run_fading = fading.unwrap_or_else(|| first.presentation_opacity() < 0.999);
                let first_sort = first.get_sort_level();
                let first_light = first.get_lighting_environment();
                let compatible = |mesh: &MeshClass| {
                    !mesh.is_decal_instance
                        && (mesh.presentation_opacity() < 0.999) == run_fading
                        && mesh.construction_front.is_none()
                        && mesh.uv_offset_override().is_none()
                        && !(has_projected_shroud && mesh.projected_shroud_eligible())
                        && mesh.model.as_ref().is_some_and(|m| Arc::ptr_eq(m, model))
                        && mesh.get_sort_level() == first_sort
                        && mesh.palette_matrices().len() + 2 == stride
                        && match (first_light, mesh.get_lighting_environment()) {
                            (None, None) => true,
                            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || same_draw_lighting(a, b),
                            _ => false,
                        }
                };
                if compatible(first) && compatible(&meshes[1]) {
                    let prepared = self.prepare_model(model)?;
                    if let [material] = prepared.material_passes.as_slice()
                        && material.shader.blend_mode() == MaterialBlendMode::Opaque
                        && prepared.is_skinned
                    {
                        let packed = pack_skin_run_bounded(
                            meshes,
                            compatible,
                            &mut resources.skin_records,
                            &mut resources.skin_pose_offsets,
                            MAX_SKIN_BATCH_MATRICES,
                        );
                        if packed > 1 {
                            count = packed;
                            resources.skin_stride = stride as u32;
                            resources.skin_count = count as u32;
                            self.stats.meshes_rendered += (count - 1) as u32;
                        }
                    }
                }
            }
            self.render_mesh_with_occlusion(
                first,
                info,
                pass,
                arena,
                resources,
                occlusion_mask,
            )?;
            resources.clear_skin_batch();
            meshes = &meshes[count..];
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn shared_pose_keeps_each_units_visibility_and_opacity() {
        use crate::rendering::mesh_system::FrozenFowVisibility;
        let meshes: Vec<_> = [0.25, 0.75].into_iter().map(|alpha| {
            let mut mesh = MeshClass::new();
            mesh.set_bone_palette(vec![Mat4::IDENTITY]);
            mesh.set_presentation_opacity(1.0 - alpha);
            mesh.set_frozen_fow_visibility(FrozenFowVisibility::new(alpha, 0.5, 1.0));
            Arc::new(mesh)
        }).collect();
        let mut records = Vec::new();
        assert_eq!(pack_skin_run_bounded(&meshes, |_| true, &mut records, &mut Vec::new(), 5), 2);
        for (i, alpha) in [0.25, 0.75].into_iter().enumerate() {
            let normal = records[2 * i + 1];
            assert_eq!(normal.x_axis.w, 1.0 - alpha);
            assert_eq!(normal.y_axis.w, alpha);
            assert_eq!(normal.z_axis.w, 1.0);
            assert_eq!(normal.w_axis.w, 4.0);
        }
    }

    #[test]
    fn pack_skin_instances_deduplicates_more_than_four_cycling_poses() {
        let mut records = Vec::new();
        let meshes: Vec<_> = (0..24)
            .map(|i| {
                let mut mesh = MeshClass::new();
                mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
                let pose_id = (i % 6) as f32;
                mesh.set_bone_palette(vec![
                    Mat4::from_translation(Vec3::Y * pose_id),
                    Mat4::from_translation(Vec3::Z * pose_id),
                ]);
                Arc::new(mesh)
            })
            .collect();
        pack_skin_instances(&meshes, &mut records);
        // 24 instances * 2 header matrices + 6 distinct 2-bone palettes.
        assert_eq!(records.len(), 2 * 24 + 6 * 2);
        for (i, mesh) in meshes.iter().enumerate() {
            assert_eq!(records[2 * i], mesh.transform);
            let offset = records[2 * i + 1].w_axis.w as usize;
            let palette = mesh.bone_palette_view().unwrap().matrices;
            assert_eq!(&records[offset..offset + palette.len()], palette);
        }
    }

    #[test]
    fn pack_skin_run_bounded_exceeds_old_cap_when_poses_share_within_budget() {
        let bones = 50usize;
        let stride = bones + 2;
        let old_cap = (MAX_SKIN_BATCH_MATRICES / stride).min(128);
        assert!(old_cap < 128);
        let total = 200usize;
        let meshes: Vec<_> = (0..total)
            .map(|i| {
                let mut mesh = MeshClass::new();
                mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
                let pose_id = (i % 6) as f32;
                mesh.set_bone_palette(vec![Mat4::from_translation(Vec3::Y * pose_id); bones]);
                Arc::new(mesh)
            })
            .collect();
        let mut records = Vec::new();
        let count = pack_skin_run_bounded(&meshes, |_| true, &mut records, &mut Vec::new(), MAX_SKIN_BATCH_MATRICES);
        assert_eq!(count, total);
        assert_eq!(records.len(), 2 * total + 6 * bones);
        assert!(records.len() <= MAX_SKIN_BATCH_MATRICES);
        for (i, mesh) in meshes.iter().enumerate() {
            assert_eq!(records[2 * i], mesh.transform);
            let offset = records[2 * i + 1].w_axis.w as usize;
            let palette = mesh.bone_palette_view().unwrap().matrices;
            assert_eq!(&records[offset..offset + palette.len()], palette);
        }

        // Distinct large poses still stop strictly within MAX_SKIN_BATCH_MATRICES.
        let distinct: Vec<_> = (0..100)
            .map(|i| {
                let mut mesh = MeshClass::new();
                mesh.transform = Mat4::from_translation(Vec3::X * i as f32);
                mesh.set_bone_palette(vec![Mat4::from_translation(Vec3::Y * i as f32); bones]);
                Arc::new(mesh)
            })
            .collect();
        let capped =
            pack_skin_run_bounded(&distinct, |_| true, &mut records, &mut Vec::new(), MAX_SKIN_BATCH_MATRICES);
        assert_eq!(capped, MAX_SKIN_BATCH_MATRICES / stride);
        assert!(records.len() <= MAX_SKIN_BATCH_MATRICES);
    }
}
