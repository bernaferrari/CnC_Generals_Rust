/*
 * Intersection Tests
 *
 * Simple boolean intersection tests between geometric primitives.
 * These functions return true if the objects intersect, false otherwise.
 */

use super::*;

impl CollisionMath {
    /// Test intersection between two axis-aligned bounding boxes
    pub fn intersection_test_aabox_aabox(box1: &AABox, box2: &AABox) -> bool {
        let dc = box2.center - box1.center;

        if box1.extent.x + box2.extent.x < dc.x.abs() {
            return false;
        }
        if box1.extent.y + box2.extent.y < dc.y.abs() {
            return false;
        }
        if box1.extent.z + box2.extent.z < dc.z.abs() {
            return false;
        }

        true
    }

    /// Test intersection between AABox and triangle
    pub fn intersection_test_aabox_triangle(box_ref: &AABox, tri: &Triangle) -> bool {
        ww3d_collision::box_triangle::intersects_aabox(
            &ww3d_collision::AABoxClass::from_center_extent(box_ref.center, box_ref.extent),
            &tri.vertices,
        )
    }

    /// Test intersection between sphere and AABox
    pub fn intersection_test_sphere_aabox(sphere: &Sphere, box_ref: &AABox) -> bool {
        // Find closest point on box to sphere center
        let closest_point = Vector3::new(
            sphere.center.x.clamp(
                box_ref.center.x - box_ref.extent.x,
                box_ref.center.x + box_ref.extent.x,
            ),
            sphere.center.y.clamp(
                box_ref.center.y - box_ref.extent.y,
                box_ref.center.y + box_ref.extent.y,
            ),
            sphere.center.z.clamp(
                box_ref.center.z - box_ref.extent.z,
                box_ref.center.z + box_ref.extent.z,
            ),
        );

        let distance_sq = (sphere.center - closest_point).length_squared();
        distance_sq <= sphere.radius * sphere.radius
    }

    /// Test intersection between two spheres
    pub fn intersection_test_sphere_sphere(sphere1: &Sphere, sphere2: &Sphere) -> bool {
        let radius_sum = sphere1.radius + sphere2.radius;
        let distance_sq = (sphere1.center - sphere2.center).length_squared();
        distance_sq <= radius_sum * radius_sum
    }

}
