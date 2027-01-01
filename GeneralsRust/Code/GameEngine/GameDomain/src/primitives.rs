//! Legacy primitive aliases, coordinates, and small frozen value types.
//!
//! Moved verbatim from `gamelogic::common::types` (GameClient legacy-decoupling
//! campaign, hq-z1ahpj.1). These are the leaf definitions `gamelogic` used to
//! own outright; `gamelogic` now re-exports them so every existing
//! `gamelogic::common::*` path keeps resolving. Observable behavior unchanged.
//!
//! Items that pull in `game_engine`/`generals_sim` types (GeometryInfo,
//! ObjectStatus constants, ModelConditionFlags, Region2D/MAP_* re-exports)
//! deliberately stay behind — this crate sits below them in the dep graph.

use glam::{IVec2, IVec3, Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Audio event priority in the original low-to-high order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AudioPriority {
    Lowest,
    Low,
    Normal,
    High,
    Critical,
}

/// Shared result type used across legacy subsystems.
pub type GameResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// C++ ScienceType, a name key with a reserved invalid value.
pub type ScienceType = i32;
pub const SCIENCE_INVALID: ScienceType = -1;

// Core geometric types matching C++ definitions
/// 3D coordinate type used throughout the game logic system
pub type Coord3D = Vec3;

/// 2D coordinate type used throughout the game logic system  
pub type Coord2D = Vec2;

/// Integer 2D coordinate type  
pub type ICoord2D = IVec2;

/// Integer 3D coordinate type
pub type ICoord3D = IVec3;

/// 3D vector type used for directions and offsets
pub type Vec3D = Vec3;

/// Alias for Vec3D to match C++ usage
pub type Vector3 = Vec3D;

/// Helper trait to provide `origin()` constructors for coordinate aliases.
pub trait CoordOrigin {
    fn origin() -> Self;
}

impl CoordOrigin for Coord3D {
    fn origin() -> Self {
        Vec3::ZERO
    }
}

impl CoordOrigin for Coord2D {
    fn origin() -> Self {
        Vec2::ZERO
    }
}

impl CoordOrigin for ICoord2D {
    fn origin() -> Self {
        IVec2::ZERO
    }
}

impl CoordOrigin for ICoord3D {
    fn origin() -> Self {
        IVec3::ZERO
    }
}

/// 3D transformation matrix (SAGE Matrix3D is 4x4 with translation terms)
pub type Matrix3D = Mat4;

/// Real number type (matching C++ Real)
pub type Real = f32;

/// Boolean type (matching C++ Bool)
pub type Bool = bool;

/// Integer type (matching C++ Int)
pub type Int = i32;

/// Unsigned integer type (matching C++ UnsignedInt)
pub type UnsignedInt = u32;

/// Unsigned short type (matching C++ UnsignedShort)
pub type UnsignedShort = u16;

/// Short type (matching C++ Short)
pub type Short = i16;

/// Byte type (matching C++ Byte)
pub type Byte = u8;

/// Unsigned byte type (matching C++ UnsignedByte)
pub type UnsignedByte = u8;

// Object identification types
/// Mathematical constants
pub const PI: f32 = std::f32::consts::PI;

/// Timing constants
pub const LOGICFRAMES_PER_SECOND: u32 = 30;
pub const SECONDS_PER_LOGICFRAME_REAL: f32 = 1.0 / LOGICFRAMES_PER_SECOND as f32;

/// Unique identifier for game objects (matching C++ ObjectID)
pub type ObjectID = u32;

/// Legacy object identifier alias (matching C++ ObjectId)
pub type ObjectId = ObjectID;

/// Player index (matching C++ PlayerIndex)
pub type PlayerIndex = Int;

/// Invalid/null object ID constant
pub const INVALID_ID: ObjectID = 0;

/// Legacy alias mirroring `gamelogic::common::ThingId`.
pub type ThingId = ObjectID;

// Game constants
/// Maximum number of players/sides in a game
pub const MAX_PLAYER_COUNT: usize = 16;

/// Maximum number of weapon slots
pub const WEAPONSLOT_COUNT: usize = 3;

/// Maximum number of disabled types
pub const DISABLED_COUNT: usize = 13;

/// Maximum trigger area infos
pub const MAX_TRIGGER_AREA_INFOS: usize = 5;

/// C++ `BuildAssistant.h:25`: completion is a sentinel, not a percentage.
pub const CONSTRUCTION_COMPLETE: Real = -1.0;

/// Never timestamp
pub const NEVER: UnsignedInt = 0xFFFFFFFF;

/// Distance calculation mode constants
pub const FROM_CENTER_2D: i32 = 0;
pub const FROM_EDGE_2D: i32 = 1;
pub const FROM_CENTER_3D: i32 = 2;
pub const FROM_BOUNDING_SPHERE_2D: i32 = 3;

/// Distance calculation type
pub type DistanceType = i32;

/// Message type for game messaging system
pub type MessageType = u32;

/// Common message types
pub const MSG_CREATE_SELECTED_GROUP: MessageType = 1001;

/// Frame counter type - represents game simulation frames
pub type FrameNumber = u32;

// Color and rendering types
/// RGBA color type (matching C++ Color)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn transparent() -> Self {
        Self {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        }
    }

    pub const fn white() -> Self {
        Self {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        }
    }

    pub const fn black() -> Self {
        Self {
            r: 0,
            g: 0,
            b: 0,
            a: 255,
        }
    }

    /// Convert to packed ARGB (matches C++ Color usage in decals).
    pub const fn to_argb_u32(self) -> u32 {
        ((self.a as u32) << 24) | ((self.b as u32) << 16) | ((self.g as u32) << 8) | (self.r as u32)
    }
}

// ---------------------------------------------------------------------------
// Geometry primitives (from `common/types/geometry.rs`)
// ---------------------------------------------------------------------------

// Map and terrain related types

/// Waypoint ID type (matching C++ WaypointID)
pub type WaypointID = u32;

/// Invalid waypoint ID constant  
pub const INVALID_WAYPOINT_ID: WaypointID = 0x7FFFFFFF;

/// Integer 2D region (matching C++ IRegion2D)  
#[derive(Debug, Clone, Copy)]
pub struct IRegion2D {
    pub lo: ICoord2D,
    pub hi: ICoord2D,
}

impl Default for IRegion2D {
    fn default() -> Self {
        Self {
            lo: ICoord2D::ZERO,
            hi: ICoord2D::ZERO,
        }
    }
}

impl IRegion2D {
    pub fn new(lo: ICoord2D, hi: ICoord2D) -> Self {
        Self { lo, hi }
    }

    /// C++ `IRegion2D::width`.
    pub fn width(&self) -> i32 {
        self.hi.x - self.lo.x
    }

    /// C++ `IRegion2D::height`.
    pub fn height(&self) -> i32 {
        self.hi.y - self.lo.y
    }
}

/// 3D region (matching C++ Region3D)
#[derive(Debug, Clone, Copy)]
pub struct Region3D {
    pub lo: Coord3D,
    pub hi: Coord3D,
}

impl Default for Region3D {
    fn default() -> Self {
        Self {
            lo: Coord3D::origin(),
            hi: Coord3D::origin(),
        }
    }
}

impl Region3D {
    pub fn new(lo: Coord3D, hi: Coord3D) -> Self {
        Self { lo, hi }
    }

    /// C++ `Region3D::width`.
    pub fn width(&self) -> f32 {
        self.hi.x - self.lo.x
    }

    /// C++ `Region3D::height`.
    pub fn height(&self) -> f32 {
        self.hi.y - self.lo.y
    }

    /// C++ `Region3D::depth`.
    pub fn depth(&self) -> f32 {
        self.hi.z - self.lo.z
    }

    /// C++ `Region3D::zero`.
    pub fn zero(&mut self) {
        self.lo = Coord3D::ZERO;
        self.hi = Coord3D::ZERO;
    }

    /// C++ `Region3D::isInRegionNoZ` — strict `lo < q < hi`.
    pub fn is_in_region_no_z(&self, query: &Coord3D) -> bool {
        self.lo.x < query.x
            && query.x < self.hi.x
            && self.lo.y < query.y
            && query.y < self.hi.y
    }

}

/// Locomotor surface type mask (matching C++ LocomotorSurfaceTypeMask)
pub type LocomotorSurfaceTypeMask = u32;

// ---------------------------------------------------------------------------
// Team/player IDs (from `common/types/ids.rs`)
// ---------------------------------------------------------------------------

/// Team identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TeamId(pub u8);

impl TeamId {
    /// Neutral/observer team
    pub const NEUTRAL: TeamId = TeamId(0);

    /// Creates a new team ID, ensuring it's within valid range
    pub fn new(id: u8) -> Option<TeamId> {
        if id <= MAX_PLAYER_COUNT as u8 {
            Some(TeamId(id))
        } else {
            None
        }
    }

    /// Gets the raw team ID value
    pub fn value(self) -> u8 {
        self.0
    }
}

/// Player identifier
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlayerId(pub u8);

impl PlayerId {
    /// Neutral/observer player
    pub const NEUTRAL: PlayerId = PlayerId(0);

    /// First playable player (Player 1 in the original SAGE enums)
    pub const FIRST: PlayerId = PlayerId(1);

    /// Creates a new player ID, ensuring it's within valid range
    pub fn new(id: u8) -> Option<PlayerId> {
        if id <= MAX_PLAYER_COUNT as u8 {
            Some(PlayerId(id))
        } else {
            None
        }
    }

    /// Gets the raw player ID value
    pub fn value(self) -> u8 {
        self.0
    }

    /// Returns the wrapped value (compatibility with the C++ `Get()` helper).
    pub fn get(self) -> u8 {
        self.value()
    }

    /// Returns the wrapped value as a `u32` for systems that key by `u32`.
    pub fn as_u32(self) -> u32 {
        self.0 as u32
    }
}

impl std::fmt::Debug for PlayerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PlayerId({})", self.0)
    }
}

impl std::fmt::Display for PlayerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryExtentModType {
    Type,
    Major,
    Minor,
    Height,
}

/// Axis-aligned bounding box
#[derive(Debug, Clone, Copy)]
pub struct AABox {
    pub min: Coord3D,
    pub max: Coord3D,
}

impl Default for AABox {
    fn default() -> Self {
        Self {
            min: Coord3D::origin(),
            max: Coord3D::origin(),
        }
    }
}

// Money and resources
/// Money/resource amount type
pub type Money = i32;

/// Angle in radians
pub type Angle = f32;

/// Distance measurement
pub type Distance = f32;

/// Percentage value (0.0 to 1.0)
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct Percentage(f32);

impl Percentage {
    pub fn new(value: f32) -> Self {
        Self(value.clamp(0.0, 1.0))
    }

    pub fn value(self) -> f32 {
        self.0
    }

}

/// Formation ID (matching C++ `FormationID`).
///
/// In the original engine this is an opaque, per-group identifier assigned by the AI system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FormationID(u32);

impl FormationID {
    pub const NONE: FormationID = FormationID(0);

    pub fn new(id: u32) -> Self {
        Self(id)
    }

    pub fn as_u32(self) -> u32 {
        self.0
    }

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl Default for FormationID {
    fn default() -> Self {
        FormationID::NONE
    }
}

// ---------------------------------------------------------------------------
// Additional Type Aliases for C++ Compatibility (from `common/types/leftover.rs`)
// ---------------------------------------------------------------------------

/// Object Creation List ID (matches C++ ObjectCreationListId)
pub type ObjectCreationListId = u32;

/// Particle System Template ID (matches C++ ParticleSystemTemplateId)
pub type ParticleSystemTemplateId = u32;

/// FX List ID (matches C++ FXListId)
pub type FXListId = u32;

/// Particle System ID (matches C++ ParticleSystemId)
pub type ParticleSystemId = u32;

/// Weapon Template ID (matches C++ WeaponTemplateId)
pub type WeaponTemplateId = u32;

/// Weapon ID (matches C++ WeaponId)
pub type WeaponId = u32;

// No CommandButtonId alias: C++ has no numeric command-button identifier.
// Button identity inside one ControlBar session is the CommandButton object
// itself; the cross-boundary key is the button name.

/// Drawable ID (matches C++ DrawableId)
pub type DrawableId = u32;

/// Audio Handle (matches C++ AudioHandle)
pub type AudioHandle = u32;

// ---------------------------------------------------------------------------
// Particle emission (from `common/types/update_context.rs`)
// ---------------------------------------------------------------------------

/// Particle emission volume type (mirrors C++ EmissionVolumeType, subset used by gameplay).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmissionVolumeType {
    None,
    Sphere,
    Cylinder,
}

impl Default for EmissionVolumeType {
    fn default() -> Self {
        EmissionVolumeType::None
    }
}

// ---------------------------------------------------------------------------
// Game mode / player index / object status bits (from `system::game_logic`,
// `player`, `object`) — pure constants and enums consumed by the client world.
// ---------------------------------------------------------------------------

/// Game mode constants (matching C++ enum values)
pub const GAME_SINGLE_PLAYER: Int = 0;
pub const GAME_LAN: Int = 1;
pub const GAME_SKIRMISH: Int = 2;
pub const GAME_REPLAY: Int = 3;
pub const GAME_SHELL: Int = 4;
pub const GAME_INTERNET: Int = 5;
pub const GAME_NONE: Int = 6;

pub const PLAYER_INDEX_INVALID: PlayerIndex = -1;

// Enumerations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrushSquishTestType {
    TestCrushOnly,
    TestSquishOnly,
    TestCrushOrSquish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectScriptStatusBit {
    /// This object is disabled via script.
    ScriptDisabled = 0x01,
    /// This object is unpowered via script.
    ScriptUnderpowered = 0x02,
    /// Prevents selling (used by scripts/cinematics and AI capture edge cases).
    Unsellable = 0x04,
    /// Marks an object as forcibly unstealthed by script.
    ScriptUnstealthed = 0x08,
    /// Allows scripts to target the object even if normal targeting would not.
    ScriptTargetable = 0x10,
}

// Object creation flags
bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct ObjectCreationFlags: u32 {
        const NONE = 0;
        const FROM_TEMPLATE = 1 << 0;      // Create from thing template
        const FROM_SAVE_DATA = 1 << 1;     // Loading from save game
        const EDITOR_OBJECT = 1 << 2;      // Editor-created object
        const SCRIPTED = 1 << 3;           // Created by script
        const NO_DRAWABLE = 1 << 4;        // Don't create drawable
        const NO_AI = 1 << 5;             // Don't create AI modules
        const TEMPORARY = 1 << 6;          // Temporary object
        const NO_PHYSICS = 1 << 7;         // Don't apply physics
        const NO_COLLISION = 1 << 8;       // Don't check collisions
        const IGNORE_PREREQUISITES = 1 << 9; // Ignore build prerequisites
        const DEFER_CONSTRUCTION_FOOTPRINT = 1 << 10; // Classify after placement.
    }
}

// ---------------------------------------------------------------------------
// Production / selection / upgrade enums (from `object::production::queue`,
// `commands::selection`, `upgrade::instance`) — pure value types consumed by
// the client world.
// ---------------------------------------------------------------------------

/// Production item types (C++ ProductionType from ProductionUpdate.h)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductionType {
    /// Producing a unit
    Unit,
    /// Researching an upgrade
    Upgrade,
    /// Special ability or power
    SpecialPower,
}

/// Selection type matching C++ selection types
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionType {
    Replace, // Replace current selection
    Add,     // Add to current selection (Ctrl+click)
    Remove,  // Remove from current selection (Ctrl+click on selected)
    Toggle,  // Toggle selection state
}

/// Status of an upgrade instance
/// Matches C++ UpgradeStatusType from Upgrade.h
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum UpgradeStatus {
    Invalid = 0,
    InProduction = 1,
    Complete = 2,
}

/// Maximum command buttons per command set (from `command_button.rs`; C++ caps
/// the button array at 18 slots)
pub const MAX_COMMANDS_PER_SET: usize = 18;

// ---------------------------------------------------------------------------
// Player, selection, and command-queue value types (hoisted from `gamelogic`
// for GameClient decoupling).
// ---------------------------------------------------------------------------

/// Maximum number of hotkey squads (from `gamelogic::player`).
pub const NUM_HOTKEY_SQUADS: usize = 10;

/// Invalid hotkey squad constant (from `gamelogic::player`).
pub const NO_HOTKEY_SQUAD: PlayerIndex = -1;

/// Player types (matching C++ PlayerType: HUMAN=0, COMPUTER=1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PlayerType {
    Human = 0,
    Computer = 1,
    Observer = 2,
    Neutral = 3,
}

/// Information about current selection - matches C++ SelectionInfo.
#[derive(Debug, Clone, Default)]
pub struct SelectionInfo {
    // Current selection counts
    pub current_count_enemies: Int,
    pub current_count_civilians: Int,
    pub current_count_mine: Int,
    pub current_count_mine_infantry: Int,
    pub current_count_mine_buildings: Int,
    pub current_count_friends: Int,

    // New selection counts (for preview)
    pub new_count_enemies: Int,
    pub new_count_civilians: Int,
    pub new_count_mine: Int,
    pub new_count_mine_buildings: Int,
    pub new_count_friends: Int,
    pub new_count_garrisonable_buildings: Int,
    pub new_count_crates: Int,

    // Selection flags
    pub select_enemies: Bool,
    pub select_civilians: Bool,
    pub select_mine: Bool,
    pub select_mine_buildings: Bool,
    pub select_friends: Bool,
}

/// Command priority levels - matches C++ command system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum CommandPriority {
    Critical = 1000, // System commands that must execute immediately
    High = 800,      // Important commands like stop, emergency actions
    #[default]
    Normal = 500,    // Regular player commands
    Low = 200,       // Background tasks, cleanup
    Deferred = 0,    // Non-essential commands
}
