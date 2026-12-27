//! Oriented Bounding Box (OBBox) implementation.
//!
//! This module provides oriented bounding box functionality,
//! converted from the original C++ OBBoxClass.
//!
//! An oriented bounding box represents a collision box in world space with:
//! - Center: position of the center of the box
//! - Extent: size of the box (half-widths along each axis)
//! - Basis: rotation matrix defining the orientation of the box
//!
//! To find the world space coordinates of the "+x,+y,+z" corner of
//! the bounding box you could use this equation:
//! Vector3 corner = center + basis * extent;

use crate::{EPSILON, Matrix3, Matrix3D, Vector3, WWMath};
// Note: operator traits may be used in the future for OBBox operations

/// Oriented Bounding Box
#[derive(Debug, Copy, Clone)]
pub struct OBBox {
    /// Rotation matrix defining the orientation of the box
    pub basis: Matrix3,
    /// Position of the center of the box
    pub center: Vector3,
    /// Size of the box (half-widths along each axis)
    pub extent: Vector3,
}

impl OBBox {
    /// Create a new OBBox with default values
    pub fn new() -> Self {
        Self {
            basis: Matrix3::IDENTITY,
            center: Vector3::ZERO,
            extent: Vector3::ZERO,
        }
    }

    /// Create an OBBox from center and extent (identity orientation)
    pub fn from_center_extent(center: Vector3, extent: Vector3) -> Self {
        Self {
            basis: Matrix3::IDENTITY,
            center,
            extent,
        }
    }

    /// Fit the eight corners of a rectangular solid as in OBBoxClass::Init_From_Box_Points.
    /// Other point sets and degenerate edges use axis-aligned bounds.
    pub fn from_points(points: &[Vector3]) -> Self {
        let Some(&origin) = points.first() else {
            return Self::new();
        };
        if let Ok(corners) = <&[Vector3; 8]>::try_from(points) {
            let mut edges = corners.map(|point| point - origin);
            // Preserve C++ tie order when more than one edge is shortest.
            for i in 1..3 {
                for j in i + 1..8 {
                    if edges[j].length_squared() < edges[i].length_squared() {
                        edges.swap(i, j);
                    }
                }
            }
            let x = edges[1].normalize_or_zero();
            let y = edges[2].normalize_or_zero();
            let z = x.cross(y);
            if z.is_normalized() {
                let center = points.iter().copied().sum::<Vector3>() / 8.0;
                let to_local = Matrix3::from_rows(x, y, z);
                let extent = points.iter().fold(Vector3::ZERO, |extent, &point| {
                    extent.max((to_local * (point - center)).abs())
                });
                return Self { basis: to_local.transpose(), center, extent };
            }
        }
        let bounds = crate::AABox::from_points(points);
        Self::from_center_extent(bounds.center, bounds.extent)
    }

    /// Initialize a random oriented box
    pub fn init_random(&mut self, min_extent: f32, max_extent: f32) {
        let mut rng = crate::WwMathRng::default();

        self.center = Vector3::ZERO;

        self.extent.x = min_extent + WWMath::random_float(&mut rng) * (max_extent - min_extent);
        self.extent.y = min_extent + WWMath::random_float(&mut rng) * (max_extent - min_extent);
        self.extent.z = min_extent + WWMath::random_float(&mut rng) * (max_extent - min_extent);

        // Create random orientation using quaternion
        let mut orient = crate::wwmath::Quaternion::from_components(
            WWMath::random_float(&mut rng),
            WWMath::random_float(&mut rng),
            WWMath::random_float(&mut rng),
            WWMath::random_float(&mut rng),
        );
        orient.normalize();

        self.basis = Matrix3::from_quaternion(&orient);
    }

    /// Project the box onto the given axis
    pub fn project_to_axis(&self, axis: Vector3) -> f32 {
        let x = self.extent.x * axis.dot(self.basis.get_x_vector());
        let y = self.extent.y * axis.dot(self.basis.get_y_vector());
        let z = self.extent.z * axis.dot(self.basis.get_z_vector());

        // Projection is the sum of the absolute values of the projections of the three extents
        WWMath::fabs(x) + WWMath::fabs(y) + WWMath::fabs(z)
    }

    /// Calculate the volume of the box
    pub fn volume(&self) -> f32 {
        8.0 * self.extent.x * self.extent.y * self.extent.z
    }

    /// Compute position of a parametrically defined point
    /// point = center + params[0]*axis0*extent.x + params[1]*axis1*extent.y + params[2]*axis2*extent.z
    /// where -1 <= params[i] <= 1
    pub fn compute_point(&self, params: [f32; 3]) -> Vector3 {
        let mut point = Vector3::new(
            self.extent.x * params[0],
            self.extent.y * params[1],
            self.extent.z * params[2],
        );

        point = self.basis * point;
        point + self.center
    }

    /// Compute extent of an axis-aligned box that encloses this oriented box
    pub fn compute_axis_aligned_extent(&self) -> Vector3 {
        Vector3::new(
            // X extent is the box projected onto the X axis
            WWMath::fabs(self.extent.x * self.basis[0].x)
                + WWMath::fabs(self.extent.y * self.basis[0].y)
                + WWMath::fabs(self.extent.z * self.basis[0].z),
            // Y extent
            WWMath::fabs(self.extent.x * self.basis[1].x)
                + WWMath::fabs(self.extent.y * self.basis[1].y)
                + WWMath::fabs(self.extent.z * self.basis[1].z),
            // Z extent
            WWMath::fabs(self.extent.x * self.basis[2].x)
                + WWMath::fabs(self.extent.y * self.basis[2].y)
                + WWMath::fabs(self.extent.z * self.basis[2].z),
        )
    }

    /// Transform this OBBox by a transformation matrix
    pub fn transform(&self, transform: &Matrix3D) -> Self {
        let mut result_basis = Matrix3::IDENTITY;
        Matrix3::multiply_matrix3d_matrix3(transform, &self.basis, &mut result_basis);

        Self {
            extent: self.extent, // Extents don't change
            center: transform.transform_vector(self.center),
            basis: result_basis,
        }
    }

    /// Get the 8 corner points of the box
    pub fn get_corners(&self) -> [Vector3; 8] {
        let params = [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [-1.0, 1.0, 1.0],
            [1.0, 1.0, 1.0],
        ];

        let mut corners = [Vector3::ZERO; 8];
        for (i, param_set) in params.iter().enumerate() {
            corners[i] = self.compute_point(*param_set);
        }
        corners
    }

    /// Check if this OBBox contains a point
    pub fn contains_point(&self, point: Vector3) -> bool {
        let local_point = self.world_to_local(point);
        local_point.x.abs() <= self.extent.x
            && local_point.y.abs() <= self.extent.y
            && local_point.z.abs() <= self.extent.z
    }

    /// Transform a point from world space to local box space
    pub fn world_to_local(&self, world_point: Vector3) -> Vector3 {
        let delta = world_point - self.center;
        self.basis.transpose() * delta
    }

    /// Get the distance from this OBBox to a point (0 if point is inside)
    pub fn distance_to_point(&self, point: Vector3) -> f32 {
        let local_point = self.world_to_local(point);
        let dx = WWMath::max(0.0, local_point.x.abs() - self.extent.x);
        let dy = WWMath::max(0.0, local_point.y.abs() - self.extent.y);
        let dz = WWMath::max(0.0, local_point.z.abs() - self.extent.z);
        (dx * dx + dy * dy + dz * dz).sqrt()
    }

    /// Expand the box by a margin in all directions
    pub fn expand(&mut self, margin: f32) {
        self.extent.x += margin;
        self.extent.y += margin;
        self.extent.z += margin;
    }

    /// Create an expanded version of this box
    pub fn expanded(&self, margin: f32) -> Self {
        Self {
            basis: self.basis,
            center: self.center,
            extent: Vector3::new(
                self.extent.x + margin,
                self.extent.y + margin,
                self.extent.z + margin,
            ),
        }
    }

}

impl Default for OBBox {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for OBBox {
    fn eq(&self, other: &Self) -> bool {
        self.center == other.center && self.extent == other.extent && self.basis == other.basis
    }
}

// Intersection and collision detection functions

/// Triangle struct for intersection testing (simplified version)
#[derive(Debug, Copy, Clone)]
pub struct Triangle {
    pub vertices: [Vector3; 3],
    pub normal: Vector3,
}

impl Triangle {
    pub fn new(v0: Vector3, v1: Vector3, v2: Vector3) -> Self {
        let edge1 = v1 - v0;
        let edge2 = v2 - v0;
        let normal = edge1.cross(edge2).normalize();

        Self {
            vertices: [v0, v1, v2],
            normal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_obbox_creation() {
        let center = Vector3::new(1.0, 2.0, 3.0);
        let extent = Vector3::new(0.5, 1.0, 1.5);
        let obbox = OBBox::from_center_extent(center, extent);

        assert_eq!(obbox.center, center);
        assert_eq!(obbox.extent, extent);
        assert_eq!(obbox.basis, Matrix3::IDENTITY);
    }

    #[test]
    fn test_volume() {
        let obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 2.0, 3.0));
        assert_eq!(obbox.volume(), 48.0); // 8 * 1 * 2 * 3
    }

    #[test]
    fn test_compute_point() {
        let obbox =
            OBBox::from_center_extent(Vector3::new(5.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 1.0));

        // Test corner points
        let corner = obbox.compute_point([1.0, 1.0, 1.0]);
        assert_eq!(corner, Vector3::new(6.0, 1.0, 1.0));

        let opposite_corner = obbox.compute_point([-1.0, -1.0, -1.0]);
        assert_eq!(opposite_corner, Vector3::new(4.0, -1.0, -1.0));
    }

    #[test]
    fn test_axis_aligned_extent() {
        let obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 2.0, 3.0));

        let aa_extent = obbox.compute_axis_aligned_extent();
        assert_eq!(aa_extent, Vector3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn test_contains_point() {
        let obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0));

        assert!(obbox.contains_point(Vector3::new(0.5, 0.5, 0.5)));
        assert!(obbox.contains_point(Vector3::new(1.0, 1.0, 1.0)));
        assert!(!obbox.contains_point(Vector3::new(1.5, 0.0, 0.0)));
    }

    #[test]
    fn test_world_local_transform() {
        let obbox =
            OBBox::from_center_extent(Vector3::new(5.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 1.0));

        let world_point = Vector3::new(6.0, 0.0, 0.0);
        let local_point = obbox.world_to_local(world_point);
        assert!((local_point - Vector3::new(1.0, 0.0, 0.0)).length() < 1e-6);

        let back_to_world = obbox.compute_point(local_point.to_array());
        assert!((back_to_world - world_point).length() < 1e-6);
    }

    #[test]
    fn test_distance_to_point() {
        let obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0));

        // Point inside
        assert_eq!(obbox.distance_to_point(Vector3::new(0.5, 0.5, 0.5)), 0.0);

        // Point outside
        let distance = obbox.distance_to_point(Vector3::new(3.0, 0.0, 0.0));
        assert!((distance - 2.0).abs() < 1e-6);
    }

    #[test]
    fn rotated_box_corners_fit_after_shuffling() {
        let mut original = OBBox::from_center_extent(
            Vector3::new(4.0, -2.0, 1.0),
            Vector3::new(2.0, 1.0, 3.0),
        );
        original.basis.rotate_z(0.7);
        let mut points = original.get_corners();
        points.rotate_left(3);
        let fitted = OBBox::from_points(&points);
        assert!((fitted.center - original.center).length() < 1e-5);
        assert!((fitted.extent - Vector3::new(1.0, 2.0, 3.0)).length() < 1e-5);
        for point in points {
            assert!(fitted.distance_to_point(point) < 1e-5);
        }
        assert!((fitted.distance_to_point(original.center + Vector3::Z * 5.0) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn degenerate_point_sets_have_finite_bounds() {
        let point = Vector3::new(1.0, 2.0, 3.0);
        let fitted = OBBox::from_points(&[point; 8]);
        assert_eq!(fitted.center, point);
        assert_eq!(fitted.extent, Vector3::ZERO);
        assert_eq!(OBBox::from_points(&[]).extent, Vector3::ZERO);
    }

    #[test]
    fn test_expand() {
        let mut obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0));

        obbox.expand(0.5);
        assert_eq!(obbox.extent, Vector3::new(1.5, 1.5, 1.5));

        let expanded =
            OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0)).expanded(0.5);
        assert_eq!(expanded.extent, Vector3::new(1.5, 1.5, 1.5));
    }

    #[test]
    fn test_project_to_axis() {
        let obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 2.0, 3.0));

        let projection = obbox.project_to_axis(Vector3::new(1.0, 0.0, 0.0));
        assert_eq!(projection, 1.0);

        let projection_y = obbox.project_to_axis(Vector3::new(0.0, 1.0, 0.0));
        assert_eq!(projection_y, 2.0);
    }

    #[test]
    fn test_transform() {
        let obbox =
            OBBox::from_center_extent(Vector3::new(1.0, 0.0, 0.0), Vector3::new(0.5, 0.5, 0.5));

        let mut transform = Matrix3D::IDENTITY;
        transform.translate(2.0, 0.0, 0.0);

        let transformed = obbox.transform(&transform);
        assert!((transformed.center - Vector3::new(3.0, 0.0, 0.0)).length() < 1e-6);
        assert_eq!(transformed.extent, obbox.extent);
    }

    #[test]
    fn test_get_corners() {
        let obbox = OBBox::from_center_extent(Vector3::ZERO, Vector3::new(1.0, 1.0, 1.0));

        let corners = obbox.get_corners();

        // Check that we have 8 corners
        assert_eq!(corners.len(), 8);

        // Check a few specific corners
        assert!(corners.contains(&Vector3::new(-1.0, -1.0, -1.0)));
        assert!(corners.contains(&Vector3::new(1.0, 1.0, 1.0)));
    }

    #[test]
    fn test_equality() {
        let box1 =
            OBBox::from_center_extent(Vector3::new(1.0, 2.0, 3.0), Vector3::new(0.5, 1.0, 1.5));

        let box2 =
            OBBox::from_center_extent(Vector3::new(1.0, 2.0, 3.0), Vector3::new(0.5, 1.0, 1.5));

        let box3 =
            OBBox::from_center_extent(Vector3::new(2.0, 2.0, 3.0), Vector3::new(0.5, 1.0, 1.5));

        assert_eq!(box1, box2);
        assert_ne!(box1, box3);
    }

    #[test]
    fn test_init_from_box_points() {
        // Create 8 points forming a box
        let points = [
            Vector3::new(0.0, 0.0, 0.0), // origin
            Vector3::new(2.0, 0.0, 0.0), // +x
            Vector3::new(0.0, 4.0, 0.0), // +y
            Vector3::new(2.0, 4.0, 0.0), // +x+y
            Vector3::new(0.0, 0.0, 6.0), // +z
            Vector3::new(2.0, 0.0, 6.0), // +x+z
            Vector3::new(0.0, 4.0, 6.0), // +y+z
            Vector3::new(2.0, 4.0, 6.0), // +x+y+z
        ];

        let obbox = OBBox::from_points(&points);

        // Check that center is correct
        let expected_center = Vector3::new(1.0, 2.0, 3.0);
        assert!((obbox.center - expected_center).length() < 1e-6);

        // Check that extents are reasonable (should be half of dimensions)
        assert!(obbox.extent.x > 0.9 && obbox.extent.x < 1.1);
        assert!(obbox.extent.y > 1.9 && obbox.extent.y < 2.1);
        assert!(obbox.extent.z > 2.9 && obbox.extent.z < 3.1);
    }
}
