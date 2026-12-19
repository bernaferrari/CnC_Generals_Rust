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

    pub(super) fn accepts(&self, node: &AStarNode) -> bool {
        !self.closed && node.g_score <= self.g_score
    }
}

/// Generation-stamped persistent visit storage. Ground slots are validated
/// by `ground_gen[i] == generation`, so starting a new search is O(1) — no
/// grid-sized zeroing or reallocation no matter how large the map is.
/// Elevated layers keep sparse membership. Neither storage order influences
/// the heap.
pub(super) struct SearchVisits {
    width: usize,
    generation: u32,
    ground_gen: Vec<u32>,
    ground_idx: Vec<u32>,
    line_clear_gen: Vec<u32>,
    line_clear_val: Vec<u8>,
    records: Vec<SearchVisit>,
    sparse: rustc_hash::FxHashMap<SearchKey, SearchVisit>,
}

impl Default for SearchVisits {
    fn default() -> Self {
        Self {
            width: 0,
            generation: 1,
            ground_gen: Vec::new(),
            ground_idx: Vec::new(),
            line_clear_gen: Vec::new(),
            line_clear_val: Vec::new(),
            records: Vec::new(),
            sparse: rustc_hash::FxHashMap::default(),
        }
    }
}

impl SearchVisits {
    pub(super) fn for_grid(width: usize, height: usize) -> Self {
        let cells = width.saturating_mul(height);
        let mut visits = Self::default();
        visits.width = width;
        visits.ground_gen = vec![0; cells];
        visits.ground_idx = vec![0; cells];
        visits.line_clear_gen = vec![0; cells];
        visits.line_clear_val = vec![0; cells];
        visits
    }

    /// O(1) reset for a new search: stamp validation moves to a fresh
    /// generation, the record arena and sparse map retain their capacity.
    /// On generation wrap the validation vectors are zeroed once every
    /// four billion searches.
    pub(super) fn begin_search(&mut self, width: usize, height: usize) {
        let cells = width.saturating_mul(height);
        if width != self.width || self.ground_gen.len() != cells {
            self.width = width;
            self.ground_gen = vec![0; cells];
            self.ground_idx = vec![0; cells];
            self.line_clear_gen = vec![0; cells];
            self.line_clear_val = vec![0; cells];
            self.generation = 1;
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            for slot in self.ground_gen.iter_mut() {
                *slot = 0;
            }
            for slot in self.line_clear_gen.iter_mut() {
                *slot = 0;
            }
            self.generation = 1;
        }
        self.records.clear();
        self.sparse.clear();
    }

    // Only cache predicate results for this search. Scores and parents
    // must still be reconsidered on every line crossing.
    pub(super) fn ground_line_clear(&mut self, key: SearchKey, check: impl FnOnce() -> bool) -> bool {
        let Some(i) = self.slot(&key) else { return check() };
        if self.line_clear_gen[i] == self.generation {
            return self.line_clear_val[i] != 0;
        }
        let value = check();
        self.line_clear_gen[i] = self.generation;
        self.line_clear_val[i] = value as u8;
        value
    }

    fn slot(&self, &(coord, layer): &SearchKey) -> Option<usize> {
        if layer != PathfindLayerEnum::Ground || coord.x < 0 || coord.x as usize >= self.width || coord.y < 0 {
            return None;
        }
        let index = coord.y as usize * self.width + coord.x as usize;
        (index < self.ground_gen.len()).then_some(index)
    }

    #[inline]
    fn live_index(&self, i: usize) -> Option<usize> {
        (self.ground_gen[i] == self.generation).then_some(self.ground_idx[i].wrapping_sub(1) as usize)
    }

    pub(super) fn get(&self, key: &SearchKey) -> Option<&SearchVisit> {
        match self.slot(key) {
            Some(i) => self.live_index(i).and_then(|idx| self.records.get(idx)),
            None => self.sparse.get(key),
        }
    }

    pub(super) fn get_mut(&mut self, key: &SearchKey) -> Option<&mut SearchVisit> {
        match self.slot(key) {
            Some(i) => {
                let idx = self.live_index(i);
                idx.and_then(|idx| self.records.get_mut(idx))
            }
            None => self.sparse.get_mut(key),
        }
    }

    pub(super) fn insert(&mut self, key: SearchKey, visit: SearchVisit) {
        match self.slot(&key) {
            Some(i) if self.ground_gen[i] != self.generation => {
                self.records.push(visit);
                self.ground_idx[i] = self.records.len() as u32;
                self.ground_gen[i] = self.generation;
            }
            Some(i) => self.records[self.ground_idx[i] as usize - 1] = visit,
            None => { self.sparse.insert(key, visit); }
        }
    }

    pub(super) fn contains_key(&self, key: &SearchKey) -> bool {
        match self.slot(key) {
            Some(i) => self.ground_gen[i] == self.generation,
            None => self.sparse.contains_key(key),
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize { self.records.len() + self.sparse.len() }
}

/// Persistent per-finder search scratch: generation-stamped visit tables plus
/// the open heap. Owned on `AStarPathfinder` (zero process statics); reused
/// across every query so no search allocates grid-sized memory.
pub(crate) struct SearchScratch {
    pub(crate) visits: SearchVisits,
    pub(crate) open: OpenSet,
}

impl SearchScratch {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        Self {
            visits: SearchVisits::for_grid(width, height),
            open: OpenSet::new(),
        }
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

    /// Reuse heap capacity for a new search; identical semantics to a fresh
    /// `OpenSet::new()` (enqueue order restarts at zero).
    pub(crate) fn clear(&mut self) {
        self.nodes.clear();
        self.next_enqueue_order = 0;
    }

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
