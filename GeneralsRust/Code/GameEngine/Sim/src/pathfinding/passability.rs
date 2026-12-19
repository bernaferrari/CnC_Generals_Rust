// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// Passability and movement cost: C++ validMovementPosition(),
// validLocomotorSurfacesForCellType() and PathfindCell::costSoFar().

#[cfg(test)]
use std::collections::HashMap;
use std::collections::HashSet;

use super::astar::AStarPathfinder;
use super::cell::{
    COST_DIAGONAL, COST_ORTHOGONAL, CellFlags, GridCoord, PathfindCellType, PathfindLayerEnum,
    SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER,
};
#[cfg(test)]
use super::open_set::SearchKey;

// Common/GameType.h: INVALID_ID is zero.
const INVALID_OBSTACLE_ID: u32 = 0;

/// Distinguish explicit coordinate exclusions from C++ obstacle identity.
#[derive(Clone, Copy)]
pub(crate) enum ObstacleIgnore<'a> {
    Cells(Option<&'a HashSet<GridCoord>>),
    Owner(Option<u32>),
}

impl AStarPathfinder {
    /// Fast path when the caller already holds the resolved cell from `get_cell_on_layer`.
    /// Avoids redundant cell lookups and skips `obstacle_transparent` / unused `obstacle_owners`.
    #[inline]
    pub(super) fn is_ignored_obstacle_resolved(
        &self,
        coord: GridCoord,
        resolved_layer: PathfindLayerEnum,
        cell_type: PathfindCellType,
        ignore: ObstacleIgnore<'_>,
    ) -> bool {
        if cell_type != PathfindCellType::Obstacle {
            return false;
        }
        match ignore {
            ObstacleIgnore::Cells(Some(cells)) => cells.contains(&coord),
            ObstacleIgnore::Cells(None) => false,
            ObstacleIgnore::Owner(Some(id)) if id != INVALID_OBSTACLE_ID => {
                self.obstacle_owners
                    .get(&Self::obstacle_key(coord, resolved_layer))
                    .copied()
                    == Some(id)
            }
            ObstacleIgnore::Owner(_) => false,
        }
    }

    #[inline]
    pub(super) fn is_cell_passable_resolved(
        cell_type: PathfindCellType,
        surfaces: u32,
        is_ignored: bool,
        crusher_fence: bool,
    ) -> bool {
        if is_ignored || (cell_type == PathfindCellType::Obstacle && crusher_fence) {
            return true;
        }
        (Self::valid_locomotor_surfaces_for_cell_type(cell_type) & surfaces) != 0
    }

    /// Resolved single-step cost (C++ `PathfindCell::costSoFar`), given pre-fetched
    /// cell facts so the 8-neighbor loop never repeats cell or obstacle hash lookups.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolved_step_cost(
        cell_type: PathfindCellType,
        pinched: bool,
        is_diagonal: bool,
        surfaces: u32,
        is_ignored: bool,
        crusher_fence: bool,
        prev_dir: Option<(i32, i32)>,
        curr_dir: (i32, i32),
    ) -> u32 {
        let mut cost = if is_diagonal {
            COST_DIAGONAL
        } else {
            COST_ORTHOGONAL
        };

        // C++ costSoFar charges the same base step for clear, water and rubble;
        // examineNeighboringCells adds the cliff and obstacle surcharges.
        match cell_type {
            PathfindCellType::Clear | PathfindCellType::Water | PathfindCellType::Rubble => {}
            PathfindCellType::Cliff => {
                // Base cliff surcharge applied when height unavailable; find_path_ex2
                // adjusts via ground_height when |dz| is known (C++ AIPathfind.cpp:6263-6276).
                cost += 7 * COST_DIAGONAL;
            }
            PathfindCellType::Obstacle => {
                if is_ignored {
                    // Treat ignored obstacles as clear.
                } else if crusher_fence || (surfaces & SURFACE_AIR) != 0 {
                    // C++ examineNeighboringCells: CELL_OBSTACLE += 100*COST_ORTHOGONAL
                    // for crushers through fences and AIR over solid buildings.
                    cost += 100 * COST_ORTHOGONAL;
                } else {
                    return u32::MAX; // Impassable solid building
                }
            }
            PathfindCellType::BridgeImpassable | PathfindCellType::Impassable => {
                // C++ validLocomotorSurfacesForCellType: AIR only.
                if (surfaces & SURFACE_AIR) == 0 {
                    return u32::MAX;
                }
            }
        }

        // Apply pinched cell penalty (AIPathfind.cpp:1701-1703)
        // C++ adds COST_DIAGONAL (14) for pinched cells
        if pinched {
            cost += COST_DIAGONAL;
        }

        // Apply turn cost penalty (AIPathfind.cpp:1705-1720)
        // This adds extra cost for turns in the path
        if let Some((prev_dir_x, prev_dir_y)) = prev_dir {
            let (curr_dir_x, curr_dir_y) = curr_dir;
            // If direction changed, add turn cost
            if prev_dir_x != curr_dir_x || prev_dir_y != curr_dir_y {
                // Dot product determines turn angle
                let dot = prev_dir_x * curr_dir_x + prev_dir_y * curr_dir_y;
                if dot > 0 {
                    cost += 4; // 45 degree turn
                } else if dot == 0 {
                    cost += 8; // 90 degree turn
                } else {
                    cost += 16; // 135 degree turn
                }
            }
        }

        cost
    }

    #[inline]
    pub(super) fn ignore_is_active(&self, ignore: ObstacleIgnore<'_>) -> bool {
        match ignore {
            ObstacleIgnore::Cells(Some(cells)) => !cells.is_empty(),
            ObstacleIgnore::Owner(Some(id)) => {
                id != INVALID_OBSTACLE_ID && !self.obstacle_owners.is_empty()
            }
            _ => false,
        }
    }

    #[inline]
    pub(super) fn has_crusher_fence(&self, is_crusher: bool) -> bool {
        is_crusher && !self.obstacle_fence.is_empty()
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn is_passable_resolved(
        &self,
        coord: GridCoord,
        cell_type: PathfindCellType,
        resolved_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        ignore: ObstacleIgnore<'_>,
        has_ignore: bool,
        can_crush_fence: bool,
    ) -> bool {
        if cell_type == PathfindCellType::Obstacle {
            if has_ignore && self.is_ignored_obstacle_resolved(coord, resolved_layer, cell_type, ignore)
            {
                return true;
            }
            if can_crush_fence && self.crusher_may_cross_obstacle(coord, resolved_layer, is_crusher)
            {
                return true;
            }
        }
        (Self::valid_locomotor_surfaces_for_cell_type(cell_type) & surfaces) != 0
    }

    /// C++ `Pathfinder::validLocomotorSurfacesForCellType` (AIPathfind.cpp:4734-4758).
    ///
    /// OBSTACLE / IMPASSABLE / BRIDGE_IMPASSABLE are AIR-only; every other type
    /// includes AIR as well so aircraft can overfly terrain.
    #[inline]
    pub fn valid_locomotor_surfaces_for_cell_type(cell_type: PathfindCellType) -> u32 {
        match cell_type {
            PathfindCellType::Obstacle
            | PathfindCellType::Impassable
            | PathfindCellType::BridgeImpassable => SURFACE_AIR,
            PathfindCellType::Clear => SURFACE_GROUND | SURFACE_AIR,
            PathfindCellType::Water => SURFACE_WATER | SURFACE_AIR,
            PathfindCellType::Rubble => SURFACE_RUBBLE | SURFACE_AIR,
            PathfindCellType::Cliff => SURFACE_CLIFF | SURFACE_AIR,
        }
    }

    /// Check if a cell is passable for the given movement type
    /// Matches C++ validMovementPosition() logic
    pub fn is_passable(&self, coord: GridCoord, surfaces: u32, is_crusher: bool) -> bool {
        self.is_passable_on_layer(coord, PathfindLayerEnum::Ground, surfaces, is_crusher)
    }

    pub fn is_passable_with_ignore(
        &self,
        coord: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
    ) -> bool {
        self.is_passable_on_layer_with_ignore(
            coord,
            PathfindLayerEnum::Ground,
            surfaces,
            is_crusher,
            ignore_cells,
        )
    }

    /// Layered passability — C++ `validMovementPosition(..., layer, ...)`.
    pub fn is_passable_on_layer(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        self.is_passable_on_layer_with_ignore(coord, layer, surfaces, is_crusher, None)
    }

    pub fn is_passable_on_layer_with_ignore(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
    ) -> bool {
        self.is_passable_on_layer_with_policy(
            coord,
            layer,
            surfaces,
            is_crusher,
            ObstacleIgnore::Cells(ignore_cells),
        )
    }

    pub(crate) fn is_passable_on_layer_with_policy(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        ignore: ObstacleIgnore<'_>,
    ) -> bool {
        let Some(cell) = self.get_cell_on_layer(coord, layer) else {
            return false;
        };
        let has_ignore = self.ignore_is_active(ignore);
        let can_crush_fence = self.has_crusher_fence(is_crusher);
        // Note: Pinched cells are passable but have higher cost in resolved_step_cost.
        // This matches C++ behavior where pinched cells add COST_DIAGONAL but are not blocked.
        self.is_passable_resolved(
            coord,
            cell.get_type(),
            cell.get_layer(),
            surfaces,
            is_crusher,
            ignore,
            has_ignore,
            can_crush_fence,
        )
    }

    pub fn is_impassable_cell(&self, coord: GridCoord) -> bool {
        let Some(cell) = self.get_cell(coord) else {
            return true;
        };
        cell.is_impassable()
    }

    /// Calculate movement cost between adjacent cells
    /// Matches C++ PathfindCell::costSoFar() at AIPathfind.cpp:1691-1711
    #[cfg(test)]
    pub(crate) fn movement_cost_with_ignore(
        &self,
        from: GridCoord,
        to: GridCoord,
        from_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        came_from: &HashMap<SearchKey, SearchKey>,
    ) -> u32 {
        let Some(to_cell) = self.get_cell_on_layer(to, from_layer) else {
            return u32::MAX;
        };
        let cell_type = to_cell.get_type();
        let resolved_layer = to_cell.get_layer();
        let ignore = ObstacleIgnore::Cells(ignore_cells);
        let is_ignored = self.ignore_is_active(ignore)
            && self.is_ignored_obstacle_resolved(to, resolved_layer, cell_type, ignore);
        let crusher_fence = cell_type == PathfindCellType::Obstacle
            && !is_ignored
            && self.has_crusher_fence(is_crusher)
            && self.crusher_may_cross_obstacle(to, resolved_layer, is_crusher);
        let prev_dir = came_from
            .get(&(from, from_layer))
            .map(|parent| (from.x - parent.0.x, from.y - parent.0.y));
        Self::resolved_step_cost(
            cell_type,
            to_cell.is_pinched(),
            from.is_diagonal(&to),
            surfaces,
            is_ignored,
            crusher_fence,
            prev_dir,
            (to.x - from.x, to.y - from.y),
        )
    }

    /// C++ UNIT_PRESENT_FIXED / UNIT_GOAL occupancy surcharge.
    pub(crate) fn cell_occupancy_cost(&self, cell: GridCoord, layer: PathfindLayerEnum) -> u32 {
        let Some(c) = self.get_cell_on_layer(cell, layer) else {
            return 0;
        };
        match c.get_flags() {
            CellFlags::UnitPresentFixed | CellFlags::UnitGoal => 3 * COST_DIAGONAL,
            CellFlags::UnitPresentMoving | CellFlags::UnitGoalOtherMoving => COST_DIAGONAL,
            CellFlags::NoUnits => 0,
        }
    }

    /// C++ `isCrusher && toCell->isObstacleFence()` in validMovementPosition.
    #[inline]
    pub(super) fn crusher_may_cross_obstacle(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
        is_crusher: bool,
    ) -> bool {
        is_crusher
            && self
                .obstacle_fence
                .contains(&Self::obstacle_key(coord, layer))
    }
}
