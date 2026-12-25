//! Stubbed pathfinder routing methods (signatures preserved for callers).

use super::Pathfinder;
use crate::ai::pathfind_complete::{
    self, PathRequest as ClassicPathRequest, PathResult as ClassicPathResult,
};
use crate::common::{Coord3D, ObjectID};
use crate::locomotor::LocomotorSet;
use crate::object::Object;

impl Pathfinder {
    pub fn patch_path(
        &mut self,
        _from: &Coord3D,
        _original_waypoints: &[Coord3D],
        _original_layers: &[generals_sim::pathfinding::PathfindLayerEnum],
        _surfaces: u32,
        _is_crusher: bool,
        _unit_radius: f32,
        _blocked: bool,
        _obj_id: ObjectID,
    ) -> ClassicPathResult {
        ClassicPathResult::none()
    }

    pub fn get_move_away_from_path(
        &mut self,
        _from: &Coord3D,
        _path_to_avoid: &[Coord3D],
        _path_to_avoid2: Option<&[Coord3D]>,
        _surfaces: u32,
        _is_crusher: bool,
        _unit_radius: f32,
        _other_radius: f32,
    ) -> Option<Coord3D> {
        None
    }

    pub fn move_allies(
        &mut self,
        _obj_id: ObjectID,
        _path_waypoints: &[Coord3D],
        _path_layers: &[generals_sim::pathfinding::PathfindLayerEnum],
        _blocked_by_ally: bool,
        _unit_radius: f32,
    ) -> bool {
        false
    }

    pub fn queue_for_path(&mut self, _object_id: ObjectID) -> bool {
        false
    }

    pub fn find_path(
        &mut self,
        _from: &Coord3D,
        _to: &Coord3D,
        _acceptable_surfaces: u32,
        _is_crusher: bool,
    ) -> Option<Vec<Coord3D>> {
        None
    }

    pub fn get_aircraft_path(
        &self,
        _from: &Coord3D,
        _to: &Coord3D,
        _check_clips: bool,
        _avoid_object: ObjectID,
    ) -> ClassicPathResult {
        ClassicPathResult::none()
    }

    pub fn check_for_possible(
        &self,
        _is_crusher: bool,
        _from_zone: u16,
        _center: bool,
        _surfaces: u32,
        _cell_x: i32,
        _cell_y: i32,
        _layer: generals_sim::pathfinding::PathfindLayerEnum,
        _dest: &mut Coord3D,
        _starting_in_obstacle: bool,
        _terrain_height: impl FnOnce(f32, f32, crate::common::PathfindLayerEnum) -> f32,
    ) -> bool {
        false
    }

    pub fn adjust_target_destination(
        &self,
        _surfaces: u32,
        _is_crusher: bool,
        _unit_radius: f32,
        _dest: &mut Coord3D,
        _in_range: impl Fn(&Coord3D) -> bool,
    ) -> bool {
        false
    }

    pub fn adjust_to_landing_destination(&self, _obj: &Object, _dest: &mut Coord3D) -> bool {
        false
    }

    pub fn find_group_ground_path(
        &mut self,
        _from: &Coord3D,
        _to: &Coord3D,
        _diameter_cells: i32,
    ) -> Option<Vec<Coord3D>> {
        None
    }

    pub fn move_allies_away_from_destination(
        &self,
        _obj: &Object,
        _destination: &Coord3D,
    ) -> Vec<ObjectID> {
        Vec::new()
    }

    pub fn tighten_path(
        &self,
        _obj: &Object,
        _locomotor_set: &LocomotorSet,
        _from: &mut Coord3D,
        _to: &Coord3D,
    ) {
    }

    pub fn path_destination(
        &self,
        _dest: &mut Coord3D,
        _group_dest: &Coord3D,
        _surfaces: u32,
        _is_crusher: bool,
        _unit_radius: f32,
        _is_human: bool,
    ) -> bool {
        false
    }
}
