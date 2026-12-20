//! Stubbed pathfinder query methods (signatures preserved for callers).

use std::collections::HashSet;

use generals_sim::pathfinding::{GridCoord, PathfindCellType, PathfindLayerEnum};

use super::Pathfinder;
use crate::ai::pathfind_complete;
use crate::common::{Coord3D, ICoord2D, INVALID_ID, ObjectID};
use crate::locomotor::{Locomotor, LocomotorSet};
use crate::object::Object;

impl Pathfinder {
    pub fn update_layer_for_object(
        &self,
        desired_layer: PathfindLayerEnum,
        _interacts_with_bridge_layer: bool,
    ) -> PathfindLayerEnum {
        desired_layer
    }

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

    pub fn client_safe_quick_does_path_exist_with_ignore(
        &self,
        _locomotor_set: &LocomotorSet,
        _from: &Coord3D,
        _to: &Coord3D,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub fn client_safe_quick_does_path_exist_for_ui(
        &self,
        _locomotor_set: &LocomotorSet,
        _from: &Coord3D,
        _to: &Coord3D,
    ) -> bool {
        false
    }

    pub fn slow_does_path_exist(
        &mut self,
        _obj: &Object,
        _from: &Coord3D,
        _to: &Coord3D,
        _ignore_object: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub fn is_line_passable_for_surfaces(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: u32,
        _ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        false
    }

    pub(crate) fn is_line_passable_on_layer_with_cells(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _surfaces: u32,
        _layer: PathfindLayerEnum,
        _cells: Option<&HashSet<GridCoord>>,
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

    pub(in crate::ai) fn object_slaver_id(_obj: &Object) -> ObjectID {
        INVALID_ID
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

    pub fn is_attack_view_blocked_by_obstacle_ids(
        &self,
        _attacker_id: ObjectID,
        _attacker_pos: &Coord3D,
        _victim_id: Option<ObjectID>,
        _victim_pos: &Coord3D,
    ) -> bool {
        false
    }

    pub(crate) fn valid_movement_terrain_for_locomotor(
        &self,
        _layer: PathfindLayerEnum,
        _locomotor: &Locomotor,
        _position: &Coord3D,
    ) -> bool {
        false
    }

    pub fn valid_movement_terrain(
        &self,
        _layer: PathfindLayerEnum,
        _locomotor_set: &LocomotorSet,
        _pos: &Coord3D,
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

    pub fn snap_position_for_object(&self, _obj: &Object, _pos: &mut Coord3D) {}

    pub fn snap_position(&self, pos: &Coord3D) -> Coord3D {
        *pos
    }

    pub fn snap_position_for_radius(&self, pos: &Coord3D, _unit_radius: f32) -> Coord3D {
        *pos
    }

    pub fn goal_position_for_unit(
        &self,
        _unit_id: ObjectID,
        _unit_radius: f32,
        _out: &mut Coord3D,
    ) -> bool {
        false
    }

    pub(crate) fn goal_position_for_cell_with_observations(
        &self,
        _cell: ICoord2D,
        _unit_radius: f32,
        _out: &mut Coord3D,
        _observations: &pathfind_complete::PathfindObservations<'_>,
    ) -> bool {
        false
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

    pub fn is_unpinched_cliff_at_layer(&self, _pos: &Coord3D, _layer: PathfindLayerEnum) -> bool {
        false
    }

    pub fn get_cell_type_at_cell(
        &self,
        _layer: PathfindLayerEnum,
        _cell_x: i32,
        _cell_y: i32,
    ) -> Option<PathfindCellType> {
        None
    }

    pub fn is_line_clear_between(&self, _from: &Coord3D, _to: &Coord3D) -> bool {
        false
    }
}
