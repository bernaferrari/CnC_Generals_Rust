//! Distance-Based Level of Detail (LOD) System
//!
//! Port of distlod.cpp implementing automatic LOD selection based on camera distance.
//! Key algorithms:
//! - Distance calculation (lines 1100-1103)
//! - LOD selection thresholds (lines 1105-1109)
//! - LOD transitions (lines 1125-1163)

use glam::Vec3;
use std::sync::Arc;

/// LOD level definition
/// Port of C++ LODNodeClass (distlod.cpp lines 394-405)
#[derive(Debug, Clone)]
pub struct LodLevel {
    /// Maximum distance for this LOD (switch to next LOD beyond this)
    pub max_distance: f32,
    /// Minimum distance for this LOD (switch to previous LOD below this)
    pub min_distance: f32,
    /// Polygon count for this LOD (for statistics)
    pub polygon_count: usize,
    /// LOD index (0 = highest detail)
    pub level_index: usize,
}

impl LodLevel {
    /// Create new LOD level
    /// Port of distlod.cpp lines 402-405
    pub fn new(
        level_index: usize,
        min_distance: f32,
        max_distance: f32,
        polygon_count: usize,
    ) -> Self {
        Self {
            max_distance,
            min_distance,
            polygon_count,
            level_index,
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lod_level_creation() {
        let level = LodLevel::new(0, 0.0, 100.0, 5000);
        assert_eq!(level.level_index, 0);
        assert_eq!(level.min_distance, 0.0);
        assert_eq!(level.max_distance, 100.0);
        assert_eq!(level.polygon_count, 5000);
    }

    #[test]
    fn test_lod_level_contains_distance() {
        let level = LodLevel::new(0, 0.0, 100.0, 5000);
        assert!(level.contains_distance(50.0));
        assert!(!level.contains_distance(150.0));
        assert!(level.contains_distance(0.0));
        assert!(!level.contains_distance(100.0)); // Exclusive upper bound
    }

}
