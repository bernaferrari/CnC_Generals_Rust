/*
 * Command & Conquer Generals Zero Hour - Rust Edition
 *
 * Collision Detection System
 *
 * This module provides comprehensive collision detection between various geometric primitives
 * including points, lines, planes, spheres, boxes, triangles, and frustums.
 *
 * The system supports:
 * - Simple intersection tests (boolean results)
 * - Overlap tests (categorized spatial relationships)
 * - Moving collision detection (swept volumes)
 * - Ray/line segment casting
 *
 * Based on the original C++ WWMath collision detection system.
 */

use super::*;

/// Collision detection epsilon for floating point comparisons
pub const COLLISION_EPSILON: f32 = 0.001;

/// Very small epsilon for coincidence tests
pub const COINCIDENCE_EPSILON: f32 = 0.000001;

pub use ww3d_collision::intersection::CastResult;

/// Optional statistics tracking for collision detection performance
#[derive(Debug, Default, Clone)]
pub struct CollisionStats {
    pub total_collision_count: i32,
    pub total_collision_hit_count: i32,
    pub ray_triangle_count: i32,
    pub ray_triangle_hit_count: i32,
    pub aabox_triangle_count: i32,
    pub aabox_triangle_hit_count: i32,
    pub aabox_aabox_count: i32,
    pub aabox_aabox_hit_count: i32,
    pub obbox_triangle_count: i32,
    pub obbox_triangle_hit_count: i32,
    pub obbox_aabox_count: i32,
    pub obbox_aabox_hit_count: i32,
    pub obbox_obbox_count: i32,
    pub obbox_obbox_hit_count: i32,
}

impl CollisionStats {
    pub fn reset(&mut self) {
        *self = Default::default();
    }
}

/// Main collision detection system providing intersection, overlap, and collision tests
#[derive(Default)]
pub struct CollisionMath {
    #[cfg(feature = "collision-stats")]
    stats: CollisionStats,
}

impl CollisionMath {
    pub fn new() -> Self {
        Default::default()
    }

    #[cfg(feature = "collision-stats")]
    pub fn get_stats(&self) -> &CollisionStats {
        &self.stats
    }

    #[cfg(feature = "collision-stats")]
    pub fn reset_stats(&mut self) {
        self.stats.reset();
    }

}

// ========================================================================================
// Sub-modules
// ========================================================================================

#[cfg(test)]
mod test_sweep;
#[cfg(test)]
mod tests;

#[allow(unused_imports)]
#[allow(unused_imports)]
#[allow(unused_imports)]

// ========================================================================================
// Helper Functions
// ========================================================================================

#[cfg(test)]
#[path = "collision/source_line_tests.rs"]
mod source_line_tests;
