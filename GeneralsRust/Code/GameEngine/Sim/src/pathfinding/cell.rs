// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// Cell model: coordinates, terrain/flag enums, pathfinding layers and the
// per-cell data C++ keeps in `PathfindCell`.

use glam::Vec3 as Coord3D;

/// Movement cost constants matching C++ AIPathfind.cpp:1649-1650
pub const COST_ORTHOGONAL: u32 = 10;
pub const COST_DIAGONAL: u32 = 14;
/// C++ notZonePassable penalty: `100 * COST_ORTHOGONAL`.
pub const ZONE_IMPASSABLE_COST: u32 = 100 * COST_ORTHOGONAL;

/// Pathfinding cell size matching C++ AIPathfind.h:415-416
pub const PATHFIND_CELL_SIZE: i32 = 10;
pub const PATHFIND_CELL_SIZE_F: f32 = PATHFIND_CELL_SIZE as f32;
pub const PATHFIND_CLOSE_ENOUGH: f32 = 1.0;
/// C++ height tolerance when resolving a pathfinding layer.
pub const LAYER_Z_CLOSE_ENOUGH_F: f32 = 10.0;
/// C++ number of wall pieces accepted by the pathfinder.
pub const MAX_WALL_PIECES: usize = 128;
/// Legacy iteration argument threaded through the search wrappers. C++
/// internalFindPath runs its open list to exhaustion with no iteration cap
/// (AIPathfind.cpp:6589-6633), so the value is ignored by the exact search.
pub const MAX_PATH_ITERATIONS: usize = 10_000;

/// Maximum frames ahead for synchronization matching C++ Connection.cpp
pub const MAX_FRAMES_AHEAD: u32 = 300;
/// Saved locomotor surface bits from LocomotorSet.h.
pub type LocomotorSurfaceTypeMask = u32;
pub const SURFACE_GROUND: u32 = 0x01;
pub const SURFACE_WATER: u32 = 0x02;
pub const SURFACE_CLIFF: u32 = 0x04;
pub const SURFACE_AIR: u32 = 0x08;
pub const SURFACE_RUBBLE: u32 = 0x10;

/// Cell type matching C++ AIPathfind.h:233-242
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PathfindCellType {
    Clear = 0x00,            // Clear, unobstructed ground
    Water = 0x01,            // Water area
    Cliff = 0x02,            // Steep altitude change
    Rubble = 0x03,           // Cell occupied by rubble
    Obstacle = 0x04,         // Occupied by a structure
    BridgeImpassable = 0x05, // Impassable bridge piece
    Impassable = 0x06,       // Impassable except for aircraft
}

/// Cell flags matching C++ AIPathfind.h:244-251
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellFlags {
    NoUnits = 0x00,             // No units in this cell
    UnitGoal = 0x01,            // Unit heading to this cell
    UnitPresentMoving = 0x02,   // Unit moving through cell
    UnitPresentFixed = 0x03,    // Unit stationary in cell
    UnitGoalOtherMoving = 0x05, // Unit moving + another has goal
}

/// Pathfinding layer enum matching C++ GameType.h
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum PathfindLayerEnum {
    #[default]
    Invalid = 0,
    Ground = 1,
    /// C++ first unnamed bridge slot (`LAYER_GROUND + 1`).
    Top = 2,
    Bridge1 = 3,
    Bridge2 = 4,
    Bridge3 = 5,
    Bridge4 = 6,
    Bridge5 = 7,
    Bridge6 = 8,
    Bridge7 = 9,
    Bridge8 = 10,
    Bridge9 = 11,
    Bridge10 = 12,
    Bridge11 = 13,
    Bridge12 = 14,
    /// C++ `LAYER_WALL = LAYER_LAST = 15`.
    Wall = 15,
}

/// Ground-layer obstacle facts in one contiguous byte-sized record
/// (C++ PathfindCellInfo::obstacleID / m_obstacleIsFence /
/// m_obstacleIsTransparent). `owner == 0` means no obstacle.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CellObstacle {
    pub owner: u32,
    pub flags: u8,
    pub _pad: [u8; 3],
}

impl CellObstacle {
    pub const FENCE: u8 = 1;
    pub const TRANSPARENT: u8 = 2;
    /// Presence marker independent of the owner value so even a (never
    /// valid in practice) zero ObjectID cannot alias with absence.
    pub const PRESENT: u8 = 4;

    #[inline(always)]
    pub fn is_present(self) -> bool {
        self.flags & Self::PRESENT != 0
    }

    #[inline(always)]
    pub fn is_fence(self) -> bool {
        self.flags & Self::FENCE != 0
    }

    #[inline(always)]
    pub fn is_transparent(self) -> bool {
        self.flags & Self::TRANSPARENT != 0
    }

    #[inline(always)]
    pub fn owner(self) -> Option<u32> {
        self.is_present().then_some(self.owner)
    }
}

pub const LAYER_WALL: u8 = PathfindLayerEnum::Wall as u8;
pub const LAYER_LAST: u8 = LAYER_WALL;

impl PathfindLayerEnum {
    pub const LAST: Self = Self::Wall;

    pub fn from_u32(value: u32) -> Self {
        match value {
            0 => Self::Invalid,
            1 => Self::Ground,
            2 => Self::Top,
            3 => Self::Bridge1,
            4 => Self::Bridge2,
            5 => Self::Bridge3,
            6 => Self::Bridge4,
            7 => Self::Bridge5,
            8 => Self::Bridge6,
            9 => Self::Bridge7,
            10 => Self::Bridge8,
            11 => Self::Bridge9,
            12 => Self::Bridge10,
            13 => Self::Bridge11,
            14 => Self::Bridge12,
            15 => Self::Wall,
            _ => Self::Invalid,
        }
    }

    pub fn is_elevated(self) -> bool {
        let v = self as u8;
        (2..=15).contains(&v)
    }
}

/// Grid coordinate for pathfinding
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GridCoord {
    pub x: i32,
    pub y: i32,
}

impl GridCoord {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    /// Convert world coordinates to grid coordinates
    /// Matches C++ worldToCell() at AIPathfind.h:934
    pub fn from_world(pos: &Coord3D) -> Self {
        Self {
            x: (pos.x / PATHFIND_CELL_SIZE_F).floor() as i32,
            y: (pos.y / PATHFIND_CELL_SIZE_F).floor() as i32,
        }
    }

    /// Convert grid coordinates to the cell center using the caller-resolved layer height.
    /// Matches the XY portion of C++ adjustCoordToCell(); terrain height belongs to the caller.
    pub fn to_world(&self, height: f32) -> Coord3D {
        let x = (self.x as f32 + 0.5) * PATHFIND_CELL_SIZE_F;
        let y = (self.y as f32 + 0.5) * PATHFIND_CELL_SIZE_F;
        Coord3D::new(x, y, height)
    }

    /// Manhattan distance for heuristic
    pub fn manhattan_distance(&self, other: &GridCoord) -> u32 {
        let dx: i32 = (self.x - other.x).abs();
        let dy: i32 = (self.y - other.y).abs();
        COST_ORTHOGONAL * (dx + dy) as u32
    }

    /// Diagonal distance heuristic (more accurate than Manhattan)
    /// Matches C++ PathfindCell::costToGoal() at AIPathfind.cpp:1654
    pub fn diagonal_distance(&self, other: &GridCoord) -> u32 {
        let dx = (self.x - other.x).unsigned_abs();
        let dy = (self.y - other.y).unsigned_abs();

        if dx > dy {
            COST_ORTHOGONAL * dx + (COST_ORTHOGONAL * dy) / 2
        } else {
            COST_ORTHOGONAL * dy + (COST_ORTHOGONAL * dx) / 2
        }
    }

    /// Get 8 neighboring cells (orthogonal + diagonal)
    /// Matches C++ examineNeighboringCells() at AIPathfind.cpp:6125-6128
    pub fn neighbors(&self) -> [GridCoord; 8] {
        [
            GridCoord::new(self.x + 1, self.y),     // Right
            GridCoord::new(self.x, self.y + 1),     // Up
            GridCoord::new(self.x - 1, self.y),     // Left
            GridCoord::new(self.x, self.y - 1),     // Down
            GridCoord::new(self.x + 1, self.y + 1), // Right-Up
            GridCoord::new(self.x - 1, self.y + 1), // Left-Up
            GridCoord::new(self.x - 1, self.y - 1), // Left-Down
            GridCoord::new(self.x + 1, self.y - 1), // Right-Down
        ]
    }

    /// Check if this is a diagonal neighbor
    pub fn is_diagonal(&self, other: &GridCoord) -> bool {
        let dx: i32 = (self.x - other.x).abs();
        let dy: i32 = (self.y - other.y).abs();
        dx == 1 && dy == 1
    }
}

/// Pathfinding cell data
#[derive(Debug, Clone)]
pub struct PathfindCell {
    cell_type: PathfindCellType,
    flags: CellFlags,
    layer: PathfindLayerEnum,
    /// C++ PathfindCell::m_connectLayer (bridge/wall entry link).
    connect_layer: PathfindLayerEnum,
    pinched: bool,
}

impl Default for PathfindCell {
    fn default() -> Self {
        Self::new()
    }
}

impl PathfindCell {
    pub fn new() -> Self {
        Self {
            cell_type: PathfindCellType::Clear,
            flags: CellFlags::NoUnits,
            layer: PathfindLayerEnum::Ground,
            connect_layer: PathfindLayerEnum::Invalid,
            pinched: false,
        }
    }

    pub fn get_type(&self) -> PathfindCellType {
        self.cell_type
    }

    pub fn set_type(&mut self, cell_type: PathfindCellType) {
        self.cell_type = cell_type;
    }

    pub fn get_layer(&self) -> PathfindLayerEnum {
        self.layer
    }

    pub fn set_layer(&mut self, layer: PathfindLayerEnum) {
        self.layer = layer;
    }

    pub fn get_connect_layer(&self) -> PathfindLayerEnum {
        self.connect_layer
    }

    pub fn set_connect_layer(&mut self, layer: PathfindLayerEnum) {
        self.connect_layer = layer;
    }

    pub fn get_flags(&self) -> CellFlags {
        self.flags
    }

    pub fn set_flags(&mut self, flags: CellFlags) {
        self.flags = flags;
    }

    pub fn is_pinched(&self) -> bool {
        self.pinched
    }

    pub fn set_pinched(&mut self, pinched: bool) {
        self.pinched = pinched;
    }

    /// Check if cell is impassable for ground units
    /// Matches C++ IS_IMPASSABLE() at AIPathfind.cpp:55-67
    pub fn is_impassable(&self) -> bool {
        matches!(
            self.cell_type,
            PathfindCellType::Impassable
                | PathfindCellType::Obstacle
                | PathfindCellType::BridgeImpassable
        )
    }
}
