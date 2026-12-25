use glam::{Quat, Vec3};

use super::rigid_body::PhysicsBodyId;

pub(super) type Quaternion = Quat;

/// Collision data
#[derive(Debug, Clone)]
pub struct Collision {
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub contact_point: Vec3,
    pub normal: Vec3,
    pub penetration: f32,
}

