//! Evasion and flee routing: move-away-from-path and safe-path Dijkstra searches.
use super::*;

use super::super::movement_footprint::MovementFootprint;

impl PathfindingSystem {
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
        let surfaces = if unit.motion.locomotor.locomotor_surfaces != 0 {
            unit.motion.locomotor.locomotor_surfaces
        } else {
            SURFACE_GROUND
        };
        let is_crusher = unit.motion.collision.crusher_level > 0;
        let seeker_player = unit.owner_player_id.or(Some(unit.team as u32));
        let crusher_level = unit.motion.collision.crusher_level;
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
        let requested_layer = PathfindLayerEnum::from_u32(unit.motion.pathfind_layer as u32);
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
                step = (step + self.grid.tactical_cost(n, layer, self.seeker_is_infantry)).max(1);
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
        let requested_layer = PathfindLayerEnum::from_u32(unit.motion.pathfind_layer as u32);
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
                let ng = g
                    + (step
                        + occupied_cost
                        + self.grid.tactical_cost(nc, layer, self.seeker_is_infantry))
                    .max(1);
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
}
