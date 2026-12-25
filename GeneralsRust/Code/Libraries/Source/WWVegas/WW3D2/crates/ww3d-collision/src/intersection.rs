//! Intersection System
//!
//! This module handles various geometric intersection tests, ported from intersec.cpp.

use crate::bounding_volumes::{AABox, OBBox};
use glam::Vec3;

// CRITICAL: Match C++ COINCIDENCE_EPSILON for near-coincident sphere detection
const COINCIDENCE_EPSILON: f32 = 0.000001;

/// Intersection result containing hit information
#[derive(Clone, Debug)]
pub struct IntersectionResult {
    pub intersects: bool,
    pub range: f32,
    pub intersection: Vec3,
    pub normal: Vec3,
    pub collision_type: u32,
    pub surface_type: u32,
    pub start_bad: bool,
}

impl Default for IntersectionResult {
    fn default() -> Self {
        Self {
            intersects: false,
            range: f32::MAX,
            intersection: Vec3::ZERO,
            normal: Vec3::ZERO,
            collision_type: 0,
            surface_type: 0,
            start_bad: false,
        }
    }
}

/// Result of a volume or ray casting operation
#[derive(Debug, Clone)]
pub struct CastResult {
    /// Was the initial configuration interpenetrating something?
    pub start_bad: bool,
    /// Fraction of the move up until collision (0.0 to 1.0)
    pub fraction: f32,
    /// Surface normal at the collision point
    pub normal: Vec3,
    /// Surface type identifier at collision point
    pub surface_type: u32,
    /// Should the collision code compute the contact point?
    pub compute_contact_point: bool,
    /// Point of collision (only valid if compute_contact_point is true)
    pub contact_point: Vec3,
}

impl Default for CastResult {
    fn default() -> Self {
        Self {
            start_bad: false,
            fraction: 1.0,
            normal: Vec3::ZERO,
            surface_type: 0,
            compute_contact_point: false,
            contact_point: Vec3::ZERO,
        }
    }
}

impl CastResult {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Triangle structure for intersection tests
#[derive(Clone, Debug)]
pub struct Triangle {
    pub vertices: [Vec3; 3],
    pub normal: Vec3,
}

/// Main intersection class - handles various collision tests
pub struct IntersectionClass {
    pub ray_location: Vec3,
    pub ray_direction: Vec3,
    pub result: IntersectionResult,
    pub convex_test: bool,
}

impl Default for IntersectionClass {
    fn default() -> Self {
        Self::new()
    }
}

impl IntersectionClass {
    pub fn new() -> Self {
        Self {
            ray_location: Vec3::ZERO,
            ray_direction: Vec3::ZERO,
            result: IntersectionResult::default(),
            convex_test: false,
        }
    }

    /// Ray-Box intersection test (ported from intersec.cpp)
    pub fn intersect_box(&self, box_min: Vec3, box_max: Vec3) -> IntersectionResult {
        let mut result = IntersectionResult::default();

        // Fast Ray-Box Intersection, modified from code written by Andrew Woo from "Graphics Gems"
        const RIGHT: usize = 0;
        const LEFT: usize = 1;
        const MIDDLE: usize = 2;
        const PLANE_COUNT: usize = 3;

        let mut inside = true;
        let mut quadrant = [MIDDLE; PLANE_COUNT];
        let mut distance = [-1.0f32; PLANE_COUNT];
        let mut candidate_plane = [0.0f32; PLANE_COUNT];

        // Find candidate planes and determine if the ray is outside the box
        for i in 0..PLANE_COUNT {
            if self.ray_location[i] < box_min[i] {
                quadrant[i] = LEFT;
                candidate_plane[i] = box_min[i];
                inside = false;
            } else if self.ray_location[i] > box_max[i] {
                quadrant[i] = RIGHT;
                candidate_plane[i] = box_max[i];
                inside = false;
            } else {
                quadrant[i] = MIDDLE;
            }
        }

        // Check if ray origin is inside bounding box
        if inside {
            result.intersection = self.ray_location;
            result.intersects = true;
            return result;
        }

        // Calculate distances to candidate planes
        for i in 0..PLANE_COUNT {
            if quadrant[i] != MIDDLE && self.ray_direction[i] != 0.0 {
                distance[i] = (candidate_plane[i] - self.ray_location[i]) / self.ray_direction[i];
            } else {
                distance[i] = -1.0;
            }
        }

        // Get the largest of the distances for final choice of intersection
        let mut nearest_plane = 0;
        for i in 1..PLANE_COUNT {
            if distance[nearest_plane] < distance[i] {
                nearest_plane = i;
            }
        }

        // Check if nearest plane is behind the ray
        if distance[nearest_plane] < 0.0 {
            return result; // No intersection
        }

        // Calculate intersection point
        let mut intersection = Vec3::ZERO;
        for i in 0..PLANE_COUNT {
            if nearest_plane != i {
                intersection[i] =
                    self.ray_location[i] + distance[nearest_plane] * self.ray_direction[i];
                if intersection[i] < box_min[i] || intersection[i] > box_max[i] {
                    return result; // Outside box
                }
            } else {
                intersection[i] = candidate_plane[i];
            }
        }

        result.intersection = intersection;
        result.intersects = true;
        result.range = distance[nearest_plane];
        result
    }

}

/// Collision math utilities
pub struct CollisionMath;

impl CollisionMath {
    /// Test if two AABBs intersect
    pub fn aabb_intersect(a: &AABox, b: &AABox) -> bool {
        let a_min = a.center - a.extent;
        let a_max = a.center + a.extent;
        let b_min = b.center - b.extent;
        let b_max = b.center + b.extent;

        a_min.x <= b_max.x
            && a_max.x >= b_min.x
            && a_min.y <= b_max.y
            && a_max.y >= b_min.y
            && a_min.z <= b_max.z
            && a_max.z >= b_min.z
    }

}

/// Ray collision test for AABTree
pub struct RayCollisionTest {
    pub ray_origin: Vec3,
    pub ray_direction: Vec3,
    pub result: CastResult,
}

impl RayCollisionTest {
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            ray_origin: origin,
            ray_direction: direction.normalize(),
            result: CastResult::default(),
        }
    }

    /// Cull test against AABB bounds
    pub fn cull(&self, min: Vec3, max: Vec3) -> bool {
        let intersection = IntersectionClass::new();
        let result = intersection.intersect_box(min, max);
        !result.intersects
    }
}
