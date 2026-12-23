//! Per-instance shroud grids, reveal queues and cached object visibility.
//!
//! The grid counters and pending reveal queue follow C++ PartitionManager.cpp.
//! Object.cpp::look supplies shroud-clearing ranges and allied/spied player masks.
//! Object.cpp:4909-5005 and PartitionManager.cpp:1604-1614 supply the radius.
//! Ground sight also respects the map horizon. Scripted reveals and radar
//! scans retain their explicit footprints.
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
mod dense_visibility;
mod grid;
mod manager_persistence;
mod manager_reveals;
mod manager_visibility;
mod object_sightings;
mod ports;
#[path = "shroud/scalar_queries.rs"]
mod scalar_queries;
#[path = "shroud/boundary.rs"]
mod shroud_boundary;
mod snapshot;

pub use grid::{PreparedShroudGrid, ShroudState};
pub use object_sightings::{ObjectSightings, ObjectSightingsSnapshot, Sighting, SightingLayer};
pub use ports::{ShroudAccessError, ShroudControl, ShroudVisibility};
pub use scalar_queries::HostScalarGridSnapshot;
pub use shroud_boundary::BoundaryShroudStore;
pub use snapshot::{
    ShroudCellSnapshot, ShroudGridSnapshot, ShroudPendingUndoRevealSnapshot, ShroudSnapshot,
};

use crate::object::ObjectShroudStatus;
use dense_visibility::{DENSE_OBJECT_VISIBILITY_LIMIT, DenseObjectVisibility};
use game_engine::common::discrete_circle::DiscreteCircle;
use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
use game_engine::common::system::radar::{CellShroudStatus, RadarSystem};
use glam::Vec3 as Coord3D;
use grid::{CellShroudLevel, PartitionCell, ShroudGrid, SightTerrain};
use ports::{SightingInfo, is_player_in_mask};
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

/// Unique identifier for game objects (C++ `ObjectID`).
pub type ObjectID = u32;

/// Player index (C++ `PlayerIndex`).
pub type PlayerIndex = i32;

/// C++ `PLAYER_INDEX_INVALID` (Player.h).
pub const PLAYER_INDEX_INVALID: PlayerIndex = -1;

/// Maximum number of players in game (C++ `MAX_PLAYER_COUNT`, GameCommon.h).
const MAX_PLAYER_COUNT: usize = 16;

/// Player mask type for team vision sharing
/// Matches C++ PlayerMaskType (typically u32 bitmask)
pub type PlayerMask = u32;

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

/// ShroudManager - Tracks per-player object visibility
///
/// The driving world owns this visibility state for one game instance,
/// maintaining a cache of which objects are visible to each player.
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
#[path = "shroud/sight_and_prop_tests.rs"]
mod sight_and_prop_tests;
