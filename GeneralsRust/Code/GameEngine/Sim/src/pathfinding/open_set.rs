// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// Open-list machinery: the search node record, its cost comparator and the
// binary-heap open set that reproduces C++ putOnSortedOpenList()'s FIFO
// tie-break for equal costs.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use super::cell::{GridCoord, PathfindLayerEnum};

/// Internal A* key: C++ keeps a distinct PathfindCell per (x, y, layer).
/// Public GridCoord stays (x, y); layer is search-only.
pub(crate) type SearchKey = (GridCoord, PathfindLayerEnum);

/// One search's C++ PathfindCellInfo fields for an admitted cell.
pub(super) struct SearchVisit {
    pub(super) g_score: u32,
    pub(super) parent: Option<SearchKey>,
    pub(super) closed: bool,
    pub(super) blocked_by_ally: bool,
}

impl SearchVisit {
    pub(super) fn open(g_score: u32, parent: Option<SearchKey>, blocked_by_ally: bool) -> Self {
        Self { g_score, parent, closed: false, blocked_by_ally }
    }

    #[cfg(test)]
    pub(super) fn accepts(&self, node: &AStarNode) -> bool {
        !self.closed && node.g_score <= self.g_score
    }
}

/// Maximum grid cell count backed by the dense generation-stamped ground table.
/// Covers maps up to 2048x2048 (32 MiB for 8-byte slots); larger grids fall back
/// to `sparse` without risking runaway scratch allocations.
const MAX_DENSE_GROUND_CELLS: usize = 4_194_304;

/// One slot in the generation-stamped ground visit table.
/// `stamp == 0` is never a live generation so zero-initialized slots are empty.
#[derive(Clone, Copy, Default)]
struct VisitSlot {
    stamp: u32,
    idx: u32,
}

/// Most probes hit the ground. A generation-stamped dense table gives O(1)
/// lookup and O(1) clear across repeated searches with zero hashing and zero
/// per-query heap allocations. Decks and extraordinarily large maps keep
/// sparse membership. Neither storage order influences the heap.
#[derive(Default)]
pub(super) struct SearchVisits {
    width: usize,
    height: usize,
    slots: Vec<VisitSlot>,
    current_gen: u32,
    /// Per-cell cached result of the line-seed `clear` predicate.
    /// Always stamped with an even `line_gen >= 2`:
    /// `entry == line_gen` => false, `entry == line_gen | 1` => true.
    line_clear: Vec<u32>,
    line_gen: u32,
    records: Vec<SearchVisit>,
    sparse: rustc_hash::FxHashMap<SearchKey, SearchVisit>,
}

impl SearchVisits {
    /// Reset this visit table for a new search on a `width x height` grid,
    /// retaining allocated backing buffers across searches.
    pub(super) fn begin(&mut self, width: usize, height: usize) {
        self.records.clear();
        if !self.sparse.is_empty() {
            self.sparse.clear();
        }
        let cells = width.saturating_mul(height);
        if cells == 0 || cells > MAX_DENSE_GROUND_CELLS {
            self.width = 0;
            self.height = 0;
            return;
        }
        self.width = width;
        self.height = height;
        if self.slots.len() != cells {
            self.slots.clear();
            self.slots.resize(cells, VisitSlot::default());
            self.line_clear.clear();
            self.current_gen = 1;
            self.line_gen = 2;
        } else {
            self.current_gen = self.current_gen.wrapping_add(1);
            if self.current_gen == 0 {
                self.slots.fill(VisitSlot::default());
                self.current_gen = 1;
            }
            self.line_gen = self.line_gen.wrapping_add(2);
            if self.line_gen == 0 {
                if !self.line_clear.is_empty() {
                    self.line_clear.fill(0);
                }
                self.line_gen = 2;
            }
        }
    }

    #[inline]
    pub(super) fn dense_enabled(&self) -> bool {
        self.width != 0
    }

    // Only cache predicate results for this search. Scores and parents
    // must still be reconsidered on every line crossing.
    #[inline]
    pub(super) fn ground_line_clear_idx(&mut self, idx: usize, check: impl FnOnce() -> bool) -> bool {
        if self.line_clear.len() != self.slots.len() {
            self.line_clear.clear();
            self.line_clear.resize(self.slots.len(), 0);
            self.line_gen = 2;
        }
        let stamp = self.line_gen;
        let entry = self.line_clear[idx];
        if entry == stamp {
            return false;
        }
        if entry == (stamp | 1) {
            return true;
        }
        let clear = check();
        self.line_clear[idx] = stamp | (clear as u32);
        clear
    }

    #[inline]
    fn slot(&self, &(coord, layer): &SearchKey) -> Option<usize> {
        if layer != PathfindLayerEnum::Ground {
            return None;
        }
        let x = coord.x as usize;
        let y = coord.y as usize;
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(y * self.width + x)
    }

    #[inline]
    pub(super) fn get(&self, key: &SearchKey) -> Option<&SearchVisit> {
        match self.slot(key) {
            Some(i) => {
                let slot = self.slots[i];
                (slot.stamp == self.current_gen)
                    .then(|| self.records.get(slot.idx as usize))
                    .flatten()
            }
            None => self.sparse.get(key),
        }
    }

    #[inline]
    pub(super) fn get_mut(&mut self, key: &SearchKey) -> Option<&mut SearchVisit> {
        match self.slot(key) {
            Some(i) => self.get_ground_mut_idx(i),
            None => self.sparse.get_mut(key),
        }
    }

    #[inline]
    pub(super) fn get_ground_mut_idx(&mut self, idx: usize) -> Option<&mut SearchVisit> {
        let slot = self.slots[idx];
        (slot.stamp == self.current_gen)
            .then(|| self.records.get_mut(slot.idx as usize))
            .flatten()
    }

    #[inline]
    pub(super) fn insert(&mut self, key: SearchKey, visit: SearchVisit) {
        match self.slot(&key) {
            Some(i) => self.insert_ground_idx(i, visit),
            None => {
                self.sparse.insert(key, visit);
            }
        }
    }

    #[inline]
    pub(super) fn insert_ground_idx(&mut self, idx: usize, visit: SearchVisit) {
        let slot = self.slots[idx];
        if slot.stamp != self.current_gen {
            let rec_idx = self.records.len() as u32;
            self.records.push(visit);
            self.slots[idx] = VisitSlot {
                stamp: self.current_gen,
                idx: rec_idx,
            };
        } else {
            self.records[slot.idx as usize] = visit;
        }
    }

    #[inline]
    pub(super) fn contains_key(&self, key: &SearchKey) -> bool {
        match self.slot(key) {
            Some(i) => self.slots[i].stamp == self.current_gen,
            None => self.sparse.contains_key(key),
        }
    }

    #[inline]
    pub(super) fn contains_ground_idx(&self, idx: usize) -> bool {
        self.slots[idx].stamp == self.current_gen
    }

    /// Combined liveness check, close mark, and parent-coord read for `pop_live`.
    #[inline]
    pub(super) fn accept_and_close(&mut self, node: &AStarNode) -> Option<Option<GridCoord>> {
        let visit = if node.layer == PathfindLayerEnum::Ground && self.width != 0 {
            let x = node.coord.x as usize;
            let y = node.coord.y as usize;
            if x >= self.width || y >= self.height {
                return None;
            }
            let slot = self.slots[y * self.width + x];
            if slot.stamp != self.current_gen {
                return None;
            }
            self.records.get_mut(slot.idx as usize)?
        } else {
            self.sparse.get_mut(&(node.coord, node.layer))?
        };
        if !visit.closed && node.g_score <= visit.g_score {
            visit.closed = true;
            Some(visit.parent.map(|parent| parent.0))
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.records.len() + self.sparse.len()
    }
}

impl std::ops::Index<&SearchKey> for SearchVisits {
    type Output = SearchVisit;

    fn index(&self, key: &SearchKey) -> &Self::Output {
        self.get(key).expect("a queued cell has a visit")
    }
}

/// A* node for priority queue
/// Matches C++ PathfindCell structure at AIPathfind.cpp:6137-6357
#[derive(Debug, Clone)]
pub(crate) struct AStarNode {
    pub(crate) coord: GridCoord,
    pub(crate) layer: PathfindLayerEnum,
    pub(crate) g_score: u32, // Cost from start
    pub(crate) f_score: u32, // g_score + h_score
    /// FIFO position assigned at enqueue time. CPP inserts after existing
    /// nodes with the same total cost.
    pub(crate) enqueue_order: u64,
}

impl PartialEq for AStarNode {
    fn eq(&self, other: &Self) -> bool {
        self.f_score == other.f_score && self.enqueue_order == other.enqueue_order
    }
}

impl Eq for AStarNode {}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AStarNode {
    /// Min-heap by total cost, then stable enqueue order.
    /// Matches CPP PathfindCell::putOnSortedOpenList()'s insertion-after-equals.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .cmp(&self.f_score)
            .then_with(|| other.enqueue_order.cmp(&self.enqueue_order))
    }
}

/// Open-list storage preserving CPP's stable insertion order for equal costs.
/// Decreased nodes are enqueued as new generations; callers reject stale
/// generations against their current search record.
pub(crate) struct OpenSet {
    nodes: BinaryHeap<AStarNode>,
    /// Rebased directly by the comparator fixtures when pinning overflow.
    pub(crate) next_enqueue_order: u64,
}

impl OpenSet {
    pub(crate) fn new() -> Self {
        Self {
            nodes: BinaryHeap::new(),
            next_enqueue_order: 0,
        }
    }

    #[inline]
    pub(crate) fn clear(&mut self) {
        self.nodes.clear();
        self.next_enqueue_order = 0;
    }

    #[inline]
    pub(crate) fn push(&mut self, mut node: AStarNode) {
        if self.next_enqueue_order == u64::MAX {
            self.rebase_enqueue_order();
        }
        node.enqueue_order = self.next_enqueue_order;
        self.next_enqueue_order += 1;
        self.nodes.push(node);
    }

    /// Rebase before counter overflow while preserving the chronological order
    /// of every queued generation, including stale entries not yet drained.
    fn rebase_enqueue_order(&mut self) {
        let mut nodes = self.nodes.drain().collect::<Vec<_>>();
        nodes.sort_by_key(|node| node.enqueue_order);
        for (order, node) in nodes.iter_mut().enumerate() {
            node.enqueue_order = u64::try_from(order)
                .expect("resident A* open set must fit the enqueue-order counter");
        }
        self.next_enqueue_order = u64::try_from(nodes.len())
            .expect("resident A* open set must fit the enqueue-order counter");
        self.nodes = BinaryHeap::from(nodes);
    }

    #[inline]
    pub(crate) fn pop_live(&mut self, mut is_live: impl FnMut(&AStarNode) -> bool) -> Option<AStarNode> {
        while let Some(node) = self.nodes.pop() {
            if is_live(&node) {
                return Some(node);
            }
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }
}
