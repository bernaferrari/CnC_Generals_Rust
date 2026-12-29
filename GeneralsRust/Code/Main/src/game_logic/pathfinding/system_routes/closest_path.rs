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

/// Compact 16-byte min-heap entry for `find_closest_path` (down from 32-byte
/// `Reverse<(i32, u64, i32, i32, i32, u8)>`). `priority` packs `(f, order)`
/// into a single `u64` so every `BinaryHeap` sift compares one integer.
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

impl Ord for ClosestOpenEntry {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Min-heap on `priority` (`(f, order)`). `order` is unique per push.
        other.priority.cmp(&self.priority)
    }
}

impl PartialOrd for ClosestOpenEntry {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Compact 4-ary min-heap for `find_closest_path` open list.
/// Half the tree height of a 2-ary `BinaryHeap`, and all 4 children (64 bytes)
/// fit in a single CPU cache line during `pop` sift-down.
#[derive(Debug, Default)]
struct ClosestPathQueue {
    data: Vec<ClosestOpenEntry>,
}

impl ClosestPathQueue {
    #[inline]
    fn clear(&mut self) {
        self.data.clear();
    }

    #[inline]
    fn push(&mut self, item: ClosestOpenEntry) {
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
#[derive(Debug, Clone, Copy)]
struct ClosestPathNode {
    cost: i32,
    parent_packed: u32,
    flags: u8,
}

impl ClosestPathNode {
    #[inline]
    fn new(cost: i32, parent: Option<ClosestPathCell>, closed: bool, blocked_by_ally: bool) -> Self {
        let mut flags = CLOSEST_NODE_PRESENT;
        if closed {
            flags |= CLOSEST_NODE_CLOSED;
        }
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
    fn new_line_clear(cost: i32, parent: ClosestPathCell) -> Self {
        Self {
            cost,
            parent_packed: pack_closest_cell(parent.0, parent.1, parent.2),
            flags: CLOSEST_NODE_PRESENT | CLOSEST_NODE_LINE_CLEAR | CLOSEST_NODE_HAS_PARENT,
        }
    }

    #[inline]
    fn parent(self) -> Option<ClosestPathCell> {
        (self.flags & CLOSEST_NODE_HAS_PARENT != 0)
            .then(|| unpack_closest_cell(self.parent_packed))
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

impl Default for ClosestPathNode {
    fn default() -> Self {
        Self {
            cost: 0,
            parent_packed: 0,
            flags: 0,
        }
    }
}

/// 16-byte power-of-two slot combining generation stamp, A* node state, and
/// per-search line-blocked cache into ONE cache line touch per cell probe.
#[derive(Debug, Clone, Copy, Default)]
struct ClosestPathSlot {
    gen_stamp: u32,
    node: ClosestPathNode,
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
    fn contains_key(&self, key: &ClosestPathCell) -> bool {
        if let Some(idx) = self.ground_index(*key) {
            let slot = &self.ground_slots[idx];
            slot.gen_stamp == self.stamp && (slot.node.flags & CLOSEST_NODE_PRESENT) != 0
        } else {
            self.elevated.contains_key(key)
        }
    }

    #[inline]
    fn get(&self, key: &ClosestPathCell) -> Option<&ClosestPathNode> {
        if let Some(idx) = self.ground_index(*key) {
            let slot = &self.ground_slots[idx];
            (slot.gen_stamp == self.stamp && (slot.node.flags & CLOSEST_NODE_PRESENT) != 0)
                .then_some(&slot.node)
        } else {
            self.elevated.get(key)
        }
    }

    #[inline]
    fn get_mut(&mut self, key: &ClosestPathCell) -> Option<&mut ClosestPathNode> {
        if let Some(idx) = self.ground_index(*key) {
            let slot = &mut self.ground_slots[idx];
            (slot.gen_stamp == self.stamp && (slot.node.flags & CLOSEST_NODE_PRESENT) != 0)
                .then_some(&mut slot.node)
        } else {
            self.elevated.get_mut(key)
        }
    }

    #[inline]
    fn insert(&mut self, key: ClosestPathCell, mut node: ClosestPathNode) {
        if let Some(idx) = self.ground_index(key) {
            let slot = &mut self.ground_slots[idx];
            let blocked = if slot.gen_stamp == self.stamp {
                slot.node.flags & CLOSEST_NODE_LINE_BLOCKED
            } else {
                slot.gen_stamp = self.stamp;
                0
            };
            node.flags |= CLOSEST_NODE_PRESENT | blocked;
            slot.node = node;
        } else {
            self.elevated.insert(key, node);
        }
    }

    #[inline]
    fn insert_if_vacant(&mut self, key: ClosestPathCell, mut node: ClosestPathNode) -> bool {
        if let Some(idx) = self.ground_index(key) {
            let slot = &mut self.ground_slots[idx];
            let blocked = if slot.gen_stamp == self.stamp {
                if (slot.node.flags & CLOSEST_NODE_PRESENT) != 0 {
                    return false;
                }
                slot.node.flags & CLOSEST_NODE_LINE_BLOCKED
            } else {
                slot.gen_stamp = self.stamp;
                0
            };
            node.flags |= CLOSEST_NODE_PRESENT | blocked;
            slot.node = node;
            true
        } else if let std::collections::hash_map::Entry::Vacant(entry) = self.elevated.entry(key) {
            entry.insert(node);
            true
        } else {
            false
        }
    }

    #[inline]
    fn upsert_line_seed_if_cheaper(
        &mut self,
        key: ClosestPathCell,
        mut node: ClosestPathNode,
    ) -> bool {
        if let Some(idx) = self.ground_index(key) {
            let slot = &mut self.ground_slots[idx];
            let blocked = if slot.gen_stamp == self.stamp {
                if (slot.node.flags & CLOSEST_NODE_PRESENT) != 0 {
                    if slot.node.cost <= node.cost {
                        if node.is_line_clear() {
                            slot.node.set_line_clear();
                        }
                        return false;
                    }
                }
                slot.node.flags & CLOSEST_NODE_LINE_BLOCKED
            } else {
                slot.gen_stamp = self.stamp;
                0
            };
            node.flags |= CLOSEST_NODE_PRESENT | blocked;
            slot.node = node;
            true
        } else {
            let entry = self.elevated.entry(key);
            if matches!(&entry, std::collections::hash_map::Entry::Occupied(existing) if existing.get().cost <= node.cost)
            {
                return false;
            }
            entry.insert_entry(node);
            true
        }
    }

    #[inline]
    fn has_ground_idx(&self, idx: usize) -> bool {
        let slot = &self.ground_slots[idx];
        slot.gen_stamp == self.stamp && (slot.node.flags & CLOSEST_NODE_PRESENT) != 0
    }

    #[inline]
    fn insert_ground_idx(&mut self, idx: usize, mut node: ClosestPathNode) {
        let slot = &mut self.ground_slots[idx];
        let blocked = if slot.gen_stamp == self.stamp {
            slot.node.flags & CLOSEST_NODE_LINE_BLOCKED
        } else {
            slot.gen_stamp = self.stamp;
            0
        };
        node.flags |= CLOSEST_NODE_PRESENT | blocked;
        slot.node = node;
    }
}

#[derive(Debug, Default)]
pub(in super::super) struct ClosestPathScratch {
    open: ClosestPathQueue,
    nodes: ClosestPathNodeMap,
}

#[inline]
fn enqueue_closest_path_node(
    open: &mut ClosestPathQueue,
    next_order: &mut u32,
    f: i32,
    g: i32,
    x: i32,
    y: i32,
    layer: u8,
) {
    open.push(ClosestOpenEntry::new(f, *next_order, g, x, y, layer));
    *next_order = next_order.wrapping_add(1);
}

impl PathfindingSystem {
    /// C++ `Pathfinder::findClosestPath` (AIPathfind.cpp:8739+).
    /// Goal cell need not be passable. Tracks closest *valid destination*
    /// by screen-dist + cost², then paths to that cell.
    pub fn find_closest_path(
        &mut self,
        from: Vec3,
        goal: Vec3,
        surfaces: u32,
        is_crusher: bool,
        is_human: bool,
        path_cost_multiplier: f32,
        ground_source: &PathfindingGround<'_>,
        objects: HostObjectRead<'_>,
        mover: ObjectId,
    ) -> Option<PathRoute> {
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
        let ignored_obstacle = self.ignore_obstacle_id.map(|id| id.0).filter(|id| *id != 0);
        let is_ignored_owned_obstacle = |cell: GridPos, layer: PathfindLayerEnum| {
            layer == PathfindLayerEnum::Ground
                && ignored_obstacle.is_some_and(|ignored_id| {
                    self.grid.cell_type(cell) == PathfindCellType::Obstacle
                        && self
                            .grid
                            .obstacle_owner(cell)
                            .is_some_and(|(owner_id, _, _)| owner_id == ignored_id)
                })
        };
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
        let seeker_player = unit.owner_player_id;
        let footprint = MovementFootprint {
            mover,
            start: original_start,
            radius,
            center_in_cell,
            is_infantry: self.seeker_is_infantry,
        };
        let mut tunnel = !self.grid.valid_movement_position(
            start,
            start_layer,
            surfaces,
            is_crusher,
            self.ignore_obstacle_id.map(|id| id.0).unwrap_or(0),
        ) || footprint.cost(&self.grid, start, start_layer).is_none();
        let started_stuck = tunnel;
        let start_lid = start_layer as u8;
        let mut scratch = std::mem::take(&mut self.closest_path_scratch);
        let ClosestPathScratch { open, nodes } = &mut scratch;
        open.clear();
        nodes.begin(self.grid.width(), self.grid.height());
        let mut next_enqueue_order = 0u32;
        // Leftover goal accept honors canPathThroughUnits (per-pop C++ check).
        let goal_accept_ok = self.seeker_can_path_through_units
            || self.grid.check_destination_for_object(
                goal_grid,
                goal_layer,
                radius,
                center_in_cell,
                unit,
                objects,
            )
            || is_ignored_owned_obstacle(goal_grid, goal_layer);
        let mut closest_cell: Option<(GridPos, PathfindLayerEnum, f32)> = None;
        let mut closest_screen_sqr = f32::MAX;
        let mut found_goal_cell = false;
        // C++ `count`: cells newly allocated by examineNeighboringCells.
        let mut examined_cells = 0i32;
        const COST_ORTHO: i32 = closest_cost::COST_ORTHO;
        const COST_TO_DISTANCE_FACTOR: f32 = 1.0 / 10.0;
        const COST_TO_DISTANCE_FACTOR_SQR: f32 = COST_TO_DISTANCE_FACTOR * COST_TO_DISTANCE_FACTOR;
        let heuristic = |c: GridPos| -> i32 {
            let dx = (goal_grid.x - c.x).abs();
            let dy = (goal_grid.y - c.y).abs();
            closest_cost::heuristic(dx, dy)
        };
        let deltas: [(i32, i32); 8] = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, 1),
            (-1, -1),
            (1, -1),
        ];
        let h0 = heuristic(start);
        enqueue_closest_path_node(
            open,
            &mut next_enqueue_order,
            h0,
            0,
            start.x,
            start.y,
            start_lid,
        );
        let start_key = (start.x, start.y, start_lid);
        nodes.insert(start_key, ClosestPathNode::new(0, None, false, false));
        let closest_jumps = self.hierarchical_bridge_jumps();
        let closest_start = self.host_to_crate_coord(start);
        let closest_goal = self.host_to_crate_coord(goal_grid);
        // C++ gotHierarchicalPath (AIPathfind.cpp:8741-8751).
        let human_extent = is_human.then(|| {
            (
                self.host_to_crate_coord(self.grid.logical_extent_lo),
                self.host_to_crate_coord(self.grid.logical_extent_hi),
            )
        });
        let mut got_hierarchical_path = false;
        if !tunnel {
            if let Some(crate_pf) = self.crate_astar.as_mut() {
                got_hierarchical_path = crate_pf.finder.apply_hierarchical_zone_prune_ex(
                    closest_start,
                    closest_goal,
                    surfaces,
                    is_crusher,
                    &closest_jumps,
                    true,
                    goal_layer == PathfindLayerEnum::Ground,
                    human_extent,
                );
            }
        } else if let Some(crate_pf) = self.crate_astar.as_mut() {
            // A stuck start uses all zones, even after another query pruned them.
            crate_pf.finder.clear_zone_passable_flags();
        }
        // When `!got_hierarchical_path`, `apply_hierarchical_zone_prune_ex` /
        // `clear_zone_passable_flags` marked every zone passable, so skipping
        // `is_zone_passable` checks in the inner ray and neighbor loops is exact.
        let crate_finder = got_hierarchical_path
            .then(|| self.crate_astar.as_ref().map(|f| &f.finder))
            .flatten();
        let ignored_obstacle_id = self.ignore_obstacle_id.map_or(0, |id| id.0);
        while let Some(entry) = open.pop() {
            let f = entry.f();
            let g = entry.g;
            let key = unpack_closest_cell(entry.cell);
            let (cx, cy, lid) = key;
            // A line seed can improve an open node; discard its old heap entry.
            let node = nodes.get_mut(&key).expect("queued closest-path cell");
            if node.cost != g || node.is_closed() {
                continue;
            }
            node.set_closed();
            let previous = node.parent().map(|(x, y, _)| (x, y));
            let cell = GridPos::new(cx, cy);
            let layer = PathfindLayerEnum::from_u32(lid as u32);
            let dx = (goal_grid.x - cx).abs() as f32;
            let dy = (goal_grid.y - cy).abs() as f32;
            let dist_screen = dx * dx + dy * dy;
            if cell == goal_grid && layer == goal_layer {
                let goal_ok = goal_accept_ok;
                if goal_ok || closest_cell.is_none() {
                    closest_cell = Some((cell, layer, 0.0));
                    break;
                } else {
                    found_goal_cell = true;
                    continue;
                }
            } else if !tunnel {
                // pathCostMultiplier: 0.2 approach, 0.0 null-findPath fallback.
                let cost_term =
                    (g as f32) * ((g as f32) * COST_TO_DISTANCE_FACTOR_SQR) * path_cost_multiplier;
                let dist_sqr = dist_screen + cost_term;
                // Only run the footprint destination check when this cell can
                // actually tighten `closest_screen_sqr` or `closest_cell`.
                let could_improve = dist_screen < closest_screen_sqr
                    || closest_cell.is_none_or(|(_, _, best)| dist_sqr < best);
                if could_improve
                    && (!started_stuck
                        || self.grid.valid_movement_position(
                            cell,
                            layer,
                            surfaces,
                            is_crusher,
                            ignored_obstacle_id,
                        ))
                    && self.grid.check_destination_for_object(
                        cell,
                        layer,
                        radius,
                        center_in_cell,
                        unit,
                        objects,
                    )
                {
                    if dist_screen < closest_screen_sqr {
                        closest_screen_sqr = dist_screen;
                    }
                    if closest_cell.is_none_or(|(_, _, best)| dist_sqr < best) {
                        closest_cell = Some((cell, layer, dist_sqr));
                    }
                }
            }
            // C++ stops expanding cells more than twice as far (in screen
            // distance) as the closest valid cell once the search is bounded
            // (AIPathfind.cpp:8850-8866).
            if dist_screen > closest_screen_sqr * 4.0 {
                const CELL_SIZE: f32 = 10.0;
                let skip = !got_hierarchical_path
                    || examined_cells > 2000
                    || closest_screen_sqr < 10.0 * 10.0 * CELL_SIZE;
                if skip {
                    continue;
                }
            }
            if found_goal_cell {
                continue;
            }
            // C++ checkChangeLayers keeps the parent's total priority and
            // ignores the connection if its resolved cell is already listed.
            if let Some(requested_layer) = self.grid.connect_layer_of(cell, layer) {
                let hop_layer = self.grid.path_cell_on_layer(cell, requested_layer).0 as u8;
                let hop_key = (cx, cy, hop_layer);
                if nodes.insert_if_vacant(
                    hop_key,
                    ClosestPathNode::new(g, Some(key), false, false),
                ) {
                    enqueue_closest_path_node(
                        open,
                        &mut next_enqueue_order,
                        f,
                        g,
                        cx,
                        cy,
                        hop_layer,
                    );
                }
            }
            if !tunnel && !self.seeker_downhill_only {
                let is_ground_ray = layer == PathfindLayerEnum::Ground;
                let ray_grid_width = self.grid.width();
                let ray_grid_height = self.grid.height();
                let mut prev_ray_cost = g;
                visit_cell_line((cx, cy), (goal_grid.x, goal_grid.y), |from, to| {
                    if is_ground_ray {
                        if to.0 < 0
                            || to.1 < 0
                            || to.0 >= ray_grid_width
                            || to.1 >= ray_grid_height
                        {
                            return false;
                        }
                        let to_idx = (to.1 * ray_grid_width + to.0) as usize;
                        let stamp = nodes.stamp;
                        let slot = &mut nodes.ground_slots[to_idx];
                        let new_cost = prev_ray_cost + COST_ORTHO / 2;
                        if slot.gen_stamp == stamp {
                            let flags = slot.node.flags;
                            if (flags & CLOSEST_NODE_LINE_BLOCKED) != 0 {
                                return false;
                            }
                            if (flags & (CLOSEST_NODE_PRESENT | CLOSEST_NODE_LINE_CLEAR))
                                == (CLOSEST_NODE_PRESENT | CLOSEST_NODE_LINE_CLEAR)
                            {
                                let existing_cost = slot.node.cost;
                                if existing_cost <= new_cost {
                                    prev_ray_cost = existing_cost;
                                    return true;
                                }
                                slot.node = ClosestPathNode::new_line_clear(
                                    new_cost,
                                    (from.0, from.1, GROUND_LID),
                                );
                                prev_ray_cost = new_cost;
                                enqueue_closest_path_node(
                                    open,
                                    &mut next_enqueue_order,
                                    new_cost + heuristic(GridPos::new(to.0, to.1)),
                                    new_cost,
                                    to.0,
                                    to.1,
                                    GROUND_LID,
                                );
                                return true;
                            }
                        }
                        let to_cell = GridPos::new(to.0, to.1);
                        if is_human && !self.grid.human_extent_allows(to_cell, true) {
                            if slot.gen_stamp == stamp {
                                slot.node.flags |= CLOSEST_NODE_LINE_BLOCKED;
                            } else {
                                slot.gen_stamp = stamp;
                                slot.node.flags = CLOSEST_NODE_LINE_BLOCKED;
                            }
                            return false;
                        }
                        let to_type = self.grid.cell_type_at_index(to_idx);
                        if to_type == PathfindCellType::Cliff
                            || self.grid.is_pinched_at_index(to_idx)
                            || !(PathfindingGrid::type_passable_for(to_type, surfaces)
                                || (is_crusher && self.grid.is_obstacle_fence_at_index(to_idx))
                                || is_ignored_owned_obstacle(to_cell, PathfindLayerEnum::Ground))
                            || crate_finder.is_some_and(|finder| {
                                !finder.is_zone_passable(self.host_to_crate_coord(to_cell))
                            })
                            || !footprint.line_seed_clear(
                                &self.grid,
                                to_cell,
                                PathfindLayerEnum::Ground,
                            )
                        {
                            if slot.gen_stamp == stamp {
                                slot.node.flags |= CLOSEST_NODE_LINE_BLOCKED;
                            } else {
                                slot.gen_stamp = stamp;
                                slot.node.flags = CLOSEST_NODE_LINE_BLOCKED;
                            }
                            return false;
                        }
                        if slot.gen_stamp == stamp
                            && (slot.node.flags & CLOSEST_NODE_PRESENT) != 0
                            && slot.node.cost <= new_cost
                        {
                            slot.node.set_line_clear();
                            prev_ray_cost = slot.node.cost;
                            return true;
                        }
                        slot.gen_stamp = stamp;
                        slot.node =
                            ClosestPathNode::new_line_clear(new_cost, (from.0, from.1, GROUND_LID));
                        prev_ray_cost = new_cost;
                        enqueue_closest_path_node(
                            open,
                            &mut next_enqueue_order,
                            new_cost + heuristic(to_cell),
                            new_cost,
                            to.0,
                            to.1,
                            GROUND_LID,
                        );
                        return true;
                    }
                    let from_cell = GridPos::new(from.0, from.1);
                    let to_cell = GridPos::new(to.0, to.1);
                    if !self.grid.is_valid_pos(to_cell)
                        || !self.grid.human_extent_allows(to_cell, is_human)
                    {
                        return false;
                    }
                    let from_layer = self.grid.path_cell_on_layer(from_cell, layer).0;
                    let (to_layer, to_type) = self.grid.path_cell_on_layer(to_cell, layer);
                    if to_type == PathfindCellType::Cliff
                        || (to_layer == PathfindLayerEnum::Ground && self.grid.is_pinched(to_cell))
                        || !self.grid.valid_movement_position(
                            to_cell,
                            to_layer,
                            surfaces,
                            is_crusher,
                            ignored_obstacle_id,
                        )
                        || (to_layer == PathfindLayerEnum::Ground
                            && crate_finder.is_some_and(|finder| {
                                !finder.is_zone_passable(self.host_to_crate_coord(to_cell))
                            }))
                        || !footprint.line_seed_clear(&self.grid, to_cell, from_layer)
                    {
                        return false;
                    }
                    let from_key = (from.0, from.1, from_layer as u8);
                    let to_key = (to.0, to.1, to_layer as u8);
                    let Some(from_node) = nodes.get(&from_key) else {
                        return false;
                    };
                    let new_cost = from_node.cost + COST_ORTHO / 2;
                    let candidate = ClosestPathNode::new(new_cost, Some(from_key), false, false);
                    if !nodes.upsert_line_seed_if_cheaper(to_key, candidate) {
                        return true;
                    }
                    enqueue_closest_path_node(
                        open,
                        &mut next_enqueue_order,
                        new_cost + heuristic(to_cell),
                        new_cost,
                        to.0,
                        to.1,
                        to_layer as u8,
                    );
                    true
                });
            }
            let is_ground_layer = layer == PathfindLayerEnum::Ground;
            let grid_width = self.grid.width();
            let grid_height = self.grid.height();
            let mut neighbor_flags = [false; 8];
            for (i, (dx, dy)) in deltas.iter().enumerate() {
                let nx = cx + dx;
                let ny = cy + dy;
                if nx < 0 || ny < 0 || nx >= grid_width || ny >= grid_height {
                    continue;
                }
                let nc = GridPos::new(nx, ny);
                let (neighbor_layer, neighbor_type, nkey, ground_idx) = if is_ground_layer {
                    let gidx = (ny * grid_width + nx) as usize;
                    if nodes.has_ground_idx(gidx) {
                        continue;
                    }
                    (
                        PathfindLayerEnum::Ground,
                        self.grid.cell_type_at_index(gidx),
                        (nx, ny, GROUND_LID),
                        Some(gidx),
                    )
                } else {
                    let (neighbor_layer, neighbor_type) = self.grid.path_cell_on_layer(nc, layer);
                    let nkey = (nx, ny, neighbor_layer as u8);
                    if nodes.contains_key(&nkey) {
                        continue;
                    }
                    (neighbor_layer, neighbor_type, nkey, None)
                };
                if is_human && !self.grid.human_extent_allows(nc, true) {
                    continue;
                }
                if PathfindingGrid::skip_diagonal_if_squeezed(i, &neighbor_flags) {
                    continue;
                }
                let movement_valid = PathfindingGrid::type_passable_for(neighbor_type, surfaces)
                    || is_ignored_owned_obstacle(nc, layer)
                    || (is_crusher
                        && if let Some(gidx) = ground_idx {
                            self.grid.is_obstacle_fence_at_index(gidx)
                        } else {
                            self.grid.is_obstacle_fence(nc)
                        });
                if !movement_valid && !tunnel {
                    continue;
                }
                neighbor_flags[i] = true;
                let occupancy = footprint.cost_and_ally_block(&self.grid, nc, layer);
                if occupancy.is_none() && !tunnel {
                    continue;
                }
                let pinched = if let Some(gidx) = ground_idx {
                    self.grid.is_pinched_at_index(gidx)
                } else {
                    neighbor_layer == PathfindLayerEnum::Ground && self.grid.is_pinched(nc)
                };
                if movement_valid && occupancy.is_some() && !pinched {
                    tunnel = false;
                }
                let mut step = closest_cost::step(previous, (cx, cy), (nx, ny), pinched);
                let is_cliff = neighbor_type == PathfindCellType::Cliff;
                let is_flat_cliff = is_cliff && !pinched && {
                    let from_xz = self.grid.cell_corner_xz(cell);
                    let to_xz = self.grid.cell_corner_xz(nc);
                    let from_z = ground_source.height_at(Vec3::new(from_xz.x, 0.0, from_xz.y));
                    let to_z = ground_source.height_at(Vec3::new(to_xz.x, 0.0, to_xz.y));
                    (from_z - to_z).abs() < self.grid.grid_size()
                };
                let not_zone_passable = neighbor_layer == PathfindLayerEnum::Ground
                    && crate_finder.is_some_and(|finder| {
                        !finder.is_zone_passable(self.host_to_crate_coord(nc))
                    });
                let is_obstacle = neighbor_type == PathfindCellType::Obstacle;
                step += closest_cost::neighbor_surcharges(
                    is_cliff,
                    pinched,
                    is_flat_cliff,
                    not_zone_passable,
                    is_obstacle,
                );
                let (occupied_cost, ally_blocks) = occupancy.unwrap_or_default();
                step += occupied_cost;
                if tunnel && !movement_valid {
                    step += 10 * COST_ORTHO;
                }
                let ng = g + step;
                examined_cells += 1;
                let new_node = ClosestPathNode::new(
                    ng,
                    Some(key),
                    false,
                    !self.seeker_can_path_through_units && ally_blocks,
                );
                if let Some(gidx) = ground_idx {
                    nodes.insert_ground_idx(gidx, new_node);
                } else {
                    nodes.insert(nkey, new_node);
                }
                let f = ng + if tunnel { 0 } else { heuristic(nc) };
                enqueue_closest_path_node(
                    open,
                    &mut next_enqueue_order,
                    f,
                    ng,
                    nx,
                    ny,
                    neighbor_layer as u8,
                );
            }
        }
        let route = closest_cell.and_then(|(best_cell, best_layer, _)| {
            let mut cursor = (best_cell.x, best_cell.y, best_layer as u8);
            // C++ buildActualPath backs off a pinched goal if its parent is open.
            if best_layer == PathfindLayerEnum::Ground && self.grid.is_pinched(best_cell) {
                if let Some(parent) = nodes.get(&cursor).and_then(|node| node.parent()) {
                    let parent_cell = GridPos::new(parent.0, parent.1);
                    let parent_layer = PathfindLayerEnum::from_u32(parent.2 as u32);
                    if parent_layer != PathfindLayerEnum::Ground || !self.grid.is_pinched(parent_cell) {
                        cursor = parent;
                    }
                }
            }
            // C++ prependCells follows this search's parent chain. It skips the
            // start cell, except for a one-cell path, and adjusts every cell for
            // the mover's centering rule before prepending the actual start.
            let mut cells = vec![cursor];
            while cursor != start_key {
                cursor = nodes.get(&cursor)?.parent()?;
                cells.push(cursor);
            }
            cells.reverse();
            Some(self.secondary_route(
                cells,
                |cell| nodes.get(&cell).is_some_and(|node| node.is_blocked_by_ally()),
                from, start_lid, center_in_cell,
                surfaces, is_crusher, seeker_player, self.seeker_crusher_level, ground_source,
            ))
        });
        // C++ cleanOpenAndClosedLists (AIPathfind.cpp:4798) charges the
        // per-frame cell budget with start + examined cells.
        self.note_cells_allocated((examined_cells.max(0) as usize).saturating_add(1));
        self.closest_path_scratch = scratch;
        route
    }
}
