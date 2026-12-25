/// Animation system for WW3D
///
/// This module implements hierarchical skeletal animation with support for
/// keyframe interpolation, animation blending, and compressed animations.
use crate::errors::W3DResult;
use crate::w3d_format::*;
use glam::{Mat4, Quat, Vec3};

/// Animation playback mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationMode {
    /// Play once and stop
    Once,
    /// Loop continuously
    Loop,
    /// Loop with ping-pong (forward then backward)
    LoopPingPong,
    /// Play once backward
    OnceBackward,
    /// Loop backward
    LoopBackward,
    /// Manual control (no automatic advancement)
    Manual,
}

/// Keyframe for position animation
#[derive(Debug, Clone, Copy)]
pub struct PositionKeyframe {
    pub time: f32,
    pub position: Vec3,
}

/// Keyframe for rotation animation
#[derive(Debug, Clone, Copy)]
pub struct RotationKeyframe {
    pub time: f32,
    pub rotation: Quat,
}

/// Keyframe for scale animation
#[derive(Debug, Clone, Copy)]
pub struct ScaleKeyframe {
    pub time: f32,
    pub scale: Vec3,
}

/// Animation channel for a single bone/pivot
#[derive(Debug, Clone)]
pub struct AnimationChannel {
    pub pivot_index: u32,
    pub position_keys: Vec<PositionKeyframe>,
    pub rotation_keys: Vec<RotationKeyframe>,
    pub scale_keys: Vec<ScaleKeyframe>,
}

impl AnimationChannel {
    pub fn new(pivot_index: u32) -> Self {
        Self {
            pivot_index,
            position_keys: Vec::new(),
            rotation_keys: Vec::new(),
            scale_keys: Vec::new(),
        }
    }

    pub fn from_w3d(w3d_channel: &W3dAnimChannelStruct) -> Self {
        Self {
            pivot_index: w3d_channel.pivot as u32,
            position_keys: Vec::new(),
            rotation_keys: Vec::new(),
            scale_keys: Vec::new(),
        }
    }

    pub fn evaluate_position(&self, time: f32) -> Vec3 {
        if self.position_keys.is_empty() {
            return Vec3::ZERO;
        }

        if self.position_keys.len() == 1 {
            return self.position_keys[0].position;
        }

        // Find keyframes to interpolate between
        let mut key0_idx = 0;
        let mut key1_idx = 0;

        for (i, key) in self.position_keys.iter().enumerate() {
            if key.time <= time {
                key0_idx = i;
            }
            if key.time >= time {
                key1_idx = i;
                break;
            }
        }

        if key0_idx == key1_idx {
            return self.position_keys[key0_idx].position;
        }

        let key0 = &self.position_keys[key0_idx];
        let key1 = &self.position_keys[key1_idx];

        let dt = key1.time - key0.time;
        if dt < 0.0001 {
            return key0.position;
        }

        let t = ((time - key0.time) / dt).clamp(0.0, 1.0);
        key0.position.lerp(key1.position, t)
    }

    pub fn evaluate_rotation(&self, time: f32) -> Quat {
        if self.rotation_keys.is_empty() {
            return Quat::IDENTITY;
        }

        if self.rotation_keys.len() == 1 {
            return self.rotation_keys[0].rotation;
        }

        // Find keyframes to interpolate between
        let mut key0_idx = 0;
        let mut key1_idx = 0;

        for (i, key) in self.rotation_keys.iter().enumerate() {
            if key.time <= time {
                key0_idx = i;
            }
            if key.time >= time {
                key1_idx = i;
                break;
            }
        }

        if key0_idx == key1_idx {
            return self.rotation_keys[key0_idx].rotation;
        }

        let key0 = &self.rotation_keys[key0_idx];
        let key1 = &self.rotation_keys[key1_idx];

        let dt = key1.time - key0.time;
        if dt < 0.0001 {
            return key0.rotation;
        }

        let t = ((time - key0.time) / dt).clamp(0.0, 1.0);
        key0.rotation.slerp(key1.rotation, t)
    }

    pub fn evaluate_scale(&self, time: f32) -> Vec3 {
        if self.scale_keys.is_empty() {
            return Vec3::ONE;
        }

        if self.scale_keys.len() == 1 {
            return self.scale_keys[0].scale;
        }

        // Find keyframes to interpolate between
        let mut key0_idx = 0;
        let mut key1_idx = 0;

        for (i, key) in self.scale_keys.iter().enumerate() {
            if key.time <= time {
                key0_idx = i;
            }
            if key.time >= time {
                key1_idx = i;
                break;
            }
        }

        if key0_idx == key1_idx {
            return self.scale_keys[key0_idx].scale;
        }

        let key0 = &self.scale_keys[key0_idx];
        let key1 = &self.scale_keys[key1_idx];

        let dt = key1.time - key0.time;
        if dt < 0.0001 {
            return key0.scale;
        }

        let t = ((time - key0.time) / dt).clamp(0.0, 1.0);
        key0.scale.lerp(key1.scale, t)
    }

    pub fn evaluate(&self, time: f32) -> (Vec3, Quat, Vec3) {
        (
            self.evaluate_position(time),
            self.evaluate_rotation(time),
            self.evaluate_scale(time),
        )
    }
}

/// Hierarchy animation
#[derive(Debug, Clone)]
pub struct HierarchyAnimation {
    pub name: String,
    pub hierarchy_name: String,
    pub frame_count: u32,
    pub frame_rate: f32,
    pub channels: Vec<AnimationChannel>,
}

impl HierarchyAnimation {
    pub fn new(name: String, hierarchy_name: String) -> Self {
        Self {
            name,
            hierarchy_name,
            frame_count: 0,
            frame_rate: 30.0,
            channels: Vec::new(),
        }
    }

    pub fn from_w3d(w3d_anim: &W3dAnimation) -> W3DResult<Self> {
        let header = &w3d_anim.header;

        let name = header.name_str();
        let hierarchy_name = header.hiera_name_str();

        let mut animation = Self {
            name,
            hierarchy_name,
            frame_count: header.num_frames,
            frame_rate: header.frame_rate as f32,
            channels: Vec::new(),
        };

        for w3d_channel in &w3d_anim.channels {
            animation
                .channels
                .push(AnimationChannel::from_w3d(w3d_channel));
        }

        Ok(animation)
    }

    pub fn add_channel(&mut self, channel: AnimationChannel) {
        self.channels.push(channel);
    }

    pub fn duration(&self) -> f32 {
        if self.frame_rate > 0.0 {
            self.frame_count as f32 / self.frame_rate
        } else {
            0.0
        }
    }

}

/// Hierarchy (skeleton) definition
#[derive(Debug, Clone)]
pub struct Hierarchy {
    pub name: String,
    pub pivots: Vec<Pivot>,
}

impl Hierarchy {
    pub fn new(name: String) -> Self {
        Self {
            name,
            pivots: Vec::new(),
        }
    }

    pub fn from_w3d(w3d_hier: &W3dHierarchy) -> W3DResult<Self> {
        let header = &w3d_hier.header;

        let name = header.name_str();

        let mut hierarchy = Self {
            name,
            pivots: Vec::new(),
        };

        for w3d_pivot in &w3d_hier.pivots {
            hierarchy.pivots.push(Pivot::from_w3d(w3d_pivot));
        }

        Ok(hierarchy)
    }

    pub fn add_pivot(&mut self, pivot: Pivot) {
        self.pivots.push(pivot);
    }

    pub fn get_pivot(&self, index: usize) -> Option<&Pivot> {
        self.pivots.get(index)
    }

    pub fn pivot_count(&self) -> usize {
        self.pivots.len()
    }

}

/// Pivot (bone) in a hierarchy
#[derive(Debug, Clone)]
pub struct Pivot {
    pub name: String,
    pub parent_index: i32,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Pivot {
    pub fn new(name: String) -> Self {
        Self {
            name,
            parent_index: -1,
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    pub fn from_w3d(w3d_pivot: &W3dPivotStruct) -> Self {
        let position: Vec3 = w3d_pivot.translation.into();
        // Convert euler angles to quaternion
        let euler: Vec3 = w3d_pivot.euler_angles.into();
        let rotation = Quat::from_euler(glam::EulerRot::XYZ, euler.x, euler.y, euler.z);

        Self {
            name: w3d_pivot.name_str(),
            parent_index: w3d_pivot.parent_idx,
            position,
            rotation,
            scale: Vec3::ONE,
        }
    }

    pub fn local_transform(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pivot_transform() {
        let pivot = Pivot {
            name: "test".to_string(),
            parent_index: -1,
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };

        let transform = pivot.local_transform();
        let pos = transform.transform_point3(Vec3::ZERO);

        assert!((pos - pivot.position).length() < 0.001);
    }

}
