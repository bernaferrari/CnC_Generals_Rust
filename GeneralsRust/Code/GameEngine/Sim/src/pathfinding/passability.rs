// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// Passability and movement cost: C++ validMovementPosition(),
// validLocomotorSurfacesForCellType() and PathfindCell::costSoFar().

use std::collections::HashSet;

use super::astar::AStarPathfinder;
use super::cell::{
    COST_DIAGONAL, COST_ORTHOGONAL, CellFlags, GridCoord, PathfindCell, PathfindCellType,
    PathfindLayerEnum, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Obstacle {
    Normal,
    Ignored,
    CrushableFence,
}

/// Resolve obstacle ownership once for both admission and step cost.
pub(super) struct TerrainStep {
    kind: PathfindCellType,
    pinched: bool,
    obstacle: Obstacle,
    surfaces: u32,
}

impl TerrainStep {
    #[inline]
    pub(super) fn passable(&self) -> bool {
        self.obstacle != Obstacle::Normal
            || AStarPathfinder::valid_locomotor_surfaces_for_cell_type(self.kind) & self.surfaces
                != 0
    }

    /// Base cost, including turn and pinch penalties (AIPathfind.cpp:1691-1720).
    #[inline]
    pub(super) fn cost(&self, prev_dir: Option<(i32, i32)>, curr_dir: (i32, i32)) -> Option<u32> {
        let is_diagonal = curr_dir.0 != 0 && curr_dir.1 != 0;
        let mut cost = if is_diagonal {
            COST_DIAGONAL
        } else {
            COST_ORTHOGONAL
        };

        // C++ costSoFar charges the same base step for clear, water and rubble;
        // examineNeighboringCells adds the cliff and obstacle surcharges.
        match self.kind {
            PathfindCellType::Clear | PathfindCellType::Water | PathfindCellType::Rubble => {}
            PathfindCellType::Cliff => {
                // Base cliff surcharge applied when height unavailable; the search
                // adjusts via ground_height when |dz| is known (C++ AIPathfind.cpp:6263-6276).
                cost += 7 * COST_DIAGONAL;
            }
            PathfindCellType::Obstacle => match self.obstacle {
                Obstacle::Ignored => {}
                Obstacle::Normal if self.surfaces & SURFACE_AIR == 0 => return None,
                _ => cost += 100 * COST_ORTHOGONAL,
            },
            PathfindCellType::BridgeImpassable | PathfindCellType::Impassable => {
                if self.surfaces & SURFACE_AIR == 0 {
                    return None;
                }
            }
        }

        // Apply pinched cell penalty (AIPathfind.cpp:1701-1703)
        // C++ adds COST_DIAGONAL (14) for pinched cells
        if self.pinched {
            cost += COST_DIAGONAL;
        }

        if let Some(previous) = prev_dir
            && previous != curr_dir
        {
            let dot = previous.0 * curr_dir.0 + previous.1 * curr_dir.1;
            cost += match dot.cmp(&0) {
                std::cmp::Ordering::Greater => 4,
                std::cmp::Ordering::Equal => 8,
                std::cmp::Ordering::Less => 16,
            };
        }
        Some(cost)
    }
}

impl AStarPathfinder {
    #[inline]
    pub(super) fn terrain_step(
        &self,
        coord: GridCoord,
        cell: &PathfindCell,
        surfaces: u32,
        is_crusher: bool,
        ignore: Option<&HashSet<GridCoord>>,
    ) -> TerrainStep {
        let kind = cell.get_type();
        let obstacle = if kind != PathfindCellType::Obstacle {
            Obstacle::Normal
        } else if ignore.is_some_and(|cells| cells.contains(&coord)) {
            Obstacle::Ignored
        } else if is_crusher
            && self.fence_cell_count != 0
            && self.is_obstacle_fence_on_layer(coord, cell.get_layer())
        {
            Obstacle::CrushableFence
        } else {
            Obstacle::Normal
        };
        TerrainStep {
            kind,
            pinched: cell.is_pinched(),
            obstacle,
            surfaces,
        }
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
        let Some(cell) = self.get_cell_on_layer(coord, layer) else {
            return false;
        };

        self.terrain_step(coord, cell, surfaces, is_crusher, ignore_cells)
            .passable()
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
}
