//! Retained for `PathfindCellType` (used by `crate::path` and `ai::pathfind_complete::types`).
//! Dead `PathfindCell` and `PathfindCellFlags` were removed; Wave 12 can move `PathfindCellType` out.

/// Cell type enumeration matching C++ `PathfindCell::CellType`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathfindCellType {
    Clear = 0x00,            // clear, unobstructed ground
    Water = 0x01,            // water area
    Cliff = 0x02,            // steep altitude change
    Rubble = 0x03,           // Cell is occupied by rubble
    Obstacle = 0x04,         // Occupied by a structure
    BridgeImpassable = 0x05, // Piece of a bridge that is impassable
    Impassable = 0x06,       // Just plain impassable except for aircraft
}

impl Default for PathfindCellType {
    fn default() -> Self {
        PathfindCellType::Clear
    }
}
