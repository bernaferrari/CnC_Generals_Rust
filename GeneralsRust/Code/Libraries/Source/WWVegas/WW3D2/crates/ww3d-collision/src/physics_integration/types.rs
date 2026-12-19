use glam::{Quat, Vec3};

use super::rigid_body::PhysicsBodyId;

pub(super) type Quaternion = Quat;

/// Collision information
#[derive(Debug, Clone)]
pub(super) struct CollisionInfo {
    pub(super) contact_point: Vec3,
    pub(super) normal: Vec3,
    pub(super) penetration: f32,
}

/// Collision data
#[derive(Debug, Clone)]
pub struct Collision {
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub contact_point: Vec3,
    pub normal: Vec3,
    pub penetration: f32,
}

/// Ray cast hit information
#[derive(Debug, Clone)]
pub struct RayCastHit {
    pub body: PhysicsBodyId,
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

/// Ray cast internal information
#[derive(Debug, Clone)]
pub(super) struct RayCastInfo {
    pub(super) point: Vec3,
    pub(super) normal: Vec3,
    pub(super) distance: f32,
}

/// Collision callback types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollisionEventType {
    Enter,
    Stay,
    Exit,
}

/// Collision event
#[derive(Debug, Clone)]
pub struct CollisionEvent {
    pub event_type: CollisionEventType,
    pub body_a: PhysicsBodyId,
    pub body_b: PhysicsBodyId,
    pub contact_point: Vec3,
    pub normal: Vec3,
    pub penetration: f32,
}

/// Contact manifold for persistent contacts
#[derive(Debug, Clone)]
pub(super) struct ContactManifold {
    pub(super) body_a: PhysicsBodyId,
    pub(super) body_b: PhysicsBodyId,
    pub(super) contact_point: Vec3,
    pub(super) normal: Vec3,
    pub(super) penetration: f32,
    pub(super) frame_count: u32,
    // Warm-starting impulses for improved stability
    pub(super) normal_impulse: f32,   // Last frame's normal impulse (restitution+collision)
    pub(super) friction_impulse: f32, // Last frame's friction impulse
}

/// Physics statistics
#[derive(Debug, Clone, Default)]
pub struct PhysicsStats {
    pub bodies: usize,
    pub constraints: usize,
    pub sleeping_bodies: usize,
    pub collisions_resolved: u64,
    pub ray_casts_performed: u64,
    pub active_contacts: usize,
    pub islands: usize,
}
