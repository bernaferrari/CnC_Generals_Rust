//! Movement rules for an individual classic path request.

use super::*;

pub use generals_sim::pathfinding::{
    LAYER_Z_CLOSE_ENOUGH_F, LocomotorSurfaceTypeMask, MAX_PATH_ITERATIONS, MAX_WALL_PIECES,
    PATHFIND_CELLS_PER_FRAME, PATHFIND_QUEUE_LEN, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND,
    SURFACE_RUBBLE, SURFACE_WATER,
};

pub const ZONE_BLOCK_SIZE: i32 = 10;
pub const UNINITIALIZED_ZONE: u16 = 0;

#[derive(Debug, Clone, Copy)]
pub struct PathRequest {
    pub from: Coord3D,
    pub to: Coord3D,
    pub surfaces: LocomotorSurfaceTypeMask,
    pub is_crusher: bool,
    pub allow_partial: bool,
    pub ignore_obstacle_id: Option<ObjectID>,
    pub is_human: bool,
}

impl PathRequest {
    pub fn new(from: Coord3D, to: Coord3D, surfaces: LocomotorSurfaceTypeMask) -> Self {
        Self {
            from,
            to,
            surfaces,
            is_crusher: false,
            allow_partial: false,
            ignore_obstacle_id: None,
            is_human: false,
        }
    }
}
