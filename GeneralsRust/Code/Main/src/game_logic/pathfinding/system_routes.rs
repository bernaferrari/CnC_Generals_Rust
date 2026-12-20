use super::*;

use super::movement_footprint::MovementFootprint;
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
pub(super) struct ClosestPathScratch {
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
    fn route_from_points(&self, points: Vec<Vec3>, ground: &PathfindingGround<'_>) -> PathRoute {
        PathRoute::from_points_with_layer(points, |point| {
            self.grid.layer_for_destination(point, ground) as u8
        })
    }

    /// AIInternalMoveToState::onEnter resolves a destination before
    /// computeQuickPath adds any tall-building detours.
    pub(crate) fn resolve_aircraft_move_destination(
        &self,
        unit: &Object,
        objects: HostObjectRead<'_>,
        requested: Vec3,
        ground: &PathfindingGround<'_>,
    ) -> Vec3 {
        self.grid
            .adjust_destination_for_object(unit, objects, requested, ground)
            .unwrap_or_else(|| {
                self.snap_closest_goal_position_with_receiver(
                    requested,
                    unit.locomotor_surfaces,
                    unit.crusher_level > 0,
                    unit.geometry_info().bounding_circle_radius(),
                    ground,
                    Some((unit, objects)),
                )
            })
    }

    /// Rebuild `prependCells` in goal-to-start order, retaining the raw cells.
    fn secondary_route(
        &self,
        cells: Vec<(i32, i32, u8)>,
        is_blocked: impl Fn((i32, i32, u8)) -> bool,
        from: Vec3,
        start_layer: u8,
        center_in_cell: bool,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        let short = cells.len() == 1;
        let mut points = Vec::with_capacity(cells.len() + 1);
        let mut layers = Vec::with_capacity(cells.len() + 1);
        let mut flags: Vec<bool> = Vec::with_capacity(cells.len() + 1);
        let mut previous: Option<((i32, i32, u8), bool)> = None;
        let mut blocked = false;
        for &(x, y, lid) in cells[usize::from(!short)..].iter().rev() {
            let layer = PathfindLayerEnum::from_u32(lid as u32);
            let cliff = self.grid.path_cell_on_layer(GridPos::new(x, y), layer).1
                == PathfindCellType::Cliff;
            if let Some((prev, prev_cliff)) = previous {
                if (x, y) == (prev.0, prev.1) {
                    if let Some(last) = layers.last_mut() {
                        *last = if layer == PathfindLayerEnum::Ground {
                            prev.2
                        } else {
                            lid
                        };
                    }
                    continue;
                }
                if cliff && !prev_cliff
                    && let Some(last) = flags.last_mut()
                {
                    *last = false;
                }
            }
            points.push(self.grid.adjust_coord_to_cell_on_layer(
                GridPos::new(x, y), center_in_cell, layer, ground_source,
            ));
            layers.push(lid);
            flags.push(!short && !(!cliff && previous.is_some_and(|(_, c)| c)));
            if !short {
                blocked |= is_blocked((x, y, lid));
            }
            previous = Some(((x, y, lid), cliff));
        }
        points.reverse();
        layers.reverse();
        flags.reverse();
        if points.first().is_none_or(|point| point.x != from.x || point.z != from.z) {
            points.insert(0, from);
            layers.insert(0, start_layer);
            flags.insert(0, false);
        }
        let mut route = self.grid.optimize_path_with_flags(
            &points, &layers, &flags, surfaces, is_crusher, seeker_player,
            crusher_level, ground_source,
        );
        route.blocked_by_ally = blocked;
        route
    }

    /// `aircraft`: apply C++ tall-building aircraft path-around residual after A*.
    pub fn find_path_ex(
        &mut self,
        start: Vec3,
        goal: Vec3,
        objects: HostObjectRead<'_>,
        aircraft: bool,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        let surfaces = mover
            .and_then(|id| objects.lookup(&id))
            .map(|obj| obj.locomotor_surfaces)
            .filter(|mask| *mask != 0)
            .unwrap_or(if aircraft {
                SURFACE_AIR
            } else {
                SURFACE_GROUND
            });
        self.find_path_ex_surfaces(
            start,
            goal,
            objects,
            aircraft,
            surfaces,
            false,
            mover,
            ground_source,
        )
    }

    /// Live path: crate `AStarPathfinder::find_path_ex` (AIPathfind.cpp:6438).
    pub fn find_path_ex_surfaces(
        &mut self,
        start: Vec3,
        goal: Vec3,
        objects: HostObjectRead<'_>,
        aircraft: bool,
        surfaces: u32,
        is_crusher: bool,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        // An object-bound request cannot be retargeted to stale search state.
        if mover.is_some_and(|id| objects.lookup(&id).is_none()) {
            return None;
        }
        self.bind_seeker_from_mover(objects, mover);
        self.apply_seeker_human_flag(objects);
        // Live seeker CrusherLevel wins so find_path / find_path_ex still crush.
        let is_crusher = is_crusher || self.seeker_crusher_level > 0;
        if is_crusher && self.seeker_crusher_level == 0 {
            self.seeker_crusher_level = 1;
        }
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);

        let mut goal = goal;
        self.grid.query_seeker_id = self.seeker_id.map(|id| id.0).unwrap_or(0);
        let seeker_adjusts = self
            .seeker_id
            .and_then(|id| objects.lookup(&id))
            .is_some_and(PathfindingGrid::is_aircraft_that_adjusts_destination);
        if self.adjust_goal && aircraft && seeker_adjusts {
            self.grid.query_check_for_aircraft = true;
            let dest_layer = self.grid.layer_for_destination(goal, ground_source);
            if let Some(adj) = self.grid.adjust_destination_on_layer(
                self.grid.world_to_grid(goal),
                surfaces,
                is_crusher,
                400,
                self.seeker_player,
                0,
                dest_layer,
                ground_source,
            ) {
                let mut snapped = self.grid.grid_to_world(adj, ground_source);
                snapped.y = goal.y;
                goal = snapped;
            }
            self.grid.query_check_for_aircraft = false;
        } else if self.adjust_goal && !aircraft {
            // C++ AIState::onEnter (AIStates.cpp:1638-1645):
            // adjustDestination first; snapClosestGoalPosition is the
            // FALLBACK when adjustDestination fails — not an unconditional
            // re-center. Re-centering a valid clamped goal walks it to the
            // cell center, which can drift past a clamp margin.
            let unit_radius = self
                .seeker_id
                .and_then(|id| objects.lookup(&id))
                .map(|o| o.geometry_info().bounding_circle_radius())
                .unwrap_or(0.0);
            let cell = self.grid.world_to_grid(goal);
            let crusher_level = if is_crusher || self.seeker_crusher_level > 0 {
                self.seeker_crusher_level.max(1)
            } else {
                0
            };
            let dest_layer = self.grid.layer_for_destination(goal, ground_source);
            let dest_ok = if let Some(obj) = mover.and_then(|id| objects.lookup(&id)) {
                self.grid.check_destination_for_object(
                    cell,
                    dest_layer,
                    0,
                    true,
                    obj,
                    objects,
                )
            } else {
                self.grid.check_destination_for(
                    cell,
                    dest_layer,
                    0,
                    true,
                    surfaces,
                    is_crusher,
                    self.seeker_player,
                    crusher_level,
                    ground_source,
                )
            };
            if !dest_ok {
                goal = self.snap_closest_goal_position_with_receiver(
                    goal,
                    surfaces,
                    is_crusher,
                    unit_radius,
                    ground_source,
                    mover.and_then(|id| objects.lookup(&id)).map(|obj| (obj, objects)),
                );
            }
        }
        let start_grid = self
            .grid
            .cell_for_unit_position(start, self.seeker_center_in_cell);
        let goal_grid = self
            .grid
            .cell_for_unit_position(goal, self.seeker_center_in_cell);
        let start_layer = self
            .seeker_id
            .and_then(|id| objects.lookup(&id))
            .map(|o| {
                self.grid
                    .layer_for_destination(o.get_position(), ground_source)
            })
            .unwrap_or_else(|| self.grid.layer_for_destination(start, ground_source));
        let dest_layer = self.grid.layer_for_destination(goal, ground_source);

        // C++ getAircraftPath: circleClips only when appearance == LOCO_WINGS.
        // segmentIntersectsTallBuilding walk runs for every aircraft (hover/thrust).
        let path = if aircraft {
            let check_clips = self.seeker_wings;
            let avoid = Self::building_to_not_path_around(objects, self.seeker_id);
            let goal_adj = if check_clips {
                Self::circle_clips_tall_building(start, goal, 100.0, objects, avoid).unwrap_or(goal)
            } else {
                goal
            };
            // C++ getAircraftPath: first node is unit XY at dest Z (host Y).
            let mut start_at_dest = start;
            start_at_dest.y = goal.y;
            let direct = vec![start_at_dest, goal_adj];
            self.route_from_points(
                Self::detour_path_around_tall_buildings_ignoring(&direct, objects, avoid),
                ground_source,
            )
        } else {
            // C++ never computeQuickPaths across an ignored CELL_OBSTACLE
            // footprint: the direct branch bypasses A* ignore_cells entirely.
            // C++ AIUpdate.cpp:1665-1671: when both the destination AND the
            // start are off the pathfind extent, pathfinding is impossible —
            // computeQuickPath builds the direct two-node path instead of
            // consulting A* (which cannot seed an off-map cell).
            if self.leftover_should_force_direct_path_for_off_map_start(start, goal, ground_source)
                && self.ignore_obstacle_id.is_none_or(|id| {
                    self.grid.obstacle_cells_owned(id.0).next().is_none()
                })
            {
                self.route_from_points(
                    Self::leftover_compute_quick_path_nodes(start, goal),
                    ground_source,
                )
            } else {
                match self.find_path_via_crate(
                    start_grid,
                    goal_grid,
                    start,
                    surfaces,
                    is_crusher,
                    start_layer,
                    dest_layer,
                    ground_source,
                    objects,
                    None,
                ) {
                    Some(p) => p,
                    None => {
                        // C++ doPathfind / dozer packed goal: adjustToPossibleDestination
                        // then retry computePath (weaker than checkForAdjust).
                        let mut possible = goal;
                        let obj = mover.and_then(|id| objects.lookup(&id))?;
                        let adjusted = self.grid.adjust_to_possible_destination_for_object(
                            obj,
                            objects,
                            start,
                            &mut possible,
                            surfaces,
                            ground_source,
                        );
                        if !adjusted {
                            return None;
                        }
                        let retry_grid = self
                            .grid
                            .cell_for_unit_position(possible, self.seeker_center_in_cell);
                        let retry_layer = self.grid.layer_for_destination(possible, ground_source);
                        self.find_path_via_crate(
                            start_grid,
                            retry_grid,
                            start,
                            surfaces,
                            is_crusher,
                            start_layer,
                            retry_layer,
                            ground_source,
                            objects,
                            None,
                        )?
                    }
                }
            }
        };
        // Ground crate paths already start at raw `start` before optimization,
        // matching C++ prependCells → Path::optimize order. Aircraft paths
        // were built directly with the requested start altitude above.
        // C++ checkDestination: snapped dest is the final position. Do not
        // restore the raw click (that walks units into building footprints).
        Some(path)
    }

    /// C++ `Pathfinder::clientSafeQuickDoesPathExist`, resolving both endpoint
    /// layers against the receiving world's terrain.
    pub fn client_safe_quick_does_path_exist(
        &self,
        from: Vec3,
        to: Vec3,
        surfaces: u32,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.grid.quick_path_exists_with_ground(from, to, surfaces, ground_source)
    }

    /// C++ `Pathfinder::findBrokenBridge` on the live host grid.
    pub fn find_broken_bridge(&self, from: Vec3, to: Vec3) -> Option<ObjectId> {
        self.grid.find_broken_bridge(from, to)
    }

    /// C++ `adjustToPossibleDestination(obj, locomotorSet, dest)`.
    pub fn adjust_to_possible_destination_for(
        &self,
        obj: &Object,
        objects: HostObjectRead<'_>,
        dest: &mut Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let surfaces = if obj.locomotor_surfaces != 0 {
            obj.locomotor_surfaces
        } else {
            SURFACE_GROUND
        };
        self.adjust_to_possible_destination_for_inputs(
            obj,
            objects,
            obj.get_position(),
            dest,
            surfaces,
            ground_source,
        )
    }

    pub(crate) fn adjust_to_possible_destination_for_inputs(
        &self,
        obj: &Object,
        objects: HostObjectRead<'_>,
        start: Vec3,
        dest: &mut Vec3,
        surfaces: u32,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.grid.adjust_to_possible_destination_for_object(
            obj,
            objects,
            start,
            dest,
            surfaces,
            ground_source,
        )
    }

    /// C++ `Pathfinder::checkForPossible`.
    pub fn check_for_possible(
        &self,
        is_crusher: bool,
        from_zone: u16,
        center: bool,
        surfaces: u32,
        cell: GridPos,
        layer: PathfindLayerEnum,
        dest: &mut Vec3,
        starting_in_obstacle: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.grid.check_for_possible(
            is_crusher,
            from_zone,
            center,
            surfaces,
            cell,
            layer,
            dest,
            starting_in_obstacle,
            ground_source,
        )
    }

    /// C++ `Pathfinder::patchPath` (AIPathfind.cpp:10344-10520).
    pub fn patch_path(
        &mut self,
        from: Vec3,
        original: &PathRoute,
        surfaces: u32,
        is_crusher: bool,
        objects: HostObjectRead<'_>,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        self.bind_seeker_from_mover(objects, mover);
        let original_blocked = original.blocked_by_ally;
        let original_flags: Vec<_> = original.nodes().iter().map(|node| node.can_optimize).collect();
        let original_layers: Vec<_> = original.nodes().iter().map(|node| {
            node.layer.unwrap_or_else(|| self.grid.layer_for_destination(node.position, ground_source) as u8)
        }).collect();
        let original: Vec<_> = original.nodes().iter().map(|node| node.position).collect();
        if original.len() < 2 {
            return None;
        }
        let start = self
            .grid
            .cell_for_unit_position(from, self.seeker_center_in_cell);
        let blocked = true;
        // C++ patchPath uses getRadiusAndCenter(obj) directly (AIPathfind.cpp
        // :10380-10383): infantry get radius 1, not pathDiameter/2 (=0).
        let radius = self
            .seeker_id
            .and_then(|id| objects.lookup(&id))
            .map(|o| {
                PathfindingGrid::radius_and_center(
                    o.geometry_info().bounding_circle_radius(),
                    self.grid.grid_size(),
                )
                .0
            })
            .unwrap_or_else(|| (self.seeker_path_diameter.max(1) / 2).max(0));
        let crusher_level = if is_crusher {
            self.seeker_crusher_level.max(1)
        } else {
            0
        };
        let xz_dist_sq = |a: Vec3, b: Vec3| {
            let dx = a.x - b.x;
            let dz = a.z - b.z;
            dx * dx + dz * dz
        };
        // Walk original path reverse; stop at first blocked / occupied node.
        let mut start_node_idx = 0usize;
        let mut goal_pos = *original.last()?;
        let mut goal_delta = xz_dist_sq(goal_pos, from);
        for idx in (1..original.len()).rev() {
            let cell = self.grid.world_to_grid(original[idx]);
            let layer = original_layers.get(idx)
                .map(|layer| PathfindLayerEnum::from_u32(*layer as u32))
                .unwrap_or_else(|| self.grid.layer_for_destination(original[idx], ground_source));
            if !self
                .grid
                .cell_passable_for_layer(cell, layer, surfaces, is_crusher)
            {
                start_node_idx = idx;
                break;
            }
            let dx = cell.x - start.x;
            let dy = cell.y - start.y;
            let consider_transient = blocked && dx >= -2 && dx <= 2 && dy >= -2 && dy <= 2;
            if self.grid.patch_cell_occupied(
                cell,
                layer,
                consider_transient,
                self.seeker_is_infantry,
                radius,
                self.seeker_center_in_cell,
            ) {
                start_node_idx = idx;
                break;
            }
            let cur = xz_dist_sq(original[idx], from);
            if cur < goal_delta {
                goal_pos = original[idx];
                goal_delta = cur;
            }
            start_node_idx = idx;
        }
        // C++: startNode == last → no open suffix to splice onto.
        if start_node_idx + 1 >= original.len() {
            return None;
        }

        let start_layer = self.grid.layer_for_destination(from, ground_source);
        let mut try_goal = |goal: Vec3| -> Option<PathRoute> {
            let goal_cell = self.grid.world_to_grid(goal);
            let dest_layer = self.grid.layer_for_destination(goal, ground_source);
            self.find_path_via_crate(
                start,
                goal_cell,
                from,
                surfaces,
                is_crusher,
                start_layer,
                dest_layer,
                ground_source,
                objects,
                None,
            )
        };
        let mut prefix = try_goal(goal_pos);
        if prefix.is_none() {
            for idx in ((start_node_idx + 1)..original.len()).rev() {
                if let Some(trial) = try_goal(original[idx]) {
                    prefix = Some(trial);
                    goal_pos = original[idx];
                    break;
                }
            }
        }
        let prefix = prefix?;
        let end = prefix.last().copied().unwrap_or(goal_pos);
        let mut match_idx = None;
        for idx in ((start_node_idx + 1)..original.len()).rev() {
            let p = original[idx];
            if (p.x - end.x).abs() < 0.5 && (p.z - end.z).abs() < 0.5 {
                match_idx = Some(idx);
                break;
            }
            let a = self.grid.world_to_grid(p);
            let b = self.grid.world_to_grid(end);
            if a.x == b.x && a.y == b.y {
                match_idx = Some(idx);
                break;
            }
        }
        let match_idx = match_idx.unwrap_or(original.len() - 1);
        let mut points: Vec<_> = prefix.nodes().iter().map(|node| node.position).collect();
        let mut layers: Vec<_> = prefix.nodes().iter().map(|node| {
            node.layer.unwrap_or_else(|| self.grid.layer_for_destination(node.position, ground_source) as u8)
        }).collect();
        let mut flags: Vec<_> = prefix.nodes().iter().map(|node| node.can_optimize).collect();
        if let Some(last) = points.last() {
            let m = original[match_idx];
            if (last.x - m.x).abs() < 0.5 && (last.z - m.z).abs() < 0.5 {
                points.pop();
                layers.pop();
                flags.pop();
            }
        }
        points.extend_from_slice(&original[match_idx..]);
        layers.extend((match_idx..original.len()).map(|idx| {
            original_layers.get(idx).copied()
                .unwrap_or_else(|| self.grid.layer_for_destination(original[idx], ground_source) as u8)
        }));
        flags.extend_from_slice(&original_flags[match_idx..]);
        let mut route = self.grid.optimize_path_with_flags(
            &points,
            &layers,
            &flags,
            surfaces,
            is_crusher,
            self.seeker_player,
            crusher_level,
            ground_source,
        );
        route.blocked_by_ally = original_blocked || prefix.blocked_by_ally;
        if route.is_empty() {
            None
        } else {
            Some(route)
        }
    }

    /// C++ `Pathfinder::getMoveAwayFromPath` (AIPathfind.cpp:10171-10338).
    /// A* to a cell whose clearance box does not overlap avoided path segments.
    pub fn get_move_away_from_path(
        &mut self,
        path_to_avoid: &[Vec3],
        path_to_avoid2: Option<&[Vec3]>,
        ground_source: &PathfindingGround<'_>,
        objects: HostObjectRead<'_>,
        mover: ObjectId,
        other: ObjectId,
    ) -> Option<PathRoute> {
        let unit = objects.lookup(&mover).filter(|unit| unit.is_alive())?;
        let from = unit.get_position();
        let surfaces = if unit.locomotor_surfaces != 0 {
            unit.locomotor_surfaces
        } else {
            SURFACE_GROUND
        };
        let is_crusher = unit.crusher_level > 0;
        let seeker_player = unit.owner_player_id.or(Some(unit.team as u32));
        let crusher_level = unit.crusher_level;
        let (radius, center_in_cell) = PathfindingGrid::radius_and_center(
            unit.geometry_info().bounding_circle_radius(),
            self.grid.grid_size(),
        );
        let (other_r, other_center) = objects
            .lookup(&other)
            .map(|other| {
                PathfindingGrid::radius_and_center(
                    other.geometry_info().bounding_circle_radius(),
                    self.grid.grid_size(),
                )
            })
            .unwrap_or((0, true));
        self.bind_seeker_from_mover(objects, Some(mover));
        self.apply_seeker_human_flag(objects);
        self.grid.query_seeker_id = mover.0;
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);
        let cell = self.grid.grid_size();
        // C++ uses an unshifted clipped cell pointer, but allocates its search
        // info with an index whose X coordinate is shifted by a whole cell for
        // even footprints (AIPathfind.cpp:10199-10231).
        let physical_start = self.grid.clamp_pos(self.grid.world_to_grid(from));
        if !self.grid.is_valid_pos(physical_start) {
            return None;
        }
        let mut shifted_from = from;
        if !center_in_cell {
            shifted_from.x += cell * 0.5;
            shifted_from.x += cell * 0.5;
        }
        let start_index = self.grid.clamp_pos(self.grid.world_to_grid(shifted_from));
        let mut box_half = radius as f32 * cell - cell / 4.0;
        if center_in_cell {
            box_half += cell / 2.0;
        }
        box_half += other_r as f32 * cell;
        if other_center {
            box_half += cell / 2.0;
        }
        // The object owns its current layer; height-based layer selection is
        // for destinations and can select a deck above a ground actor.
        let requested_layer = PathfindLayerEnum::from_u32(unit.pathfind_layer as u32);
        let (start_layer, _) = self
            .grid
            .path_cell_on_layer(physical_start, requested_layer);
        let root_index = if self
            .grid
            .has_retained_cell_info(physical_start, start_layer)
        {
            physical_start
        } else {
            start_index
        };
        let is_human = self.grid.query_is_human;
        // C++ checkForMovement inspects the full footprint before setting
        // m_isTunneling; path-through-units is a separate AI property.
        let footprint = MovementFootprint {
            mover,
            start: start_index,
            radius,
            center_in_cell,
            is_infantry: self.seeker_is_infantry,
        };
        let footprint_cost = |position, layer| footprint.cost(&self.grid, position, layer);
        let mut tunneling = !self.grid.valid_movement_position(
            physical_start,
            start_layer,
            surfaces,
            is_crusher,
            self.ignore_obstacle_id.map_or(0, |id| id.0),
        ) || footprint_cost(start_index, requested_layer).is_none();
        type SearchCell = (i32, i32, u8);
        let start_key = (physical_start.x, physical_start.y, start_layer as u8);
        let mut open: BinaryHeap<std::cmp::Reverse<(i32, u64, i32, i32, u8)>> = BinaryHeap::new();
        let mut next_order = 0u64;
        let mut costs: HashMap<SearchCell, i32> = HashMap::new();
        let mut parents: HashMap<SearchCell, SearchCell> = HashMap::new();
        let mut blocked_cells = HashSet::new();
        let mut closed: HashSet<SearchCell> = HashSet::new();
        open.push(std::cmp::Reverse((
            0,
            next_order,
            physical_start.x,
            physical_start.y,
            start_layer as u8,
        )));
        next_order += 1;
        costs.insert(start_key, 0);
        let deltas = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, 1),
            (-1, -1),
            (1, -1),
        ];
        let mut found: Option<SearchCell> = None;
        let overlaps = |cell_pos: GridPos| -> bool {
            let mut center = self.grid.grid_to_world(cell_pos, ground_source);
            if center_in_cell {
                center.x += cell * 0.5;
                center.z += cell * 0.5;
            } else {
                center.x += cell * 0.05;
                center.z += cell * 0.05;
            }
            let region = CellXz {
                lo_x: center.x - box_half,
                lo_z: center.z - box_half,
                hi_x: center.x + box_half,
                hi_z: center.z + box_half,
            };
            let check = |path: &[Vec3]| {
                path.windows(2)
                    .any(|w| line_in_region_xz(w[0].x, w[0].z, w[1].x, w[1].z, &region))
            };
            check(path_to_avoid) || path_to_avoid2.is_some_and(check)
        };
        while let Some(std::cmp::Reverse((g, _, physical_x, physical_y, lid))) = open.pop() {
            let key = (physical_x, physical_y, lid);
            if !closed.insert(key) {
                continue;
            }
            let physical_pos = GridPos::new(physical_x, physical_y);
            let cell_pos = if key == start_key {
                root_index
            } else {
                physical_pos
            };
            let (cx, cy) = (cell_pos.x, cell_pos.y);
            let layer = PathfindLayerEnum::from_u32(lid as u32);
            if cell_pos != start_index
                && !overlaps(cell_pos)
                && self.grid.check_destination_for_object(
                    cell_pos,
                    layer,
                    radius,
                    center_in_cell,
                    unit,
                    objects,
                )
            {
                found = Some(key);
                break;
            }
            if let Some(connected_layer) = self.grid.connect_layer_of(physical_pos, layer) {
                let (actual_layer, _) = self.grid.path_cell_on_layer(cell_pos, connected_layer);
                let connected = (cx, cy, actual_layer as u8);
                if !costs.contains_key(&connected) {
                    costs.insert(connected, g);
                    parents.insert(connected, key);
                    open.push(std::cmp::Reverse((g, next_order, cx, cy, connected.2)));
                    next_order += 1;
                }
            }
            let mut neighbor_flags = [false; 8];
            for (i, &(dx, dy)) in deltas.iter().enumerate() {
                let n = GridPos::new(cx + dx, cy + dy);
                if !self.grid.is_valid_pos(n) {
                    continue;
                }
                let (next_layer, next_type) = self.grid.path_cell_on_layer(n, layer);
                let nkey = (n.x, n.y, next_layer as u8);
                if costs.contains_key(&nkey)
                    || !self.grid.human_extent_allows(n, is_human)
                    || PathfindingGrid::skip_diagonal_if_squeezed(i, &neighbor_flags)
                {
                    continue;
                }
                if self.seeker_downhill_only {
                    // examineNeighboringCells compares terrain ground heights,
                    // including when the current cell is on another layer.
                    let from_pos = self.grid.grid_to_world(cell_pos, ground_source);
                    let to_pos = self.grid.grid_to_world(n, ground_source);
                    let from_height = ground_source.height_at(from_pos);
                    let to_height = ground_source.height_at(to_pos);
                    if from_height < to_height {
                        continue;
                    }
                }
                let normally_passable = self.grid.valid_movement_position(
                    n,
                    next_layer,
                    surfaces,
                    is_crusher,
                    self.ignore_obstacle_id.map_or(0, |id| id.0),
                );
                let dozer_hack = !normally_passable
                    && self.seeker_is_dozer
                    && next_type == PathfindCellType::Obstacle
                    && Self::dozer_obstacle_is_non_enemy(
                        &self.grid,
                        objects,
                        self.seeker_id,
                        seeker_player,
                        self.seeker_team,
                        n,
                    );
                let movement_valid = normally_passable || dozer_hack;
                if !movement_valid && !tunneling {
                    continue;
                }
                if !dozer_hack {
                    neighbor_flags[i] = true;
                }
                let occupancy = footprint.cost_and_ally_block(&self.grid, n, layer);
                let occupied_blocked = occupancy.is_none();
                let (occupied_cost, ally_blocks) = occupancy.unwrap_or_default();
                if occupied_blocked && !tunneling {
                    continue;
                }
                // Pinching belongs to the actual cell, not the ground under a bridge.
                let pinched = next_layer == PathfindLayerEnum::Ground && self.grid.is_pinched(n);
                if movement_valid && !occupied_blocked && !pinched {
                    tunneling = false;
                }
                let mut step = if i >= 4 { 14 } else { 10 };
                if pinched {
                    step += 24;
                }
                if let Some(&parent) = parents.get(&key) {
                    let previous_pos = if parent == start_key {
                        root_index
                    } else {
                        GridPos::new(parent.0, parent.1)
                    };
                    let previous = (previous_pos.x - cx, previous_pos.y - cy);
                    let direction = (-dx, -dy);
                    if previous != direction {
                        let dot = previous.0 * direction.0 + previous.1 * direction.1;
                        step += if dot > 0 {
                            4
                        } else if dot == 0 {
                            8
                        } else {
                            16
                        };
                    }
                }
                step += occupied_cost;
                if tunneling && !movement_valid {
                    step += 100;
                }
                let ng = g + step;
                costs.insert(nkey, ng);
                parents.insert(nkey, key);
                if !self.seeker_can_path_through_units && ally_blocks {
                    blocked_cells.insert(nkey);
                }
                open.push(std::cmp::Reverse((
                    ng,
                    next_order,
                    n.x,
                    n.y,
                    next_layer as u8,
                )));
                next_order += 1;
            }
        }
        let mut key = found?;
        let pos = GridPos::new(key.0, key.1);
        if key.2 == PathfindLayerEnum::Ground as u8 && self.grid.is_pinched(pos) {
            if let Some(&parent) = parents.get(&key) {
                if parent.2 != PathfindLayerEnum::Ground as u8
                    || !self.grid.is_pinched(GridPos::new(parent.0, parent.1))
                {
                    key = parent;
                }
            }
        }
        let mut cells = vec![key];
        while let Some(&parent) = parents.get(&key) {
            key = parent;
            cells.push(key);
        }
        cells.reverse();
        if cells.len() == 1 {
            cells[0] = (root_index.x, root_index.y, start_layer as u8);
        }
        Some(self.secondary_route(
            cells, |cell| blocked_cells.contains(&cell), from, start_layer as u8, center_in_cell,
            surfaces, is_crusher, seeker_player, crusher_level, ground_source,
        ))
    }

    /// C++ `Pathfinder::findSafePath` Dijkstra flee (AIPathfind.cpp:10885+).
    /// Single-repulsor wrapper — both radii share `repulsor`.
    pub fn find_safe_path(
        &mut self,
        _from: Vec3,
        repulsor: Vec3,
        repulsor_radius: f32,
        surfaces: u32,
        is_crusher: bool,
        ground_source: &PathfindingGround<'_>,
        objects: HostObjectRead<'_>,
        mover: ObjectId,
    ) -> Option<PathRoute> {
        self.find_safe_path_with_policy(
            repulsor,
            repulsor,
            repulsor_radius,
            surfaces,
            is_crusher,
            None,
            ground_source,
            objects,
            mover,
        )
    }

    /// C++ `Pathfinder::findSafePath` with two repulsors, human extent,
    /// object-owned destination checks, and a route from the search's parents.
    pub fn find_safe_path_from(
        &mut self,
        _from: Vec3,
        repulsor1: Vec3,
        repulsor2: Vec3,
        repulsor_radius: f32,
        surfaces: u32,
        is_crusher: bool,
        is_human: bool,
        ground_source: &PathfindingGround<'_>,
        objects: HostObjectRead<'_>,
        mover: ObjectId,
    ) -> Option<PathRoute> {
        self.find_safe_path_with_policy(
            repulsor1,
            repulsor2,
            repulsor_radius,
            surfaces,
            is_crusher,
            Some(is_human),
            ground_source,
            objects,
            mover,
        )
    }

    fn find_safe_path_with_policy(
        &mut self,
        repulsor1: Vec3,
        repulsor2: Vec3,
        repulsor_radius: f32,
        surfaces: u32,
        is_crusher: bool,
        is_human: Option<bool>,
        ground_source: &PathfindingGround<'_>,
        objects: HostObjectRead<'_>,
        mover: ObjectId,
    ) -> Option<PathRoute> {
        let unit = objects.lookup(&mover)?;
        let from = unit.get_position();
        self.bind_seeker_from_mover(objects, Some(mover));
        self.grid.query_seeker_id = mover.0;
        let is_human = if let Some(is_human) = is_human {
            self.grid.set_query_is_human(is_human);
            is_human
        } else {
            self.apply_seeker_human_flag(objects);
            self.seeker_is_human
        };
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);
        let start = self.grid.clamp_pos(self.grid.world_to_grid(from));
        let (radius, center_in_cell) = PathfindingGrid::radius_and_center(
            unit.geometry_info().bounding_circle_radius(),
            self.grid.grid_size(),
        );
        let crusher_level = if is_crusher {
            self.seeker_crusher_level.max(1)
        } else {
            0
        };
        let seeker_player = self.seeker_player;
        let footprint = MovementFootprint {
            mover,
            start,
            radius,
            center_in_cell,
            is_infantry: self.seeker_is_infantry,
        };
        let radius_sqr = repulsor_radius * repulsor_radius;
        let requested_layer = PathfindLayerEnum::from_u32(unit.pathfind_layer as u32);
        let (start_layer, _) = self.grid.path_cell_on_layer(start, requested_layer);
        let start_lid = start_layer as u8;
        const MAX_CELLS: i32 = 2000;
        const COST_ORTHO: i32 = 10;
        const COST_DIAG: i32 = 14;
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
        let mut open: BinaryHeap<std::cmp::Reverse<(i32, u64, i32, i32, u8)>> = BinaryHeap::new();
        let mut next_order = 1u64;
        let mut g_score: HashMap<(i32, i32, u8), i32> = HashMap::new();
        let mut closed: HashSet<(i32, i32, u8)> = HashSet::new();
        let mut parents: HashMap<(i32, i32, u8), (i32, i32, u8)> = HashMap::new();
        let mut blocked_cells = HashSet::new();
        open.push(std::cmp::Reverse((0, 0, start.x, start.y, start_lid)));
        g_score.insert((start.x, start.y, start_lid), 0);
        let mut farthest_distance_sqr = 0.0f32;
        let mut found: Option<(GridPos, PathfindLayerEnum)> = None;
        let mut cell_count = 0i32;
        while let Some(std::cmp::Reverse((g, _, cx, cy, lid))) = open.pop() {
            let key = (cx, cy, lid);
            if !closed.insert(key) {
                continue;
            }
            let cell = GridPos::new(cx, cy);
            let layer = PathfindLayerEnum::from_u32(lid as u32);
            let world =
                self.grid
                    .adjust_coord_to_cell_on_layer(cell, center_in_cell, layer, ground_source);
            let d1 = {
                let dx = world.x - repulsor1.x;
                let dz = world.z - repulsor1.z;
                dx * dx + dz * dz
            };
            let d2 = {
                let dx = world.x - repulsor2.x;
                let dz = world.z - repulsor2.z;
                dx * dx + dz * dz
            };
            let nearest = d1.min(d2);
            // The C++ open list contains only live nodes. Discard stale heap
            // entries before applying its exhausted-search condition.
            while let Some(std::cmp::Reverse((_, _, x, y, layer_id))) = open.peek() {
                if !closed.contains(&(*x, *y, *layer_id)) {
                    break;
                }
                open.pop();
            }
            let mut ok = nearest > radius_sqr || (open.is_empty() && cell_count > 0);
            if nearest > farthest_distance_sqr {
                farthest_distance_sqr = nearest;
                if cell_count > MAX_CELLS {
                    ok = true;
                }
            }
            if ok
                && self.grid.check_destination_for_object(
                    cell,
                    layer,
                    radius,
                    center_in_cell,
                    unit,
                    objects,
                )
            {
                found = Some((cell, layer));
                break;
            }
            if let Some(connected) = self.grid.connect_layer_of(cell, layer) {
                let (actual, _) = self.grid.path_cell_on_layer(cell, connected);
                let next = (cx, cy, actual as u8);
                if !g_score.contains_key(&next) {
                    g_score.insert(next, g);
                    parents.insert(next, key);
                    open.push(std::cmp::Reverse((g, next_order, cx, cy, actual as u8)));
                    next_order += 1;
                }
            }
            let mut neighbor_flags = [false; 8];
            for (i, (dx, dy)) in deltas.iter().enumerate() {
                let nx = cx + dx;
                let ny = cy + dy;
                let nc = GridPos::new(nx, ny);
                if !self.grid.is_valid_pos(nc) {
                    continue;
                }
                let (next_layer, _) = self.grid.path_cell_on_layer(nc, layer);
                let nkey = (nx, ny, next_layer as u8);
                if g_score.contains_key(&nkey) {
                    continue;
                }
                if !self.grid.human_extent_allows(nc, is_human) {
                    continue;
                }
                if PathfindingGrid::skip_diagonal_if_squeezed(i, &neighbor_flags) {
                    continue;
                }
                if !self
                    .grid
                    .cell_passable_for_layer(nc, next_layer, surfaces, is_crusher)
                {
                    continue;
                }
                neighbor_flags[i] = true;
                let Some((occupied_cost, ally_blocks)) =
                    footprint.cost_and_ally_block(&self.grid, nc, layer)
                else {
                    continue;
                };
                let step = if i >= 4 { COST_DIAG } else { COST_ORTHO };
                let ng = g + step + occupied_cost;
                g_score.insert(nkey, ng);
                parents.insert(nkey, key);
                if !self.seeker_can_path_through_units && ally_blocks {
                    blocked_cells.insert(nkey);
                }
                open.push(std::cmp::Reverse((
                    ng,
                    next_order,
                    nx,
                    ny,
                    next_layer as u8,
                )));
                next_order += 1;
                cell_count += 1;
            }
        }
        // C++ cleanOpenAndClosedLists (AIPathfind.cpp:4798) charges the
        // per-frame cell budget with the open+closed list size.
        self.note_cells_allocated(g_score.len());
        let (dest, dest_layer) = found?;
        let mut key = (dest.x, dest.y, dest_layer as u8);
        if key.2 == PathfindLayerEnum::Ground as u8 && self.grid.is_pinched(dest) {
            if let Some(&parent) = parents.get(&key) {
                if parent.2 != PathfindLayerEnum::Ground as u8
                    || !self.grid.is_pinched(GridPos::new(parent.0, parent.1))
                {
                    key = parent;
                }
            }
        }
        let mut cells = vec![key];
        while let Some(&parent) = parents.get(&key) {
            key = parent;
            cells.push(key);
        }
        cells.reverse();
        Some(self.secondary_route(
            cells, |cell| blocked_cells.contains(&cell), from, start_lid, center_in_cell,
            surfaces, is_crusher, seeker_player, crusher_level, ground_source,
        ))
    }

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
        let requested_start_layer = PathfindLayerEnum::from_u32(unit.pathfind_layer as u32);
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

    /// C++ `adjustDestination(..., groupDest)` for ground group members.
    pub fn adjust_group_destination(
        &mut self,
        from: Vec3,
        dest: Vec3,
        group_dest: Vec3,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        seeker_id: u32,
        objects: HostObjectRead<'_>,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let layer = self.grid.layer_for_destination(group_dest, ground_source);
        let dest_cell = self.grid.world_to_grid(dest);
        let group_cell = self.grid.world_to_grid(group_dest);
        self.grid.query_from = Some(from);
        self.grid.query_orig_dest = Some(dest);
        self.grid.query_seeker_id = seeker_id;
        self.grid.bind_query_occupants(objects, Some(ObjectId(seeker_id)));
        let adj = self.grid.adjust_destination_for_group(
            dest_cell,
            group_cell,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        );
        self.grid.query_from = None;
        self.grid.query_orig_dest = None;
        self.grid.query_seeker_id = 0;
        let mut adjusted = adj.map_or(dest, |cell| self.grid.grid_to_world(cell, ground_source));
        // AIPathfind.cpp:8945 samples the selected layer at the final adjusted
        // XY, not the original request. Observe the receiving logical terrain
        // through this operation's existing borrow; the grid retains no height copy.
        let raw_ground = ground_source.height_at(adjusted);
        adjusted.y = self
            .grid
            .layer_height_clipped(adjusted, layer as u8, raw_ground);
        adjusted
    }

    /// C++ `Path::computePointOnPath` on a host XZ polyline.
    pub fn compute_point_on_path(pos: Vec3, waypoints: &[Vec3]) -> Vec3 {
        Self::compute_point_on_path_ex(pos, waypoints, None, SURFACE_GROUND, false)
    }

    pub fn compute_point_on_path_ex(
        pos: Vec3,
        waypoints: &[Vec3],
        grid: Option<&PathfindingGrid>,
        surfaces: u32,
        is_crusher: bool,
    ) -> Vec3 {
        Self::compute_point_on_path_for(
            pos,
            waypoints,
            grid,
            surfaces,
            is_crusher,
            None,
            None,
        )
    }

    /// C++ `Path::computePointOnPath` (AIPathfind.cpp:732-1014).
    /// Always tries `isLinePassable` to the next node; k = offset/(3*CELL)
    /// only chooses the remaining-segment midpoint when the lead fails.
    /// A blocked lead stays on the closest point so we do not aim through
    /// buildings (hq-2f8q0 / hq-5g9m3).
    pub fn compute_point_on_path_for(
        pos: Vec3,
        waypoints: &[Vec3],
        grid: Option<&PathfindingGrid>,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
    ) -> Vec3 {
        let cell = grid.map(|g| g.grid_size()).unwrap_or(10.0);
        generals_sim::object::path_progression::select_path_lead(
            pos,
            waypoints,
            cell,
            |to| match grid {
                Some(g) => {
                    let from = g.world_to_grid(pos);
                    let dest = g.world_to_grid(to);
                    g.line_passable_for_receiver(
                        from,
                        dest,
                        surfaces,
                        is_crusher,
                        true,
                        false,
                        ignore_obstacle,
                        receiver,
                    )
                }
                None => true,
            },
        )
    }

    /// Follow optimized links while retaining the selected node's raw predecessor.
    pub fn compute_point_on_route_for(
        pos: Vec3,
        route: &PathRoute,
        start_ordinal: usize,
        grid: Option<&PathfindingGrid>,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
        rules: generals_sim::world_rules::MotionRules,
    ) -> (Vec3, usize, Option<u8>) {
        let initial_layer = route.nodes().first().and_then(|node| node.layer)
            .or_else(|| receiver.map(|r| r.mover.pathfind_layer));
        let lead = generals_sim::object::path_progression::select_route_lead(
            pos,
            route,
            start_ordinal,
            grid.map_or(10.0, |g| g.grid_size()),
            receiver.map(|r| r.mover.pathfind_layer),
            receiver.map(|r| r.mover.pathfind_layer),
            rules,
            |to, layer| grid.is_none_or(|g| {
                let Some(layer) = layer.or(initial_layer) else { return false };
                let layer = PathfindLayerEnum::from_u32(layer as u32);
                // AIPathfind.cpp:909,943. A shortcut between cell centers can
                // miss a corner crossed by the actual off-center march.
                g.line_passable_for_receiver_on_layer(
                    g.world_to_grid(pos), g.world_to_grid(to), surfaces, is_crusher,
                    ignore_obstacle, receiver, layer,
                ) && (!rules.enhanced() || layer != PathfindLayerEnum::Ground
                    || g.solid_contact(pos, to, is_crusher).is_none())
            }),
        );
        (lead.position, lead.ordinal, lead.layer)
    }

    /// C++ `Path::computePointOnPath` `distAlongPath` (AIPathfind.cpp:997).
    /// Remaining polyline from the closest point on the path to the end.
    /// Lead-point raise (`:999-1007`) is applied by the locomotor dispatcher.
    pub fn dist_along_path(pos: Vec3, waypoints: &[Vec3]) -> f32 {
        generals_sim::object::path_progression::distance_along_path(pos, waypoints)
    }

    /// C++ `Path::computeFlightDistToGoal` (AIPathfind.cpp:1022-1074).
    /// Remaining 2D projection along subsequent path segments — not
    /// closest-point winding. Hover/air use this so a dogleg shortcut
    /// does not snap remaining onto a later segment and brake early.
    pub fn compute_flight_dist_to_goal(pos: Vec3, waypoints: &[Vec3]) -> f32 {
        generals_sim::object::path_progression::flight_distance_to_goal(pos, waypoints)
    }

    pub(super) fn is_allied_to(&self, mover: &Object, other: &Object) -> bool {
        let mover_p = mover.owner_player_id.unwrap_or(mover.team as u32);
        let other_p = other.owner_player_id.unwrap_or(other.team as u32);
        if mover_p == other_p {
            return true;
        }
        let bit = 1u16 << other_p.min(15);
        (self.grid.ally_mask_for(mover_p) & bit) != 0
    }

    /// C++ `Pathfinder::moveAllies` — idle allies occupying the new path scoot.
    pub fn allies_to_nudge_off_path(
        &self,
        mover_id: ObjectId,
        path: &[Vec3],
        objects: HostObjectRead<'_>,
    ) -> Vec<ObjectId> {
        let Some(mover) = objects.lookup(&mover_id) else {
            return Vec::new();
        };
        if path.len() < 2 {
            return Vec::new();
        }
        let mover_infantry = mover.is_kind_of(KindOf::Infantry);
        let (radius, center_in_cell) = PathfindingGrid::radius_and_center(
            mover.geometry_info().bounding_circle_radius(),
            self.grid.grid_size(),
        );
        let mut num_above = radius;
        if center_in_cell {
            num_above += 1;
        }
        let ignore = self.ignore_obstacle_id;
        // C++ moveAllies walks backwards from the goal. Resolve the last
        // matching waypoint once per actor, preserving registration order
        // within a waypoint. Each match already proves the old blocked-by-ally
        // predicate, so no preliminary scan of every object per node is needed.
        let mut last_visit = FxHashMap::default();
        let direct = (path.len() == 2).then(|| self.grid.world_to_grid(path[1]));
        if direct.is_none() {
            for (index, &wp) in path.iter().enumerate().skip(1) {
                let cell = self.grid.world_to_grid(wp);
                for x in cell.x - radius..cell.x + num_above {
                    for y in cell.y - radius..cell.y + num_above {
                        last_visit.insert(GridPos::new(x, y), index);
                    }
                }
            }
        }
        let mut matches = Vec::new();
        for obj in objects.registered_values() {
            if obj.id == mover_id || ignore == Some(obj.id) || !obj.is_alive() {
                continue;
            }
            let oc = self.grid.world_to_grid(obj.get_position());
            let index = if let Some(cell) = direct {
                if oc.x < cell.x - radius || oc.x >= cell.x + num_above
                    || oc.y < cell.y - radius || oc.y >= cell.y + num_above
                {
                    continue;
                }
                1
            } else {
                let Some(&index) = last_visit.get(&oc) else { continue };
                index
            };
            if !self.is_allied_to(mover, obj)
                || obj.is_kind_of(KindOf::Structure)
                || obj.is_kind_of(KindOf::Immobile)
                || (mover_infantry && obj.is_kind_of(KindOf::Infantry))
                || !obj.movement.path.is_empty()
                || obj.movement.velocity.length_squared() > 0.25
                || obj.status.attacking
                || obj.status.using_ability
                || obj.deploy_style.as_ref().is_some_and(|d| d.is_busy())
            {
                continue;
            }
            matches.push((index, obj.id));
        }
        matches.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
        matches.into_iter().map(|(_, id)| id).collect()
    }
}

#[cfg(test)]
mod closest_path_ignored_footprint_tests {
    use super::*;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn ignored_victim_footprint_is_a_closest_path_goal() {
        let mut system = PathfindingSystem::new(240.0, 120.0);
        let start = Vec3::new(20.0, 0.0, 50.0);
        let goal = Vec3::new(170.0, 0.0, 50.0);
        let mut mover_template = ThingTemplate::new("ContactPathMover");
        mover_template.add_kind_of(KindOf::Infantry);
        let mut mover = Object::new(mover_template, ObjectId(1), Team::USA);
        mover.set_position(start);
        mover.owner_player_id = Some(0);
        mover.locomotor_surfaces = SURFACE_GROUND;
        mover.selection_radius = 1.0;

        let mut victim_template = ThingTemplate::new("ContactPathVictim");
        victim_template.add_kind_of(KindOf::Structure);
        let mut victim = Object::new(victim_template, ObjectId(9), Team::GLA);
        victim.set_position(goal);
        victim.owner_player_id = Some(1);
        victim.selection_radius = 25.0;

        let mut objects = HostObjectStore::new();
        objects.admit(mover.id, mover);
        objects.admit(victim.id, victim);
        system.apply_structure_static_blocks(
            objects.read(),
            0.0,
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        system.grid.update_dynamic_obstacles(
            objects.read(),
            &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
        );
        system.bind_seeker_from_mover(objects.read(), Some(ObjectId(1)));
        system.apply_seeker_human_flag(objects.read());

        let goal_cell = system.grid.world_to_grid(goal);
        assert_eq!(
            system.grid.obstacle_owner(goal_cell).map(|(id, _, _)| id),
            Some(9),
            "the test goal must be inside the target's stamped footprint"
        );

        let without_ignore = system
            .find_closest_path(
                start,
                goal,
                SURFACE_GROUND,
                false,
                true,
                0.2,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
                objects.read(),
                ObjectId(1),
            )
            .expect("ordinary closest path can stop beside the target");
        assert_ne!(
            system.grid.world_to_grid(*without_ignore.last().unwrap()),
            goal_cell,
            "without ignoreObstacle, closest path must stop outside the victim"
        );

        system.set_ignore_obstacle(Some(ObjectId(9)));
        let through_victim = system
            .find_closest_path(
                start,
                goal,
                SURFACE_GROUND,
                false,
                true,
                0.2,
                &crate::game_logic::pathfinding::PathfindingGround::Flat(0.0),
                objects.read(),
                ObjectId(1),
            )
            .expect("ignoreObstacle must admit the victim's target cell");
        // C++ buildActualPath -> prependCells ends on the goal cell adjusted
        // for the mover's centering rule (AIPathfind.cpp:8954-9014), not on
        // the raw requested point.
        assert_eq!(
            through_victim
                .last()
                .map(|point| system.grid.world_to_grid(*point)),
            Some(goal_cell),
            "contact closest path must reach the registered victim cell"
        );
        assert!(through_victim.iter().any(|point| {
            system
                .grid
                .obstacle_owner(system.grid.world_to_grid(*point))
                .is_some_and(|(id, _, _)| id == 9)
        }));
    }
}
