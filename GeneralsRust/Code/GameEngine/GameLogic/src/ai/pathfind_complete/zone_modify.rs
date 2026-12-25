//! The immediate, bounded zone repair in `updateZonesForModify`.
use super::{UNINITIALIZED_ZONE, ZONE_BLOCK_SIZE};
use generals_sim::pathfinding::{AStarPathfinder, GridCoord};

fn zone(zones: &[Vec<u16>], cell: GridCoord) -> u16 {
    zones[cell.x as usize][cell.y as usize]
}

