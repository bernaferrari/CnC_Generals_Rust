use glam::{Mat3, Mat4, Vec3};
use std::sync::atomic::{AtomicU64, Ordering};

use super::types::Quaternion;

/// Unique identifier for physics bodies
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhysicsBodyId(pub(super) u64);

impl PhysicsBodyId {
    pub(super) fn next(counter: &AtomicU64) -> Self {
        Self(counter.fetch_add(1, Ordering::SeqCst))
    }
}

/// Rigid body description for creation
#[derive(Debug, Clone)]
pub struct RigidBodyDesc {
    pub position: Vec3,
    pub rotation: Quaternion,
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub mass: f32,
    pub shape: CollisionShape,
    pub restitution: f32,
    pub friction: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
}

impl Default for RigidBodyDesc {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quaternion::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            mass: 1.0,
            shape: CollisionShape::Sphere { radius: 1.0 },
            restitution: 0.3,
            friction: 0.5,
            linear_damping: 0.1,
            angular_damping: 0.1,
        }
    }
}

/// Collision shapes
#[derive(Debug, Clone)]
pub enum CollisionShape {
    Sphere {
        radius: f32,
    },
    Box {
        half_extents: Vec3,
    },
    Capsule {
        radius: f32,
        height: f32,
    },
    Mesh {
        vertices: Vec<Vec3>,
        indices: Vec<u32>,
    },
}

/// Rigid body
#[derive(Debug, Clone)]
pub struct RigidBody {
    pub id: PhysicsBodyId,
    pub position: Vec3,
    pub rotation: Quaternion,
    pub transform: Mat4,

    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub force: Vec3,
    pub torque: Vec3,

    pub mass: f32,
    pub inv_mass: f32,
    pub inertia_local: Mat3,     // Local-space inertia tensor
    pub inv_inertia_local: Mat3, // Local-space inverse inertia tensor
    pub inv_inertia_world: Mat3, // World-space inverse inertia tensor (updated each frame)

    pub shape: CollisionShape,
    pub restitution: f32,
    pub friction: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub is_sleeping: bool,
    pub sleep_timer: f32,
}

impl RigidBody {
    pub(super) fn new(desc: RigidBodyDesc, id: PhysicsBodyId) -> Self {
        let inv_mass = if desc.mass > 0.0 {
            1.0 / desc.mass
        } else {
            0.0
        };

        // Calculate inertia tensor based on shape (diagonal tensor in local space)
        let inertia_local = Self::calculate_inertia(&desc.shape, desc.mass);
        let inv_inertia_local = Self::invert_inertia_tensor(inertia_local);

        // Initial world-space inverse inertia (will be updated each frame)
        let rot_mat = Mat3::from_quat(desc.rotation);
        let inv_inertia_world = rot_mat * inv_inertia_local * rot_mat.transpose();

        Self {
            id,
            position: desc.position,
            rotation: desc.rotation,
            transform: Mat4::IDENTITY,
            linear_velocity: desc.linear_velocity,
            angular_velocity: desc.angular_velocity,
            force: Vec3::ZERO,
            torque: Vec3::ZERO,
            mass: desc.mass,
            inv_mass,
            inertia_local,
            inv_inertia_local,
            inv_inertia_world,
            shape: desc.shape,
            restitution: desc.restitution,
            friction: desc.friction,
            linear_damping: desc.linear_damping,
            angular_damping: desc.angular_damping,
            is_sleeping: false,
            sleep_timer: 0.0,
        }
    }

    fn calculate_inertia(shape: &CollisionShape, mass: f32) -> Mat3 {
        if mass <= 0.0 {
            return Mat3::ZERO;
        }

        match shape {
            CollisionShape::Sphere { radius } => {
                let i = (2.0 / 5.0) * mass * radius * radius;
                Mat3::from_diagonal(Vec3::new(i, i, i))
            }
            CollisionShape::Box { half_extents } => {
                // Full extents for proper formula
                let x = half_extents.x * 2.0;
                let y = half_extents.y * 2.0;
                let z = half_extents.z * 2.0;
                let i_x = (1.0 / 12.0) * mass * (y * y + z * z);
                let i_y = (1.0 / 12.0) * mass * (x * x + z * z);
                let i_z = (1.0 / 12.0) * mass * (x * x + y * y);
                Mat3::from_diagonal(Vec3::new(i_x, i_y, i_z))
            }
            CollisionShape::Capsule { radius, height } => {
                // Approximate as cylinder
                let r2 = radius * radius;
                let h2 = height * height;
                let i_x = mass * (3.0 * r2 + h2) / 12.0;
                let i_z = i_x;
                let i_y = mass * r2 / 2.0;
                Mat3::from_diagonal(Vec3::new(i_x, i_y, i_z))
            }
            CollisionShape::Mesh { .. } => {
                // For mesh, use sphere approximation
                let radius = 1.0; // Approximate radius
                let i = (2.0 / 5.0) * mass * radius * radius;
                Mat3::from_diagonal(Vec3::new(i, i, i))
            }
        }
    }

    fn invert_inertia_tensor(inertia: Mat3) -> Mat3 {
        // For diagonal tensors, inversion is simple
        let diag = Vec3::new(inertia.x_axis.x, inertia.y_axis.y, inertia.z_axis.z);
        if diag.x > 0.0 && diag.y > 0.0 && diag.z > 0.0 {
            Mat3::from_diagonal(Vec3::new(1.0 / diag.x, 1.0 / diag.y, 1.0 / diag.z))
        } else {
            Mat3::ZERO
        }
    }

    pub fn update_world_inertia_tensor(&mut self) {
        let rot_mat = Mat3::from_quat(self.rotation);
        self.inv_inertia_world = rot_mat * self.inv_inertia_local * rot_mat.transpose();
    }

    pub fn update_transform(&mut self) {
        self.transform = Mat4::from_translation(self.position) * Mat4::from_quat(self.rotation);
    }

    /// Recompute inertia tensor from current mass and shape
    /// This should be called after mass changes
    pub fn recompute_inertia_tensor(&mut self) {
        self.inertia_local = Self::calculate_inertia(&self.shape, self.mass);
        self.inv_inertia_local = Self::invert_inertia_tensor(self.inertia_local);
        self.update_world_inertia_tensor();
    }
}
