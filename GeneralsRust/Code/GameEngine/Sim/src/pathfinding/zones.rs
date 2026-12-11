// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// Zone manager state: the coarse ZONE_BLOCK_SIZE passable-block store
// (C++ PathfindZoneManager).

use super::astar::AStarPathfinder;
use super::cell::GridCoord;

impl AStarPathfinder {
    /// Stamp obstacle object id / fence flag on a cell (C++ setTypeAsObstacle).
    /// C++ cell connectLayer stamp for bridge/wall transitions.
    /// C++ ZONE_BLOCK_SIZE for hierarchical passable blocks.
    pub const ZONE_BLOCK_SIZE: i32 = 10;

    #[inline]
    fn zone_block_slot(&self, bx: i32, by: i32) -> Option<usize> {
        let x = bx as usize;
        let y = by as usize;
        (x < self.zone_blocks_wide && y < self.zone_blocks_high)
            .then(|| y * self.zone_blocks_wide + x)
    }

    /// C++ `PathfindZoneManager::setPassable` — marks the whole zone block.
    pub fn set_zone_passable(&mut self, coord: GridCoord, passable: bool) {
        let bx = coord.x.div_euclid(Self::ZONE_BLOCK_SIZE);
        let by = coord.y.div_euclid(Self::ZONE_BLOCK_SIZE);
        if let Some(slot) = self.zone_block_slot(bx, by) {
            self.zone_blocks_passable[slot] = passable;
        } else if passable {
            self.outside_zone_impassable.remove(&(bx, by));
        } else {
            self.outside_zone_impassable.insert((bx, by));
        }
    }

    pub fn clear_zone_passable_flags(&mut self) {
        self.zone_blocks_passable.fill(true);
        self.outside_zone_impassable.clear();
    }

    /// Mark all blocks impassable (hierarchical closed until expanded).
    pub fn mark_all_zone_blocks_impassable(&mut self) {
        self.zone_blocks_passable.fill(false);
        self.outside_zone_impassable.clear();
    }

    /// C++ `PathfindZoneManager::isPassable`.
    #[inline]
    pub fn is_zone_passable(&self, coord: GridCoord) -> bool {
        let (bx, by) = if coord.x >= 0 && coord.y >= 0 {
            (
                (coord.x as u32 / Self::ZONE_BLOCK_SIZE as u32) as i32,
                (coord.y as u32 / Self::ZONE_BLOCK_SIZE as u32) as i32,
            )
        } else {
            (
                coord.x.div_euclid(Self::ZONE_BLOCK_SIZE),
                coord.y.div_euclid(Self::ZONE_BLOCK_SIZE),
            )
        };
        if let Some(slot) = self.zone_block_slot(bx, by) {
            self.zone_blocks_passable[slot]
        } else {
            !self.outside_zone_impassable.contains(&(bx, by))
        }
    }

    /// C++ `clipIsPassable` — false when off-map; else block flag.
    #[inline]
    pub fn clip_is_zone_passable(&self, cell_x: i32, cell_y: i32) -> bool {
        if cell_x < 0 || cell_y < 0 || cell_x >= self.width as i32 || cell_y >= self.height as i32 {
            return false;
        }
        self.is_zone_passable(GridCoord::new(cell_x, cell_y))
    }
}
