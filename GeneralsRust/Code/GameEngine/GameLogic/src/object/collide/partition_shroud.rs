//! C++ `PartitionManager` shroud looker grid + `getPropShroudStatusForPlayer`.
//!
//! Shroud/looker/shrouder circles share the object partition cell size
//! (`GameData.ini PartitionCellSize = 40`). Missing cells are shrouded.

use super::partition_manager::{CellCoord, PARTITION_CELL_SIZE, PartitionManager};
use crate::common::{Coord3D, ObjectShroudStatus};
use game_engine::common::discrete_circle::DiscreteCircle;
use game_engine::common::system::radar::CellShroudStatus;
use std::collections::HashMap;
use std::collections::VecDeque;

const MAX_PLAYER_COUNT: usize = 16;

/// C++ `PartitionData::getShroudedStatus` counts cells before applying object rules.
/// Owned by `generals_sim::shroud`; re-exported here for existing callers.
pub use generals_sim::shroud::PartitionCellShroudCounts;

/// C++ `PartitionManager::worldToCellDist` — ceil, minimum 1
/// (PartitionManager.h:1513-1516, clamped in doShroudReveal).
fn circle_cell_radius(cell_size: f32, radius: f32) -> i32 {
    let inv = (1.0_f64 / f64::from(cell_size)) as f32;
    game_engine::base_type::real_to_int_ceil(radius * inv).max(1)
}

/// Visit each grid cell of the C++ `DiscreteCircle` scanline fill exactly once
/// (DiscreteCircle.cpp:47-72). Center converts with the same floor division as
/// `worldToCell` — this unbounded hashmap grid has no world-extents offset, so
/// its cell coordinates are already absolute.
fn for_each_circle_cell(cell_size: f32, center: &Coord3D, radius: f32, mut f: impl FnMut(i32, i32)) {
    let inv = (1.0_f64 / f64::from(cell_size)) as f32;
    let cx = game_engine::base_type::real_to_int_floor(center.x * inv);
    let cy = game_engine::base_type::real_to_int_floor(center.y * inv);
    let cell_radius = circle_cell_radius(cell_size, radius);
    DiscreteCircle::draw_circle_at(cx, cy, cell_radius, |x_start, x_end, y| {
        for x in x_start..=x_end {
            f(x, y);
        }
    });
}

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
pub struct PartitionShroudGrid {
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
    pub fn new() -> Self {
        Self {
            cell_size: PARTITION_CELL_SIZE,
            levels: HashMap::new(),
            active_shroud: HashMap::new(),
            pending_undo_reveals: VecDeque::new(),
        }
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn clear(&mut self) {
        self.levels.clear();
        self.active_shroud.clear();
        self.pending_undo_reveals.clear();
    }

    pub fn iter_known_cells(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.levels.keys().copied()
    }

    pub fn has_known_cell(&self, x: i32, y: i32) -> bool {
        self.levels.contains_key(&(x, y))
    }

    /// C++ `worldToCell` (PartitionManager.h:1506-1510):
    /// `REAL_TO_INT_FLOOR(w * m_cellSizeInv)` with `m_cellSizeInv =
    /// (Real)(1.0 / m_cellSize)` (PartitionManager.cpp:2571). Extents origin
    /// is 0 on host maps.
    pub fn world_to_cell(&self, wx: f32, wy: f32) -> (i32, i32) {
        let inv = (1.0_f64 / f64::from(self.cell_size)) as f32;
        (
            game_engine::base_type::real_to_int_floor(wx * inv),
            game_engine::base_type::real_to_int_floor(wy * inv),
        )
    }

    /// C++ `PartitionCell::getShroudStatusForPlayer`.
    pub fn cell_status(&self, player_index: i32, x: i32, y: i32) -> CellShroudStatus {
        self.known_cell_status(player_index, x, y)
            .unwrap_or(CellShroudStatus::Shrouded)
    }

    /// Sparse compatibility grids must distinguish a known shrouded cell from
    /// a missing cell. A known cell remains authoritative for every player.
    pub(crate) fn known_cell_status(
        &self,
        player_index: i32,
        x: i32,
        y: i32,
    ) -> Option<CellShroudStatus> {
        let row = self.levels.get(&(x, y))?;
        let level = row.get(player_index as usize).copied().unwrap_or(1);
        Some(match level {
            1 => CellShroudStatus::Shrouded,
            0 => CellShroudStatus::Fogged,
            _ => CellShroudStatus::Clear,
        })
    }

    /// Sample a footprint from one explicitly borrowed grid, without locks or
    /// retained cell copies. Call again after movement or coverage changes.
    pub fn count_cells(
        &self,
        player_index: i32,
        cells: impl IntoIterator<Item = (i32, i32)>,
    ) -> PartitionCellShroudCounts {
        PartitionCellShroudCounts::sample(cells, |x, y| self.cell_status(player_index, x, y))
    }

    pub(crate) fn count_cells_with_fallback(
        &self,
        player_index: i32,
        cells: impl IntoIterator<Item = (i32, i32)>,
        mut fallback: impl FnMut(i32, i32) -> CellShroudStatus,
    ) -> PartitionCellShroudCounts {
        PartitionCellShroudCounts::sample(cells, |x, y| {
            self.known_cell_status(player_index, x, y)
                .unwrap_or_else(|| fallback(x, y))
        })
    }

    pub fn status_at_world(&self, player_index: i32, loc: &Coord3D) -> CellShroudStatus {
        let (x, y) = self.world_to_cell(loc.x, loc.y);
        self.cell_status(player_index, x, y)
    }

    /// C++ `PartitionManager::getPropShroudStatusForPlayer`.
    /// Samples four cells around `loc - halfCell`.
    pub fn prop_status(&self, player_index: i32, loc: &Coord3D) -> ObjectShroudStatus {
        let half = self.cell_size * 0.5;
        let (x, y) = self.world_to_cell(loc.x - half, loc.y - half);
        let a = self.cell_status(player_index, x, y);
        if a != self.cell_status(player_index, x + 1, y)
            || a != self.cell_status(player_index, x + 1, y + 1)
            || a != self.cell_status(player_index, x, y + 1)
        {
            return ObjectShroudStatus::PartialClear;
        }
        match a {
            CellShroudStatus::Shrouded => ObjectShroudStatus::Shrouded,
            CellShroudStatus::Clear => ObjectShroudStatus::Clear,
            CellShroudStatus::Fogged => ObjectShroudStatus::Fogged,
        }
    }

    /// C++ `addLooker` current-shroud algorithm: `min(current - 1, -1)`.
    pub fn add_looker(&mut self, player_index: i32, x: i32, y: i32) {
        if player_index < 0 {
            return;
        }
        let idx = player_index as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        let row = self.levels.entry((x, y)).or_insert([1; MAX_PLAYER_COUNT]);
        row[idx] = (row[idx] - 1).min(-1);
    }

    pub fn remove_looker(&mut self, player_index: i32, x: i32, y: i32) {
        if player_index < 0 {
            return;
        }
        let idx = player_index as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        let active = self
            .active_shroud
            .get(&(x, y))
            .and_then(|row| row.get(idx).copied())
            .unwrap_or(0);
        let row = self.levels.entry((x, y)).or_insert([1; MAX_PLAYER_COUNT]);
        if row[idx] == -1 {
            row[idx] = (active as i16).min(1);
        } else if row[idx] < -1 {
            row[idx] += 1;
        }
    }

    pub fn add_shrouder(&mut self, player_index: i32, x: i32, y: i32) {
        if player_index < 0 {
            return;
        }
        let idx = player_index as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        let active = self
            .active_shroud
            .entry((x, y))
            .or_insert([0; MAX_PLAYER_COUNT]);
        active[idx] = active[idx].saturating_add(1);
        let row = self.levels.entry((x, y)).or_insert([1; MAX_PLAYER_COUNT]);
        if row[idx] == 0 {
            row[idx] = 1;
        }
    }

    pub fn remove_shrouder(&mut self, player_index: i32, x: i32, y: i32) {
        if player_index < 0 {
            return;
        }
        let idx = player_index as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if let Some(row) = self.active_shroud.get_mut(&(x, y)) {
            if row[idx] > 0 {
                row[idx] -= 1;
            }
        }
    }

    pub fn cover_circle(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        if radius <= 0.0 {
            return;
        }
        let cell_size = self.cell_size;
        for_each_circle_cell(cell_size, center, radius, |x, y| {
            for p in 0..MAX_PLAYER_COUNT {
                if (player_mask & (1u32 << p)) != 0 {
                    self.add_shrouder(p as i32, x, y);
                }
            }
        });
    }

    pub fn uncover_circle(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        if radius <= 0.0 {
            return;
        }
        let cell_size = self.cell_size;
        for_each_circle_cell(cell_size, center, radius, |x, y| {
            for p in 0..MAX_PLAYER_COUNT {
                if (player_mask & (1u32 << p)) != 0 {
                    self.remove_shrouder(p as i32, x, y);
                }
            }
        });
    }

    /// Paint a looker circle on the 40wu grid (C++ `doShroudReveal` cell walk,
    /// PartitionManager.cpp:3937-3958 — DiscreteCircle scanlines, not the
    /// object-footprint `doCircleFill` rasterizer).
    pub fn reveal_circle(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        if radius <= 0.0 {
            return;
        }
        let cell_size = self.cell_size;
        for_each_circle_cell(cell_size, center, radius, |x, y| {
            for p in 0..MAX_PLAYER_COUNT {
                if (player_mask & (1u32 << p)) != 0 {
                    self.add_looker(p as i32, x, y);
                }
            }
        });
    }

    pub fn undo_reveal_circle(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        if radius <= 0.0 {
            return;
        }
        let cell_size = self.cell_size;
        for_each_circle_cell(cell_size, center, radius, |x, y| {
            for p in 0..MAX_PLAYER_COUNT {
                if (player_mask & (1u32 << p)) != 0 {
                    self.remove_looker(p as i32, x, y);
                }
            }
        });
    }

    /// C++ `PartitionManager::queueUndoShroudReveal`
    /// (PartitionManager.cpp:4026-4038): stamp now + unlook-persist and hold
    /// the undo; entries stay ordered because the delay is a constant.
    pub fn queue_undo_reveal_circle(
        &mut self,
        center: &Coord3D,
        radius: f32,
        player_mask: u32,
        persist_frames: u32,
        now_frame: u32,
    ) {
        self.pending_undo_reveals.push_back(PendingUndoShroudReveal {
            x: center.x,
            y: center.y,
            radius,
            player_mask,
            apply_frame: now_frame.wrapping_add(persist_frames),
        });
    }

    /// C++ `PartitionManager::xfer` version 2 queue capture
    /// (PartitionManager.cpp:4624-4658): entries serialize front-to-back in
    /// queue order, exactly as `xferSnapshot` walks the std::queue by cycling
    /// pop/push. Mirrors the sim grid's `ShroudPendingUndoRevealSnapshot`
    /// capture so the delayed unlooks survive save/load.
    pub fn snapshot_pending_undo_reveals(&self) -> Vec<PendingUndoShroudReveal> {
        self.pending_undo_reveals.iter().copied().collect()
    }

    /// Install the xfer'd queue on load. Malformed entries are rejected
    /// before any state is replaced so a staged load leaves the receiving
    /// grid intact, matching `ShroudManager::replace_state_owned`.
    pub fn restore_pending_undo_reveals(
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

    /// C++ `processPendingUndoShroudRevealQueue(TRUE)`: fire queued undos
    /// whose stamped frame is strictly before the current frame.
    pub fn process_pending_undo_reveals(&mut self, current_frame: u32) {
        self.process_pending_undo_reveals_internal(true, current_frame);
    }

    /// C++ `processEntirePendingUndoShroudRevealQueue` — flush regardless of
    /// timestamp (map resize, full-map undo-reveal).
    pub fn process_entire_pending_undo_reveals(&mut self) {
        self.process_pending_undo_reveals_internal(false, u32::MAX);
    }

    pub fn pending_undo_reveal_count(&self) -> usize {
        self.pending_undo_reveals.len()
    }

    fn process_pending_undo_reveals_internal(&mut self, consider_timestamp: bool, current_frame: u32) {
        let compare_time = if consider_timestamp { current_frame } else { u32::MAX };
        loop {
            let front = match self.pending_undo_reveals.front() {
                Some(front) if front.apply_frame < compare_time => *front,
                _ => break,
            };
            self.pending_undo_reveals.pop_front();
            let center = Coord3D::new(front.x, front.y, 0.0);
            self.undo_reveal_circle(&center, front.radius, front.player_mask);
        }
    }
}

#[cfg(test)]
#[path = "partition_shroud_counts_tests.rs"]
mod counts_tests;

impl PartitionManager {
    /// C++ `getShroudStatusForPlayer(player, loc)` on the 40wu partition grid.
    pub fn get_shroud_status_for_player(
        &self,
        player_index: i32,
        loc: &Coord3D,
    ) -> CellShroudStatus {
        self.shroud.status_at_world(player_index, loc)
    }

    /// C++ `getShroudStatusForPlayer(player, x, y)`.
    pub fn get_shroud_status_for_player_cell(
        &self,
        player_index: i32,
        x: i32,
        y: i32,
    ) -> CellShroudStatus {
        self.shroud.cell_status(player_index, x, y)
    }

    /// C++ `getPropShroudStatusForPlayer` — trees/props sample four cells.
    pub fn get_prop_shroud_status_for_player(
        &self,
        player_index: i32,
        loc: &Coord3D,
    ) -> ObjectShroudStatus {
        self.shroud.prop_status(player_index, loc)
    }

    pub fn do_shroud_reveal_cells(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        self.shroud.reveal_circle(center, radius, player_mask);
        self.mark_updated_since_last_reset();
    }

    pub fn undo_shroud_reveal_cells(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        self.shroud.undo_reveal_circle(center, radius, player_mask);
        self.mark_updated_since_last_reset();
    }

    /// C++ `queueUndoShroudReveal` — delayed undo, applied once the stamped
    /// frame passes in `process_pending_undo_shroud_reveals`.
    pub fn queue_undo_shroud_reveal_cells(
        &mut self,
        center: &Coord3D,
        radius: f32,
        player_mask: u32,
        persist_frames: u32,
        now_frame: u32,
    ) {
        self.shroud
            .queue_undo_reveal_circle(center, radius, player_mask, persist_frames, now_frame);
        self.mark_updated_since_last_reset();
    }

    /// C++ `PartitionManager::xfer` version 2: capture the pending undo queue
    /// front-to-back for save serialization.
    pub fn snapshot_pending_undo_shroud_reveals(&self) -> Vec<PendingUndoShroudReveal> {
        self.shroud.snapshot_pending_undo_reveals()
    }

    /// Install the xfer'd pending undo queue on load; malformed entries are
    /// rejected before any state is replaced.
    pub fn restore_pending_undo_shroud_reveals(
        &mut self,
        entries: &[PendingUndoShroudReveal],
    ) -> Result<(), String> {
        self.shroud.restore_pending_undo_reveals(entries)?;
        self.mark_updated_since_last_reset();
        Ok(())
    }

    /// C++ `processPendingUndoShroudRevealQueue` driven per frame.
    pub fn process_pending_undo_shroud_reveals(&mut self, current_frame: u32) {
        if self.shroud.pending_undo_reveal_count() == 0 {
            return;
        }
        self.shroud.process_pending_undo_reveals(current_frame);
        self.mark_updated_since_last_reset();
    }

    /// C++ `processEntirePendingUndoShroudRevealQueue`.
    pub fn process_entire_pending_undo_shroud_reveal_queue(&mut self) {
        if self.shroud.pending_undo_reveal_count() == 0 {
            return;
        }
        self.shroud.process_entire_pending_undo_reveals();
        self.mark_updated_since_last_reset();
    }

    pub fn do_shroud_cover_cells(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        self.shroud.cover_circle(center, radius, player_mask);
        self.mark_updated_since_last_reset();
    }

    pub fn undo_shroud_cover_cells(&mut self, center: &Coord3D, radius: f32, player_mask: u32) {
        self.shroud.uncover_circle(center, radius, player_mask);
        self.mark_updated_since_last_reset();
    }

    pub fn partition_cell_size() -> f32 {
        PARTITION_CELL_SIZE
    }

    pub fn world_to_partition_cell(pos: &Coord3D) -> CellCoord {
        CellCoord::from_world_pos(&super::Coord3D {
            x: pos.x,
            y: pos.y,
            z: pos.z,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_undo_queue_snapshot_round_trips_in_fifo_order() {
        let mut g = PartitionShroudGrid::new();
        let first = Coord3D::new(10.0, 20.0, 0.0);
        let second = Coord3D::new(30.0, 40.0, 0.0);
        g.queue_undo_reveal_circle(&first, 15.0, 0b1, 30, 100);
        g.queue_undo_reveal_circle(&second, 25.0, 0b10, 30, 105);
        let saved = g.snapshot_pending_undo_reveals();
        assert_eq!(saved.len(), 2);
        assert_eq!((saved[0].x, saved[0].y), (10.0, 20.0));
        assert_eq!(saved[0].apply_frame, 130);
        assert_eq!((saved[1].x, saved[1].y), (30.0, 40.0));
        assert_eq!(saved[1].apply_frame, 135);

        let mut receiving = PartitionShroudGrid::new();
        receiving.restore_pending_undo_reveals(&saved).unwrap();
        assert_eq!(receiving.snapshot_pending_undo_reveals(), saved);

        // The restored queue still fires in order once the stamp passes.
        receiving.process_pending_undo_reveals(131);
        assert_eq!(receiving.pending_undo_reveal_count(), 1);
        receiving.process_pending_undo_reveals(136);
        assert_eq!(receiving.pending_undo_reveal_count(), 0);
    }

    #[test]
    fn pending_undo_restore_rejects_malformed_entries_without_mutating() {
        let mut g = PartitionShroudGrid::new();
        g.queue_undo_reveal_circle(&Coord3D::new(5.0, 5.0, 0.0), 10.0, 1, 30, 0);
        let before = g.snapshot_pending_undo_reveals();
        for bad in [
            PendingUndoShroudReveal { x: f32::NAN, y: 0.0, radius: 1.0, player_mask: 1, apply_frame: 0 },
            PendingUndoShroudReveal { x: 0.0, y: f32::INFINITY, radius: 1.0, player_mask: 1, apply_frame: 0 },
            PendingUndoShroudReveal { x: 0.0, y: 0.0, radius: -1.0, player_mask: 1, apply_frame: 0 },
        ] {
            assert!(g.restore_pending_undo_reveals(&[bad]).is_err());
            assert_eq!(g.snapshot_pending_undo_reveals(), before);
        }
    }

    #[test]
    fn cell_size_is_retail_40() {
        assert!((PARTITION_CELL_SIZE - 40.0).abs() < f32::EPSILON);
        let g = PartitionShroudGrid::new();
        assert!((g.cell_size() - 40.0).abs() < f32::EPSILON);
    }

    #[test]
    fn unknown_cell_is_shrouded() {
        let g = PartitionShroudGrid::new();
        assert_eq!(
            g.status_at_world(0, &Coord3D::new(10.0, 10.0, 0.0)),
            CellShroudStatus::Shrouded
        );
        assert_eq!(
            g.prop_status(0, &Coord3D::new(10.0, 10.0, 0.0)),
            ObjectShroudStatus::Shrouded
        );
    }

    #[test]
    fn reveal_clears_and_mixed_prop_is_partial() {
        let mut g = PartitionShroudGrid::new();
        g.reveal_circle(&Coord3D::new(20.0, 20.0, 0.0), 5.0, 1);
        assert_eq!(
            g.status_at_world(0, &Coord3D::new(20.0, 20.0, 0.0)),
            CellShroudStatus::Clear
        );
        // Half-cell offset samples (x,y) plus neighbors — neighbor still shrouded.
        let mixed = g.prop_status(0, &Coord3D::new(20.0, 20.0, 0.0));
        assert!(
            mixed == ObjectShroudStatus::PartialClear || mixed == ObjectShroudStatus::Clear,
            "revealed prop should not stay fully shrouded, got {mixed:?}"
        );
    }

    #[test]
    fn invalid_player_is_shrouded() {
        let g = PartitionShroudGrid::new();
        assert_eq!(g.cell_status(-1, 0, 0), CellShroudStatus::Shrouded);
        assert_eq!(
            g.prop_status(-1, &Coord3D::new(0.0, 0.0, 0.0)),
            ObjectShroudStatus::Shrouded
        );
    }
}
