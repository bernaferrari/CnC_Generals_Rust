//! Core path value types shared by the locomotor (`ActivePath`) and the AI layer.
//!
//! The standalone terrain-cost table / A* engine that used to live here has been
//! removed: path computation belongs to the classic owned pathfinder
//! (`ai/pathfind_complete`, C++ AIPathfind.cpp).

use crate::common::{Coord3D, Real};
use std::f32::INFINITY;

/// Movement layers for different unit types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathfindLayerEnum {
    Invalid = 0,
    Ground = 1,
    Top = 2,
    Bridge1 = 3,
    Bridge2 = 4,
    Bridge3 = 5,
    Bridge4 = 6,
    Bridge5 = 7,
    Bridge6 = 8,
    Bridge7 = 9,
    Bridge8 = 10,
    Bridge9 = 11,
    Bridge10 = 12,
    Bridge11 = 13,
    Bridge12 = 14,
    Wall = 15,
    Tunnel = 16,
    Water = 17,
    Air = 18,
}

impl From<crate::common::PathfindLayerEnum> for PathfindLayerEnum {
    fn from(layer: crate::common::PathfindLayerEnum) -> Self {
        PathfindLayerEnum::from_u32(layer as u32)
    }
}

impl From<PathfindLayerEnum> for crate::common::PathfindLayerEnum {
    fn from(layer: PathfindLayerEnum) -> Self {
        if layer == PathfindLayerEnum::Invalid {
            crate::common::PathfindLayerEnum::Ground
        } else {
            crate::common::PathfindLayerEnum::from_u32(layer as u32)
        }
    }
}

impl PathfindLayerEnum {
    fn from_u32(value: u32) -> Self {
        match value {
            0 => Self::Invalid,
            1 => Self::Ground,
            2 => Self::Top,
            3 => Self::Bridge1,
            4 => Self::Bridge2,
            5 => Self::Bridge3,
            6 => Self::Bridge4,
            7 => Self::Bridge5,
            8 => Self::Bridge6,
            9 => Self::Bridge7,
            10 => Self::Bridge8,
            11 => Self::Bridge9,
            12 => Self::Bridge10,
            13 => Self::Bridge11,
            14 => Self::Bridge12,
            15 => Self::Wall,
            16 => Self::Tunnel,
            17 => Self::Water,
            18 => Self::Air,
            _ => Self::Invalid,
        }
    }
}

// ============================================================================
// PATH STRUCTURES
// ============================================================================

/// Waypoint in a path
#[derive(Debug, Clone)]
pub struct PathWaypoint {
    /// Position in world coordinates
    pub position: Coord3D,
    /// Movement layer at this waypoint
    pub layer: PathfindLayerEnum,
    /// Distance along path from start
    pub distance: f32,
}

/// Complete path result
#[derive(Debug, Clone)]
pub struct Path {
    /// Waypoints making up the path
    pub waypoints: Vec<PathWaypoint>,
    /// Total path cost
    pub total_cost: f32,
    /// Whether path is complete or partial
    pub complete: bool,
    /// Whether path is optimized
    pub optimized: bool,
    /// Frame when path was created
    pub created_frame: u32,
}

impl Path {
    /// Get total path length
    pub fn length(&self) -> f32 {
        if let Some(last) = self.waypoints.last() {
            last.distance
        } else {
            0.0
        }
    }

    /// Get number of waypoints
    pub fn waypoint_count(&self) -> usize {
        self.waypoints.len()
    }

    /// Get first waypoint
    pub fn first_waypoint(&self) -> Option<&PathWaypoint> {
        self.waypoints.first()
    }

}
