/*
 * Overlap Tests
 *
 * Categorized spatial relationship tests between geometric primitives.
 * These functions classify the second operand with respect to the first.
 */

use super::*;
use crate::EPSILON;

impl CollisionMath {
    // ========================================================================================
    // AAPlane Overlap Tests
    // ========================================================================================

    /// Test overlap between AAPlane and point
    pub fn overlap_test_aaplane_point(plane: &AAPlane, point: &Vector3) -> OverlapType {
        let delta = match plane.normal {
            AxisEnum::XNormal => point.x,
            AxisEnum::YNormal => point.y,
            AxisEnum::ZNormal => point.z,
        } - plane.dist;
        if delta > COINCIDENCE_EPSILON {
            OverlapType::Positive
        } else if delta < -COINCIDENCE_EPSILON {
            OverlapType::Negative
        } else {
            OverlapType::On
        }
    }

    // ========================================================================================
    // Plane Overlap Tests
    // ========================================================================================

    /// Test overlap between plane and point
    pub fn overlap_test_plane_point(plane: &Plane, point: &Vector3) -> OverlapType {
        let delta = point.dot(plane.normal) - plane.distance;
        if delta > COINCIDENCE_EPSILON {
            OverlapType::Positive
        } else if delta < -COINCIDENCE_EPSILON {
            OverlapType::Negative
        } else {
            OverlapType::On
        }
    }

    // ========================================================================================
    // Sphere Overlap Tests
    // ========================================================================================

    /// Test overlap between sphere and point
    pub fn overlap_test_sphere_point(sphere: &Sphere, point: &Vector3) -> OverlapType {
        let r2 = (*point - sphere.center).length_squared();
        let radius_sq = sphere.radius * sphere.radius;
        if r2 < radius_sq - COINCIDENCE_EPSILON {
            OverlapType::Negative
        } else if r2 > radius_sq + COINCIDENCE_EPSILON {
            OverlapType::Positive
        } else {
            OverlapType::On
        }
    }

    /// Test overlap between two spheres
    pub fn overlap_test_sphere_sphere(sphere1: &Sphere, sphere2: &Sphere) -> OverlapType {
        let radius_sum = sphere1.radius + sphere2.radius;
        let dist_sq = (sphere2.center - sphere1.center).length_squared();

        if dist_sq == 0.0 && (sphere1.radius - sphere2.radius).abs() < COINCIDENCE_EPSILON {
            OverlapType::Both
        } else if dist_sq <= radius_sum * radius_sum - COINCIDENCE_EPSILON {
            OverlapType::Negative
        } else {
            OverlapType::Positive
        }
    }

    // ========================================================================================
    // AABox Overlap Tests
    // ========================================================================================

    /// Test overlap between AABox and point
    pub fn overlap_test_aabox_point(box_ref: &AABox, point: &Vector3) -> OverlapType {
        let diff = *point - box_ref.center;
        if diff.x.abs() > box_ref.extent.x {
            return OverlapType::Positive;
        }
        if diff.y.abs() > box_ref.extent.y {
            return OverlapType::Positive;
        }
        if diff.z.abs() > box_ref.extent.z {
            return OverlapType::Positive;
        }
        OverlapType::Negative
    }

    /// Test overlap between two AABoxes
    pub fn overlap_test_aabox_aabox(box1: &AABox, box2: &AABox) -> OverlapType {
        let dc = box2.center - box1.center;

        // Check for separation
        if box1.extent.x + box2.extent.x < dc.x.abs() {
            return OverlapType::Positive;
        }
        if box1.extent.y + box2.extent.y < dc.y.abs() {
            return OverlapType::Positive;
        }
        if box1.extent.z + box2.extent.z < dc.z.abs() {
            return OverlapType::Positive;
        }

        // Check for complete containment of box2 inside box1
        if (dc.x + box2.extent.x <= box1.extent.x)
            && (dc.y + box2.extent.y <= box1.extent.y)
            && (dc.z + box2.extent.z <= box1.extent.z)
            && (dc.x - box2.extent.x >= -box1.extent.x)
            && (dc.y - box2.extent.y >= -box1.extent.y)
            && (dc.z - box2.extent.z >= -box1.extent.z)
        {
            OverlapType::Negative
        } else {
            OverlapType::Both
        }
    }

}
