//! Narrow-passage / choke-point reservation scheduler preventing over-capacity deadlocks.

use std::collections::BTreeMap;

use crate::pathfinding::cell::GridCoord;

use super::PassageId;

/// Geometry and lane capacity of a narrow passage / choke point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassageSpan {
    pub id: PassageId,
    pub cells: Vec<GridCoord>,
    pub capacity: usize,
    pub traversal_ticks: u32,
}

/// Deterministic traversal slot inside a narrow passage (`[tick_start, tick_end)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PassageReservation {
    pub passage_id: PassageId,
    pub unit_id: u32,
    pub tick_start: u64,
    pub tick_end: u64,
    pub lane: usize,
}

impl PassageReservation {
    #[inline]
    fn is_active_at(&self, tick: u64) -> bool {
        self.tick_start <= tick && tick < self.tick_end
    }
}

#[derive(Debug, Clone)]
struct PassageState {
    span: PassageSpan,
    reservations: Vec<PassageReservation>,
}

/// Instance-owned narrow-passage reservation scheduler preventing over-capacity deadlocks.
#[derive(Debug, Clone, Default)]
pub struct PassageReservationTable {
    passages: BTreeMap<PassageId, PassageState>,
    cell_to_passage: BTreeMap<GridCoord, PassageId>,
}

impl PassageReservationTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a passage span definition.
    pub fn register_passage(&mut self, mut span: PassageSpan) {
        span.capacity = span.capacity.max(1);
        span.traversal_ticks = span.traversal_ticks.max(1);
        span.cells.sort();
        span.cells.dedup();

        if let Some(old) = self.passages.remove(&span.id) {
            for c in old.span.cells {
                if self.cell_to_passage.get(&c) == Some(&span.id) {
                    self.cell_to_passage.remove(&c);
                }
            }
        }
        for &c in &span.cells {
            self.cell_to_passage.insert(c, span.id);
        }
        self.passages.insert(
            span.id,
            PassageState {
                span,
                reservations: Vec::new(),
            },
        );
    }

    /// Returns the passage ID owning `cell`, if any.
    pub fn passage_for_cell(&self, cell: GridCoord) -> Option<PassageId> {
        self.cell_to_passage.get(&cell).copied()
    }

    /// Reserves the earliest deterministic non-overlapping `[tick_start, tick_end)` lane slot
    /// for `unit_id` on `passage_id` at or after `current_tick`.
    ///
    /// Idempotent if `unit_id` already holds a non-expired reservation on this passage.
    pub fn request_slot(
        &mut self,
        passage_id: PassageId,
        unit_id: u32,
        current_tick: u64,
        duration_ticks: Option<u32>,
    ) -> Option<PassageReservation> {
        let state = self.passages.get_mut(&passage_id)?;
        if let Some(existing) = state
            .reservations
            .iter()
            .copied()
            .find(|r| r.unit_id == unit_id && r.tick_end > current_tick)
        {
            return Some(existing);
        }

        let duration = duration_ticks.unwrap_or(state.span.traversal_ticks).max(1) as u64;
        let capacity = state.span.capacity.max(1);

        let mut best: Option<(u64, usize)> = None;
        for lane in 0..capacity {
            let mut cand = current_tick;
            for r in state.reservations.iter().filter(|r| r.lane == lane) {
                if r.tick_end <= cand {
                    continue;
                }
                if cand.saturating_add(duration) <= r.tick_start {
                    break;
                }
                cand = r.tick_end;
            }
            if best.is_none_or(|(bs, bl)| (cand, lane) < (bs, bl)) {
                best = Some((cand, lane));
            }
        }

        let (tick_start, lane) = best?;
        let reservation = PassageReservation {
            passage_id,
            unit_id,
            tick_start,
            tick_end: tick_start.saturating_add(duration),
            lane,
        };
        state.reservations.push(reservation);
        state
            .reservations
            .sort_by_key(|r| (r.tick_start, r.tick_end, r.lane, r.unit_id));
        Some(reservation)
    }

    /// Reserves slots deterministically for a batch of unit IDs sorted ascending.
    pub fn request_batch_slots(
        &mut self,
        passage_id: PassageId,
        unit_ids: &[u32],
        current_tick: u64,
        duration_ticks: Option<u32>,
    ) -> Vec<PassageReservation> {
        let mut ids: Vec<u32> = unit_ids.to_vec();
        ids.sort();
        ids.dedup();
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(res) = self.request_slot(passage_id, id, current_tick, duration_ticks) {
                out.push(res);
            }
        }
        out
    }

    /// Returns true if `unit_id` holds an active reservation covering `current_tick`.
    pub fn can_enter(&self, passage_id: PassageId, unit_id: u32, current_tick: u64) -> bool {
        self.passages.get(&passage_id).is_some_and(|state| {
            state
                .reservations
                .iter()
                .any(|r| r.unit_id == unit_id && r.is_active_at(current_tick))
        })
    }

    /// Number of active reservations overlapping `tick` (guaranteed `<= capacity`).
    pub fn active_count(&self, passage_id: PassageId, tick: u64) -> usize {
        self.passages.get(&passage_id).map_or(0, |state| {
            state
                .reservations
                .iter()
                .filter(|r| r.is_active_at(tick))
                .count()
        })
    }

    /// Number of reservations queued to begin strictly after `tick`.
    pub fn queued_count(&self, passage_id: PassageId, tick: u64) -> usize {
        self.passages.get(&passage_id).map_or(0, |state| {
            state
                .reservations
                .iter()
                .filter(|r| r.tick_start > tick)
                .count()
        })
    }

    /// Removes all reservations held by `unit_id` across every passage.
    pub fn release_unit(&mut self, unit_id: u32) {
        for state in self.passages.values_mut() {
            state.reservations.retain(|r| r.unit_id != unit_id);
        }
    }

    /// Prunes expired reservations (`tick_end <= current_tick`) deterministically.
    pub fn advance_tick(&mut self, current_tick: u64) {
        for state in self.passages.values_mut() {
            state.reservations.retain(|r| r.tick_end > current_tick);
        }
    }
}
