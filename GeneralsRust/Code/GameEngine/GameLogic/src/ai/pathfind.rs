//! Stubbed legacy pathfinding module (signatures preserved for callers).

use crate::common::*;
use crate::locomotor::LocomotorSurfaceTypeMask;
use crate::object::Object;
use slotmap::SlotMap;

pub use generals_sim::pathfinding::PATHFIND_CLOSE_ENOUGH;
pub const PATH_MAX_PRIORITY: i32 = i32::MAX;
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

    pub fn set_next_optimized(
        &mut self,
        _next_key: Option<PathNodeKey>,
        _next_pos: Option<&Coord3D>,
    ) {
    }

    pub fn can_optimize(&self) -> bool {
        self.can_optimize
    }

    pub fn set_can_optimize(&mut self, can_opt: bool) {
        self.can_optimize = can_opt;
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

    pub(crate) fn is_finite_single_layer(&self, _layer: PathfindLayerEnum) -> bool {
        false
    }

    #[cfg(test)]
    pub(crate) fn positions_for_test(&self) -> Vec<Coord3D> {
        Vec::new()
    }

    pub fn get_first_node(&self) -> Option<&PathNode> {
        None
    }

    pub fn get_last_node_position(&self) -> Option<&Coord3D> {
        None
    }

    pub(crate) fn get_last_node(&self) -> Option<&PathNode> {
        None
    }

    pub fn update_last_node(&mut self, _pos: &Coord3D) {}

    pub fn prepend_node(&mut self, _pos: &Coord3D, _layer: PathfindLayerEnum) {}

    pub fn append_node(&mut self, _pos: &Coord3D, _layer: PathfindLayerEnum) {}

    pub fn is_blocked_by_ally(&self) -> bool {
        self.blocked_by_ally
    }

    pub(crate) fn connect_waypoints_as_optimized(&mut self) {}

    pub fn optimize(
        &mut self,
        _obj_id: ObjectID,
        _acceptable_surfaces: LocomotorSurfaceTypeMask,
        _blocked: bool,
    ) {
    }

    pub fn mark_optimized(&mut self) {}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellType {
    Clear = 0x00,
    Water = 0x01,
    Cliff = 0x02,
    Rubble = 0x03,
    Obstacle = 0x04,
    BridgeImpassable = 0x05,
    Impassable = 0x06,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellFlags {
    NoUnits = 0x00,
    UnitGoal = 0x01,
    UnitPresentMoving = 0x02,
    UnitPresentFixed = 0x03,
    UnitGoalOtherMoving = 0x05,
}

pub struct PathfindCellInfo {
    _unused: (),
}

pub struct PathfindCell {
    cell_type: CellType,
    flags: CellFlags,
    pinched: bool,
}

impl PathfindCell {
    pub fn new() -> Self {
        Self {
            cell_type: CellType::Clear,
            flags: CellFlags::NoUnits,
            pinched: false,
        }
    }

    pub fn reset(&mut self) {
        self.cell_type = CellType::Clear;
        self.flags = CellFlags::NoUnits;
        self.pinched = false;
    }

    pub fn get_type(&self) -> CellType {
        self.cell_type
    }

    pub fn get_flags(&self) -> CellFlags {
        self.flags
    }

    pub fn is_impassable(&self) -> bool {
        false
    }

    pub fn set_type_as_obstacle_for_object(
        &mut self,
        _obstacle: &Object,
        _is_fence: bool,
        _pos: &ICoord2D,
    ) -> bool {
        false
    }

    pub fn remove_obstacle_by_id(&mut self, _obj_id: ObjectID) -> bool {
        false
    }

    pub fn allocate_info(&mut self, _pos: &ICoord2D) -> bool {
        false
    }

    pub fn is_pinched(&self) -> bool {
        self.pinched
    }

    pub fn set_pinched(&mut self, pinched: bool) {
        self.pinched = pinched;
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

pub struct Pathfinder {
    _unused: (),
}

impl Pathfinder {
    pub fn new(
        _width: usize,
        _height: usize,
        _cell_size: f32,
        _world_offset: Coord2D,
    ) -> Self {
        Self { _unused: () }
    }

    pub fn world_to_grid(&self, _world_pos: &Coord3D) -> ICoord2D {
        ICoord2D::new(0, 0)
    }

    pub fn grid_to_world(&self, _grid_pos: &ICoord2D) -> Coord3D {
        Coord3D::new(0.0, 0.0, 0.0)
    }

    pub fn create_wall_from_object(&mut self, _obj: &Object) {}

    pub fn remove_wall_from_object(&mut self, _obj: &Object) {}

    pub fn get_cell(&self, _x: usize, _y: usize) -> Option<&PathfindCell> {
        None
    }

    pub fn get_cell_mut(&mut self, _x: usize, _y: usize) -> Option<&mut PathfindCell> {
        None
    }

    pub fn is_attack_view_blocked_by_obstacle(
        &self,
        _attacker: &Object,
        _attacker_pos: &Coord3D,
        _victim: Option<&Object>,
        _victim_pos: &Coord3D,
    ) -> bool {
        false
    }

    pub fn find_path(&self, _start: &Coord3D, _goal: &Coord3D) -> Option<Path> {
        None
    }
}

pub fn adjust_destination_for_object(
    _obj_id: ObjectID,
    _goal: &mut Coord3D,
    _group_dest: Option<&Coord3D>,
) -> Result<(), String> {
    Ok(())
}

pub fn update_goal_for_object(
    _obj_id: ObjectID,
    _goal: &Coord3D,
    _layer: PathfindLayerEnum,
) -> Result<(), String> {
    Ok(())
}

pub fn goal_position(_pos: &Coord3D) -> Option<Coord3D> {
    None
}

pub fn find_path(_start: Coord3D, _end: Coord3D, _obj: Option<ObjectID>) -> Option<Vec<Coord3D>> {
    None
}

#[cfg(test)]
#[path = "pathfind_point_tests.rs"]
mod point_tests;
