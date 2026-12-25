/// Animation playback system
///
/// This module provides animation playback, keyframe interpolation, blending,
/// and skeleton pose calculation matching the C++ animation system (hanim.h, hanimmgr.h)
use glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// Animation channel type
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelType {
    TranslationX,
    TranslationY,
    TranslationZ,
    Rotation,
    Visibility,
}

/// Animation keyframe for different data types
#[derive(Debug, Clone)]
pub enum Keyframe {
    Scalar { time: f32, value: f32 },
    Vector { time: f32, value: Vec3 },
    Quaternion { time: f32, value: Quat },
    Bool { time: f32, value: bool },
}

impl Keyframe {
    pub fn time(&self) -> f32 {
        match self {
            Keyframe::Scalar { time, .. } => *time,
            Keyframe::Vector { time, .. } => *time,
            Keyframe::Quaternion { time, .. } => *time,
            Keyframe::Bool { time, .. } => *time,
        }
    }
}

/// Animation channel containing keyframes for a single property
#[derive(Debug, Clone)]
pub struct AnimationChannel {
    pub pivot_index: u32,
    pub channel_type: ChannelType,
    pub keyframes: Vec<Keyframe>,
}

impl AnimationChannel {
    pub fn new(pivot_index: u32, channel_type: ChannelType) -> Self {
        Self {
            pivot_index,
            channel_type,
            keyframes: Vec::new(),
        }
    }

    /// Evaluate channel at a specific time with interpolation
    pub fn evaluate_scalar(&self, time: f32) -> Option<f32> {
        if self.keyframes.is_empty() {
            return None;
        }

        // Find surrounding keyframes
        let mut before_idx = None;
        let mut after_idx = None;

        for (i, kf) in self.keyframes.iter().enumerate() {
            if kf.time() <= time {
                before_idx = Some(i);
            }
            if kf.time() >= time && after_idx.is_none() {
                after_idx = Some(i);
                break;
            }
        }

        match (before_idx, after_idx) {
            (Some(b), Some(a)) if b == a => {
                // Exact keyframe match
                if let Keyframe::Scalar { value, .. } = self.keyframes[b] {
                    Some(value)
                } else {
                    None
                }
            }
            (Some(b), Some(a)) => {
                // Interpolate between keyframes
                if let (
                    Keyframe::Scalar {
                        value: v1,
                        time: t1,
                    },
                    Keyframe::Scalar {
                        value: v2,
                        time: t2,
                    },
                ) = (&self.keyframes[b], &self.keyframes[a])
                {
                    let t = (time - t1) / (t2 - t1);
                    Some(v1 + (v2 - v1) * t)
                } else {
                    None
                }
            }
            (Some(b), None) => {
                // Use last keyframe
                if let Keyframe::Scalar { value, .. } = self.keyframes[b] {
                    Some(value)
                } else {
                    None
                }
            }
            (None, Some(a)) => {
                // Use first keyframe
                if let Keyframe::Scalar { value, .. } = self.keyframes[a] {
                    Some(value)
                } else {
                    None
                }
            }
            (None, None) => None,
        }
    }

    /// Evaluate quaternion channel with SLERP
    pub fn evaluate_quaternion(&self, time: f32) -> Option<Quat> {
        if self.keyframes.is_empty() {
            return None;
        }

        let mut before_idx = None;
        let mut after_idx = None;

        for (i, kf) in self.keyframes.iter().enumerate() {
            if kf.time() <= time {
                before_idx = Some(i);
            }
            if kf.time() >= time && after_idx.is_none() {
                after_idx = Some(i);
                break;
            }
        }

        match (before_idx, after_idx) {
            (Some(b), Some(a)) if b == a => {
                if let Keyframe::Quaternion { value, .. } = self.keyframes[b] {
                    Some(value)
                } else {
                    None
                }
            }
            (Some(b), Some(a)) => {
                if let (
                    Keyframe::Quaternion {
                        value: q1,
                        time: t1,
                    },
                    Keyframe::Quaternion {
                        value: q2,
                        time: t2,
                    },
                ) = (&self.keyframes[b], &self.keyframes[a])
                {
                    let t = (time - t1) / (t2 - t1);
                    Some(q1.slerp(*q2, t))
                } else {
                    None
                }
            }
            (Some(b), None) => {
                if let Keyframe::Quaternion { value, .. } = self.keyframes[b] {
                    Some(value)
                } else {
                    None
                }
            }
            (None, Some(a)) => {
                if let Keyframe::Quaternion { value, .. } = self.keyframes[a] {
                    Some(value)
                } else {
                    None
                }
            }
            (None, None) => None,
        }
    }

    /// Evaluate boolean channel
    pub fn evaluate_bool(&self, time: f32) -> Option<bool> {
        if self.keyframes.is_empty() {
            return None;
        }

        // Find the most recent keyframe before or at the time
        for kf in self.keyframes.iter().rev() {
            if kf.time() <= time {
                if let Keyframe::Bool { value, .. } = kf {
                    return Some(*value);
                }
            }
        }

        // If no keyframe found before time, use first keyframe
        if let Some(Keyframe::Bool { value, .. }) = self.keyframes.first() {
            Some(*value)
        } else {
            None
        }
    }
}

/// Animation data representing a single animation
#[derive(Debug, Clone)]
pub struct Animation {
    pub name: String,
    pub hierarchy_name: String,
    pub num_frames: u32,
    pub frame_rate: f32,
    pub channels: Vec<AnimationChannel>,
}

impl Animation {
    pub fn new(name: String, hierarchy_name: String, num_frames: u32, frame_rate: f32) -> Self {
        Self {
            name,
            hierarchy_name,
            num_frames,
            frame_rate,
            channels: Vec::new(),
        }
    }

    /// Get animation duration in seconds
    pub fn duration(&self) -> f32 {
        if self.frame_rate > 0.0 {
            self.num_frames as f32 / self.frame_rate
        } else {
            0.0
        }
    }

    /// Add an animation channel
    pub fn add_channel(&mut self, channel: AnimationChannel) {
        self.channels.push(channel);
    }

    /// Get channels for a specific pivot
    pub fn channels_for_pivot(&self, pivot_index: u32) -> Vec<&AnimationChannel> {
        self.channels
            .iter()
            .filter(|ch| ch.pivot_index == pivot_index)
            .collect()
    }

    /// Evaluate animation at a specific time to get bone transforms
    pub fn evaluate(&self, time: f32, bone_count: usize) -> Vec<BoneTransform> {
        let mut transforms = vec![BoneTransform::default(); bone_count];

        #[allow(clippy::needless_range_loop)]
        for i in 0..bone_count {
            let channels = self.channels_for_pivot(i as u32);

            let mut translation = Vec3::ZERO;
            let mut rotation = Quat::IDENTITY;
            let mut visibility = true;

            for channel in channels {
                match channel.channel_type {
                    ChannelType::TranslationX => {
                        if let Some(val) = channel.evaluate_scalar(time) {
                            translation.x = val;
                        }
                    }
                    ChannelType::TranslationY => {
                        if let Some(val) = channel.evaluate_scalar(time) {
                            translation.y = val;
                        }
                    }
                    ChannelType::TranslationZ => {
                        if let Some(val) = channel.evaluate_scalar(time) {
                            translation.z = val;
                        }
                    }
                    ChannelType::Rotation => {
                        if let Some(quat) = channel.evaluate_quaternion(time) {
                            rotation = quat;
                        }
                    }
                    ChannelType::Visibility => {
                        if let Some(vis) = channel.evaluate_bool(time) {
                            visibility = vis;
                        }
                    }
                }
            }

            transforms[i] = BoneTransform {
                translation,
                rotation,
                scale: Vec3::ONE,
                visibility,
            };
        }

        transforms
    }
}

/// Bone transform for a single frame
#[derive(Debug, Clone, Copy)]
pub struct BoneTransform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub visibility: bool,
}

impl BoneTransform {
    pub fn to_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }

    /// Blend between two bone transforms
    pub fn blend(&self, other: &BoneTransform, weight: f32) -> BoneTransform {
        BoneTransform {
            translation: self.translation.lerp(other.translation, weight),
            rotation: self.rotation.slerp(other.rotation, weight),
            scale: self.scale.lerp(other.scale, weight),
            visibility: if weight < 0.5 {
                self.visibility
            } else {
                other.visibility
            },
        }
    }
}

impl Default for BoneTransform {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            visibility: true,
        }
    }
}

/// Animation state for playback
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnimationState {
    Stopped,
    Playing,
    Paused,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_animation_creation() {
        let anim = Animation::new("test".to_string(), "skeleton".to_string(), 30, 30.0);
        assert_eq!(anim.duration(), 1.0); // 30 frames at 30 fps = 1 second
    }

    #[test]
    fn test_bone_transform_blend() {
        let t1 = BoneTransform {
            translation: Vec3::new(0.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            visibility: true,
        };

        let t2 = BoneTransform {
            translation: Vec3::new(10.0, 10.0, 10.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            visibility: true,
        };

        let blended = t1.blend(&t2, 0.5);
        assert!((blended.translation - Vec3::new(5.0, 5.0, 5.0)).length() < 0.001);
    }

}
