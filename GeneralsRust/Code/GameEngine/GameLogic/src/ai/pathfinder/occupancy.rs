//! Stubbed pathfinder occupancy methods (signatures preserved for callers).

use generals_sim::pathfinding::{GridCoord, PathfindCellType, PathfindLayerEnum};

use super::Pathfinder;
use crate::common::{Coord3D, ICoord2D, ObjectID};
use crate::object::Object;

pub(crate) fn object_footprint_positions_with_height(
    _obj: &Object,
    _height: impl FnMut(f32, f32) -> f32,
) -> Option<Vec<Coord3D>> {
    None
}

impl Pathfinder {
    pub fn set_cell_type_at(&mut self, _pos: &Coord3D, _cell_type: PathfindCellType) {}

    pub fn set_cell_type_at_layer(
        &mut self,
        _pos: &Coord3D,
        _layer: crate::path::PathfindLayerEnum,
        _cell_type: PathfindCellType,
    ) {
    }

    pub fn update_pos_cells(
        &mut self,
        _cell: GridCoord,
        _unit_id: ObjectID,
        _layer: PathfindLayerEnum,
        _radius: i32,
        _center_in_cell: bool,
        _interacts_with_bridge_end: bool,
    ) {
    }

    pub fn remove_pos_cells(
        &mut self,
        _unit_id: ObjectID,
        _radius: i32,
        _center_in_cell: bool,
        _layer: PathfindLayerEnum,
    ) {
    }

    pub fn remove_object_from_pathfind_map(&mut self, _obj: &Object) -> Result<(), String> {
        Ok(())
    }

    pub fn add_object_to_pathfind_map(&mut self, _obj: &Object) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn refresh_completed_object_footprint(
        &mut self,
        _obj: &Object,
    ) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn remove_object_from_map_at_positions(&mut self, _positions: &[Coord3D]) {}

    pub fn create_wall_from_object(&mut self, _obj: &Object) {}

    pub fn remove_wall_from_object(&mut self, _obj: &Object) {}
}
