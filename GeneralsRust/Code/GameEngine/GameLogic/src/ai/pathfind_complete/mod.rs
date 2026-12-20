//! Slim zero-logic stub for `ai::pathfind_complete`.
//!
//! All heavy pathfinding algorithms were removed; types/constants are
//! re-exported from `generals_sim::pathfinding` where identical.
//! `zone_modify.rs` is kept intact for external `#[path]` mounting.

#![allow(dead_code, unused_imports)]

pub(crate) use super::path_optimization::PathOptimizer;
pub use generals_sim::pathfinding::{
    AStarPathfinder, COST_DIAGONAL, COST_ORTHOGONAL, GridCoord, PATHFIND_CELL_SIZE,
    PATHFIND_CELL_SIZE_F, PathfindCellType, PathfindLayerEnum,
};

pub(crate) use crate::common::KindOf;
pub(crate) use crate::common::{
    Coord2D, Coord3D, ICoord2D, INVALID_ID, ObjectID, ObjectStatusTypes,
    PathfindLayerEnum as CommonPathfindLayerEnum, Relationship,
};
pub(crate) use crate::helpers::{ThePartitionManager, TheTerrainLogic};
pub(crate) use crate::object::CrushSquishTestType;
pub(crate) use crate::object::registry::OBJECT_REGISTRY;

pub(crate) use std::collections::{HashMap, HashSet, VecDeque};

mod observations;
mod system;
mod types;
mod zone_modify;

pub(crate) use observations::PathfindObservations;
pub use observations::QueuedPathObservations;
pub use system::PathfindingSystem;
pub(crate) use types::{
    AdjustmentOwner, BlockCombiner, GoalCell, ObjectPathQueue, ZoneManager, clip_line_cells,
    dual_world_registry_unavailable,
};
pub use types::{
    BridgeLayer, CheckMovementInfo, LAYER_Z_CLOSE_ENOUGH_F, LocomotorSurfaceTypeMask,
    MAX_PATH_ITERATIONS, MAX_WALL_PIECES, PATHFIND_CELLS_PER_FRAME, PATHFIND_QUEUE_LEN,
    PathRequest, PathResult, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE,
    SURFACE_WATER, UNINITIALIZED_ZONE, ZONE_BLOCK_SIZE, compute_point_on_path_from_waypoints,
    peek_point_on_path_from_waypoints,
};
