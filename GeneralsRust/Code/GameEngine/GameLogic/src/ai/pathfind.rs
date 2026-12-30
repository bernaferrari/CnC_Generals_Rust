//! Legacy AI route nodes. Grid search lives in the simulation pathfinder.

use crate::common::*;
use slotmap::SlotMap;

pub use generals_sim::pathfinding::PATHFIND_CLOSE_ENOUGH;
pub const MAX_WALL_PIECES: usize = 128;

slotmap::new_key_type! { pub struct PathNodeKey; }

pub struct PathNode {
    pos: Coord3D,
    layer: PathfindLayerEnum,
    next: Option<PathNodeKey>,
    can_optimize: bool,
}

impl PathNode {
    pub fn new() -> Self {
        Self {
            pos: Coord3D::new(0.0, 0.0, 0.0),
            layer: PathfindLayerEnum::Invalid,
            next: None,
            can_optimize: false,
        }
    }

    pub fn get_position(&self) -> &Coord3D {
        &self.pos
    }

    pub fn set_position(&mut self, pos: &Coord3D) {
        self.pos = *pos;
    }

    pub fn get_layer(&self) -> PathfindLayerEnum {
        self.layer
    }

    pub fn set_layer(&mut self, layer: PathfindLayerEnum) {
        self.layer = layer;
    }

    pub fn get_next<'a>(
        &'a self,
        _self_key: PathNodeKey,
        nodes: &'a SlotMap<PathNodeKey, PathNode>,
    ) -> Option<&'a PathNode> {
        self.next.and_then(|key| nodes.get(key))
    }

    pub fn can_optimize(&self) -> bool {
        self.can_optimize
    }

}

impl Default for PathNode {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Copy, Clone, Debug)]
pub struct ClosestPointOnPathInfo {
    pub dist_along_path: f32,
    pub pos_on_path: Coord3D,
    pub layer: PathfindLayerEnum,
}

pub trait PathMovementContext {
    fn object_layer(&mut self) -> PathfindLayerEnum;
    fn is_line_passable(&mut self, layer: PathfindLayerEnum, from: &Coord3D, to: &Coord3D) -> bool;
    fn set_debug_path_position(&mut self, position: &Coord3D);
}

pub struct Path {
    blocked_by_ally: bool,
}

impl Path {
    pub fn new() -> Self {
        Self {
            blocked_by_ally: false,
        }
    }

    pub fn is_blocked_by_ally(&self) -> bool {
        self.blocked_by_ally
    }

    pub fn optimize(
        &mut self,
        _obj_id: ObjectID,
        _acceptable_surfaces: LocomotorSurfaceTypeMask,
        _blocked: bool,
    ) {
    }

    pub fn compute_point_on_path(
        &mut self,
        pos: &Coord3D,
        _context: &mut impl PathMovementContext,
    ) -> ClosestPointOnPathInfo {
        ClosestPointOnPathInfo {
            dist_along_path: 0.0,
            pos_on_path: *pos,
            layer: PathfindLayerEnum::Ground,
        }
    }

    pub fn compute_flight_dist_to_goal(&mut self, pos: &Coord3D) -> (Real, Coord3D) {
        (0.0, *pos)
    }

    pub fn peek_cached_point_on_path(&self) -> Coord3D {
        Coord3D::new(0.0, 0.0, 0.0)
    }
}

impl Default for Path {
    fn default() -> Self {
        Self::new()
    }
}

pub use generals_sim::pathfinding::PathfindLayerEnum;

impl From<crate::ai::pathfinding_system::PathfindLayerEnum> for PathfindLayerEnum {
    fn from(layer: crate::ai::pathfinding_system::PathfindLayerEnum) -> Self {
        match layer {
            crate::ai::pathfinding_system::PathfindLayerEnum::Air => PathfindLayerEnum::Top,
            crate::ai::pathfinding_system::PathfindLayerEnum::Invalid => PathfindLayerEnum::Invalid,
            _ => PathfindLayerEnum::Ground,
        }
    }
}

#[cfg(test)]
#[path = "pathfind_point_tests.rs"]
mod point_tests;
