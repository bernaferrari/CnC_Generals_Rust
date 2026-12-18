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

/// Most probes hit the ground. One-based indices let a short route
/// allocate only the visits it uses. Decks and unusually large maps
/// keep sparse membership. Neither storage order influences the heap.
#[derive(Default)]
pub(super) struct SearchVisits {
    width: usize,
    ground: Vec<u32>,
    line_clear: Vec<Option<bool>>,
    records: Vec<SearchVisit>,
    sparse: rustc_hash::FxHashMap<SearchKey, SearchVisit>,
}

impl SearchVisits {
    pub(super) fn for_grid(width: usize, height: usize) -> Self {
        // Bound zero-initialization to 256 KiB even for a one-cell query.
        let cells = width.saturating_mul(height);
        if cells > 65536 { return Self::default(); }
        Self { width, ground: vec![0; cells], ..Self::default() }
    }

    // Only cache predicate results for this search. Scores and parents
    // must still be reconsidered on every line crossing.
    pub(super) fn ground_line_clear(&mut self, key: SearchKey, check: impl FnOnce() -> bool) -> bool {
        let Some(i) = self.slot(&key) else { return check() };
        if self.line_clear.is_empty() {
            self.line_clear.resize(self.ground.len(), None);
        }
        *self.line_clear[i].get_or_insert_with(check)
    }

    fn slot(&self, &(coord, layer): &SearchKey) -> Option<usize> {
        if layer != PathfindLayerEnum::Ground || coord.x as usize >= self.width || coord.y < 0 {
            return None;
        }
        let index = coord.y as usize * self.width + coord.x as usize;
        (index < self.ground.len()).then_some(index)
    }

    pub(super) fn get(&self, key: &SearchKey) -> Option<&SearchVisit> {
        match self.slot(key) {
            Some(i) => self.records.get(self.ground[i].wrapping_sub(1) as usize),
            None => self.sparse.get(key),
        }
    }

    pub(super) fn get_mut(&mut self, key: &SearchKey) -> Option<&mut SearchVisit> {
        match self.slot(key) {
            Some(i) => self.records.get_mut(self.ground[i].wrapping_sub(1) as usize),
            None => self.sparse.get_mut(key),
        }
    }

    pub(super) fn insert(&mut self, key: SearchKey, visit: SearchVisit) {
        match self.slot(&key) {
            Some(i) if self.ground[i] == 0 => {
                self.records.push(visit);
                self.ground[i] = self.records.len() as u32;
            }
            Some(i) => self.records[self.ground[i] as usize - 1] = visit,
            None => { self.sparse.insert(key, visit); }
        }
    }

    pub(super) fn contains_key(&self, key: &SearchKey) -> bool {
        match self.slot(key) {
            Some(i) => self.ground[i] != 0,
            None => self.sparse.contains_key(key),
        }
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize { self.records.len() + self.sparse.len() }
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
