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

/// Instance visibility flag bit inside [`GpuObjectInstance::team_flags`].
/// Instances without this bit set are skipped on both GPU and CPU reference paths.
pub const VISIBLE_BIT: u32 = 1 << 0;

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

