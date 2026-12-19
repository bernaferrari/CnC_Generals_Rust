// Track 4: GPU-driven frustum + distance + flag culling and indirect argument compaction.
//
// All struct layouts are verified byte-for-byte against `wgpu_renderer/indirect_draw.rs`
// via Naga reflection tests.
//
// Frustum plane convention: normalized `vec4f(nx, ny, nz, d)` where
// `dot(n, p) + d >= 0.0` is inside the frustum.

const WORKGROUP_SIZE: u32 = 64u;
const VISIBLE_BIT: u32 = 1u;
const PROTO_FLAG_HIDDEN: u32 = 1u;

struct DrawIndexedIndirectArgs {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

struct GpuMeshPrototype {
    index_count: u32,
    first_index: u32,
    base_vertex: i32,
    bounding_radius: f32,
    local_center: vec3f,
    max_instances: u32,
    instance_base: u32,
    flags: u32,
    _pad0: u32,
    _pad1: u32,
};

struct GpuObjectInstance {
    position_scale: vec4f,
    rot_quat: vec4f,
    bounds_center_radius: vec4f,
    team_flags: u32,
    prototype_id: u32,
    custom_data: vec2u,
};

struct CullUniforms {
    planes: array<vec4f, 6>,
    camera_pos_and_max_dist: vec4f,
    object_count: u32,
    prototype_count: u32,
    enable_distance_cull: u32,
    pad: u32,
};

@group(0) @binding(0) var<uniform> uniforms: CullUniforms;
@group(0) @binding(1) var<storage, read> prototypes: array<GpuMeshPrototype>;
@group(0) @binding(2) var<storage, read> input_instances: array<GpuObjectInstance>;
@group(0) @binding(3) var<storage, read_write> visible_instance_indices: array<u32>;
@group(0) @binding(4) var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>;

fn sphere_in_frustum(center: vec3f, radius: f32) -> bool {
    for (var i = 0u; i < 6u; i = i + 1u) {
        let plane = uniforms.planes[i];
        let dist = dot(plane.xyz, center) + plane.w;
        if (dist < -radius) {
            return false;
        }
    }
    return true;
}

@compute @workgroup_size(64)
fn cs_reset_counts(@builtin(global_invocation_id) gid: vec3u) {
    let proto_id = gid.x;
    if (proto_id >= uniforms.prototype_count) {
        return;
    }
    // Preserve index_count, first_index, base_vertex, and first_instance.
    atomicStore(&indirect_args[proto_id].instance_count, 0u);
}

@compute @workgroup_size(64)
fn cs_cull_and_compact(@builtin(global_invocation_id) gid: vec3u) {
    let instance_index = gid.x;
    if (instance_index >= uniforms.object_count) {
        return;
    }

    let inst = input_instances[instance_index];
    if ((inst.team_flags & VISIBLE_BIT) == 0u) {
        return;
    }

    let proto_id = inst.prototype_id;
    if (proto_id >= uniforms.prototype_count) {
        return;
    }

    let proto = prototypes[proto_id];
    if ((proto.flags & PROTO_FLAG_HIDDEN) != 0u || proto.max_instances == 0u) {
        return;
    }

    let center = inst.bounds_center_radius.xyz;
    let radius = max(inst.bounds_center_radius.w, 0.0);

    if (uniforms.enable_distance_cull != 0u) {
        let max_dist = uniforms.camera_pos_and_max_dist.w;
        let to_cam = center - uniforms.camera_pos_and_max_dist.xyz;
        let limit = max(max_dist + radius, 0.0);
        if (max_dist < -radius || dot(to_cam, to_cam) > limit * limit) {
            return;
        }
    }

    if (!sphere_in_frustum(center, radius)) {
        return;
    }

    let slot = atomicAdd(&indirect_args[proto_id].instance_count, 1u);
    if (slot < proto.max_instances) {
        let out_index = proto.instance_base + slot;
        if (out_index >= proto.instance_base && out_index < arrayLength(&visible_instance_indices)) {
            visible_instance_indices[out_index] = instance_index;
        }
    } else {
        // Guarantee final instance_count never exceeds proto.max_instances once
        // all workgroups finish (safe lock-free clamp: atomicMin never drops
        // below max_instances, and the last atomicAdd returned >= max_instances).
        atomicMin(&indirect_args[proto_id].instance_count, proto.max_instances);
    }
}
