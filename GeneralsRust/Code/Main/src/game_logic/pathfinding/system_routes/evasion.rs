//! Evasion and flee routing: move-away-from-path and safe-path Dijkstra searches.
use super::*;

use super::super::movement_footprint::MovementFootprint;

use super::super::closest_cost;
use game_engine::common::fast_hash::FxHashMap;
use std::cmp::Reverse;

type Cell = (i32, i32, u8);

/// Both searches admit a cell once, at first discovery. The parent table
/// doubles as the visited set and its length supplies the FIFO tie breaker.
/// Layer transfers count toward the allocation budget but not the flee limit.
struct EvasionFrontier {
    open: BinaryHeap<Reverse<(i32, usize, Cell)>>,
    parents: FxHashMap<Cell, (Cell, bool)>,
    start: Cell,
    root_index: GridPos,
    steps: usize,
}

impl EvasionFrontier {
    fn new(start: GridPos, layer: PathfindLayerEnum, root_index: GridPos) -> Self {
        let start = (start.x, start.y, layer as u8);
        let mut frontier = Self {
            open: BinaryHeap::new(),
            parents: FxHashMap::default(),
            start,
            root_index,
            steps: 0,
        };
        frontier.push(start, start, 0, false);
        frontier
    }

    fn push(&mut self, cell: Cell, parent: Cell, cost: i32, blocked: bool) {
        self.open.push(Reverse((cost, self.parents.len(), cell)));
        let old = self.parents.insert(cell, (parent, blocked));
        debug_assert!(old.is_none());
    }

    fn position(&self, cell: Cell) -> GridPos {
        if cell == self.start {
            self.root_index
        } else {
            GridPos::new(cell.0, cell.1)
        }
    }

    fn previous(&self, cell: Cell) -> Option<(i32, i32)> {
        (cell != self.start).then(|| {
            let pos = self.position(self.parents[&cell].0);
            (pos.x, pos.y)
        })
    }

    fn expand(
        &mut self,
        grid: &PathfindingGrid,
        key: Cell,
        cost: i32,
        human: bool,
        mut step: impl FnMut(
            GridPos,
            PathfindLayerEnum,
            PathfindCellType,
            &mut bool,
        ) -> Option<(i32, bool)>,
    ) {
        let pos = self.position(key);
        let layer = PathfindLayerEnum::from_u32(key.2.into());
        // The link belongs to the physical cell even when its search index
        // is shifted for an even footprint.
        if let Some(connected) = grid.connect_layer_of(GridPos::new(key.0, key.1), layer) {
            let (actual, _) = grid.path_cell_on_layer(pos, connected);
            let next = (pos.x, pos.y, actual as u8);
            if !self.parents.contains_key(&next) {
                self.push(next, key, cost, false);
            }
        }
        let mut flags = [false; 8];
        for (i, (dx, dy)) in NEIGHBOR_STEPS.into_iter().enumerate() {
            let n = GridPos::new(pos.x + dx, pos.y + dy);
            if !grid.is_valid_pos(n) {
                continue;
            }
            let (next_layer, kind) = grid.path_cell_on_layer(n, layer);
            let next = (n.x, n.y, next_layer as u8);
            if self.parents.contains_key(&next)
                || !grid.human_extent_allows(n, human)
                || PathfindingGrid::skip_diagonal_if_squeezed(i, &flags)
            {
                continue;
            }
            // Terrain can admit a diagonal even if occupancy rejects this step.
            if let Some((delta, blocked)) = step(n, next_layer, kind, &mut flags[i]) {
                self.push(next, key, cost + delta, blocked);
                self.steps += 1;
            }
        }
    }

    fn route(&self, grid: &PathfindingGrid, mut key: Cell) -> Vec<Cell> {
        let pinched = |(x, y, l): Cell| {
            l == PathfindLayerEnum::Ground as u8 && grid.is_pinched(GridPos::new(x, y))
        };
        let parent = self.parents[&key].0;
        if pinched(key) && !pinched(parent) {
            key = parent;
        }
        let mut cells = vec![key];
        while key != self.start {
            key = self.parents[&key].0;
            cells.push(key);
        }
        cells.reverse();
        if cells.len() == 1 {
            cells[0] = (self.root_index.x, self.root_index.y, self.start.2);
        }
        cells
    }
}

/// Tunneling ends on the first ordinary, unoccupied, unpinched neighbor.
/// It belongs to the search rather than to any individual path branch.
struct MoveAway {
    frontier: EvasionFrontier,
    footprint: MovementFootprint,
    surfaces: u32,
    is_crusher: bool,
    tunneling: bool,
}

impl MoveAway {
    fn new(system: &PathfindingSystem, unit: &Object, mover: ObjectId) -> Option<Self> {
        let from = unit.get_position();
        let surfaces = unit.ground_surfaces();
        let is_crusher = unit.motion.collision.crusher_level > 0;
        let cell = system.grid.grid_size();
        let (radius, center_in_cell) =
            PathfindingGrid::radius_and_center(unit.geometry_info().bounding_circle_radius(), cell);
        // C++ uses an unshifted clipped cell pointer, but allocates its search
        // info with an index whose X coordinate is shifted by a whole cell for
        // even footprints (AIPathfind.cpp:10199-10231).
        let physical_start = system.grid.clamp_pos(system.grid.world_to_grid(from));
        if !system.grid.is_valid_pos(physical_start) {
            return None;
        }
        let mut shifted_from = from;
        if !center_in_cell {
            shifted_from.x += cell * 0.5;
            shifted_from.x += cell * 0.5;
        }
        let start_index = system
            .grid
            .clamp_pos(system.grid.world_to_grid(shifted_from));
        // The object owns its current layer; height-based layer selection is
        // for destinations and can select a deck above a ground actor.
        let requested_layer = PathfindLayerEnum::from_u32(unit.motion.pathfind_layer as u32);
        let (start_layer, _) = system
            .grid
            .path_cell_on_layer(physical_start, requested_layer);
        let root_index = if system
            .grid
            .has_retained_cell_info(physical_start, start_layer)
        {
            physical_start
        } else {
            start_index
        };
        // C++ checkForMovement inspects the full footprint before setting
        // m_isTunneling; path-through-units is a separate AI property.
        let footprint = MovementFootprint {
            mover,
            start: start_index,
            radius,
            center_in_cell,
            is_infantry: system.seeker_is_infantry,
        };
        let tunneling = !system.grid.valid_movement_position(
            physical_start,
            start_layer,
            surfaces,
            is_crusher,
            system.ignore_obstacle_id.map_or(0, |id| id.0),
        ) || footprint
            .cost(&system.grid, start_index, requested_layer)
            .is_none();
        let frontier = EvasionFrontier::new(physical_start, start_layer, root_index);
        Some(Self {
            frontier,
            footprint,
            surfaces,
            is_crusher,
            tunneling,
        })
    }

    fn expand(
        &mut self,
        system: &PathfindingSystem,
        objects: HostObjectRead<'_>,
        ground_source: &PathfindingGround<'_>,
        key: Cell,
        g: i32,
    ) {
        let grid = &system.grid;
        let cell_pos = self.frontier.position(key);
        let layer = PathfindLayerEnum::from_u32(key.2.into());
        let previous = self.frontier.previous(key);
        self.frontier.expand(
            grid,
            key,
            g,
            grid.query_is_human,
            |n, next_layer, next_type, passable| {
                if system.seeker_downhill_only {
                    // examineNeighboringCells compares terrain ground heights,
                    // including when the current cell is on another layer.
                    let from_pos = grid.grid_to_world(cell_pos, ground_source);
                    let to_pos = grid.grid_to_world(n, ground_source);
                    let from_height = ground_source.height_at(from_pos);
                    let to_height = ground_source.height_at(to_pos);
                    if from_height < to_height {
                        return None;
                    }
                }
                let normally_passable = grid.valid_movement_position(
                    n,
                    next_layer,
                    self.surfaces,
                    self.is_crusher,
                    system.ignore_obstacle_id.map_or(0, |id| id.0),
                );
                let dozer_hack = !normally_passable
                    && system.seeker_is_dozer
                    && next_type == PathfindCellType::Obstacle
                    && PathfindingSystem::dozer_obstacle_is_non_enemy(
                        grid,
                        objects,
                        system.seeker_id,
                        system.seeker_player,
                        system.seeker_team,
                        n,
                    );
                let movement_valid = normally_passable || dozer_hack;
                if !movement_valid && !self.tunneling {
                    return None;
                }
                if !dozer_hack {
                    *passable = true;
                }
                let occupancy = self.footprint.cost_and_ally_block(grid, n, layer);
                let occupied_blocked = occupancy.is_none();
                let (occupied_cost, ally_blocks) = occupancy.unwrap_or_default();
                if occupied_blocked && !self.tunneling {
                    return None;
                }
                // Pinching belongs to the actual cell, not the ground under a bridge.
                let pinched = next_layer == PathfindLayerEnum::Ground && grid.is_pinched(n);
                if movement_valid && !occupied_blocked && !pinched {
                    self.tunneling = false;
                }
                let mut step =
                    closest_cost::step(previous, (cell_pos.x, cell_pos.y), (n.x, n.y), pinched);
                // Pinching adds both the diagonal and orthogonal surcharge here.
                if pinched {
                    step += closest_cost::COST_ORTHO;
                }
                step += occupied_cost;
                step = (step + grid.tactical_cost(n, layer, system.seeker_is_infantry)).max(1);
                if self.tunneling && !movement_valid {
                    step += 100;
                }
                Some((step, !system.seeker_can_path_through_units && ally_blocks))
            },
        );
    }
}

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
        let is_crusher = unit.motion.collision.crusher_level > 0;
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
        let mut search = MoveAway::new(self, unit, mover)?;
        let radius = search.footprint.radius;
        let center_in_cell = search.footprint.center_in_cell;
        let cell = self.grid.grid_size();
        let mut box_half = radius as f32 * cell - cell / 4.0;
        if center_in_cell {
            box_half += cell / 2.0;
        }
        box_half += other_r as f32 * cell;
        if other_center {
            box_half += cell / 2.0;
        }
        let offset = cell * if center_in_cell { 0.5 } else { 0.05 };
        let overlaps = |cell_pos: GridPos| {
            let mut center = self.grid.grid_to_world(cell_pos, ground_source);
            center.x += offset;
            center.z += offset;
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
        let dest = loop {
            let Reverse((g, _, key)) = search.frontier.open.pop()?;
            let cell_pos = search.frontier.position(key);
            let layer = PathfindLayerEnum::from_u32(key.2.into());
            if cell_pos != search.footprint.start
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
                break key;
            }
            search.expand(self, objects, ground_source, key, g);
        };
        Some(self.secondary_route(
            search.frontier.route(&self.grid, dest),
            |cell| search.frontier.parents[&cell].1,
            unit.get_position(),
            search.frontier.start.2,
            center_in_cell,
            search.surfaces,
            is_crusher,
            self.seeker_player,
            self.seeker_crusher_level,
            ground_source,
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
        const MAX_CELLS: usize = 2000;
        let mut frontier = EvasionFrontier::new(start, start_layer, start);
        let mut farthest_distance_sqr = 0.0f32;
        let mut found = None;
        while let Some(Reverse((g, _, key))) = frontier.open.pop() {
            let cell = frontier.position(key);
            let layer = PathfindLayerEnum::from_u32(key.2.into());
            let world =
                self.grid
                    .adjust_coord_to_cell_on_layer(cell, center_in_cell, layer, ground_source);
            let distance = |repulsor: Vec3| {
                let dx = world.x - repulsor.x;
                let dz = world.z - repulsor.z;
                dx * dx + dz * dz
            };
            let nearest = distance(repulsor1).min(distance(repulsor2));
            let mut ok = nearest > radius_sqr || (frontier.open.is_empty() && frontier.steps > 0);
            if nearest > farthest_distance_sqr {
                farthest_distance_sqr = nearest;
                if frontier.steps > MAX_CELLS {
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
                found = Some(key);
                break;
            }
            frontier.expand(
                &self.grid,
                key,
                g,
                is_human,
                |n, next_layer, _, passable| {
                    if !self
                        .grid
                        .cell_passable_for_layer(n, next_layer, surfaces, is_crusher)
                    {
                        return None;
                    }
                    *passable = true;
                    let (occupied_cost, ally_blocks) =
                        footprint.cost_and_ally_block(&self.grid, n, layer)?;
                    let step = closest_cost::step(None, (cell.x, cell.y), (n.x, n.y), false);
                    let cost = (step
                        + occupied_cost
                        + self.grid.tactical_cost(n, layer, self.seeker_is_infantry))
                    .max(1);
                    Some((cost, !self.seeker_can_path_through_units && ally_blocks))
                },
            );
        }
        // C++ cleanOpenAndClosedLists (AIPathfind.cpp:4798) charges the
        // per-frame cell budget with the open+closed list size.
        self.note_cells_allocated(frontier.parents.len());
        Some(self.secondary_route(
            frontier.route(&self.grid, found?),
            |cell| frontier.parents[&cell].1,
            from,
            start_lid,
            center_in_cell,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            ground_source,
        ))
    }
}
