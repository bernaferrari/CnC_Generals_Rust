//! GPU animation clip library and compute-based skeletal pose sampling.
//!
//! Owned per `MeshRenderManager` instance (zero process statics, zero TLS).
//! Shared clips and skeleton parent tables are uploaded once into grow-only
//! persistent GPU storage buffers with content deduplication. Each frame,
//! compact [`AnimInstanceParams`] records are uploaded and dispatched through
//! `shader_system/gpu_skin_sample.wgsl`, writing bone matrices (and optional
//! `[world, normal_opacity_offset]` instance headers compatible with
//! `skinned.wgsl` `stride > 2u`) directly into `output_bones_buffer`.
//!
//! The CPU reference mirror [`GpuAnimLibrary::sample_instance_cpu`] exists
//! solely for differential verification against GPU compute readback.

mod cpu_ref;
mod runtime;
#[cfg(test)]
mod tests;

pub use cpu_ref::resolve_frame_sample;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use ww3d_core::errors::{W3DError, W3DResult};

/// Sentinel value indicating no bone or no clip.
pub const NO_INDEX: u32 = u32::MAX;

/// Clamp animation frame to `[0, frame_count - 1]`.
pub const LOOP_MODE_CLAMP: u32 = 0;
/// Wrap animation frame continuously across `[0, frame_count)`.
pub const LOOP_MODE_LOOP: u32 = 1;
/// Bounce forward and backward across `[0, frame_count - 1]`.
pub const LOOP_MODE_PING_PONG: u32 = 2;

/// Compute dispatch flag: write `[world, normal_opacity_offset]` headers for `skinned.wgsl`.
pub const DISPATCH_FLAG_WRITE_HEADERS: u32 = 1;

/// Instance flag: sample `blend_clip_id` with `blend_phase`/`blend_speed` instead of `phase`/`speed`.
pub const ANIM_FLAG_INDEPENDENT_BLEND_TIME: u32 = 1;
/// Instance flag: multiply root bone by `world` when headers are disabled.
pub const ANIM_FLAG_APPLY_WORLD: u32 = 2;

/// Maximum local `-X` recoil kickback translation (must match `gpu_skin_sample.wgsl`).
pub const RECOIL_MAX_TRANSLATION: f32 = 0.15;
/// Maximum local `+Y` recoil muzzle-climb pitch in radians (must match `gpu_skin_sample.wgsl`).
pub const RECOIL_MAX_PITCH: f32 = 0.18;

/// Pack team id, recoil impulse (`0.0..=1.0`), and reaction tag into one `u32`.
#[inline]
pub fn pack_team_and_reaction(team_id: u16, recoil: f32, reaction: u8) -> u32 {
    let recoil_u8 = (recoil.clamp(0.0, 1.0) * 255.0).round() as u32;
    u32::from(team_id) | (recoil_u8 << 16) | (u32::from(reaction) << 24)
}

/// Extract normalized recoil impulse `[0.0, 1.0]` from `team_and_reaction`.
#[inline]
pub fn unpack_recoil(team_and_reaction: u32) -> f32 {
    ((team_and_reaction >> 16) & 0xFF) as f32 / 255.0
}

/// Extract team identifier from `team_and_reaction`.
#[inline]
pub fn unpack_team_id(team_and_reaction: u32) -> u16 {
    (team_and_reaction & 0xFFFF) as u16
}

/// Extract reaction byte from `team_and_reaction`.
#[inline]
pub fn unpack_reaction(team_and_reaction: u32) -> u8 {
    ((team_and_reaction >> 24) & 0xFF) as u8
}

/// Uniform parameters for one `gpu_skin_sample.wgsl` dispatch (32 bytes, align 16).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Pod, Zeroable)]
pub struct DispatchUniforms {
    pub instance_count: u32,
    pub clip_count: u32,
    pub pose_count: u32,
    pub parent_count: u32,
    pub output_bone_count: u32,
    pub header_base: u32,
    pub flags: u32,
    pub pad: u32,
}

/// Metadata header for one registered animation clip (32 bytes, align 16).
///
/// `parent_offset` indexes into the shared `parents` table so distinct
/// skeletons coexist in one buffer without duplicating parent arrays.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Default, Pod, Zeroable)]
pub struct GpuClipHeader {
    pub frame_offset: u32,
    pub frame_count: u32,
    pub bone_count: u32,
    pub fps: f32,
    pub loop_mode: u32,
    pub aim_bone_index: u32,
    pub recoil_bone_index: u32,
    pub parent_offset: u32,
}

/// Compact local-space bone pose (32 bytes, align 16).
///
/// Matches WW3D HTree pivot decomposition (translation + unit quaternion +
/// uniform scale) for exact shortest-arc slerp interpolation on the GPU.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct GpuBonePose {
    /// `xyz` = local translation, `w` = uniform scale (`1.0` for rigid pivots).
    pub translation_scale: [f32; 4],
    /// `xyzw` local unit quaternion.
    pub rotation: [f32; 4],
}

impl Default for GpuBonePose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl GpuBonePose {
    /// Identity bone pose (zero translation, identity rotation, unit scale).
    pub const IDENTITY: Self = Self {
        translation_scale: [0.0, 0.0, 0.0, 1.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
    };

    /// Construct a pose from local translation, unit quaternion, and uniform scale.
    #[inline]
    pub fn from_trs(translation: Vec3, rotation: Quat, scale: f32) -> Self {
        let q = normalize_quat(rotation);
        Self {
            translation_scale: [translation.x, translation.y, translation.z, scale],
            rotation: q.to_array(),
        }
    }

    /// Pre-compose a WW3D rigid pivot base transform with an animated offset,
    /// matching `HTreeClass::anim_update`: `base * T(anim_t * scale_factor) * R(anim_q)`.
    #[inline]
    pub fn from_ww3d_base_and_anim(
        base_translation: Vec3,
        base_rotation: Quat,
        anim_translation: Vec3,
        anim_rotation: Quat,
        scale_factor: f32,
    ) -> Self {
        let br = normalize_quat(base_rotation);
        let translation = base_translation + br * (anim_translation * scale_factor);
        let rotation = normalize_quat(br * normalize_quat(anim_rotation));
        Self {
            translation_scale: [translation.x, translation.y, translation.z, 1.0],
            rotation: rotation.to_array(),
        }
    }
}

/// Per-instance compact animation parameters (128 bytes, align 16).
///
/// Every `vec4`/`mat4x4` sits on a 16-byte offset and `aim_yaw_pitch` (`vec2`)
/// sits on offset 104 (8-byte aligned) to match WGSL layout rules with zero
/// implicit padding.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct AnimInstanceParams {
    /// Column-major instance world matrix.
    pub world: [[f32; 4]; 4],
    /// `xyz` = reserved (`0.0`), `w` = instance opacity in `[0.0, 1.0]`.
    pub normal_row_opacity: [f32; 4],
    /// Primary clip id returned by [`GpuAnimLibrary::register_clip`].
    pub clip_id: u32,
    /// Primary animation time in seconds (or frame units if clip `fps <= 0.0`).
    pub phase: f32,
    /// Primary playback speed multiplier.
    pub speed: f32,
    /// Optional secondary clip id for cross-fade blending, or [`NO_INDEX`].
    pub blend_clip_id: u32,
    /// Cross-fade weight toward `blend_clip_id` in `[0.0, 1.0]`.
    pub blend_weight: f32,
    /// Packed team id (0..16), recoil impulse (16..24), and reaction tag (24..32).
    pub team_and_reaction: u32,
    /// `[yaw_rad, pitch_rad]` applied procedurally to `clip.aim_bone_index`.
    pub aim_yaw_pitch: [f32; 2],
    /// Starting `mat4x4<f32>` slot in `output_bones_buffer` for this instance's bones.
    pub bone_output_offset: u32,
    /// Secondary clip time when [`ANIM_FLAG_INDEPENDENT_BLEND_TIME`] is set.
    pub blend_phase: f32,
    /// Secondary clip speed when [`ANIM_FLAG_INDEPENDENT_BLEND_TIME`] is set.
    pub blend_speed: f32,
    /// Combination of `ANIM_FLAG_*` bits.
    pub flags: u32,
}

impl Default for AnimInstanceParams {
    fn default() -> Self {
        Self {
            world: Mat4::IDENTITY.to_cols_array_2d(),
            normal_row_opacity: [0.0, 0.0, 0.0, 1.0],
            clip_id: 0,
            phase: 0.0,
            speed: 1.0,
            blend_clip_id: NO_INDEX,
            blend_weight: 0.0,
            team_and_reaction: 0,
            aim_yaw_pitch: [0.0, 0.0],
            bone_output_offset: 0,
            blend_phase: 0.0,
            blend_speed: 1.0,
            flags: 0,
        }
    }
}

/// Alias matching the instanced soldier animation parameter terminology.
pub type SoldierInstance = AnimInstanceParams;

// Compile-time layout assertions matching `shader_system/gpu_skin_sample.wgsl`.
const _: () = {
    use std::mem::{align_of, offset_of, size_of};

    assert!(size_of::<DispatchUniforms>() == 32);
    assert!(align_of::<DispatchUniforms>() == 16);

    assert!(size_of::<GpuClipHeader>() == 32);
    assert!(align_of::<GpuClipHeader>() == 16);
    assert!(offset_of!(GpuClipHeader, parent_offset) == 28);

    assert!(size_of::<GpuBonePose>() == 32);
    assert!(align_of::<GpuBonePose>() == 16);
    assert!(offset_of!(GpuBonePose, rotation) == 16);

    assert!(size_of::<AnimInstanceParams>() == 128);
    assert!(align_of::<AnimInstanceParams>() == 16);
    assert!(offset_of!(AnimInstanceParams, normal_row_opacity) == 64);
    assert!(offset_of!(AnimInstanceParams, clip_id) == 80);
    assert!(offset_of!(AnimInstanceParams, phase) == 84);
    assert!(offset_of!(AnimInstanceParams, speed) == 88);
    assert!(offset_of!(AnimInstanceParams, blend_clip_id) == 92);
    assert!(offset_of!(AnimInstanceParams, blend_weight) == 96);
    assert!(offset_of!(AnimInstanceParams, team_and_reaction) == 100);
    assert!(offset_of!(AnimInstanceParams, aim_yaw_pitch) == 104);
    assert!(offset_of!(AnimInstanceParams, bone_output_offset) == 112);
    assert!(offset_of!(AnimInstanceParams, blend_phase) == 116);
    assert!(offset_of!(AnimInstanceParams, blend_speed) == 120);
    assert!(offset_of!(AnimInstanceParams, flags) == 124);
};

/// Descriptor passed to [`GpuAnimLibrary::register_clip`].
#[derive(Clone, Copy, Debug)]
pub struct AnimClipDesc<'a> {
    /// Topological parent index per bone (`-1` for root; parent `< bone_idx`).
    pub parents: &'a [i32],
    /// Frame-major poses: `frame_count * bone_count` elements.
    pub poses: &'a [GpuBonePose],
    pub bone_count: u32,
    pub frame_count: u32,
    pub fps: f32,
    pub loop_mode: u32,
    pub aim_bone_index: u32,
    pub recoil_bone_index: u32,
}

/// Output handle returned by [`GpuAnimLibrary::dispatch`].
#[derive(Clone, Debug)]
pub struct GpuAnimOutput {
    /// Persistent output storage buffer written by the compute shader.
    pub bones_buffer: std::sync::Arc<wgpu::Buffer>,
    /// Starting `mat4x4<f32>` slot of instance headers (when `write_headers` is true).
    pub header_base: u32,
    /// Number of instances dispatched.
    pub instance_count: u32,
    /// Total `mat4x4<f32>` slots reserved for this dispatch.
    pub total_output_bones: u32,
    /// Monotonic counter incremented whenever `bones_buffer` is reallocated.
    pub buffer_generation: u64,
}

/// Draw descriptor for rendering a GPU-sampled instanced skinned batch.
#[derive(Clone, Debug)]
pub struct GpuAnimDrawBatch {
    pub bones_buffer: std::sync::Arc<wgpu::Buffer>,
    pub header_base: u32,
    pub instance_count: u32,
    pub bone_count: u32,
}

/// Resolved keyframe pair and interpolation factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameSample {
    pub frame0: u32,
    pub frame1: u32,
    pub alpha: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ClipKey {
    content_hash: u64,
    bone_count: u32,
    frame_count: u32,
    fps_bits: u32,
    loop_mode: u32,
    aim_bone_index: u32,
    recoil_bone_index: u32,
}

/// Per-renderer GPU animation clip library and compute sampling state.
pub struct GpuAnimLibrary {
    clip_headers: Vec<GpuClipHeader>,
    poses: Vec<GpuBonePose>,
    parent_indices: Vec<i32>,
    clip_dedup: HashMap<ClipKey, Vec<u32>>,
    parent_dedup: HashMap<u64, Vec<(u32, u32)>>,
    runtime: runtime::GpuAnimRuntime,
}

impl Default for GpuAnimLibrary {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuAnimLibrary {
    /// Construct an empty library without allocating GPU buffers or pipelines.
    pub fn new() -> Self {
        Self {
            clip_headers: Vec::new(),
            poses: Vec::new(),
            parent_indices: Vec::new(),
            clip_dedup: HashMap::new(),
            parent_dedup: HashMap::new(),
            runtime: runtime::GpuAnimRuntime::new(),
        }
    }

    /// Number of unique clips registered.
    #[inline]
    pub fn clip_count(&self) -> usize {
        self.clip_headers.len()
    }

    /// Total keyframe poses stored across all unique clips.
    #[inline]
    pub fn pose_count(&self) -> usize {
        self.poses.len()
    }

    /// Total parent indices stored across all unique skeletons.
    #[inline]
    pub fn parent_count(&self) -> usize {
        self.parent_indices.len()
    }

    /// Borrow registered clip headers (useful for diagnostics and CPU reference checks).
    #[inline]
    pub fn clip_headers(&self) -> &[GpuClipHeader] {
        &self.clip_headers
    }

    /// Borrow registered pose table.
    #[inline]
    pub fn poses(&self) -> &[GpuBonePose] {
        &self.poses
    }

    /// Borrow registered skeleton parent-index table.
    #[inline]
    pub fn parent_indices(&self) -> &[i32] {
        &self.parent_indices
    }

    /// Register a shared animation clip with content deduplication.
    ///
    /// Identical clips return the existing `clip_id` without duplicating pose
    /// storage, and identical skeleton parent tables are shared across clips.
    pub fn register_clip(&mut self, desc: &AnimClipDesc<'_>) -> W3DResult<u32> {
        let bone_count = desc.bone_count as usize;
        let frame_count = desc.frame_count as usize;
        if bone_count == 0 || frame_count == 0 {
            return Err(W3DError::InvalidParameter(
                "animation clip requires non-zero bone_count and frame_count".into(),
            ));
        }
        if desc.parents.len() != bone_count {
            return Err(W3DError::InvalidParameter(
                "animation clip parents length must equal bone_count".into(),
            ));
        }
        let expected_poses = bone_count.checked_mul(frame_count).ok_or_else(|| {
            W3DError::InvalidParameter("animation clip pose count overflow".into())
        })?;
        if desc.poses.len() != expected_poses {
            return Err(W3DError::InvalidParameter(
                "animation clip poses length must equal frame_count * bone_count".into(),
            ));
        }

        let key = ClipKey {
            content_hash: hash_clip_content(desc),
            bone_count: desc.bone_count,
            frame_count: desc.frame_count,
            fps_bits: desc.fps.to_bits(),
            loop_mode: desc.loop_mode,
            aim_bone_index: desc.aim_bone_index,
            recoil_bone_index: desc.recoil_bone_index,
        };

        if let Some(candidates) = self.clip_dedup.get(&key) {
            let new_poses = bytemuck::cast_slice::<GpuBonePose, u8>(desc.poses);
            for &clip_id in candidates {
                let header = self.clip_headers[clip_id as usize];
                let pose_start = header.frame_offset as usize;
                let parent_start = header.parent_offset as usize;
                let existing_poses = bytemuck::cast_slice::<GpuBonePose, u8>(
                    &self.poses[pose_start..pose_start + expected_poses],
                );
                let existing_parents = &self.parent_indices[parent_start..parent_start + bone_count];
                if existing_poses == new_poses && existing_parents == desc.parents {
                    return Ok(clip_id);
                }
            }
        }

        let parent_offset = self.intern_parents(desc.parents)?;
        let frame_offset = u32::try_from(self.poses.len())
            .map_err(|_| W3DError::InvalidParameter("animation pose table exceeds u32".into()))?;
        let clip_id = u32::try_from(self.clip_headers.len())
            .map_err(|_| W3DError::InvalidParameter("animation clip table exceeds u32".into()))?;

        self.poses.extend_from_slice(desc.poses);
        self.clip_headers.push(GpuClipHeader {
            frame_offset,
            frame_count: desc.frame_count,
            bone_count: desc.bone_count,
            fps: desc.fps,
            loop_mode: desc.loop_mode,
            aim_bone_index: desc.aim_bone_index,
            recoil_bone_index: desc.recoil_bone_index,
            parent_offset,
        });
        self.runtime.mark_poses_and_clips_dirty();
        self.clip_dedup.entry(key).or_default().push(clip_id);
        Ok(clip_id)
    }

    fn intern_parents(&mut self, parents: &[i32]) -> W3DResult<u32> {
        let hash = hash_bytes(bytemuck::cast_slice(parents));
        if let Some(entries) = self.parent_dedup.get(&hash) {
            for &(offset, len) in entries {
                let start = offset as usize;
                if &self.parent_indices[start..start + len as usize] == parents {
                    return Ok(offset);
                }
            }
        }
        let offset = u32::try_from(self.parent_indices.len())
            .map_err(|_| W3DError::InvalidParameter("animation parent table exceeds u32".into()))?;
        let len = u32::try_from(parents.len())
            .map_err(|_| W3DError::InvalidParameter("animation skeleton exceeds u32".into()))?;
        self.parent_indices.extend_from_slice(parents);
        self.runtime.mark_parents_dirty();
        self.parent_dedup.entry(hash).or_default().push((offset, len));
        Ok(offset)
    }
}

pub(super) fn normalize_quat(q: Quat) -> Quat {
    let len_sq = q.length_squared();
    if len_sq > 1e-12 {
        q * len_sq.sqrt().recip()
    } else {
        Quat::IDENTITY
    }
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn hash_clip_content(desc: &AnimClipDesc<'_>) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytemuck::cast_slice::<i32, u8>(desc.parents).hash(&mut hasher);
    bytemuck::cast_slice::<GpuBonePose, u8>(desc.poses).hash(&mut hasher);
    hasher.finish()
}
