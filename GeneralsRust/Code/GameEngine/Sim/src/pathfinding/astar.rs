// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// The A* search itself: grid storage, the C++ internalFindPath() entry-point
// ladder and its main expansion loop, the examineCellsCallback line seed,
// path reconstruction and checkChangeLayers.

use std::collections::{BTreeSet, HashSet};
use std::sync::Mutex;

use super::cell::{
    COST_DIAGONAL, COST_ORTHOGONAL, GridCoord, LAYER_LAST, PATHFIND_CELL_SIZE_F, PathfindCell,
    PathfindCellType, PathfindLayerEnum, SURFACE_AIR, ZONE_IMPASSABLE_COST,
};
use super::open_set::{AStarNode, OpenSet, SearchKey, SearchVisit, SearchVisits};
use super::passability::ObstacleIgnore;

const LAYER_GRID_SLOTS: usize = LAYER_LAST as usize + 1;

/// Neighbor offsets matching `GridCoord::neighbors()` and C++
/// `examineNeighboringCells()` (AIPathfind.cpp:6125-6128).
const NEIGHBOR_DX: [i32; 8] = [1, 0, -1, 0, 1, -1, -1, 1];
const NEIGHBOR_DY: [i32; 8] = [0, 1, 0, -1, 1, 1, -1, -1];
/// Adjacent orthogonal bitmasks for diagonals 4..8:
/// (0|1), (1|2), (2|3), (3|0) — mirrors `ADJACENT = [0, 1, 2, 3, 0]`.
const DIAG_ADJ_MASK: [u8; 4] = [0b0011, 0b0110, 0b1100, 0b1001];

/// Reusable instance-owned scratch buffers for `find_path_*`.
struct SearchScratch {
    open_set: OpenSet,
    visits: SearchVisits,
}

impl SearchScratch {
    fn new() -> Self {
        Self {
            open_set: OpenSet::new(),
            visits: SearchVisits::default(),
        }
    }

    #[inline]
    fn begin(&mut self, width: usize, height: usize) {
        self.open_set.clear();
        self.visits.begin(width, height);
    }
}

/// Returns the borrowed scratch buffers to the owning `AStarPathfinder` on drop
/// without holding the mutex across user callbacks.
struct ScratchGuard<'a> {
    slot: &'a Mutex<Option<SearchScratch>>,
    scratch: Option<SearchScratch>,
    return_to_slot: bool,
}

impl<'a> ScratchGuard<'a> {
    #[inline]
    fn acquire(slot: &'a Mutex<Option<SearchScratch>>) -> Self {
        let (scratch, return_to_slot) = match slot.try_lock() {
            Ok(mut guard) => (guard.take().unwrap_or_else(SearchScratch::new), true),
            Err(_) => (SearchScratch::new(), false),
        };
        Self {
            slot,
            scratch: Some(scratch),
            return_to_slot,
        }
    }

    #[inline]
    fn get_mut(&mut self) -> Option<&mut SearchScratch> {
        self.scratch.as_mut()
    }
}

impl Drop for ScratchGuard<'_> {
    fn drop(&mut self) {
        if self.return_to_slot
            && let Some(scratch) = self.scratch.take()
            && let Ok(mut guard) = self.slot.lock()
        {
            *guard = Some(scratch);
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
    /// Reusable instance-owned scratch buffers for `find_path_*` (generation-stamped
    /// ground visit table, line-seed predicate cache, and open heap).
    search_scratch: Mutex<Option<SearchScratch>>,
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
            search_scratch: Mutex::new(None),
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
                    if let Some(cell) = grid
                        .get(nx as usize)
                        .and_then(|column| column.get(ny as usize))
                        .and_then(|cell| cell.as_ref())
                    {
                        if cell.get_type() != PathfindCellType::Impassable {
                            return true;
                        }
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
        grid.get(coord.x as usize)?
            .get(coord.y as usize)?
            .as_ref()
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

    /// Find path using A* algorithm
    /// Matches C++ Pathfinder::internalFindPath() at AIPathfind.cpp:6438-6694
    #[allow(clippy::too_many_arguments)]
    pub fn find_path(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_ex(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            None,
        )
    }

    /// A* with optional per-cell extra cost and downhill-only filter.
    ///
    /// `extra_cost`: C++ allyFixedCount / allyMoving penalties.
    /// `downhill_only`: C++ locomotorSet.isDownhillOnly() — reject uphill steps.
    /// `ground_height`: world ground Z at cell center (for downhill + cliff |dz|).
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_ex_with_ground_height(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            None,
        )
    }

    /// A* with explicit terrain heights for downhill and cliff cost decisions.
    ///
    /// The callback is evaluated at each cell center in pathfinding-cell coordinates.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn find_path_ex_with_ground_height(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        // Thin callers (host find_path_via_crate) used to skip layers/zones/
        // occupancy/tunneling. Apply C++ internalFindPath defaults here.
        let start_is_obstacle = self.get_cell_type(start) == Some(PathfindCellType::Obstacle);
        let occupancy = |cell: GridCoord, layer: PathfindLayerEnum| -> u32 {
            extra_cost.map(|f| f(cell, layer)).unwrap_or(0) + self.cell_occupancy_cost(cell, layer)
        };
        let line_ok = |cell: GridCoord, layer: PathfindLayerEnum| -> bool {
            extra_cost
                .map(|f| f(cell, layer) < OCCUPANCY_REJECT_COST)
                .unwrap_or(true)
        };
        self.find_path_ex6(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            Some(&occupancy as &dyn Fn(GridCoord, PathfindLayerEnum) -> u32),
            false,
            ground_height,
            None,
            Some(&line_ok as &dyn Fn(GridCoord, PathfindLayerEnum) -> bool),
            !start_is_obstacle,
            start_is_obstacle,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex2(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_ex3(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            None,
        )
    }

    /// Like find_path_ex2 plus optional neighbor override for tunneling/dozer.
    /// `force_passable(cell)` → treat as passable even if map says not (tunneling/dozer).
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex3(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_ex4(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            None,
            false,
        )
    }

    /// Like find_path_ex3 plus C++ examineCellsCallback line-to-goal seeding.
    ///
    /// When `seed_line_to_goal` and not downhill-only / not tunneling, each expanded
    /// parent walks Bresenham cells toward the goal and inserts clear cells at
    /// `costSoFar + 0.5*COST_ORTHOGONAL` (AIPathfind.cpp:5996-6093, 6120).
    /// `line_cell_ok(cell, from_layer)` returns false to abort the line (enemyFixed/allyFixed/etc).
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex4(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_ex5(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            line_cell_ok,
            seed_line_to_goal,
            false,
            None,
        )
    }

    /// Like find_path_ex4 plus C++ m_isTunneling start flag and expand-time clear.
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex5(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
        starts_tunneling: bool,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_ex6(
            start,
            goal,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            line_cell_ok,
            seed_line_to_goal,
            starts_tunneling,
            cell_allowed,
            None,
        )
    }

    /// Like find_path_ex5 plus C++ dozerHack (AIPathfind.cpp:6207-6226).
    ///
    /// `dozer_obstacle_ok(cell)` is true when the unit is a dozer and the cell's
    /// obstacle is a non-enemy (KINDOF_DOZER + !ENEMIES). That cell is treated as
    /// passable for this step but does **not** set neighborFlags (no diagonal squeeze).
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex6(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
        starts_tunneling: bool,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        dozer_obstacle_ok: Option<&dyn Fn(GridCoord) -> bool>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_with_start_layer(
            start,
            goal,
            PathfindLayerEnum::Ground,
            PathfindLayerEnum::Ground,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            line_cell_ok,
            seed_line_to_goal,
            starts_tunneling,
            cell_allowed,
            dozer_obstacle_ok,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn find_path_with_start_layer(
        &self,
        start: GridCoord,
        goal: GridCoord,
        start_layer: PathfindLayerEnum,
        dest_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
        starts_tunneling: bool,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        dozer_obstacle_ok: Option<&dyn Fn(GridCoord) -> bool>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_with_start_layer_and_layers(
            start,
            goal,
            start_layer,
            dest_layer,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            line_cell_ok,
            seed_line_to_goal,
            starts_tunneling,
            cell_allowed,
            dozer_obstacle_ok,
            None,
        )
        .map(|(path, examined)| (path.into_iter().map(|node| node.coord).collect(), examined))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn find_path_with_start_layer_and_layers(
        &self,
        start: GridCoord,
        goal: GridCoord,
        start_layer: PathfindLayerEnum,
        dest_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
        starts_tunneling: bool,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        dozer_obstacle_ok: Option<&dyn Fn(GridCoord) -> bool>,
        blocked_by_ally: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
    ) -> Option<(Vec<SearchPathNode>, usize)> {
        self.find_path_with_start_layer_and_layers_counted(
            start,
            goal,
            start_layer,
            dest_layer,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            line_cell_ok,
            seed_line_to_goal,
            starts_tunneling,
            cell_allowed,
            dozer_obstacle_ok,
            blocked_by_ally,
        )
        .ok()
    }

    /// Failed exact searches still consume the path queue's cell budget.
    /// Err carries the number of expansions before exhaustion.
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_with_start_layer_and_layers_counted(
        &self,
        start: GridCoord,
        goal: GridCoord,
        start_layer: PathfindLayerEnum,
        dest_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
        starts_tunneling: bool,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        dozer_obstacle_ok: Option<&dyn Fn(GridCoord) -> bool>,
        blocked_by_ally: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
    ) -> Result<(Vec<SearchPathNode>, usize), usize> {
        self.find_path_with_start_layer_and_layers_policy(
            start,
            goal,
            start_layer,
            dest_layer,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ObstacleIgnore::Cells(ignore_cells),
            extra_cost,
            downhill_only,
            ground_height,
            force_passable,
            line_cell_ok,
            seed_line_to_goal,
            starts_tunneling,
            cell_allowed,
            dozer_obstacle_ok,
            blocked_by_ally,
        )
    }

    /// Whether nothing on the ground leads from `start` to `goal`, found by
    /// feeling the way back from the goal. Claims it only when certain: a
    /// larger enclosure, or one near a bridge, is left to the full search.
    fn sealed_off(&self, start: GridCoord, goal: GridCoord, enterable: impl Fn(GridCoord) -> bool) -> bool {
        const WINDOW: i32 = 24;
        const SIDE: usize = 2 * WINDOW as usize + 1;
        let away = |c: GridCoord| (c.x - start.x).abs().max((c.y - start.y).abs());
        if away(goal) <= WINDOW {
            return false;
        }
        let mut seen = [0u64; SIDE];
        let mut edge = std::collections::BinaryHeap::from([(std::cmp::Reverse(away(goal)), goal.x, goal.y)]);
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
            for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)] {
                let (across, down) = (x + dx - goal.x, y + dy - goal.y);
                if across.abs() > WINDOW || down.abs() > WINDOW {
                    return false;
                }
                let (row, bit) = (&mut seen[(down + WINDOW) as usize], 1u64 << (across + WINDOW));
                if *row & bit == 0 {
                    *row |= bit;
                    let next = GridCoord::new(x + dx, y + dy);
                    edge.push((std::cmp::Reverse(away(next)), next.x, next.y));
                }
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn find_path_with_start_layer_and_layers_policy(
        &self,
        start: GridCoord,
        goal: GridCoord,
        start_layer: PathfindLayerEnum,
        dest_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        // C++ exact A* is uncapped (AIPathfind.cpp:6589-6633); retained for
        // signature compatibility with the wrapper chain.
        _max_iterations: usize,
        allow_partial: bool,
        ignore: ObstacleIgnore<'_>,
        extra_cost: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> u32>,
        downhill_only: bool,
        ground_height: Option<&dyn Fn(GridCoord) -> f32>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        seed_line_to_goal: bool,
        starts_tunneling: bool,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        dozer_obstacle_ok: Option<&dyn Fn(GridCoord) -> bool>,
        blocked_by_ally: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
    ) -> Result<(Vec<SearchPathNode>, usize), usize> {
        let start_layer = match start_layer {
            PathfindLayerEnum::Invalid => PathfindLayerEnum::Ground,
            layer => layer,
        };
        let dest_layer = match dest_layer {
            PathfindLayerEnum::Invalid => PathfindLayerEnum::Ground,
            layer => layer,
        };
        // C++ getCell identity: the node IS the resolved cell. When the
        // requested elevated slot is absent or CELL_IMPASSABLE, getCell
        // returns the ground cell (AIPathfind.h:899-917), so start/dest
        // nodes key on the resolved layer — never a phantom elevated node
        // over a ground cell.
        let start_cell = self.get_cell_on_layer(start, start_layer);
        let start_layer = start_cell.map_or(start_layer, PathfindCell::get_layer);
        let goal_cell = self.get_cell_on_layer(goal, dest_layer);
        let dest_layer = goal_cell.map_or(dest_layer, PathfindCell::get_layer);
        let start_key: SearchKey = (start, start_layer);
        let mut best_key = start_key;
        let mut best_dist = start.diagonal_distance(&goal);

        let has_ignore = self.ignore_is_active(ignore);
        let can_crush_fence = self.has_crusher_fence(is_crusher);

        // C++ getClippedCell(obj->getLayer(), from) / getCell(destinationLayer, to).
        let pass_resolved = |c: GridCoord, cell: Option<&PathfindCell>| -> bool {
            if let Some(cell) = cell
                && self.is_passable_resolved(
                    c,
                    cell.get_type(),
                    cell.get_layer(),
                    surfaces,
                    is_crusher,
                    ignore,
                    has_ignore,
                    can_crush_fence,
                )
            {
                return true;
            }
            force_passable.is_some_and(|f| f(c))
        };
        // CPP internalFindPath initializes an obstacle start and lets the
        // existing tunneling expansion leave it. Requiring ordinary start
        // passability here would reject that route before its first neighbor.
        if !starts_tunneling && !pass_resolved(start, start_cell) {
            return Err(0);
        }
        if !pass_resolved(goal, goal_cell) {
            return Err(0);
        }

        let ordinary_ground = start != goal
            && !starts_tunneling
            && start_layer == PathfindLayerEnum::Ground
            && dest_layer == start_layer;
        // A clear line seed costs half an orthogonal step per visited cell.
        // Even two such steps cost less than the diagonal heuristic. The goal
        // therefore wins the next pop. Keep the same cells and queue charge
        // without building the heap and grid-sized visit tables for each mover.
        if ordinary_ground
            && seed_line_to_goal
            && !downhill_only
            && start_cell.is_some_and(|c| {
                c.get_connect_layer() == PathfindLayerEnum::Invalid
                    && c.get_type() != PathfindCellType::Cliff
            })
        {
            let node = |coord| SearchPathNode {
                coord,
                layer: start_layer,
                blocked_by_ally: false,
                is_cliff: false,
            };
            let mut path = vec![node(start)];
            super::visit_cell_line((start.x, start.y), (goal.x, goal.y), |_, xy| {
                let c = GridCoord::new(xy.0, xy.1);
                if cell_allowed.is_some_and(|ok| !ok(c)) {
                    return false;
                }
                let Some(cell) = self.get_ground_cell(c) else {
                    // Preserve force_passable call ordering if an OOB goal was admitted.
                    let _ = force_passable.is_some_and(|f| f(c));
                    return false;
                };
                if (!self.is_passable_resolved(
                    c,
                    cell.get_type(),
                    cell.get_layer(),
                    surfaces,
                    is_crusher,
                    ignore,
                    has_ignore,
                    can_crush_fence,
                ) && !force_passable.is_some_and(|f| f(c)))
                    || !self.zone_passable_in_bounds(xy.0 as usize, xy.1 as usize)
                    || cell.is_pinched()
                    || cell.get_type() == PathfindCellType::Cliff
                    || line_cell_ok.is_some_and(|ok| !ok(c, start_layer))
                {
                    return false;
                }
                path.push(node(c));
                c != goal
            });
            if path.last().is_some_and(|n| n.coord == goal) {
                return Ok((path, 2));
            }
        }

        // On an unlayered map both normal entry and line seeding must
        // reject the endpoint before we can skip an exhaustive search.
        let goal_cost = if ordinary_ground && !allow_partial && !self.has_elevated_layer_near(goal) {
            extra_cost.map(|cost| cost(goal, dest_layer))
        } else {
            None
        };
        if goal_cost.is_some_and(|cost| cost >= OCCUPANCY_REJECT_COST)
            && (!seed_line_to_goal
                || downhill_only
                || line_cell_ok.is_some_and(|ok| !ok(goal, dest_layer)))
        {
            return Err(0);
        }

        // A destination boxed in by parked vehicles or walls has no route. The
        // search below learns that only after visiting every other cell.
        if ordinary_ground && !allow_partial && dozer_obstacle_ok.is_none() {
            let enterable = |c: GridCoord| {
                cell_allowed.is_none_or(|ok| ok(c))
                    && pass_resolved(c, self.get_ground_cell(c))
                    && (extra_cost.is_none_or(|cost| cost(c, start_layer) < OCCUPANCY_REJECT_COST)
                        || (seed_line_to_goal
                            && !downhill_only
                            && line_cell_ok.is_none_or(|ok| ok(c, start_layer))))
            };
            if self.sealed_off(start, goal, enterable) {
                return Err(0);
            }
        }

        // The heap alone orders work (C++ putOnSortedOpenList). Membership,
        // costs, ancestry and ally flags share one record per search cell.
        // Scratch buffers live on the owning AStarPathfinder and are reused
        // with O(1) generation stamping across searches.
        let width = self.width;
        let height = self.height;
        let width_i32 = width as i32;
        let height_i32 = height as i32;
        let mut scratch_guard = ScratchGuard::acquire(&self.search_scratch);
        let Some(scratch) = scratch_guard.get_mut() else {
            return Err(0);
        };
        scratch.begin(width, height);
        let open_set = &mut scratch.open_set;
        let visits = &mut scratch.visits;
        let dense_visits = visits.dense_enabled();

        // Initialize start node
        // Matches C++ PathfindCell::startPathfind() at AIPathfind.cpp:1216-1219
        let h_score = start.diagonal_distance(&goal);
        let start_node = AStarNode {
            coord: start,
            layer: start_layer,
            g_score: 0,
            f_score: h_score,
            enqueue_order: 0,
        };

        open_set.push(start_node);
        visits.insert(start_key, SearchVisit::open(0, None, false));

        // C++ m_isTunneling — clear once we expand into valid non-pinched cell.
        let mut is_tunneling = starts_tunneling;
        let mut cached_layer = PathfindLayerEnum::Ground;
        let mut cached_layer_grid: Option<&[Vec<Option<PathfindCell>>]> = None;

        let z_size = Self::ZONE_BLOCK_SIZE as usize;
        let mut iterations = 0;

        // Main A* loop
        // Matches C++ while loop at AIPathfind.cpp:6589-6633
        let mut parent_coord: Option<GridCoord> = None;
        while let Some(current) = open_set.pop_live(|node| {
            if let Some(parent) = visits.accept_and_close(node) {
                parent_coord = parent;
                true
            } else {
                false
            }
        }) {
            let current_key: SearchKey = (current.coord, current.layer);
            iterations += 1;
            // C++ AIPathfind.cpp:6589-6633 runs the open list to exhaustion with
            // no iteration cap; retail finds long/maze-like paths up to the cell
            // pool, so no expansion limit applies here either.

            // Goal reached!
            // C++ compares PathfindCell pointers: dest XY on destinationLayer.
            if current.coord == goal && current.layer == dest_layer {
                return Ok((
                    self.reconstruct_path_with_layers(visits, current_key),
                    iterations,
                ));
            }

            let current_dist = current.coord.diagonal_distance(&goal);
            if current_dist < best_dist {
                best_dist = current_dist;
                best_key = current_key;
            }

            // Layer context for neighbor lookups — C++ examineNeighboringCells
            // probes getCell(parentCell->getLayer(), x, y) (AIPathfind.cpp:6148-6150).
            // Because the node key is the resolved cell identity, a fallback node is
            // the ground cell and expands ground neighbors. Existing elevated cells
            // are reachable only after a genuine layered cell is entered (normally
            // through checkChangeLayers), never merely because the search originally
            // requested that layer.
            let expansion_layer = current.layer;
            if expansion_layer != cached_layer {
                cached_layer = expansion_layer;
                cached_layer_grid = self.layer_grid_slice(expansion_layer);
            }

            let cx = current.coord.x;
            let cy = current.coord.y;
            let in_grid = cx >= 0 && cy >= 0 && cx < width_i32 && cy < height_i32;

            // Fetch the 3 ground columns (and elevated layer columns, if any)
            // touched by `current` and its 8 neighbors once per expansion.
            let (g_left, g_mid, g_right, l_left, l_mid, l_right) = if in_grid {
                let cx_u = cx as usize;
                let g_mid = self.ground_column(cx_u);
                let g_left = (cx > 0).then(|| self.ground_column(cx_u - 1)).flatten();
                let g_right = (cx_u + 1 < width)
                    .then(|| self.ground_column(cx_u + 1))
                    .flatten();
                let (l_left, l_mid, l_right) = if let Some(lg) = cached_layer_grid {
                    let lm = lg.get(cx_u).map(Vec::as_slice);
                    let ll = (cx > 0).then(|| lg.get(cx_u - 1).map(Vec::as_slice)).flatten();
                    let lr = (cx_u + 1 < width)
                        .then(|| lg.get(cx_u + 1).map(Vec::as_slice))
                        .flatten();
                    (ll, lm, lr)
                } else {
                    (None, None, None)
                };
                (g_left, g_mid, g_right, l_left, l_mid, l_right)
            } else {
                (None, None, None, None, None, None)
            };

            let current_cell = if in_grid {
                let cy_u = cy as usize;
                l_mid
                    .and_then(|col| col.get(cy_u))
                    .and_then(Option::as_ref)
                    .filter(|cell| cell.get_type() != PathfindCellType::Impassable)
                    .or_else(|| g_mid.and_then(|col| col.get(cy_u)))
            } else {
                None
            };

            // C++ checkChangeLayers(parent) before examineNeighboringCells.
            if let Some(cell) = current_cell {
                let connect = cell.get_connect_layer();
                if connect != PathfindLayerEnum::Invalid && connect != current.layer {
                    self.check_change_layers_with_connect(
                        current.coord,
                        current.layer,
                        connect,
                        current.g_score,
                        current.f_score,
                        open_set,
                        visits,
                    );
                }
            }

            // C++ examineNeighboringCells: examineCellsCallback along parent→goal
            // when NO_ATTACK && !tunneling && !downhillOnly && goalCell.
            // Prefer explicit seed flag; skip when downhill-only / tunneling (C++ guard).
            if seed_line_to_goal && !downhill_only && !is_tunneling {
                self.examine_cells_toward_goal_cached(
                    current.coord,
                    cached_layer_grid,
                    current_cell.map(PathfindCell::get_layer),
                    current.g_score,
                    goal,
                    surfaces,
                    is_crusher,
                    ignore,
                    has_ignore,
                    can_crush_fence,
                    force_passable,
                    line_cell_ok,
                    cell_allowed,
                    open_set,
                    visits,
                );
            }

            if !in_grid {
                continue;
            }

            // Examine all neighbors
            // Matches C++ examineNeighboringCells() at AIPathfind.cpp:6125-6226
            // Neighbors stay on the CURRENT node's layer (C++ getCell(parent->getLayer())).
            let prev_dir = parent_coord.map(|p| (cx - p.x, cy - p.y));
            let cx_u = cx as usize;
            let cy_u = cy as usize;
            let cur_row_base = cy_u * width;
            let cur_bx = cx_u / z_size;
            let cur_by = cy_u / z_size;
            let interior_zone = (cx_u - cur_bx * z_size).wrapping_sub(1) < (z_size - 2)
                && (cy_u - cur_by * z_size).wrapping_sub(1) < (z_size - 2);
            let cur_zone_passable = self.zone_blocks_passable
                .get(cur_by * self.zone_blocks_wide + cur_bx)
                .copied()
                .unwrap_or(true);
            let mut current_height: Option<f32> = None;
            // Bit i set when orthogonal neighbor i (0..4) opened without dozerHack.
            let mut ortho_open: u8 = 0;
            for i in 0..8 {
                let dx = NEIGHBOR_DX[i];
                let dy = NEIGHBOR_DY[i];
                let ny = cy + dy;
                if ny < 0 || ny >= height_i32 {
                    continue;
                }
                let (g_col, l_col) = match dx {
                    -1 => (g_left, l_left),
                    0 => (g_mid, l_mid),
                    _ => (g_right, l_right),
                };
                let Some(g_col) = g_col else {
                    continue;
                };
                let ny_u = ny as usize;
                let Some(ground_cell) = g_col.get(ny_u) else {
                    continue;
                };
                // C++ getCell(expansionLayer, x, y) returns the ground
                // cell when the elevated slot is absent/Impassable, and the
                // cell pointer IS the node identity. Key on the RESOLVED layer
                // so fallback neighbors are the single ground node — not a
                // phantom elevated duplicate — while existing elevated cells
                // key on their own layer (AIPathfind.cpp:6148-6156).
                let cell = if let Some(lc) = l_col {
                    lc.get(ny_u)
                        .and_then(Option::as_ref)
                        .filter(|c| c.get_type() != PathfindCellType::Impassable)
                        .unwrap_or(ground_cell)
                } else {
                    ground_cell
                };
                let nx = cx + dx;
                let neighbor_coord = GridCoord::new(nx, ny);
                let neighbor_layer = cell.get_layer();
                let is_ground_neighbor = neighbor_layer == PathfindLayerEnum::Ground;
                let row_base = match dy {
                    -1 => cur_row_base - width,
                    0 => cur_row_base,
                    _ => cur_row_base + width,
                };
                let n_idx = row_base + nx as usize;
                // C++ AIPathfind.cpp:6167-6180: onList = getOpen() || getClosed(); skip.
                // Never update g / never reopen from examineNeighboringCells.
                if is_ground_neighbor && dense_visits {
                    if visits.contains_ground_idx(n_idx) {
                        continue;
                    }
                } else if visits.contains_key(&(neighbor_coord, neighbor_layer)) {
                    continue;
                }

                // C++ isHuman logical extent clamp (examineNeighboringCells).
                if let Some(ok) = cell_allowed
                    && !ok(neighbor_coord)
                {
                    continue;
                }

                // C++ examineNeighboringCells ~6181-6185:
                // if (i>=firstDiagonal) skip when BOTH adjacent orthogonal
                // neighborFlags are false. One open orthogonal is enough.
                if i >= 4 && (ortho_open & DIAG_ADJ_MASK[i - 4]) == 0 {
                    continue;
                }

                let cell_type = cell.get_type();
                let neighbor_pinched = cell.is_pinched();
                let is_ignored = has_ignore
                    && cell_type == PathfindCellType::Obstacle
                    && self.is_ignored_obstacle_resolved(
                        neighbor_coord,
                        neighbor_layer,
                        cell_type,
                        ignore,
                    );
                let crusher_fence = can_crush_fence
                    && cell_type == PathfindCellType::Obstacle
                    && !is_ignored
                    && self.crusher_may_cross_obstacle(neighbor_coord, neighbor_layer, is_crusher);
                let naturally_passable = Self::is_cell_passable_resolved(
                    cell_type,
                    surfaces,
                    is_ignored,
                    crusher_fence,
                );
                let force_ok = force_passable.is_some_and(|f| f(neighbor_coord));
                // C++ dozerHack: KINDOF_DOZER + CELL_OBSTACLE + non-enemy obstacle.
                let dozer_hack = if !naturally_passable && !force_ok {
                    cell_type == PathfindCellType::Obstacle
                        && dozer_obstacle_ok.is_some_and(|f| f(neighbor_coord))
                } else {
                    false
                };
                // C++: invalid movement only expands while m_isTunneling (or dozerHack).
                if !naturally_passable && !force_ok && !dozer_hack && !is_tunneling {
                    continue;
                }

                // C++ locomotorSet.isDownhillOnly(): reject if from.z < to.z
                let mut neighbor_height: Option<f32> = None;
                if downhill_only
                    && let Some(h) = ground_height
                {
                    let fz = *current_height.get_or_insert_with(|| h(current.coord));
                    let tz = h(neighbor_coord);
                    neighbor_height = Some(tz);
                    if fz < tz {
                        continue;
                    }
                }

                // C++: if (!dozerHack) neighborFlags[i] = true;
                if i < 4 && !dozer_hack {
                    ortho_open |= 1 << i;
                }

                // Calculate tentative g_score
                // Matches C++ at AIPathfind.cpp:6259 + 6277-6333
                let is_diagonal = i >= 4;
                let mut movement_cost = Self::resolved_step_cost(
                    cell_type,
                    neighbor_pinched,
                    is_diagonal,
                    surfaces,
                    is_ignored,
                    crusher_fence,
                    prev_dir,
                    (dx, dy),
                );
                if movement_cost == u32::MAX {
                    // Tunneling / force / dozerHack: still expand with base ortho/diag step.
                    if is_tunneling || force_ok || dozer_hack {
                        movement_cost = if is_diagonal {
                            COST_DIAGONAL
                        } else {
                            COST_ORTHOGONAL
                        };
                        // C++ m_isTunneling invalid step: +10*COST_ORTHOGONAL
                        if is_tunneling && !naturally_passable {
                            movement_cost = movement_cost.saturating_add(10 * COST_ORTHOGONAL);
                        }
                    } else {
                        continue; // Impassable
                    }
                }
                // C++ examineNeighboringCells: pinched gets EXTRA COST_ORTHOGONAL
                // on top of costSoFar's COST_DIAGONAL pinched surcharge.
                if neighbor_pinched {
                    movement_cost = movement_cost.saturating_add(COST_ORTHOGONAL);
                }
                // C++ AIPathfind.cpp:6316-6318: CELL_OBSTACLE adds +100*COST_ORTHOGONAL
                // unconditionally (even when validMovementPosition admits an ignored obstacle).
                // Crusher fences and AIR already paid 100*ORTHO in resolved_step_cost.
                if cell_type == PathfindCellType::Obstacle {
                    let paid_in_cost = (naturally_passable && is_crusher)
                        || (naturally_passable && (surfaces & SURFACE_AIR) != 0);
                    if !paid_in_cost
                        && (is_ignored
                            || !naturally_passable
                            || is_tunneling
                            || force_ok
                            || dozer_hack)
                    {
                        movement_cost = movement_cost.saturating_add(100 * COST_ORTHOGONAL);
                    }
                }
                // C++ notZonePassable: ground hierarchical block not yet expanded →
                // heavy cost (100 * COST_ORTHOGONAL), not hard reject in this path.
                // Only applies when the resolved cell is LAYER_GROUND (AIPathfind.cpp:6156).
                if is_ground_neighbor {
                    let zone_ok = if interior_zone {
                        cur_zone_passable
                    } else {
                        self.zone_passable_in_bounds(nx as usize, ny_u)
                    };
                    if !zone_ok {
                        movement_cost = movement_cost.saturating_add(ZONE_IMPASSABLE_COST);
                    }
                }
                // C++ allyFixedCount > 0 → +3*COST_DIAGONAL (and setBlockedByAlly).
                // A reject sentinel means checkForMovement failed or enemyFixed.
                // C++ admits that state only while tunneling; the footprint's
                // ally surcharge is encoded above the sentinel and still paid.
                let mut occupancy_invalid = false;
                if let Some(extra) = extra_cost {
                    let e = match goal_cost {
                        Some(cost) if neighbor_coord == goal => cost,
                        _ => extra(neighbor_coord, expansion_layer),
                    };
                    if e >= OCCUPANCY_REJECT_COST {
                        if !is_tunneling {
                            continue;
                        }
                        occupancy_invalid = true;
                        movement_cost = movement_cost.saturating_add(e - OCCUPANCY_REJECT_COST);
                    } else {
                        movement_cost = movement_cost.saturating_add(e);
                    }
                }
                // C++ cliff: if !pinched && |dz| < PATHFIND_CELL_SIZE_F → already has
                // base cliff cost in movement_cost; when |dz| >= cell size, remove the
                // flat-cliff surcharge (movement_cost always adds 7*DIAG for cliffs).
                if let Some(h) = ground_height
                    && cell_type == PathfindCellType::Cliff
                    && !neighbor_pinched
                {
                    let fz = *current_height.get_or_insert_with(|| h(current.coord));
                    let tz = neighbor_height.unwrap_or_else(|| h(neighbor_coord));
                    let dz = (fz - tz).abs();
                    if dz >= PATHFIND_CELL_SIZE_F {
                        // Steep cliff step: undo flat surcharge (keep base ortho/diag).
                        movement_cost = movement_cost.saturating_sub(7 * COST_DIAGONAL);
                    }
                }

                // C++: if (movementValid && !pinched) m_isTunneling = false.
                // An invalid occupancy footprint is part of movementValid even
                // though tunneling may expand through it.
                if (naturally_passable || dozer_hack) && !occupancy_invalid && !neighbor_pinched {
                    is_tunneling = false;
                }

                let tentative_g = current.g_score.saturating_add(movement_cost);

                // First visit only (onList already skipped). C++ 6321-6327 is unreachable
                // after the 6177-6180 continue.
                let ally_blocked =
                    blocked_by_ally.is_some_and(|observe| observe(neighbor_coord, expansion_layer));
                let visit = SearchVisit::open(tentative_g, Some(current_key), ally_blocked);
                if is_ground_neighbor && dense_visits {
                    visits.insert_ground_idx(n_idx, visit);
                } else {
                    visits.insert((neighbor_coord, neighbor_layer), visit);
                }

                // Calculate h_score and f_score
                // C++: if m_isTunneling, costRemaining = 0 (closest valid cell).
                let h_score = if is_tunneling {
                    0
                } else {
                    neighbor_coord.diagonal_distance(&goal)
                };
                let f_score = tentative_g.saturating_add(h_score);

                // Add to open set
                // Matches C++ at AIPathfind.cpp:6354
                let neighbor_node = AStarNode {
                    coord: neighbor_coord,
                    layer: neighbor_layer,
                    g_score: tentative_g,
                    f_score,
                    enqueue_order: 0,
                };

                open_set.push(neighbor_node);
            }
        }

        // No path found
        // Matches C++ at AIPathfind.cpp:6635-6693
        if allow_partial {
            Ok((
                self.reconstruct_path_with_layers(visits, best_key),
                iterations,
            ))
        } else {
            Err(iterations)
        }
    }

    /// C++ Pathfinder::examineCellsCallback line seed (AIPathfind.cpp:5996-6093).
    /// Walks Bresenham from parent toward goal; inserts clear cells at half ortho cost.
    /// Unlike examineNeighboringCells, this CAN reopen if the new g is better (C++ 6063-6088).
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn examine_cells_toward_goal_with_policy(
        &self,
        parent: GridCoord,
        layer: PathfindLayerEnum,
        parent_g: u32,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        ignore: ObstacleIgnore<'_>,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        open_set: &mut OpenSet,
        visits: &mut SearchVisits,
    ) {
        let layer_grid = self.layer_grid_slice(layer);
        let parent_layer = self
            .get_cell_with_layer_grid(parent, layer_grid)
            .map(PathfindCell::get_layer);
        let has_ignore = self.ignore_is_active(ignore);
        let can_crush_fence = self.has_crusher_fence(is_crusher);
        self.examine_cells_toward_goal_cached(
            parent,
            layer_grid,
            parent_layer,
            parent_g,
            goal,
            surfaces,
            is_crusher,
            ignore,
            has_ignore,
            can_crush_fence,
            force_passable,
            line_cell_ok,
            cell_allowed,
            open_set,
            visits,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn examine_cells_toward_goal_cached(
        &self,
        parent: GridCoord,
        layer_grid: Option<&[Vec<Option<PathfindCell>>]>,
        parent_layer: Option<PathfindLayerEnum>,
        parent_g: u32,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        ignore: ObstacleIgnore<'_>,
        has_ignore: bool,
        can_crush_fence: bool,
        force_passable: Option<&dyn Fn(GridCoord) -> bool>,
        line_cell_ok: Option<&dyn Fn(GridCoord, PathfindLayerEnum) -> bool>,
        cell_allowed: Option<&dyn Fn(GridCoord) -> bool>,
        open_set: &mut OpenSet,
        visits: &mut SearchVisits,
    ) {
        let width = self.width;
        let dense_visits = visits.dense_enabled();
        let mut from_g = parent_g;
        let mut prev_xy = Some((parent.x, parent.y));
        let mut prev_layer = parent_layer;
        super::visit_cell_line((parent.x, parent.y), (goal.x, goal.y), |from_xy, to_xy| {
            let from = GridCoord::new(from_xy.0, from_xy.1);
            let to = GridCoord::new(to_xy.0, to_xy.1);
            let from_layer = if prev_xy == Some(from_xy) {
                let Some(l) = prev_layer else {
                    return false;
                };
                l
            } else {
                let Some(from_cell) = self.get_cell_with_layer_grid(from, layer_grid) else {
                    return false;
                };
                from_cell.get_layer()
            };
            let Some(to_cell) = self.get_cell_with_layer_grid(to, layer_grid) else {
                return false;
            };
            let to_layer = to_cell.get_layer();
            let to_type = to_cell.get_type();
            let to_pinched = to_cell.is_pinched();
            prev_xy = Some(to_xy);
            prev_layer = Some(to_layer);

            let is_ground_pair = from_layer == PathfindLayerEnum::Ground && to_layer == from_layer;
            let to_idx = to_xy.1 as usize * width + to_xy.0 as usize;
            let clear = || {
                if cell_allowed.is_some_and(|ok| !ok(to)) {
                    return false;
                }
                if !self.is_passable_resolved(
                    to,
                    to_type,
                    to_layer,
                    surfaces,
                    is_crusher,
                    ignore,
                    has_ignore,
                    can_crush_fence,
                ) && !force_passable.is_some_and(|ok| ok(to))
                {
                    return false;
                }
                if to_layer == PathfindLayerEnum::Ground
                    && !self.zone_passable_in_bounds(to_xy.0 as usize, to_xy.1 as usize)
                {
                    return false;
                }
                if to_pinched || to_type == PathfindCellType::Cliff {
                    return false;
                }
                !line_cell_ok.is_some_and(|ok| !ok(to, from_layer))
            };
            let pass = if is_ground_pair && dense_visits {
                visits.ground_line_clear_idx(to_idx, clear)
            } else {
                clear()
            };
            if !pass {
                return false;
            }

            // The original callback may improve an open or closed cell.
            let new_g = from_g.saturating_add(COST_ORTHOGONAL / 2);
            let parent = Some((from, from_layer));
            let is_ground_to = to_layer == PathfindLayerEnum::Ground;
            if is_ground_to && dense_visits {
                if let Some(visit) = visits.get_ground_mut_idx(to_idx) {
                    if new_g >= visit.g_score {
                        // C++ clears ally blockage even when keeping the parent.
                        visit.blocked_by_ally = false;
                        from_g = visit.g_score;
                        return true;
                    }
                    *visit = SearchVisit::open(new_g, parent, false);
                } else {
                    visits.insert_ground_idx(to_idx, SearchVisit::open(new_g, parent, false));
                }
            } else {
                let to_key: SearchKey = (to, to_layer);
                if let Some(visit) = visits.get_mut(&to_key) {
                    if new_g >= visit.g_score {
                        // C++ clears ally blockage even when keeping the parent.
                        visit.blocked_by_ally = false;
                        from_g = visit.g_score;
                        return true;
                    }
                    *visit = SearchVisit::open(new_g, parent, false);
                } else {
                    visits.insert(to_key, SearchVisit::open(new_g, parent, false));
                }
            }
            let h_score = to.diagonal_distance(&goal);
            open_set.push(AStarNode {
                coord: to,
                layer: to_layer,
                g_score: new_g,
                f_score: new_g.saturating_add(h_score),
                enqueue_order: 0,
            });
            from_g = new_g;
            true
        });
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
        if connect == PathfindLayerEnum::Invalid || connect == current_layer {
            return false;
        }
        self.check_change_layers_with_connect(
            coord,
            current_layer,
            connect,
            parent_g,
            parent_f,
            open_set,
            visits,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn check_change_layers_with_connect(
        &self,
        coord: GridCoord,
        current_layer: PathfindLayerEnum,
        connect: PathfindLayerEnum,
        parent_g: u32,
        parent_f: u32,
        open_set: &mut OpenSet,
        visits: &mut SearchVisits,
    ) -> bool {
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
        let parent_key: SearchKey = (coord, current_layer);
        visits.insert(key, SearchVisit::open(parent_g, Some(parent_key), false));
        open_set.push(AStarNode {
            coord,
            layer: resolved_connect,
            g_score: parent_g,
            f_score: parent_f,
            enqueue_order: 0,
        });
        true
    }
}
