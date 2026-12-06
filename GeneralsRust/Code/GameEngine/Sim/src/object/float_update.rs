//! Authored boat flotation and rocking, from FloatUpdate.cpp.

use glam::Mat4;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct FloatUpdateState {
    pub enabled: bool,
    pub yaw: f32,
    pub pitch: f32,
}

impl FloatUpdateState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    pub fn tick_sway(&mut self, frame: u32) {
        (self.yaw, self.pitch) = sway_angles(frame);
    }
}

/// FloatUpdate.cpp:102–105 computes sway from the current logic frame.
pub fn sway_angles(frame: u32) -> (f32, f32) {
    let angle = frame as f32;
    ((angle * 0.0291).sin() * 0.05, (angle * 0.0515).sin() * 0.05)
}

/// FloatUpdate.cpp:107–116 preserves the previous instance's Z rotation.
pub fn rocked_instance_z_up(previous: Mat4, yaw: f32, pitch: f32) -> Mat4 {
    let z = previous.x_axis.y.atan2(previous.x_axis.x);
    Mat4::from_rotation_z(z) * Mat4::from_rotation_y(yaw) * Mat4::from_rotation_x(pitch)
}
