//! Classic GameLogic adapters for the shared simulation grid and path queue.

pub use generals_sim::pathfinding::{
    AStarPathfinder, COST_DIAGONAL, COST_ORTHOGONAL, GridCoord, PATHFIND_CELL_SIZE,
    PATHFIND_CELL_SIZE_F, PathfindCellType, PathfindLayerEnum,
};

use crate::common::{Coord3D, ICoord2D, ObjectID};

mod system;
mod terrain;
mod types;

pub use system::PathfindingSystem;
pub use types::{
    LAYER_Z_CLOSE_ENOUGH_F, LocomotorSurfaceTypeMask, MAX_PATH_ITERATIONS, MAX_WALL_PIECES,
    PATHFIND_CELLS_PER_FRAME, PATHFIND_QUEUE_LEN, PathRequest, SURFACE_AIR, SURFACE_CLIFF,
    SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER, UNINITIALIZED_ZONE, ZONE_BLOCK_SIZE,
};
