//! Unit and randomized differential tests for `spatial_index`.

use glam::{Vec2, Vec3, Vec3Swizzles};

use super::shapes::swept_aabb_hits_aabb_xz;
use super::*;

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f32(&mut self, lo: f32, hi: f32) -> f32 {
        let u = (self.next_u64() >> 40) as f32 / ((1u32 << 24) as f32);
        lo + (hi - lo) * u
    }

    fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }
}

fn assert_unit_finite(v: Vec3) {
    assert!(v.is_finite(), "normal not finite: {v:?}");
    assert!(
        (v.length() - 1.0).abs() < 1e-4,
        "normal not unit length: {v:?} (len={})",
        v.length()
    );
}

fn make_mixed_bodies(rng: &mut XorShift64, count: usize) -> Vec<SpatialBody> {
    (0..count)
        .map(|i| {
            let id = (i as u32) + 1;
            let center = Vec3::new(
                rng.next_f32(-40.0, 440.0),
                rng.next_f32(-5.0, 30.0),
                rng.next_f32(-40.0, 440.0),
            );
            let velocity = Vec3::new(
                rng.next_f32(-25.0, 25.0),
                rng.next_f32(-4.0, 4.0),
                rng.next_f32(-25.0, 25.0),
            );
            let shape = match i % 16 {
                0 => CollisionShape::Obb {
                    // Oversized giant structure that must go to oversized bucket.
                    half_extents: Vec3::new(
                        rng.next_f32(80.0, 120.0),
                        rng.next_f32(10.0, 25.0),
                        rng.next_f32(80.0, 120.0),
                    ),
                    yaw: rng.next_f32(-core::f32::consts::PI, core::f32::consts::PI),
                },
                1..=6 => CollisionShape::Circle {
                    radius: rng.next_f32(1.0, 14.0),
                    half_height: rng.next_f32(1.0, 8.0),
                },
                7..=12 => CollisionShape::Obb {
                    half_extents: Vec3::new(
                        rng.next_f32(2.0, 18.0),
                        rng.next_f32(1.5, 10.0),
                        rng.next_f32(2.0, 18.0),
                    ),
                    yaw: rng.next_f32(-core::f32::consts::PI, core::f32::consts::PI),
                },
                _ => CollisionShape::Capsule {
                    p0: Vec3::new(
                        rng.next_f32(-12.0, 0.0),
                        rng.next_f32(-3.0, 3.0),
                        rng.next_f32(-12.0, 0.0),
                    ),
                    p1: Vec3::new(
                        rng.next_f32(0.0, 12.0),
                        rng.next_f32(-3.0, 3.0),
                        rng.next_f32(0.0, 12.0),
                    ),
                    radius: rng.next_f32(0.5, 4.0),
                },
            };
            SpatialBody {
                id,
                center,
                velocity,
                shape,
                layer: (i % 3) as u8,
                category_mask: 1u32 << (i % 5),
                solid: i % 7 != 0,
            }
        })
        .collect()
}

#[test]
fn swept_circle_circle_catches_fast_tunneling_projectile_at_exact_t() {
    let a_r = 1.0_f32;
    let b_r = 1.0_f32;
    let dt = 1.0_f32;
    // Fast projectile travels 10x combined radius in one step.
    let hit = sweep_circle_circle(
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        a_r,
        Vec3::new(10.0, 2.0, 0.0),
        Vec3::ZERO,
        b_r,
        dt,
    )
    .expect("must not tunnel");
    // Distance to contact is 10 - (1 + 1) = 8; at speed 20, t = 8/20 = 0.4.
    assert!((hit.time - 0.4).abs() < 1e-6, "got t={}", hit.time);
    assert!(!hit.initial_overlap);
    assert_unit_finite(hit.normal);
    assert!((hit.normal.x - (-1.0)).abs() < 1e-5);
    assert!((hit.point.x - 9.0).abs() < 1e-5);
}

#[test]
fn swept_circle_circle_edge_cases_never_nan_and_produce_unit_normals() {
    // Already overlapping concentric.
    let overlap = sweep_circle_circle(
        Vec3::new(5.0, 0.0, 5.0),
        Vec3::new(10.0, 0.0, 0.0),
        2.0,
        Vec3::new(5.0, 0.0, 5.0),
        Vec3::ZERO,
        2.0,
        1.0,
    )
    .expect("overlap");
    assert_eq!(overlap.time, 0.0);
    assert!(overlap.initial_overlap);
    assert_unit_finite(overlap.normal);

    // Already overlapping stationary concentric (zero velocity).
    let still = sweep_circle_circle(
        Vec3::ZERO,
        Vec3::ZERO,
        2.0,
        Vec3::ZERO,
        Vec3::ZERO,
        2.0,
        1.0,
    )
    .expect("still overlap");
    assert_eq!(still.time, 0.0);
    assert!(still.initial_overlap);
    assert_unit_finite(still.normal);

    // Tangent miss.
    assert!(
        sweep_circle_circle(
            Vec3::new(0.0, 0.0, 2.01),
            Vec3::new(20.0, 0.0, 0.0),
            1.0,
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::ZERO,
            1.0,
            1.0,
        )
        .is_none()
    );

    // Receding.
    assert!(
        sweep_circle_circle(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(-10.0, 0.0, 0.0),
            1.0,
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::ZERO,
            1.0,
            1.0,
        )
        .is_none()
    );

    // Parallel equal velocity.
    assert!(
        sweep_circle_circle(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(15.0, 0.0, 7.0),
            1.0,
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::new(15.0, 0.0, 7.0),
            1.0,
            1.0,
        )
        .is_none()
    );

    // NaN guard.
    assert!(
        sweep_circle_circle(
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::X,
            1.0,
            Vec3::ZERO,
            Vec3::ZERO,
            1.0,
            1.0,
        )
        .is_none()
    );
}

#[test]
fn query_first_hit_breaks_ties_deterministically_and_respects_layers_and_masks() {
    let mut index = UnifiedSpatialIndex::new(Vec2::new(-50.0, -50.0), 20, 20, 10.0);
    let base_circle = CollisionShape::Circle {
        radius: 1.0,
        half_height: 2.0,
    };
    // Insert higher ID first to verify tie-break picks lower ID (10 over 20).
    index.insert(SpatialBody {
        id: 20,
        center: Vec3::new(10.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
        shape: base_circle,
        layer: 0,
        category_mask: 0b0100,
        solid: true,
    });
    index.insert(SpatialBody {
        id: 10,
        center: Vec3::new(10.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
        shape: base_circle,
        layer: 0,
        category_mask: 0b0100,
        solid: true,
    });
    // Closer blocker on wrong layer must be ignored.
    index.insert(SpatialBody {
        id: 1,
        center: Vec3::new(4.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
        shape: base_circle,
        layer: 1,
        category_mask: 0b0100,
        solid: true,
    });
    // Closer blocker on right layer but masked out must be ignored.
    index.insert(SpatialBody {
        id: 2,
        center: Vec3::new(5.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
        shape: base_circle,
        layer: 0,
        category_mask: 0b1000,
        solid: true,
    });

    let mover = SpatialBody {
        id: 99,
        center: Vec3::ZERO,
        velocity: Vec3::new(20.0, 0.0, 0.0),
        shape: base_circle,
        layer: 0,
        category_mask: 0b0001,
        solid: true,
    };
    let mut scratch = Vec::new();
    let hit = query_first_hit(&mut index, &mover, 1.0, 0b0100, &mut scratch).expect("hit");
    assert_eq!(hit.target_id, 10);
    assert!((hit.time - 0.4).abs() < 1e-6);

    // Moving mover to layer 1 hits target 1.
    let mut upper = mover;
    upper.layer = 1;
    let upper_hit = query_first_hit(&mut index, &upper, 1.0, 0b0100, &mut scratch).expect("upper");
    assert_eq!(upper_hit.target_id, 1);

    // Vertically separated mover passes cleanly overhead without hitting.
    let mut flyer = mover;
    flyer.center.y = 10.0;
    assert!(query_first_hit(&mut index, &flyer, 1.0, 0b0100, &mut scratch).is_none());

    // Descending mover lands cleanly on top of target 10 with upward normal.
    let mut lander = mover;
    lander.center = Vec3::new(10.0, 6.0, 0.0);
    lander.velocity = Vec3::new(0.0, -4.0, 0.0);
    let land_hit = query_first_hit(&mut index, &lander, 1.0, 0b0100, &mut scratch).expect("land");
    assert_eq!(land_hit.target_id, 10);
    assert!((land_hit.time - 0.5).abs() < 1e-5);
    assert_unit_finite(land_hit.normal);
    assert!(land_hit.normal.y > 0.99);
}

#[test]
fn crossing_capsules_detect_interior_overlap() {
    let a = SpatialBody {
        id: 1,
        center: Vec3::ZERO,
        velocity: Vec3::ZERO,
        shape: CollisionShape::Capsule {
            p0: Vec3::new(-10.0, 0.0, 0.0),
            p1: Vec3::new(10.0, 0.0, 0.0),
            radius: 1.0,
        },
        layer: 0,
        category_mask: 1,
        solid: true,
    };
    let b = SpatialBody {
        id: 2,
        center: Vec3::ZERO,
        velocity: Vec3::ZERO,
        shape: CollisionShape::Capsule {
            p0: Vec3::new(0.0, 0.0, -10.0),
            p1: Vec3::new(0.0, 0.0, 10.0),
            radius: 1.0,
        },
        layer: 0,
        category_mask: 1,
        solid: true,
    };
    let mut index = UnifiedSpatialIndex::new(Vec2::new(-20.0, -20.0), 8, 8, 10.0);
    index.insert(b);
    let mut scratch = Vec::new();
    let hit = query_first_hit(&mut index, &a, 0.5, 1, &mut scratch).expect("x-crossing");
    assert_eq!(hit.target_id, 2);
    assert_eq!(hit.time, 0.0);
    assert!(hit.initial_overlap);
    assert_unit_finite(hit.normal);
}

#[test]
fn swept_grid_matches_exhaustive_bounds_across_cell_edges() {
    let mut rng = XorShift64(0x3141_5926);
    let bodies = make_mixed_bodies(&mut rng, 320);
    let mut index = UnifiedSpatialIndex::new(Vec2::ZERO, 40, 40, 10.0);
    for body in bodies.iter().rev() {
        index.insert(*body);
    }
    let mut found = Vec::new();
    for _ in 0..128 {
        let min = Vec2::new(rng.next_f32(-60., 440.), rng.next_f32(-60., 440.));
        let max = min + Vec2::splat((rng.next_u32() % 22) as f32);
        let delta = Vec2::new(rng.next_f32(-120., 120.), rng.next_f32(-120., 120.));
        index.query_swept_aabb(min, max, delta, QueryFilter::ALL, &mut found);
        let expected: Vec<_> = bodies
            .iter()
            .filter_map(|body| {
                let (lo, hi) = body.aabb();
                swept_aabb_hits_aabb_xz(min, max, delta, lo.xz(), hi.xz()).then_some(body.id)
            })
            .collect();
        assert_eq!(found, expected);
    }
}
