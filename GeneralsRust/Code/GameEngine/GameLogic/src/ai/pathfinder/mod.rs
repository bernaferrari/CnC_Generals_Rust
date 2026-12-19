//! Classic `Pathfinder` facade over `pathfind_complete::PathfindingSystem`.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp`.

mod occupancy;
mod queries;
mod routing;

pub(crate) use occupancy::{object_footprint_positions, object_footprint_positions_with_height};

use std::sync::{Arc, RwLock};

use generals_sim::pathfinding::PathfindCellType;

use super::pathfind_complete::{
    self, PATHFIND_CELLS_PER_FRAME, PathfindingSystem as ClassicPathfindingSystem,
};
use super::{AiError, Coord3D, ICoord2D};
use crate::common::{INVALID_ID, ObjectID};
use crate::object::Object;
use crate::terrain::TerrainLogic;

#[derive(Debug)]
pub struct Pathfinder {
    pub(super) inner: ClassicPathfindingSystem,
}

impl Pathfinder {
    pub fn world_to_grid(&self, world_pos: &Coord3D) -> ICoord2D {
        let cell_size = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        ICoord2D::new(
            (world_pos.x / cell_size).floor() as i32,
            (world_pos.y / cell_size).floor() as i32,
        )
    }

    pub fn grid_to_world(&self, grid_pos: &ICoord2D) -> Coord3D {
        let cell_size = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        let x = (grid_pos.x as f32 + 0.5) * cell_size;
        let y = (grid_pos.y as f32 + 0.5) * cell_size;
        let z = crate::helpers::TheTerrainLogic::get()
            .map(|t| t.get_layer_height(x, y, crate::common::PathfindLayerEnum::Ground))
            .unwrap_or(0.0);
        Coord3D::new(x, y, z)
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

    #[cfg(test)]
    pub(crate) fn mark_current_map_ready(&mut self) {
        self.inner.new_map_from_classified_cells();
    }

    pub fn rebuild_from_terrain(&mut self, terrain: &TerrainLogic) {
        self.rebuild_terrain_cells(terrain);
        self.inner.new_map_from_classified_cells();
    }

    /// AIPathfind.cpp:4565-4573 classifies terrain, then loaded objects in
    /// the GameLogic list order, before publishing a ready map.
    pub(crate) fn rebuild_from_terrain_after_load<'a>(
        &mut self,
        terrain: &TerrainLogic,
        objects: impl Iterator<Item = &'a Arc<RwLock<Object>>>,
        lookup: impl FnMut(
            ObjectID,
        ) -> Result<
            Option<crate::path::pathfind_layer_classify::WallFootprint>,
            String,
        >,
    ) -> Result<(), String> {
        let shapes = self.resolve_wall_shapes(lookup)?;
        let wall_pieces = std::mem::take(&mut self.inner.wall_pieces);
        self.rebuild_terrain_cells(terrain);
        self.inner.wall_pieces = wall_pieces;
        self.inner.allocate_wall_cells(&shapes);
        for object in objects {
            let mut object = object
                .write()
                .map_err(|error| format!("loaded pathfinding object: {error}"))?;
            self.add_object_to_pathfind_map(&object)?;
            object.mark_classified_pathfinding_footprint();
        }
        self.inner.new_map_from_classified_cells();
        Ok(())
    }

    fn rebuild_terrain_cells(&mut self, terrain: &TerrainLogic) {
        let extent = terrain.get_maximum_pathfind_extent();
        let cell_size = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        let width = (extent.hi.x / cell_size).ceil().max(1.0) as usize;
        let height = (extent.hi.y / cell_size).ceil().max(1.0) as usize;
        let lo_x = (extent.lo.x / cell_size).floor() as i32;
        let lo_y = (extent.lo.y / cell_size).floor() as i32;
        let mut hi_x = (extent.hi.x / cell_size).floor() as i32 - 1;
        let mut hi_y = (extent.hi.y / cell_size).floor() as i32 - 1;
        if hi_x < lo_x {
            hi_x = lo_x;
        }
        if hi_y < lo_y {
            hi_y = lo_y;
        }

        if self.inner.width() != width || self.inner.height() != height {
            // C++ newMap allocates the current layers with the ground grid.
            // Bridge definitions may already exist before the first allocation.
            let bridges = std::mem::take(&mut self.inner.bridges);
            self.reset_with_size(width, height);
            self.inner.bridges = bridges;
        }

        for y in 0..height {
            for x in 0..width {
                let in_bounds = (x as i32) >= lo_x
                    && (x as i32) <= hi_x
                    && (y as i32) >= lo_y
                    && (y as i32) <= hi_y;
                let cell = pathfind_complete::GridCoord::new(x as i32, y as i32);
                self.inner.pathfinder.set_pinched(cell, false);
                if in_bounds
                    && self.inner.pathfinder.get_cell_type(cell) == Some(PathfindCellType::Obstacle)
                {
                    continue;
                }
                let cell_type = if !in_bounds {
                    PathfindCellType::Impassable
                } else {
                    let left = x as f32 * cell_size;
                    let top = y as f32 * cell_size;
                    let right = left + cell_size;
                    let bottom = top + cell_size;
                    let mut kind = if terrain.is_cliff_cell(left, top) {
                        PathfindCellType::Cliff
                    } else {
                        PathfindCellType::Clear
                    };
                    if terrain.is_underwater(left, top, None, None)
                        || terrain.is_underwater(left, bottom, None, None)
                        || terrain.is_underwater(right, bottom, None, None)
                        || terrain.is_underwater(right, top, None, None)
                    {
                        kind = PathfindCellType::Water;
                    }
                    kind
                };

                self.inner.pathfinder.set_cell_type(cell, cell_type);
            }
        }
        self.inner.expand_cliff_cells_like_cpp();
        self.inner.classify_terrain_bridges(terrain);
    }

    fn bridge_layer_from_pathfinder_id(layer_id: u32) -> crate::path::PathfindLayerEnum {
        // C++ PathfindLayerEnum identity: 0 Invalid, 1 Ground, 2..=14 spans, 15 Wall.
        crate::path::PathfindLayerEnum::from_u32(layer_id)
    }

    fn pathfinder_id_from_bridge_layer(layer: crate::path::PathfindLayerEnum) -> Option<u32> {
        let id = layer as u32;
        (2..=14).contains(&id).then_some(id)
    }

    pub(crate) fn add_terrain_bridge(
        &mut self,
        bridge: &crate::terrain::Bridge,
        terrain: &TerrainLogic,
    ) -> crate::path::PathfindLayerEnum {
        Self::bridge_layer_from_pathfinder_id(self.inner.add_terrain_bridge(bridge, terrain))
    }

    pub(crate) fn change_terrain_bridge_state(
        &mut self,
        bridge: &crate::terrain::Bridge,
        terrain: &TerrainLogic,
        repaired: bool,
    ) {
        if let Some(id) = Self::pathfinder_id_from_bridge_layer(bridge.get_layer()) {
            self.inner
                .set_terrain_bridge_destroyed(id, !repaired, bridge, terrain);
        }
    }

    /// Register a bridge with the pathfinder and return the assigned terrain layer.
    ///
    /// C++ parity: `Pathfinder::addBridge()` returns the dynamic bridge layer used by
    /// `TerrainLogic::addBridgeToLogic()` / `addLandmarkBridgeToLogic()`.
    pub fn add_bridge(
        &mut self,
        bounds: (pathfind_complete::GridCoord, pathfind_complete::GridCoord),
    ) -> crate::path::PathfindLayerEnum {
        self.add_bridge_ex(bounds, INVALID_ID, bounds.0, bounds.1)
    }

    pub fn add_bridge_ex(
        &mut self,
        bounds: (pathfind_complete::GridCoord, pathfind_complete::GridCoord),
        bridge_object_id: ObjectID,
        start_cell: pathfind_complete::GridCoord,
        end_cell: pathfind_complete::GridCoord,
    ) -> crate::path::PathfindLayerEnum {
        let layer_id = self
            .inner
            .add_bridge_ex(bounds, bridge_object_id, start_cell, end_cell);
        Self::bridge_layer_from_pathfinder_id(layer_id)
    }

    /// Mirror C++ `Pathfinder::changeBridgeState(layer, repaired)`.
    pub fn change_bridge_state(&mut self, layer: crate::path::PathfindLayerEnum, repaired: bool) {
        let Some(layer_id) = Self::pathfinder_id_from_bridge_layer(layer) else {
            return;
        };
        self.inner.set_bridge_destroyed(layer_id, !repaired);
    }

    pub(crate) fn bind_restored_bridge(
        &mut self,
        layer: crate::path::PathfindLayerEnum,
        id: ObjectID,
    ) -> bool {
        Self::pathfinder_id_from_bridge_layer(layer)
            .is_some_and(|layer_id| self.inner.bind_restored_bridge(layer_id, id))
    }

    /// Inspect whether a registered bridge is currently destroyed.
    pub fn bridge_is_destroyed(&self, layer: crate::path::PathfindLayerEnum) -> Option<bool> {
        let layer_id = Self::pathfinder_id_from_bridge_layer(layer)?;
        self.inner
            .bridge_by_layer_id(layer_id)
            .map(|bridge| bridge.destroyed)
    }

    pub(crate) fn pathfinding_system_mut(&mut self) -> &mut pathfind_complete::PathfindingSystem {
        &mut self.inner
    }

    pub(crate) fn pathfinding_system(&self) -> &pathfind_complete::PathfindingSystem {
        &self.inner
    }

    pub fn process_pathfind_queue(&mut self) -> Result<(), AiError> {
        self.inner
            .process_queue_with_ai(PATHFIND_CELLS_PER_FRAME, |ai, pathfinder| {
                ai.do_pathfind_with_pathfinder(pathfinder);
            });
        Ok(())
    }

    /// C++ `Pathfinder::isPointOnWall`.
    pub fn is_point_on_wall(&self, pos: &Coord3D) -> bool {
        self.inner.is_point_on_wall(pos)
    }

    /// C++ `Pathfinder::addWallPiece`.
    pub fn add_wall_piece(&mut self, wall_piece_id: ObjectID) {
        self.inner.add_wall_piece(wall_piece_id);
    }

    /// C++ `Pathfinder::removeWallPiece`.
    pub fn remove_wall_piece(&mut self, wall_piece_id: ObjectID) {
        self.inner.remove_wall_piece(wall_piece_id);
    }

    #[cfg(test)]
    pub(crate) fn wall_piece_count(&self) -> usize {
        self.inner.wall_piece_count()
    }

    /// Reclassify an existing Wall allocation from the driving world's lookup.
    /// A detached last piece leaves impassable cells in that same allocation.
    pub(crate) fn reclassify_allocated_wall_with_lookup(
        &mut self,
        lookup: impl FnMut(
            ObjectID,
        ) -> Result<
            Option<crate::path::pathfind_layer_classify::WallFootprint>,
            String,
        >,
    ) -> Result<(), String> {
        if self.inner.wall_extent.is_some() {
            let shapes = self.resolve_wall_shapes(lookup)?;
            self.inner.classify_allocated_wall_cells(&shapes);
        }
        Ok(())
    }

    fn resolve_wall_shapes(
        &self,
        mut lookup: impl FnMut(
            ObjectID,
        ) -> Result<
            Option<crate::path::pathfind_layer_classify::WallFootprint>,
            String,
        >,
    ) -> Result<Vec<crate::path::pathfind_layer_classify::WallFootprint>, String> {
        let mut shapes = Vec::with_capacity(self.inner.wall_pieces.len());
        for &id in &self.inner.wall_pieces {
            if id != INVALID_ID
                && let Some(shape) = lookup(id)?
            {
                shapes.push(shape);
            }
        }
        Ok(shapes)
    }

    /// C++ `Pathfinder::cleanOpenAndClosedLists`.
    pub fn clean_open_and_closed_lists(&mut self) {
        self.inner.clean_open_and_closed_lists();
    }

    /// C++ `Pathfinder::crc`.
    pub fn crc_pathfinder(&self, crc: &mut game_engine::common::crc::WordCrc) {
        self.inner.crc(crc);
    }

    /// C++ `Pathfinder::forceMapRecalculation`.
    pub fn force_map_recalculation(&mut self) {
        self.inner.force_map_recalculation();
    }

    /// C++ `Pathfinder::setDebugPathPosition` on its owned classic system.
    pub fn set_debug_path_position(&mut self, position: Coord3D) {
        self.inner.set_debug_path_position(position);
    }

    /// C++ `Pathfinder::setDebugPath`.
    pub fn set_debug_path(&mut self, path: Option<pathfind_complete::PathResult>) {
        self.inner.set_debug_path(path);
    }

    pub fn is_map_ready(&self) -> bool {
        self.inner.is_map_ready()
    }
}
