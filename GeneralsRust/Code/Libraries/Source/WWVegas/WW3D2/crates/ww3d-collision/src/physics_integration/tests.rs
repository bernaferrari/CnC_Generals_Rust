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


#[test]
fn physics_worlds_allocate_independent_body_ids() {
    use std::sync::{Arc, Barrier, Mutex};
    let barrier = Arc::new(Barrier::new(2));
    let ids_a = Arc::new(Mutex::new(Vec::new()));
    let ids_b = Arc::new(Mutex::new(Vec::new()));
    let spawn = |ids: Arc<Mutex<Vec<PhysicsBodyId>>>, barrier: Arc<Barrier>| {
        std::thread::spawn(move || {
            let mut world = PhysicsWorld::new();
            barrier.wait();
            for _ in 0..8 {
                let id = world.create_body(RigidBodyDesc::default());
                ids.lock().unwrap().push(id);
            }
        })
    };
    let t1 = spawn(ids_a.clone(), barrier.clone());
    let t2 = spawn(ids_b.clone(), barrier);
    t1.join().unwrap();
    t2.join().unwrap();
    let a = ids_a.lock().unwrap().clone();
    let b = ids_b.lock().unwrap().clone();
    assert_eq!(a.len(), 8);
    assert_eq!(b.len(), 8);
    // Worlds own separate counters — both can mint the same sequence.
    assert_eq!(a, b);
    assert_eq!(a[0], PhysicsBodyId(1));
    assert_eq!(a[7], PhysicsBodyId(8));
}

#[test]
fn test_physics_world_creation() {
    let world = PhysicsWorld::new();
    assert_eq!(world.bodies.len(), 0);
    assert_eq!(world.constraints.len(), 0);
}

#[test]
fn test_rigid_body_creation() {
    let mut world = PhysicsWorld::new();
    let desc = RigidBodyDesc {
        position: Vec3::new(0.0, 5.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let body_id = world.create_body(desc);
    let body = world.get_body(body_id).unwrap();

    assert_eq!(body.position, Vec3::new(0.0, 5.0, 0.0));
    assert_eq!(body.mass, 1.0);
}

#[test]
fn test_sphere_sphere_collision() {
    let mut world = PhysicsWorld::new();

    let desc1 = RigidBodyDesc {
        position: Vec3::ZERO,
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let desc2 = RigidBodyDesc {
        position: Vec3::new(1.5, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let body1 = world.create_body(desc1);
    let body2 = world.create_body(desc2);

    // Step physics to detect collision
    world.step();

    // Check if collision was detected and resolved
    let body1_after = world.get_body(body1).unwrap();
    let body2_after = world.get_body(body2).unwrap();

    // Bodies should have moved apart due to collision response
    let distance = (body1_after.position - body2_after.position).length();
    assert!(distance >= 1.9); // Should be at least 2.0 (radii sum) minus some tolerance
}

#[test]
fn test_ray_cast() {
    let mut world = PhysicsWorld::new();

    let desc = RigidBodyDesc {
        position: Vec3::ZERO,
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Cast ray from left towards sphere center
    let hit = world.ray_cast(Vec3::new(-2.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 10.0);

    assert!(hit.is_some());
    let hit = hit.unwrap();
    assert_eq!(hit.body, body_id);
    assert!(hit.distance > 0.0 && hit.distance < 2.0);
}

#[test]
fn test_ray_cast_hits_rotated_box_outside_unrotated_aabb() {
    let mut world = PhysicsWorld::new();
    let rotation = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_4);

    let body_id = world.create_body(RigidBodyDesc {
        position: Vec3::ZERO,
        rotation,
        shape: CollisionShape::Box {
            half_extents: Vec3::new(2.0, 0.25, 0.25),
        },
        ..Default::default()
    });

    // At z=1.0 this ray is outside the old unrotated AABB (z extent 0.25),
    // but it intersects the 45-degree oriented box, matching C++ OBBox ray tests.
    let hit = world
        .ray_cast(Vec3::new(-4.0, 0.0, 1.0), Vec3::new(1.0, 0.0, 0.0), 10.0)
        .expect("ray should hit the rotated box");

    assert_eq!(hit.body, body_id);
    assert!((hit.distance - 2.6464467).abs() < 0.0001);
    assert!((hit.point - Vec3::new(-1.3535533, 0.0, 1.0)).length() < 0.0001);

    let expected_normal = rotation * Vec3::new(0.0, 0.0, -1.0);
    assert!(hit.normal.dot(expected_normal) > 0.999);
}

#[test]
fn test_ray_cast_hits_mesh_triangle() {
    let mut world = PhysicsWorld::new();

    let body_id = world.create_body(RigidBodyDesc {
        position: Vec3::ZERO,
        shape: CollisionShape::Mesh {
            vertices: vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            indices: vec![0, 1, 2],
        },
        ..Default::default()
    });

    let hit = world
        .ray_cast(Vec3::new(0.0, 0.0, -2.0), Vec3::new(0.0, 0.0, 1.0), 10.0)
        .expect("ray should hit mesh triangle");

    assert_eq!(hit.body, body_id);
    assert!((hit.distance - 2.0).abs() < 0.0001);
    assert!(hit.point.length() < 0.0001);
    assert!(hit.normal.dot(Vec3::Z) > 0.999);
}

#[test]
fn test_ray_cast_mesh_uses_body_transform_and_closest_triangle() {
    let mut world = PhysicsWorld::new();
    let rotation = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2);

    let body_id = world.create_body(RigidBodyDesc {
        position: Vec3::new(2.0, 0.0, 0.0),
        rotation,
        shape: CollisionShape::Mesh {
            vertices: vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, -1.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(-1.0, -1.0, 1.0),
                Vec3::new(1.0, -1.0, 1.0),
                Vec3::new(0.0, 1.0, 1.0),
            ],
            indices: vec![3, 4, 5, 0, 1, 2],
        },
        ..Default::default()
    });

    let hit = world
        .ray_cast(Vec3::new(4.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0), 10.0)
        .expect("ray should hit transformed mesh");

    assert_eq!(hit.body, body_id);
    assert!((hit.distance - 1.0).abs() < 0.0001);
    assert!((hit.point - Vec3::new(3.0, 0.0, 0.0)).length() < 0.0001);
    assert!(hit.normal.dot(rotation * Vec3::Z) > 0.999);
}

#[test]
fn test_ray_cast_hits_capsule_side() {
    let mut world = PhysicsWorld::new();

    let body_id = world.create_body(RigidBodyDesc {
        position: Vec3::ZERO,
        shape: CollisionShape::Capsule {
            radius: 0.5,
            height: 4.0,
        },
        ..Default::default()
    });

    let hit = world
        .ray_cast(Vec3::new(-2.0, 0.0, 0.0), Vec3::X, 10.0)
        .expect("ray should hit capsule side");

    assert_eq!(hit.body, body_id);
    assert!((hit.distance - 1.5).abs() < 0.0001);
    assert!((hit.point - Vec3::new(-0.5, 0.0, 0.0)).length() < 0.0001);
    assert!(hit.normal.dot(Vec3::NEG_X) > 0.999);
}

#[test]
fn test_ray_cast_hits_capsule_cap_with_body_transform() {
    let mut world = PhysicsWorld::new();
    let rotation = Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2);

    let body_id = world.create_body(RigidBodyDesc {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation,
        shape: CollisionShape::Capsule {
            radius: 0.5,
            height: 4.0,
        },
        ..Default::default()
    });

    let hit = world
        .ray_cast(Vec3::new(-2.0, 0.0, 0.0), Vec3::X, 10.0)
        .expect("ray should hit rotated capsule cap");

    assert_eq!(hit.body, body_id);
    assert!((hit.distance - 0.5).abs() < 0.0001);
    assert!((hit.point - Vec3::new(-1.5, 0.0, 0.0)).length() < 0.0001);
    assert!(hit.normal.dot(Vec3::NEG_X) > 0.999);
}

#[test]
fn test_sphere_capsule_collision_detects_closest_segment_point() {
    let sphere = test_body(
        Vec3::new(0.8, 0.0, 0.0),
        Quat::IDENTITY,
        CollisionShape::Sphere { radius: 0.5 },
    );
    let capsule = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Capsule {
            radius: 0.5,
            height: 2.0,
        },
    );

    let collision = sphere
        .collide_with(&capsule)
        .expect("sphere should overlap capsule");
    assert!((collision.penetration - 0.2).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::NEG_X) > 0.999);
    assert!(collision.contact_point.length() < 0.0001);
}

#[test]
fn test_capsule_capsule_collision_uses_segment_closest_points() {
    let capsule_a = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Capsule {
            radius: 0.5,
            height: 2.0,
        },
    );
    let capsule_b = test_body(
        Vec3::new(0.8, 0.0, 0.0),
        Quat::IDENTITY,
        CollisionShape::Capsule {
            radius: 0.5,
            height: 2.0,
        },
    );

    let collision = capsule_a
        .collide_with(&capsule_b)
        .expect("capsules should overlap");
    assert!((collision.penetration - 0.2).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::X) > 0.999);
    assert!((collision.contact_point.x - 0.4).abs() < 0.0001);
    assert!(collision.contact_point.y.abs() <= 1.0);
    assert!(collision.contact_point.z.abs() < 0.0001);
}

#[test]
fn test_box_capsule_collision_detects_side_overlap() {
    let box_body = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Box {
            half_extents: Vec3::ONE,
        },
    );
    let capsule = test_body(
        Vec3::new(1.4, 0.0, 0.0),
        Quat::IDENTITY,
        CollisionShape::Capsule {
            radius: 0.5,
            height: 2.0,
        },
    );

    let collision = box_body
        .collide_with(&capsule)
        .expect("box should overlap capsule");
    assert!((collision.penetration - 0.1).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::X) > 0.999);
    assert!((collision.contact_point.x - 1.0).abs() < 0.0001);
    assert!(collision.contact_point.y.abs() <= 1.0);
    assert!(collision.contact_point.z.abs() < 0.0001);
}

#[test]
fn test_capsule_box_collision_inverts_normal() {
    let capsule = test_body(
        Vec3::new(1.4, 0.0, 0.0),
        Quat::IDENTITY,
        CollisionShape::Capsule {
            radius: 0.5,
            height: 2.0,
        },
    );
    let box_body = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Box {
            half_extents: Vec3::ONE,
        },
    );

    let collision = capsule
        .collide_with(&box_body)
        .expect("capsule should overlap box");
    assert!((collision.penetration - 0.1).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::NEG_X) > 0.999);
    assert!((collision.contact_point.x - 1.0).abs() < 0.0001);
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

#[test]
fn test_sphere_mesh_collision_uses_triangle_surface() {
    let sphere = test_body(
        Vec3::new(0.0, 0.0, -0.25),
        Quat::IDENTITY,
        CollisionShape::Sphere { radius: 0.5 },
    );
    let mesh = flat_mesh_body(Vec3::ZERO, Quat::IDENTITY);

    let collision = sphere
        .collide_with(&mesh)
        .expect("sphere should overlap mesh triangle");
    assert!((collision.penetration - 0.25).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::Z) > 0.999);
    assert!(collision.contact_point.length() < 0.0001);
}

#[test]
fn test_mesh_sphere_collision_inverts_normal() {
    let mesh = flat_mesh_body(Vec3::ZERO, Quat::IDENTITY);
    let sphere = test_body(
        Vec3::new(0.0, 0.0, -0.25),
        Quat::IDENTITY,
        CollisionShape::Sphere { radius: 0.5 },
    );

    let collision = mesh
        .collide_with(&sphere)
        .expect("mesh should overlap sphere");
    assert!((collision.penetration - 0.25).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::NEG_Z) > 0.999);
}

#[test]
fn test_box_mesh_collision_handles_rotated_mesh_transform() {
    let box_body = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Box {
            half_extents: Vec3::splat(0.5),
        },
    );
    let mesh = flat_mesh_body(
        Vec3::new(0.0, 0.0, 0.45),
        Quat::from_axis_angle(Vec3::Z, std::f32::consts::FRAC_PI_2),
    );

    let collision = box_body
        .collide_with(&mesh)
        .expect("box should intersect transformed mesh triangle");
    assert!((collision.penetration - 0.05).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::Z) > 0.999);
    assert!(collision.contact_point.z <= 0.5);
}

#[test]
fn test_capsule_mesh_collision_uses_segment_triangle_distance() {
    let capsule = test_body(
        Vec3::new(0.0, 0.0, -0.25),
        Quat::IDENTITY,
        CollisionShape::Capsule {
            radius: 0.5,
            height: 2.0,
        },
    );
    let mesh = flat_mesh_body(Vec3::ZERO, Quat::IDENTITY);

    let collision = capsule
        .collide_with(&mesh)
        .expect("capsule should overlap mesh triangle");
    assert!((collision.penetration - 0.25).abs() < 0.0001);
    assert!(collision.normal.dot(Vec3::Z) > 0.999);
}

#[test]
fn test_mesh_mesh_collision_detects_triangle_intersection() {
    let mesh_a = flat_mesh_body(Vec3::ZERO, Quat::IDENTITY);
    let mesh_b = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Mesh {
            vertices: vec![
                Vec3::new(0.0, -1.0, -1.0),
                Vec3::new(0.0, -1.0, 1.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            indices: vec![0, 1, 2],
        },
    );

    let collision = mesh_a
        .collide_with(&mesh_b)
        .expect("crossing mesh triangles should collide");
    assert!(collision.penetration > 0.0);
    assert!(collision.normal.length() > 0.999);
}

#[test]
fn test_mesh_mesh_collision_detects_coplanar_overlap() {
    let mesh_a = flat_mesh_body(Vec3::ZERO, Quat::IDENTITY);
    let mesh_b = test_body(
        Vec3::new(0.25, 0.0, 0.0),
        Quat::IDENTITY,
        CollisionShape::Mesh {
            vertices: vec![
                Vec3::new(-0.5, -0.5, 0.0),
                Vec3::new(0.5, -0.5, 0.0),
                Vec3::new(0.0, 0.5, 0.0),
            ],
            indices: vec![0, 1, 2],
        },
    );

    let collision = mesh_a
        .collide_with(&mesh_b)
        .expect("coplanar overlapping mesh triangles should collide");
    assert!(collision.penetration > 0.0);
    assert!(collision.normal.length() > 0.999);
}

#[test]
fn test_mesh_collision_skips_invalid_indices() {
    let sphere = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Sphere { radius: 1.0 },
    );
    let mesh = test_body(
        Vec3::ZERO,
        Quat::IDENTITY,
        CollisionShape::Mesh {
            vertices: vec![Vec3::ZERO],
            indices: vec![0, 1, 2],
        },
    );

    assert!(sphere.collide_with(&mesh).is_none());
}

#[test]
fn test_gravity() {
    let mut world = PhysicsWorld::new();

    let desc = RigidBodyDesc {
        position: Vec3::new(0.0, 10.0, 0.0),
        linear_velocity: Vec3::new(1.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Step physics multiple times
    for _ in 0..10 {
        world.step();
    }

    let body = world.get_body(body_id).unwrap();

    // Body should have fallen due to gravity
    assert!(body.position.y < 10.0);

    // Body should still have horizontal velocity (not affected by gravity)
    assert!(body.linear_velocity.x > 0.5);
}

#[test]
fn test_rotational_dynamics() {
    let mut world = PhysicsWorld::new();

    let desc = RigidBodyDesc {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        angular_velocity: Vec3::new(0.0, 1.0, 0.0), // Spin around Y-axis
        shape: CollisionShape::Box {
            half_extents: Vec3::new(2.0, 0.5, 0.5),
        },
        mass: 1.0,
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Step physics
    for _ in 0..10 {
        world.step();
    }

    let body = world.get_body(body_id).unwrap();

    // Body should have rotated
    assert!(body.rotation != Quat::IDENTITY);

    // Angular velocity should be maintained (with some damping)
    assert!(body.angular_velocity.length() > 0.1);
}

#[test]
fn test_obb_collision_rotated() {
    let mut world = PhysicsWorld::new();

    // Create two boxes at 45-degree angles that overlap
    let rotation1 = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_4);
    let rotation2 = Quat::from_axis_angle(Vec3::Y, -std::f32::consts::FRAC_PI_4);

    let desc1 = RigidBodyDesc {
        position: Vec3::new(0.0, 0.0, 0.0),
        rotation: rotation1,
        shape: CollisionShape::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        },
        ..Default::default()
    };

    let desc2 = RigidBodyDesc {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation: rotation2,
        shape: CollisionShape::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        },
        ..Default::default()
    };

    let body1 = world.create_body(desc1);
    let body2 = world.create_body(desc2);

    // Step physics a few times to allow iterative solver to push bodies apart.
    for _ in 0..5 {
        world.step();
    }

    // Bodies should have separated
    let body1_after = world.get_body(body1).unwrap();
    let body2_after = world.get_body(body2).unwrap();

    let distance = (body1_after.position - body2_after.position).length();
    // They should have moved apart
    assert!(distance > 1.0);
}

#[test]
fn test_sleep_system() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);

    // Create a body with low initial velocity
    let desc = RigidBodyDesc {
        position: Vec3::new(0.0, 0.0, 0.0),
        linear_velocity: Vec3::new(0.01, 0.0, 0.0),
        angular_velocity: Vec3::ZERO,
        shape: CollisionShape::Sphere { radius: 1.0 },
        linear_damping: 0.9, // High damping to slow it down quickly
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Step physics many times to let body settle
    for _ in 0..200 {
        world.step();
    }

    let body = world.get_body(body_id).unwrap();

    // Body should be sleeping after settling
    assert!(body.is_sleeping);
    assert_eq!(body.linear_velocity, Vec3::ZERO);
    assert_eq!(body.angular_velocity, Vec3::ZERO);

    // Stats should show sleeping bodies
    let stats = world.get_stats();
    assert_eq!(stats.sleeping_bodies, 1);
}

#[test]
fn test_sleep_wake_on_collision() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);

    // Create a sleeping body
    let desc1 = RigidBodyDesc {
        position: Vec3::new(0.0, 0.0, 0.0),
        linear_velocity: Vec3::ZERO,
        shape: CollisionShape::Sphere { radius: 1.0 },
        linear_damping: 0.9,
        ..Default::default()
    };

    let body1 = world.create_body(desc1);

    // Let it settle and sleep
    for _ in 0..100 {
        world.step();
    }

    let body = world.get_body(body1).unwrap();
    assert!(body.is_sleeping);

    // Create a second body moving towards the first
    let desc2 = RigidBodyDesc {
        position: Vec3::new(3.0, 0.0, 0.0),
        linear_velocity: Vec3::new(-6.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    world.create_body(desc2);

    // Step physics until collision
    for _ in 0..30 {
        world.step();
    }

    // First body should be awake now
    let body1_after = world.get_body(body1).unwrap();
    assert!(!body1_after.is_sleeping);
}

#[test]
fn test_sphere_box_rotated_collision() {
    let mut world = PhysicsWorld::new();

    // Sphere approaching a rotated box
    let desc1 = RigidBodyDesc {
        position: Vec3::new(0.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let rotation = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_4);
    let desc2 = RigidBodyDesc {
        position: Vec3::new(1.0, 0.0, 0.0),
        rotation,
        shape: CollisionShape::Box {
            half_extents: Vec3::new(0.5, 0.5, 0.5),
        },
        ..Default::default()
    };

    let body1 = world.create_body(desc1);
    let body2 = world.create_body(desc2);

    // Step physics
    world.step();

    // Collision should be detected and resolved
    let body1_after = world.get_body(body1).unwrap();
    let body2_after = world.get_body(body2).unwrap();

    let distance = (body1_after.position - body2_after.position).length();
    assert!(distance > 1.0); // Should be separated
}

#[test]
fn test_inertia_tensor_updates() {
    let mut world = PhysicsWorld::new();

    let desc = RigidBodyDesc {
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        angular_velocity: Vec3::new(1.0, 0.0, 0.0),
        shape: CollisionShape::Box {
            half_extents: Vec3::new(1.0, 2.0, 0.5),
        },
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    let body_initial = world.get_body(body_id).unwrap();
    let initial_inertia = body_initial.inv_inertia_world;

    // Step physics to rotate body
    for _ in 0..10 {
        world.step();
    }

    let body_after = world.get_body(body_id).unwrap();
    let after_inertia = body_after.inv_inertia_world;

    // World-space inertia should have changed due to rotation
    assert!(initial_inertia != after_inertia);
}

#[test]
fn test_spatial_grid_performance() {
    let mut world = PhysicsWorld::new();

    // Create many bodies spread out in space
    for i in 0..100 {
        let x = (i % 10) as f32 * 10.0;
        let z = (i / 10) as f32 * 10.0;

        let desc = RigidBodyDesc {
            position: Vec3::new(x, 0.0, z),
            shape: CollisionShape::Sphere { radius: 1.0 },
            ..Default::default()
        };

        world.create_body(desc);
    }

    // Step physics - should use spatial grid
    world.step();

    // All bodies should still exist
    assert_eq!(world.get_stats().bodies, 100);
}

#[test]
fn test_friction_and_restitution() {
    let mut world = PhysicsWorld::new();

    // Ground plane (static box)
    let ground = RigidBodyDesc {
        position: Vec3::new(0.0, -5.0, 0.0),
        mass: 0.0, // Static
        shape: CollisionShape::Box {
            half_extents: Vec3::new(100.0, 1.0, 100.0),
        },
        friction: 0.5,
        ..Default::default()
    };

    world.create_body(ground);

    // Bouncy ball
    let ball = RigidBodyDesc {
        position: Vec3::new(0.0, 10.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        restitution: 0.8, // Very bouncy
        friction: 0.3,
        ..Default::default()
    };

    let ball_id = world.create_body(ball);

    // Step physics to let ball fall and bounce
    for _ in 0..100 {
        world.step();
    }

    let ball_after = world.get_body(ball_id).unwrap();

    // Ball should have bounced and settled near ground
    assert!(ball_after.position.y > -5.0);
    assert!(ball_after.position.y < 10.0);
}

#[test]
fn test_angular_momentum_conservation() {
    let mut world = PhysicsWorld::new();

    // Create a spinning box with no external forces
    world.gravity = Vec3::ZERO; // Disable gravity

    let desc = RigidBodyDesc {
        position: Vec3::ZERO,
        angular_velocity: Vec3::new(1.0, 2.0, 0.5),
        shape: CollisionShape::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        },
        angular_damping: 0.0, // No damping
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    let initial_body = world.get_body(body_id).unwrap();
    let initial_angular_vel = initial_body.angular_velocity;

    // Step physics
    for _ in 0..100 {
        world.step();
    }

    let final_body = world.get_body(body_id).unwrap();
    let final_angular_vel = final_body.angular_velocity;

    // Angular velocity magnitude should be conserved (within tolerance)
    let initial_mag = initial_angular_vel.length();
    let final_mag = final_angular_vel.length();
    assert!((initial_mag - final_mag).abs() < 0.1);
}

#[test]
fn test_distance_constraint() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);

    // Create two bodies
    let desc1 = RigidBodyDesc {
        position: Vec3::new(-2.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 0.5 },
        ..Default::default()
    };

    let desc2 = RigidBodyDesc {
        position: Vec3::new(2.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 0.5 },
        ..Default::default()
    };

    let body1 = world.create_body(desc1);
    let body2 = world.create_body(desc2);

    // Add distance constraint
    let constraint = DistanceConstraint::new(
        body1,
        body2,
        Vec3::ZERO, // Local anchors at body centers
        Vec3::ZERO,
        4.0, // Match initial spacing
        0.0, // Rigid constraint
    );
    world.add_constraint(Box::new(constraint));

    // Apply force to one body
    world.apply_force(body1, Vec3::new(-100.0, 0.0, 0.0));

    // Step physics
    for _ in 0..60 {
        world.step();
    }

    // Check that distance is maintained
    let b1 = world.get_body(body1).unwrap();
    let b2 = world.get_body(body2).unwrap();
    let distance = (b2.position - b1.position).length();

    assert!((distance - 4.0).abs() < 0.1);
}

#[test]
fn test_collision_callbacks() {
    use std::sync::{Arc, Mutex};

    let mut world = PhysicsWorld::new();

    // Track collision events
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_clone = events.clone();

    world.set_collision_callback(move |event: &CollisionEvent| {
        events_clone.lock().unwrap().push(event.event_type);
    });

    // Create two overlapping bodies
    let desc1 = RigidBodyDesc {
        position: Vec3::new(0.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let desc2 = RigidBodyDesc {
        position: Vec3::new(1.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    world.create_body(desc1);
    world.create_body(desc2);

    // First step should generate Enter event
    world.step();

    let event_types = events.lock().unwrap();
    assert!(!event_types.is_empty());
    assert!(event_types.contains(&CollisionEventType::Enter));
}

#[test]
fn test_apply_force() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);

    let desc = RigidBodyDesc {
        position: Vec3::ZERO,
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Apply force
    world.apply_force(body_id, Vec3::new(10.0, 0.0, 0.0));

    // Step physics
    for _ in 0..10 {
        world.step();
    }

    let body = world.get_body(body_id).unwrap();
    // Body should have moved in the direction of force
    assert!(body.position.x > 0.0);
    assert!(body.linear_velocity.x > 0.0);
}

#[test]
fn test_apply_impulse_at_point() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);

    let desc = RigidBodyDesc {
        position: Vec3::ZERO,
        shape: CollisionShape::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        },
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Apply impulse at corner to induce rotation
    let impulse = Vec3::new(0.0, 10.0, 0.0);
    let point = Vec3::new(1.0, 0.0, 0.0); // Right side

    world.apply_impulse_at_point(body_id, impulse, point);

    // Step physics
    for _ in 0..10 {
        world.step();
    }

    let body = world.get_body(body_id).unwrap();
    // Body should have both linear and angular velocity
    assert!(body.linear_velocity.length() > 0.0);
    assert!(body.angular_velocity.length() > 0.0);
}

#[test]
fn test_contact_caching() {
    let mut world = PhysicsWorld::new();

    // Create two bodies in contact
    let desc1 = RigidBodyDesc {
        position: Vec3::new(0.0, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        linear_velocity: Vec3::ZERO,
        ..Default::default()
    };

    let desc2 = RigidBodyDesc {
        position: Vec3::new(1.5, 0.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        linear_velocity: Vec3::ZERO,
        ..Default::default()
    };

    world.create_body(desc1);
    world.create_body(desc2);

    // Step once
    world.step();

    let stats = world.get_stats();
    let initial_contacts = stats.active_contacts;
    assert!(initial_contacts > 0);

    // Step again - contacts should be cached
    world.step();

    let stats = world.get_stats();
    assert_eq!(stats.active_contacts, initial_contacts);
}

#[test]
fn test_material_properties() {
    let mut world = PhysicsWorld::new();

    // Create ground
    let ground = RigidBodyDesc {
        position: Vec3::new(0.0, -5.0, 0.0),
        mass: 0.0, // Static
        shape: CollisionShape::Box {
            half_extents: Vec3::new(100.0, 1.0, 100.0),
        },
        friction: 0.8,
        ..Default::default()
    };

    world.create_body(ground);

    // Create bouncy ball
    let ball = RigidBodyDesc {
        position: Vec3::new(0.0, 10.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        restitution: 0.9, // Very bouncy
        friction: 0.1,
        ..Default::default()
    };

    let ball_id = world.create_body(ball);

    // Let ball fall and bounce
    for _ in 0..200 {
        world.step();
    }

    let ball_after = world.get_body(ball_id).unwrap();
    // Ball should have bounced
    assert!(ball_after.position.y > -4.2);
}

#[test]
fn test_multiple_substeps() {
    let mut world = PhysicsWorld::new();
    world.set_sub_steps(16); // High precision

    let desc = RigidBodyDesc {
        position: Vec3::new(0.0, 10.0, 0.0),
        shape: CollisionShape::Sphere { radius: 1.0 },
        ..Default::default()
    };

    let body_id = world.create_body(desc);

    // Step physics
    for _ in 0..60 {
        world.step();
    }

    let body = world.get_body(body_id).unwrap();
    // With more substeps, simulation should be more stable
    assert!(body.position.y < 10.0); // Fell
    assert!(body.position.y > -100.0); // Didn't fall through floor
}
