//! Stubbed pathfinder query methods (signatures preserved for callers).

use std::collections::HashSet;

use generals_sim::pathfinding::{GridCoord, PathfindCellType, PathfindLayerEnum};

use super::Pathfinder;
use crate::ai::pathfind_complete;
use crate::common::{Coord3D, ICoord2D, INVALID_ID, ObjectID};
use crate::locomotor::{Locomotor, LocomotorSet};
use crate::object::Object;

impl Pathfinder {

    pub fn find_broken_bridge(
        &self,
        _locomotor_set: &LocomotorSet,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> Option<ObjectID> {
        None
    }

    pub fn client_safe_quick_does_path_exist(
        &self,
        _locomotor_set: &LocomotorSet,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> bool {
        false
    }

    pub fn is_line_passable_for_surfaces_on_layer(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: u32,
        _layer: PathfindLayerEnum,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub fn segment_intersects_tall_building(
        &self,
        _from: &Coord3D,
        _to: &mut Coord3D,
        _ignore_building: ObjectID,
        _insert1: &mut Coord3D,
        _insert2: &mut Coord3D,
        _insert3: &mut Coord3D,
    ) -> bool {
        false
    }

    pub fn circle_clips_tall_building(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _circle_radius: f32,
        _ignore_building: ObjectID,
        _adjust_to: &mut Coord3D,
    ) -> bool {
        false
    }

    pub fn valid_movement_position(
        &self,
        _locomotor_set: &LocomotorSet,
        _is_crusher: bool,
        _pos: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub fn valid_movement_position_for_surfaces(
        &self,
        _surfaces: u32,
        _is_crusher: bool,
        _pos: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub(crate) fn snap_closest_goal_position_with_observations(
        &self,
        _obj: &Object,
        _locomotor_set: &LocomotorSet,
        _pos: &mut Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
        _aircraft_goal_only: Option<bool>,
        _observations: Option<&pathfind_complete::PathfindObservations<'_>>,
    ) {
    }

    pub fn snap_position(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }

    pub fn get_cell_type_at(&self, _pos: &Coord3D) -> Option<PathfindCellType> {
        None
    }

    pub fn get_cell_type_at_layer(
        &self,
        _pos: &Coord3D,
        _layer: PathfindLayerEnum,
    ) -> Option<PathfindCellType> {
        None
    }

    pub fn get_cell_type_at_cell(
        &self,
        _layer: PathfindLayerEnum,
        _cell_x: i32,
        _cell_y: i32,
    ) -> Option<PathfindCellType> {
        None
    }

}
