//! Per-instance shroud grids, reveal queues and cached object visibility.
//!
//! The grid counters and pending reveal queue follow C++ PartitionManager.cpp.
//! Object.cpp::look supplies shroud-clearing ranges and allied/spied player masks.
//! Visibility is a pure radius test with no line-of-sight gate, matching C++
//! Object::look (Object.cpp:4909-5005) plus PartitionManager.cpp:1604-1614.
//!
//! Object visibility caching is a Rust integration layer with its own update and
//! recalculation intervals, measured in logic frames.
//!
//! The driving world owns one `ShroudManager` per game instance. World reads the
//! visibility pass needs (object roster, terrain LOS, local player identity,
//! radar paint) arrive through [`ShroudWorldQueries`] and explicit parameters.
//! This module holds no process statics or ambient engine handles.

pub mod radar_scan;
pub mod spy_drone;

mod cells;
mod object_sightings;
pub use object_sightings::{ObjectSightings, ObjectSightingsSnapshot, Sighting, SightingLayer};

#[path = "shroud/scalar_queries.rs"]
mod scalar_queries;
#[path = "shroud/boundary.rs"]
mod shroud_boundary;
use game_engine::common::discrete_circle::DiscreteCircle;
use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
use game_engine::common::system::radar::{CellShroudStatus, RadarSystem};
use glam::Vec3 as Coord3D;
use crate::object::ObjectShroudStatus;
use log::{debug, trace};
pub use scalar_queries::HostScalarGridSnapshot;
use serde::{Deserialize, Serialize};
pub use shroud_boundary::BoundaryShroudStore;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, RwLock};

/// Unique identifier for game objects (C++ `ObjectID`).
pub type ObjectID = u32;

/// Player index (C++ `PlayerIndex`).
pub type PlayerIndex = i32;

/// C++ `PLAYER_INDEX_INVALID` (Player.h).
pub const PLAYER_INDEX_INVALID: PlayerIndex = -1;

/// Maximum number of players in game (C++ `MAX_PLAYER_COUNT`, GameCommon.h).
const MAX_PLAYER_COUNT: usize = 16;

/// Determines whether value queries look at cash or threat.
/// Matches C++ `ValueOrThreat` enum (PartitionManager.h).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueOrThreat {
    CashValue = 1,
    ThreatValue = 2,
}

/// C++ `PartitionData::getShroudedStatus` counts cells before applying object rules.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PartitionCellShroudCounts {
    pub total: usize,
    pub shrouded: usize,
    pub fogged: usize,
}

impl PartitionCellShroudCounts {
    pub fn sample(
        cells: impl IntoIterator<Item = (i32, i32)>,
        mut status: impl FnMut(i32, i32) -> CellShroudStatus,
    ) -> Self {
        let mut counts = Self::default();
        for (x, y) in cells {
            counts.total += 1;
            match status(x, y) {
                CellShroudStatus::Shrouded => counts.shrouded += 1,
                CellShroudStatus::Fogged => counts.fogged += 1,
                CellShroudStatus::Clear => {}
            }
        }
        counts
    }
}

/// Sight fields the per-player visibility pass needs from one world object.
///
/// `shroud_clearing_range` follows C++ `Object::getShroudClearingRange`
/// (Object.cpp::look).
#[derive(Debug, Clone, Copy)]
pub struct ShroudObjectSight {
    pub position: Coord3D,
    pub shroud_clearing_range: f32,
}

/// Read-side world access for one shroud visibility pass.
///
/// The driving instance supplies these; the manager holds no engine handles.
/// Enumeration order is the owner's native order — `update` reproduces the
/// original `get_objects_owned_by_player` then `all_object_ids` sequence.
pub trait ShroudWorldQueries {
    /// Reserve the object scope the pass needs. Runs after per-player visible
    /// sets are cleared, at the original `ObjectManager` read-lock position; an
    /// error ends the update with the legacy message. The returned view answers
    /// every remaining query while the owner's borrow stays held — the original
    /// ran the whole pass against one `ObjectManager` read guard.
    fn acquire_object_scope(&self) -> Result<Box<dyn ShroudWorldQueries + '_>, String>;
    /// Objects owned by `player_id`, in owner enumeration order.
    fn objects_owned_by_player(&self, player_id: u32) -> Vec<ObjectID>;
    /// Every live object ID, in owner enumeration order.
    fn all_object_ids(&self) -> Vec<ObjectID>;
    /// C++ SpyVision: object shares its vision with `player_id`.
    fn is_vision_spied_by_player(&self, object_id: ObjectID, player_id: u32) -> bool;
    /// Viewer/target sight fields; `None` when the object record is unreadable.
    fn object_sight(&self, object_id: ObjectID) -> Option<ShroudObjectSight>;
}

/// Object- and terrain-free world answers for `ShroudManager` passes that run
/// without a live object roster (unit tests, headless fixtures, empty worlds).
/// Every roster answer is empty and terrain never blocks, matching the
/// original outcome on an empty `ObjectManager` with clear terrain.
#[derive(Debug, Default, Clone, Copy)]
pub struct EmptyShroudWorld;

impl ShroudWorldQueries for EmptyShroudWorld {
    fn acquire_object_scope(&self) -> Result<Box<dyn ShroudWorldQueries + '_>, String> {
        Ok(Box::new(EmptyShroudWorld))
    }
    fn objects_owned_by_player(&self, _player_id: u32) -> Vec<ObjectID> {
        Vec::new()
    }
    fn all_object_ids(&self) -> Vec<ObjectID> {
        Vec::new()
    }
    fn is_vision_spied_by_player(&self, _object_id: ObjectID, _player_id: u32) -> bool {
        false
    }
    fn object_sight(&self, _object_id: ObjectID) -> Option<ShroudObjectSight> {
        None
    }
}

/// Default frame interval between visibility updates (reduce per-frame cost)
const DEFAULT_UPDATE_INTERVAL: u32 = 2;

/// Default frame interval for full vision recalculation (every 10 frames as required)
const VISION_RECALC_INTERVAL: u32 = 10;

/// Grid-based shroud cell size in world units (C++ PartitionCellSize = 40).
const SHROUD_GRID_CELL_SIZE: f32 = 40.0;
/// Supported Rust allocation bound, not an original C++ map-size limit.
/// Includes a 2048-by-2048 cell map at the minimum one-world-unit size.
const MAX_SHROUD_GRID_CELLS: usize = 4 * 1024 * 1024;

/// Persistent C++ `PartitionCell::ShroudLevel` payload.
///
/// The public snapshot deliberately carries both counters rather than the
/// derived Hidden/Explored/Visible status.  The C++ save path transfers the
/// raw `currentShroud` and `activeShroudLevel` values, and restoring only the
/// derived status loses overlapping lookers and active shroud generators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShroudCellSnapshot {
    pub current_shroud: [i32; MAX_PLAYER_COUNT],
    pub active_shroud_level: [i32; MAX_PLAYER_COUNT],
}

impl Default for ShroudCellSnapshot {
    fn default() -> Self {
        Self {
            current_shroud: [1; MAX_PLAYER_COUNT],
            active_shroud_level: [0; MAX_PLAYER_COUNT],
        }
    }
}

/// Persistent `PartitionManager::SightingInfo` queue record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "WireReveal", into = "WireReveal")]
pub struct ShroudPendingUndoRevealSnapshot {
    pub where_pos: [f32; 3],
    pub how_far: f32,
    pub for_whom: PlayerMask,
    pub object_look: bool,
    pub expiration_frame: u32,
}

// Preserve the original four-field bincode record. Old saves only have
// nonnegative radii. Reserve the sign bit on disk for terrain-shaped undo.
// Radius validation and grid math always see the positive magnitude.
#[derive(Serialize, Deserialize)]
struct WireReveal {
    where_pos: [f32; 3],
    how_far: f32,
    for_whom: PlayerMask,
    expiration_frame: u32,
}

impl From<WireReveal> for ShroudPendingUndoRevealSnapshot {
    fn from(raw: WireReveal) -> Self {
        Self {
            where_pos: raw.where_pos,
            object_look: raw.how_far.is_sign_negative(),
            how_far: raw.how_far.abs(),
            for_whom: raw.for_whom,
            expiration_frame: raw.expiration_frame,
        }
    }
}

impl From<ShroudPendingUndoRevealSnapshot> for WireReveal {
    fn from(entry: ShroudPendingUndoRevealSnapshot) -> Self {
        Self {
            where_pos: entry.where_pos,
            how_far: if entry.object_look { -entry.how_far } else { entry.how_far },
            for_whom: entry.for_whom,
            expiration_frame: entry.expiration_frame,
        }
    }
}

impl Default for ShroudPendingUndoRevealSnapshot {
    fn default() -> Self {
        Self {
            where_pos: [0.0; 3],
            how_far: 0.0,
            for_whom: 0,
            object_look: false,
            expiration_frame: 0,
        }
    }
}

/// Exact persistent shroud/FOW state transferred by a world save.
///
/// `grid` is `None` when the map has not initialized a partition grid yet.
/// The cells retain the raw per-player counters, while the pending queue
/// retains reveal expiry frames.  Object visibility sets and update caches
/// are intentionally omitted: they are derived runtime state and are rebuilt
/// after installation, matching C++ `PartitionManager::loadPostProcess`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShroudSnapshot {
    pub grid: Option<ShroudGridSnapshot>,
    pub pending_undo_shroud_reveals: Vec<ShroudPendingUndoRevealSnapshot>,
    /// C++ `PartitionManager::xfer` version 2 queue of the GameLogic
    /// compatibility partition mirror (`PartitionShroudGrid`). Object unlooks
    /// queue into both grids, so these entries are the mirror's own copy of
    /// the delayed unlooks; they must round-trip separately because the mirror
    /// applies them to its own cell counters on its own update phase.
    pub partition_grid_pending_undo_reveals: Vec<ShroudPendingUndoRevealSnapshot>,
    pub pending_full_reveal_players: Vec<u32>,
    pub pending_permanent_reveal_players: Vec<u32>,
}

impl Default for ShroudSnapshot {
    fn default() -> Self {
        Self {
            grid: None,
            pending_undo_shroud_reveals: Vec::new(),
            partition_grid_pending_undo_reveals: Vec::new(),
            pending_full_reveal_players: Vec::new(),
            pending_permanent_reveal_players: Vec::new(),
        }
    }
}

/// Exact persistent grid dimensions/cell payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShroudGridSnapshot {
    pub width: u32,
    pub height: u32,
    pub cell_size: f32,
    pub cells: Vec<ShroudCellSnapshot>,
}

impl Default for ShroudGridSnapshot {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            cell_size: SHROUD_GRID_CELL_SIZE,
            cells: Vec::new(),
        }
    }
}

/// Shroud visibility state for grid cells
/// Matches C++ CellShroudStatus enum from PartitionManager.h
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShroudState {
    /// Never seen - completely black (CELLSHROUD_SHROUDED)
    Hidden = 0,
    /// Explored but not currently visible - darkened/fogged (CELLSHROUD_FOGGED)
    Explored = 1,
    /// Currently visible - bright/clear (CELLSHROUD_CLEAR)
    Visible = 2,
}

impl Default for ShroudState {
    fn default() -> Self {
        ShroudState::Hidden
    }
}

/// Per-player shroud level information for a cell
/// Matches C++ PartitionCell::ShroudLevel from PartitionManager.cpp
#[derive(Debug, Clone, Copy, PartialEq)]
struct CellShroudLevel {
    /// Current shroud state counter
    /// - Negative values (-N): N units are looking at this cell (CLEAR)
    /// - 0: No active lookers, but explored (FOGGED)
    /// - 1: Never explored (SHROUDED)
    /// Matches C++ m_currentShroud
    current_shroud: i32,

    /// Active shroud level (passive shroud generators)
    /// Used for special abilities that create fog (e.g., stealth generators)
    /// Matches C++ m_activeShroudLevel
    active_shroud_level: i32,
}

impl Default for CellShroudLevel {
    fn default() -> Self {
        Self {
            current_shroud: 1, // Start as SHROUDED
            active_shroud_level: 0,
        }
    }
}

impl CellShroudLevel {
    fn count(&self, counts: &mut PartitionCellShroudCounts) {
        counts.total += 1;
        counts.shrouded += usize::from(self.current_shroud == 1);
        counts.fogged += usize::from(self.current_shroud == 0);
    }

    /// Get the shroud status for this cell
    /// Matches C++ PartitionCell::getShroudStatusForPlayer()
    fn get_shroud_status(&self) -> ShroudState {
        if self.current_shroud == 1 {
            ShroudState::Hidden // CELLSHROUD_SHROUDED
        } else if self.current_shroud == 0 {
            ShroudState::Explored // CELLSHROUD_FOGGED (explored but not visible)
        } else {
            ShroudState::Visible // CELLSHROUD_CLEAR (actively being looked at)
        }
    }

    /// Add a looker to this cell
    /// Matches C++ PartitionCell::addLooker() from lines 1272-1300
    fn add_looker(&mut self) -> (ShroudState, ShroudState) {
        let old_status = self.get_shroud_status();

        // The decreasing algorithm: A 1 will go straight to -1, otherwise just decrement
        self.current_shroud = std::cmp::min(self.current_shroud - 1, -1);

        let new_status = self.get_shroud_status();
        (old_status, new_status)
    }

    /// Remove a looker from this cell
    /// Matches C++ PartitionCell::removeLooker() from lines 1303-1336
    fn remove_looker(&mut self) -> (ShroudState, ShroudState) {
        let old_status = self.get_shroud_status();

        // The increasing algorithm: -1 goes to min(1, activeLevel), otherwise increment
        if self.current_shroud == -1 {
            self.current_shroud = std::cmp::min(self.active_shroud_level, 1);
        } else {
            // In debug mode, C++ asserts current_shroud < 0
            // We'll just clamp to prevent errors in release mode
            self.current_shroud = std::cmp::min(self.current_shroud + 1, 1);
        }

        let new_status = self.get_shroud_status();
        (old_status, new_status)
    }

    /// Add active shrouder to this cell (passive fog generation)
    /// Matches C++ PartitionCell::addShrouder() from lines 1339-1363
    fn add_shrouder(&mut self) -> (ShroudState, ShroudState) {
        let old_status = self.get_shroud_status();

        // Increasing active shroud: increment activeLevel, set CS to 1 if at zero
        self.active_shroud_level += 1;
        if self.current_shroud == 0 {
            self.current_shroud = 1;
        }

        let new_status = self.get_shroud_status();
        (old_status, new_status)
    }

    /// Remove active shrouder from this cell
    /// Matches C++ PartitionCell::removeShrouder() from lines 1366-1372
    fn remove_shrouder(&mut self) {
        // Decreasing active shroud: just decrement activeLevel
        // This never results in a client change
        self.active_shroud_level = std::cmp::max(self.active_shroud_level - 1, 0);
    }
}

/// Partition cell with counter-based shroud tracking
/// Matches C++ PartitionCell from PartitionManager.cpp
#[derive(Debug, Clone)]
struct PartitionCell {
    /// Shroud levels for each player (indexed by player ID)
    shroud_levels: [CellShroudLevel; MAX_PLAYER_COUNT],

    // One byte per player. The low nibble counts shrouded cells and the
    // high nibble counts fogged cells, allowing up to 15 cells per sum.
    packed_shroud_counts: u128,

    /// Threat value per player (for AI targeting)
    /// Matches C++ m_threatValue[MAX_PLAYER_COUNT]
    threat_values: [u32; MAX_PLAYER_COUNT],

    /// Cash value per player (for AI resource tracking)
    /// Matches C++ m_cashValue[MAX_PLAYER_COUNT]
    cash_values: [u32; MAX_PLAYER_COUNT],
}

impl Default for PartitionCell {
    fn default() -> Self {
        Self {
            shroud_levels: [CellShroudLevel::default(); MAX_PLAYER_COUNT],
            packed_shroud_counts: u128::from_le_bytes([1; MAX_PLAYER_COUNT]),
            threat_values: [0; MAX_PLAYER_COUNT],
            cash_values: [0; MAX_PLAYER_COUNT],
        }
    }
}

impl PartitionCell {
    fn packed_shroud_count(status: ShroudState) -> u8 {
        match status {
            ShroudState::Hidden => 0x01,
            ShroudState::Explored => 0x10,
            ShroudState::Visible => 0,
        }
    }

    fn update_packed_shroud_count(
        &mut self,
        player_id: usize,
        old_status: ShroudState,
        new_status: ShroudState,
    ) -> bool {
        if old_status == new_status {
            return false;
        }
        let shift = player_id * 8;
        let count = u128::from(Self::packed_shroud_count(new_status));
        self.packed_shroud_counts =
            (self.packed_shroud_counts & !(0xffu128 << shift)) | (count << shift);
        true
    }

    /// Get shroud status for a specific player
    fn get_shroud_status(&self, player_id: usize) -> ShroudState {
        if player_id >= MAX_PLAYER_COUNT {
            return ShroudState::Hidden;
        }
        self.shroud_levels[player_id].get_shroud_status()
    }

    /// Add looker for a player
    fn add_looker(&mut self, player_id: usize) -> bool {
        if player_id >= MAX_PLAYER_COUNT {
            return false;
        }
        let (old_status, new_status) = self.shroud_levels[player_id].add_looker();
        self.update_packed_shroud_count(player_id, old_status, new_status)
    }

    /// Remove looker for a player
    fn remove_looker(&mut self, player_id: usize) -> bool {
        if player_id >= MAX_PLAYER_COUNT {
            return false;
        }
        let (old_status, new_status) = self.shroud_levels[player_id].remove_looker();
        self.update_packed_shroud_count(player_id, old_status, new_status)
    }

    /// Add shrouder for a player
    fn add_shrouder(&mut self, player_id: usize) -> bool {
        if player_id >= MAX_PLAYER_COUNT {
            return false;
        }
        let (old_status, new_status) = self.shroud_levels[player_id].add_shrouder();
        self.update_packed_shroud_count(player_id, old_status, new_status)
    }

    /// Remove shrouder for a player
    fn remove_shrouder(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.shroud_levels[player_id].remove_shrouder();
    }

    /// Get threat value for player
    fn get_threat_value(&self, player_id: usize) -> u32 {
        if player_id >= MAX_PLAYER_COUNT {
            return 0;
        }
        self.threat_values[player_id]
    }

    /// Add threat value for player
    fn add_threat_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.threat_values[player_id] = self.threat_values[player_id].wrapping_add(value);
    }

    /// Remove threat value for player
    fn remove_threat_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.threat_values[player_id] = self.threat_values[player_id].wrapping_sub(value);
    }

    /// Get cash value for player
    fn get_cash_value(&self, player_id: usize) -> u32 {
        if player_id >= MAX_PLAYER_COUNT {
            return 0;
        }
        self.cash_values[player_id]
    }

    /// Add cash value for player
    fn add_cash_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.cash_values[player_id] = self.cash_values[player_id].wrapping_add(value);
    }

    /// Remove cash value for player
    fn remove_cash_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.cash_values[player_id] = self.cash_values[player_id].wrapping_sub(value);
    }
}

/// A rounded sight ray advances by at most one cell on each axis. A tile
/// with no uphill edge above eye level cannot block any such ray.
#[derive(Debug)]
struct SightTerrain {
    samples: Vec<(f32, bool)>,
    blocking_heights: Vec<f32>,
    tiles_wide: usize,
}

impl SightTerrain {
    const TILE: usize = 8;

    fn blocks(prev: (f32, bool), next: (f32, bool), size: f32) -> bool {
        let rise = next.0 - prev.0;
        rise > size * 0.55 || ((prev.1 || next.1) && rise > 1.)
    }

    fn new(samples: Vec<(f32, bool)>, w: usize, h: usize, size: f32) -> Self {
        let tiles_wide = w.div_ceil(Self::TILE);
        let mut heights = vec![f32::NEG_INFINITY; tiles_wide * h.div_ceil(Self::TILE)];
        for y in 0..h {
            for x in 0..w {
                let next = samples[y * w + x];
                let tile = &mut heights[y / Self::TILE * tiles_wide + x / Self::TILE];
                if next.0 <= *tile {
                    continue;
                }
                for row in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                    let line = &samples[row * w..][x.saturating_sub(1)..=(x + 1).min(w - 1)];
                    if line.iter().any(|&prev| Self::blocks(prev, next, size)) {
                        *tile = next.0;
                        break;
                    }
                }
            }
        }
        Self { samples, blocking_heights: heights, tiles_wide }
    }

    fn unobstructed(&self, x: usize, y: usize, radius: usize, eye: f32) -> bool {
        let left = x.saturating_sub(radius) / Self::TILE;
        let right = ((x + radius) / Self::TILE).min(self.tiles_wide - 1);
        let top = y.saturating_sub(radius) / Self::TILE;
        let bottom = ((y + radius) / Self::TILE).min(self.blocking_heights.len() / self.tiles_wide - 1);
        (top..=bottom).all(|row| {
            self.blocking_heights[row * self.tiles_wide + left..=row * self.tiles_wide + right]
                .iter().all(|&height| height <= eye)
        })
    }
}

/// Grid-based shroud tracking for spatial queries
/// Matches C++ PartitionManager grid structure
#[derive(Debug, Clone)]
struct ShroudGrid {
    /// Admitted map lower corner on the C++ XY ground plane; runtime metadata,
    /// reconstructed from the map before restoring the serialized cell array.
    world_origin_xy: [f32; 2],
    /// Grid dimensions (cells)
    width: usize,
    height: usize,
    /// Cell size in world units
    cell_size: f32,
    /// Grid of partition cells
    sight_terrain: Option<Arc<SightTerrain>>,
    cells: cells::Cells,
    // Tokens are created when a radar first reads a player's statuses and
    // dropped when those statuses change. Clones can then diverge independently.
    radar_sources: [Option<Arc<()>>; MAX_PLAYER_COUNT],
    // Only the current viewer needs a frozen grid. Older frames can retain
    // their immutable bytes while the next snapshot reflects new counters.
    presentation_cells: Option<(usize, Arc<[u8]>)>,
    presentation_clear_cells: Option<Arc<[u8]>>,
    /// Monotonic counter bumped whenever any cell's shroud status changes.
    cell_status_revision: u64,
}

/// An allocated grid that can be installed after a boundary switch commits.
/// Preparing it does not mutate a session or consume its pending reveal queues.
pub struct PreparedShroudGrid(ShroudGrid);

impl ShroudGrid {
    fn dimensions_for_extent(
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<(usize, usize, f32, usize), String> {
        if world_origin_xy.iter().any(|value| !value.is_finite())
            || !map_width.is_finite()
            || !map_height.is_finite()
            || !cell_size.is_finite()
        {
            return Err("shroud grid geometry must be finite".into());
        }
        // Original PartitionManager::init clamps finite cell size and extents.
        let cell_size = cell_size.max(1.0);
        let map_width = map_width.max(1.0);
        let map_height = map_height.max(1.0);
        if !(world_origin_xy[0] + map_width).is_finite()
            || !(world_origin_xy[1] + map_height).is_finite()
        {
            return Err("shroud grid extent overflows".into());
        }
        let inverse = (1.0_f64 / f64::from(cell_size)) as f32;
        // C++ PartitionManager.cpp:2586-2587 REAL_TO_INT_CEIL: an integral
        // quotient gains a cell (BaseType.h:204-226, NEAR/PC24 setFPMode).
        let width_f = game_engine::base_type::fast_float_ceil(map_width * inverse);
        let height_f = game_engine::base_type::fast_float_ceil(map_height * inverse);
        if !width_f.is_finite()
            || !height_f.is_finite()
            || width_f < 1.0
            || height_f < 1.0
            || width_f >= i32::MAX as f32
            || height_f >= i32::MAX as f32
        {
            return Err("shroud grid dimensions are not representable".into());
        }
        let width = width_f as usize;
        let height = height_f as usize;
        let total_cells = width
            .checked_mul(height)
            .filter(|count| *count <= MAX_SHROUD_GRID_CELLS)
            .ok_or_else(|| "shroud grid exceeds supported cell allocation".to_string())?;
        Ok((width, height, cell_size, total_cells))
    }

    fn new(
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<Self, String> {
        let (width, height, cell_size, total_cells) =
            Self::dimensions_for_extent(world_origin_xy, map_width, map_height, cell_size)?;
        let mut cells = Vec::new();
        cells
            .try_reserve_exact(total_cells)
            .map_err(|_| "cannot allocate shroud grid cells".to_string())?;
        cells.resize(total_cells, PartitionCell::default());
        Ok(Self {
            world_origin_xy,
            width,
            height,
            cell_size,
            cells: cells::Cells::new(cells),
            sight_terrain: None,
            radar_sources: Default::default(),
            presentation_cells: None,
            presentation_clear_cells: None,
            cell_status_revision: 1,
        })
    }

    fn invalidate_cell_status_views(&mut self, player_id: usize, changed: bool) {
        if changed {
            self.cell_status_revision = self.cell_status_revision.wrapping_add(1);
            self.radar_sources[player_id] = None;
            if self.presentation_cells.as_ref().is_some_and(|(viewer, _)| *viewer == player_id) {
                self.presentation_cells = None;
            }
        }
    }

    /// Convert world position to grid coordinates
    fn world_to_grid(&self, pos: &Coord3D) -> Option<(usize, usize)> {
        let (x, y) = self.world_to_signed_cell(pos);

        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            Some((x as usize, y as usize))
        } else {
            None
        }
    }

    /// C++ PartitionManager.h:1506 subtracts the map extent before flooring.
    /// Keep signed off-map centers so circle spans can clip at the boundary.
    fn world_to_signed_cell(&self, pos: &Coord3D) -> (i32, i32) {
        let inverse = (1.0_f64 / f64::from(self.cell_size)) as f32;
        (
            game_engine::base_type::real_to_int_floor((pos.x - self.world_origin_xy[0]) * inverse),
            game_engine::base_type::real_to_int_floor((pos.y - self.world_origin_xy[1]) * inverse),
        )
    }

    /// Convert world distance to cell distance
    fn world_to_cell_dist(&self, world_dist: f32) -> i32 {
        // C++ PartitionManager.h:1515 REAL_TO_INT_CEIL.
        game_engine::base_type::real_to_int_ceil(
            world_dist * (1.0_f64 / f64::from(self.cell_size)) as f32,
        )
        .max(1)
    }

    /// Get cell at grid coordinates
    fn get_cell(&self, x: usize, y: usize) -> Option<&PartitionCell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.cells.get(y * self.width + x)
    }

    /// Get mutable cell at grid coordinates
    fn get_cell_mut(&mut self, x: usize, y: usize) -> Option<&mut PartitionCell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = y * self.width + x;
        Some(self.cells.edit(index))
    }

    /// Get state for a grid cell and player
    fn get_cell_state(&self, player_id: usize, x: usize, y: usize) -> ShroudState {
        self.get_cell(x, y)
            .map(|cell| cell.get_shroud_status(player_id))
            .unwrap_or(ShroudState::Hidden)
    }

    /// Check if a position is visible to a player
    fn is_position_visible(&self, player_id: usize, pos: &Coord3D) -> bool {
        if let Some((x, y)) = self.world_to_grid(pos) {
            self.get_cell_state(player_id, x, y) == ShroudState::Visible
        } else {
            false
        }
    }

    /// Check if a position has been explored by a player
    fn is_position_explored(&self, player_id: usize, pos: &Coord3D) -> bool {
        if let Some((x, y)) = self.world_to_grid(pos) {
            let state = self.get_cell_state(player_id, x, y);
            state == ShroudState::Explored || state == ShroudState::Visible
        } else {
            false
        }
    }

    /// Reveal a circular area for a player using DiscreteCircle algorithm
    /// Matches C++ PartitionManager::doShroudReveal() from lines 3969-3990
    fn do_shroud_reveal(&mut self, center: &Coord3D, radius: f32, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        // C++ draws around a signed center even outside the map; each
        // horizontal span clips against the grid bounds below.
        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius);

        // Use DiscreteCircle algorithm to add lookers to all cells in the circle
        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.add_looker_horizontal_line(start, end, y, player_id);
        });
    }

    /// Add shroud cover (active shroud) to a circular area for a player.
    /// Matches C++ PartitionManager::doShroudCover() from lines 4041-4061
    fn do_shroud_cover(&mut self, center: &Coord3D, radius: f32, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        // C++ draws around a signed center even outside the map; each
        // horizontal span clips against the grid bounds below.
        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius);

        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.add_shrouder_horizontal_line(start, end, y, player_id);
        });
    }

    /// Reveal the entire map for a player (clears shroud, keeps fog).
    /// Matches C++ PartitionManager::revealMapForPlayer.
    fn reveal_map_for_player(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        for cell in self.cells.iter_mut() {
            cell.add_looker(player_id);
            cell.remove_looker(player_id);
        }
        self.invalidate_cell_status_views(player_id, true);
    }

    /// Reveal the entire map for a player permanently (disables shroud generation).
    /// Matches C++ PartitionManager::revealMapForPlayerPermanently.
    fn reveal_map_for_player_permanently(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        for cell in self.cells.iter_mut() {
            cell.add_looker(player_id);
        }
        self.invalidate_cell_status_views(player_id, true);
    }

    /// Undo a permanent map reveal for a player.
    /// Matches C++ PartitionManager::undoRevealMapForPlayerPermanently.
    fn undo_reveal_map_for_player_permanently(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        for cell in self.cells.iter_mut() {
            cell.remove_looker(player_id);
        }
        self.invalidate_cell_status_views(player_id, true);
    }

    /// Shroud the entire map for a player (set all cells to fully hidden).
    /// Matches C++ PartitionManager::shroudMapForPlayer.
    fn shroud_map_for_player(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        for cell in self.cells.iter_mut() {
            cell.add_shrouder(player_id);
            cell.remove_shrouder(player_id);
        }
        self.invalidate_cell_status_views(player_id, true);
    }

    /// Undo reveal of a circular area for a player
    /// Matches C++ PartitionManager::undoShroudReveal() from lines 4036-4055
    fn undo_shroud_reveal(&mut self, center: &Coord3D, radius: f32, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        // C++ draws around a signed center even outside the map; each
        // horizontal span clips against the grid bounds below.
        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius);

        // Use DiscreteCircle algorithm to remove lookers from all cells in the circle
        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.remove_looker_horizontal_line(start, end, y, player_id);
        });
    }

    /// Remove shroud cover (active shroud) from a circular area for a player.
    /// Matches C++ PartitionManager::undoShroudCover() from lines 4065-4085
    fn undo_shroud_cover(&mut self, center: &Coord3D, radius: f32, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        // C++ draws around a signed center even outside the map; each
        // horizontal span clips against the grid bounds below.
        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius);

        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.remove_shrouder_horizontal_line(start, end, y, player_id);
        });
    }

    /// Apply threat influence with radial falloff for a player.
    /// Matches C++ PartitionManager::doThreatAffect().
    fn do_threat_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        threat_value: u32,
        player_id: usize,
    ) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius).max(1);
        let influence_radius = (cell_radius + 1) as f32;
        let center_x_f = center_x as f32;
        let center_y_f = center_y as f32;

        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.add_threat_horizontal_line(
                start,
                end,
                y,
                player_id,
                threat_value,
                center_x_f,
                center_y_f,
                influence_radius,
            );
        });
    }

    /// Remove threat influence with radial falloff for a player.
    /// Matches C++ PartitionManager::undoThreatAffect().
    fn undo_threat_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        threat_value: u32,
        player_id: usize,
    ) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius).max(1);
        let influence_radius = (cell_radius + 1) as f32;
        let center_x_f = center_x as f32;
        let center_y_f = center_y as f32;

        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.remove_threat_horizontal_line(
                start,
                end,
                y,
                player_id,
                threat_value,
                center_x_f,
                center_y_f,
                influence_radius,
            );
        });
    }

    /// Apply cash/value influence with radial falloff for a player.
    /// Matches C++ PartitionManager::doValueAffect().
    fn do_value_affect(&mut self, center: &Coord3D, radius: f32, value: u32, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius).max(1);
        let influence_radius = (cell_radius + 1) as f32;
        let center_x_f = center_x as f32;
        let center_y_f = center_y as f32;

        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.add_value_horizontal_line(
                start,
                end,
                y,
                player_id,
                value,
                center_x_f,
                center_y_f,
                influence_radius,
            );
        });
    }

    /// Remove cash/value influence with radial falloff for a player.
    /// Matches C++ PartitionManager::undoValueAffect().
    fn undo_value_affect(&mut self, center: &Coord3D, radius: f32, value: u32, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        let (center_x, center_y) = self.world_to_signed_cell(center);

        let cell_radius = self.world_to_cell_dist(radius).max(1);
        let influence_radius = (cell_radius + 1) as f32;
        let center_x_f = center_x as f32;
        let center_y_f = center_y as f32;

        DiscreteCircle::draw_circle_at(center_x, center_y, cell_radius, |start, end, y| {
            self.remove_value_horizontal_line(
                start,
                end,
                y,
                player_id,
                value,
                center_x_f,
                center_y_f,
                influence_radius,
            );
        });
    }

    fn scaled_affect_amount(
        x: i32,
        y: i32,
        center_x: f32,
        center_y: f32,
        radius: f32,
        base_value: u32,
    ) -> u32 {
        if radius <= 0.0 || base_value == 0 {
            return 0;
        }

        let dx = x as f32 - center_x;
        let dy = y as f32 - center_y;
        let distance = (dx * dx + dy * dy).sqrt();
        let mul = (1.0 - distance / radius).clamp(0.0, 1.0);
        let scaled = (base_value as f32) * mul;
        if scaled <= 0.0 { 0 } else { scaled as u32 }
    }

    /// Add looker to a horizontal line of cells
    fn add_looker_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;
        let row_start = y_pos as usize * self.width;

        let mut changed = false;
        for cell in self.cells.span(row_start + x_start, row_start + x_end) {
            changed |= cell.add_looker(player_id);
        }
        self.invalidate_cell_status_views(player_id, changed);
    }

    /// Add shrouder to a horizontal line of cells
    fn add_shrouder_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;
        let row_start = y_pos as usize * self.width;

        let mut changed = false;
        for cell in self.cells.span(row_start + x_start, row_start + x_end) {
            changed |= cell.add_shrouder(player_id);
        }
        self.invalidate_cell_status_views(player_id, changed);
    }

    /// Remove looker from a horizontal line of cells
    fn remove_looker_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;
        let row_start = y_pos as usize * self.width;

        let mut changed = false;
        for cell in self.cells.span(row_start + x_start, row_start + x_end) {
            changed |= cell.remove_looker(player_id);
        }
        self.invalidate_cell_status_views(player_id, changed);
    }

    /// Remove shrouder from a horizontal line of cells
    fn remove_shrouder_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;
        let row_start = y_pos as usize * self.width;

        for cell in self.cells.span(row_start + x_start, row_start + x_end) {
            cell.remove_shrouder(player_id);
        }
    }

    fn add_threat_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
        threat_value: u32,
        center_x: f32,
        center_y: f32,
        radius: f32,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;

        for x in x_start..=x_end {
            if let Some(cell) = self.get_cell_mut(x, y_pos as usize) {
                let amount = Self::scaled_affect_amount(
                    x as i32,
                    y_pos,
                    center_x,
                    center_y,
                    radius,
                    threat_value,
                );
                if amount > 0 {
                    cell.add_threat_value(player_id, amount);
                }
            }
        }
    }

    fn remove_threat_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
        threat_value: u32,
        center_x: f32,
        center_y: f32,
        radius: f32,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;

        for x in x_start..=x_end {
            if let Some(cell) = self.get_cell_mut(x, y_pos as usize) {
                let amount = Self::scaled_affect_amount(
                    x as i32,
                    y_pos,
                    center_x,
                    center_y,
                    radius,
                    threat_value,
                );
                if amount > 0 {
                    cell.remove_threat_value(player_id, amount);
                }
            }
        }
    }

    fn add_value_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
        value: u32,
        center_x: f32,
        center_y: f32,
        radius: f32,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;

        for x in x_start..=x_end {
            if let Some(cell) = self.get_cell_mut(x, y_pos as usize) {
                let amount =
                    Self::scaled_affect_amount(x as i32, y_pos, center_x, center_y, radius, value);
                if amount > 0 {
                    cell.add_cash_value(player_id, amount);
                }
            }
        }
    }

    fn remove_value_horizontal_line(
        &mut self,
        x_start: i32,
        x_end: i32,
        y_pos: i32,
        player_id: usize,
        value: u32,
        center_x: f32,
        center_y: f32,
        radius: f32,
    ) {
        if y_pos < 0 || y_pos >= self.height as i32 || x_start >= self.width as i32 || x_end < 0 {
            return;
        }

        let x_start = x_start.max(0) as usize;
        let x_end = (x_end.min(self.width as i32 - 1)) as usize;

        for x in x_start..=x_end {
            if let Some(cell) = self.get_cell_mut(x, y_pos as usize) {
                let amount =
                    Self::scaled_affect_amount(x as i32, y_pos, center_x, center_y, radius, value);
                if amount > 0 {
                    cell.remove_cash_value(player_id, amount);
                }
            }
        }
    }
}

/// Player mask type for team vision sharing
/// Matches C++ PlayerMaskType (typically u32 bitmask)
pub type PlayerMask = u32;

/// Helper function to check if a player is in a player mask
fn is_player_in_mask(player_id: u32, mask: PlayerMask) -> bool {
    (mask & (1 << player_id)) != 0
}

/// Sighting information for temporary shroud reveals
/// Matches C++ SightingInfo from PartitionManager.cpp
#[derive(Debug, Clone)]
struct SightingInfo {
    object_look: bool,
    /// World position of the reveal center
    where_pos: Coord3D,
    /// Reveal radius in world units
    how_far: f32,
    /// Player mask (which players can see)
    for_whom: PlayerMask,
    /// Frame when this reveal expires
    expiration_frame: u32,
}

/// A lock acquisition failure while crossing into the world-owned shroud state.
/// Callers keep their existing fail-open/fail-closed policy; this type only
/// reports that the explicit owner could not be observed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShroudAccessError {
    LockPoisoned,
}

impl std::fmt::Display for ShroudAccessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LockPoisoned => f.write_str("world shroud lock is poisoned"),
        }
    }
}

impl std::error::Error for ShroudAccessError {}

fn lock_shroud_manager(
    manager: &Arc<Mutex<ShroudManager>>,
) -> Result<std::sync::MutexGuard<'_, ShroudManager>, ShroudAccessError> {
    manager.lock().map_err(|_| ShroudAccessError::LockPoisoned)
}

/// Read-only visibility port for one world-owned shroud manager.
///
/// The handle is captured from the driving world (or constructed directly by
/// an isolated fixture). Cloning it never selects an ambient or active world;
/// every query remains pinned to the same instance.
#[derive(Clone)]
pub struct ShroudVisibility {
    manager: Arc<Mutex<ShroudManager>>,
}

impl ShroudVisibility {
    pub fn new(manager: Arc<Mutex<ShroudManager>>) -> Self {
        Self { manager }
    }

    /// C++ PartitionManager cell query for one player/position.
    pub fn cell_state(
        &self,
        player_id: u32,
        position: &Coord3D,
    ) -> Result<ShroudState, ShroudAccessError> {
        Ok(lock_shroud_manager(&self.manager)?.get_shroud_state(player_id, position))
    }

    /// Cached host-object shroud state for one player/object pair.
    pub fn host_object_status(
        &self,
        player_id: u32,
        object_id: ObjectID,
    ) -> Result<Option<ObjectShroudStatus>, ShroudAccessError> {
        Ok(lock_shroud_manager(&self.manager)?.get_host_object_shroud_status(player_id, object_id))
    }

    pub fn has_grid(&self) -> Result<bool, ShroudAccessError> {
        Ok(lock_shroud_manager(&self.manager)?.has_shroud_grid())
    }
}

/// Narrow mutation port for client-issued shroud operations.
///
/// This is deliberately limited to the operations the client/test fixtures
/// already perform; it is not a general mutable re-export of ShroudManager.
#[derive(Clone)]
pub struct ShroudControl {
    manager: Arc<Mutex<ShroudManager>>,
}

impl ShroudControl {
    pub fn new(manager: Arc<Mutex<ShroudManager>>) -> Self {
        Self { manager }
    }

    /// Replace this instance's match-local shroud state with a fresh manager,
    /// matching the test/new-game reset idiom `*manager = ShroudManager::new()`.
    pub fn reset(&self) -> Result<(), ShroudAccessError> {
        *lock_shroud_manager(&self.manager)? = ShroudManager::new();
        Ok(())
    }

    pub fn init_grid(&self, map_width: f32, map_height: f32) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?.init_shroud_grid(map_width, map_height);
        Ok(())
    }

    pub fn reveal(
        &self,
        center: &Coord3D,
        radius: f32,
        player_mask: PlayerMask,
    ) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?.do_shroud_reveal(center, radius, player_mask);
        Ok(())
    }

    pub fn undo_reveal(
        &self,
        center: &Coord3D,
        radius: f32,
        player_mask: PlayerMask,
    ) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?.undo_shroud_reveal(center, radius, player_mask);
        Ok(())
    }

    /// CHEAT_DESHROUD / local observer reveal. Domain rejection is ignored at
    /// the same point as the legacy caller; only lock failure is reported.
    pub fn reveal_map_for_player_permanently(
        &self,
        player_id: u32,
    ) -> Result<(), ShroudAccessError> {
        let _ = lock_shroud_manager(&self.manager)?
            .reveal_map_for_player_permanently(player_id);
        Ok(())
    }

    /// CHEAT_ENSHROUD applies undo-then-shroud while holding one world lock,
    /// preserving the legacy mutation order exactly.
    pub fn undo_reveal_and_shroud_map_for_player(
        &self,
        player_id: u32,
    ) -> Result<(), ShroudAccessError> {
        let mut shroud = lock_shroud_manager(&self.manager)?;
        let _ = shroud.undo_reveal_map_for_player_permanently(player_id);
        let _ = shroud.shroud_map_for_player(player_id);
        Ok(())
    }

    /// Refresh the local player's radar/frame bookkeeping with explicit frame,
    /// player index, and radar owner. The radar write lock is taken inside the
    /// shroud lock only when the original refresh would paint a grid.
    pub fn refresh_local_player(
        &self,
        frame: u32,
        local_index: PlayerIndex,
        radar: &Arc<RwLock<RadarSystem>>,
    ) -> Result<(), ShroudAccessError> {
        let mut shroud = lock_shroud_manager(&self.manager)?;
        let mut radar_guard = if local_index != PLAYER_INDEX_INVALID && shroud.has_shroud_grid() {
            radar.write().ok()
        } else {
            None
        };
        shroud.refresh_shroud_for_local_player_into(
            frame,
            local_index,
            radar_guard.as_deref_mut(),
        );
        Ok(())
    }

    pub fn set_host_object_status(
        &self,
        player_id: u32,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) -> Result<(), ShroudAccessError> {
        lock_shroud_manager(&self.manager)?
            .set_host_object_shroud_status(player_id, object_id, status);
        Ok(())
    }
}

/// ShroudManager - Tracks per-player object visibility
///
/// The driving world owns this visibility state for one game instance,
/// maintaining a cache of which objects are visible to each player.
const DENSE_OBJECT_VISIBILITY_LIMIT: usize = 8192;

#[inline]
fn encode_shroud_status(status: ObjectShroudStatus) -> u8 {
    (status as u8) + 1
}

#[inline]
fn decode_shroud_status(encoded: u8) -> Option<ObjectShroudStatus> {
    match encoded {
        1 => Some(ObjectShroudStatus::Invalid),
        2 => Some(ObjectShroudStatus::Clear),
        3 => Some(ObjectShroudStatus::PartialClear),
        4 => Some(ObjectShroudStatus::Fogged),
        5 => Some(ObjectShroudStatus::Shrouded),
        6 => Some(ObjectShroudStatus::InvalidButPreviousValid),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct DenseObjectVisibilitySlot {
    shroud_status: [u8; MAX_PLAYER_COUNT],
    vis_gen: [u32; MAX_PLAYER_COUNT],
    visible_mask: u16,
    explored_mask: u16,
    ever_seen_mask: u16,
}

impl Default for DenseObjectVisibilitySlot {
    fn default() -> Self {
        Self {
            shroud_status: [0; MAX_PLAYER_COUNT],
            vis_gen: [0; MAX_PLAYER_COUNT],
            visible_mask: 0,
            explored_mask: 0,
            ever_seen_mask: 0,
        }
    }
}

/// Generation-stamped flat per-object visibility table for `ObjectID < 8192`.
/// Eliminates per-frame `FxHashMap`/`FxHashSet` hashing & clearing across all
/// players while keeping full per-instance isolation (zero process globals).
#[derive(Clone)]
struct DenseObjectVisibility {
    slots: Vec<DenseObjectVisibilitySlot>,
    player_vis_gen: [u32; MAX_PLAYER_COUNT],
    visible_counts: [usize; MAX_PLAYER_COUNT],
    explored_counts: [usize; MAX_PLAYER_COUNT],
}

impl DenseObjectVisibility {
    fn new() -> Self {
        Self {
            slots: Vec::new(),
            player_vis_gen: [1; MAX_PLAYER_COUNT],
            visible_counts: [0; MAX_PLAYER_COUNT],
            explored_counts: [0; MAX_PLAYER_COUNT],
        }
    }

    #[inline]
    fn slot_mut(&mut self, object_id: ObjectID) -> Option<&mut DenseObjectVisibilitySlot> {
        let idx = object_id as usize;
        if idx >= DENSE_OBJECT_VISIBILITY_LIMIT {
            return None;
        }
        if idx >= self.slots.len() {
            self.slots.resize(idx + 1, DenseObjectVisibilitySlot::default());
        }
        Some(&mut self.slots[idx])
    }

    #[inline]
    fn clear_player_visibility(&mut self, player: usize) {
        let next = self.player_vis_gen[player].wrapping_add(1);
        if next == 0 {
            for slot in &mut self.slots {
                slot.vis_gen[player] = 0;
            }
            self.player_vis_gen[player] = 1;
        } else {
            self.player_vis_gen[player] = next;
        }
        self.visible_counts[player] = 0;
    }

    fn clear_visible_and_explored(&mut self) {
        for player in 0..MAX_PLAYER_COUNT {
            self.clear_player_visibility(player);
            self.explored_counts[player] = 0;
        }
        for slot in &mut self.slots {
            slot.explored_mask = 0;
        }
    }

    fn clear_all(&mut self) {
        self.slots.clear();
        self.player_vis_gen = [1; MAX_PLAYER_COUNT];
        self.visible_counts = [0; MAX_PLAYER_COUNT];
        self.explored_counts = [0; MAX_PLAYER_COUNT];
    }

    #[inline]
    fn mark_visible(&mut self, player: usize, object_id: ObjectID) -> bool {
        let stamp = self.player_vis_gen[player];
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        let bit = 1u16 << player;
        if slot.vis_gen[player] != stamp {
            slot.vis_gen[player] = stamp;
            slot.shroud_status[player] = 0;
            slot.visible_mask |= bit;
            self.visible_counts[player] += 1;
        } else if slot.visible_mask & bit == 0 {
            slot.visible_mask |= bit;
            self.visible_counts[player] += 1;
        }
        true
    }

    #[inline]
    fn mark_explored(&mut self, player: usize, object_id: ObjectID) -> bool {
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        let bit = 1u16 << player;
        if slot.explored_mask & bit == 0 {
            slot.explored_mask |= bit;
            self.explored_counts[player] += 1;
        }
        true
    }

    #[inline]
    fn set_shroud_status(
        &mut self,
        player: usize,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) -> bool {
        let stamp = self.player_vis_gen[player];
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        if slot.vis_gen[player] != stamp {
            slot.vis_gen[player] = stamp;
            slot.visible_mask &= !(1u16 << player);
        }
        slot.shroud_status[player] = encode_shroud_status(status);
        true
    }

    #[inline]
    fn set_vision_status(
        &mut self,
        player: usize,
        object_id: ObjectID,
        status: ObjectShroudStatus,
        mark_visible: bool,
        mark_explored: bool,
    ) -> bool {
        let idx = object_id as usize;
        if idx >= DENSE_OBJECT_VISIBILITY_LIMIT {
            return false;
        }
        if idx >= self.slots.len() {
            self.slots.resize(idx + 1, DenseObjectVisibilitySlot::default());
        }
        let stamp = self.player_vis_gen[player];
        let slot = &mut self.slots[idx];
        let bit = 1u16 << player;
        if slot.vis_gen[player] != stamp {
            slot.vis_gen[player] = stamp;
            if mark_visible {
                slot.visible_mask |= bit;
                self.visible_counts[player] += 1;
            } else {
                slot.visible_mask &= !bit;
            }
        } else if mark_visible && (slot.visible_mask & bit) == 0 {
            slot.visible_mask |= bit;
            self.visible_counts[player] += 1;
        }
        slot.shroud_status[player] = encode_shroud_status(status);
        if mark_explored && (slot.explored_mask & bit) == 0 {
            slot.explored_mask |= bit;
            self.explored_counts[player] += 1;
        }
        true
    }

    #[inline]
    fn get_shroud_status(&self, player: usize, object_id: ObjectID) -> Option<ObjectShroudStatus> {
        let slot = self.slots.get(object_id as usize)?;
        (slot.vis_gen[player] == self.player_vis_gen[player])
            .then(|| decode_shroud_status(slot.shroud_status[player]))
            .flatten()
    }

    #[inline]
    fn is_visible(&self, player: usize, object_id: ObjectID) -> bool {
        self.slots.get(object_id as usize).is_some_and(|slot| {
            slot.vis_gen[player] == self.player_vis_gen[player]
                && (slot.visible_mask & (1u16 << player)) != 0
        })
    }

    #[inline]
    fn is_explored(&self, player: usize, object_id: ObjectID) -> bool {
        self.slots
            .get(object_id as usize)
            .is_some_and(|slot| (slot.explored_mask & (1u16 << player)) != 0)
    }

    #[inline]
    fn ever_seen_mask(&self, object_id: ObjectID) -> PlayerMask {
        self.slots
            .get(object_id as usize)
            .map_or(0, |slot| slot.ever_seen_mask as PlayerMask)
    }

    #[inline]
    fn set_ever_seen_mask(&mut self, object_id: ObjectID, seen: PlayerMask) -> bool {
        if seen == 0 {
            if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
                if let Some(slot) = self.slots.get_mut(object_id as usize) {
                    slot.ever_seen_mask = 0;
                }
                return true;
            }
            return false;
        }
        let Some(slot) = self.slot_mut(object_id) else {
            return false;
        };
        slot.ever_seen_mask = seen as u16;
        true
    }

    fn forget(&mut self, object_id: ObjectID) -> bool {
        let idx = object_id as usize;
        if idx >= DENSE_OBJECT_VISIBILITY_LIMIT {
            return false;
        }
        if let Some(slot) = self.slots.get_mut(idx) {
            for player in 0..MAX_PLAYER_COUNT {
                let bit = 1u16 << player;
                if slot.vis_gen[player] == self.player_vis_gen[player]
                    && (slot.visible_mask & bit) != 0
                {
                    self.visible_counts[player] = self.visible_counts[player].saturating_sub(1);
                }
                if (slot.explored_mask & bit) != 0 {
                    self.explored_counts[player] = self.explored_counts[player].saturating_sub(1);
                }
            }
            *slot = DenseObjectVisibilitySlot::default();
        }
        true
    }
}

#[derive(Clone)]
pub struct ShroudManager {
    /// Dense per-object visibility/shroud table for `ObjectID < 8192`.
    dense_visibility: DenseObjectVisibility,
    /// Overflow visible objects (`ObjectID >= 8192`) for each player.
    player_visible_objects: Vec<FxHashSet<ObjectID>>,

    /// Overflow explored objects (`ObjectID >= 8192`) for each player.
    player_explored_objects: Vec<FxHashSet<ObjectID>>,
    /// Overflow C++ `PartitionData::m_shroudedness` for host objects (`ObjectID >= 8192`).
    host_object_shroud: Vec<FxHashMap<ObjectID, ObjectShroudStatus>>,
    /// Overflow C++ `PartitionData::m_everSeenByPlayer` for host objects (`ObjectID >= 8192`).
    host_object_ever_seen: FxHashMap<ObjectID, PlayerMask>,

    /// Grid-based shroud for spatial queries
    shroud_grid: Option<ShroudGrid>,
    /// Bumped whenever the shroud grid is replaced/cleared or a host object is forgotten.
    grid_epoch: u64,

    /// Last frame when visibility was updated
    last_update_frame: u32,

    /// Whether at least one update has run
    has_updated_once: bool,

    /// Main host vision has completed on this manager; never shared across games.
    host_vision_ready: bool,

    /// Last frame when full vision recalculation occurred
    last_vision_recalc_frame: u32,

    /// Frame interval between updates (default 2 for 15 Hz updates at 30 Hz logic)
    update_interval: u32,

    /// Frame interval for full vision recalculation (default 10 frames)
    vision_recalc_interval: u32,

    /// Queue of pending shroud reveals that need to be undone
    /// Matches C++ m_pendingUndoShroudReveals from PartitionManager
    pending_undo_shroud_reveals: VecDeque<SightingInfo>,

    /// Players queued for one-shot full reveal before grid initialization.
    pending_full_reveal_players: HashSet<u32>,

    /// Players queued for permanent full reveal before grid initialization.
    pending_permanent_reveal_players: HashSet<u32>,
}

impl ShroudManager {
    /// Validate a snapshot against a candidate extent without allocating cells.
    pub fn validate_snapshot_for_extent(
        &self,
        snapshot: &ShroudSnapshot,
        origin: [f32; 2],
        width: f32,
        height: f32,
        cell_size: f32,
    ) -> Result<(), String> {
        // An empty manager checks all payload limits without comparing its grid.
        ShroudManager::new().validate_snapshot_geometry(snapshot)?;
        if let Some(grid) = &snapshot.grid {
            let (expected_width, expected_height, expected_cell_size, _) =
                ShroudGrid::dimensions_for_extent(origin, width, height, cell_size)?;
            if grid.width as usize != expected_width
                || grid.height as usize != expected_height
                || grid.cell_size != expected_cell_size
            {
                return Err("shroud snapshot geometry differs from receiving map grid".into());
            }
        }
        Ok(())
    }
    pub fn mark_host_vision_ready(&mut self) {
        self.host_vision_ready = true;
    }

    pub fn host_vision_ready(&self) -> bool {
        self.host_vision_ready
    }

    /// Returns true if the shroud grid has been initialized.
    pub fn has_shroud_grid(&self) -> bool {
        self.shroud_grid.is_some()
    }

    /// C++ `PartitionManager::crc` / `PartitionCell::crc` (`PartitionManager.cpp:4541, 1473`).
    /// Walks every initialized partition cell in row-major order and writes
    /// `m_shroudLevel[MAX_PLAYER_COUNT]` (packed `i16` pairs, one transfer),
    /// `m_cellX`, and `m_cellY`.
    pub fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        let Some(grid) = &self.shroud_grid else {
            return;
        };
        grid.cells.write_crc(grid.width, crc);
    }

    /// Grid dimensions when initialized: `(width_cells, height_cells, cell_size_world)`.
    ///
    /// Used by presentation FOW grid snapshots for terrain / minimap overlay sizing.
    pub fn grid_dimensions(&self) -> Option<(usize, usize, f32)> {
        self.shroud_grid
            .as_ref()
            .map(|g| (g.width, g.height, g.cell_size))
    }

    /// Ground-plane origin owned by the admitted map, not serialized counters.
    pub fn grid_world_origin(&self) -> Option<[f32; 2]> {
        self.shroud_grid.as_ref().map(|grid| grid.world_origin_xy)
    }

    /// Count the driving map's footprint cells for C++ object-shroud mixing.
    /// Off-map cells have no COIs (PartitionManager.cpp:1619-1622). An
    /// uninitialized map likewise contributes no cells; never consult another
    /// world's partition or clone mutable grid state to answer this query.
    pub fn count_footprint_cells(
        &self,
        player_id: u32,
        cells: &[(i32, i32)],
    ) -> PartitionCellShroudCounts {
        let mut counts = PartitionCellShroudCounts::default();
        let Some(grid) = self.shroud_grid.as_ref() else {
            return counts;
        };
        let player = player_id as usize;
        if player >= MAX_PLAYER_COUNT {
            return counts;
        }
        for &(x, y) in cells {
            if let Some(cell) = grid.get_cell(x as usize, y as usize) {
                cell.shroud_levels[player].count(&mut counts);
            }
        }
        counts
    }

    /// Count one footprint for several viewers, resolving each cell once.
    pub fn count_footprint_cells_for_players(
        &self,
        cells: &[(i32, i32)],
        players: PlayerMask,
    ) -> [PartitionCellShroudCounts; MAX_PLAYER_COUNT] {
        let mut counts = [PartitionCellShroudCounts::default(); MAX_PLAYER_COUNT];
        let Some(grid) = self.shroud_grid.as_ref() else { return counts };
        let players = players & ((1 << MAX_PLAYER_COUNT) - 1);
        if players == 0 {
            return counts;
        }

        if let &[(x, y)] = cells {
            if let Some(cell) = grid.get_cell(x as usize, y as usize) {
                let mut pending = players;
                while pending != 0 {
                    let viewer = pending.trailing_zeros() as usize;
                    pending &= pending - 1;
                    cell.shroud_levels[viewer].count(&mut counts[viewer]);
                }
            }
            return counts;
        }

        for chunk in cells.chunks(15) {
            let mut packed = 0;
            let mut total = 0;
            for &(x, y) in chunk {
                if let Some(cell) = grid.get_cell(x as usize, y as usize) {
                    packed += cell.packed_shroud_counts;
                    total += 1;
                }
            }
            let mut pending = players;
            while pending != 0 {
                let viewer = pending.trailing_zeros() as usize;
                pending &= pending - 1;
                let lane = (packed >> (viewer * 8)) as u8;
                let count = &mut counts[viewer];
                count.total += total;
                count.shrouded += usize::from(lane & 0x0f);
                count.fogged += usize::from(lane >> 4);
            }
        }
        counts
    }

    /// Compact per-cell shroud state for one player (row-major `y * width + x`).
    ///
    /// Values are [`ShroudState`] discriminants: `0=Hidden`, `1=Explored`, `2=Visible`.
    /// Returns `None` when the grid is not initialized or `player_id` is invalid.
    ///
    /// Fail-closed vs full SAGE dirty-rect streaming — full grid copy for presentation.
    pub fn snapshot_grid_for_player(&self, player_id: u32) -> Option<Vec<u8>> {
        let player_id = player_id as usize;
        if player_id >= MAX_PLAYER_COUNT {
            return None;
        }
        let grid = self.shroud_grid.as_ref()?;
        Some(
            grid.cells
                .iter()
                .map(|cell| cell.shroud_levels[player_id].get_shroud_status() as u8)
                .collect(),
        )
    }

    /// Freeze compact row-major cell statuses for the driving presentation.
    /// Shares unchanged bytes across presents and keeps older frames immutable.
    pub fn presentation_grid_cells(
        &mut self,
        player_id: u32,
        fully_visible: bool,
    ) -> Option<Arc<[u8]>> {
        let grid = self.shroud_grid.as_mut()?;
        if fully_visible {
            return Some(grid.presentation_clear_cells.get_or_insert_with(|| {
                vec![ShroudState::Visible as u8; grid.cells.len()].into()
            }).clone());
        }
        let player_id = player_id as usize;
        if player_id >= MAX_PLAYER_COUNT {
            return None;
        }
        if let Some((viewer, cells)) = &grid.presentation_cells {
            if *viewer == player_id {
                return Some(cells.clone());
            }
        }
        let cells: Arc<[_]> = grid.cells.iter()
            .map(|cell| cell.get_shroud_status(player_id) as u8)
            .collect();
        grid.presentation_cells = Some((player_id, cells.clone()));
        Some(cells)
    }

    /// Capture the exact persistent shroud payload used by save/load.
    ///
    /// This is intentionally separate from `snapshot_grid_for_player`, which
    /// exposes only a derived presentation status and cannot round-trip the
    /// C++ counter state for overlapping lookers or active shroud generators.
    pub fn snapshot_state(&self) -> ShroudSnapshot {
        let grid = self.shroud_grid.as_ref().map(|grid| ShroudGridSnapshot {
            width: grid.width as u32,
            height: grid.height as u32,
            cell_size: grid.cell_size,
            cells: grid
                .cells
                .iter()
                .map(|cell| ShroudCellSnapshot {
                    current_shroud: std::array::from_fn(|player_id| {
                        cell.shroud_levels[player_id].current_shroud
                    }),
                    active_shroud_level: std::array::from_fn(|player_id| {
                        cell.shroud_levels[player_id].active_shroud_level
                    }),
                })
                .collect(),
        });

        let mut pending_full_reveal_players: Vec<_> =
            self.pending_full_reveal_players.iter().copied().collect();
        pending_full_reveal_players.sort_unstable();
        let mut pending_permanent_reveal_players: Vec<_> = self
            .pending_permanent_reveal_players
            .iter()
            .copied()
            .collect();
        pending_permanent_reveal_players.sort_unstable();

        ShroudSnapshot {
            grid,
            pending_undo_shroud_reveals: self
                .pending_undo_shroud_reveals
                .iter()
                .map(|sighting| ShroudPendingUndoRevealSnapshot {
                    where_pos: sighting.where_pos.to_array(),
                    how_far: sighting.how_far,
                    for_whom: sighting.for_whom,
                    object_look: sighting.object_look,
                    expiration_frame: sighting.expiration_frame,
                })
                .collect(),
            // The GameLogic partition mirror queue is owned by the driving
            // world, not this manager; the world save path captures and
            // restores it alongside this snapshot.
            partition_grid_pending_undo_reveals: Vec::new(),
            pending_full_reveal_players,
            pending_permanent_reveal_players,
        }
    }

    /// Install an exact persistent shroud payload after a map has been staged.
    ///
    /// The derived object visibility sets and update cadence are cleared, then
    /// the radar is refreshed from the restored cell counters.  A malformed
    /// grid is rejected before replacing any current state so a staged load
    /// can roll back without a partially installed singleton.
    pub fn replace_state(
        &mut self,
        snapshot: &ShroudSnapshot,
        frame: u32,
        local_index: PlayerIndex,
        radar: Option<&mut RadarSystem>,
    ) -> Result<(), String> {
        self.replace_state_owned(snapshot, frame)?;
        self.refresh_shroud_for_local_player_into(frame, local_index, radar);
        Ok(())
    }

    /// Validate saved grid shape against this receiving map before any world
    /// mutation. The wire omits origin; an admitted map supplies that origin.
    pub fn validate_snapshot_geometry(&self, snapshot: &ShroudSnapshot) -> Result<(), String> {
        if let Some(grid) = &snapshot.grid {
            let width = usize::try_from(grid.width)
                .map_err(|_| "shroud snapshot width is not representable".to_string())?;
            let height = usize::try_from(grid.height)
                .map_err(|_| "shroud snapshot height is not representable".to_string())?;
            if width == 0 || height == 0 {
                return Err("shroud snapshot grid dimensions must be non-zero".to_string());
            }
            if !grid.cell_size.is_finite() || grid.cell_size <= 0.0 {
                return Err("shroud snapshot cell size is invalid".to_string());
            }
            let expected_cells = width
                .checked_mul(height)
                .ok_or_else(|| "shroud snapshot grid dimensions overflow".to_string())?;
            if expected_cells > MAX_SHROUD_GRID_CELLS {
                return Err("shroud snapshot exceeds supported cell allocation".into());
            }
            if let Some(receiving) = self.shroud_grid.as_ref() {
                if width != receiving.width
                    || height != receiving.height
                    || grid.cell_size != receiving.cell_size
                {
                    return Err("shroud snapshot geometry differs from receiving map grid".into());
                }
            }
            if grid.cells.len() != expected_cells {
                return Err(format!(
                    "shroud snapshot has {} cells, expected {expected_cells}",
                    grid.cells.len()
                ));
            }
        }
        Ok(())
    }

    /// Restore the supplied owner only; callers paint their radar explicitly.
    pub fn replace_state_owned(
        &mut self,
        snapshot: &ShroudSnapshot,
        frame: u32,
    ) -> Result<(), String> {
        self.validate_snapshot_geometry(snapshot)?;
        let restored_grid = if let Some(grid) = &snapshot.grid {
            let width = grid.width as usize;
            let height = grid.height as usize;
            let cells = grid
                .cells
                .iter()
                .map(|snapshot_cell| {
                    let shroud_levels = std::array::from_fn(|player_id| CellShroudLevel {
                        current_shroud: snapshot_cell.current_shroud[player_id],
                        active_shroud_level: snapshot_cell.active_shroud_level[player_id],
                    });
                    let packed_shroud_counts = u128::from_le_bytes(shroud_levels.map(|level| {
                        PartitionCell::packed_shroud_count(level.get_shroud_status())
                    }));
                    PartitionCell {
                        shroud_levels,
                        packed_shroud_counts,
                        // C++ PartitionCell::xfer does not persist threat/cash
                        // values. Those are rebuilt by the active simulation.
                        threat_values: [0; MAX_PLAYER_COUNT],
                        cash_values: [0; MAX_PLAYER_COUNT],
                    }
                })
                .collect();
            Some(ShroudGrid {
                // C++ xfers into a grid initialized from the staged map. The
                // original wire format carries counters, not another extent.
                world_origin_xy: self.grid_world_origin().unwrap_or([0.0, 0.0]),
                width,
                height,
                cell_size: grid.cell_size,
                cells: cells::Cells::restored(cells),
                sight_terrain: self.shroud_grid.as_ref()
                    .filter(|g| g.width == width && g.height == height && g.cell_size == grid.cell_size)
                    .and_then(|g| g.sight_terrain.clone()),
                radar_sources: Default::default(),
                presentation_cells: None,
                presentation_clear_cells: None,
                cell_status_revision: 1,
            })
        } else {
            None
        };

        let mut pending_undo_shroud_reveals =
            VecDeque::with_capacity(snapshot.pending_undo_shroud_reveals.len());
        for sighting in &snapshot.pending_undo_shroud_reveals {
            if sighting
                .where_pos
                .iter()
                .any(|component| !component.is_finite())
                || !sighting.how_far.is_finite()
                || sighting.how_far < 0.0
            {
                return Err("shroud snapshot contains an invalid pending reveal".to_string());
            }
            pending_undo_shroud_reveals.push_back(SightingInfo {
                object_look: sighting.object_look,
                where_pos: Coord3D::from_array(sighting.where_pos),
                how_far: sighting.how_far,
                for_whom: sighting.for_whom,
                expiration_frame: sighting.expiration_frame,
            });
        }

        let pending_full_reveal_players =
            Self::validated_pending_player_set(&snapshot.pending_full_reveal_players)?;
        let pending_permanent_reveal_players =
            Self::validated_pending_player_set(&snapshot.pending_permanent_reveal_players)?;

        self.shroud_grid = restored_grid;
        self.grid_epoch = self.grid_epoch.wrapping_add(1);
        self.pending_undo_shroud_reveals = pending_undo_shroud_reveals;
        self.pending_full_reveal_players = pending_full_reveal_players;
        self.pending_permanent_reveal_players = pending_permanent_reveal_players;
        self.dense_visibility.clear_visible_and_explored();
        for visible in &mut self.player_visible_objects {
            visible.clear();
        }
        for explored in &mut self.player_explored_objects {
            explored.clear();
        }
        self.force_update();
        self.last_update_frame = frame;
        self.last_vision_recalc_frame = frame;
        self.has_updated_once = true;
        Ok(())
    }

    fn validated_pending_player_set(players: &[u32]) -> Result<HashSet<u32>, String> {
        let mut result = HashSet::with_capacity(players.len());
        for &player_id in players {
            if (player_id as usize) >= MAX_PLAYER_COUNT {
                return Err(format!(
                    "shroud snapshot contains invalid pending player {player_id}"
                ));
            }
            if !result.insert(player_id) {
                return Err(format!(
                    "shroud snapshot contains duplicate pending player {player_id}"
                ));
            }
        }
        Ok(result)
    }

    /// Create a new ShroudManager
    pub fn new() -> Self {
        // Pre-allocate visible object sets for all players
        let player_visible_objects = vec![FxHashSet::default(); MAX_PLAYER_COUNT];
        let player_explored_objects = vec![FxHashSet::default(); MAX_PLAYER_COUNT];
        let host_object_shroud = vec![FxHashMap::default(); MAX_PLAYER_COUNT];
        let host_object_ever_seen = FxHashMap::default();

        ShroudManager {
            dense_visibility: DenseObjectVisibility::new(),
            player_visible_objects,
            player_explored_objects,
            host_object_shroud,
            host_object_ever_seen,
            shroud_grid: None,
            grid_epoch: 1,
            last_update_frame: 0,
            has_updated_once: false,
            host_vision_ready: false,
            last_vision_recalc_frame: 0,
            update_interval: DEFAULT_UPDATE_INTERVAL,
            vision_recalc_interval: VISION_RECALC_INTERVAL,
            pending_undo_shroud_reveals: VecDeque::new(),
            pending_full_reveal_players: HashSet::new(),
            pending_permanent_reveal_players: HashSet::new(),
        }
    }

    /// Initialize shroud grid with map dimensions
    ///
    /// Should be called after map is loaded with actual map dimensions
    pub fn init_shroud_grid(&mut self, map_width: f32, map_height: f32) {
        self.init_shroud_grid_at_origin([0.0, 0.0], map_width, map_height);
    }

    /// Read the map once per grid. Terrain is immutable for the lifetime
    /// of a stamp so a delayed unlook traverses exactly the cells it added.
    pub fn needs_sight_terrain(&self) -> bool {
        self.shroud_grid
            .as_ref()
            .is_some_and(|g| g.sight_terrain.is_none())
    }

    pub fn sample_sight_terrain(&mut self, sample: impl Fn(f32, f32) -> (f32, bool)) {
        let Some(grid) = self.shroud_grid.as_mut() else {
            return;
        };
        grid.sight_terrain.get_or_insert_with(|| {
            let mut data = Vec::with_capacity(grid.width * grid.height);
            for y in 0..grid.height {
                for x in 0..grid.width {
                    data.push(sample(
                        grid.world_origin_xy[0] + (x as f32 + 0.5) * grid.cell_size,
                        grid.world_origin_xy[1] + (y as f32 + 0.5) * grid.cell_size,
                    ));
                }
            }
            Arc::new(SightTerrain::new(data, grid.width, grid.height, grid.cell_size))
        });
    }

    pub fn object_look(&mut self, center: &Coord3D, radius: f32, mask: PlayerMask) {
        self.stamp_object_sight(center, radius, mask, true);
    }

    fn stamp_object_sight(&mut self, center: &Coord3D, radius: f32, mask: PlayerMask, add: bool) {
        let Some(grid) = self.shroud_grid.as_mut() else {
            return;
        };
        let (x, y) = grid.world_to_signed_cell(center);
        let Some(data) = grid
            .sight_terrain
            .as_ref()
            .filter(|_| x >= 0 && y >= 0 && x < grid.width as i32 && y < grid.height as i32)
        else {
            if add {
                self.do_shroud_reveal(center, radius, mask)
            } else {
                self.undo_shroud_reveal(center, radius, mask)
            }
            return;
        };
        let (w, h) = (grid.width, grid.height);
        let mut changed = [false; MAX_PLAYER_COUNT];
        let cell_size = grid.cell_size;
        let range = grid.world_to_cell_dist(radius);
        let terrain = data;
        let data = &terrain.samples;
        let origin = data[y as usize * w + x as usize];
        let eye = center.z.max(origin.0) + 4.;
        let clear = terrain.unobstructed(x as usize, y as usize, range as usize, eye);
        DiscreteCircle::draw_circle_at(x, y, range, |left, right, row| {
            let left = left.max(0);
            let right = right.min(w as i32 - 1);
            if row < 0 || row >= h as i32 || left > right {
                return;
            }
            let offset = row as usize * w;
            if clear {
                let line = grid.cells.span(offset + left as usize, offset + right as usize);
                let mut players = mask;
                while players != 0 {
                    let p = players.trailing_zeros() as usize;
                    players &= players - 1;
                    if p < MAX_PLAYER_COUNT {
                        for cell in &mut *line {
                            changed[p] |= if add { cell.add_looker(p) } else { cell.remove_looker(p) };
                        }
                    }
                }
                return;
            }
            'columns: for col in left..=right {
                let dx = col - x;
                let dy = row - y;
                let steps = dx.abs().max(dy.abs());
                let mut prev = origin;
                for i in 1..=steps {
                    let u = x + (dx * i + dx.signum() * (steps / 2)) / steps;
                    let v = y + (dy * i + dy.signum() * (steps / 2)) / steps;
                    let next = data[v as usize * w + u as usize];
                    if next.0 > eye && SightTerrain::blocks(prev, next, cell_size) {
                        continue 'columns;
                    }
                    prev = next;
                }
                let cell = grid.cells.edit(row as usize * w + col as usize);
                let mut players = mask;
                while players != 0 {
                    let p = players.trailing_zeros() as usize;
                    players &= players - 1;
                    if p < MAX_PLAYER_COUNT {
                        changed[p] |= if add {
                            cell.add_looker(p)
                        } else {
                            cell.remove_looker(p)
                        };
                    }
                }
            }
        });
        for (p, dirty) in changed.into_iter().enumerate() {
            grid.invalidate_cell_status_views(p, dirty);
        }
    }

    pub fn queue_object_unlook(
        &mut self,
        center: &Coord3D,
        radius: f32,
        mask: PlayerMask,
        duration: u32,
        frame: u32,
    ) {
        self.pending_undo_shroud_reveals.push_back(SightingInfo {
            where_pos: *center,
            how_far: radius,
            for_whom: mask,
            expiration_frame: frame.wrapping_add(duration),
            object_look: true,
        });
    }

    /// Initialize from this map's admitted C++ XY extent (Rust XZ).
    pub fn init_shroud_grid_at_origin(
        &mut self,
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
    ) {
        self.init_shroud_grid_at_origin_with_cell_size(
            world_origin_xy,
            map_width,
            map_height,
            SHROUD_GRID_CELL_SIZE,
        )
        .expect("valid compatibility shroud grid geometry");
    }

    /// Admit one map's actual geometry without publishing another grid owner.
    /// Validation/allocation finish before replacing cells or draining reveals.
    pub fn init_shroud_grid_at_origin_with_cell_size(
        &mut self,
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<(), String> {
        let replacement =
            Self::prepare_shroud_grid(world_origin_xy, map_width, map_height, cell_size)?;
        self.install_prepared_shroud_grid(replacement);
        Ok(())
    }

    /// Allocate and validate the replacement before mutating a live owner.
    pub fn prepare_shroud_grid(
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<PreparedShroudGrid, String> {
        ShroudGrid::new(world_origin_xy, map_width, map_height, cell_size).map(PreparedShroudGrid)
    }

    /// Install the prepared grid at the original partition reset point.
    pub fn install_prepared_shroud_grid(&mut self, replacement: PreparedShroudGrid) {
        self.shroud_grid = Some(replacement.0);
        self.grid_epoch = self.grid_epoch.wrapping_add(1);

        if let Some(grid) = self.shroud_grid.as_mut() {
            for player_id in self.pending_full_reveal_players.drain() {
                if (player_id as usize) < MAX_PLAYER_COUNT {
                    grid.reveal_map_for_player(player_id as usize);
                }
            }
            for player_id in self.pending_permanent_reveal_players.drain() {
                if (player_id as usize) < MAX_PLAYER_COUNT {
                    grid.reveal_map_for_player_permanently(player_id as usize);
                }
            }
        }

        if let Some(grid) = &self.shroud_grid {
            debug!(
                "Initialized shroud grid: {}x{} cells, origin {:?}, cell {}",
                grid.width, grid.height, grid.world_origin_xy, grid.cell_size
            );
        }
    }

    /// Update visibility information for all players
    ///
    /// This method is called every game frame from GameLogic's post-update phase.
    /// It updates which objects are visible to each player based on:
    /// - Vision range of player-controlled units
    /// - Line-of-sight checks
    /// - Object positions and existence
    ///
    /// # Performance Note
    ///
    /// For optimization, visibility is cached and updated less frequently than
    /// every frame. The default interval is 2 frames, giving 15 Hz updates at 30 FPS logic.
    /// Full vision recalculation occurs every 10 frames as required.
    ///
    /// # Arguments
    ///
    /// * `frame` - Current logic frame number
    /// * `world` - Read-side view of the driving world's objects and terrain
    pub fn update(&mut self, frame: u32, world: &dyn ShroudWorldQueries) -> Result<(), String> {
        // Check if we need a full vision recalculation (every 10 frames)
        let needs_vision_recalc =
            frame.saturating_sub(self.last_vision_recalc_frame) >= self.vision_recalc_interval;

        // Only update at configured interval (or force update on vision recalc)
        if self.has_updated_once
            && !needs_vision_recalc
            && frame.saturating_sub(self.last_update_frame) < self.update_interval
        {
            return Ok(());
        }

        trace!(
            "ShroudManager::update(frame={}): Full visibility recalculation (vision_recalc={})",
            frame, needs_vision_recalc
        );

        self.last_update_frame = frame;
        self.has_updated_once = true;

        // NOTE: No need to "downgrade" cells with counter-based system.
        // The counter system automatically transitions cells from CLEAR -> FOGGED
        // when lookers are removed in the next vision recalculation.

        // Clear current visibility state (explored objects persist)
        for player in 0..MAX_PLAYER_COUNT {
            self.dense_visibility.clear_player_visibility(player);
            if !self.player_visible_objects[player].is_empty() {
                self.player_visible_objects[player].clear();
            }
        }

        // Acquire the object scope at the original ObjectManager read-lock
        // position; a refusal ends the update after the sets were cleared.
        let object_scope = world.acquire_object_scope()?;
        let object_scope = &*object_scope;

        // Process pending temporary shroud reveals (expire old ones)
        self.process_pending_undo_shroud_reveals(frame);

        // For each player, determine which objects are visible.
        // C++ parity: terrain shroud lookers are owned by the per-object
        // look/unlook cycle (`Object::handleShroud`, Object.cpp:4779-4784,
        // driven by PartitionData cell changes); this pass only refreshes
        // object visibility + explored sets.
        for player_id in 0..MAX_PLAYER_COUNT {
            if let Err(e) = self.update_visibility_for_player(player_id as u32, object_scope) {
                debug!(
                    "Failed to update visibility for player {}: {}",
                    player_id, e
                );
                // Continue with other players on error
            }
        }

        if needs_vision_recalc {
            self.last_vision_recalc_frame = frame;
        }

        Ok(())
    }

    /// Update visibility for a specific player
    ///
    /// For a given player, this method:
    /// 1. Gets all units owned by the player
    /// 2. For each unit, determines what it can see
    /// 3. Aggregates visible objects into a per-player cache
    ///
    /// # Faithful to C++
    ///
    /// Mirrors C++ Vision::update_shroud_for_player() behavior:
    /// - Identifies player-controlled units via team ownership
    /// - Checks each unit's shroud-clearing range (pure radius, no line-of-sight)
    /// - Aggregates visible objects per player
    /// - Updates shroud state for rendering
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `world` - Read-side view of the driving world's objects and terrain
    fn update_visibility_for_player(
        &mut self,
        player_id: u32,
        world: &dyn ShroudWorldQueries,
    ) -> Result<(), String> {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return Err(format!("Invalid player ID: {}", player_id));
        }

        trace!(
            "ShroudManager::update_visibility_for_player(player_id={})",
            player_id
        );

        // Get all objects owned by this player (their units and structures)
        let mut viewer_ids = world.objects_owned_by_player(player_id);

        // Add any "spied" viewers: units belonging to other players whose vision is shared to us.
        // This mirrors C++ SpyVision behavior (enemy units act as lookers for the spying player).
        let all_object_ids = world.all_object_ids();
        for obj_id in &all_object_ids {
            if world.is_vision_spied_by_player(*obj_id, player_id) {
                viewer_ids.push(*obj_id);
            }
        }

        viewer_ids.sort_unstable();
        viewer_ids.dedup();

        if viewer_ids.is_empty() {
            // Player has no units, can't see anything
            trace!("Player {} has no units, clearing visibility", player_id);
            let idx = player_id as usize;
            self.dense_visibility.clear_player_visibility(idx);
            if !self.player_visible_objects[idx].is_empty() {
                self.player_visible_objects[idx].clear();
            }
            return Ok(());
        }

        // For each unit owned by the player, check what it can see
        let player_idx = player_id as usize;
        for viewer_id in viewer_ids {
            let Some(sight) = world.object_sight(viewer_id) else {
                continue;
            };
            let viewer_pos = sight.position;
            let viewer_shroud_range = sight.shroud_clearing_range;
            for target_id in &all_object_ids {
                if *target_id == viewer_id {
                    if !self.dense_visibility.mark_visible(player_idx, *target_id) {
                        self.player_visible_objects[player_idx].insert(*target_id);
                    }
                    continue;
                }
                let Some(target_sight) = world.object_sight(*target_id) else {
                    continue;
                };
                let target_pos = target_sight.position;
                let dx = viewer_pos.x - target_pos.x;
                let dy = viewer_pos.y - target_pos.y;
                let distance = (dx * dx + dy * dy).sqrt();
                // C++ Object::look() (Object.cpp:4909-5005) reveals a pure
                // radius circle with no line-of-sight gate; object status
                // derives only from cell shroud (PartitionManager.cpp:1604-1614).
                if distance <= viewer_shroud_range {
                    if !self.dense_visibility.mark_visible(player_idx, *target_id) {
                        self.player_visible_objects[player_idx].insert(*target_id);
                    }
                }
            }
        }

        trace!(
            "Player {} can see {} objects",
            player_id,
            self.dense_visibility.visible_counts[player_idx]
                + self.player_visible_objects[player_idx].len()
        );

        Ok(())
    }
    /// Check if a player can see a specific object
    ///
    /// This is the primary query method used by rendering and AI systems
    /// to determine whether an object should be visible to a player.
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `object_id` - Which object
    ///
    /// # Returns
    ///
    /// `true` if the object is visible to this player, `false` otherwise
    pub fn can_see_object(&self, player_id: u32, object_id: ObjectID) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false; // Invalid player
        }
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.is_visible(idx, object_id)
        } else {
            self.player_visible_objects[idx].contains(&object_id)
        }
    }

    /// Get all visible objects for a player
    ///
    /// Returns a snapshot of currently visible objects. This is used for:
    /// - Rendering visible units
    /// - AI target selection
    /// - UI information display
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    ///
    /// # Returns
    ///
    /// Vector of object IDs visible to this player
    pub fn get_visible_objects(&self, player_id: u32) -> Vec<ObjectID> {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return Vec::new();
        }
        let expected =
            self.dense_visibility.visible_counts[idx] + self.player_visible_objects[idx].len();
        let mut out = Vec::with_capacity(expected);
        if self.dense_visibility.visible_counts[idx] > 0 {
            let stamp = self.dense_visibility.player_vis_gen[idx];
            let bit = 1u16 << idx;
            for (id, slot) in self.dense_visibility.slots.iter().enumerate() {
                if slot.vis_gen[idx] == stamp && (slot.visible_mask & bit) != 0 {
                    out.push(id as ObjectID);
                }
            }
        }
        out.extend(self.player_visible_objects[idx].iter().copied());
        out
    }

    /// O(1) "is any object currently visible" probe.
    ///
    /// Same semantics as `!get_visible_objects(player_id).is_empty()` without
    /// materializing the snapshot Vec — hot presentation paths call this per
    /// object per frame and must not allocate.
    pub fn has_any_visible_object(&self, player_id: u32) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false;
        }
        self.dense_visibility.visible_counts[idx] > 0
            || !self.player_visible_objects[idx].is_empty()
    }

    /// Set the visibility update interval
    ///
    /// Controls how frequently visibility is recalculated. Lower values mean
    /// more frequent updates but higher CPU cost. Default is 2 frames.
    ///
    /// # Arguments
    ///
    /// * `interval` - Frames between visibility updates (minimum 1)
    pub fn set_update_interval(&mut self, interval: u32) {
        self.update_interval = interval.max(1);
    }

    /// Get current visibility update interval
    pub fn get_update_interval(&self) -> u32 {
        self.update_interval
    }

    /// Get frame when visibility was last updated
    pub fn get_last_update_frame(&self) -> u32 {
        self.last_update_frame
    }

    /// Force immediate visibility update on next frame
    ///
    /// Used when major events occur that require fresh visibility data
    /// (e.g., units destroyed, new units created, vision upgrades applied)
    pub fn force_update(&mut self) {
        // Reset so next update() call will immediately recalculate
        self.last_update_frame = 0;
        self.last_vision_recalc_frame = 0;
        self.has_updated_once = false;
        self.host_vision_ready = false;
    }

    /// Clear all visibility information
    ///
    /// Resets shroud to completely obscured state. Useful for:
    /// - Scenario resets
    /// - Multiplayer match initialization
    /// - Debugging
    pub fn clear_all(&mut self) {
        self.dense_visibility.clear_all();
        for visible_set in &mut self.player_visible_objects {
            visible_set.clear();
        }
        for explored_set in &mut self.player_explored_objects {
            explored_set.clear();
        }
        for status in &mut self.host_object_shroud {
            status.clear();
        }
        self.host_object_ever_seen.clear();
        self.pending_undo_shroud_reveals.clear();
        self.last_update_frame = 0;
        self.last_vision_recalc_frame = 0;
        self.has_updated_once = false;
        self.host_vision_ready = false;
        // Drop terrain grid so permanent reveal lookers cannot leak across tests
        // / scenario resets. Callers re-init via init_shroud_grid.
        self.shroud_grid = None;
        self.grid_epoch = self.grid_epoch.wrapping_add(1);
    }

    /// Full new-game reset. C++ tears per-world shroud down with the world:
    /// `TheGameLogic::clearGameData` resets ThePartitionManager (PartitionData
    /// `m_shroudedness` / `m_everSeenByPlayer` die with the partition data)
    /// and ThePlayerList, destroying each Player's Shroud and its
    /// SightingInfo records. No object-shroud entry may outlive its GameLogic
    /// world — stale entries from a previous world would fog unrelated
    /// objects in the next world (Object IDs are recycled from 1).
    /// `clear_all` covers the per-player object sets and the terrain grid.
    /// The pre-grid reveal queues are session-level queued player intents
    /// (reveal map for player N at next grid init); a same-session world
    /// reset must retain them so queued full reveals still apply.
    pub fn reset_for_new_game(&mut self) {
        self.clear_all();
    }
    /// Update explored territory from current visibility
    ///
    /// Adds all currently visible objects to the explored set
    #[cfg(test)]
    fn update_explored_territory(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        let stamp = self.dense_visibility.player_vis_gen[player_id];
        let bit = 1u16 << player_id;
        for slot in &mut self.dense_visibility.slots {
            if slot.vis_gen[player_id] == stamp
                && (slot.visible_mask & bit) != 0
                && (slot.explored_mask & bit) == 0
            {
                slot.explored_mask |= bit;
                self.dense_visibility.explored_counts[player_id] += 1;
            }
        }
        // Mark all overflow visible objects as explored
        let overflow_visible: Vec<ObjectID> =
            self.player_visible_objects[player_id].iter().copied().collect();
        for obj_id in overflow_visible {
            if !self.dense_visibility.mark_explored(player_id, obj_id) {
                self.player_explored_objects[player_id].insert(obj_id);
            }
        }
    }

    /// Check if an object has been explored by a player (even if not currently visible)
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `object_id` - Which object
    ///
    /// # Returns
    ///
    /// `true` if the object has ever been seen by this player
    pub fn has_explored_object(&self, player_id: u32, object_id: ObjectID) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false;
        }
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.is_explored(idx, object_id)
        } else {
            self.player_explored_objects[idx].contains(&object_id)
        }
    }

    /// Check if a world position is currently visible to a player
    ///
    /// Uses grid-based shroud for fast spatial queries
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `position` - World position to check
    ///
    /// # Returns
    ///
    /// `true` if the position is currently visible
    pub fn is_position_visible(&self, player_id: u32, position: &Coord3D) -> bool {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return false;
        }

        if let Some(ref grid) = self.shroud_grid {
            grid.is_position_visible(player_id as usize, position)
        } else {
            false
        }
    }

    /// Check if a world position has been explored by a player
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `position` - World position to check
    ///
    /// # Returns
    ///
    /// `true` if the position has been explored (visible or previously seen)
    pub fn is_position_explored(&self, player_id: u32, position: &Coord3D) -> bool {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return false;
        }

        if let Some(ref grid) = self.shroud_grid {
            grid.is_position_explored(player_id as usize, position)
        } else {
            false
        }
    }

    /// Get shroud state for a world position
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `position` - World position to check
    ///
    /// # Returns
    ///
    /// ShroudState (Hidden, Explored, or Visible)
    pub fn get_shroud_state(&self, player_id: u32, position: &Coord3D) -> ShroudState {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return ShroudState::Hidden;
        }

        if let Some(ref grid) = self.shroud_grid {
            if let Some((x, y)) = grid.world_to_grid(position) {
                return grid.get_cell_state(player_id as usize, x, y);
            }
        }

        ShroudState::Hidden
    }

    /// C++ PartitionManager::getPropShroudStatusForPlayer: four cells around
    /// position-halfCell, sampled from this session's actual admitted grid.
    pub fn prop_shroud_status(
        &self,
        player: u32,
        position: &Coord3D,
    ) -> Option<crate::object::ObjectShroudStatus> {
        use crate::object::ObjectShroudStatus;
        let grid = self.shroud_grid.as_ref()?;
        let half = grid.cell_size * 0.5;
        let (x, y) = grid.world_to_signed_cell(&Coord3D {
            x: position.x - half,
            y: position.y - half,
            z: position.z,
        });
        let cell = |x: i32, y: i32| {
            if player as usize >= MAX_PLAYER_COUNT
                || x < 0
                || y < 0
                || x as usize >= grid.width
                || y as usize >= grid.height
            {
                ShroudState::Hidden
            } else {
                grid.get_cell_state(player as usize, x as usize, y as usize)
            }
        };
        let status = cell(x, y);
        if status != cell(x + 1, y) || status != cell(x + 1, y + 1) || status != cell(x, y + 1) {
            return Some(ObjectShroudStatus::PartialClear);
        }
        Some(match status {
            ShroudState::Hidden => ObjectShroudStatus::Shrouded,
            ShroudState::Explored => ObjectShroudStatus::Fogged,
            ShroudState::Visible => ObjectShroudStatus::Clear,
        })
    }

    /// Reveal the entire map for a player (addLooker then removeLooker; not permanent).
    pub fn reveal_map_for_player(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.reveal_map_for_player(player_id as usize);
        } else {
            self.pending_full_reveal_players.insert(player_id);
        }
        Ok(())
    }

    /// Reveal the entire map for a player permanently (disables shroud generation).
    pub fn reveal_map_for_player_permanently(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.reveal_map_for_player_permanently(player_id as usize);
        } else {
            self.pending_permanent_reveal_players.insert(player_id);
        }
        Ok(())
    }

    /// Undo a permanent map reveal for a player.
    pub fn undo_reveal_map_for_player_permanently(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        self.pending_permanent_reveal_players.remove(&player_id);
        self.pending_full_reveal_players.remove(&player_id);
        self.process_entire_pending_undo_shroud_reveal_queue();
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.undo_reveal_map_for_player_permanently(player_id as usize);
        }
        Ok(())
    }

    /// Shroud the entire map for a player (reset fog/shroud).
    pub fn shroud_map_for_player(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        self.pending_permanent_reveal_players.remove(&player_id);
        self.pending_full_reveal_players.remove(&player_id);
        self.process_entire_pending_undo_shroud_reveal_queue();
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.shroud_map_for_player(player_id as usize);
        }
        Ok(())
    }

    /// Refresh the local player's shroud into `radar` at `frame`, including
    /// while its save/load owner is borrowed. `local_index` is the driving
    /// instance's local player (C++ `ThePlayerList->getLocalPlayer`); pass
    /// `PLAYER_INDEX_INVALID` when there is none and `None` when radar is
    /// unavailable — both skip the paint, never the frame bookkeeping.
    /// Matches C++ PartitionManager::refreshShroudForLocalPlayer intent.
    pub fn refresh_shroud_for_local_player_into(
        &mut self,
        frame: u32,
        local_index: PlayerIndex,
        radar: Option<&mut RadarSystem>,
    ) {
        if local_index != PLAYER_INDEX_INVALID {
            let player_id = local_index as u32;
            if let Some(grid) = self.shroud_grid.as_ref() {
                if let Some(radar) = radar {
                    radar.clear_shroud();
                    for y in 0..grid.height {
                        for x in 0..grid.width {
                            let status = match grid.get_cell_state(player_id as usize, x, y) {
                                ShroudState::Visible => CellShroudStatus::Clear,
                                ShroudState::Explored => CellShroudStatus::Fogged,
                                ShroudState::Hidden => CellShroudStatus::Shrouded,
                            };
                            radar.set_shroud_level_from_partition_cell(
                                x as i32,
                                y as i32,
                                status,
                                grid.cell_size,
                                grid.cell_size,
                                grid.world_origin_xy,
                            );
                        }
                    }
                }
            }
        }

        self.last_update_frame = frame;
        self.last_vision_recalc_frame = frame;
        self.has_updated_once = true;
    }

    /// Paint the driving match radar using its clock, never an active radar slot.
    pub fn refresh_radar_shroud_for_player_into(
        &mut self,
        player_id: u32,
        frame: u32,
        radar: &mut game_engine::common::system::radar::RadarSystem,
    ) {
        let player_id = player_id as usize;
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        if let Some(grid) = self.shroud_grid.as_mut() {
            let source_revision = grid.radar_sources[player_id].get_or_insert_with(|| Arc::new(()));
            radar.paint_shroud_from_partition_cells(
                grid.width as u32,
                grid.height as u32,
                grid.cell_size,
                grid.world_origin_xy,
                Some(source_revision),
                |index| match grid.cells[index].shroud_levels[player_id].get_shroud_status() {
                    ShroudState::Visible => CellShroudStatus::Clear,
                    ShroudState::Explored => CellShroudStatus::Fogged,
                    ShroudState::Hidden => CellShroudStatus::Shrouded,
                },
            );
        }
        self.last_update_frame = frame;
        self.last_vision_recalc_frame = frame;
        self.has_updated_once = true;
    }

    /// Get all explored objects for a player
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    ///
    /// # Returns
    ///
    /// Vector of object IDs that have been explored by this player
    pub fn get_explored_objects(&self, player_id: u32) -> Vec<ObjectID> {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return Vec::new();
        }
        let expected =
            self.dense_visibility.explored_counts[idx] + self.player_explored_objects[idx].len();
        let mut out = Vec::with_capacity(expected);
        if self.dense_visibility.explored_counts[idx] > 0 {
            let bit = 1u16 << idx;
            for (id, slot) in self.dense_visibility.slots.iter().enumerate() {
                if (slot.explored_mask & bit) != 0 {
                    out.push(id as ObjectID);
                }
            }
        }
        out.extend(self.player_explored_objects[idx].iter().copied());
        out
    }

    /// O(1) "has any object ever been explored" probe.
    ///
    /// Same semantics as `!get_explored_objects(player_id).is_empty()` without
    /// materializing the snapshot Vec — hot presentation paths call this per
    /// object per frame and must not allocate.
    pub fn has_any_explored_object(&self, player_id: u32) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false;
        }
        self.dense_visibility.explored_counts[idx] > 0
            || !self.player_explored_objects[idx].is_empty()
    }

    /// Set vision recalculation interval
    ///
    /// Controls how frequently full vision recalculation occurs.
    /// Default is 10 frames as required.
    ///
    /// # Arguments
    ///
    /// * `interval` - Frames between vision recalculations (minimum 1)
    /// Host residual: Main GameLogic objects are not in ObjectManager on the default
    /// authority path. Register object membership so FOW object filters and
    /// presentation snapshots see host units without Arc registry dual-world.
    #[inline]
    pub fn mark_host_object_seen(&mut self, player_id: u32, object_id: ObjectID) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if !self.dense_visibility.mark_visible(idx, object_id) {
            self.player_visible_objects[idx].insert(object_id);
        }
        if !self.dense_visibility.mark_explored(idx, object_id) {
            self.player_explored_objects[idx].insert(object_id);
        }
    }

    /// Fogged ghost: explored but not currently visible.
    #[inline]
    pub fn mark_host_object_explored(&mut self, player_id: u32, object_id: ObjectID) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if !self.dense_visibility.mark_explored(idx, object_id) {
            self.player_explored_objects[idx].insert(object_id);
        }
    }

    #[inline]
    pub fn set_host_object_shroud_status(
        &mut self,
        player_id: u32,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if !self.dense_visibility.set_shroud_status(idx, object_id, status) {
            self.host_object_shroud[idx].insert(object_id, status);
        }
    }

    /// Combined host-vision update: sets shroud status and updates visible/explored
    /// membership in a single slot touch.
    #[inline]
    pub fn set_host_object_vision_status(
        &mut self,
        player_id: u32,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        let mark_visible = matches!(
            status,
            ObjectShroudStatus::Clear | ObjectShroudStatus::PartialClear
        );
        let mark_explored = mark_visible || status == ObjectShroudStatus::Fogged;
        if !self.dense_visibility.set_vision_status(
            idx,
            object_id,
            status,
            mark_visible,
            mark_explored,
        ) {
            self.host_object_shroud[idx].insert(object_id, status);
            if mark_visible {
                self.player_visible_objects[idx].insert(object_id);
            }
            if mark_explored {
                self.player_explored_objects[idx].insert(object_id);
            }
        }
    }

    #[inline]
    pub fn get_host_object_shroud_status(
        &self,
        player_id: u32,
        object_id: ObjectID,
    ) -> Option<ObjectShroudStatus> {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return None;
        }
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.get_shroud_status(idx, object_id)
        } else {
            self.host_object_shroud[idx].get(&object_id).copied()
        }
    }

    #[inline]
    pub fn host_object_ever_seen_mask(&self, object_id: ObjectID) -> PlayerMask {
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.ever_seen_mask(object_id)
        } else {
            self.host_object_ever_seen.get(&object_id).copied().unwrap_or(0)
        }
    }

    #[inline]
    pub fn set_host_object_ever_seen_mask(&mut self, object_id: ObjectID, seen: PlayerMask) {
        let seen = seen & ((1 << MAX_PLAYER_COUNT) - 1);
        if self.dense_visibility.set_ever_seen_mask(object_id, seen) {
            return;
        }
        if seen == 0 {
            self.host_object_ever_seen.remove(&object_id);
        } else {
            self.host_object_ever_seen.insert(object_id, seen);
        }
    }

    pub fn host_object_ever_seen(&self, player_id: u32, object_id: ObjectID) -> bool {
        (player_id as usize) < MAX_PLAYER_COUNT
            && self.host_object_ever_seen_mask(object_id) & (1 << player_id) != 0
    }

    pub fn set_host_object_ever_seen(&mut self, player_id: u32, object_id: ObjectID, seen: bool) {
        if player_id as usize >= MAX_PLAYER_COUNT {
            return;
        }
        let bit = 1 << player_id;
        let previous = self.host_object_ever_seen_mask(object_id);
        let next = if seen { previous | bit } else { previous & !bit };
        if previous != next {
            self.set_host_object_ever_seen_mask(object_id, next);
        }
    }

    /// Monotonic `(grid_epoch, cell_status_revision)` pair identifying the
    /// current shroud grid cell states. Any grid replacement, reset, forget, or
    /// cell visibility transition changes this stamp.
    #[inline]
    pub fn vision_cache_stamp(&self) -> (u64, u64) {
        (
            self.grid_epoch,
            self.shroud_grid
                .as_ref()
                .map_or(0, |grid| grid.cell_status_revision),
        )
    }

    /// A newly admitted host object has a fresh PartitionData lifetime even
    /// when its numeric ID was used by a retired object. Terrain shroud and
    /// parentless ghost snapshots are owned separately and must not be cleared.
    pub fn forget_host_object(&mut self, object_id: ObjectID) {
        self.grid_epoch = self.grid_epoch.wrapping_add(1);
        if self.dense_visibility.forget(object_id) {
            return;
        }
        for player in 0..MAX_PLAYER_COUNT {
            self.player_visible_objects[player].remove(&object_id);
            self.player_explored_objects[player].remove(&object_id);
            self.host_object_shroud[player].remove(&object_id);
        }
        self.host_object_ever_seen.remove(&object_id);
    }

    /// Host residual: clear per-player object membership before a full host vision pass.
    /// Does not touch terrain looker counters / shroud grid cells.
    #[inline]
    pub fn clear_host_object_visibility(&mut self, player_id: u32) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        self.dense_visibility.clear_player_visibility(idx);
        if !self.player_visible_objects[idx].is_empty() {
            self.player_visible_objects[idx].clear();
        }
        if !self.host_object_shroud[idx].is_empty() {
            self.host_object_shroud[idx].clear();
        }
        // Explored / ever-seen persist across frames (C++ explored territory).
    }

    pub fn set_vision_recalc_interval(&mut self, interval: u32) {
        self.vision_recalc_interval = interval.max(1);
    }

    /// Get current vision recalculation interval
    pub fn get_vision_recalc_interval(&self) -> u32 {
        self.vision_recalc_interval
    }

    /// Reveal a circular area for specified players
    /// Matches C++ PartitionManager::doShroudReveal() from lines 3969-3990
    ///
    /// # Arguments
    ///
    /// * `center` - World position of reveal center
    /// * `radius` - Radius in world units
    /// * `player_mask` - Bitmask of players who can see (bit 0 = player 0, bit 1 = player 1, etc.)
    pub fn do_shroud_reveal(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        // Apply reveal to all players in the mask
        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_shroud_reveal(center, radius, player_id);
            }
        }
    }

    /// Apply shroud cover (active shroud) to a circular area for specified players.
    /// Matches C++ PartitionManager::doShroudCover() from lines 4041-4061
    pub fn do_shroud_cover(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_shroud_cover(center, radius, player_id);
            }
        }
    }

    /// Undo reveal of a circular area for specified players
    /// Matches C++ PartitionManager::undoShroudReveal() from lines 4036-4055
    ///
    /// # Arguments
    ///
    /// * `center` - World position of reveal center
    /// * `radius` - Radius in world units
    /// * `player_mask` - Bitmask of players who can no longer see
    pub fn undo_shroud_reveal(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        // Remove reveal from all players in the mask
        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_shroud_reveal(center, radius, player_id);
            }
        }
    }

    /// Remove shroud cover (active shroud) from a circular area for specified players.
    /// Matches C++ PartitionManager::undoShroudCover() from lines 4065-4085
    pub fn undo_shroud_cover(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_shroud_cover(center, radius, player_id);
            }
        }
    }

    /// Apply threat influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::doThreatAffect().
    pub fn do_threat_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        threat_value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_threat_affect(center, radius, threat_value, player_id);
            }
        }
    }

    /// Remove threat influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::undoThreatAffect().
    pub fn undo_threat_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        threat_value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_threat_affect(center, radius, threat_value, player_id);
            }
        }
    }

    /// Apply cash/value influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::doValueAffect().
    pub fn do_value_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_value_affect(center, radius, value, player_id);
            }
        }
    }

    /// Remove cash/value influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::undoValueAffect().
    pub fn undo_value_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_value_affect(center, radius, value, player_id);
            }
        }
    }

    /// Queue an undo for a shroud reveal that will automatically revert after a duration
    /// Matches C++ PartitionManager::queueUndoShroudReveal() from lines 4058-4070
    ///
    /// # Arguments
    ///
    /// * `center` - World position of reveal center
    /// * `radius` - Radius in world units
    /// * `player_mask` - Bitmask of players who can see
    /// * `duration_frames` - How many frames until the reveal expires
    /// * `current_frame` - Current game frame number
    ///
    /// # Example
    ///
    /// ```ignore
    /// // Queue undo for a reveal that lasts 600 frames (20 seconds at 30 FPS)
    /// manager.queue_undo_shroud_reveal(&position, 500.0, 0xFF, 600, current_frame);
    /// ```
    pub fn queue_undo_shroud_reveal(
        &mut self,
        center: &Coord3D,
        radius: f32,
        player_mask: PlayerMask,
        duration_frames: u32,
        current_frame: u32,
    ) {
        let sighting = SightingInfo {
            object_look: false,
            where_pos: *center,
            how_far: radius,
            for_whom: player_mask,
            expiration_frame: current_frame + duration_frames,
        };

        self.pending_undo_shroud_reveals.push_back(sighting);
    }

    /// Process pending undo shroud reveals
    /// Matches C++ PartitionManager::processPendingUndoShroudRevealQueue() from lines 3993-4012
    ///
    /// This should be called every frame from the update loop
    ///
    /// # Arguments
    ///
    /// * `current_frame` - Current game frame number
    pub fn process_pending_undo_shroud_reveals(&mut self, current_frame: u32) {
        self.process_pending_undo_shroud_reveals_internal(true, current_frame);
    }

    /// Process the entire pending undo shroud reveal queue.
    /// Matches C++ PartitionManager::processEntirePendingUndoShroudRevealQueue().
    pub fn process_entire_pending_undo_shroud_reveal_queue(&mut self) {
        self.process_pending_undo_shroud_reveals_internal(false, u32::MAX);
    }

    fn process_pending_undo_shroud_reveals_internal(
        &mut self,
        consider_timestamp: bool,
        current_frame: u32,
    ) {
        let compare_time = if consider_timestamp {
            current_frame
        } else {
            u32::MAX
        };

        while let Some(front) = self.pending_undo_shroud_reveals.front() {
            if front.expiration_frame < compare_time {
                let sighting = self
                    .pending_undo_shroud_reveals
                    .pop_front()
                    .expect("front checked");
                if sighting.object_look {
                    self.stamp_object_sight(&sighting.where_pos, sighting.how_far, sighting.for_whom, false);
                } else {
                    self.undo_shroud_reveal(&sighting.where_pos, sighting.how_far, sighting.for_whom);
                }
            } else {
                break;
            }
        }
    }

    /// Reset all pending undo shroud reveals
    /// Matches C++ PartitionManager::resetPendingUndoShroudRevealQueue() from lines 4025-4033
    pub fn reset_pending_undo_shroud_reveals(&mut self) {
        self.pending_undo_shroud_reveals.clear();
    }
}

impl Default for ShroudManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ShroudManager {
    /// Apply one authored global visibility change for an already resolved player.
    pub fn apply_whole_map_visibility(
        &mut self,
        operation: crate::scripting::world::ScriptMapVisibilityOperation,
        player_id: u32,
    ) {
        use crate::scripting::world::ScriptMapVisibilityOperation as Op;
        let _ = match operation {
            Op::Reveal => self.reveal_map_for_player(player_id),
            Op::RevealPermanently => self.reveal_map_for_player_permanently(player_id),
            Op::UndoPermanentReveal => self.undo_reveal_map_for_player_permanently(player_id),
            Op::Shroud => self.shroud_map_for_player(player_id),
        };
    }

    /// C++ ScriptActions.cpp:2986–3030 applies and undoes a temporary look or
    /// cover in the same frame.
    pub fn apply_temporary_waypoint_visibility(
        &mut self,
        operation: crate::scripting::map_reveals::WaypointVisibility,
        position: &Coord3D,
        radius: f32,
        mask: u32,
    ) {
        use crate::scripting::map_reveals::WaypointVisibility;
        if mask == 0 {
            return;
        }
        match operation {
            WaypointVisibility::Reveal => {
                self.do_shroud_reveal(position, radius, mask);
                self.undo_shroud_reveal(position, radius, mask);
            }
            WaypointVisibility::Shroud => {
                self.do_shroud_cover(position, radius, mask);
                self.undo_shroud_cover(position, radius, mask);
            }
        }
    }
}

#[cfg(test)]
#[path = "shroud/map_origin_tests.rs"]
mod map_origin_tests;

#[cfg(test)]
#[path = "shroud/manager_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "shroud/explicit_geometry_tests.rs"]
mod explicit_geometry_tests;

#[cfg(test)]
mod receiving_prop_shroud_tests {
    use super::*;
    #[test]
    fn prop_samples_four_actual_offset_cells_and_keeps_peer_isolated() {
        use crate::object::ObjectShroudStatus;
        let mut first = ShroudManager::new();
        let mut peer = ShroudManager::new();
        for owner in [&mut first, &mut peer] {
            owner
                .init_shroud_grid_at_origin_with_cell_size([100.0, -100.0], 40.0, 40.0, 10.0)
                .unwrap();
        }
        let position = Coord3D {
            x: 115.0,
            y: -85.0,
            z: 0.0,
        };
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Shrouded)
        );
        let cells = [(1, 1), (2, 1), (2, 2), (1, 2)];
        first
            .shroud_grid
            .as_mut()
            .unwrap()
            .get_cell_mut(1, 1)
            .unwrap()
            .add_looker(0);
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::PartialClear)
        );
        for &(x, y) in &cells[1..] {
            first
                .shroud_grid
                .as_mut()
                .unwrap()
                .get_cell_mut(x, y)
                .unwrap()
                .add_looker(0);
        }
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Clear)
        );
        assert_eq!(
            peer.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Shrouded)
        );
        for &(x, y) in &cells {
            first
                .shroud_grid
                .as_mut()
                .unwrap()
                .get_cell_mut(x, y)
                .unwrap()
                .remove_looker(0);
        }
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Fogged)
        );
        drop(peer);
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Fogged)
        );
        assert_eq!(ShroudManager::new().prop_shroud_status(0, &position), None);
    }

    #[test]
    fn shroud_write_crc_matches_the_native_transfer_for_every_player() {
        use game_engine::common::crc::WordCrc;
        let mut mgr = ShroudManager::new();
        mgr.init_shroud_grid(90., 60.);
        let grid = mgr.shroud_grid.as_mut().unwrap();
        let mut expected = WordCrc::new();
        for (index, cell) in grid.cells.iter_mut().enumerate() {
            for (player, level) in cell.shroud_levels.iter_mut().enumerate() {
                level.current_shroud = -(index as i32) - player as i32;
                level.active_shroud_level = player as i32 * 101;
                let mut pair = [0; 4];
                pair[..2].copy_from_slice(&(level.current_shroud as i16).to_ne_bytes());
                pair[2..].copy_from_slice(&(level.active_shroud_level as i16).to_ne_bytes());
                expected.update(&pair);
            }
            expected.update(&((index % grid.width) as i16).to_ne_bytes());
            expected.update(&((index / grid.width) as i16).to_ne_bytes());
        }
        let mut actual = WordCrc::new();
        mgr.write_crc(&mut actual);
        assert_eq!(actual.digest(), expected.digest());
    }

    #[test]
    fn shroud_write_crc_detects_cell_looker_and_shrouder_changes() {
        use game_engine::common::crc::WordCrc;

        let mut a = ShroudManager::new();
        let mut b = ShroudManager::new();
        a.init_shroud_grid(120.0, 120.0);
        b.init_shroud_grid(120.0, 120.0);

        let digest = |mgr: &ShroudManager| {
            let mut crc = WordCrc::new();
            mgr.write_crc(&mut crc);
            crc.digest()
        };

        let base = digest(&a);
        assert_eq!(base, digest(&b));
        assert_ne!(base, 0);

        b.shroud_grid
            .as_mut()
            .unwrap()
            .get_cell_mut(1, 1)
            .unwrap()
            .add_looker(0);
        let after_looker = digest(&b);
        assert_ne!(after_looker, base);

        b.shroud_grid
            .as_mut()
            .unwrap()
            .get_cell_mut(1, 1)
            .unwrap()
            .add_shrouder(0);
        assert_ne!(digest(&b), after_looker);
    }
}

#[test]
fn hillside_scout_ramp_aircraft_and_delayed_unlook_are_independent() {
    let mut m = ShroudManager::new();
    m.init_shroud_grid_at_origin_with_cell_size([0., 0.], 100., 60., 10.)
        .unwrap();
    m.sample_sight_terrain(|x, y| {
        if y < 20. {
            (if x < 40. { 0. } else { 24. }, (40.0..50.).contains(&x))
        } else {
            (((x - 15.) * 0.4).clamp(0., 24.), false)
        }
    });
    let low = Coord3D::new(15., 5., 0.);
    let high = Coord3D::new(65., 5., 24.);
    m.object_look(&low, 70., 1);
    assert!(m.is_position_visible(0, &low));
    assert!(!m.is_position_visible(0, &high));
    m.object_look(&high, 70., 2);
    assert!(m.is_position_visible(1, &low));
    m.object_look(&Coord3D::new(15., 45., 0.), 70., 4);
    assert!(m.is_position_visible(2, &Coord3D::new(65., 45., 20.)));
    m.object_look(&Coord3D::new(15., 5., 50.), 70., 8);
    assert!(m.is_position_visible(3, &high));
    m.do_shroud_reveal(&high, 10., 1);
    m.queue_object_unlook(&low, 70., 1, 3, 0);
    let snap = m.snapshot_state();
    m.replace_state_owned(&snap, 0).unwrap();
    m.process_pending_undo_shroud_reveals(4);
    assert!(!m.is_position_visible(0, &low));
    assert!(m.is_position_visible(0, &high));
    m.undo_shroud_reveal(&high, 10., 1);
    assert!(!m.is_position_visible(0, &high));
}

#[test]
fn sight_tiles_match_individual_rays_at_cliffs_edges_and_altitude() {
    fn map() -> ShroudManager {
        let mut m = ShroudManager::new();
        m.init_shroud_grid_at_origin_with_cell_size([0., 0.], 330., 210., 10.).unwrap();
        m.sample_sight_terrain(|x, y| {
            let ridge = x >= 160. && y >= 80.;
            (if ridge { 18. } else { 0. }, ridge)
        });
        m
    }
    let mut fast = map();
    let mut reference = map();
    let terrain = reference.shroud_grid.as_mut().unwrap().sight_terrain.as_mut().unwrap();
    Arc::get_mut(terrain).unwrap().blocking_heights.fill(f32::INFINITY);
    for (x, y, z) in [(5., 5., 0.), (155., 75., 0.), (155., 75., 30.), (325., 205., 0.)] {
        let pos = Coord3D::new(x, y, z);
        for m in [&mut fast, &mut reference] {
            m.object_look(&pos, 90., 5);
            m.queue_object_unlook(&pos, 90., 5, 1, 0);
        }
        for frame in [0, 2] {
            for m in [&mut fast, &mut reference] {
                m.process_pending_undo_shroud_reveals(frame);
            }
            for row in 0..21 {
                for col in 0..33 {
                    let p = Coord3D::new(col as f32 * 10. + 5., row as f32 * 10. + 5., 0.);
                    for player in [0, 2] {
                        assert_eq!(fast.is_position_visible(player, &p), reference.is_position_visible(player, &p));
                    }
                }
            }
        }
    }
}
