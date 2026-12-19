//! Persistent shroud snapshot DTOs matching C++ `PartitionManager::xfer`.

use super::{MAX_PLAYER_COUNT, PlayerMask, SHROUD_GRID_CELL_SIZE};
use serde::{Deserialize, Serialize};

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
