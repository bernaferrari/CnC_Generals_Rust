//! GPU-driven visibility culling, persistent instance storage, and indirect draw recording.
//!
//! All GPU buffers, pipelines, and bind groups are owned per [`IndirectDrawSystem`] instance
//! with zero process-global state or thread-local storage. Designed to plug straight into
//! `MeshRenderManager` and `ww3d-gpu`.
//!
//! Shader contract: `shader_system/gpu_cull.wgsl` executes two passes sharing one bind group:
//! 1. `cs_reset_counts` zeroes `indirect_args[proto_id].instance_count` while preserving
//!    `index_count`, `first_index`, `base_vertex`, and `first_instance`.
//! 2. `cs_cull_and_compact` tests every instance's visibility flag, prototype hidden flag,
//!    optional distance cap, and world-space bounding sphere against six normalized frustum
//!    planes (`dot(n, p) + d >= 0` is inside), atomically compacts visible instance indices
//!    into `visible_instance_indices[proto.instance_base + slot]`, and increments
//!    `indirect_args[proto_id].instance_count`.

mod system;
#[cfg(test)]
mod tests;

pub use system::IndirectDrawSystem;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use std::mem::{offset_of, size_of};
use std::ops::Range;

/// WGSL compute shader source for GPU-driven culling and indirect argument compaction.
pub const GPU_CULL_SHADER_SOURCE: &str = include_str!("../../shader_system/gpu_cull.wgsl");

/// Compute workgroup size used by `cs_reset_counts` and `cs_cull_and_compact`.
pub const CULL_WORKGROUP_SIZE: u32 = 64;

/// Instance visibility flag bit inside [`GpuObjectInstance::team_flags`].
/// Instances without this bit set are skipped on both GPU and CPU reference paths.
pub const VISIBLE_BIT: u32 = 1 << 0;

/// Prototype flag bit inside [`GpuMeshPrototype::flags`] that hides the entire draw bucket.
pub const PROTO_FLAG_HIDDEN: u32 = 1 << 0;

/// Default initial grow-only capacity for mesh prototype buckets.
pub const DEFAULT_INITIAL_PROTOTYPES: usize = 64;

/// Default initial grow-only capacity for submitted object instances.
pub const DEFAULT_INITIAL_INSTANCES: usize = 1024;

/// WebGPU `draw_indexed_indirect` argument buffer element (20 bytes, tightly packed).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub struct DrawIndexedIndirectArgs {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub first_instance: u32,
}

/// WebGPU `draw_indirect` argument buffer element (16 bytes, tightly packed).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub struct DrawIndirectArgs {
    pub vertex_count: u32,
    pub instance_count: u32,
    pub first_vertex: u32,
    pub first_instance: u32,
}

/// Shared mesh draw bucket descriptor consumed by `gpu_cull.wgsl` (48 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuMeshPrototype {
    pub index_count: u32,
    pub first_index: u32,
    pub base_vertex: i32,
    pub bounding_radius: f32,
    pub local_center: [f32; 3],
    pub max_instances: u32,
    pub instance_base: u32,
    pub flags: u32,
    pub _pad: [u32; 2],
}

impl GpuMeshPrototype {
    /// Construct a visible prototype bucket descriptor with zero padding.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        index_count: u32,
        first_index: u32,
        base_vertex: i32,
        local_center: [f32; 3],
        bounding_radius: f32,
        max_instances: u32,
        instance_base: u32,
        flags: u32,
    ) -> Self {
        Self {
            index_count,
            first_index,
            base_vertex,
            bounding_radius,
            local_center,
            max_instances,
            instance_base,
            flags,
            _pad: [0; 2],
        }
    }

    /// Build the initial [`DrawIndexedIndirectArgs`] seeded when uploading this prototype.
    /// `first_instance` is set to `instance_base` so vertex shaders can index
    /// `visible_instance_indices[@builtin(instance_index)]` directly.
    pub fn initial_indirect_args(&self) -> DrawIndexedIndirectArgs {
        DrawIndexedIndirectArgs {
            index_count: self.index_count,
            instance_count: 0,
            first_index: self.first_index,
            base_vertex: self.base_vertex,
            first_instance: self.instance_base,
        }
    }
}

/// Compact world-space object instance (64 bytes, 16-byte aligned — one cache line).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuObjectInstance {
    /// World-space position in `xyz`, uniform scale in `w`.
    pub position_scale: [f32; 4],
    /// Unit orientation quaternion `[x, y, z, w]`.
    pub rot_quat: [f32; 4],
    /// World-space bounding sphere center in `xyz`, world-space radius in `w`.
    pub bounds_center_radius: [f32; 4],
    /// Packed team metadata and instance flags (bit 0 = [`VISIBLE_BIT`]).
    pub team_flags: u32,
    /// Index into the `prototypes` storage buffer.
    pub prototype_id: u32,
    /// Caller-defined payload (e.g. damage tint, animation phase, LOD bias).
    pub custom_data: [u32; 2],
}

impl GpuObjectInstance {
    /// Construct an instance from TRS transform and prototype local bounding sphere.
    #[allow(clippy::too_many_arguments)]
    pub fn from_transform(
        position: Vec3,
        rotation: Quat,
        scale: f32,
        prototype: &GpuMeshPrototype,
        prototype_id: u32,
        team_flags: u32,
        custom_data: [u32; 2],
    ) -> Self {
        let local_center = Vec3::from_array(prototype.local_center) * scale;
        let world_center = position + rotation * local_center;
        let world_radius = prototype.bounding_radius.max(0.0) * scale.abs();
        Self {
            position_scale: [position.x, position.y, position.z, scale],
            rot_quat: rotation.to_array(),
            bounds_center_radius: [world_center.x, world_center.y, world_center.z, world_radius],
            team_flags,
            prototype_id,
            custom_data,
        }
    }

    /// Construct an instance with an explicit world-space bounding sphere.
    #[allow(clippy::too_many_arguments)]
    pub fn with_bounds(
        position_scale: [f32; 4],
        rot_quat: [f32; 4],
        bounds_center_radius: [f32; 4],
        team_flags: u32,
        prototype_id: u32,
        custom_data: [u32; 2],
    ) -> Self {
        Self {
            position_scale,
            rot_quat,
            bounds_center_radius,
            team_flags,
            prototype_id,
            custom_data,
        }
    }
}

/// Uniform parameters for `gpu_cull.wgsl` (128 bytes, 16-byte aligned).
///
/// Frustum planes are ordered `[left, right, bottom, top, near, far]` and normalized
/// so that `dot(plane.xyz, point) + plane.w >= 0.0` denotes the interior half-space
/// (matching WWMath/W3D normal-signed-distance convention with `d = -D`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct CullUniforms {
    pub planes: [[f32; 4]; 6],
    pub camera_pos_and_max_dist: [f32; 4],
    pub object_count: u32,
    pub prototype_count: u32,
    pub enable_distance_cull: u32,
    pub pad: u32,
}

impl CullUniforms {
    fn from_planes(
        planes: [[f32; 4]; 6],
        camera_pos: Vec3,
        max_draw_distance: Option<f32>,
        object_count: u32,
        prototype_count: u32,
    ) -> Self {
        let (max_dist, enable_distance_cull) = match max_draw_distance {
            Some(dist) => (dist, 1),
            None => (0.0, 0),
        };
        Self {
            planes,
            camera_pos_and_max_dist: [camera_pos.x, camera_pos.y, camera_pos.z, max_dist],
            object_count,
            prototype_count,
            enable_distance_cull,
            pad: 0,
        }
    }

    /// Extract normalized world-space frustum planes from a view-projection matrix
    /// using WebGPU/DirectX `[0, 1]` NDC depth range (`glam::Mat4::perspective_rh` /
    /// `orthographic_rh`).
    pub fn from_view_proj(
        view_proj: &Mat4,
        camera_pos: Vec3,
        max_draw_distance: Option<f32>,
        object_count: u32,
        prototype_count: u32,
    ) -> Self {
        Self::from_planes(
            extract_frustum_planes_zo(view_proj),
            camera_pos,
            max_draw_distance,
            object_count,
            prototype_count,
        )
    }

    /// Build uniforms from an existing [`crate::rendering::frustum::FrustumClass`].
    ///
    /// `ww3d_collision::Plane` stores `N·P = D` (`distance_to_point = N·P - D`),
    /// whereas `CullUniforms` stores `d = -D` so `dot(n, p) + d >= 0` is inside.
    pub fn from_frustum(
        frustum: &crate::rendering::frustum::FrustumClass,
        camera_pos: Vec3,
        max_draw_distance: Option<f32>,
        object_count: u32,
        prototype_count: u32,
    ) -> Self {
        let mut planes = [[0.0; 4]; 6];
        for (dst, src) in planes.iter_mut().zip(frustum.planes.iter()) {
            *dst = normalize_plane([src.normal.x, src.normal.y, src.normal.z, -src.distance]);
        }
        Self::from_planes(planes, camera_pos, max_draw_distance, object_count, prototype_count)
    }
}

/// Runtime counters for indirect culling submissions and buffer churn.
///
/// `visible_instances` is not populated synchronously by GPU dispatches to avoid
/// stalling the GPU queue; it tracks CPU reference evaluations or caller-supplied
/// readback counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CullStats {
    pub submitted_instances: u32,
    pub visible_instances: u32,
    pub draw_buckets: u32,
    pub buffer_reallocations: u64,
}

// Compile-time ABI assertions matching WGSL struct layout byte-for-byte.
const _: () = {
    assert!(size_of::<DrawIndexedIndirectArgs>() == 20);
    assert!(align_of::<DrawIndexedIndirectArgs>() == 4);
    assert!(offset_of!(DrawIndexedIndirectArgs, index_count) == 0);
    assert!(offset_of!(DrawIndexedIndirectArgs, instance_count) == 4);
    assert!(offset_of!(DrawIndexedIndirectArgs, first_index) == 8);
    assert!(offset_of!(DrawIndexedIndirectArgs, base_vertex) == 12);
    assert!(offset_of!(DrawIndexedIndirectArgs, first_instance) == 16);

    assert!(size_of::<DrawIndirectArgs>() == 16);
    assert!(align_of::<DrawIndirectArgs>() == 4);
    assert!(offset_of!(DrawIndirectArgs, vertex_count) == 0);
    assert!(offset_of!(DrawIndirectArgs, instance_count) == 4);
    assert!(offset_of!(DrawIndirectArgs, first_vertex) == 8);
    assert!(offset_of!(DrawIndirectArgs, first_instance) == 12);

    assert!(size_of::<GpuMeshPrototype>() == 48);
    assert!(align_of::<GpuMeshPrototype>() == 16);
    assert!(offset_of!(GpuMeshPrototype, index_count) == 0);
    assert!(offset_of!(GpuMeshPrototype, first_index) == 4);
    assert!(offset_of!(GpuMeshPrototype, base_vertex) == 8);
    assert!(offset_of!(GpuMeshPrototype, bounding_radius) == 12);
    assert!(offset_of!(GpuMeshPrototype, local_center) == 16);
    assert!(offset_of!(GpuMeshPrototype, max_instances) == 28);
    assert!(offset_of!(GpuMeshPrototype, instance_base) == 32);
    assert!(offset_of!(GpuMeshPrototype, flags) == 36);
    assert!(offset_of!(GpuMeshPrototype, _pad) == 40);

    assert!(size_of::<GpuObjectInstance>() == 64);
    assert!(align_of::<GpuObjectInstance>() == 16);
    assert!(offset_of!(GpuObjectInstance, position_scale) == 0);
    assert!(offset_of!(GpuObjectInstance, rot_quat) == 16);
    assert!(offset_of!(GpuObjectInstance, bounds_center_radius) == 32);
    assert!(offset_of!(GpuObjectInstance, team_flags) == 48);
    assert!(offset_of!(GpuObjectInstance, prototype_id) == 52);
    assert!(offset_of!(GpuObjectInstance, custom_data) == 56);

    assert!(size_of::<CullUniforms>() == 128);
    assert!(align_of::<CullUniforms>() == 16);
    assert!(offset_of!(CullUniforms, planes) == 0);
    assert!(offset_of!(CullUniforms, camera_pos_and_max_dist) == 96);
    assert!(offset_of!(CullUniforms, object_count) == 112);
    assert!(offset_of!(CullUniforms, prototype_count) == 116);
    assert!(offset_of!(CullUniforms, enable_distance_cull) == 120);
    assert!(offset_of!(CullUniforms, pad) == 124);
};

/// Normalize a plane `[nx, ny, nz, d]` by `length(n)`.
/// Returns `[0.0; 4]` if the normal is degenerate to avoid NaNs.
pub fn normalize_plane(plane: [f32; 4]) -> [f32; 4] {
    let len = Vec3::new(plane[0], plane[1], plane[2]).length();
    if len > 1e-12 {
        plane.map(|c| c / len)
    } else {
        [0.0; 4]
    }
}

/// Extract 6 normalized frustum planes `[left, right, bottom, top, near, far]`
/// for `[0, 1]` NDC depth range (WebGPU/DirectX/Metal).
///
/// Each plane satisfies `dot(plane.xyz, p) + plane.w >= 0.0` for points inside the frustum.
pub fn extract_frustum_planes_zo(view_proj: &Mat4) -> [[f32; 4]; 6] {
    let r0 = view_proj.row(0);
    let r1 = view_proj.row(1);
    let r2 = view_proj.row(2);
    let r3 = view_proj.row(3);

    [
        normalize_plane((r3 + r0).to_array()), // left:   x >= -w
        normalize_plane((r3 - r0).to_array()), // right:  x <=  w
        normalize_plane((r3 + r1).to_array()), // bottom: y >= -w
        normalize_plane((r3 - r1).to_array()), // top:    y <=  w
        normalize_plane(r2.to_array()),        // near:   z >=  0
        normalize_plane((r3 - r2).to_array()), // far:    z <=  w
    ]
}

/// Coalescing tracker for dirty element ranges so only changed slices are uploaded
/// via `queue.write_buffer`.
#[derive(Clone, Debug, Default)]
pub struct DirtyRangeTracker {
    ranges: Vec<Range<usize>>,
    merge_gap: usize,
}

impl DirtyRangeTracker {
    /// Create a tracker that merges overlapping and directly adjacent ranges.
    pub fn new() -> Self {
        Self::with_merge_gap(0)
    }

    /// Create a tracker that also coalesces ranges separated by at most `merge_gap` elements.
    pub fn with_merge_gap(merge_gap: usize) -> Self {
        Self {
            ranges: Vec::new(),
            merge_gap,
        }
    }

    /// Mark a single element index as dirty.
    pub fn mark_index(&mut self, index: usize) {
        if let Some(end) = index.checked_add(1) {
            self.mark_range(index..end);
        }
    }

    /// Mark a half-open element range as dirty, maintaining sorted disjoint coalesced spans.
    pub fn mark_range(&mut self, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let mut merged = range;
        let gap = self.merge_gap;

        let mut i = 0;
        while i < self.ranges.len() {
            let cur = &self.ranges[i];
            if cur.end.saturating_add(gap) < merged.start {
                i += 1;
                continue;
            }
            if merged.end.saturating_add(gap) < cur.start {
                break;
            }
            merged.start = merged.start.min(cur.start);
            merged.end = merged.end.max(cur.end);
            self.ranges.remove(i);
        }
        self.ranges.insert(i, merged);
    }

    /// Current sorted, disjoint dirty element ranges.
    pub fn ranges(&self) -> &[Range<usize>] {
        &self.ranges
    }

    /// True if no elements are currently marked dirty.
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Total count of elements across all coalesced ranges.
    pub fn total_dirty_elements(&self) -> usize {
        self.ranges.iter().map(|r| r.end - r.start).sum()
    }

    /// Total byte footprint covered by all coalesced ranges for `elem_size`-byte elements.
    pub fn coalesced_bytes(&self, elem_size: usize) -> usize {
        self.total_dirty_elements().saturating_mul(elem_size)
    }

    /// Drop or truncate ranges beyond `len`.
    pub fn clamp_to(&mut self, len: usize) {
        self.ranges.retain_mut(|r| {
            if r.start >= len {
                return false;
            }
            r.end = r.end.min(len);
            r.start < r.end
        });
    }

    /// Take all coalesced dirty ranges, leaving the tracker empty.
    pub fn take(&mut self) -> Vec<Range<usize>> {
        std::mem::take(&mut self.ranges)
    }

    /// Clear all pending dirty ranges without releasing backing storage.
    pub fn clear(&mut self) {
        self.ranges.clear();
    }
}

/// Summary returned by [`IndirectDrawSystem::flush_dirty_instances`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirtyUploadReport {
    pub ranges_uploaded: usize,
    pub elements_uploaded: usize,
    pub bytes_uploaded: usize,
}

/// Output produced by the CPU reference culling mirror [`cull_instances_cpu`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuCullResult {
    pub indirect_args: Vec<DrawIndexedIndirectArgs>,
    pub visible_instance_indices: Vec<u32>,
    pub total_visible: u32,
}

/// Test a world-space sphere against six normalized planes (`dot(n, p) + d >= 0` is inside).
#[inline]
pub fn sphere_in_frustum(planes: &[[f32; 4]; 6], center: Vec3, radius: f32) -> bool {
    let r = radius.max(0.0);
    planes
        .iter()
        .all(|p| Vec3::new(p[0], p[1], p[2]).dot(center) + p[3] >= -r)
}

/// Pure-Rust reference mirror of `shader_system/gpu_cull.wgsl` for differential parity tests.
pub fn cull_instances_cpu(
    uniforms: &CullUniforms,
    prototypes: &[GpuMeshPrototype],
    instances: &[GpuObjectInstance],
) -> CpuCullResult {
    let proto_limit = (uniforms.prototype_count as usize).min(prototypes.len());
    let obj_limit = (uniforms.object_count as usize).min(instances.len());

    let mut indirect_args: Vec<DrawIndexedIndirectArgs> = prototypes
        .iter()
        .map(GpuMeshPrototype::initial_indirect_args)
        .collect();
    let mut visible_instance_indices = vec![0u32; required_visible_index_capacity(prototypes)];

    let cam_pos = Vec3::new(
        uniforms.camera_pos_and_max_dist[0],
        uniforms.camera_pos_and_max_dist[1],
        uniforms.camera_pos_and_max_dist[2],
    );
    let max_dist = uniforms.camera_pos_and_max_dist[3];

    for (instance_index, inst) in instances.iter().take(obj_limit).enumerate() {
        if (inst.team_flags & VISIBLE_BIT) == 0 {
            continue;
        }
        let proto_id = inst.prototype_id as usize;
        if proto_id >= proto_limit {
            continue;
        }
        let proto = &prototypes[proto_id];
        if (proto.flags & PROTO_FLAG_HIDDEN) != 0 || proto.max_instances == 0 {
            continue;
        }

        let center = Vec3::new(
            inst.bounds_center_radius[0],
            inst.bounds_center_radius[1],
            inst.bounds_center_radius[2],
        );
        let radius = inst.bounds_center_radius[3].max(0.0);

        if uniforms.enable_distance_cull != 0 {
            let to_cam = center - cam_pos;
            let limit = (max_dist + radius).max(0.0);
            if max_dist < -radius || to_cam.dot(to_cam) > limit * limit {
                continue;
            }
        }

        if !sphere_in_frustum(&uniforms.planes, center, radius) {
            continue;
        }

        let args = &mut indirect_args[proto_id];
        let slot = args.instance_count;
        if slot < proto.max_instances {
            let out_index = proto.instance_base.saturating_add(slot) as usize;
            if let Some(dst) = visible_instance_indices.get_mut(out_index) {
                *dst = instance_index as u32;
            }
            args.instance_count = slot + 1;
        }
    }

    let total_visible = indirect_args
        .iter()
        .take(proto_limit)
        .map(|a| a.instance_count)
        .sum();

    CpuCullResult {
        indirect_args,
        visible_instance_indices,
        total_visible,
    }
}

pub(super) fn required_visible_index_capacity(prototypes: &[GpuMeshPrototype]) -> usize {
    prototypes
        .iter()
        .map(|p| (p.instance_base as usize).saturating_add(p.max_instances as usize))
        .max()
        .unwrap_or(0)
}
