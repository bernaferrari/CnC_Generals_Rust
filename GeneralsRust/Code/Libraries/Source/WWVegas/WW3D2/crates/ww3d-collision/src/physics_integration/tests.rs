use super::*;
use glam::{Quat, Vec3};
use std::sync::atomic::AtomicU64;

fn test_body(position: Vec3, rotation: Quat, shape: CollisionShape) -> RigidBody {
    static TEST_IDS: AtomicU64 = AtomicU64::new(1);
    RigidBody::new(
        RigidBodyDesc {
            position,
            rotation,
            shape,
            ..Default::default()
        },
        PhysicsBodyId::next(&TEST_IDS),
    )
}

fn flat_mesh_body(position: Vec3, rotation: Quat) -> RigidBody {
    test_body(
        position,
        rotation,
        CollisionShape::Mesh {
            vertices: vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            indices: vec![0, 1, 2],
        },
    )
}

