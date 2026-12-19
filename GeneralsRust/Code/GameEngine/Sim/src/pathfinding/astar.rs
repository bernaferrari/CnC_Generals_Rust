// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// The A* search itself: grid storage, the C++ internalFindPath() entry-point
// ladder and its main expansion loop, the examineCellsCallback line seed,
// path reconstruction and checkChangeLayers.

use std::collections::{BTreeSet, HashSet};

use super::cell::{
    COST_DIAGONAL, COST_ORTHOGONAL, GridCoord, PATHFIND_CELL_SIZE_F, PathfindCell,
    PathfindCellType, PathfindLayerEnum, SURFACE_AIR, ZONE_IMPASSABLE_COST,
};
use super::open_set::{AStarNode, OpenSet, SearchKey, SearchVisit, SearchVisits};
use super::passability::ObstacleIgnore;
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
    /// C++ `Pathfinder::m_map` — LAYER_GROUND cells as one contiguous flat
    /// row-major vector (`idx = y * width + x`); every ground probe in the
    /// search loop is a single array load instead of a pointer chase.
    pub(crate) grid: Vec<PathfindCell>,
    /// C++ `Pathfinder::m_layers[layer]` — elevated layer cells, lazy-allocated.
    /// Missing slot / CELL_IMPASSABLE → C++ `PathfindLayer::getCell` returns NULL
    /// and `Pathfinder::getCell` falls back to `m_map` (ground).
    layer_grids: rustc_hash::FxHashMap<PathfindLayerEnum, Vec<Vec<Option<PathfindCell>>>>,
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Contiguous ground-layer obstacle facts parallel to `grid`
    /// (C++ PathfindCellInfo::obstacleID / m_obstacleIsFence /
    /// m_obstacleIsTransparent). `owner == 0` means no obstacle: ObjectID 0 is
    /// never valid and `set_cell_obstacle_id` substitutes 1 for absent owners.
    pub(crate) ground_obstacles: Vec<super::cell::CellObstacle>,
    /// Elevated-layer obstacle facts (bridges/walls are a tiny minority of
    /// cells, so a hash table beats dense storage here).
    pub(crate) layer_obstacles: rustc_hash::FxHashMap<(i32, i32, u8), super::cell::CellObstacle>,
    /// Reusable generation-stamped search scratch: visit/line-clear tables,
    /// records arena and open heap. Cleared in O(1) per query — zero per-query
    /// grid-sized zeroing or heap allocation.
    pub(crate) search_scratch: std::sync::Mutex<super::open_set::SearchScratch>,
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
    /// C++ PathfindZoneManager block passability, indexed by block coordinate.
    pub(super) zone_blocks_wide: usize,
    pub(super) zone_blocks_high: usize,
    pub(super) zone_blocks_passable: Vec<bool>,
    pub(super) outside_zone_impassable: rustc_hash::FxHashSet<(i32, i32)>,
}

impl AStarPathfinder {
    pub fn new(width: usize, height: usize) -> Self {
        let cells = width.saturating_mul(height);
        let grid = vec![PathfindCell::new(); cells];
        let zone_blocks_wide = width.div_ceil(Self::ZONE_BLOCK_SIZE as usize);
        let zone_blocks_high = height.div_ceil(Self::ZONE_BLOCK_SIZE as usize);
        Self {
            grid,
            layer_grids: rustc_hash::FxHashMap::default(),
            width,
            height,
            ground_obstacles: vec![super::cell::CellObstacle::default(); cells],
            layer_obstacles: rustc_hash::FxHashMap::default(),
            search_scratch: std::sync::Mutex::new(super::open_set::SearchScratch::new(width, height)),
            ground_connections: BTreeSet::new(),
            zone_generation: 0,
            hier_zone_cache: None,
            hier_scratch: super::hierarchical::HierSearchScratch::new(),
            zone_blocks_wide,
            zone_blocks_high,
            zone_blocks_passable: vec![true; zone_blocks_wide * zone_blocks_high],
            outside_zone_impassable: rustc_hash::FxHashSet::default(),
        }
    }

    pub fn reset(&mut self) {
        for cell in self.grid.iter_mut() {
            *cell = PathfindCell::new();
        }
        self.layer_grids.clear();
        for entry in self.ground_obstacles.iter_mut() {
            *entry = super::cell::CellObstacle::default();
        }
        self.layer_obstacles.clear();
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
        coord.x >= 0 && coord.x < self.width as i32 && coord.y >= 0 && coord.y < self.height as i32
    }

    #[inline]
    pub(crate) fn is_elevated_layer(layer: PathfindLayerEnum) -> bool {
        (layer as u8) > (PathfindLayerEnum::Ground as u8)
    }

    #[inline]
    pub(crate) fn obstacle_key(coord: GridCoord, layer: PathfindLayerEnum) -> (i32, i32, u8) {
        (coord.x, coord.y, layer as u8)
    }

    /// Flat row-major index of an in-bounds cell (`idx = y * width + x`).
    #[inline(always)]
    pub(crate) fn flat_index(&self, coord: GridCoord) -> usize {
        coord.y as usize * self.width + coord.x as usize
    }

    /// C++ `Pathfinder::m_map[x][y]` — ground only, no layer fallback.
    #[inline(always)]
    fn get_ground_cell(&self, coord: GridCoord) -> Option<&PathfindCell> {
        if self.in_bounds(coord) {
            Some(&self.grid[self.flat_index(coord)])
        } else {
            None
        }
    }

    #[inline(always)]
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

    pub(crate) fn layer_cell(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<&PathfindCell> {
        if !self.in_bounds(coord) || !Self::is_elevated_layer(layer) {
            return None;
        }
        self.layer_grids
            .get(&layer)?
            .get(coord.x as usize)?
            .get(coord.y as usize)?
            .as_ref()
    }

    fn ensure_layer_grid(&mut self, layer: PathfindLayerEnum) {
        if !Self::is_elevated_layer(layer) {
            return;
        }
        let w = self.width;
        let h = self.height;
        self.layer_grids
            .entry(layer)
            .or_insert_with(|| vec![vec![None; h]; w]);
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
        let slot = self
            .layer_grids
            .get_mut(&layer)?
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
    pub(crate) fn get_cell_on_layer(
        &self,
        coord: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<&PathfindCell> {
        if !self.in_bounds(coord) {
            return None;
        }
        if Self::is_elevated_layer(layer) {
            if let Some(cell) = self.layer_cell(coord, layer) {
                if cell.get_type() != PathfindCellType::Impassable {
                    return Some(cell);
                }
                // C++ PathfindLayer::getCell: Impassable cells are ignored.
            }
        }
        Some(&self.grid[self.flat_index(coord)])
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Find path using A* algorithm
    /// Matches C++ Pathfinder::internalFindPath() at AIPathfind.cpp:6438-6694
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

    /// Layer-preserving `findPathEx6`. The C++ path nodes retain both the cell
    /// pointer and its layer; callers building PathNodes must not infer layers
    /// later from bridge bounds.
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex6_with_layers(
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
    ) -> Option<(Vec<(GridCoord, PathfindLayerEnum)>, usize)> {
        self.find_path_with_start_layer_and_layers(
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
            None,
        )
        .map(|(path, examined)| {
            (path.into_iter().map(|node| (node.coord, node.layer)).collect(), examined)
        })
    }

    /// Search using the obstacle ID stored in each selected world cell.
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_ex6_with_obstacle_owner(
        &self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignored_owner: Option<u32>,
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
        self.find_path_with_start_layer_and_layers_policy(
            start,
            goal,
            PathfindLayerEnum::Ground,
            PathfindLayerEnum::Ground,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ObstacleIgnore::Owner(ignored_owner),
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

    /// A* starting on `start_layer` (C++ `obj->getLayer()` / `getClippedCell(layer, from)`).
    pub fn find_path_on_layer(
        &self,
        start: GridCoord,
        goal: GridCoord,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        max_iterations: usize,
        allow_partial: bool,
        ignore_cells: Option<&HashSet<GridCoord>>,
    ) -> Option<(Vec<GridCoord>, usize)> {
        self.find_path_with_start_layer(
            start,
            goal,
            layer,
            layer,
            surfaces,
            is_crusher,
            max_iterations,
            allow_partial,
            ignore_cells,
            None,
            false,
            None,
            None,
            None,
            false,
            false,
            None,
            None,
        )
    }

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

    fn find_path_with_start_layer_and_layers_policy(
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
        let start_layer = self
            .resolved_layer_at(start, start_layer)
            .unwrap_or(start_layer);
        let dest_layer = self
            .resolved_layer_at(goal, dest_layer)
            .unwrap_or(dest_layer);
        let start_key: SearchKey = (start, start_layer);
        let mut best_key = start_key;
        let mut best_dist = start.diagonal_distance(&goal);

        // C++ getClippedCell(obj->getLayer(), from) / getCell(destinationLayer, to).
        let pass_on = |c: GridCoord, layer: PathfindLayerEnum| -> bool {
            if self.is_passable_on_layer_with_policy(c, layer, surfaces, is_crusher, ignore) {
                return true;
            }
            force_passable.map(|f| f(c)).unwrap_or(false)
        };
        // CPP internalFindPath initializes an obstacle start and lets the
        // existing tunneling expansion leave it. Requiring ordinary start
        // passability here would reject that route before its first neighbor.
        if !starts_tunneling && !pass_on(start, start_layer) {
            return Err(0);
        }
        if !pass_on(goal, dest_layer) {
            if force_passable.is_none() {
                return Err(0);
            }
            if !force_passable.map(|f| f(goal)).unwrap_or(false) {
                return Err(0);
            }
        }

        let ordinary_ground = start != goal
            && !starts_tunneling
            && start_layer == PathfindLayerEnum::Ground
            && dest_layer == start_layer;
        // A clear line seed costs half an orthogonal step per visited cell.
        // Even two such steps cost less than the diagonal heuristic. The goal
        // therefore wins the next pop. Keep the same cells and queue charge
        // without building the heap and grid-sized visit tables for each mover.
        if ordinary_ground && seed_line_to_goal && !downhill_only
            && self.get_cell_on_layer(start, start_layer).is_some_and(|c|
                c.get_connect_layer() == PathfindLayerEnum::Invalid
                    && c.get_type() != PathfindCellType::Cliff)
        {
            let node = |coord| SearchPathNode {
                coord, layer: start_layer, blocked_by_ally: false, is_cliff: false,
            };
            let mut path = vec![node(start)];
            super::visit_cell_line((start.x, start.y), (goal.x, goal.y), |_, xy| {
                let c = GridCoord::new(xy.0, xy.1);
                if cell_allowed.is_some_and(|ok| !ok(c))
                    || !pass_on(c, start_layer)
                    || !self.is_zone_passable(c)
                    || !self.get_cell_on_layer(c, start_layer).is_some_and(|cell|
                        !cell.is_pinched() && cell.get_type() != PathfindCellType::Cliff)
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
        let goal_cost = if ordinary_ground && !allow_partial && self.ground_connections.is_empty() {
            extra_cost.map(|cost| cost(goal, dest_layer))
        } else {
            None
        };
        if goal_cost.is_some_and(|cost| cost >= OCCUPANCY_REJECT_COST)
            && (!seed_line_to_goal || downhill_only || line_cell_ok.is_some_and(|ok| !ok(goal, dest_layer)))
        {
            return Err(0);
        }

        // The heap alone orders work (C++ putOnSortedOpenList). Membership,
        // costs, ancestry and ally flags share one record per search cell.
        // Scratch is persistent per finder: generation-stamped ground tables
        // reset in O(1) and heap/arena capacity is reused across searches.
        // The finder is only ever searched under its owner's write lock, so this
        // mutex is uncontended; it exists to satisfy Sync through the host's
        // Arc<RwLock> type chain. Poison recovery keeps a panicked search from
        // wedging every later query.
        let mut scratch = self.search_scratch.lock().unwrap_or_else(|e| e.into_inner());
        scratch.open.clear();
        scratch.visits.begin_search(self.width, self.height);
        let scratch = &mut *scratch;
        let open_set = &mut scratch.open;
        let visits = &mut scratch.visits;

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

        let mut iterations = 0;

        // Main A* loop
        // Matches C++ while loop at AIPathfind.cpp:6589-6633
        while let Some(current) = open_set.pop_live(|node| {
            let key = (node.coord, node.layer);
            visits.get(&key).is_some_and(|visit| visit.accepts(node))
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
                    self.reconstruct_path_with_layers(&*visits, current_key),
                    iterations,
                ));
            }

            let current_dist = current.coord.diagonal_distance(&goal);
            if current_dist < best_dist {
                best_dist = current_dist;
                best_key = current_key;
            }

            // Move current to closed set
            // Matches C++ at AIPathfind.cpp:6626
            visits.get_mut(&current_key).ok_or(iterations)?.closed = true;

            // Layer context for neighbor lookups — C++ examineNeighboringCells
            // probes getCell(parentCell->getLayer(), x, y) (AIPathfind.cpp:6148-6150).
            // Because the node key is the resolved cell identity, a fallback node is
            // the ground cell and expands ground neighbors. Existing elevated cells
            // are reachable only after a genuine layered cell is entered (normally
            // through checkChangeLayers), never merely because the search originally
            // requested that layer.
            let expansion_layer = current.layer;

            // C++ checkChangeLayers(parent) before examineNeighboringCells.
            self.check_change_layers(
                current.coord,
                current.layer,
                current.g_score,
                current.f_score,
                &mut *open_set,
                &mut *visits,
            );

            // C++ examineNeighboringCells: examineCellsCallback along parent→goal
            // when NO_ATTACK && !tunneling && !downhillOnly && goalCell.
            // Prefer explicit seed flag; skip when downhill-only / tunneling (C++ guard).
            if seed_line_to_goal && !downhill_only && !is_tunneling {
                self.examine_cells_toward_goal_with_policy(
                    current.coord,
                    expansion_layer,
                    current.g_score,
                    goal,
                    surfaces,
                    is_crusher,
                    ignore,
                    force_passable,
                    line_cell_ok,
                    cell_allowed,
                    &mut *open_set,
                    &mut *visits,
                );
            }

            // Examine all neighbors
            // Matches C++ examineNeighboringCells() at AIPathfind.cpp:6125-6226
            // Neighbors stay on the CURRENT node's layer (C++ getCell(parent->getLayer())).
            let parent_coord = visits[&current_key].parent.map(|parent| parent.0);
            let neighbors = current.coord.neighbors();
            // C++: firstDiagonal=4, adjacent={0,1,2,3,0}, neighborFlags[8]={false...}
            let mut neighbor_flags = [false; 8];
            const FIRST_DIAGONAL: usize = 4;
            const ADJACENT: [usize; 5] = [0, 1, 2, 3, 0];
            for (i, neighbor_coord) in neighbors.iter().copied().enumerate() {
                // C++ getCell(expansionLayer, x, y) returns the ground
                // cell when the elevated slot is absent/Impassable, and the
                // cell pointer IS the node identity. Key on the RESOLVED layer
                // so fallback neighbors are the single ground node — not a
                // phantom elevated duplicate — while existing elevated cells
                // key on their own layer (AIPathfind.cpp:6148-6156).
                // None means off-map: C++ `if (newCell == NULL) continue`.
                let Some(cell) = self.get_cell_on_layer(neighbor_coord, expansion_layer) else {
                    continue;
                };
                let neighbor_layer = cell.get_layer();
                let neighbor_key: SearchKey = (neighbor_coord, neighbor_layer);
                // C++ AIPathfind.cpp:6167-6180: onList = getOpen() || getClosed(); skip.
                // Never update g / never reopen from examineNeighboringCells.
                if visits.contains_key(&neighbor_key) {
                    continue;
                }

                // C++ isHuman logical extent clamp (examineNeighboringCells).
                if let Some(ok) = cell_allowed {
                    if !ok(neighbor_coord) {
                        continue;
                    }
                }

                // C++ examineNeighboringCells ~6181-6185:
                // if (i>=firstDiagonal) skip when BOTH adjacent orthogonal
                // neighborFlags are false. One open orthogonal is enough.
                if i >= FIRST_DIAGONAL
                    && !neighbor_flags[ADJACENT[i - 4]]
                    && !neighbor_flags[ADJACENT[i - 3]]
                {
                    continue;
                }

                let naturally_passable = self.is_passable_on_layer_with_policy(
                    neighbor_coord,
                    expansion_layer,
                    surfaces,
                    is_crusher,
                    ignore,
                );
                let force_ok = force_passable.map(|f| f(neighbor_coord)).unwrap_or(false);
                // C++ dozerHack: KINDOF_DOZER + CELL_OBSTACLE + non-enemy obstacle.
                let dozer_hack = if !naturally_passable && !force_ok {
                    cell.get_type() == PathfindCellType::Obstacle && dozer_obstacle_ok
                        .map(|f| f(neighbor_coord))
                        .unwrap_or(false)
                } else {
                    false
                };
                // C++: invalid movement only expands while m_isTunneling (or dozerHack).
                if !naturally_passable && !force_ok && !dozer_hack && !is_tunneling {
                    continue;
                }

                // C++ locomotorSet.isDownhillOnly(): reject if from.z < to.z
                if downhill_only {
                    if let Some(h) = ground_height {
                        let fz = h(current.coord);
                        let tz = h(neighbor_coord);
                        if fz < tz {
                            continue;
                        }
                    }
                }

                // C++: if (!dozerHack) neighborFlags[i] = true;
                if !dozer_hack {
                    neighbor_flags[i] = true;
                }

                // Calculate tentative g_score
                // Matches C++ at AIPathfind.cpp:6259 + 6277-6333
                let mut movement_cost = self.movement_cost_with_policy(
                    current.coord,
                    neighbor_coord,
                    expansion_layer,
                    surfaces,
                    is_crusher,
                    ignore,
                    parent_coord,
                );
                if movement_cost == u32::MAX {
                    // Tunneling / force / dozerHack: still expand with base ortho/diag step.
                    if is_tunneling || force_ok || dozer_hack {
                        movement_cost = if current.coord.is_diagonal(&neighbor_coord) {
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
                if cell.is_pinched() {
                    movement_cost = movement_cost.saturating_add(COST_ORTHOGONAL);
                }
                // C++ AIPathfind.cpp:6316-6318: CELL_OBSTACLE adds +100*COST_ORTHOGONAL
                // unconditionally (even when validMovementPosition admits an ignored obstacle).
                // Crusher fences and AIR already paid 100*ORTHO in movement_cost_with_ignore.
                if cell.get_type() == PathfindCellType::Obstacle {
                    let is_ignored =
                        self.is_ignored_obstacle(neighbor_coord, expansion_layer, ignore);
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
                if neighbor_layer == PathfindLayerEnum::Ground
                    && !self.is_zone_passable(neighbor_coord)
                {
                    movement_cost = movement_cost.saturating_add(ZONE_IMPASSABLE_COST);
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
                if let Some(h) = ground_height {
                    if cell.get_type() == PathfindCellType::Cliff && !cell.is_pinched() {
                        let dz = (h(current.coord) - h(neighbor_coord)).abs();
                        if dz >= PATHFIND_CELL_SIZE_F {
                            // Steep cliff step: undo flat surcharge (keep base ortho/diag).
                            movement_cost = movement_cost.saturating_sub(7 * COST_DIAGONAL);
                        }
                    }
                }

                // C++: if (movementValid && !pinched) m_isTunneling = false.
                // An invalid occupancy footprint is part of movementValid even
                // though tunneling may expand through it.
                let neighbor_pinched = cell.is_pinched();
                if (naturally_passable || dozer_hack) && !occupancy_invalid && !neighbor_pinched {
                    is_tunneling = false;
                }

                let tentative_g = current.g_score.saturating_add(movement_cost);

                // First visit only (onList already skipped). C++ 6321-6327 is unreachable
                // after the 6177-6180 continue.
                let ally_blocked =
                    blocked_by_ally.is_some_and(|observe| observe(neighbor_coord, expansion_layer));
                visits.insert(neighbor_key, SearchVisit::open(tentative_g, Some(current_key), ally_blocked));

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
                self.reconstruct_path_with_layers(&*visits, best_key),
                iterations,
            ))
        } else {
            Err(iterations)
        }
    }

    /// C++ Pathfinder::examineCellsCallback line seed (AIPathfind.cpp:5996-6093).
    /// Walks Bresenham from parent toward goal; inserts clear cells at half ortho cost.
    /// Unlike examineNeighboringCells, this CAN reopen if the new g is better (C++ 6063-6088).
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
        let mut from_g = parent_g;
        super::visit_cell_line((parent.x, parent.y), (goal.x, goal.y), |from, to| {
            let from = GridCoord::new(from.0, from.1);
            let to = GridCoord::new(to.0, to.1);
            let Some(from_cell) = self.get_cell_on_layer(from, layer) else {
                return false;
            };
            let Some(to_cell) = self.get_cell_on_layer(to, layer) else {
                return false;
            };
            let from_layer = from_cell.get_layer();
            let to_layer = to_cell.get_layer();
            let clear = || !(cell_allowed.is_some_and(|ok| !ok(to))
                || (!self.is_passable_on_layer_with_policy(to, layer, surfaces, is_crusher, ignore)
                    && !force_passable.is_some_and(|ok| ok(to)))
                || (to_layer == PathfindLayerEnum::Ground && !self.is_zone_passable(to))
                || to_cell.is_pinched()
                || to_cell.get_type() == PathfindCellType::Cliff
                || line_cell_ok.is_some_and(|ok| !ok(to, from_layer)));
            let pass = if from_layer == PathfindLayerEnum::Ground && to_layer == from_layer {
                visits.ground_line_clear((to, layer), clear)
            } else {
                clear()
            };
            if !pass {
                return false;
            }

            // The original callback may improve an open or closed cell.
            let new_g = from_g.saturating_add(COST_ORTHOGONAL / 2);
            let to_key: SearchKey = (to, to_layer);
            let parent = Some((from, from_layer));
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
                is_cliff: self.get_cell_on_layer(current.0, current.1)
                    .is_some_and(|cell| cell.get_type() == PathfindCellType::Cliff),
            });
            let Some(parent) = visit.and_then(|visit| visit.parent) else { break };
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
