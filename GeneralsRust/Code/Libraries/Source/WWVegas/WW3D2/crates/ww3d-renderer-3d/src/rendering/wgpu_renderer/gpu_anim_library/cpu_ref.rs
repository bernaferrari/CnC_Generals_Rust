//! Pure-Rust reference mirror of `shader_system/gpu_skin_sample.wgsl` used
//! for differential parity verification against GPU compute readback.

use super::{
    ANIM_FLAG_APPLY_WORLD, ANIM_FLAG_INDEPENDENT_BLEND_TIME, AnimInstanceParams, FrameSample,
    GpuAnimLibrary, GpuBonePose, GpuClipHeader, LOOP_MODE_LOOP, LOOP_MODE_PING_PONG, NO_INDEX,
    RECOIL_MAX_PITCH, RECOIL_MAX_TRANSLATION, normalize_quat, unpack_recoil,
};
use glam::{Mat4, Quat, Vec3, Vec4};

impl GpuAnimLibrary {
    /// CPU reference mirror of `gpu_skin_sample.wgsl` for differential tests.
    ///
    /// Produces the exact same bone matrices as [`Self::dispatch`].
    pub fn sample_instance_cpu(
        &self,
        inst: &AnimInstanceParams,
        write_headers: bool,
        header_base: u32,
        output_bone_count: u32,
    ) -> Vec<Mat4> {
        let _ = header_base;
        if self.clip_headers.is_empty()
            || self.poses.is_empty()
            || self.parent_indices.is_empty()
            || output_bone_count == 0
        {
            return Vec::new();
        }
        let out_base = inst.bone_output_offset;
        if out_base >= output_bone_count {
            return Vec::new();
        }
        let clip_idx = inst.clip_id.min((self.clip_headers.len() - 1) as u32) as usize;
        let clip = self.clip_headers[clip_idx];
        let bone_count = clip
            .bone_count
            .min(self.parent_indices.len() as u32)
            .min(output_bone_count - out_base);
        if bone_count == 0 {
            return Vec::new();
        }

        let base_sample = resolve_frame_sample(
            clip.frame_count,
            clip.fps,
            clip.loop_mode,
            inst.phase,
            inst.speed,
        );

        let blend = (inst.blend_clip_id != NO_INDEX
            && (inst.blend_clip_id as usize) < self.clip_headers.len()
            && inst.blend_weight > 0.0)
            .then(|| {
                let bc = self.clip_headers[inst.blend_clip_id as usize];
                let use_indep = (inst.flags & ANIM_FLAG_INDEPENDENT_BLEND_TIME) != 0;
                let phase = if use_indep { inst.blend_phase } else { inst.phase };
                let speed = if use_indep { inst.blend_speed } else { inst.speed };
                let sample = resolve_frame_sample(bc.frame_count, bc.fps, bc.loop_mode, phase, speed);
                (bc, sample)
            });
        let blend_weight = inst.blend_weight.clamp(0.0, 1.0);

        let recoil = unpack_recoil(inst.team_and_reaction);
        let apply_world_root = !write_headers && (inst.flags & ANIM_FLAG_APPLY_WORLD) != 0;
        let world = Mat4::from_cols_array_2d(&inst.world);
        let max_parent = self.parent_indices.len() - 1;

        let mut out = vec![Mat4::IDENTITY; bone_count as usize];
        for bone_idx in 0..bone_count {
            let mut pose = sample_clip_bone_cpu(&self.poses, clip, base_sample, bone_idx);
            if let Some((bc, sample)) = blend
                && bone_idx < bc.bone_count
            {
                let secondary = sample_clip_bone_cpu(&self.poses, bc, sample, bone_idx);
                pose = blend_pose_cpu(pose, secondary, blend_weight);
            }

            let ts = Vec4::from_array(pose.translation_scale);
            let mut local_t = ts.truncate();
            let local_s = ts.w;
            let mut local_q = Quat::from_array(pose.rotation);

            if clip.aim_bone_index != NO_INDEX
                && bone_idx == clip.aim_bone_index
                && (inst.aim_yaw_pitch[0] != 0.0 || inst.aim_yaw_pitch[1] != 0.0)
            {
                let aim_q = Quat::from_rotation_z(inst.aim_yaw_pitch[0])
                    * Quat::from_rotation_y(inst.aim_yaw_pitch[1]);
                local_q = normalize_quat(normalize_quat(local_q) * aim_q);
            }

            if clip.recoil_bone_index != NO_INDEX
                && bone_idx == clip.recoil_bone_index
                && recoil > 0.0
            {
                local_t.x -= recoil * RECOIL_MAX_TRANSLATION;
                let recoil_q = Quat::from_rotation_y(-recoil * RECOIL_MAX_PITCH);
                local_q = normalize_quat(normalize_quat(local_q) * recoil_q);
            }

            let local_mat = Mat4::from_scale_rotation_translation(
                Vec3::splat(local_s),
                normalize_quat(local_q),
                local_t,
            );
            let parent_idx = (clip.parent_offset as usize + bone_idx as usize).min(max_parent);
            let parent_raw = self.parent_indices[parent_idx];
            out[bone_idx as usize] = if parent_raw >= 0 && (parent_raw as u32) < bone_idx {
                out[parent_raw as usize] * local_mat
            } else if apply_world_root {
                world * local_mat
            } else {
                local_mat
            };
        }
        out
    }

    /// CPU reference helper producing the 2-matrix `[world, normal_opacity_offset]` header.
    pub fn instance_header_cpu(inst: &AnimInstanceParams, header_base: u32) -> [Mat4; 2] {
        let world = Mat4::from_cols_array_2d(&inst.world);
        let rel_offset = inst.bone_output_offset.saturating_sub(header_base);
        [world, pack_normal_header_cpu(world, inst.normal_row_opacity[3], rel_offset)]
    }
}

/// Resolve keyframe indices and interpolation factor identically to `gpu_skin_sample.wgsl`.
pub fn resolve_frame_sample(
    frame_count: u32,
    fps: f32,
    loop_mode: u32,
    phase: f32,
    speed: f32,
) -> FrameSample {
    if frame_count <= 1 {
        return FrameSample {
            frame0: 0,
            frame1: 0,
            alpha: 0.0,
        };
    }
    let effective_fps = if fps <= 0.0 { 1.0 } else { fps };
    let raw_frame = phase * speed * effective_fps;
    let max_frame = (frame_count - 1) as f32;

    if loop_mode == LOOP_MODE_LOOP {
        let span = frame_count as f32;
        let mut wrapped = raw_frame - (raw_frame / span).floor() * span;
        if wrapped >= span {
            wrapped -= span;
        }
        let wrapped = wrapped.max(0.0);
        let frame0 = (wrapped.floor() as u32).min(frame_count - 1);
        let frame1 = (frame0 + 1) % frame_count;
        let alpha = (wrapped - frame0 as f32).clamp(0.0, 1.0);
        return FrameSample { frame0, frame1, alpha };
    }

    let frame = if loop_mode == LOOP_MODE_PING_PONG {
        let period = max_frame * 2.0;
        let mut p = raw_frame - (raw_frame / period).floor() * period;
        if p > max_frame {
            p = period - p;
        }
        p
    } else {
        raw_frame
    }
    .clamp(0.0, max_frame);

    let frame0 = (frame.floor() as u32).min(frame_count - 1);
    let frame1 = (frame0 + 1).min(frame_count - 1);
    let alpha = (frame - frame0 as f32).clamp(0.0, 1.0);
    FrameSample { frame0, frame1, alpha }
}

fn pack_normal_header_cpu(world: Mat4, opacity: f32, rel_bone_offset: u32) -> Mat4 {
    let c0 = world.x_axis.truncate();
    let c1 = world.y_axis.truncate();
    let c2 = world.z_axis.truncate();
    let r0 = c1.cross(c2);
    let r1 = c2.cross(c0);
    let r2 = c0.cross(c1);
    let det = c0.dot(r0);
    let rel = rel_bone_offset as f32;
    if det.abs() > 1e-8 {
        let inv_det = 1.0 / det;
        Mat4::from_cols(
            (r0 * inv_det).extend(opacity),
            (r1 * inv_det).extend(0.0),
            (r2 * inv_det).extend(0.0),
            Vec4::new(0.0, 0.0, 0.0, rel),
        )
    } else {
        Mat4::from_cols(
            Vec4::new(1.0, 0.0, 0.0, opacity),
            Vec4::new(0.0, 1.0, 0.0, 0.0),
            Vec4::new(0.0, 0.0, 1.0, 0.0),
            Vec4::new(0.0, 0.0, 0.0, rel),
        )
    }
}

fn quat_slerp_cpu(a_in: Quat, b_in: Quat, t: f32) -> Quat {
    let qa = normalize_quat(a_in);
    let mut qb = normalize_quat(b_in);
    let mut cos_theta = qa.dot(qb);
    if cos_theta < 0.0 {
        qb = -qb;
        cos_theta = -cos_theta;
    }
    if cos_theta > 0.9995 {
        return normalize_quat(qa.lerp(qb, t));
    }
    let theta = cos_theta.clamp(-1.0, 1.0).acos();
    let sin_theta = theta.sin();
    let w0 = ((1.0 - t) * theta).sin() / sin_theta;
    let w1 = (t * theta).sin() / sin_theta;
    normalize_quat(qa * w0 + qb * w1)
}

fn blend_pose_cpu(a: GpuBonePose, b: GpuBonePose, t: f32) -> GpuBonePose {
    let ts = Vec4::from_array(a.translation_scale).lerp(Vec4::from_array(b.translation_scale), t);
    let q = quat_slerp_cpu(Quat::from_array(a.rotation), Quat::from_array(b.rotation), t);
    GpuBonePose {
        translation_scale: ts.to_array(),
        rotation: q.to_array(),
    }
}

fn sample_clip_bone_cpu(
    poses: &[GpuBonePose],
    clip: GpuClipHeader,
    sample: FrameSample,
    bone_idx: u32,
) -> GpuBonePose {
    let max_pose = (poses.len() - 1) as u32;
    let idx0 = (clip.frame_offset + sample.frame0 * clip.bone_count + bone_idx).min(max_pose) as usize;
    let p0 = poses[idx0];
    if sample.frame0 == sample.frame1 || sample.alpha <= 0.0 {
        return p0;
    }
    let idx1 = (clip.frame_offset + sample.frame1 * clip.bone_count + bone_idx).min(max_pose) as usize;
    blend_pose_cpu(p0, poses[idx1], sample.alpha)
}
