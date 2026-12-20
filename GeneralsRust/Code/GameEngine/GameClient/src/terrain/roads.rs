//! Terrain Road System
//!
//! Manages road networks, pathways, and other linear infrastructure
//! elements that modify terrain appearance and affect gameplay.

use crate::terrain::{TerrainError, TerrainResult};
use super::w3d_overlay_mesh::RoadMiter;
use generals_sim::terrain::{MAP_HEIGHT_SCALE, MAP_XY_FACTOR};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

mod manager;
mod projection;
mod segment;
mod types;
mod w3d_joins;

pub use types::{
    ArrowType, EdgeGeometry, IntersectionType, MarkingGeometry, MarkingType, Road, RoadCondition,
    RoadGenerationConfig, RoadGeometry, RoadId, RoadIntersection, RoadMinimapSample, RoadSegment,
    RoadSegmentId, RoadSegmentProperties, RoadStats, RoadSyntheticIntersectionKind, RoadType,
    RoadVertex, StoneType, TrafficControl, TrafficPhase,
};

#[cfg(test)]
mod tests;

/// Manages road networks and rendering
#[derive(Debug)]
pub struct RoadManager {
    /// All roads in the system
    roads: HashMap<RoadId, Road>,

    /// All road segments
    segments: HashMap<RoadSegmentId, RoadSegment>,

    /// Road intersections
    intersections: HashMap<u32, RoadIntersection>,

    /// Next available IDs
    next_road_id: RoadId,
    next_segment_id: RoadSegmentId,
    next_intersection_id: u32,

    /// Road generation parameters
    generation_config: RoadGenerationConfig,

    /// Performance statistics
    stats: RoadStats,

    /// Tracks whether road geometry changed and needs terrain-normal reprojection.
    terrain_normals_dirty: bool,
}

/// Legacy-friendly alias aligning with C++ naming
pub type RoadSystem = RoadManager;
