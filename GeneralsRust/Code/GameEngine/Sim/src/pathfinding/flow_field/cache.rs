//! Deterministic bounded LRU cache and localized parent-tree invalidation for [`FlowField`].

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};

use crate::pathfinding::cell::{GridCoord, LocomotorSurfaceTypeMask, SURFACE_GROUND};

use super::cost_map::{CostField, GridRect, WalkabilityMap};
use super::field::{FlowField, NO_PARENT};
use super::{IMPASSABLE_COST, NEIGHBOR_DIRS, UNREACHABLE_COST, grid_index};

/// Cardinal-pair offsets bracketing each diagonal corner around a blocked cell.
const CORNER_PAIRS: [((i32, i32), (i32, i32)); 4] = [
    ((-1, 0), (0, -1)),
    ((1, 0), (0, -1)),
    ((-1, 0), (0, 1)),
    ((1, 0), (0, 1)),
];

/// Statistics describing a localized flow-field repair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalRecomputeStats {
    pub full_rebuild: bool,
    pub invalidated_cells: usize,
    pub updated_cells: usize,
}

/// Mutable scratch state for bounded parent-tree invalidation and open-heap seeding.
struct RepairState<'a> {
    width: usize,
    height: usize,
    integration: &'a mut [u32],
    parent: &'a mut [u32],
    invalidated: Vec<bool>,
    queue: VecDeque<GridCoord>,
    list: Vec<GridCoord>,
    heap: BinaryHeap<Reverse<(u32, i32, i32)>>,
}

impl RepairState<'_> {
    #[inline]
    fn idx(&self, coord: GridCoord) -> Option<usize> {
        grid_index(coord, self.width, self.height)
    }

    fn mark_invalid(&mut self, coord: GridCoord) {
        let Some(idx) = self.idx(coord) else {
            return;
        };
        if self.invalidated[idx] {
            return;
        }
        self.invalidated[idx] = true;
        self.integration[idx] = UNREACHABLE_COST;
        self.parent[idx] = NO_PARENT;
        self.queue.push_back(coord);
        self.list.push(coord);
    }

    fn seed(&mut self, grid: &impl CostField, seeded: &mut [bool], coord: GridCoord) {
        let Some(ci) = self.idx(coord) else {
            return;
        };
        if seeded[ci] {
            return;
        }
        let cost = self.integration[ci];
        if cost != UNREACHABLE_COST && grid.traversal_cost(coord) != IMPASSABLE_COST {
            seeded[ci] = true;
            self.heap.push(Reverse((cost, coord.y, coord.x)));
        }
    }
}

impl FlowField {
    /// Recomputes a localized obstruction change inside `dirty` using bounded dynamic
    /// invalidation and exact integer Dijkstra repair, falling back to a full rebuild
    /// if the invalidated fraction exceeds `fallback_threshold_ratio`.
    pub fn recompute_local_region(
        &mut self,
        grid: &impl CostField,
        dirty: GridRect,
        fallback_threshold_ratio: f32,
    ) -> LocalRecomputeStats {
        let width = self.width();
        let height = self.height();
        let total = width.saturating_mul(height);
        if total == 0 || grid.width() != width || grid.height() != height {
            let len = self.reset_for_grid_resize(grid);
            return LocalRecomputeStats {
                full_rebuild: true,
                invalidated_cells: len,
                updated_cells: len,
            };
        }

        let Some(clamped_dirty) = dirty.clamp_to_grid(width, height) else {
            self.set_grid_revision(grid.revision());
            return LocalRecomputeStats {
                full_rebuild: false,
                invalidated_cells: 0,
                updated_cells: 0,
            };
        };
        let threshold_cells = ((total as f32) * fallback_threshold_ratio.clamp(0.0, 1.0)) as usize;
        let expanded = clamped_dirty
            .expanded_clamped(1, width, height)
            .unwrap_or(clamped_dirty);

        if expanded.area() > threshold_cells {
            return self.full_rebuild_stats(grid, total);
        }

        let (goals, integration, parent) = self.buffers_mut();
        let mut repair = RepairState {
            width,
            height,
            integration,
            parent,
            invalidated: vec![false; total],
            queue: VecDeque::new(),
            list: Vec::new(),
            heap: BinaryHeap::new(),
        };

        // Phase 1a: invalidate cells in `dirty` (keeping passable goals anchored at 0)
        // and any diagonal steps whose corner cell inside `dirty` became impassable.
        for y in clamped_dirty.min.y..=clamped_dirty.max.y {
            for x in clamped_dirty.min.x..=clamped_dirty.max.x {
                let c = GridCoord::new(x, y);
                if goals.binary_search(&c).is_ok() && grid.is_passable(c) {
                    if let Some(ci) = repair.idx(c) {
                        repair.integration[ci] = 0;
                        repair.parent[ci] = NO_PARENT;
                        repair.heap.push(Reverse((0, c.y, c.x)));
                    }
                    continue;
                }
                repair.mark_invalid(c);

                if !grid.is_passable(c) {
                    for ((ax, ay), (bx, by)) in CORNER_PAIRS {
                        let a = GridCoord::new(x + ax, y + ay);
                        let b = GridCoord::new(x + bx, y + by);
                        if let (Some(ai), Some(bi)) = (repair.idx(a), repair.idx(b)) {
                            if repair.parent[ai] == bi as u32 {
                                repair.mark_invalid(a);
                            }
                            if repair.parent[bi] == ai as u32 {
                                repair.mark_invalid(b);
                            }
                        }
                    }
                }
            }
        }

        // Phase 1b: cascade invalidation down the parent tree.
        while let Some(u) = repair.queue.pop_front() {
            if repair.list.len() > threshold_cells {
                return self.full_rebuild_stats(grid, total);
            }
            let Some(ui) = repair.idx(u) else {
                continue;
            };
            for &(dx, dy) in &NEIGHBOR_DIRS {
                let w = GridCoord::new(u.x + dx, u.y + dy);
                if let Some(wi) = repair.idx(w)
                    && !repair.invalidated[wi]
                    && repair.parent[wi] == ui as u32
                {
                    repair.mark_invalid(w);
                }
            }
        }

        // Phase 2: seed open heap with valid cells in `expanded` and valid boundary neighbors
        // of every invalidated cell.
        let mut seeded = vec![false; total];
        for y in expanded.min.y..=expanded.max.y {
            for x in expanded.min.x..=expanded.max.x {
                repair.seed(grid, &mut seeded, GridCoord::new(x, y));
            }
        }
        let invalidated_list = std::mem::take(&mut repair.list);
        for &inv in &invalidated_list {
            for &(dx, dy) in &NEIGHBOR_DIRS {
                repair.seed(grid, &mut seeded, GridCoord::new(inv.x + dx, inv.y + dy));
            }
        }
        let mut heap = repair.heap;

        // Phase 3: bounded integer Dijkstra repair.
        let mut dir_dirty: Vec<GridCoord> = invalidated_list.clone();
        for y in expanded.min.y..=expanded.max.y {
            for x in expanded.min.x..=expanded.max.x {
                dir_dirty.push(GridCoord::new(x, y));
            }
        }
        let mut updated_cells = 0usize;
        self.relax_from_heap(grid, &mut heap, |u| {
            dir_dirty.push(u);
            updated_cells += 1;
        });

        // Phase 4: refresh direction vectors only on affected cells and their 8-neighbors.
        let mut refreshed = vec![false; total];
        for c in dir_dirty {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let n = GridCoord::new(c.x + dx, c.y + dy);
                    let Some(ni) = self.idx(n) else {
                        continue;
                    };
                    if !refreshed[ni] {
                        refreshed[ni] = true;
                        self.recompute_cell_direction(grid, n);
                    }
                }
            }
        }

        self.set_grid_revision(grid.revision());
        self.expand_computed_bounds(expanded);

        LocalRecomputeStats {
            full_rebuild: false,
            invalidated_cells: invalidated_list.len(),
            updated_cells,
        }
    }

    fn full_rebuild_stats(&mut self, grid: &impl CostField, total: usize) -> LocalRecomputeStats {
        self.full_dijkstra(grid);
        LocalRecomputeStats {
            full_rebuild: true,
            invalidated_cells: total,
            updated_cells: total,
        }
    }
}

/// Cache key identifying a shared flow field configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FlowFieldKey {
    pub goal_cell: GridCoord,
    pub surface_mask: LocomotorSurfaceTypeMask,
    pub clearance_radius: u8,
}

impl FlowFieldKey {
    /// Creates a ground-surface key with zero extra clearance radius.
    pub fn ground(goal_cell: GridCoord) -> Self {
        Self {
            goal_cell,
            surface_mask: SURFACE_GROUND,
            clearance_radius: 0,
        }
    }
}

#[derive(Debug, Clone)]
struct CacheEntry {
    field: FlowField,
    last_used_seq: u64,
    dirty_rect: Option<GridRect>,
}

/// Deterministic, bounded LRU cache of [`FlowField`] instances owned per world.
#[derive(Debug, Clone)]
pub struct FlowFieldCache {
    max_entries: usize,
    access_seq: u64,
    fallback_threshold_ratio: f32,
    entries: BTreeMap<FlowFieldKey, CacheEntry>,
}

impl FlowFieldCache {
    /// Creates a new cache holding up to `max_entries` flow fields.
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            access_seq: 0,
            fallback_threshold_ratio: 0.35,
            entries: BTreeMap::new(),
        }
    }

    /// Sets the fraction of grid cells above which localized repair falls back to full rebuild.
    pub fn with_fallback_threshold(mut self, ratio: f32) -> Self {
        self.fallback_threshold_ratio = ratio.clamp(0.0, 1.0);
        self
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.access_seq = 0;
    }

    /// Returns true if the cached entry for `key` currently has a pending dirty rectangle.
    pub fn is_dirty(&self, key: &FlowFieldKey) -> bool {
        self.entries
            .get(key)
            .is_some_and(|entry| entry.dirty_rect.is_some())
    }

    /// Returns a read-only reference to a cached field without mutating LRU order.
    pub fn peek(&self, key: &FlowFieldKey) -> Option<&FlowField> {
        self.entries.get(key).map(|entry| &entry.field)
    }

    /// Marks only cached flow fields whose active bounds overlap `rect` as dirty.
    ///
    /// Returns the number of overlapping entries marked dirty.
    pub fn invalidate_rect(&mut self, rect: GridRect, new_revision: u64) -> usize {
        let mut invalidated = 0usize;
        for entry in self.entries.values_mut() {
            if entry.field.overlaps_rect(&rect) {
                entry.dirty_rect = Some(
                    entry
                        .dirty_rect
                        .map(|existing| existing.union(&rect))
                        .unwrap_or(rect),
                );
                invalidated += 1;
            } else if entry.dirty_rect.is_none() && entry.field.grid_revision() < new_revision {
                entry.field.set_grid_revision(new_revision);
            }
        }
        invalidated
    }

    /// Returns a fresh or locally repaired flow field for `key` against `map`.
    pub fn get_or_build(&mut self, map: &WalkabilityMap, key: FlowFieldKey) -> &FlowField {
        let view = map.view(key.surface_mask, key.clearance_radius);
        self.get_or_build_with_cost_field(&view, key)
    }

    /// Returns a fresh or locally repaired flow field for `key` against any [`CostField`].
    pub fn get_or_build_with_cost_field(
        &mut self,
        grid: &impl CostField,
        key: FlowFieldKey,
    ) -> &FlowField {
        self.access_seq = self.access_seq.wrapping_add(1);
        let seq = self.access_seq;
        let rev = grid.revision();

        if !self.entries.contains_key(&key) {
            self.evict_lru_if_full();
        }

        let threshold = self.fallback_threshold_ratio;
        let entry = self
            .entries
            .entry(key)
            .and_modify(|existing| {
                existing.last_used_seq = seq;
                if let Some(dirty) = existing.dirty_rect.take() {
                    existing
                        .field
                        .recompute_local_region(grid, dirty, threshold);
                } else if existing.field.grid_revision() != rev {
                    existing.field = FlowField::build(grid, key.goal_cell);
                }
            })
            .or_insert_with(|| CacheEntry {
                field: FlowField::build(grid, key.goal_cell),
                last_used_seq: seq,
                dirty_rect: None,
            });
        &entry.field
    }

    fn evict_lru_if_full(&mut self) {
        if self.entries.len() < self.max_entries {
            return;
        }
        if let Some(victim_key) = self
            .entries
            .iter()
            .min_by_key(|(k, e)| (e.last_used_seq, **k))
            .map(|(k, _)| *k)
        {
            self.entries.remove(&victim_key);
        }
    }
}
