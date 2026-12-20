//! Slimmed pathfinding request/result/bridge/zone stub types and constants.

use super::*;

pub use generals_sim::pathfinding::{
    LAYER_Z_CLOSE_ENOUGH_F, LocomotorSurfaceTypeMask, MAX_PATH_ITERATIONS, MAX_WALL_PIECES,
    PATHFIND_CELLS_PER_FRAME, PATHFIND_QUEUE_LEN, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND,
    SURFACE_RUBBLE, SURFACE_WATER,
};

pub const ZONE_BLOCK_SIZE: i32 = 10;
pub const UNINITIALIZED_ZONE: u16 = 0;

#[derive(Debug, Clone)]
pub struct PathRequest {
    pub object_id: ObjectID,
    pub from: Coord3D,
    pub to: Coord3D,
    pub surfaces: LocomotorSurfaceTypeMask,
    pub is_crusher: bool,
    pub unit_radius: f32,
    pub allow_partial: bool,
    pub move_allies: bool,
    pub ignore_obstacle_id: Option<ObjectID>,
    pub is_human: bool,
}

impl PathRequest {
    pub fn new(from: Coord3D, to: Coord3D, surfaces: LocomotorSurfaceTypeMask) -> Self {
        Self {
            object_id: INVALID_ID,
            from,
            to,
            surfaces,
            is_crusher: false,
            unit_radius: 0.0,
            allow_partial: false,
            move_allies: false,
            ignore_obstacle_id: None,
            is_human: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PathResult {
    pub success: bool,
    pub waypoints: Vec<Coord3D>,
    pub layers: Vec<PathfindLayerEnum>,
    pub can_optimize: Vec<bool>,
    pub total_cost: u32,
    pub blocked_by_ally: bool,
}

impl PathResult {
    pub fn none() -> Self {
        Self {
            success: false,
            waypoints: Vec::new(),
            layers: Vec::new(),
            can_optimize: Vec::new(),
            total_cost: u32::MAX,
            blocked_by_ally: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BridgeLayer {
    pub layer_id: u32,
    pub bounds: (GridCoord, GridCoord),
    pub destroyed: bool,
    pub zone: u16,
    pub bridge_object_id: ObjectID,
    pub start_cell: GridCoord,
    pub end_cell: GridCoord,
    pub ground_connect_cells: Vec<GridCoord>,
    pub cell_types: HashMap<GridCoord, PathfindCellType>,
}

impl BridgeLayer {
    pub fn new(layer_id: u32, bounds: (GridCoord, GridCoord)) -> Self {
        Self {
            layer_id,
            bounds,
            destroyed: false,
            zone: 0,
            bridge_object_id: INVALID_ID,
            start_cell: bounds.0,
            end_cell: bounds.1,
            ground_connect_cells: Vec::new(),
            cell_types: HashMap::new(),
        }
    }

    pub fn contains(&self, coord: GridCoord) -> bool {
        coord.x >= self.bounds.0.x
            && coord.x <= self.bounds.1.x
            && coord.y >= self.bounds.0.y
            && coord.y <= self.bounds.1.y
    }

    pub fn cell_type_at(&self, _coord: GridCoord) -> Option<PathfindCellType> {
        None
    }
}

#[derive(Debug, Default)]
pub(crate) struct ZoneManager;

impl ZoneManager {
    pub(crate) fn new(_width: usize, _height: usize) -> Self {
        Self
    }

    pub(crate) fn zone_at(&self, _cell: GridCoord) -> u16 {
        UNINITIALIZED_ZONE
    }

    pub(crate) fn get_effective_zone(
        &self,
        _surfaces: LocomotorSurfaceTypeMask,
        _crusher: bool,
        _zone: u16,
    ) -> u16 {
        UNINITIALIZED_ZONE
    }
}
