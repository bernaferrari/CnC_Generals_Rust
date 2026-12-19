// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// The hierarchical zone-prune search: C++ internal_findHierarchicalPath
// (AIPathfind.cpp:7434-7900) scans actual PathfindCells across zone-block
// edges using processHierarchicalCell (:7322-7404) with euclidean
// costToHierGoal (:1678-1689) and the 2*COST_ORTHOGONAL pinched penalty
// (:7387-7390). Zone connectivity comes from calculateZones (:2274-2720):
// same-type flood union plus the hierarchical/crusher/surface combiners.
// The resulting cell chain marks exactly the blocks it passes through
// (prependCells :6771-6810) plus the ZONE_BLOCK_SIZE start box
// (buildHierachicalPath :6813-6870).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::astar::AStarPathfinder;
use super::cell::{GridCoord, PathfindCellType, PathfindLayerEnum, COST_ORTHOGONAL, SURFACE_AIR, SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER};

/// Union-find over zone ids, canonicalized by path compression only.
struct ZoneUnion {
    parent: Vec<u16>,
}

impl ZoneUnion {
    fn identity(size: usize) -> Self {
        Self {
            parent: (0..size as u32).map(|i| i as u16).collect(),
        }
    }

    fn find(&mut self, mut z: u16) -> u16 {
        let mut root = z;
        while self.parent[root as usize] != root {
            root = self.parent[root as usize];
        }
        while self.parent[z as usize] != root {
            let next = self.parent[z as usize];
            self.parent[z as usize] = root;
            z = next;
        }
        root
    }

    fn union(&mut self, a: u16, b: u16) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb || ra == 0 || rb == 0 {
            return;
        }
        // C++ resolveZones keeps the lower zone id as canonical.
        if ra < rb {
            self.parent[rb as usize] = ra;
        } else {
            self.parent[ra as usize] = rb;
        }
    }

    /// Compress every node directly to its root so `find_const` is a single
    /// array load with no chase loop.
    fn flatten(&mut self) {
        let len = self.parent.len().min(u16::MAX as usize);
        for i in 0..len {
            let root = self.find(i as u16);
            self.parent[i] = root;
        }
    }

    #[inline]
    fn find_const(&self, z: u16) -> u16 {
        self.parent[z as usize]
    }
}

/// C++ calculateZones output: per-cell base zones plus the combiner tables.
pub(super) struct ZoneData {
    /// Row-major (y * width + x) base zone per ground cell; 0 = none.
    cell_zone: Vec<u16>,
    width: i32,
    height: i32,
    /// C++ m_hierarchicalZones — same-type connectivity plus bridge links.
    hier: ZoneUnion,
    /// C++ m_crusherZones — fence-crush connectivity.
    crusher: ZoneUnion,
    /// C++ m_groundWaterZones.
    ground_water: ZoneUnion,
    /// C++ m_groundCliffZones.
    ground_cliff: ZoneUnion,
    /// C++ m_groundRubbleZones.
    ground_rubble: ZoneUnion,
    /// Bridge endpoint pairs derived from stamped connect layers (rebuilt only
    /// when `zone_generation` changes).
    connect_layer_jumps: Vec<(GridCoord, GridCoord)>,
}

impl ZoneData {
    #[inline]
    fn zone_at(&self, x: i32, y: i32) -> u16 {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return 0;
        }
        self.cell_zone[(y * self.width + x) as usize]
    }

    /// C++ PathfindZoneManager::getEffectiveZone (:2042-2104 global variant).
    #[inline]
    fn effective_zone(&self, surfaces: u32, crusher: bool, mut zone: u16) -> u16 {
        if zone == 0 {
            return 0;
        }
        if (surfaces & SURFACE_AIR) != 0 {
            return 1;
        }
        if (surfaces & SURFACE_GROUND) != 0
            && (surfaces & SURFACE_WATER) != 0
            && (surfaces & SURFACE_CLIFF) != 0
        {
            return 1;
        }
        if crusher {
            zone = self.crusher.find_const(zone);
        }
        if (surfaces & SURFACE_GROUND) != 0 && (surfaces & SURFACE_CLIFF) != 0 {
            return self.ground_cliff.find_const(zone);
        }
        if (surfaces & SURFACE_GROUND) != 0 && (surfaces & SURFACE_WATER) != 0 {
            return self.ground_water.find_const(zone);
        }
        if (surfaces & SURFACE_GROUND) != 0 && (surfaces & SURFACE_RUBBLE) != 0 {
            return self.ground_rubble.find_const(zone);
        }
        self.hier.find_const(zone)
    }
}

/// Hierarchical search node (C++ PathfindCell info for this search).
struct HierNode {
    x: i32,
    y: i32,
    parent: Option<u32>,
    cost_so_far: i32,
}

/// Instance-owned scratch storage for `find_hierarchical_cell_path`.
/// Uses a generation-stamped flat grid (`visited_gen[y * width + x] == current_gen`)
/// so every lookup and clear is O(1) with zero hashing and zero per-query heap
/// allocations.
pub(super) struct HierSearchScratch {
    nodes: Vec<HierNode>,
    open: BinaryHeap<Reverse<(i32, u32, u32)>>,
    visited_gen: Vec<u32>,
    current_gen: u32,
}

impl HierSearchScratch {
    pub(super) fn new() -> Self {
        Self {
            nodes: Vec::new(),
            open: BinaryHeap::new(),
            visited_gen: Vec::new(),
            current_gen: 0,
        }
    }

    #[inline]
    fn begin(&mut self, cell_count: usize) -> u32 {
        self.nodes.clear();
        self.open.clear();
        if self.visited_gen.len() != cell_count {
            self.visited_gen.clear();
            self.visited_gen.resize(cell_count, 0);
            self.current_gen = 1;
            return 1;
        }
        self.current_gen = self.current_gen.wrapping_add(1);
        if self.current_gen == 0 {
            self.visited_gen.fill(0);
            self.current_gen = 1;
        }
        self.current_gen
    }

    #[inline]
    fn is_visited(&self, idx: usize, stamp: u32) -> bool {
        self.visited_gen[idx] == stamp
    }

    #[inline]
    fn mark_closed_scan(&mut self, idx: usize, stamp: u32) {
        self.visited_gen[idx] = stamp;
    }

    /// Push a hierarchical search node onto the arena and open heap
    /// (C++ putOnSortedOpenList ordering by total cost).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn push_node(
        &mut self,
        idx: usize,
        stamp: u32,
        x: i32,
        y: i32,
        parent: Option<u32>,
        cost_so_far: i32,
        goal: GridCoord,
        seq: &mut u32,
    ) -> u32 {
        let id = self.nodes.len() as u32;
        self.nodes.push(HierNode {
            x,
            y,
            parent,
            cost_so_far,
        });
        self.visited_gen[idx] = stamp;
        let rem = AStarPathfinder::cost_to_hier_goal(x, y, goal.x, goal.y);
        *seq += 1;
        self.open.push(Reverse((cost_so_far + rem, *seq, id)));
        id
    }
}

impl AStarPathfinder {

    /// C++ costToHierGoal (AIPathfind.cpp:1678-1689): euclidean cell distance.
    #[inline]
    pub(super) fn cost_to_hier_goal(x: i32, y: i32, gx: i32, gy: i32) -> i32 {
        let dx = (x - gx) as f32;
        let dy = (y - gy) as f32;
        (COST_ORTHOGONAL as f32 * (dx * dx + dy * dy).sqrt() + 0.5).floor() as i32
    }

    #[inline]
    fn cell_type_at(&self, x: i32, y: i32) -> PathfindCellType {
        self.get_cell_type(GridCoord::new(x, y))
            .unwrap_or(PathfindCellType::Impassable)
    }

    #[inline]
    fn cell_is_fence(&self, x: i32, y: i32) -> bool {
        self.obstacle_fence
            .contains(&(x, y, PathfindLayerEnum::Ground as u8))
    }

    /// C++ calculateZones (AIPathfind.cpp:2274-2720), recomputed deterministically
    /// from the static grid: zone relationships only change with cell types, so a
    /// fresh union-fold is identical to the C++ dirty-flag rebuild.
    fn calculate_hier_zones(&self) -> ZoneData {
        let w = self.width as i32;
        let h = self.height as i32;
        let cells = (w * h).max(0) as usize;
        // Pass 1: same-type orthogonal adjacency unions (C++ applyZone over
        // matching types). Reserve zone ids 1.. for cell zones.
        let mut base = ZoneUnion::identity(cells + 1);
        let mut cell_zone = vec![0u16; cells];
        // Assign provisional zone per cell in scan order, unioning left/up
        // same-type neighbors exactly like the C++ single-pass equivalency.
        let mut next_zone = 1u16;
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                let ty = self.cell_type_at(x, y);
                let mut zone = 0u16;
                if x > 0 && self.cell_type_at(x - 1, y) == ty {
                    let lz = cell_zone[idx - 1];
                    if lz != 0 {
                        zone = lz;
                    }
                }
                if y > 0 && self.cell_type_at(x, y - 1) == ty {
                    let uz = cell_zone[idx - w as usize];
                    if uz != 0 {
                        if zone != 0 {
                            base.union(zone, uz);
                        } else {
                            zone = uz;
                        }
                    }
                }
                if zone == 0 {
                    zone = next_zone;
                    next_zone = next_zone.saturating_add(1);
                }
                cell_zone[idx] = zone;
            }
        }
        // Flatten base unions into collapsed consecutive ids.
        // C++ collapses equivalency classes to 1,2,3,... — the exact numbering
        // is irrelevant here, but canonical representatives must be consistent.
        let max_zone = next_zone as usize + 8;
        let mut remap = vec![0u16; max_zone + cells + 2];
        let mut collapsed = 1u16;
        for y in 0..h {
            for x in 0..w {
                let idx = (y * w + x) as usize;
                let z = cell_zone[idx];
                if z == 0 {
                    continue;
                }
                let root = base.find(z);
                let rid = remap[root as usize];
                let id = if rid == 0 {
                    let id = collapsed;
                    collapsed = collapsed.saturating_add(1);
                    remap[root as usize] = id;
                    id
                } else {
                    rid
                };
                cell_zone[idx] = id;
            }
        }
        let zone_count = collapsed as usize + 16;
        // Bridge layer zones: C++ assigns a zone to EVERY layer, used or not
        // (AIPathfind.cpp:2452-2479), so ground cells stamped with a connect
        // layer link zones even when the layer grid holds no cells yet.
        let mut layer_zone: Vec<(PathfindLayerEnum, u16)> = Vec::new();
        let mut layer_next = collapsed;
        for v in (PathfindLayerEnum::Top as u32)..=(PathfindLayerEnum::LAST as u32) {
            layer_next = layer_next.saturating_add(1);
            layer_zone.push((PathfindLayerEnum::from_u32(v), layer_next));
        }
        let total_zones = zone_count + layer_zone.len() + 2;

        let mut hier = ZoneUnion::identity(total_zones);
        let mut crusher = ZoneUnion::identity(total_zones);
        let mut ground_water = ZoneUnion::identity(total_zones);
        let mut ground_cliff = ZoneUnion::identity(total_zones);
        let mut ground_rubble = ZoneUnion::identity(total_zones);

        // C++ hierarchical: bridge connect links join the clear ground cell
        // zone with the layer zone (AIPathfind.cpp:2647-2653).
        for &coord in &self.ground_connections {
            if self.cell_type_at(coord.x, coord.y) != PathfindCellType::Clear {
                continue;
            }
            let Some(connect) = self.get_cell_connect_layer(coord) else {
                continue;
            };
            if !Self::is_elevated_layer(connect) {
                continue;
            }
            if let Some(&(_, lz)) = layer_zone.iter().find(|&&(l, _)| l == connect) {
                let cz = self.zone_id_at(&cell_zone, w, coord.x, coord.y);
                if cz != 0 {
                    hier.union(cz, lz);
                }
            }
        }

        // Cross-type adjacency combiners (AIPathfind.cpp:2656-2740).
        for y in 0..h {
            for x in 0..w {
                for (nx, ny) in [(x - 1, y), (x, y - 1)] {
                    if nx < 0 || ny < 0 {
                        continue;
                    }
                    let za = self.zone_id_at(&cell_zone, w, x, y);
                    let zb = self.zone_id_at(&cell_zone, w, nx, ny);
                    if za == 0 || zb == 0 || za == zb {
                        continue;
                    }
                    let ta = self.cell_type_at(x, y);
                    let tb = self.cell_type_at(nx, ny);
                    if ta == tb {
                        hier.union(za, zb);
                        continue;
                    }
                    // terrain(): obstacle treated as clear — folded into the
                    // other combiners only, matching the C++ else ladder.
                    let norm = |t: PathfindCellType| {
                        if t == PathfindCellType::Obstacle {
                            PathfindCellType::Clear
                        } else {
                            t
                        }
                    };
                    let terrain_pair = norm(ta) == norm(tb);
                    // crusherGround(): fence obstacle adjacent to clear.
                    let crusher_pair = (ta == PathfindCellType::Obstacle
                        && tb == PathfindCellType::Clear
                        && self.cell_is_fence(x, y))
                        || (tb == PathfindCellType::Obstacle
                            && ta == PathfindCellType::Clear
                            && self.cell_is_fence(nx, ny));
                    if crusher_pair {
                        crusher.union(za, zb);
                    }
                    let water_ground = (ta == PathfindCellType::Clear
                        && tb == PathfindCellType::Water)
                        || (tb == PathfindCellType::Clear && ta == PathfindCellType::Water);
                    let rubble_ground = (ta == PathfindCellType::Clear
                        && tb == PathfindCellType::Rubble)
                        || (tb == PathfindCellType::Clear && ta == PathfindCellType::Rubble);
                    let cliff_ground = (ta == PathfindCellType::Cliff
                        && tb == PathfindCellType::Clear)
                        || (tb == PathfindCellType::Cliff && ta == PathfindCellType::Clear);
                    if !terrain_pair && !crusher_pair {
                        // C++ x-neighbor ladder is exclusive; y-neighbor ladder is
                        // not, but the pairwise union result is identical.
                        if water_ground {
                            ground_water.union(za, zb);
                        } else if rubble_ground {
                            ground_rubble.union(za, zb);
                        } else if cliff_ground {
                            ground_cliff.union(za, zb);
                        }
                    } else {
                        // C++ still applies the surface ladders for the y pass;
                        // apply them unconditionally for deterministic fidelity.
                        if water_ground {
                            ground_water.union(za, zb);
                        }
                        if rubble_ground {
                            ground_rubble.union(za, zb);
                        }
                        if cliff_ground {
                            ground_cliff.union(za, zb);
                        }
                    }
                }
            }
        }
        hier.flatten();
        crusher.flatten();
        ground_water.flatten();
        ground_cliff.flatten();
        ground_rubble.flatten();
        let connect_layer_jumps = self.collect_connect_layer_jumps();
        ZoneData {
            cell_zone,
            width: w,
            height: h,
            hier,
            crusher,
            ground_water,
            ground_cliff,
            ground_rubble,
            connect_layer_jumps,
        }
    }

    #[inline]
    fn zone_id_at(&self, cell_zone: &[u16], w: i32, x: i32, y: i32) -> u16 {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return 0;
        }
        cell_zone[(y * w + x) as usize]
    }

    /// C++ `Pathfinder::findPath` hierarchical passable dance (AIPathfind.cpp:6375-6381).
    ///
    /// `clearPassableFlags` → `internal_findHierarchicalPath` cell search →
    /// mark exactly the chain cells' blocks plus the start box, or
    /// `setAllPassable` when no hierarchical path exists.
    pub fn apply_hierarchical_zone_prune(
        &mut self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        bridge_jumps: &[(GridCoord, GridCoord)],
    ) -> bool {
        self.apply_hierarchical_zone_prune_ex(
            start,
            goal,
            surfaces,
            is_crusher,
            bridge_jumps,
            false,
            true,
            None,
        )
    }

    /// Extended C++ `findHierarchicalPath` / `findClosestHierarchicalPath` zone prune:
    /// - `closest_ok`: tracks `closestCell`/`closestDistSqr` on every pop and prunes to
    ///   the closest-reachable corridor when the goal block is unreachable (`AIPathfind.cpp:7716-7873`).
    /// - `goal_is_ground`: when false, skips XY block equality (`goalBlockNdx = (-1,-1)`, `:7565-7574`)
    ///   and relies on bridge-layer zone matching (`:7615-7624`).
    /// - `human_extent`: when `Some((lo, hi))`, skips scan cells outside `m_logicalExtent` (`:7753-7851`).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_hierarchical_zone_prune_ex(
        &mut self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        bridge_jumps: &[(GridCoord, GridCoord)],
        closest_ok: bool,
        goal_is_ground: bool,
        human_extent: Option<(GridCoord, GridCoord)>,
    ) -> bool {
        if (surfaces & SURFACE_AIR) != 0 {
            self.clear_zone_passable_flags();
            return true;
        }
        if !self.in_bounds(start) || !self.in_bounds(goal) {
            self.clear_zone_passable_flags();
            return false;
        }
        self.mark_all_zone_blocks_impassable();
        if let Some(chain) = self.find_hierarchical_cell_path(
            start,
            goal,
            surfaces,
            is_crusher,
            bridge_jumps,
            closest_ok,
            goal_is_ground,
            human_extent,
        ) {
            // C++ prependCells (:6779-6808): every chain cell marks its block.
            for c in &chain {
                self.set_zone_passable(*c, true);
            }
            // C++ buildHierachicalPath (:6821-6839): expand ZONE_BLOCK_SIZE
            // cells around the path start in every direction.
            let first = chain.last().copied().unwrap_or(start);
            for bx in (first.x - Self::ZONE_BLOCK_SIZE)..=(first.x + Self::ZONE_BLOCK_SIZE) {
                for by in (first.y - Self::ZONE_BLOCK_SIZE)..=(first.y + Self::ZONE_BLOCK_SIZE) {
                    self.set_zone_passable(GridCoord::new(bx, by), true);
                }
            }
            true
        } else {
            self.clear_zone_passable_flags();
            false
        }
    }

    /// Bridge endpoint pairs derived from stamped connect layers: for each
    /// layer, the extreme ground cells (C++ layer start/end cell indices).
    fn collect_connect_layer_jumps(&self) -> Vec<(GridCoord, GridCoord)> {
        if self.ground_connections.is_empty() {
            return Vec::new();
        }
        let mut ends: std::collections::BTreeMap<u8, (GridCoord, GridCoord)> =
            std::collections::BTreeMap::new();
        for &coord in self.ground_connections.iter() {
            let Some(layer) = self.get_cell_connect_layer(coord) else {
                continue;
            };
            let distance = coord.x + coord.y;
            ends.entry(layer as u8)
                .and_modify(|(lo, hi)| {
                    if distance < lo.x + lo.y {
                        *lo = coord;
                    }
                    if distance > hi.x + hi.y {
                        *hi = coord;
                    }
                })
                .or_insert((coord, coord));
        }
        ends.into_values().filter(|(lo, hi)| lo != hi).collect()
    }

    /// C++ `internal_findHierarchicalPath` (AIPathfind.cpp:7434-7900).
    ///
    /// Cell-level A* whose expansion steps across zone-block edges:
    /// processHierarchicalCell scans ZONE_BLOCK_SIZE positions along each edge
    /// of the parent's block, admits the adjacent cell in the neighbor block
    /// when zone connectivity allows, and costs moves euclidean with the
    /// 2*COST_ORTHOGONAL pinched penalty. Returns the chain of cells from
    /// goal back to start on success.
    #[allow(clippy::too_many_arguments)]
    fn find_hierarchical_cell_path(
        &mut self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        bridge_jumps: &[(GridCoord, GridCoord)],
        closest_ok: bool,
        goal_is_ground: bool,
        human_extent: Option<(GridCoord, GridCoord)>,
    ) -> Option<Vec<GridCoord>> {
        // C++ rebuilds zone tables only when the grid is marked dirty
        // (calculateZones on demand, AIPathfind.cpp:2274), not per query.
        let generation = self.zone_generation;
        if !self
            .hier_zone_cache
            .as_ref()
            .is_some_and(|(g, _)| *g == generation)
        {
            let zones = self.calculate_hier_zones();
            self.hier_zone_cache = Some((generation, Box::new(zones)));
        }
        let width_i32 = self.width as i32;
        let height_i32 = self.height as i32;
        let block_extent = (self.zone_blocks_wide as i32, self.zone_blocks_high as i32);
        let grid = &self.grid;
        let Some((_, ref zones)) = self.hier_zone_cache else {
            return None;
        };
        let zones: &ZoneData = zones;
        // C++ zone1/zone2 gate uses crusher=false unconditionally, including
        // when closestOK is true (AIPathfind.cpp:7489-7496). Returning None
        // lets findClosestPath fall back to setAllPassable() without flooding
        // the entire map for an unreachable goal zone (e.g. Obstacle/Water).
        let zone1 = zones.effective_zone(surfaces, false, zones.zone_at(start.x, start.y));
        let zone2 = zones.effective_zone(surfaces, false, zones.zone_at(goal.x, goal.y));
        if zone1 != zone2 {
            return None;
        }

        let block_of = |x: i32, y: i32| {
            (
                x.div_euclid(Self::ZONE_BLOCK_SIZE),
                y.div_euclid(Self::ZONE_BLOCK_SIZE),
            )
        };
        // C++ getBlockZone == ZoneBlock::getEffectiveZone (:2042-2104): the
        // crusher + surface combiners apply, but the ground-only fall-through
        // is the RAW zone (zone+m_firstZone) — the hierarchical combiner is
        // only applied by the global getEffectiveZone, never at block level.
        let block_zone = |zones: &ZoneData, surf: u32, x: i32, y: i32| -> u16 {
            let mut z = zones.zone_at(x, y);
            if z == 0 {
                return 0;
            }
            if (surf & SURFACE_AIR) != 0 {
                return 1;
            }
            if (surf & SURFACE_GROUND) != 0
                && (surf & SURFACE_WATER) != 0
                && (surf & SURFACE_CLIFF) != 0
            {
                return 1;
            }
            if is_crusher {
                z = zones.crusher.find_const(z);
            }
            if (surf & SURFACE_GROUND) != 0 && (surf & SURFACE_CLIFF) != 0 {
                return zones.ground_cliff.find_const(z);
            }
            if (surf & SURFACE_GROUND) != 0 && (surf & SURFACE_WATER) != 0 {
                return zones.ground_water.find_const(z);
            }
            if (surf & SURFACE_GROUND) != 0 && (surf & SURFACE_RUBBLE) != 0 {
                return zones.ground_rubble.find_const(z);
            }
            z
        };

        let goal_block_zone = block_zone(zones, surfaces, goal.x, goal.y);
        let goal_block = block_of(goal.x, goal.y);

        let scratch = &mut self.hier_scratch;
        let search_gen = scratch.begin(self.width * self.height);
        let mut seq = 0u32;

        // Start cell (C++ ground start; bridge starts are handled through the
        // caller-provided bridge jumps during expansion).
        let start_idx = (start.y * width_i32 + start.x) as usize;
        scratch.push_node(
            start_idx,
            search_gen,
            start.x,
            start.y,
            None,
            0,
            goal,
            &mut seq,
        );

        let mut closest_node: Option<u32> = None;
        let mut closest_dist_sqr: i64 = i64::MAX;
        let has_jumps = !zones.connect_layer_jumps.is_empty() || !bridge_jumps.is_empty();

        while let Some(Reverse((_total, _seq, parent_id))) = scratch.open.pop() {
            let (px, py, parent_cost) = {
                let node = &scratch.nodes[parent_id as usize];
                (node.x, node.y, node.cost_so_far)
            };

            // C++ AIPathfind.cpp:7716-7722: track closest reachable popped cell.
            if closest_ok {
                let dx = i64::from(px - goal.x);
                let dy = i64::from(py - goal.y);
                let d2 = dx * dx + dy * dy;
                if d2 < closest_dist_sqr {
                    closest_dist_sqr = d2;
                    closest_node = Some(parent_id);
                }
            }

            let parent_zone = block_zone(zones, surfaces, px, py);
            let (block_x, block_y) = block_of(px, py);

            // C++ goal test (:7565-7574): non-ground goals set goalBlockNdx = (-1,-1)
            // and skip the XY ground-block test.
            if goal_is_ground
                && parent_zone == goal_block_zone
                && goal_block_zone != 0
                && (block_x, block_y) == goal_block
            {
                // Chain: goal cell appended with parent link (C++ :7660-7664).
                let mut chain = vec![goal];
                let mut cur = Some(parent_id);
                while let Some(id) = cur {
                    let node = &scratch.nodes[id as usize];
                    chain.push(GridCoord::new(node.x, node.y));
                    cur = node.parent;
                }
                return Some(chain);
            }

            // C++ interactsWithBridge jump handling (:7584-7650) approximated
            // through the caller-provided bridge endpoint pairs: a jump is
            // available when either endpoint shares the parent's zone block
            // and the near end's zone matches the parent zone.
            if has_jumps {
                for &(near, far) in zones
                    .connect_layer_jumps
                    .iter()
                    .chain(bridge_jumps.iter())
                {
                    for (a, b) in [(near, far), (far, near)] {
                        if block_of(a.x, a.y) != (block_x, block_y) {
                            continue;
                        }
                        if block_zone(zones, surfaces, a.x, a.y) != parent_zone {
                            continue;
                        }
                        // C++ AIPathfind.cpp:7615-7624: bridge-layer goal shortcut when
                        // the bridge's zone already equals goal_block_zone.
                        if goal_block_zone != 0
                            && block_zone(zones, surfaces, b.x, b.y) == goal_block_zone
                            && (!goal_is_ground || block_of(b.x, b.y) == goal_block)
                        {
                            let mut chain = vec![goal, b];
                            let mut cur = Some(parent_id);
                            while let Some(id) = cur {
                                let node = &scratch.nodes[id as usize];
                                chain.push(GridCoord::new(node.x, node.y));
                                cur = node.parent;
                            }
                            return Some(chain);
                        }
                        if b.x < 0 || b.y < 0 || b.x >= width_i32 || b.y >= height_i32 {
                            continue;
                        }
                        let b_idx = (b.y * width_i32 + b.x) as usize;
                        if scratch.is_visited(b_idx, search_gen) {
                            continue;
                        }
                        let cur = Self::cost_to_hier_goal(b.x, b.y, a.x, a.y);
                        scratch.push_node(
                            b_idx,
                            search_gen,
                            b.x,
                            b.y,
                            Some(parent_id),
                            parent_cost + cur,
                            goal,
                            &mut seq,
                        );
                    }
                }
            }

            if parent_zone == 0 {
                continue;
            }
            let parent_global =
                zones.effective_zone(SURFACE_GROUND, is_crusher, parent_zone);

            // Four edge scans (C++ left/right/top/bottom, :7740-7890).
            for side in 0..4 {
                match side {
                    0 if block_x <= 0 => continue,
                    1 if block_x >= block_extent.0 - 1 => continue,
                    2 if block_y <= 0 => continue,
                    3 if block_y >= block_extent.1 - 1 => continue,
                    _ => {}
                }
                let mut examined_zones = [0u16; Self::ZONE_BLOCK_SIZE as usize];
                let mut examined_len = 0usize;
                for i in 1..=Self::ZONE_BLOCK_SIZE {
                    let offset = {
                        let mut o = i >> 1;
                        if i & 1 == 1 {
                            o = -o;
                        }
                        o
                    };
                    let (scan_x, scan_y, delta) = match side {
                        // Left side: leftmost column, step -x.
                        0 => (
                            block_x * Self::ZONE_BLOCK_SIZE,
                            block_y * Self::ZONE_BLOCK_SIZE + Self::ZONE_BLOCK_SIZE / 2 + offset,
                            (-1, 0),
                        ),
                        // Right side: rightmost column, step +x.
                        1 => (
                            block_x * Self::ZONE_BLOCK_SIZE + Self::ZONE_BLOCK_SIZE - 1,
                            block_y * Self::ZONE_BLOCK_SIZE + Self::ZONE_BLOCK_SIZE / 2 + offset,
                            (1, 0),
                        ),
                        // Top side: top row, step -y.
                        2 => (
                            block_x * Self::ZONE_BLOCK_SIZE + Self::ZONE_BLOCK_SIZE / 2 + offset,
                            block_y * Self::ZONE_BLOCK_SIZE,
                            (0, -1),
                        ),
                        // Bottom side: bottom row, step +y.
                        _ => (
                            block_x * Self::ZONE_BLOCK_SIZE + Self::ZONE_BLOCK_SIZE / 2 + offset,
                            block_y * Self::ZONE_BLOCK_SIZE + Self::ZONE_BLOCK_SIZE - 1,
                            (0, 1),
                        ),
                    };
                    if scan_x < 0
                        || scan_y < 0
                        || scan_x >= width_i32
                        || scan_y >= height_i32
                    {
                        continue;
                    }
                    // C++ AIPathfind.cpp:7753-7851: human units skip edge scan cells
                    // outside m_logicalExtent.
                    if let Some((lo, hi)) = human_extent
                        && (scan_x < lo.x || scan_y < lo.y || scan_x > hi.x || scan_y > hi.y)
                    {
                        continue;
                    }
                    let scan_idx = (scan_y * width_i32 + scan_x) as usize;
                    // C++ break-out: a scan cell already examined within the
                    // parent zone ends this edge scan (:7757-7765).
                    if scratch.is_visited(scan_idx, search_gen) {
                        if parent_zone == block_zone(zones, surfaces, scan_x, scan_y) {
                            break;
                        }
                        continue;
                    }
                    // ---- processHierarchicalCell (:7322-7404) ----
                    // C++ :7349 strict raw-zone equality and SURFACE_GROUND block zone check.
                    let raw_scan_zone = zones.cell_zone[scan_idx];
                    if parent_zone != raw_scan_zone {
                        continue;
                    }
                    if is_crusher && parent_zone != zones.crusher.find_const(raw_scan_zone) {
                        continue;
                    }
                    let adj_x = scan_x + delta.0;
                    let adj_y = scan_y + delta.1;
                    if adj_x < 0
                        || adj_y < 0
                        || adj_x >= width_i32
                        || adj_y >= height_i32
                    {
                        continue;
                    }
                    let adj_idx = (adj_y * width_i32 + adj_x) as usize;
                    if scratch.is_visited(adj_idx, search_gen) {
                        continue;
                    }
                    let raw_adj_zone = zones.cell_zone[adj_idx];
                    if raw_adj_zone == 0 {
                        continue;
                    }
                    let new_zone = if is_crusher {
                        zones.crusher.find_const(raw_adj_zone)
                    } else {
                        raw_adj_zone
                    };
                    let new_global = zones.effective_zone(SURFACE_GROUND, is_crusher, new_zone);
                    if new_global != parent_global || new_zone == 0 {
                        continue;
                    }
                    if examined_zones[..examined_len].contains(&new_zone) {
                        continue;
                    }
                    // The scan cell itself is closed without entering the
                    // chain (C++ :7377-7380); stamp it visited so the
                    // break-out and open/closed tests above observe it.
                    scratch.mark_closed_scan(scan_idx, search_gen);
                    // Costs: euclidean parent link + pinched penalty.
                    let mut cur = Self::cost_to_hier_goal(adj_x, adj_y, px, py);
                    if grid[adj_x as usize][adj_y as usize].is_pinched()
                        || grid[scan_x as usize][scan_y as usize].is_pinched()
                    {
                        cur += 2 * COST_ORTHOGONAL as i32;
                    } else if examined_len < examined_zones.len() {
                        examined_zones[examined_len] = new_zone;
                        examined_len += 1;
                    }
                    scratch.push_node(
                        adj_idx,
                        search_gen,
                        adj_x,
                        adj_y,
                        Some(parent_id),
                        parent_cost + cur,
                        goal,
                        &mut seq,
                    );
                }
            }
        }
        // C++ AIPathfind.cpp:7863-7873: when closestOK and the exact goal block was
        // unreachable, still prune to the corridor leading to the closest reachable cell.
        if closest_ok
            && let Some(best_id) = closest_node
        {
            let mut chain = Vec::new();
            let mut cur = Some(best_id);
            while let Some(id) = cur {
                let node = &scratch.nodes[id as usize];
                chain.push(GridCoord::new(node.x, node.y));
                cur = node.parent;
            }
            return Some(chain);
        }
        None
    }
}
