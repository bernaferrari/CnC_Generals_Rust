//! Closest-path A* search and its compact 4-ary heap / generation-stamped scratch storage.
use super::*;

use super::super::movement_footprint::MovementFootprint;
use game_engine::common::fast_hash::FxHashMap;
use generals_sim::pathfinding::visit_cell_line;

type ClosestPathCell = (i32, i32, u8);

const GROUND_LID: u8 = PathfindLayerEnum::Ground as u8;
const CLOSEST_CELL_BIAS: i32 = 1024;
const CLOSEST_CELL_MASK: u32 = (1 << 14) - 1;

#[inline]
fn pack_closest_cell(x: i32, y: i32, layer: u8) -> u32 {
    let bx = (x + CLOSEST_CELL_BIAS) as u32;
    let by = (y + CLOSEST_CELL_BIAS) as u32;
    debug_assert!(bx <= CLOSEST_CELL_MASK && by <= CLOSEST_CELL_MASK && layer <= 15);
    (bx & CLOSEST_CELL_MASK) | ((by & CLOSEST_CELL_MASK) << 14) | ((layer as u32 & 0x0f) << 28)
}

#[inline]
fn unpack_closest_cell(packed: u32) -> ClosestPathCell {
    let x = (packed & CLOSEST_CELL_MASK) as i32 - CLOSEST_CELL_BIAS;
    let y = ((packed >> 14) & CLOSEST_CELL_MASK) as i32 - CLOSEST_CELL_BIAS;
    let layer = (packed >> 28) as u8;
    (x, y, layer)
}

/// Pack (total cost, insertion order) into one key for stable FIFO ties.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct ClosestOpenEntry {
    priority: u64,
    g: i32,
    cell: u32,
}

impl ClosestOpenEntry {
    #[inline]
    fn new(f: i32, order: u32, g: i32, x: i32, y: i32, layer: u8) -> Self {
        let f_ord = (f as u32) ^ 0x8000_0000;
        Self {
            priority: ((f_ord as u64) << 32) | (order as u64),
            g,
            cell: pack_closest_cell(x, y, layer),
        }
    }

    #[inline]
    fn f(self) -> i32 {
        (((self.priority >> 32) as u32) ^ 0x8000_0000) as i32
    }
}

/// Compact 4-ary min-heap for `find_closest_path` open list.
/// Half the tree height of a 2-ary `BinaryHeap`, and all 4 children (64 bytes)
/// fit in a single CPU cache line during `pop` sift-down.
#[derive(Debug, Default)]
struct ClosestPathQueue {
    data: Vec<ClosestOpenEntry>,
    next_order: u32,
}

impl ClosestPathQueue {
    #[inline]
    fn clear(&mut self) {
        self.data.clear();
        self.next_order = 0;
    }

    #[inline]
    fn push(&mut self, (x, y, layer): ClosestPathCell, g: i32, f: i32) {
        let item = ClosestOpenEntry::new(f, self.next_order, g, x, y, layer);
        self.next_order = self.next_order.wrapping_add(1);
        let mut idx = self.data.len();
        self.data.push(item);
        let key = item.priority;
        while idx > 0 {
            let parent = (idx - 1) >> 2;
            let parent_item = self.data[parent];
            if parent_item.priority <= key {
                break;
            }
            self.data[idx] = parent_item;
            idx = parent;
        }
        self.data[idx] = item;
    }

    #[inline]
    fn pop(&mut self) -> Option<ClosestOpenEntry> {
        let len = self.data.len();
        if len == 0 {
            return None;
        }
        let top = self.data[0];
        let last = self.data.pop()?;
        let new_len = len - 1;
        if new_len == 0 {
            return Some(top);
        }
        let key = last.priority;
        let mut idx = 0usize;
        loop {
            let first = (idx << 2) + 1;
            if first >= new_len {
                break;
            }
            let end = (first + 4).min(new_len);
            let mut best = first;
            let mut best_key = self.data[first].priority;
            let mut child = first + 1;
            while child < end {
                let ckey = self.data[child].priority;
                if ckey < best_key {
                    best_key = ckey;
                    best = child;
                }
                child += 1;
            }
            if best_key >= key {
                break;
            }
            self.data[idx] = self.data[best];
            idx = best;
        }
        self.data[idx] = last;
        Some(top)
    }
}

const CLOSEST_NODE_CLOSED: u8 = 1 << 0;
const CLOSEST_NODE_BLOCKED_BY_ALLY: u8 = 1 << 1;
const CLOSEST_NODE_LINE_CLEAR: u8 = 1 << 2;
const CLOSEST_NODE_HAS_PARENT: u8 = 1 << 3;
const CLOSEST_NODE_PRESENT: u8 = 1 << 4;
const CLOSEST_NODE_LINE_BLOCKED: u8 = 1 << 5;

/// Compact 12-byte node for `find_closest_path` (down from 24 bytes).
#[derive(Debug, Default, Clone, Copy)]
struct ClosestPathNode {
    cost: i32,
    parent_packed: u32,
    flags: u8,
}

impl ClosestPathNode {
    #[inline]
    fn new(cost: i32, parent: Option<ClosestPathCell>, blocked_by_ally: bool) -> Self {
        let mut flags = CLOSEST_NODE_PRESENT;
        if blocked_by_ally {
            flags |= CLOSEST_NODE_BLOCKED_BY_ALLY;
        }
        let parent_packed = if let Some((x, y, l)) = parent {
            flags |= CLOSEST_NODE_HAS_PARENT;
            pack_closest_cell(x, y, l)
        } else {
            0
        };
        Self {
            cost,
            parent_packed,
            flags,
        }
    }

    #[inline]
    fn parent(self) -> Option<ClosestPathCell> {
        (self.flags & CLOSEST_NODE_HAS_PARENT != 0).then(|| unpack_closest_cell(self.parent_packed))
    }

    #[inline]
    fn is_closed(self) -> bool {
        self.flags & CLOSEST_NODE_CLOSED != 0
    }

    #[inline]
    fn set_closed(&mut self) {
        self.flags |= CLOSEST_NODE_CLOSED;
    }

    #[inline]
    fn is_blocked_by_ally(self) -> bool {
        self.flags & CLOSEST_NODE_BLOCKED_BY_ALLY != 0
    }

    #[inline]
    fn is_line_clear(self) -> bool {
        self.flags & CLOSEST_NODE_LINE_CLEAR != 0
    }

    #[inline]
    fn set_line_clear(&mut self) {
        self.flags |= CLOSEST_NODE_LINE_CLEAR;
    }
}

/// 16-byte power-of-two slot combining generation stamp, A* node state, and
/// per-search line-blocked cache into ONE cache line touch per cell probe.
#[derive(Debug, Clone, Copy, Default)]
struct ClosestPathSlot {
    gen_stamp: u32,
    node: ClosestPathNode,
}

impl ClosestPathSlot {
    // A ray may have rejected this cell without visiting it. Keep that
    // result when an ordinary neighbor subsequently joins the open list.
    #[inline]
    fn write(&mut self, stamp: u32, mut node: ClosestPathNode) {
        if self.gen_stamp == stamp {
            node.flags |= self.node.flags & CLOSEST_NODE_LINE_BLOCKED;
        }
        self.gen_stamp = stamp;
        self.node = node;
    }

    #[inline]
    fn present(&self, stamp: u32) -> bool {
        self.gen_stamp == stamp && self.node.flags & CLOSEST_NODE_PRESENT != 0
    }
}

/// Hybrid flat generation-stamped ground grid + elevated-layer FxHashMap.
/// Ground cells (`layer == GROUND_LID`, 99.9% of all `find_closest_path` nodes)
/// index directly into `ground_slots[y * width + x]` with O(1) stamp clearing,
/// 1 cache line touch per probe, and zero hashing; elevated bridge cells fall
/// back to `elevated`.
#[derive(Debug, Default)]
struct ClosestPathNodeMap {
    width: i32,
    height: i32,
    ground_slots: Vec<ClosestPathSlot>,
    stamp: u32,
    elevated: FxHashMap<ClosestPathCell, ClosestPathNode>,
}

impl ClosestPathNodeMap {
    #[inline]
    fn begin(&mut self, width: i32, height: i32) {
        if !self.elevated.is_empty() {
            self.elevated.clear();
        }
        let len = (width.max(0) as usize) * (height.max(0) as usize);
        if self.width != width || self.height != height || self.ground_slots.len() != len {
            self.width = width;
            self.height = height;
            self.ground_slots.clear();
            self.ground_slots.resize(len, ClosestPathSlot::default());
            self.stamp = 1;
            return;
        }
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            for slot in &mut self.ground_slots {
                slot.gen_stamp = 0;
            }
            self.stamp = 1;
        }
    }

    #[inline]
    fn ground_index(&self, key: ClosestPathCell) -> Option<usize> {
        if key.2 == GROUND_LID
            && key.0 >= 0
            && key.1 >= 0
            && key.0 < self.width
            && key.1 < self.height
        {
            Some((key.1 * self.width + key.0) as usize)
        } else {
            None
        }
    }

    #[inline]
    fn get(&self, key: &ClosestPathCell) -> Option<&ClosestPathNode> {
        if let Some(idx) = self.ground_index(*key) {
            let slot = &self.ground_slots[idx];
            slot.present(self.stamp).then_some(&slot.node)
        } else {
            self.elevated.get(key)
        }
    }

    #[inline]
    fn get_mut(&mut self, key: &ClosestPathCell) -> Option<&mut ClosestPathNode> {
        if let Some(idx) = self.ground_index(*key) {
            let slot = &mut self.ground_slots[idx];
            slot.present(self.stamp).then_some(&mut slot.node)
        } else {
            self.elevated.get_mut(key)
        }
    }

    #[inline]
    fn insert(&mut self, key: ClosestPathCell, node: ClosestPathNode) {
        if let Some(idx) = self.ground_index(key) {
            self.ground_slots[idx].write(self.stamp, node);
        } else {
            self.elevated.insert(key, node);
        }
    }

    /// Reconstruct the parent chain, backing off a pinched goal when its
    /// parent is open (C++ buildActualPath).
    fn path(
        &self,
        grid: &PathfindingGrid,
        start: ClosestPathCell,
        mut goal: ClosestPathCell,
    ) -> Option<Vec<ClosestPathCell>> {
        let pinched = |(x, y, layer)| layer == GROUND_LID && grid.is_pinched(GridPos::new(x, y));
        if pinched(goal)
            && let Some(parent) = self.get(&goal)?.parent()
            && !pinched(parent)
        {
            goal = parent;
        }
        let mut cells = vec![goal];
        while goal != start {
            goal = self.get(&goal)?.parent()?;
            cells.push(goal);
        }
        cells.reverse();
        Some(cells)
    }
}

#[derive(Debug, Default)]
pub(in super::super) struct ClosestPathScratch {
    open: ClosestPathQueue,
    nodes: ClosestPathNodeMap,
}

struct ClosestEndpoints {
    start: GridPos,
    start_layer: PathfindLayerEnum,
    goal: GridPos,
    goal_layer: PathfindLayerEnum,
    footprint: MovementFootprint,
}

impl PathfindingSystem {
    /// C++ `Pathfinder::findClosestPath` (AIPathfind.cpp:8739+).
    /// Goal cell need not be passable. Tracks closest *valid destination*
    /// by screen-dist + cost², then paths to that cell.
    pub fn find_closest_path(
        &mut self,
        from: Vec3,
        goal: Vec3,
        travel: Traversal,
        is_human: bool,
        path_cost_multiplier: f32,
        query: PathQuery<'_>,
    ) -> Option<PathRoute> {
        let PathQuery {
            objects,
            mover,
            ground_source,
        } = query;
        let Traversal {
            surfaces,
            is_crusher,
        } = travel;
        if surfaces == 0
            || self.grid.width <= 0
            || self.grid.height <= 0
            || !from.is_finite()
            || !goal.is_finite()
        {
            return None;
        }
        let unit = objects.lookup(&mover)?;
        self.bind_seeker_from_mover(objects, Some(mover));
        self.seeker_is_human = is_human;
        self.grid.set_query_is_human(is_human);
        self.sync_crate_astar();
        self.grid.query_seeker_id = self.seeker_id.map(|id| id.0).unwrap_or(0);
        let ClosestEndpoints {
            start,
            start_layer,
            goal: goal_grid,
            goal_layer,
            footprint,
        } = self.closest_endpoints(from, goal, unit, ground_source)?;
        let center_in_cell = footprint.center_in_cell;
        let ignored = self.ignore_obstacle_id.map_or(0, |id| id.0);
        let started_stuck =
            !self
                .grid
                .valid_movement_position(start, start_layer, surfaces, is_crusher, ignored)
                || footprint.cost(&self.grid, start, start_layer).is_none();

        let pruned = self.closest_path_zones(
            start,
            goal_grid,
            goal_layer,
            surfaces,
            is_crusher,
            started_stuck,
        );
        let search = ClosestSearch {
            grid: &self.grid,
            ground: ground_source,
            zones: self
                .crate_astar
                .as_ref()
                .filter(|_| pruned)
                .map(|pf| &pf.finder),
            goal: goal_grid,
            goal_layer,
            footprint,
            surfaces,
            is_crusher,
            is_human,
            ignored,
            through_units: self.seeker_can_path_through_units,
            downhill_only: self.seeker_downhill_only,
        };
        let start_key = (start.x, start.y, start_layer as u8);
        let scratch = &mut self.closest_path_scratch;
        let (best, examined) = search.find(
            scratch,
            start_key,
            started_stuck,
            unit,
            objects,
            path_cost_multiplier,
        );
        let cells = best.and_then(|goal| scratch.nodes.path(&self.grid, start_key, goal));
        let route = cells.map(|cells| {
            let nodes = &self.closest_path_scratch.nodes;
            self.secondary_route(
                cells,
                |cell| {
                    nodes
                        .get(&cell)
                        .is_some_and(|node| node.is_blocked_by_ally())
                },
                RouteOrigin { from, layer: start_key.2, center_in_cell },
                travel,
                ground_source,
            )
        });
        // cleanOpenAndClosedLists charges the start plus newly examined neighbors.
        self.note_cells_allocated(examined + 1);
        route
    }

    fn closest_endpoints(
        &self,
        from: Vec3,
        goal: Vec3,
        unit: &Object,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<ClosestEndpoints> {
        let (radius, center_in_cell) = PathfindingGrid::radius_and_center(
            unit.geometry_info().bounding_circle_radius(),
            self.grid.grid_size(),
        );
        // C++ shifts only the destination for even footprints, clips the
        // segment, then resolves both endpoints through getClippedCell.
        let mut adjusted_goal = goal;
        if !center_in_cell {
            adjusted_goal.x += self.grid.grid_size() * 0.5;
            adjusted_goal.z += self.grid.grid_size() * 0.5;
        }
        let (clipped_from, clipped_goal) = pathfinder_clip::clip(&self.grid, from, adjusted_goal);
        let start = self.grid.clamp_pos(self.grid.world_to_grid(clipped_from));
        let original_start = self.grid.clamp_pos(self.grid.world_to_grid(from));
        let goal_grid = self.grid.clamp_pos(self.grid.world_to_grid(clipped_goal));
        let requested_start_layer = PathfindLayerEnum::from_u32(unit.motion.pathfind_layer as u32);
        let start_layer = self.grid.path_cell_on_layer(start, requested_start_layer).0;
        let requested_goal_layer = self.grid.layer_for_destination(clipped_goal, ground_source);
        let goal_layer = self
            .grid
            .path_cell_on_layer(goal_grid, requested_goal_layer)
            .0;
        // C++ AIPathfind.cpp:8689-8691: wall destination with zone == 0 cannot be pathed.
        if goal_layer == PathfindLayerEnum::Wall
            && self.grid.path_zone_on_layer(goal_grid, goal_layer) == 0
        {
            return None;
        }
        let footprint = MovementFootprint {
            mover: unit.id,
            start: original_start,
            radius,
            center_in_cell,
            is_infantry: self.seeker_is_infantry,
        };
        Some(ClosestEndpoints {
            start,
            start_layer,
            goal: goal_grid,
            goal_layer,
            footprint,
        })
    }

    fn closest_path_zones(
        &mut self,
        start: GridPos,
        goal: GridPos,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        stuck: bool,
    ) -> bool {
        if stuck {
            // A stuck start uses all zones, even after another query pruned them.
            if let Some(pf) = &mut self.crate_astar {
                pf.finder.clear_zone_passable_flags();
            }
            return false;
        }
        let start = self.host_to_crate_coord(start);
        let goal = self.host_to_crate_coord(goal);
        let extent = self.seeker_is_human.then(|| {
            (
                self.host_to_crate_coord(self.grid.logical_extent_lo),
                self.host_to_crate_coord(self.grid.logical_extent_hi),
            )
        });
        self.crate_astar.as_mut().is_some_and(|pf| {
            pf.finder.apply_hierarchical_zone_prune_ex(
                start,
                goal,
                surfaces,
                is_crusher,
                &pf.bridge_jumps,
                true,
                layer == PathfindLayerEnum::Ground,
                extent,
            )
        })
    }
}

/// Fixed inputs for one closest-path query. Only the reusable queue and
/// node storage are mutated while the search is in progress.
struct ClosestSearch<'a> {
    grid: &'a PathfindingGrid,
    ground: &'a PathfindingGround<'a>,
    zones: Option<&'a AStarPathfinder>,
    goal: GridPos,
    goal_layer: PathfindLayerEnum,
    footprint: MovementFootprint,
    surfaces: u32,
    ignored: u32,
    is_crusher: bool,
    is_human: bool,
    through_units: bool,
    downhill_only: bool,
}

impl ClosestSearch<'_> {
    #[inline]
    fn heuristic(&self, p: GridPos) -> i32 {
        closest_cost::heuristic(self.goal.x - p.x, self.goal.y - p.y)
    }

    #[inline]
    fn ignored_obstacle(&self, cell: GridPos, layer: PathfindLayerEnum) -> bool {
        self.ignored != 0
            && layer == PathfindLayerEnum::Ground
            && self.grid.cell_type(cell) == PathfindCellType::Obstacle
            && self
                .grid
                .obstacle_owner(cell)
                .is_some_and(|(owner, _, _)| owner == self.ignored)
    }

    #[inline]
    fn outside_zone(&self, pos: GridPos, layer: PathfindLayerEnum) -> bool {
        layer == PathfindLayerEnum::Ground
            && self
                .zones
                .is_some_and(|finder| !finder.is_zone_passable(GridCoord::new(pos.x, pos.y)))
    }

    fn find(
        &self,
        scratch: &mut ClosestPathScratch,
        start: ClosestPathCell,
        started_stuck: bool,
        unit: &Object,
        objects: HostObjectRead<'_>,
        multiplier: f32,
    ) -> (Option<ClosestPathCell>, usize) {
        let destination_ok = |p, layer| {
            self.grid.check_destination_for_object(
                p,
                layer,
                self.footprint.radius,
                self.footprint.center_in_cell,
                unit,
                objects,
            )
        };
        let goal_ok = self.through_units
            || destination_ok(self.goal, self.goal_layer)
            || self.ignored_obstacle(self.goal, self.goal_layer);
        let ClosestPathScratch { open, nodes } = scratch;
        open.clear();
        nodes.begin(self.grid.width(), self.grid.height());
        open.push(start, 0, self.heuristic(GridPos::new(start.0, start.1)));
        nodes.insert(start, ClosestPathNode::new(0, None, false));
        let mut best = None;
        let mut closest_screen_sqr = f32::MAX;
        let mut found_goal = false;
        let mut examined = 0;
        let mut tunnel = started_stuck;
        while let Some(entry) = open.pop() {
            let key = unpack_closest_cell(entry.cell);
            // A cheaper line seed leaves a stale heap entry behind. Only
            // expand an open node in this generation at its current cost.
            let Some(node) = nodes
                .get_mut(&key)
                .filter(|n| n.cost == entry.g && !n.is_closed())
            else {
                continue;
            };
            node.set_closed();
            let previous = node.parent().map(|(x, y, _)| (x, y));
            let cell = GridPos::new(key.0, key.1);
            let layer = PathfindLayerEnum::from_u32(key.2 as u32);
            if cell == self.goal && layer == self.goal_layer {
                if goal_ok || best.is_none() {
                    return (Some(key), examined);
                }
                // Rank the remaining open cells, but never expand them.
                found_goal = true;
                continue;
            }
            let dx = (self.goal.x - cell.x).abs() as f32;
            let dy = (self.goal.y - cell.y).abs() as f32;
            let screen = dx * dx + dy * dy;
            if !tunnel {
                let g = entry.g as f32;
                const COST_TO_DISTANCE: f32 = 1.0 / closest_cost::COST_ORTHO as f32;
                let score = screen + g * (g * (COST_TO_DISTANCE * COST_TO_DISTANCE)) * multiplier;
                let improves = best.is_none_or(|(_, cost)| score < cost);
                if (screen < closest_screen_sqr || improves)
                    && (!started_stuck
                        || self.grid.valid_movement_position(
                            cell,
                            layer,
                            self.surfaces,
                            self.is_crusher,
                            self.ignored,
                        ))
                    && destination_ok(cell, layer)
                {
                    closest_screen_sqr = closest_screen_sqr.min(screen);
                    if improves {
                        best = Some((key, score));
                    }
                }
            }
            // C++ AIPathfind.cpp:8850-8866 bounds expansion to twice the closest distance.
            const CELL_SIZE: f32 = 10.0;
            if found_goal
                || (screen > closest_screen_sqr * 4.0
                    && (self.zones.is_none()
                        || examined > 2000
                        || closest_screen_sqr < 10.0 * 10.0 * CELL_SIZE))
            {
                continue;
            }
            self.change_layer(open, nodes, key, entry);
            if !tunnel && !self.downhill_only {
                self.seed_line(open, nodes, cell, layer, entry.g);
            }
            examined += self.expand(open, nodes, key, previous, entry.g, &mut tunnel);
        }
        (best.map(|(key, _)| key), examined)
    }

    // checkChangeLayers preserves the parent priority, even if the target
    // resolves to a different layer than the one requested by the grid.
    fn change_layer(
        &self,
        open: &mut ClosestPathQueue,
        nodes: &mut ClosestPathNodeMap,
        key: ClosestPathCell,
        entry: ClosestOpenEntry,
    ) {
        let cell = GridPos::new(key.0, key.1);
        let layer = PathfindLayerEnum::from_u32(key.2 as u32);
        let Some(requested) = self.grid.connect_layer_of(cell, layer) else {
            return;
        };
        let hop = (
            key.0,
            key.1,
            self.grid.path_cell_on_layer(cell, requested).0 as u8,
        );
        if nodes.get(&hop).is_none() {
            nodes.insert(hop, ClosestPathNode::new(entry.g, Some(key), false));
            open.push(hop, entry.g, entry.f());
        }
    }

    /// Straight-line seeds run before ordinary neighbors and do not count
    /// against the examined-cell budget. Ground rays cache clearance while
    /// bridge rays must resolve the actual layer at each end of every step.
    fn seed_line(
        &self,
        open: &mut ClosestPathQueue,
        nodes: &mut ClosestPathNodeMap,
        cell: GridPos,
        layer: PathfindLayerEnum,
        mut cost: i32,
    ) {
        const STEP: i32 = closest_cost::COST_ORTHO / 2;
        visit_cell_line((cell.x, cell.y), (self.goal.x, self.goal.y), |from, to| {
            let pos = GridPos::new(to.0, to.1);
            if layer == PathfindLayerEnum::Ground {
                let Some(idx) = self.grid.bit_index(pos) else {
                    return false;
                };
                let slot = &mut nodes.ground_slots[idx];
                if slot.gen_stamp != nodes.stamp {
                    slot.gen_stamp = nodes.stamp;
                    slot.node.flags = 0;
                }
                if slot.node.flags & CLOSEST_NODE_LINE_BLOCKED != 0 {
                    return false;
                }
                if !slot.node.is_line_clear() && !self.ground_ray_clear(pos, idx) {
                    slot.node.flags |= CLOSEST_NODE_LINE_BLOCKED;
                    return false;
                }
                cost += STEP;
                if slot.node.flags & CLOSEST_NODE_PRESENT != 0 && slot.node.cost <= cost {
                    slot.node.set_line_clear();
                    cost = slot.node.cost;
                    return true;
                }
                slot.node = ClosestPathNode::new(cost, Some((from.0, from.1, GROUND_LID)), false);
                slot.node.set_line_clear();
                open.push((to.0, to.1, GROUND_LID), cost, cost + self.heuristic(pos));
                return true;
            }
            if !self.grid.is_valid_pos(pos) || !self.grid.human_extent_allows(pos, self.is_human) {
                return false;
            }
            let origin = GridPos::new(from.0, from.1);
            let from_layer = self.grid.path_cell_on_layer(origin, layer).0;
            let (to_layer, ty) = self.grid.path_cell_on_layer(pos, layer);
            if ty == PathfindCellType::Cliff
                || (to_layer == PathfindLayerEnum::Ground && self.grid.is_pinched(pos))
                || !self.grid.valid_movement_position(
                    pos,
                    to_layer,
                    self.surfaces,
                    self.is_crusher,
                    self.ignored,
                )
                || self.outside_zone(pos, to_layer)
                || !self.footprint.line_seed_clear(self.grid, pos, from_layer)
            {
                return false;
            }
            let parent = (from.0, from.1, from_layer as u8);
            let key = (to.0, to.1, to_layer as u8);
            let Some(node) = nodes.get(&parent) else {
                return false;
            };
            let new_cost = node.cost + STEP;
            if nodes.get(&key).is_none_or(|prior| new_cost < prior.cost) {
                nodes.insert(key, ClosestPathNode::new(new_cost, Some(parent), false));
                open.push(key, new_cost, new_cost + self.heuristic(pos));
            }
            true
        });
    }

    #[inline]
    fn ground_ray_clear(&self, pos: GridPos, idx: usize) -> bool {
        let ty = self.grid.cell_type_at_index(idx);
        (!self.is_human || self.grid.human_extent_allows(pos, true))
            && ty != PathfindCellType::Cliff
            && !self.grid.is_pinched_at_index(idx)
            && (PathfindingGrid::type_passable_for(ty, self.surfaces)
                || (self.is_crusher && self.grid.is_obstacle_fence_at_index(idx))
                || self.ignored_obstacle(pos, PathfindLayerEnum::Ground))
            && !self.outside_zone(pos, PathfindLayerEnum::Ground)
            && self
                .footprint
                .line_seed_clear(self.grid, pos, PathfindLayerEnum::Ground)
    }

    fn expand(
        &self,
        open: &mut ClosestPathQueue,
        nodes: &mut ClosestPathNodeMap,
        key: ClosestPathCell,
        previous: Option<(i32, i32)>,
        cost: i32,
        tunnel: &mut bool,
    ) -> usize {
        let layer = PathfindLayerEnum::from_u32(key.2 as u32);
        let cell = GridPos::new(key.0, key.1);
        let mut examined = 0;
        let mut neighbor_flags = [false; 8];
        for (i, (dx, dy)) in NEIGHBOR_STEPS.into_iter().enumerate() {
            let nc = GridPos::new(cell.x + dx, cell.y + dy);
            let Some(idx) = self.grid.bit_index(nc) else {
                continue;
            };
            let (neighbor_layer, ty) = if layer == PathfindLayerEnum::Ground {
                if nodes.ground_slots[idx].present(nodes.stamp) {
                    continue;
                }
                (layer, self.grid.cell_type_at_index(idx))
            } else {
                let resolved = self.grid.path_cell_on_layer(nc, layer);
                if nodes.get(&(nc.x, nc.y, resolved.0 as u8)).is_some() {
                    continue;
                }
                resolved
            };
            if (self.is_human && !self.grid.human_extent_allows(nc, true))
                || PathfindingGrid::skip_diagonal_if_squeezed(i, &neighbor_flags)
            {
                continue;
            }
            let movement_valid = PathfindingGrid::type_passable_for(ty, self.surfaces)
                || self.ignored_obstacle(nc, layer)
                || (self.is_crusher && self.grid.is_obstacle_fence_at_index(idx));
            if !movement_valid && !*tunnel {
                continue;
            }
            // Squeeze checks depend on passability before footprint rejection.
            neighbor_flags[i] = true;
            let occupancy = self.footprint.cost_and_ally_block(self.grid, nc, layer);
            if occupancy.is_none() && !*tunnel {
                continue;
            }
            let pinched =
                neighbor_layer == PathfindLayerEnum::Ground && self.grid.is_pinched_at_index(idx);
            if movement_valid && occupancy.is_some() && !pinched {
                *tunnel = false;
            }
            let mut step = closest_cost::step(previous, (cell.x, cell.y), (nc.x, nc.y), pinched);
            let cliff = ty == PathfindCellType::Cliff;
            step += closest_cost::neighbor_surcharges(
                cliff,
                pinched,
                cliff && !pinched && self.flat_cliff(cell, nc),
                self.outside_zone(nc, neighbor_layer),
                ty == PathfindCellType::Obstacle,
            );
            let (occupied_cost, ally_blocks) = occupancy.unwrap_or_default();
            step += occupied_cost;
            if *tunnel && !movement_valid {
                step += 10 * closest_cost::COST_ORTHO;
            }
            let ng = cost + step;
            let neighbor = (nc.x, nc.y, neighbor_layer as u8);
            let node = ClosestPathNode::new(ng, Some(key), !self.through_units && ally_blocks);
            if neighbor_layer == PathfindLayerEnum::Ground {
                nodes.ground_slots[idx].write(nodes.stamp, node);
            } else {
                nodes.elevated.insert(neighbor, node);
            }
            open.push(
                neighbor,
                ng,
                ng + if *tunnel { 0 } else { self.heuristic(nc) },
            );
            examined += 1;
        }
        examined
    }

    fn flat_cliff(&self, from: GridPos, to: GridPos) -> bool {
        let height = |cell| {
            let xz = self.grid.cell_corner_xz(cell);
            self.ground.height_at(Vec3::new(xz.x, 0.0, xz.y))
        };
        (height(from) - height(to)).abs() < self.grid.grid_size()
    }
}
