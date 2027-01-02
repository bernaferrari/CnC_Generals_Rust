//! C++ `PartitionManager` shroud looker grid + `getPropShroudStatusForPlayer`.
//!
//! Shroud/looker/shrouder circles share the object partition cell size
//! (`GameData.ini PartitionCellSize = 40`). Missing cells are shrouded.

use super::partition_manager::{PARTITION_CELL_SIZE, PartitionManager};
use crate::common::Coord3D;
use game_engine::common::discrete_circle::DiscreteCircle;
use game_engine::common::system::radar::CellShroudStatus;
use std::collections::HashMap;
use std::collections::VecDeque;

const MAX_PLAYER_COUNT: usize = 16;

/// C++ `PartitionData::getShroudedStatus` counts cells before applying object rules.
/// Owned by `generals_sim::shroud`; re-exported here for existing callers.
pub(crate) use generals_sim::shroud::PartitionCellShroudCounts;

/// C++ `PartitionCell::ShroudLevel::m_currentShroud`:
/// `1` = shrouded, `0` = fogged, `<0` = lookers present (clear).
/// C++ `PartitionManager::SightingInfo` queue record
/// (PartitionManager.cpp:4026-4038): the undo fires only once the stamped
/// frame passes, so a look lingers `m_unlookPersistDuration` frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingUndoShroudReveal {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub player_mask: u32,
    pub apply_frame: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct PartitionShroudGrid {
    cell_size: f32,
    levels: HashMap<(i32, i32), [i16; MAX_PLAYER_COUNT]>,
    /// C++ `m_activeShroudLevel`, separate from `m_currentShroud`.
    active_shroud: HashMap<(i32, i32), [u16; MAX_PLAYER_COUNT]>,
    pending_undo_reveals: VecDeque<PendingUndoShroudReveal>,
}

impl Default for PartitionShroudGrid {
    fn default() -> Self {
        Self::new()
    }
}

impl PartitionShroudGrid {
    pub(crate) fn new() -> Self {
        Self {
            cell_size: PARTITION_CELL_SIZE,
            levels: HashMap::new(),
            active_shroud: HashMap::new(),
            pending_undo_reveals: VecDeque::new(),
        }
    }

    /// C++ `PartitionManager::xfer` version 2 queue capture
    /// (PartitionManager.cpp:4624-4658): entries serialize front-to-back in
    /// queue order, exactly as `xferSnapshot` walks the std::queue by cycling
    /// pop/push. Mirrors the sim grid's `ShroudPendingUndoRevealSnapshot`
    /// capture so the delayed unlooks survive save/load.
    pub(crate) fn snapshot_pending_undo_reveals(&self) -> Vec<PendingUndoShroudReveal> {
        self.pending_undo_reveals.iter().copied().collect()
    }

    /// Install the xfer'd queue on load. Malformed entries are rejected
    /// before any state is replaced so a staged load leaves the receiving
    /// grid intact, matching `ShroudManager::replace_state_owned`.
    pub(crate) fn restore_pending_undo_reveals(
        &mut self,
        entries: &[PendingUndoShroudReveal],
    ) -> Result<(), String> {
        let mut restored = VecDeque::with_capacity(entries.len());
        for entry in entries {
            if !entry.x.is_finite() || !entry.y.is_finite() || !entry.radius.is_finite()
                || entry.radius < 0.0
            {
                return Err("partition snapshot contains an invalid pending undo reveal".to_string());
            }
            restored.push_back(*entry);
        }
        self.pending_undo_reveals = restored;
        Ok(())
    }
}

impl PartitionManager {

    /// C++ `PartitionManager::xfer` version 2: capture the pending undo queue
    /// front-to-back for save serialization.
    pub(crate) fn snapshot_pending_undo_shroud_reveals(&self) -> Vec<PendingUndoShroudReveal> {
        self.shroud.snapshot_pending_undo_reveals()
    }

    /// Install the xfer'd pending undo queue on load; malformed entries are
    /// rejected before any state is replaced.
    pub(crate) fn restore_pending_undo_shroud_reveals(
        &mut self,
        entries: &[PendingUndoShroudReveal],
    ) -> Result<(), String> {
        self.shroud.restore_pending_undo_reveals(entries)?;
        self.mark_updated_since_last_reset();
        Ok(())
    }
}
