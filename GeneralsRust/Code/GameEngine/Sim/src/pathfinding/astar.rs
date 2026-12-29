//! Grid storage, layered cell resolution and reusable A* scratch space.
//! The per-request algorithm lives in `search` (AIPathfind.cpp:6438-6694).

mod search;

use std::collections::{BTreeSet, HashSet};
use std::sync::Mutex;

use super::cell::{GridCoord, LAYER_LAST, PathfindCell, PathfindCellType, PathfindLayerEnum};
use super::open_set::{AStarNode, OpenSet, SearchKey, SearchVisit, SearchVisits};

/// Inputs for callers using the grid's own occupancy and tunneling rules.
#[derive(Default)]
pub struct GroundOptions<'a> {
    pub is_crusher: bool,
    pub allow_partial: bool,
    pub ignore_cells: Option<&'a HashSet<GridCoord>>,
    pub extra_cost: Option<&'a dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
    pub ground_height: Option<&'a dyn Fn(GridCoord) -> f32>,
}

/// Movement rules and live observations borrowed for a single path request.
/// Unspecified layers resolve to ground. No callbacks are retained by the finder.
#[derive(Default)]
pub struct SearchOptions<'a> {
    pub start_layer: PathfindLayerEnum,
    pub dest_layer: PathfindLayerEnum,
    pub is_crusher: bool,
    pub allow_partial: bool,
    pub ignore_cells: Option<&'a HashSet<GridCoord>>,
    /// Includes any host occupancy penalty or hard rejection.
    pub extra_cost: Option<&'a dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
    pub downhill_only: bool,
    pub ground_height: Option<&'a dyn Fn(GridCoord) -> f32>,
    pub force_passable: Option<&'a dyn Fn(GridCoord) -> bool>,
    /// Abort a line seed at disallowed cells without suppressing ordinary expansion.
    pub line_cell_ok: Option<&'a dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
    pub seed_line_to_goal: bool,
    pub starts_tunneling: bool,
    pub cell_allowed: Option<&'a dyn Fn(GridCoord) -> bool>,
    /// Permits a dozer step through a friendly obstacle without opening diagonal gaps.
    pub dozer_obstacle_ok: Option<&'a dyn Fn(GridCoord) -> bool>,
    pub blocked_by_ally: Option<&'a dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
}

const LAYER_GRID_SLOTS: usize = LAYER_LAST as usize + 1;

/// Reusable instance-owned scratch buffers for `search`.
struct SearchScratch {
    open_set: OpenSet,
    visits: SearchVisits,
}

impl Default for SearchScratch {
    fn default() -> Self {
        Self {
            open_set: OpenSet::new(),
            visits: SearchVisits::default(),
        }
    }
}

/// Callback value marking a footprint rejection (enemy-fixed or otherwise not
/// movable). Hosts may add the small ally surcharge to this base value; the
/// search subtracts the sentinel when tunneling admits the cell.
pub const OCCUPANCY_REJECT_COST: u32 = u32::MAX / 8;

/// A cell on the accepted A* parent chain, before Path node construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchPathNode {
    pub coord: GridCoord,
    pub layer: PathfindLayerEnum,
    /// C++ PathfindCellInfo::m_blockedByAlly for this search.
    pub blocked_by_ally: bool,
    /// The resolved cell's terrain type, used by prependCells at cliff boundaries.
    pub is_cliff: bool,
}

/// A* pathfinding algorithm implementation
/// Matches C++ Pathfinder::internalFindPath() at AIPathfind.cpp:6438-6694
pub struct AStarPathfinder {
    /// C++ `Pathfinder::m_map` — LAYER_GROUND cells flattened column-major
    /// (`idx = x * height + y`): one contiguous allocation where each x column
    /// stays a contiguous slice exactly as in the nested layout, so the
    /// expansion loop's 3-column prefetch still fetches linear memory.
    pub(crate) grid: Vec<PathfindCell>,
    /// C++ `Pathfinder::m_layers[layer]` — elevated layer cells, lazy-allocated
    /// and indexed directly by `PathfindLayerEnum as usize` (0..=15).
    /// Missing slot / CELL_IMPASSABLE → C++ `PathfindLayer::getCell` returns NULL
    /// and `Pathfinder::getCell` falls back to `m_map` (ground).
    layer_grids: [Option<Vec<Vec<Option<PathfindCell>>>>; LAYER_GRID_SLOTS],
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Contiguous ground-layer obstacle facts parallel to `grid`
    /// (C++ PathfindCellInfo::obstacleID / m_obstacleIsFence /
    /// m_obstacleIsTransparent). Presence is a flag bit, so even a zero
    /// ObjectID cannot alias with absence.
    pub(crate) ground_obstacles: Vec<super::cell::CellObstacle>,
    /// Elevated-layer obstacle facts (bridges/walls are a tiny minority of
    /// cells, so a hash table beats dense storage here).
    pub(crate) layer_obstacles: rustc_hash::FxHashMap<(i32, i32, u8), super::cell::CellObstacle>,
    /// Live count of fence-flagged cells across both obstacle tables, so the
    /// crusher fast path can skip all fence work when no fence exists.
    pub(crate) fence_cell_count: usize,
    /// Live count of occupied obstacle cells across both tables, so the
    /// owner-ignore fast path can skip lookups when nothing is owned.
    pub(crate) obstacle_cell_count: usize,
    /// Ground cells with a stamped connection to an elevated layer, in
    /// ground-grid visitation order (x, then y).
    pub(super) ground_connections: BTreeSet<GridCoord>,
    /// C++ markZonesDirty / needToCalculateZones: bumped by every mutator that
    /// can change zone connectivity (cell types, connect layers, fence flags).
    /// The hierarchical zone tables cache against this generation instead of
    /// rebuilding per query.
    pub(crate) zone_generation: u64,
    /// Cached `calculateZones` output and the generation it was built from.
    pub(super) hier_zone_cache: Option<(u64, Box<super::hierarchical::ZoneData>)>,
    /// Reusable instance-owned scratch buffers for `find_hierarchical_cell_path`
    /// (generation-stamped flat visited grid, node arena, open heap — zero per-query
    /// hashing or heap allocations).
    pub(super) hier_scratch: super::hierarchical::HierSearchScratch,
    /// Reusable instance-owned scratch buffers for `search` (generation-stamped
    /// ground visit table, line-seed predicate cache, and open heap).
    search_scratch: Mutex<SearchScratch>,
    /// C++ PathfindZoneManager block passability, indexed by block coordinate.
    pub(super) zone_blocks_wide: usize,
    pub(super) zone_blocks_high: usize,
    pub(super) zone_blocks_passable: Vec<bool>,
    pub(super) outside_zone_impassable: HashSet<(i32, i32)>,
}

impl AStarPathfinder {
    pub fn new(width: usize, height: usize) -> Self {
        let cells = width.saturating_mul(height);
        let grid = vec![PathfindCell::new(); cells];
        let zone_blocks_wide = width.div_ceil(Self::ZONE_BLOCK_SIZE as usize);
        let zone_blocks_high = height.div_ceil(Self::ZONE_BLOCK_SIZE as usize);
        Self {
            grid,
            layer_grids: std::array::from_fn(|_| None),
            width,
            height,
            ground_obstacles: vec![super::cell::CellObstacle::default(); cells],
            layer_obstacles: rustc_hash::FxHashMap::default(),
            fence_cell_count: 0,
            obstacle_cell_count: 0,
            ground_connections: BTreeSet::new(),
            zone_generation: 0,
            hier_zone_cache: None,
            hier_scratch: super::hierarchical::HierSearchScratch::new(),
            search_scratch: Mutex::default(),
            zone_blocks_wide,
            zone_blocks_high,
            zone_blocks_passable: vec![true; zone_blocks_wide * zone_blocks_high],
            outside_zone_impassable: HashSet::new(),
        }
    }

    pub fn reset(&mut self) {
        for cell in self.grid.iter_mut() {
            *cell = PathfindCell::new();
        }
        self.layer_grids.fill(None);
        for entry in self.ground_obstacles.iter_mut() {
            *entry = super::cell::CellObstacle::default();
        }
        self.layer_obstacles.clear();
        self.fence_cell_count = 0;
        self.obstacle_cell_count = 0;
        self.ground_connections.clear();
        self.clear_zone_passable_flags();
        self.note_zone_dirty();
    }

    /// C++ `PathfindZoneManager::markZonesDirty` — invalidate the cached
    /// hierarchical zone tables; the next zone-prune query rebuilds them.
    #[inline]
    pub(crate) fn note_zone_dirty(&mut self) {
        self.zone_generation = self.zone_generation.wrapping_add(1);
    }

    #[inline]
    pub(crate) fn in_bounds(&self, coord: GridCoord) -> bool {
        (coord.x as usize) < self.width && (coord.y as usize) < self.height
    }

    #[inline]
    pub(crate) fn is_elevated_layer(layer: PathfindLayerEnum) -> bool {
        (layer as u8) > (PathfindLayerEnum::Ground as u8)
    }

    /// Whether any elevated-layer cell touches the 3x3 neighborhood of a
    /// ground coord. C++ ground paths can step onto a bridge or wall layer
    /// only within one orthogonal/diagonal expansion of the goal, so a
    /// distant bridge must not disable the occupied-goal early-out.
    pub fn has_elevated_layer_near(&self, coord: GridCoord) -> bool {
        if self.layer_grids.iter().all(Option::is_none) && self.ground_connections.is_empty() {
            return false;
        }
        if self.ground_connections.contains(&coord) {
            return true;
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (coord.x + dx, coord.y + dy);
                if nx < 0 || ny < 0 || nx as usize >= self.width || ny as usize >= self.height {
                    continue;
                }
                for grid in self.layer_grids.iter().flatten() {
                    if grid
                        .get(nx as usize)
                        .and_then(|column| column.get(ny as usize))
                        .and_then(Option::as_ref)
                        .is_some_and(|cell| cell.get_type() != PathfindCellType::Impassable)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    #[inline]
    pub(crate) fn obstacle_key(coord: GridCoord, layer: PathfindLayerEnum) -> (i32, i32, u8) {
        (coord.x, coord.y, layer as u8)
    }

    #[inline]
    fn layer_grid_slice(&self, layer: PathfindLayerEnum) -> Option<&[Vec<Option<PathfindCell>>]> {
        if !Self::is_elevated_layer(layer) {
            return None;
        }
        self.layer_grids[layer as usize].as_deref()
    }

    /// Flat column-major index of an in-bounds cell (`idx = x * height + y`).
    #[inline(always)]
    pub(crate) fn flat_index(&self, coord: GridCoord) -> usize {
        coord.x as usize * self.height + coord.y as usize
    }

    /// Contiguous ground column `x` exactly as the nested layout exposed it.
    #[inline(always)]
    pub(crate) fn ground_column(&self, x: usize) -> Option<&[PathfindCell]> {
        if x < self.width {
            let start = x * self.height;
            self.grid.get(start..start + self.height)
        } else {
            None
        }
    }

    #[inline]
    fn get_cell_with_layer_grid<'a>(
        &'a self,
        coord: GridCoord,
        layer_grid: Option<&'a [Vec<Option<PathfindCell>>]>,
    ) -> Option<&'a PathfindCell> {
        let x = coord.x as usize;
        let y = coord.y as usize;
        if x >= self.width || y >= self.height {
            return None;
        }
        if let Some(lg) = layer_grid
            && let Some(cell) = lg
                .get(x)
                .and_then(|col| col.get(y))
                .and_then(Option::as_ref)
            && cell.get_type() != PathfindCellType::Impassable
        {
            return Some(cell);
        }
        self.ground_column(x).and_then(|col| col.get(y))
    }

    #[inline]
    fn zone_passable_in_bounds(&self, x: usize, y: usize) -> bool {
        let z = Self::ZONE_BLOCK_SIZE as usize;
        let bx = x / z;
        let by = y / z;
        let slot = by * self.zone_blocks_wide + bx;
        self.zone_blocks_passable.get(slot).copied().unwrap_or(true)
    }

    /// C++ `Pathfinder::m_map[x][y]` — ground only, no layer fallback.
    #[inline]
    fn get_ground_cell(&self, coord: GridCoord) -> Option<&PathfindCell> {
        if self.in_bounds(coord) {
            Some(&self.grid[self.flat_index(coord)])
        } else {
            None
        }
    }

    fn get_ground_cell_mut(&mut self, coord: GridCoord) -> Option<&mut PathfindCell> {
        if self.in_bounds(coord) {
            let idx = self.flat_index(coord);
            Some(&mut self.grid[idx])
        } else {
            None
        }
    }

    /// Ground-only cell (public helpers / existing GROUND APIs).
    pub(crate) fn get_cell(&self, coord: GridCoord) -> Option<&PathfindCell> {
        self.get_ground_cell(coord)
    }

    pub(crate) fn get_cell_mut(&mut self, coord: GridCoord) -> Option<&mut PathfindCell> {
        self.get_ground_cell_mut(coord)
    }

    #[inline]
    pub(crate) fn layer_cell(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<&PathfindCell> {
        let grid = self.layer_grid_slice(layer)?;
        grid.get(coord.x as usize)?.get(coord.y as usize)?.as_ref()
    }

    fn ensure_layer_grid(&mut self, layer: PathfindLayerEnum) {
        if !Self::is_elevated_layer(layer) {
            return;
        }
        let idx = layer as usize;
        if self.layer_grids[idx].is_none() {
            self.layer_grids[idx] = Some(vec![vec![None; self.height]; self.width]);
        }
    }

    /// Allocate / write a cell on `layer` (no C++ getCell fallback).
    pub(crate) fn get_cell_mut_on_layer(
        &mut self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<&mut PathfindCell> {
        if !self.in_bounds(coord) {
            return None;
        }
        if !Self::is_elevated_layer(layer) {
            return self.get_ground_cell_mut(coord);
        }
        self.ensure_layer_grid(layer);
        let slot = self.layer_grids[layer as usize]
            .as_mut()?
            .get_mut(coord.x as usize)?
            .get_mut(coord.y as usize)?;
        if slot.is_none() {
            let mut cell = PathfindCell::new();
            cell.set_layer(layer);
            *slot = Some(cell);
        }
        slot.as_mut()
    }

    /// C++ `Pathfinder::getCell(layer, x, y)` at AIPathfind.h:899-917.
    ///
    /// Elevated: `m_layers[layer].getCell` — NULL when the layer grid is
    /// unused, the (x,y) slot was never written, **or** the layer cell is
    /// `CELL_IMPASSABLE` (AIPathfind.cpp:3636-3638). NULL falls back to
    /// `m_map[x][y]` (ground). Off-map → None.
    #[inline]
    pub(crate) fn get_cell_on_layer(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<&PathfindCell> {
        self.get_cell_with_layer_grid(coord, self.layer_grid_slice(layer))
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Ground search with built-in occupancy, line seeding and escape from an
    /// obstacle start. Layer-aware hosts supply these decisions to `search` directly.
    pub fn ground_path(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        options: GroundOptions<'_>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        let starts_tunneling = self.get_cell_type(start) == Some(PathfindCellType::Obstacle);
        let cost = |cell, layer| {
            options
                .extra_cost
                .map_or(0, |f| f(cell, layer))
                .saturating_add(self.cell_occupancy_cost(cell, layer))
        };
        let line_ok = |cell, layer| {
            options
                .extra_cost
                .is_none_or(|f| f(cell, layer) < OCCUPANCY_REJECT_COST)
        };
        let options = SearchOptions {
            is_crusher: options.is_crusher,
            allow_partial: options.allow_partial,
            ignore_cells: options.ignore_cells,
            ground_height: options.ground_height,
            extra_cost: Some(&cost),
            line_cell_ok: Some(&line_ok),
            seed_line_to_goal: !starts_tunneling,
            starts_tunneling,
            ..Default::default()
        };
        self.search_coordinates(start, goal, surfaces, options)
    }

    /// Discard layer metadata and failed-search charges for coordinate-only users.
    pub(super) fn search_coordinates(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        options: SearchOptions<'_>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        let (nodes, examined) = self.search(start, goal, surfaces, options).ok()?;
        Some((nodes.into_iter().map(|node| node.coord).collect(), examined))
    }

    /// Whether nothing on the ground leads from `start` to `goal`, found by
    /// feeling the way back from the goal. Claims it only when certain: a
    /// larger enclosure, or one near a bridge, is left to the full search.
    fn sealed_off(
        &self,
        start: GridCoord,
        goal: GridCoord,
        enterable: impl Fn(GridCoord) -> bool,
    ) -> bool {
        const WINDOW: i32 = 24;
        const SIDE: usize = 2 * WINDOW as usize + 1;
        let away = |c: GridCoord| (c.x - start.x).abs().max((c.y - start.y).abs());
        if away(goal) <= WINDOW {
            return false;
        }
        let mut seen = [0u64; SIDE];
        let mut edge =
            std::collections::BinaryHeap::from([(std::cmp::Reverse(away(goal)), goal.x, goal.y)]);
        seen[WINDOW as usize] = 1 << WINDOW;
        while let Some((_, x, y)) = edge.pop() {
            let at = GridCoord::new(x, y);
            if !enterable(at) {
                continue;
            }
            // From an open cell the way goes on through all its neighbours.
            if self.has_elevated_layer_near(at) {
                return false;
            }
            for (dx, dy) in [
                (1, 0),
                (0, 1),
                (-1, 0),
                (0, -1),
                (1, 1),
                (-1, 1),
                (-1, -1),
                (1, -1),
            ] {
                let (across, down) = (x + dx - goal.x, y + dy - goal.y);
                if across.abs() > WINDOW || down.abs() > WINDOW {
                    return false;
                }
                let (row, bit) = (
                    &mut seen[(down + WINDOW) as usize],
                    1u64 << (across + WINDOW),
                );
                if *row & bit == 0 {
                    *row |= bit;
                    let next = GridCoord::new(x + dx, y + dy);
                    edge.push((std::cmp::Reverse(away(next)), next.x, next.y));
                }
            }
        }
        true
    }

    /// A missing or impassable elevated slot resolves to its ground cell.
    /// Key the search on the actual cell so reconstruction cannot invent a bridge.
    fn search_endpoint(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> (PathfindLayerEnum, Option<&PathfindCell>) {
        let layer = match layer {
            PathfindLayerEnum::Invalid => PathfindLayerEnum::Ground,
            other => other,
        };
        let cell = self.get_cell_on_layer(coord, layer);
        (cell.map_or(layer, PathfindCell::get_layer), cell)
    }

    /// Take only the cached allocation. Nested or concurrent searches can use
    /// empty buffers, and no host callback runs with the cache locked.
    fn with_scratch<T>(&self, run: impl FnOnce(&mut SearchScratch) -> T) -> T {
        let mut scratch = self
            .search_scratch
            .try_lock()
            .map(|mut cache| std::mem::take(&mut *cache))
            .unwrap_or_default();
        scratch.open_set.clear();
        scratch.visits.begin(self.width, self.height);
        let result = run(&mut scratch);
        if let Ok(mut cache) = self.search_scratch.try_lock() {
            std::mem::swap(&mut *cache, &mut scratch);
        }
        result
    }

    /// Exact A* returns the examined cell count even on failure so the host
    /// can charge its path budget. The search itself has no iteration cap.
    pub fn search(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        options: SearchOptions<'_>,
    ) -> Result<(Vec<SearchPathNode>, usize), usize> {
        search::Search::new(self, goal, surfaces, options).run(start)
    }

    #[cfg(test)]
    pub(super) fn seed_line_for_test(
        &self,
        parent: SearchKey,
        goal: GridCoord,
        line_cell_ok: &dyn Fn(GridCoord, PathfindLayerEnum) -> bool,
        open: &mut OpenSet,
        visits: &mut SearchVisits,
    ) {
        let options = SearchOptions {
            line_cell_ok: Some(line_cell_ok),
            ..Default::default()
        };
        let search = search::Search::new(self, goal, super::cell::SURFACE_GROUND, options);
        let grid = self.layer_grid_slice(parent.1);
        let cell = self.get_cell_with_layer_grid(parent.0, grid);
        search.seed_line(parent.0, 0, grid, cell, open, visits);
    }

    fn reconstruct_path_with_layers(
        &self,
        visits: &SearchVisits,
        mut current: SearchKey,
    ) -> Vec<SearchPathNode> {
        let mut path = Vec::new();
        loop {
            let visit = visits.get(&current);
            path.push(SearchPathNode {
                coord: current.0,
                layer: current.1,
                blocked_by_ally: visit.is_some_and(|visit| visit.blocked_by_ally),
                is_cliff: self
                    .get_cell_on_layer(current.0, current.1)
                    .is_some_and(|cell| cell.get_type() == PathfindCellType::Cliff),
            });
            let Some(parent) = visit.and_then(|visit| visit.parent) else {
                break;
            };
            current = parent;
        }
        path.reverse();
        path
    }

    /// C++ Pathfinder::checkChangeLayers (AIPathfind.cpp:5942-5981).
    ///
    /// If `connectLayer != LAYER_INVALID`, enqueue the same (x,y) on that layer
    /// with the parent's costSoFar and totalCost (0 extra), unless already on open/closed.
    /// Returns true when a new same-xy layered node was inserted.
    #[cfg(test)]
    pub(super) fn check_change_layers(
        &self,
        coord: GridCoord,
        current_layer: PathfindLayerEnum,
        parent_g: u32,
        parent_f: u32,
        open_set: &mut OpenSet,
        visits: &mut SearchVisits,
    ) -> bool {
        let Some(cell) = self.get_cell_on_layer(coord, current_layer) else {
            return false;
        };
        let connect = cell.get_connect_layer();
        let current = AStarNode {
            coord,
            layer: current_layer,
            g_score: parent_g,
            f_score: parent_f,
            enqueue_order: 0,
        };
        self.change_layer(&current, connect, open_set, visits)
    }

    fn change_layer(
        &self,
        current: &AStarNode,
        connect: PathfindLayerEnum,
        open_set: &mut OpenSet,
        visits: &mut SearchVisits,
    ) -> bool {
        if connect == PathfindLayerEnum::Invalid || connect == current.layer {
            return false;
        }
        let coord = current.coord;
        // C++ getCell(connect, x, y) falls back to m_map when an elevated
        // layer has no cell (or its cell is Impassable). Preserve that cell
        // identity here: an absent Top slot resolves to the Ground parent,
        // which is already on the closed list during normal search.
        let resolved_connect = if Self::is_elevated_layer(connect)
            && self
                .layer_cell(coord, connect)
                .is_some_and(|cell| cell.get_type() != PathfindCellType::Impassable)
        {
            connect
        } else {
            PathfindLayerEnum::Ground
        };
        let key: SearchKey = (coord, resolved_connect);
        if visits.contains_key(&key) {
            return false;
        }
        let parent_key: SearchKey = (coord, current.layer);
        visits.insert(
            key,
            SearchVisit::open(current.g_score, Some(parent_key), false),
        );
        open_set.push(AStarNode {
            coord,
            layer: resolved_connect,
            g_score: current.g_score,
            f_score: current.f_score,
            enqueue_order: 0,
        });
        true
    }
}
