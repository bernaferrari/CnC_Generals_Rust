//! Frustum culling implementation

use glam::{Mat4, Vec3};
use ww3d_collision::{AABox, Plane};

/// Frustum class for culling operations
#[derive(Debug, Clone)]
pub struct FrustumClass {
    pub planes: [Plane; 6],
    pub corners: [Vec3; 8],
    pub valid: bool,
}

impl FrustumClass {
    /// Create a new frustum
    pub fn new() -> Self {
        Self {
            planes: [
                Plane::new(Vec3::ZERO, 0.0),
                Plane::new(Vec3::ZERO, 0.0),
                Plane::new(Vec3::ZERO, 0.0),
                Plane::new(Vec3::ZERO, 0.0),
                Plane::new(Vec3::ZERO, 0.0),
                Plane::new(Vec3::ZERO, 0.0),
            ],
            corners: [
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::ZERO,
            ],
            valid: false,
        }
    }

    /// Update frustum from view-projection matrix
    pub fn update_from_matrix(&mut self, view_proj_matrix: &Mat4) {
        // Collision planes use n·p - D and a different public order.
        let [left, right, bottom, top, near, far] =
            ww3d_core::scene::extract_frustum_planes(view_proj_matrix);
        self.planes = [right, left, bottom, top, far, near]
            .map(|plane| Plane::new(plane.normal, -plane.distance));
        self.valid = true;
    }

    /// Check if frustum intersects with AABox
    /// CRITICAL: Uses optimized p-vertex algorithm instead of testing all 8 corners (C++ parity)
    pub fn intersects_aabox(&self, aabox: &AABox) -> bool {
        if !self.valid {
            return true; // If frustum is invalid, assume intersection
        }

        // Convert center-extent representation to min-max for p-vertex algorithm
        let box_min = aabox.center - aabox.extent;
        let box_max = aabox.center + aabox.extent;

        // Test AABox against all frustum planes using optimized p-vertex test
        for plane in &self.planes {
            // Get the positive vertex (furthest along plane normal) - p-vertex optimization
            // This replaces the inefficient 8-corner loop with a single vertex test
            let positive_vertex = Vec3::new(
                if plane.normal.x >= 0.0 {
                    box_max.x
                } else {
                    box_min.x
                },
                if plane.normal.y >= 0.0 {
                    box_max.y
                } else {
                    box_min.y
                },
                if plane.normal.z >= 0.0 {
                    box_max.z
                } else {
                    box_min.z
                },
            );

            // If the positive vertex is behind the plane, the entire box is outside
            let distance = plane.distance_to_point(positive_vertex);
            if distance < 0.0 {
                return false;
            }
        }

        true
    }

    /// Check if frustum intersects with a sphere
    pub fn intersects_sphere(&self, center: Vec3, radius: f32) -> bool {
        if !self.valid {
            return true; // If frustum is invalid, assume intersection
        }

        // Test sphere against all frustum planes
        for plane in &self.planes {
            let distance = plane.distance_to_point(center);
            if distance < -radius {
                return false; // Sphere is completely outside this plane
            }
        }

        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_plane_sign_cutover_preserves_translated_frustum_culling() {
        let mut frustum = FrustumClass::new();
        let view = Mat4::from_translation(Vec3::new(-5.0, 0.0, 0.0));
        frustum.update_from_matrix(&view);
        assert_eq!(frustum.planes[0], Plane::new(-Vec3::X, -6.0));
        assert_eq!(frustum.planes[1], Plane::new(Vec3::X, 4.0));
        assert!(frustum.intersects_sphere(Vec3::X * 5.0, 0.25));
        assert!(!frustum.intersects_sphere(Vec3::ZERO, 0.25));
        assert!(frustum.intersects_sphere(Vec3::X * 6.25, 0.25));
        assert!(!frustum.intersects_sphere(Vec3::X * 6.5, 0.25));
        let inside = AABox::from_center_and_extent(Vec3::X * 5.0, Vec3::splat(0.25));
        let outside = AABox::from_center_and_extent(Vec3::ZERO, Vec3::splat(0.25));
        assert!(frustum.intersects_aabox(&inside));
        assert!(!frustum.intersects_aabox(&outside));
    }

    #[test]
    fn coefficient_scaling_is_normalized_once_for_sphere_culling() {
        let mut frustum = FrustumClass::new();
        let view = Mat4::from_scale(Vec3::new(2.0, 4.0, 8.0));
        frustum.update_from_matrix(&view);
        assert_eq!(frustum.planes[0], Plane::new(-Vec3::X, -0.5));
        assert!(frustum.intersects_sphere(Vec3::new(0.75, 0.0, 0.0), 0.25));
        assert!(!frustum.intersects_sphere(Vec3::new(0.76, 0.0, 0.0), 0.25));
    }
}
