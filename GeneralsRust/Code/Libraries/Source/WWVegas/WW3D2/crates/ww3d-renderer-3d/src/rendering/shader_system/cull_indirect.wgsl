// GPU frustum visibility culling + indirect-draw compaction.
//
// One invocation per submitted instance. Visible instances append their two
// header matrices (world, normal/anim) to the batch's dense output span in
// `visible_instances` and atomically bump the batch's indirect instance
// count. Culled instances leave no trace, so the render pass draws exactly
// the visible set with one draw_indexed_indirect per detail level.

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
    palette_base: u32,
    pad2: u32,
    view_projection: mat4x4f,
    viewport: vec4f, // pixel origin and size, including the tactical inset
};

@group(0) @binding(0)
var<uniform> cull: CullUniforms;

@group(0) @binding(1)
var<storage, read> inputs: array<GpuInstanceInput>;

@group(0) @binding(2)
var<storage, read_write> visible_instances: array<mat4x4<f32>>;

@group(0) @binding(3)
var<storage, read_write> indirect_args: array<DrawIndexedIndirectArgs>;

@group(1) @binding(0) var foundation: texture_depth_2d;

fn interpolated(idx: u32) -> GpuInstanceInput {
    var inst = inputs[idx];
    let bones = inst.batch_meta.z >> 2u;
    if bones != 0u {
        // W3D HRawAnim uses nearest-even frames. The CPU has already handled
        // looping and selected an even-aligned slice of the authored clip.
        let phase = inst.world[0].w;
        inst.world[0].w = 0.;
        let offset = arrayLength(&visible_instances) - u32(inst.normal_and_anim[3].w);
        inst.normal_and_anim[3].w = f32(offset + u32(round(phase)) * bones - cull.palette_base);
    }
    if (inst.batch_meta.z & 1u) != 0u {
        inst.world[3] += vec4f(inst.normal_and_anim[3].xyz * cull.frame_lag, 0.);
        inst.normal_and_anim[3] = vec4f(0., 0., 0., inst.normal_and_anim[3].w);
    }
    return inst;
}

fn in_frustum(inst: GpuInstanceInput) -> bool {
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
                return false;
            }
        }
    }
    return true;
}

// Sparse depth test on the current ground pass. A center sample only
// rejects the *test*. Proving occlusion requires the entire footprint.
// Never sample an old view or spend a full-screen reduction on open ground.
fn hidden(inst: GpuInstanceInput, clip: mat4x4f) -> bool {
    let radius = inst.local_sphere.w;
    if !(radius > 0.) { return false; }
    let c = clip * vec4f(inst.local_sphere.xyz, 1.);
    let rows = transpose(clip);
    let w_min = c.w - radius * length(rows[3].xyz);
    if !(w_min > 0.001) { return false; }
    let n = c.xyz / c.w;
    // For any point p in the local sphere, bound each component of
    // (clip(p).xyz / clip(p).w - n) with the support of its linear form.
    let r = radius / w_min * vec3f(
        length(rows[0].xyz - n.x * rows[3].xyz),
        length(rows[1].xyz - n.y * rows[3].xyz),
        length(rows[2].xyz - n.z * rows[3].xyz));
    let front = n.z - r.z - 1.e-5;
    if !(front > 0.) { return false; }
    let size = cull.viewport.zw * 0.5;
    let center = cull.viewport.xy + (vec2f(1.) + vec2f(n.x, -n.y)) * size;
    let extent = r.xy * size + vec2f(1.);
    // Bound per-lane work. The rasterizer handles large foreground models.
    if !all(extent <= vec2f(32.)) { return false; }
    let lo = vec2i(floor(center - extent));
    let hi = vec2i(ceil(center + extent));
    if any(lo < vec2i(0)) || any(hi > vec2i(textureDimensions(foundation))) { return false; }
    if !(textureLoad(foundation, vec2i(center), 0) < front) { return false; }
    for (var y = lo.y; y < hi.y; y++) {
        for (var x = lo.x; x < hi.x; x++) {
            if !(textureLoad(foundation, vec2i(x, y), 0) < front) { return false; }
        }
    }
    return true;
}

// Project the bind-space root, independent of moving limbs and weapon poses.
// At 6.5 pixels per model unit the field skin is about 90 pixels tall.
// Near-plane crossings and missing viewport sizes keep full detail.
fn use_distant(clip: mat4x4f) -> bool {
    let root = clip[3];
    if !(root.w > .001) || any(cull.viewport.zw <= vec2f(0.)) { return false; }
    let rows = transpose(clip);
    let n = root.xy / root.w;
    let pixels = cull.viewport.zw * (.5 / root.w) * vec2f(
        length(rows[0].xyz - n.x * rows[3].xyz),
        length(rows[1].xyz - n.y * rows[3].xyz));
    return all(pixels <= vec2f(6.5));
}

fn compact(inst: GpuInstanceInput, distant: bool) {
    let batch_idx = inst.batch_meta.x + u32(distant);
    let out_base = inst.batch_meta.y + select(0u, 2u * inst.batch_meta.w, distant);
    let slot = atomicAdd(&indirect_args[batch_idx].instance_count, 1u);
    let dst = out_base + slot * 2u;
    visible_instances[dst] = inst.world;
    var header = inst.normal_and_anim;
    if (inst.batch_meta.z & 2u) != 0u {
        // Near and distant draws both index relative to the same batch.
        header[3].w += f32(cull.palette_base - inst.batch_meta.y);
    }
    visible_instances[dst + 1u] = header;
}

@compute @workgroup_size(64)
fn cs_cull(@builtin(global_invocation_id) gid: vec3u) {
    if gid.x >= cull.instance_count { return; }
    let inst = interpolated(gid.x);
    if !in_frustum(inst) { return; }
    compact(inst, inst.batch_meta.w != 0u && use_distant(cull.view_projection * inst.world));
}

@compute @workgroup_size(64)
fn cs_depth(@builtin(global_invocation_id) gid: vec3u) {
    if gid.x >= cull.instance_count { return; }
    let inst = interpolated(gid.x);
    if !in_frustum(inst) { return; }
    let clip = cull.view_projection * inst.world;
    if !hidden(inst, clip) {
        compact(inst, inst.batch_meta.w != 0u && use_distant(clip));
    }
}
