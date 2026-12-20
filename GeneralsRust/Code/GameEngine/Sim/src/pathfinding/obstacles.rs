// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// Obstacle annotation: which object owns a cell and whether that obstacle is
// a fence or transparent (C++ PathfindCellInfo obstacleID / m_obstacleIsFence /
// m_obstacleIsTransparent). Ground-layer facts live in one contiguous flat
// vector parallel to the ground grid; elevated layers share a small hash map.

use super::astar::AStarPathfinder;
use super::cell::{CellObstacle, GridCoord, PathfindCellType, PathfindLayerEnum};

impl AStarPathfinder {
    /// Ground facts come from the contiguous flat table; elevated layers
    /// from the sparse map. Off-map/absent entries read as unowned.
    #[inline(always)]
    pub(crate) fn obstacle_entry_at(&self, coord: GridCoord, layer: PathfindLayerEnum) -> CellObstacle {
        if layer == PathfindLayerEnum::Ground {
            if self.in_bounds(coord) {
                return self.ground_obstacles[self.flat_index(coord)];
            }
            return CellObstacle::default();
        }
        self.layer_obstacles
            .get(&Self::obstacle_key(coord, layer))
            .copied()
            .unwrap_or_default()
    }

    #[inline(always)]
    fn set_obstacle_entry_at(
        &mut self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        owner: u32,
        is_fence: bool,
        is_transparent: bool,
    ) {
        let mut flags = CellObstacle::PRESENT;
        if is_fence {
            flags |= CellObstacle::FENCE;
        }
        if is_transparent {
            flags |= CellObstacle::TRANSPARENT;
        }
        let entry = CellObstacle { owner, flags, _pad: [0; 3] };
        let previous = self.obstacle_entry_at(coord, layer);
        let wrote = if layer == PathfindLayerEnum::Ground {
            if self.in_bounds(coord) {
                let idx = self.flat_index(coord);
                self.ground_obstacles[idx] = entry;
                true
            } else {
                false
            }
        } else {
            self.layer_obstacles
                .insert(Self::obstacle_key(coord, layer), entry);
            true
        };
        if wrote {
            if !previous.is_present() {
                self.obstacle_cell_count += 1;
            }
            if entry.is_fence() && !previous.is_fence() {
                self.fence_cell_count += 1;
            } else if !entry.is_fence() && previous.is_fence() {
                self.fence_cell_count -= 1;
            }
        }
    }

    #[inline(always)]
    pub(crate) fn clear_obstacle_entry_at(&mut self, coord: GridCoord, layer: PathfindLayerEnum) {
        let previous = self.obstacle_entry_at(coord, layer);
        if layer == PathfindLayerEnum::Ground {
            if self.in_bounds(coord) {
                let idx = self.flat_index(coord);
                self.ground_obstacles[idx] = CellObstacle::default();
            } else {
                return;
            }
        } else {
            self.layer_obstacles
                .remove(&Self::obstacle_key(coord, layer));
        }
        if previous.is_present() {
            self.obstacle_cell_count -= 1;
        }
        if previous.is_fence() {
            self.fence_cell_count -= 1;
        }
    }

    /// Read all obstacle facts from the same C++ `getCell(layer, x, y)` result.
    /// Missing or impassable elevated cells use the ground cell, including its
    /// identity and transparency; an off-map query has no cell.
    pub fn obstacle_observation_at(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<(PathfindCellType, Option<u32>, bool)> {
        let cell = self.get_cell_on_layer(coord, layer)?;
        let entry = self.obstacle_entry_at(coord, cell.get_layer());
        Some((cell.get_type(), entry.owner(), entry.is_transparent()))
    }

    /// C++ PathfindCell::getObstacleID.
    pub fn get_cell_obstacle_id(&self, coord: GridCoord) -> Option<u32> {
        self.obstacle_entry_at(coord, PathfindLayerEnum::Ground).owner()
    }

    pub fn set_cell_obstacle_id(
        &mut self,
        coord: GridCoord,
        obj_id: u32,
        is_fence: bool,
        is_transparent: bool,
    ) {
        self.set_cell_obstacle_id_on_layer(
            coord,
            PathfindLayerEnum::Ground,
            obj_id,
            is_fence,
            is_transparent,
        );
    }

    pub fn set_cell_obstacle_id_on_layer(
        &mut self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        obj_id: u32,
        is_fence: bool,
        is_transparent: bool,
    ) {
        self.note_zone_dirty();
        if let Some(cell) = self.get_cell_mut_on_layer(coord, layer) {
            cell.set_type(PathfindCellType::Obstacle);
            if Self::is_elevated_layer(layer) {
                cell.set_layer(layer);
            }
        }
        self.set_obstacle_entry_at(coord, layer, obj_id, is_fence, is_transparent);
    }

    /// C++ PathfindCell::isObstacleTransparent.
    pub fn is_obstacle_transparent(&self, coord: GridCoord) -> bool {
        self.obstacle_entry_at(coord, PathfindLayerEnum::Ground).is_transparent()
    }

    pub fn is_obstacle_fence(&self, coord: GridCoord) -> bool {
        self.obstacle_entry_at(coord, PathfindLayerEnum::Ground).is_fence()
    }

    /// Layer-aware fence probe used by crusher passability.
    pub(crate) fn is_obstacle_fence_on_layer(&self, coord: GridCoord, layer: PathfindLayerEnum) -> bool {
        self.obstacle_entry_at(coord, layer).is_fence()
    }

    /// Clear obstacle if it matches obj_id (C++ removeObstacle).
    pub fn clear_cell_obstacle_id(&mut self, coord: GridCoord, obj_id: u32) -> bool {
        self.clear_cell_obstacle_id_on_layer(coord, PathfindLayerEnum::Ground, obj_id)
    }

    /// Clear the resolved cell only when it belongs to this object.
    pub fn clear_cell_obstacle_id_on_layer(
        &mut self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        obj_id: u32,
    ) -> bool {
        let Some(layer) = self.resolved_layer_at(coord, layer) else {
            return false;
        };
        if self.obstacle_entry_at(coord, layer).owner() == Some(obj_id) {
            self.note_zone_dirty();
            self.clear_obstacle_entry_at(coord, layer);
            if let Some(cell) = self.get_cell_mut_on_layer(coord, layer) {
                cell.set_type(PathfindCellType::Clear);
            }
            true
        } else {
            false
        }
    }
}
