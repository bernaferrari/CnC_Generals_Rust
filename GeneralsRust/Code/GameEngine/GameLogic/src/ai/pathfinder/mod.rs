//! Stubbed classic `Pathfinder` facade (signatures preserved for callers).

mod occupancy;
mod queries;
mod routing;

pub(crate) use occupancy::object_footprint_positions_with_height;

use std::sync::{Arc, RwLock};

use super::pathfind_complete::{self, PathfindingSystem as ClassicPathfindingSystem};
use super::{AiError, Coord3D, ICoord2D};
use crate::common::ObjectID;
use crate::object::Object;
use crate::terrain::TerrainLogic;

#[derive(Debug)]
pub struct Pathfinder {
    pub(super) inner: ClassicPathfindingSystem,
}

impl Pathfinder {
    pub fn world_to_grid(&self, _world_pos: &Coord3D) -> ICoord2D {
        ICoord2D::new(0, 0)
    }

    pub fn grid_to_world(&self, _grid_pos: &ICoord2D) -> Coord3D {
        Coord3D::new(0.0, 0.0, 0.0)
    }

    pub fn new() -> Self {
        Self {
            inner: ClassicPathfindingSystem::new(0, 0),
        }
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn reset_with_size(&mut self, width: usize, height: usize) {
        self.inner = ClassicPathfindingSystem::new(width, height);
    }

    pub fn rebuild_from_terrain(&mut self, _terrain: &TerrainLogic) {}

    pub(crate) fn add_terrain_bridge(
        &mut self,
        _bridge: &crate::terrain::Bridge,
        _terrain: &TerrainLogic,
    ) -> crate::path::PathfindLayerEnum {
        crate::path::PathfindLayerEnum::Invalid
    }

    pub(crate) fn change_terrain_bridge_state(
        &mut self,
        _bridge: &crate::terrain::Bridge,
        _terrain: &TerrainLogic,
        _repaired: bool,
    ) {
    }

    pub fn add_bridge(
        &mut self,
        _bounds: (pathfind_complete::GridCoord, pathfind_complete::GridCoord),
    ) -> crate::path::PathfindLayerEnum {
        crate::path::PathfindLayerEnum::Invalid
    }

    pub(crate) fn pathfinding_system(&self) -> &pathfind_complete::PathfindingSystem {
        &self.inner
    }

    pub fn process_pathfind_queue(&mut self) -> Result<(), AiError> {
        Ok(())
    }

    pub fn is_point_on_wall(&self, _pos: &Coord3D) -> bool {
        false
    }

    pub fn add_wall_piece(&mut self, _wall_piece_id: ObjectID) {}

    pub fn remove_wall_piece(&mut self, _wall_piece_id: ObjectID) {}

    pub fn set_debug_path_position(&mut self, _position: Coord3D) {}

    pub fn is_map_ready(&self) -> bool {
        false
    }
}
