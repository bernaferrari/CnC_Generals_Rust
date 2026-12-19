// GPU skeletal animation sampling & forward-kinematics compute kernel.
//
// Evaluates one soldier/unit instance per thread in topological bone order so
// parent transforms are already written to that thread's disjoint output slice
// with no workgroup barriers or fixed max-bone array.
//
// Struct layouts match `wgpu_renderer/gpu_anim_library.rs` byte-for-byte:
//   - DispatchUniforms:   32 bytes (align 16)
//   - GpuClipHeader:      32 bytes (align 16)
//   - GpuBonePose:        32 bytes (align 16)
//   - AnimInstanceParams: 128 bytes (align 16)

const NO_INDEX: u32 = 0xFFFFFFFFu;
const LOOP_MODE_CLAMP: u32 = 0u;
const LOOP_MODE_LOOP: u32 = 1u;
const LOOP_MODE_PING_PONG: u32 = 2u;

const DISPATCH_FLAG_WRITE_HEADERS: u32 = 1u;
const ANIM_FLAG_INDEPENDENT_BLEND_TIME: u32 = 1u;
const ANIM_FLAG_APPLY_WORLD: u32 = 2u;

// Procedural rifle-recoil displacement (local -X) and muzzle climb (local Y).
const RECOIL_MAX_TRANSLATION: f32 = 0.15;
const RECOIL_MAX_PITCH: f32 = 0.18;

struct DispatchUniforms {
    instance_count: u32,
    clip_count: u32,
    pose_count: u32,
    parent_count: u32,
    output_bone_count: u32,
    header_base: u32,
    flags: u32,
    pad: u32,
};

struct GpuClipHeader {
    frame_offset: u32,
    frame_count: u32,
    bone_count: u32,
    fps: f32,
    loop_mode: u32,
    aim_bone_index: u32,
    recoil_bone_index: u32,
    parent_offset: u32,
};

struct GpuBonePose {
    // xyz = local translation, w = uniform scale (1.0 for rigid WW3D pivots).
    translation_scale: vec4<f32>,
    // xyzw unit quaternion in local space.
    rotation: vec4<f32>,
};

struct AnimInstanceParams {
    world: mat4x4<f32>,
    // xyz = reserved (0.0), w = instance opacity in [0.0, 1.0].
    normal_row_opacity: vec4<f32>,
    clip_id: u32,
    phase: f32,
    speed: f32,
    blend_clip_id: u32,
    blend_weight: f32,
    // Low 16 bits: team id, bits 16..24: quantized recoil [0..255], bits 24..32: reaction.
    team_and_reaction: u32,
    // [yaw_rad, pitch_rad] applied on clip.aim_bone_index (Z-up: yaw around +Z, pitch around +Y).
    aim_yaw_pitch: vec2<f32>,
    bone_output_offset: u32,
    blend_phase: f32,
    blend_speed: f32,
    flags: u32,
};

struct FrameSample {
    frame0: u32,
    frame1: u32,
    alpha: f32,
};

@group(0) @binding(0) var<uniform> params: DispatchUniforms;
@group(0) @binding(1) var<storage, read> clips: array<GpuClipHeader>;
@group(0) @binding(2) var<storage, read> poses: array<GpuBonePose>;
@group(0) @binding(3) var<storage, read> parents: array<i32>;
@group(0) @binding(4) var<storage, read> instances: array<AnimInstanceParams>;
@group(0) @binding(5) var<storage, read_write> out_bones: array<mat4x4<f32>>;

fn quat_normalize(q: vec4<f32>) -> vec4<f32> {
    let len_sq = dot(q, q);
    if len_sq > 1e-12 {
        return q * inverseSqrt(len_sq);
    }
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

fn quat_mul(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    );
}

fn quat_from_rotation_z(angle: f32) -> vec4<f32> {
    let half = angle * 0.5;
    return vec4<f32>(0.0, 0.0, sin(half), cos(half));
}

fn quat_from_rotation_y(angle: f32) -> vec4<f32> {
    let half = angle * 0.5;
    return vec4<f32>(0.0, sin(half), 0.0, cos(half));
}

// Shortest-arc slerp with linear fallback when quaternions are nearly aligned.
fn quat_slerp(a_in: vec4<f32>, b_in: vec4<f32>, t: f32) -> vec4<f32> {
    let qa = quat_normalize(a_in);
    var qb = quat_normalize(b_in);
    var cos_theta = dot(qa, qb);
    if cos_theta < 0.0 {
        qb = -qb;
        cos_theta = -cos_theta;
    }
    if cos_theta > 0.9995 {
        return quat_normalize(mix(qa, qb, t));
    }
    let theta = acos(clamp(cos_theta, -1.0, 1.0));
    let sin_theta = sin(theta);
    let w0 = sin((1.0 - t) * theta) / sin_theta;
    let w1 = sin(t * theta) / sin_theta;
    return quat_normalize(qa * w0 + qb * w1);
}

fn blend_pose(a: GpuBonePose, b: GpuBonePose, t: f32) -> GpuBonePose {
    return GpuBonePose(
        mix(a.translation_scale, b.translation_scale, t),
        quat_slerp(a.rotation, b.rotation, t),
    );
}

fn compose_trs(translation: vec3<f32>, q_in: vec4<f32>, scale: f32) -> mat4x4<f32> {
    let q = quat_normalize(q_in);
    let x2 = q.x + q.x;
    let y2 = q.y + q.y;
    let z2 = q.z + q.z;
    let xx = q.x * x2;
    let xy = q.x * y2;
    let xz = q.x * z2;
    let yy = q.y * y2;
    let yz = q.y * z2;
    let zz = q.z * z2;
    let wx = q.w * x2;
    let wy = q.w * y2;
    let wz = q.w * z2;

    return mat4x4<f32>(
        vec4<f32>((1.0 - (yy + zz)) * scale, (xy + wz) * scale, (xz - wy) * scale, 0.0),
        vec4<f32>((xy - wz) * scale, (1.0 - (xx + zz)) * scale, (yz + wx) * scale, 0.0),
        vec4<f32>((xz + wy) * scale, (yz - wx) * scale, (1.0 - (xx + yy)) * scale, 0.0),
        vec4<f32>(translation, 1.0),
    );
}

// Inverse-transpose upper 3x3 cofactor of `world`, packing opacity into [0].w
// and relative bone buffer offset into [3].w for `skinned.wgsl` (`stride > 2u`).
fn pack_normal_header(world: mat4x4<f32>, opacity: f32, rel_bone_offset: u32) -> mat4x4<f32> {
    let c0 = world[0].xyz;
    let c1 = world[1].xyz;
    let c2 = world[2].xyz;
    let r0 = cross(c1, c2);
    let r1 = cross(c2, c0);
    let r2 = cross(c0, c1);
    let det = dot(c0, r0);
    let rel = f32(rel_bone_offset);
    if abs(det) > 1e-8 {
        let inv_det = 1.0 / det;
        return mat4x4<f32>(
            vec4<f32>(r0 * inv_det, opacity),
            vec4<f32>(r1 * inv_det, 0.0),
            vec4<f32>(r2 * inv_det, 0.0),
            vec4<f32>(0.0, 0.0, 0.0, rel),
        );
    }
    return mat4x4<f32>(
        vec4<f32>(1.0, 0.0, 0.0, opacity),
        vec4<f32>(0.0, 1.0, 0.0, 0.0),
        vec4<f32>(0.0, 0.0, 1.0, 0.0),
        vec4<f32>(0.0, 0.0, 0.0, rel),
    );
}

fn resolve_frame_sample(
    frame_count: u32,
    fps: f32,
    loop_mode: u32,
    phase: f32,
    speed: f32,
) -> FrameSample {
    if frame_count <= 1u {
        return FrameSample(0u, 0u, 0.0);
    }
    let effective_fps = select(fps, 1.0, fps <= 0.0);
    let raw_frame = phase * speed * effective_fps;
    let max_frame = f32(frame_count - 1u);

    if loop_mode == LOOP_MODE_LOOP {
        let span = f32(frame_count);
        var wrapped = raw_frame - floor(raw_frame / span) * span;
        if wrapped >= span {
            wrapped = wrapped - span;
        }
        if wrapped < 0.0 {
            wrapped = 0.0;
        }
        let f0 = min(u32(floor(wrapped)), frame_count - 1u);
        let f1 = (f0 + 1u) % frame_count;
        let alpha = clamp(wrapped - f32(f0), 0.0, 1.0);
        return FrameSample(f0, f1, alpha);
    }

    if loop_mode == LOOP_MODE_PING_PONG {
        let period = max_frame * 2.0;
        var p = raw_frame - floor(raw_frame / period) * period;
        if p > max_frame {
            p = period - p;
        }
        let f = clamp(p, 0.0, max_frame);
        let f0 = min(u32(floor(f)), frame_count - 1u);
        let f1 = min(f0 + 1u, frame_count - 1u);
        let alpha = clamp(f - f32(f0), 0.0, 1.0);
        return FrameSample(f0, f1, alpha);
    }

    // LOOP_MODE_CLAMP (default)
    let f = clamp(raw_frame, 0.0, max_frame);
    let f0 = min(u32(floor(f)), frame_count - 1u);
    let f1 = min(f0 + 1u, frame_count - 1u);
    let alpha = clamp(f - f32(f0), 0.0, 1.0);
    return FrameSample(f0, f1, alpha);
}

fn sample_clip_bone(clip: GpuClipHeader, sample: FrameSample, bone_idx: u32) -> GpuBonePose {
    let max_pose = params.pose_count - 1u;
    let idx0 = min(clip.frame_offset + sample.frame0 * clip.bone_count + bone_idx, max_pose);
    let idx1 = min(clip.frame_offset + sample.frame1 * clip.bone_count + bone_idx, max_pose);
    let p0 = poses[idx0];
    if sample.frame0 == sample.frame1 || sample.alpha <= 0.0 {
        return p0;
    }
    let p1 = poses[idx1];
    return blend_pose(p0, p1, sample.alpha);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let instance_idx = gid.x;
    if instance_idx >= params.instance_count {
        return;
    }
    if params.clip_count == 0u || params.pose_count == 0u || params.parent_count == 0u || params.output_bone_count == 0u {
        return;
    }

    let inst = instances[instance_idx];
    let write_headers = (params.flags & DISPATCH_FLAG_WRITE_HEADERS) != 0u;
    let out_base = inst.bone_output_offset;
    if out_base >= params.output_bone_count {
        return;
    }

    let clip_idx = min(inst.clip_id, params.clip_count - 1u);
    let clip = clips[clip_idx];
    let max_writable = params.output_bone_count - out_base;
    let bone_count = min(min(clip.bone_count, params.parent_count), max_writable);
    if bone_count == 0u {
        return;
    }

    if write_headers {
        let header_idx = params.header_base + instance_idx * 2u;
        if header_idx + 1u < params.output_bone_count {
            let rel_offset = select(0u, out_base - params.header_base, out_base >= params.header_base);
            out_bones[header_idx] = inst.world;
            out_bones[header_idx + 1u] = pack_normal_header(inst.world, inst.normal_row_opacity.w, rel_offset);
        }
    }

    let base_sample = resolve_frame_sample(
        clip.frame_count,
        clip.fps,
        clip.loop_mode,
        inst.phase,
        inst.speed,
    );

    let has_blend = inst.blend_clip_id != NO_INDEX
        && inst.blend_clip_id < params.clip_count
        && inst.blend_weight > 0.0;
    let blend_weight = clamp(inst.blend_weight, 0.0, 1.0);
    var blend_clip = clip;
    var blend_sample = base_sample;
    if has_blend {
        blend_clip = clips[inst.blend_clip_id];
        let use_indep = (inst.flags & ANIM_FLAG_INDEPENDENT_BLEND_TIME) != 0u;
        let b_phase = select(inst.phase, inst.blend_phase, use_indep);
        let b_speed = select(inst.speed, inst.blend_speed, use_indep);
        blend_sample = resolve_frame_sample(
            blend_clip.frame_count,
            blend_clip.fps,
            blend_clip.loop_mode,
            b_phase,
            b_speed,
        );
    }

    let recoil = f32((inst.team_and_reaction >> 16u) & 0xFFu) / 255.0;
    let apply_world_root = !write_headers && ((inst.flags & ANIM_FLAG_APPLY_WORLD) != 0u);
    let max_parent_idx = params.parent_count - 1u;

    for (var bone_idx = 0u; bone_idx < bone_count; bone_idx = bone_idx + 1u) {
        var pose = sample_clip_bone(clip, base_sample, bone_idx);
        if has_blend && bone_idx < blend_clip.bone_count {
            let secondary = sample_clip_bone(blend_clip, blend_sample, bone_idx);
            pose = blend_pose(pose, secondary, blend_weight);
        }

        var local_t = pose.translation_scale.xyz;
        let local_s = pose.translation_scale.w;
        var local_q = pose.rotation;

        if clip.aim_bone_index != NO_INDEX && bone_idx == clip.aim_bone_index {
            if inst.aim_yaw_pitch.x != 0.0 || inst.aim_yaw_pitch.y != 0.0 {
                let aim_q = quat_mul(
                    quat_from_rotation_z(inst.aim_yaw_pitch.x),
                    quat_from_rotation_y(inst.aim_yaw_pitch.y),
                );
                local_q = quat_normalize(quat_mul(local_q, aim_q));
            }
        }

        if clip.recoil_bone_index != NO_INDEX && bone_idx == clip.recoil_bone_index && recoil > 0.0 {
            local_t.x = local_t.x - recoil * RECOIL_MAX_TRANSLATION;
            let recoil_q = quat_from_rotation_y(-recoil * RECOIL_MAX_PITCH);
            local_q = quat_normalize(quat_mul(local_q, recoil_q));
        }

        let local_mat = compose_trs(local_t, local_q, local_s);
        let parent_raw = parents[min(clip.parent_offset + bone_idx, max_parent_idx)];
        var model_mat = local_mat;
        if parent_raw >= 0 && u32(parent_raw) < bone_idx {
            let parent_mat = out_bones[out_base + u32(parent_raw)];
            model_mat = parent_mat * local_mat;
        } else if apply_world_root {
            model_mat = inst.world * local_mat;
        }

        out_bones[out_base + bone_idx] = model_mat;
    }
}
