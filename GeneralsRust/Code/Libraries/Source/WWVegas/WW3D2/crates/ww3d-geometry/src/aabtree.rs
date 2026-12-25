//! AABTree (Axis-Aligned Bounding Box Tree) Implementation
//!
//! This module provides spatial partitioning functionality for efficient
//! collision detection and culling, matching the C++ WW3D AABTree system.

use crate::*;
// use crate::mesh_geometry::MeshTriangle;

/// AABTree node structure for spatial partitioning
#[derive(Debug, Clone)]
pub struct AABTreeNode {
    /// Minimum bounds of this node
    pub min: Vec3,
    /// Maximum bounds of this node
    pub max: Vec3,
    /// Front child index or polygon start index (if leaf)
    pub front_or_poly0: u32,
    /// Back child index or polygon count (if leaf)
    pub back_or_poly_count: u32,
}

impl Default for AABTreeNode {
    fn default() -> Self {
        Self {
            min: Vec3::ZERO,
            max: Vec3::ZERO,
            front_or_poly0: 0,
            back_or_poly_count: 0,
        }
    }
}

impl AABTreeNode {
    /// Check if this node is a leaf (contains polygons)
    pub fn is_leaf(&self) -> bool {
        (self.front_or_poly0 & AABTREE_LEAF_FLAG) != 0
    }

    /// Get front child index (for non-leaf nodes)
    pub fn get_front_child(&self) -> u32 {
        self.front_or_poly0 & !AABTREE_LEAF_FLAG
    }

    /// Get back child index (for non-leaf nodes)
    pub fn get_back_child(&self) -> u32 {
        self.back_or_poly_count
    }

    /// Get polygon start index (for leaf nodes)
    pub fn get_poly0(&self) -> u32 {
        self.front_or_poly0 & !AABTREE_LEAF_FLAG
    }

    /// Get polygon count (for leaf nodes)
    pub fn get_poly_count(&self) -> u32 {
        self.back_or_poly_count
    }

}

/// AABTree for spatial partitioning and collision detection
#[derive(Debug, Clone)]
pub struct AABTree {
    /// Array of tree nodes
    pub nodes: Vec<AABTreeNode>,
    /// Array of polygon indices referenced by leaf nodes
    pub poly_indices: Vec<u32>,
    /// Total node count
    pub node_count: usize,
    /// Total polygon count
    pub poly_count: usize,
}

impl Default for AABTree {
    fn default() -> Self {
        Self::new()
    }
}

impl AABTree {
    /// Leaf flag constant
    pub const LEAF_FLAG: u32 = 0x80000000;

    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            poly_indices: Vec::new(),
            node_count: 0,
            poly_count: 0,
        }
    }

    /// Scale the AABTree
    pub fn scale(&mut self, scale: f32) {
        for node in &mut self.nodes {
            node.min *= scale;
            node.max *= scale;
        }
    }

    /// Get polygon count
    pub fn get_poly_count(&self) -> usize {
        self.poly_count
    }

    /// Cast ray against the AABTree
    pub fn cast_ray(&self, ray_test: &mut RayCollisionTest) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.cast_ray_recursive(0, ray_test)
    }

    /// Cast AABox against the AABTree
    pub fn cast_aabox(&self, box_test: &mut AABoxCollisionTest) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.cast_aabox_recursive(0, box_test)
    }

    /// Cast OBBox against the AABTree
    pub fn cast_obbox(&self, box_test: &mut OBBoxCollisionTest) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.cast_obbox_recursive(0, box_test)
    }

    /// Test intersection with OBBox
    pub fn intersect_obbox(&self, box_test: &mut OBBoxIntersectionTest) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        self.intersect_obbox_recursive(0, box_test)
    }

    fn cast_ray_recursive(&self, node_index: usize, ray_test: &mut RayCollisionTest) -> bool {
        if node_index >= self.nodes.len() {
            return false;
        }

        let node = &self.nodes[node_index];

        // Test ray against this node's AABB
        if !self.ray_intersects_aabox(ray_test, node) {
            return false;
        }

        if node.is_leaf() {
            // Test ray against individual polygons in this leaf
            let poly0 = node.get_poly0() as usize;
            let poly_count = node.get_poly_count() as usize;
            let mut hit = false;

            for i in 0..poly_count {
                if poly0 + i >= self.poly_indices.len() {
                    continue;
                }

                let poly_index = self.poly_indices[poly0 + i] as usize;

                if let Some(triangle) = ray_test.mesh.triangles.get(poly_index) {
                    let v0 = ray_test.mesh.vertices[triangle.indices[0] as usize].position;
                    let v1 = ray_test.mesh.vertices[triangle.indices[1] as usize].position;
                    let v2 = ray_test.mesh.vertices[triangle.indices[2] as usize].position;
                    let ray = ray_test.ray;

                    if self.ray_triangle_intersection(&ray, v0, v1, v2, ray_test) {
                        ray_test.hit_polygon_index = Some(poly_index);
                        hit = true;
                    }
                }
            }

            hit
        } else {
            // Test children; process both to ensure closest hit is found
            let front_child = node.get_front_child() as usize;
            let back_child = node.get_back_child() as usize;

            let mut hit = false;
            if front_child < self.nodes.len() {
                hit |= self.cast_ray_recursive(front_child, ray_test);
            }
            if back_child < self.nodes.len() {
                hit |= self.cast_ray_recursive(back_child, ray_test);
            }
            hit
        }
    }

    fn cast_aabox_recursive(&self, node_index: usize, box_test: &mut AABoxCollisionTest) -> bool {
        if node_index >= self.nodes.len() {
            return false;
        }

        let node = &self.nodes[node_index];

        // Test AABox against this node's AABB
        let node_aabox = AABox::new((node.min + node.max) / 2.0, (node.max - node.min) / 2.0);

        if !node_aabox.intersects_aabox(&box_test.aabox) {
            return false;
        }

        if node.is_leaf() {
            // Test AABox against individual polygons in this leaf
            let poly0 = node.get_poly0() as usize;
            let poly_count = node.get_poly_count() as usize;

            for i in 0..poly_count {
                if poly0 + i < self.poly_indices.len() {
                    let poly_index = self.poly_indices[poly0 + i] as usize;
                    // Get triangle vertices from mesh geometry
                    if let Some(triangle) = box_test.mesh.triangles.get(poly_index) {
                        let v0 = box_test.mesh.vertices[triangle.indices[0] as usize].position;
                        let v1 = box_test.mesh.vertices[triangle.indices[1] as usize].position;
                        let v2 = box_test.mesh.vertices[triangle.indices[2] as usize].position;

                        if self.aabox_triangle_intersection(&box_test.aabox, v0, v1, v2) {
                            box_test.hit_polygon_index = Some(poly_index);
                            return true;
                        }
                    }
                }
            }
            false
        } else {
            // Test children
            let front_child = node.get_front_child() as usize;
            let back_child = node.get_back_child() as usize;

            if self.cast_aabox_recursive(front_child, box_test) {
                return true;
            }
            if self.cast_aabox_recursive(back_child, box_test) {
                return true;
            }
            false
        }
    }

    fn cast_obbox_recursive(&self, node_index: usize, box_test: &mut OBBoxCollisionTest) -> bool {
        if node_index >= self.nodes.len() {
            return false;
        }

        let node = &self.nodes[node_index];

        // Test OBBox against this node's AABB
        if !self.node_intersects_obbox(node, &box_test.obbox) {
            return false;
        }

        if node.is_leaf() {
            // Test OBBox against individual polygons in this leaf
            let poly0 = node.get_poly0() as usize;
            let poly_count = node.get_poly_count() as usize;

            for i in 0..poly_count {
                if poly0 + i < self.poly_indices.len() {
                    let poly_index = self.poly_indices[poly0 + i] as usize;
                    // Get triangle vertices from mesh geometry
                    if let Some(triangle) = box_test.mesh.triangles.get(poly_index) {
                        let v0 = box_test.mesh.vertices[triangle.indices[0] as usize].position;
                        let v1 = box_test.mesh.vertices[triangle.indices[1] as usize].position;
                        let v2 = box_test.mesh.vertices[triangle.indices[2] as usize].position;

                        if self.obbox_triangle_intersection(&box_test.obbox, v0, v1, v2) {
                            box_test.hit_polygon_index = Some(poly_index);
                            return true;
                        }
                    }
                }
            }
            false
        } else {
            // Test children
            let front_child = node.get_front_child() as usize;
            let back_child = node.get_back_child() as usize;

            if self.cast_obbox_recursive(front_child, box_test) {
                return true;
            }
            if self.cast_obbox_recursive(back_child, box_test) {
                return true;
            }
            false
        }
    }

    fn intersect_obbox_recursive(
        &self,
        node_index: usize,
        box_test: &mut OBBoxIntersectionTest,
    ) -> bool {
        if node_index >= self.nodes.len() {
            return false;
        }

        let node = &self.nodes[node_index];

        // Test OBBox against this node's AABB
        if !self.node_intersects_obbox(node, &box_test.obbox) {
            return false;
        }

        if node.is_leaf() {
            // Test intersection with individual polygons in this leaf
            let poly0 = node.get_poly0() as usize;
            let poly_count = node.get_poly_count() as usize;

            for i in 0..poly_count {
                if poly0 + i < self.poly_indices.len() {
                    let poly_index = self.poly_indices[poly0 + i] as usize;
                    // Get triangle vertices from mesh geometry
                    if let Some(triangle) = box_test.mesh.triangles.get(poly_index) {
                        let v0 = box_test.mesh.vertices[triangle.indices[0] as usize].position;
                        let v1 = box_test.mesh.vertices[triangle.indices[1] as usize].position;
                        let v2 = box_test.mesh.vertices[triangle.indices[2] as usize].position;

                        if self.obbox_triangle_intersection(&box_test.obbox, v0, v1, v2) {
                            box_test.hit_polygon_index = Some(poly_index);
                            return true;
                        }
                    }
                }
            }
            false
        } else {
            // Test children
            let front_child = node.get_front_child() as usize;
            let back_child = node.get_back_child() as usize;

            if self.intersect_obbox_recursive(front_child, box_test) {
                return true;
            }
            if self.intersect_obbox_recursive(back_child, box_test) {
                return true;
            }
            false
        }
    }

    // Helper methods for intersection tests
    fn node_intersects_obbox(&self, node: &AABTreeNode, obbox: &OBBox) -> bool {
        // Convert node AABB to AABox for intersection test
        let node_aabox = AABox::new((node.min + node.max) / 2.0, (node.max - node.min) / 2.0);

        // Implement proper OBBox-AABox intersection using separating axis theorem
        self.obbox_aabox_intersection(obbox, &node_aabox)
    }

    fn ray_intersects_aabox(&self, ray_test: &RayCollisionTest, node: &AABTreeNode) -> bool {
        let node_aabox = AABox::new((node.min + node.max) / 2.0, (node.max - node.min) / 2.0);

        // Implement ray-AABox intersection using slab method
        let ray_origin = ray_test.ray.origin;
        let ray_dir = ray_test.ray.direction;

        // Check for ray direction components being zero (parallel to axis)
        let inv_dir = Vec3::new(
            if ray_dir.x.abs() < 1e-8 {
                f32::INFINITY
            } else {
                1.0 / ray_dir.x
            },
            if ray_dir.y.abs() < 1e-8 {
                f32::INFINITY
            } else {
                1.0 / ray_dir.y
            },
            if ray_dir.z.abs() < 1e-8 {
                f32::INFINITY
            } else {
                1.0 / ray_dir.z
            },
        );

        // Calculate t values for intersection with box planes
        let t1 = (node_aabox.min() - ray_origin) * inv_dir;
        let t2 = (node_aabox.max() - ray_origin) * inv_dir;

        // Get min and max t values for each axis
        let tmin = t1.min(t2);
        let tmax = t1.max(t2);

        // Find the largest tmin and smallest tmax
        let tmin_max = tmin.x.max(tmin.y).max(tmin.z);
        let tmax_min = tmax.x.min(tmax.y).min(tmax.z);

        // Ray intersects AABB if tmin_max <= tmax_min and tmax_min >= 0
        tmax_min >= 0.0 && tmin_max <= tmax_min
    }

    /// Ray-triangle intersection using Möller-Trumbore algorithm
    fn ray_triangle_intersection(
        &self,
        ray: &Ray,
        v0: Vec3,
        v1: Vec3,
        v2: Vec3,
        ray_test: &mut RayCollisionTest,
    ) -> bool {
        const EPSILON: f32 = 0.0000001;

        let edge1 = v1 - v0;
        let edge2 = v2 - v0;
        let h = ray.direction.cross(edge2);
        let a = edge1.dot(h);

        if a > -EPSILON && a < EPSILON {
            return false; // Ray is parallel to triangle
        }

        let f = 1.0 / a;
        let s = ray.origin - v0;
        let u = f * s.dot(h);

        if !(0.0..=1.0).contains(&u) {
            return false;
        }

        let q = s.cross(edge1);
        let v = f * ray.direction.dot(q);

        if v < 0.0 || u + v > 1.0 {
            return false;
        }

        let t = f * edge2.dot(q);

        if t > EPSILON {
            // Check if this is closer than previous hits
            if ray_test.closest_distance < 0.0 || t < ray_test.closest_distance {
                ray_test.closest_distance = t;
                ray_test.hit_point = ray.origin + ray.direction * t;
                ray_test.hit_normal = edge1.cross(edge2).normalize();
                return true;
            }
        }

        false
    }

    /// AABox-triangle intersection test
    fn aabox_triangle_intersection(&self, aabox: &AABox, v0: Vec3, v1: Vec3, v2: Vec3) -> bool {
        // Transform triangle vertices to box local space
        let center = aabox.center;
        let extents = aabox.extent;

        let v0_local = v0 - center;
        let v1_local = v1 - center;
        let v2_local = v2 - center;

        // Test all 13 separating axes
        // 3 face normals of AABB
        for i in 0..3 {
            let mut min_val = v0_local[i];
            let mut max_val = v0_local[i];
            min_val = min_val.min(v1_local[i]).min(v2_local[i]);
            max_val = max_val.max(v1_local[i]).max(v2_local[i]);

            if max_val < -extents[i] || min_val > extents[i] {
                return false;
            }
        }

        // 1 triangle normal
        let tri_normal = (v1_local - v0_local).cross(v2_local - v0_local);
        let d = tri_normal.dot(v0_local);
        let r = extents.x * tri_normal.x.abs()
            + extents.y * tri_normal.y.abs()
            + extents.z * tri_normal.z.abs();
        if d.abs() > r {
            return false;
        }

        // 9 edge-edge cross products
        let edges = [
            v1_local - v0_local,
            v2_local - v1_local,
            v0_local - v2_local,
        ];
        let box_axes = [Vec3::X, Vec3::Y, Vec3::Z];

        for edge in &edges {
            for &box_axis in &box_axes {
                let axis = edge.cross(box_axis);
                if axis.length_squared() < 1e-6 {
                    continue; // Skip near-zero axes
                }

                let p0 = v0_local.dot(axis);
                let p1 = v1_local.dot(axis);
                let p2 = v2_local.dot(axis);

                let min_p = p0.min(p1).min(p2);
                let max_p = p0.max(p1).max(p2);

                let r = extents.x * (box_axis.cross(axis)).x.abs()
                    + extents.y * (box_axis.cross(axis)).y.abs()
                    + extents.z * (box_axis.cross(axis)).z.abs();

                if max_p < -r || min_p > r {
                    return false;
                }
            }
        }

        true
    }

    /// OBBox-triangle intersection test
    fn obbox_triangle_intersection(&self, obbox: &OBBox, v0: Vec3, v1: Vec3, v2: Vec3) -> bool {
        // Transform triangle vertices to OBBox local space
        let inv_transform = obbox.basis.inverse();
        let v0_local = inv_transform.transform_point3(v0 - obbox.center);
        let v1_local = inv_transform.transform_point3(v1 - obbox.center);
        let v2_local = inv_transform.transform_point3(v2 - obbox.center);

        // Now test as AABB vs triangle in local space
        let local_aabox = AABox::new(Vec3::ZERO, obbox.extent);
        self.aabox_triangle_intersection(&local_aabox, v0_local, v1_local, v2_local)
    }

    /// OBBox-AABox intersection test using separating axis theorem
    fn obbox_aabox_intersection(&self, obbox: &OBBox, aabox: &AABox) -> bool {
        // Convert AABB to OBBox for consistent testing
        let aabox_as_obbox = OBBox {
            center: aabox.center,
            extent: aabox.extent,
            basis: Mat4::IDENTITY,
        };

        self.obbox_obbox_intersection(obbox, &aabox_as_obbox)
    }

    /// OBBox-OBBox intersection test using separating axis theorem
    fn obbox_obbox_intersection(&self, obb1: &OBBox, obb2: &OBBox) -> bool {
        // Get the axes of both OBBoxes
        let axes1 = [
            obb1.basis.x_axis.truncate().normalize(),
            obb1.basis.y_axis.truncate().normalize(),
            obb1.basis.z_axis.truncate().normalize(),
        ];

        let axes2 = [
            obb2.basis.x_axis.truncate().normalize(),
            obb2.basis.y_axis.truncate().normalize(),
            obb2.basis.z_axis.truncate().normalize(),
        ];

        // Vector between centers
        let center_diff = obb2.center - obb1.center;

        // Test 15 potential separating axes
        let mut test_axes = Vec::with_capacity(15);

        // 6 face normals (3 from each OBBox)
        test_axes.extend_from_slice(&axes1);
        test_axes.extend_from_slice(&axes2);

        // 9 edge cross products
        for &axis1 in &axes1 {
            for &axis2 in &axes2 {
                let cross = axis1.cross(axis2);
                if cross.length_squared() > 1e-6 {
                    test_axes.push(cross.normalize());
                }
            }
        }

        // Test each axis
        for axis in test_axes {
            let projection1 = self.project_obbox_onto_axis(obb1, axis);
            let projection2 = self.project_obbox_onto_axis(obb2, axis);
            let center_projection = center_diff.dot(axis).abs();

            if center_projection > projection1 + projection2 {
                return false; // Separating axis found
            }
        }

        true // No separating axis found
    }

    /// Project OBBox onto an axis
    fn project_obbox_onto_axis(&self, obbox: &OBBox, axis: Vec3) -> f32 {
        let axes = [
            obbox.basis.x_axis.truncate().normalize(),
            obbox.basis.y_axis.truncate().normalize(),
            obbox.basis.z_axis.truncate().normalize(),
        ];

        obbox.extent.x * axes[0].dot(axis).abs()
            + obbox.extent.y * axes[1].dot(axis).abs()
            + obbox.extent.z * axes[2].dot(axis).abs()
    }
}

#[derive(Clone, Debug)]
struct SplitChoice {
    axis: usize,
    dist: f32,
    cost: f32,
    front_count: usize,
    back_count: usize,
}

// Constants matching C++
pub const AABTREE_LEAF_FLAG: u32 = 0x8000_0000;
const COINCIDENCE_EPSILON: f32 = 0.001;
const WWMATH_EPSILON: f32 = 1e-5;

// Collision test structures
#[derive(Debug)]
pub struct RayCollisionTest<'a> {
    pub ray: Ray,
    pub mesh: &'a MeshGeometry,
    pub closest_distance: f32,
    pub hit_point: Vec3,
    pub hit_normal: Vec3,
    pub hit_polygon_index: Option<usize>,
}

impl<'a> RayCollisionTest<'a> {
    pub fn new(ray: Ray, mesh: &'a MeshGeometry) -> Self {
        Self {
            ray,
            mesh,
            closest_distance: -1.0,
            hit_point: Vec3::ZERO,
            hit_normal: Vec3::ZERO,
            hit_polygon_index: None,
        }
    }
}

#[derive(Debug)]
pub struct AABoxCollisionTest<'a> {
    pub aabox: AABox,
    pub mesh: &'a MeshGeometry,
    pub hit_polygon_index: Option<usize>,
}

impl<'a> AABoxCollisionTest<'a> {
    pub fn new(aabox: AABox, mesh: &'a MeshGeometry) -> Self {
        Self {
            aabox,
            mesh,
            hit_polygon_index: None,
        }
    }
}

#[derive(Debug)]
pub struct OBBoxCollisionTest<'a> {
    pub obbox: OBBox,
    pub mesh: &'a MeshGeometry,
    pub hit_polygon_index: Option<usize>,
}

impl<'a> OBBoxCollisionTest<'a> {
    pub fn new(obbox: OBBox, mesh: &'a MeshGeometry) -> Self {
        Self {
            obbox,
            mesh,
            hit_polygon_index: None,
        }
    }
}

#[derive(Debug)]
pub struct OBBoxIntersectionTest<'a> {
    pub obbox: OBBox,
    pub mesh: &'a MeshGeometry,
    pub hit_polygon_index: Option<usize>,
}

impl<'a> OBBoxIntersectionTest<'a> {
    pub fn new(obbox: OBBox, mesh: &'a MeshGeometry) -> Self {
        Self {
            obbox,
            mesh,
            hit_polygon_index: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_geometry::{MeshTriangle, MeshVertex};
    use glam::Vec2;

}
