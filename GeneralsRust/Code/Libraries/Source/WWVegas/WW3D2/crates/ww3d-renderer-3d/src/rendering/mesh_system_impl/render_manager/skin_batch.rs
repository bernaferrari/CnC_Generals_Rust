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
use crate::rendering::wgpu_renderer::gpu_anim_library::{AnimClipDesc, AnimInstanceParams, GpuAnimLibrary, GpuAnimOutput};
use crate::rendering::wgpu_renderer::wgpu_material_binds::{WgpuMaterialBinds, same_draw_lighting};
use crate::rendering::wgpu_renderer::wgpu_pipeline_manager::{
    MESH_MODEL_GROUP, MESH_UV_GROUP, VertexFormat,
};
use glam::Mat4;
use std::collections::HashMap;
use std::sync::Arc;
use ww3d_core::errors::W3DResult as W3dResult;

/// Upper bound on packed `Mat4` elements per CPU skin batch (256 KiB).
const MAX_SKIN_BATCH_MATRICES: usize = 4096;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GpuUvTransformUniform {
    mapper_meta: [u32; 4],
    mapper_args: [i32; 4],
    mapper_float_args: [f32; 4],
    animation: [f32; 4],
}
const _: () = assert!(std::mem::size_of::<GpuUvTransformUniform>() == 64);

/// Hash the palette once, even when the table grows. Equality still compares
/// every byte, so a checksum collision never shares a different skeleton.
#[derive(PartialEq, Eq)]
struct PoseKey<'a> {
    fingerprint: u32,
    bytes: &'a [u8],
}

impl std::hash::Hash for PoseKey<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u32(self.fingerprint);
    }
}

/// One exact pose per upload. The borrowed keys keep every source alive
/// until packing ends. Shared W3D palettes bypass byte hashing after their
/// first reference, including references in other material and LOD runs.
#[derive(Default)]
pub(super) struct PoseTable<'a> {
    shared: HashMap<(*const Mat4, usize), usize>,
    distinct: HashMap<PoseKey<'a>, usize>,
}

impl<'a> PoseTable<'a> {
    pub(super) fn intern(
        &mut self,
        records: &mut Vec<Mat4>,
        pose: &'a [Mat4],
        limit: usize,
    ) -> Option<usize> {
        if records.len() > limit {
            return None;
        }
        let key = (pose.as_ptr(), pose.len());
        if let Some(&offset) = self.shared.get(&key) {
            return Some(offset);
        }
        let bytes = bytemuck::cast_slice(pose);
        let slot = self.distinct.entry(PoseKey {
            fingerprint: crc32fast::hash(bytes),
            bytes,
        });
        let offset = match slot {
            std::collections::hash_map::Entry::Occupied(hit) => *hit.get(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                if pose.len() > limit - records.len() {
                    return None;
                }
                let start = records.len();
                records.extend_from_slice(pose);
                slot.insert(start);
                start
            }
        };
        self.shared.insert(key, offset);
        Some(offset)
    }
}

#[cfg(test)]
pub(super) fn pack_skin_instances(meshes: &[Arc<MeshClass>], records: &mut Vec<Mat4>) {
    let count = pack_skin_run_bounded(meshes, |_| true, records, &mut Vec::new(), usize::MAX);
    assert_eq!(count, meshes.len());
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
    let mut poses = PoseTable::default();
    for mesh in meshes {
        if !compatible(mesh) {
            break;
        }
        let pose = mesh.palette_matrices();
        let Some(limit) = max_matrices.checked_sub(2 * (offsets.len() + 1)) else {
            break;
        };
        let Some(pose_offset) = poses.intern(records, pose, limit) else {
            break;
        };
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
            // opened take precedence, with one draw per detail level.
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
    fn matching_fingerprints_still_require_identical_palette_bytes() {
        let mut poses = HashMap::new();
        let bytes = [0u8, 1, 2, 3];
        for (i, entry) in bytes.iter().enumerate() {
            poses.insert(PoseKey { fingerprint: 7, bytes: std::slice::from_ref(entry) }, i);
        }
        assert_eq!(poses.len(), 4);
        assert_eq!(poses[&PoseKey { fingerprint: 7, bytes: &[2] }], 2);
    }

    #[test]
    fn scene_poses_cross_runs_without_aliasing_prefixes_or_distinct_bits() {
        let mut poses = PoseTable::default();
        let mut records = Vec::new();
        let pair = [Mat4::IDENTITY, Mat4::ZERO];
        let copy = pair;
        let mut signed = Mat4::IDENTITY;
        signed.w_axis.x = -0.;
        assert_eq!(poses.intern(&mut records, &pair, 2), Some(0));
        assert_eq!(poses.intern(&mut records, &pair, 2), Some(0));
        assert_eq!(poses.intern(&mut records, &copy, 2), Some(0));
        assert_eq!(poses.intern(&mut records, &pair[..1], 2), None);
        assert_eq!(poses.intern(&mut records, &pair[..1], 4), Some(2));
        assert_eq!(poses.intern(&mut records, std::slice::from_ref(&signed), 4), Some(3));
        assert_eq!(records.len(), 4);
        assert_eq!(poses.intern(&mut records, &pair, 3), None);
    }

}
