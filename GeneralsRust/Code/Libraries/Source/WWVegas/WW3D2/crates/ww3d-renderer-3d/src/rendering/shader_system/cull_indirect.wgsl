// GPU frustum visibility culling + indirect-draw compaction.
//
// One invocation per submitted instance. Visible instances append their two
// header matrices (world, normal/anim) to the batch's dense output span in
// `visible_instances` and atomically bump the batch's indirect instance
// count. Culled instances leave no trace, so the render pass draws exactly
// the visible set with one draw_indexed_indirect per batch.

struct GpuInstanceInput {
    world: mat4x4<f32>,
    normal_and_anim: mat4x4<f32>,
    local_sphere: vec4<f32>,
    batch_meta: vec4<u32>,
};

struct DrawIndexedIndirectArgs {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
};

struct CullUniforms {
    planes: array<vec4<f32>, 6>,
    instance_count: u32,
    frame_lag: f32,
    pad1: u32,
    pad2: u32,
};

@group(0) @binding(0)
var<uniform> cull: CullUniforms;

@group(0) @binding(1)
var<storage, read> inputs: array<GpuInstanceInput>;

@group(0) @binding(2)
var<storage, read_write> visible_instances: array<mat4x4<f32>>;

@group(0) @binding(3)
var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>;

@compute @workgroup_size(64)
fn cs_cull(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if idx >= cull.instance_count {
        return;
    }
    var inst = inputs[idx];
    if (inst.batch_meta.z & 1u) != 0u {
        inst.world[3] += vec4f(inst.normal_and_anim[3].xyz * cull.frame_lag, 0.);
        inst.normal_and_anim[3] = vec4f(0., 0., 0., 1.);
    }
    var visible = true;
    if inst.local_sphere.w > 0.0 {
        let center = (inst.world * vec4<f32>(inst.local_sphere.xyz, 1.0)).xyz;
        // Project the sphere on each clip plane in local space. This is
        // conservative under shear as well as nonuniform scale, including
        // inherited transforms on attached W3D children.
        let basis = mat3x3f(inst.world[0].xyz, inst.world[1].xyz, inst.world[2].xyz);
        for (var p = 0u; p < 6u; p = p + 1u) {
            let plane = cull.planes[p];
            let distance = dot(plane.xyz, center) + plane.w;
            let axis = plane.xyz * basis;
            if distance < 0. && distance * distance > inst.local_sphere.w * inst.local_sphere.w * dot(axis, axis) {
                visible = false;
                break;
            }
        }
    }
    if visible {
        let batch_idx = inst.batch_meta.x;
        let out_base = inst.batch_meta.y;
        let slot = atomicAdd(&indirect_args[batch_idx].instance_count, 1u);
        let dst = out_base + slot * 2u;
        visible_instances[dst] = inst.world;
        visible_instances[dst + 1u] = inst.normal_and_anim;
    }
}
