/*
 * Collision Detection Tests
 *
 * Comprehensive test suite for all collision detection functionality
 */

#[cfg(test)]
mod tests {
    use crate::{
        AABox, CastResult, CollisionMath, LineSegment, Plane, Sphere, Triangle, Vector3, WWMath,
    };
    use ww3d_collision::{AABoxClass, SphereClass, box_triangle};

    #[test]
    fn test_cast_result_default() {
        let result = CastResult::default();
        assert!(!result.start_bad);
        assert_eq!(result.fraction, 1.0);
        assert_eq!(result.normal, Vector3::ZERO);
        assert_eq!(result.surface_type, 0);
        assert!(!result.compute_contact_point);
        assert_eq!(result.contact_point, Vector3::ZERO);
    }

    #[test]
    fn test_aabox_aabox_intersection() {
        let box1 = AABox::new(Vector3::ZERO, Vector3::ONE);
        let box2 = AABox::new(Vector3::new(0.5, 0.5, 0.5), Vector3::ONE);
        let box3 = AABox::new(Vector3::new(3.0, 0.0, 0.0), Vector3::ONE);

        assert!(box1.intersects(&box2));
        assert!(!box1.intersects(&box3));
    }

    #[test]
    fn test_sphere_aabox_intersection() {
        let sphere = SphereClass::new(Vector3::ZERO, 1.5);
        let near = AABoxClass::from_center_extent(Vector3::ZERO, Vector3::ONE);
        let far = AABoxClass::from_center_extent(Vector3::new(3.0, 0.0, 0.0), Vector3::ONE);
        assert!(sphere.intersects_aabox(&near));
        assert!(!sphere.intersects_aabox(&far));
    }

    #[test]
    fn original_sphere_aabox_uses_each_inverted_axis_comparison() {
        let sphere = Sphere::new(Vector3::ZERO, 1.5);
        for (center, expected) in [
            (Vector3::ZERO, false),
            (Vector3::new(3., 0., 0.), false),
            (Vector3::splat(2.5), true),
            (Vector3::splat(3.), true),
        ] {
            let bounds = AABox::new(center, Vector3::ONE);
            assert_eq!(
                CollisionMath::intersection_test_sphere_aabox(&sphere, &bounds),
                expected
            );
        }
    }

    #[test]
    fn test_sphere_sphere_intersection() {
        let sphere1 = Sphere::new(Vector3::ZERO, 1.0);
        let sphere2 = Sphere::new(Vector3::new(1.5, 0.0, 0.0), 1.0);
        let sphere3 = Sphere::new(Vector3::new(3.0, 0.0, 0.0), 1.0);

        assert!(sphere1.intersects(&sphere2));
        assert!(!sphere1.intersects(&sphere3));
    }

    #[test]
    fn test_aabox_triangle_intersection() {
        let box_ref = AABoxClass::from_center_extent(Vector3::ZERO, Vector3::ONE);
        let tri1 = Triangle::new(
            Vector3::new(-0.5, -0.5, -0.5),
            Vector3::new(0.5, -0.5, -0.5),
            Vector3::new(0.0, 0.5, 0.5),
        );
        let tri2 = Triangle::new(
            Vector3::new(2.0, 2.0, 2.0),
            Vector3::new(3.0, 2.0, 2.0),
            Vector3::new(2.5, 3.0, 2.0),
        );

        assert!(box_triangle::intersects_aabox(&box_ref, &tri1.vertices));
        assert!(!box_triangle::intersects_aabox(&box_ref, &tri2.vertices));
    }

    #[test]
    fn test_line_plane_collision() {
        let line = LineSegment::new(Vector3::new(0.0, 0.0, -1.0), Vector3::new(0.0, 0.0, 1.0));
        let plane = Plane::new(Vector3::new(0.0, 0.0, 1.0), 0.0);
        let mut result = CastResult {
            compute_contact_point: true,
            contact_point: Vector3::Y,
            ..Default::default()
        };
        assert!(CollisionMath::collide_line_plane(
            &line,
            &plane,
            &mut result
        ));
        assert_eq!(result.fraction, 0.5);
        assert_eq!(result.contact_point, Vector3::ZERO);
        assert_eq!(result.normal, Vector3::Z);
        assert!(!CollisionMath::collide_line_plane(
            &line,
            &plane,
            &mut result
        ));
        let end_on_plane = LineSegment::new(Vector3::Z, Vector3::ZERO);
        assert_eq!(
            plane.compute_intersection(end_on_plane.start(), end_on_plane.end()),
            (true, 1.)
        );
        assert!(!CollisionMath::collide_line_plane(
            &end_on_plane,
            &plane,
            &mut CastResult::default()
        ));
    }

    #[test]
    fn test_line_sphere_collision() {
        let line = LineSegment::new(Vector3::new(-2.0, 0.0, 0.0), Vector3::new(2.0, 0.0, 0.0));
        let sphere = Sphere::new(Vector3::ZERO, 1.0);
        let mut result = CastResult::default();
        assert!(CollisionMath::collide_line_sphere(
            &line,
            &sphere,
            &mut result
        ));
        assert_eq!(result.fraction, 0.25);
        assert_eq!(result.normal, Vector3::NEG_X);
        let inside = LineSegment::new(Vector3::ZERO, Vector3::X * 2.);
        assert!(!CollisionMath::collide_line_sphere(
            &inside,
            &sphere,
            &mut result
        ));
        result.reset();
        result.compute_contact_point = true;
        assert!(CollisionMath::collide_line_sphere(
            &inside,
            &sphere,
            &mut result
        ));
        assert_eq!(result.fraction, 0.5);
        assert_eq!(result.contact_point, Vector3::X);
        assert_eq!(result.normal, Vector3::NEG_X);
        assert!(!result.start_bad);
    }

    #[test]
    fn test_aabox_plane_collision() {
        let box_ref = AABox::new(Vector3::new(0.0, 0.0, 2.0), Vector3::ONE);
        let movement = Vector3::new(0.0, 0.0, -3.0);
        let plane = Plane::new(Vector3::new(0.0, 0.0, 1.0), 0.0);
        let mut result = CastResult::new();

        assert!(CollisionMath::collide_aabox_plane(
            &box_ref,
            &movement,
            &plane,
            &mut result
        ));
        assert_eq!(result.fraction, 1. / 3.);
        assert_eq!(result.normal, Vector3::Z);
        assert!(!result.start_bad);

        // colmathaabox.cpp adds D. Starting on the plane does not replace the
        // running fraction, even when the box is moving away.
        let offset_plane = Plane::new(Vector3::Z, -2.);
        assert!(CollisionMath::collide_aabox_plane(
            &box_ref,
            &movement,
            &offset_plane,
            &mut result,
        ));
        assert!(result.start_bad);
        assert_eq!(result.fraction, 1. / 3.);
    }

    #[test]
    fn test_aabox_aabox_collision() {
        let box1 = AABox::new(Vector3::new(-2.0, 0.0, 0.0), Vector3::ONE);
        let move1 = Vector3::new(3.0, 0.0, 0.0);
        let box2 = AABox::new(Vector3::ZERO, Vector3::ONE);
        let move2 = Vector3::ZERO;
        let mut result = CastResult::new();

        assert!(CollisionMath::collide_aabox_aabox(
            &box1,
            &move1,
            &box2,
            &move2,
            &mut result
        ));
        assert!(!result.start_bad);
        assert_eq!(result.fraction, 0.);
        assert_eq!(result.normal, Vector3::NEG_X);
    }

    #[test]
    fn moving_boxes_keep_the_earliest_hit_and_report_initial_overlap_separately() {
        let a = AABox::new(Vector3::ZERO, Vector3::ONE);
        let b = AABox::new(Vector3::Y * 4., Vector3::ONE);
        let movement = Vector3::Y * 2.;
        let mut result = CastResult {
            compute_contact_point: true,
            contact_point: Vector3::X,
            ..Default::default()
        };
        assert!(!CollisionMath::collide_aabox_aabox(
            &a,
            &movement,
            &b,
            &movement,
            &mut result
        ));
        assert!(CollisionMath::collide_aabox_aabox(
            &a,
            &movement,
            &b,
            &-movement,
            &mut result
        ));
        assert_eq!(result.fraction, 0.5);
        assert_eq!(result.normal, Vector3::NEG_Y);
        assert_eq!(result.contact_point, Vector3::X);
        assert!(!CollisionMath::collide_aabox_aabox(
            &a,
            &movement,
            &b,
            &-movement,
            &mut result
        ));
        assert!(CollisionMath::collide_aabox_aabox(
            &a,
            &movement,
            &a,
            &movement,
            &mut result
        ));
        assert!(result.start_bad);
        assert_eq!(result.fraction, 0.);
        assert_eq!(result.normal, Vector3::NEG_Y);
    }

    #[test]
    fn test_collision_performance() {
        use std::time::Instant;

        let box1 = AABox::new(Vector3::ZERO, Vector3::ONE);
        let box2 = AABox::new(Vector3::new(0.5, 0.0, 0.0), Vector3::ONE);

        let start = Instant::now();
        for _ in 0..10000 {
            assert!(std::hint::black_box(&box1).intersects(std::hint::black_box(&box2)));
        }
        let duration = start.elapsed();

        println!("10000 AABox intersection tests took: {:?}", duration);
        assert!(duration.as_millis() < 100); // Should be very fast
    }

    #[test]
    fn test_zero_sized_objects() {
        let zero_box = AABox::new(Vector3::ZERO, Vector3::ZERO);
        let zero_sphere = Sphere::new(Vector3::ZERO, 0.0);
        let normal_box = AABox::new(Vector3::ZERO, Vector3::ONE);

        // The WW3D volume helper accepts the central point. The original
        // colmathsphere.cpp test has different early exits (see above).
        assert!(
            SphereClass::new(Vector3::ZERO, 0.)
                .intersects_aabox(&AABoxClass::from_center_extent(Vector3::ZERO, Vector3::ONE))
        );
        assert!(zero_box.intersects(&normal_box));
        assert!(!CollisionMath::intersection_test_sphere_aabox(
            &zero_sphere,
            &normal_box
        ));
    }

    #[test]
    fn test_degenerate_triangles() {
        // Degenerate triangle (all points collinear)
        let tri = Triangle::new(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(2.0, 0.0, 0.0),
        );
        let box_ref = AABoxClass::from_center_extent(Vector3::ZERO, Vector3::ONE);

        assert!(!box_triangle::intersects_aabox(&box_ref, &tri.vertices));
    }

    #[test]
    fn test_very_small_epsilon_values() {
        let box1 = AABox::new(Vector3::ZERO, Vector3::ONE);
        let box2 = AABox::new(
            Vector3::new(2.0 + WWMath::EPSILON * 0.1, 0.0, 0.0),
            Vector3::ONE,
        );

        // Should handle near-epsilon separations correctly
        assert!(!box1.intersects(&box2));
    }

    #[test]
    fn test_example_usage() {
        // Create two boxes
        let player_box = AABox::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(0.5, 1.0, 0.5));
        let wall_box = AABox::new(Vector3::new(2.0, 0.0, 0.0), Vector3::new(0.1, 2.0, 5.0));

        // Test if player is moving towards wall
        let movement = Vector3::new(3.0, 0.0, 0.0);
        let mut collision_result = CastResult::new();
        collision_result.compute_contact_point = true;

        assert!(CollisionMath::collide_aabox_aabox(
            &player_box,
            &movement,
            &wall_box,
            &Vector3::ZERO,
            &mut collision_result,
        ));
        assert_eq!(collision_result.normal, Vector3::NEG_X);
        let stop = player_box.center + movement * collision_result.fraction;
        assert!((stop.x - 1.4).abs() < WWMath::EPSILON);
    }
}
