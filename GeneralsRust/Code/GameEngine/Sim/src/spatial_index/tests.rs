//! Unit and randomized differential tests for `spatial_index`.

use glam::{Vec2, Vec3, Vec3Swizzles};

use super::shapes::{body_intersects_sphere, swept_aabb_hits_aabb_xz};
use super::sweeps::body_intersects_ray_xz;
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

fn brute_aabb_xz(bodies: &[SpatialBody], min: Vec2, max: Vec2, filter: QueryFilter) -> Vec<u32> {
    let mut ids: Vec<u32> = bodies
        .iter()
        .filter(|b| {
            if !filter.matches(b) {
                return false;
            }
            let (bmin, bmax) = b.aabb_xz();
            bmax.x >= min.x && bmin.x <= max.x && bmax.y >= min.y && bmin.y <= max.y
        })
        .map(|b| b.id)
        .collect();
    ids.sort_unstable();
    ids
}

fn brute_sphere(
    bodies: &[SpatialBody],
    center: Vec3,
    radius: f32,
    filter: QueryFilter,
) -> Vec<u32> {
    let mut ids: Vec<u32> = bodies
        .iter()
        .filter(|b| filter.matches(b) && body_intersects_sphere(b, center, radius))
        .map(|b| b.id)
        .collect();
    ids.sort_unstable();
    ids
}

fn brute_ray_xz(
    bodies: &[SpatialBody],
    origin: Vec2,
    dir: Vec2,
    max_dist: f32,
    filter: QueryFilter,
) -> Vec<u32> {
    let mut ids: Vec<u32> = bodies
        .iter()
        .filter(|b| {
            filter.matches(b)
                && body_intersects_ray_xz(
                    b,
                    origin.x as f64,
                    origin.y as f64,
                    dir.x as f64,
                    dir.y as f64,
                    max_dist as f64,
                )
        })
        .map(|b| b.id)
        .collect();
    ids.sort_unstable();
    ids
}

fn brute_swept_aabb(
    bodies: &[SpatialBody],
    min: Vec2,
    max: Vec2,
    delta: Vec2,
    filter: QueryFilter,
) -> Vec<u32> {
    let mut ids: Vec<u32> = bodies
        .iter()
        .filter(|b| {
            if !filter.matches(b) {
                return false;
            }
            let (bmin, bmax) = b.aabb_xz();
            swept_aabb_hits_aabb_xz(min, max, delta, bmin, bmax)
        })
        .map(|b| b.id)
        .collect();
    ids.sort_unstable();
    ids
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
fn broadphase_matches_brute_force_over_512_mixed_bodies_and_50_steps() {
    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_BABE);
    let mut bodies = make_mixed_bodies(&mut rng, 512);
    let mut index = UnifiedSpatialIndex::new(Vec2::ZERO, 25, 25, 16.0).with_max_span_cells(36);
    index.rebuild_from_bodies(bodies.iter().copied());
    assert_eq!(index.len(), 512);
    assert!(
        index.oversized_len() > 0,
        "expected giant/oob bodies in oversized bucket"
    );

    let mut scratch = Vec::new();
    for step in 0..50u32 {
        // Deterministic motion updates, including staying within cell & crossing boundaries.
        for b in &mut bodies {
            b.center += b.velocity * 0.2;
            if step % 10 == 5 {
                b.velocity = -b.velocity;
            }
            assert!(index.update_pose(b.id, b.center, b.velocity));
        }

        // Periodic remove + re-insert exercise on a rotating slice.
        if step % 5 == 0 {
            let start = ((step as usize) * 13) % bodies.len();
            for offset in 0..17 {
                let b = bodies[(start + offset) % bodies.len()];
                assert_eq!(index.remove(b.id).map(|r| r.id), Some(b.id));
            }
            assert_eq!(index.len(), 512 - 17);
            for offset in 0..17 {
                let b = bodies[(start + offset) % bodies.len()];
                index.insert(b);
            }
            assert_eq!(index.len(), 512);
        }

        // Force stamp wraparound cleanly mid-run.
        if step == 25 {
            index.query_stamp = u32::MAX - 1;
        }

        let filter = QueryFilter {
            layer: if step % 3 == 0 {
                None
            } else {
                Some((step % 3) as u8)
            },
            category_mask: (rng.next_u32() & 0b1_1111).max(1),
            solid_only: step % 2 == 0,
            exclude_id: Some((step % 512) + 1),
            sorted: true,
        };

        let qmin = Vec2::new(rng.next_f32(-60.0, 320.0), rng.next_f32(-60.0, 320.0));
        let qmax = qmin + Vec2::new(rng.next_f32(10.0, 180.0), rng.next_f32(10.0, 180.0));
        index.query_aabb_xz(qmin, qmax, filter, &mut scratch);
        assert_eq!(
            scratch,
            brute_aabb_xz(&bodies, qmin, qmax, filter),
            "aabb mismatch step {step}"
        );

        let sc = Vec3::new(
            rng.next_f32(-30.0, 430.0),
            rng.next_f32(-5.0, 30.0),
            rng.next_f32(-30.0, 430.0),
        );
        let sr = rng.next_f32(5.0, 90.0);
        index.query_sphere(sc, sr, filter, &mut scratch);
        assert_eq!(
            scratch,
            brute_sphere(&bodies, sc, sr, filter),
            "sphere mismatch step {step}"
        );

        let ro = Vec2::new(rng.next_f32(-60.0, 460.0), rng.next_f32(-60.0, 460.0));
        let angle = rng.next_f32(-core::f32::consts::PI, core::f32::consts::PI);
        let rd = Vec2::new(angle.cos(), angle.sin());
        let rlen = rng.next_f32(20.0, 420.0);
        index.query_ray_xz(ro, rd, rlen, filter, &mut scratch);
        assert_eq!(
            scratch,
            brute_ray_xz(&bodies, ro, rd, rlen, filter),
            "ray mismatch step {step}"
        );

        let smin = Vec2::new(rng.next_f32(-40.0, 360.0), rng.next_f32(-40.0, 360.0));
        let smax = smin + Vec2::new(rng.next_f32(4.0, 40.0), rng.next_f32(4.0, 40.0));
        let sdelta = Vec2::new(rng.next_f32(-140.0, 140.0), rng.next_f32(-140.0, 140.0));
        index.query_swept_aabb(smin, smax, sdelta, filter, &mut scratch);
        assert_eq!(
            scratch,
            brute_swept_aabb(&bodies, smin, smax, sdelta, filter),
            "swept aabb mismatch step {step}"
        );

        // Verify zero duplicates after every query.
        let mut dedup = scratch.clone();
        dedup.dedup();
        assert_eq!(scratch.len(), dedup.len());
    }
}

#[test]
fn incremental_update_keeps_same_cell_span_and_stamp_wrap_resets_cleanly() {
    let mut index = UnifiedSpatialIndex::new(Vec2::ZERO, 16, 16, 16.0);
    let body = SpatialBody {
        id: 42,
        center: Vec3::new(40.0, 0.0, 40.0),
        velocity: Vec3::ZERO,
        shape: CollisionShape::Circle {
            radius: 2.0,
            half_height: 2.0,
        },
        layer: 0,
        category_mask: 1,
        solid: true,
    };
    index.insert(body);
    let span_before = index.cell_span_of(42);
    assert_eq!(
        span_before,
        Some(CellSpan::Grid {
            min_cx: 2,
            min_cz: 2,
            max_cx: 2,
            max_cz: 2,
        })
    );
    index.update_pose(42, Vec3::new(41.0, 0.0, 42.0), Vec3::ZERO);
    assert_eq!(index.cell_span_of(42), span_before);

    // Wrap stamp directly from u32::MAX -> 0 -> 1 and ensure body is still returned.
    index.query_stamp = u32::MAX;
    let mut out = Vec::new();
    index.query_aabb_xz(
        Vec2::new(35.0, 35.0),
        Vec2::new(45.0, 45.0),
        QueryFilter::ALL,
        &mut out,
    );
    assert_eq!(out, vec![42]);
    assert_eq!(index.query_stamp, 1);
    index.query_aabb_xz(
        Vec2::new(35.0, 35.0),
        Vec2::new(45.0, 45.0),
        QueryFilter::ALL,
        &mut out,
    );
    assert_eq!(out, vec![42]);
    assert_eq!(index.query_stamp, 2);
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
fn swept_circle_rotated_obb_corner_has_smooth_radial_normal_and_clean_slide() {
    let yaw = core::f32::consts::FRAC_PI_4;
    let half = Vec3::new(4.0, 3.0, 4.0);
    let r = 2.0_f32;
    // Aim directly along world +X toward the west-pointing rotated corner at (-4*sqrt(2), 0).
    let hit = sweep_circle_obb(
        Vec3::new(-14.0, 1.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        r,
        Vec3::ZERO,
        half,
        yaw,
        1.0,
    )
    .expect("corner hit");
    assert!(!hit.initial_overlap);
    assert_unit_finite(hit.normal);
    let expected_corner_x = -4.0 * 2.0_f32.sqrt();
    let expected_t = (expected_corner_x - r - (-14.0)) / 20.0;
    assert!(
        (hit.time - expected_t).abs() < 1e-4,
        "got {} want {}",
        hit.time,
        expected_t
    );
    assert!((hit.normal.x - (-1.0)).abs() < 1e-4);

    // Off-axis corner graze yields a sloped radial unit normal and slides cleanly.
    let graze = sweep_circle_obb(
        Vec3::new(-14.0, 1.0, 1.2),
        Vec3::new(20.0, 0.0, 0.0),
        r,
        Vec3::ZERO,
        half,
        yaw,
        1.0,
    )
    .expect("graze hit");
    assert_unit_finite(graze.normal);
    assert!(graze.normal.x < 0.0 && graze.normal.z > 0.0);
    let slid = slide_velocity(Vec3::new(20.0, 0.0, 0.0), graze.normal);
    assert!(slid.is_finite());
    assert!(slid.dot(graze.normal).abs() < 1e-4);
    assert!(slid.z > 0.0);

    // Starting inside the expanded AABB corner square (outside the rounded OBB) must NOT falsely report t=0 overlap.
    // For unrotated half=(4,3,4), r=2, point (5.8, 0, 5.8) is inside [-6,6]^2 but distance to (4,4) is sqrt(6.48) > 2.
    let miss = sweep_circle_obb(
        Vec3::new(5.8, 0.0, 5.8),
        Vec3::new(5.0, 0.0, 5.0),
        2.0,
        Vec3::ZERO,
        half,
        0.0,
        1.0,
    );
    assert!(
        miss.is_none(),
        "corner-square escape must not false-hit: {miss:?}"
    );
}

#[test]
fn ray_and_segment_vs_rotated_obb() {
    let yaw = core::f32::consts::FRAC_PI_6;
    let hit = ray_vs_obb(
        Vec3::new(-10.0, 2.0, 0.0),
        Vec3::X,
        25.0,
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(3.0, 4.0, 2.0),
        yaw,
    )
    .expect("ray hit");
    assert!(!hit.initial_overlap);
    assert_unit_finite(hit.normal);
    assert!(hit.normal.x < 0.0);

    let seg = sweep_segment_obb(
        Vec3::new(-10.0, 2.0, 0.0),
        Vec3::new(10.0, 2.0, 0.0),
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(3.0, 4.0, 2.0),
        yaw,
    )
    .expect("segment hit");
    assert!((seg.time * 20.0 - hit.time).abs() < 1e-4);

    // Segment missing above the roof.
    assert!(
        sweep_segment_obb(
            Vec3::new(-10.0, 10.0, 0.0),
            Vec3::new(10.0, 10.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(3.0, 4.0, 2.0),
            yaw,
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
fn thousand_twenty_four_units_step_and_query_without_duplicates() {
    let mut rng = XorShift64(0x1234_5678_9ABC_DEF0);
    let mut bodies = make_mixed_bodies(&mut rng, 1024);
    let mut index = UnifiedSpatialIndex::new(Vec2::ZERO, 32, 32, 16.0);
    index.rebuild_from_bodies(bodies.iter().copied());
    assert_eq!(index.len(), 1024);

    let mut scratch = Vec::new();
    for _ in 0..10 {
        for b in &mut bodies {
            b.center += b.velocity * (1.0 / 30.0);
            index.update_pose(b.id, b.center, b.velocity);
        }
        let mut total_hits = 0usize;
        for b in &bodies {
            index.query_aabb_xz(
                b.center.xz() - Vec2::splat(20.0),
                b.center.xz() + Vec2::splat(20.0),
                QueryFilter::ALL,
                &mut scratch,
            );
            for w in scratch.windows(2) {
                assert!(
                    w[0] < w[1],
                    "unsorted or duplicate IDs: {} >= {}",
                    w[0],
                    w[1]
                );
            }
            total_hits += scratch.len();
        }
        assert!(total_hits >= 1024);
    }
}
