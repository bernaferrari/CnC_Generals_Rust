//! Resolve legal endpoints before allocating a search or warming the footprint cache.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct RouteRequest {
    pub(super) from_pos: Vec3,
    pub(super) surfaces: u32,
    pub(super) is_crusher: bool,
    pub(super) crusher_level: u8,
    pub(super) start_layer: PathfindLayerEnum,
    pub(super) dest_layer: PathfindLayerEnum,
}

pub(super) enum Admission {
    Arrived(PathRoute),
    Search(Endpoints),
}

pub(super) struct Endpoints {
    pub(super) start: GridPos,
    pub(super) goal: GridPos,
    pub(super) both_ground: bool,
    pub(super) start_obstacle: bool,
    pub(super) ignore_id: Option<u32>,
    pub(super) ignored_goal: bool,
}

impl PathfindingSystem {
    pub(super) fn admit_route(
        &mut self,
        request: RouteRequest,
        start: GridPos,
        goal: GridPos,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<Admission> {
        let RouteRequest {
            from_pos,
            surfaces,
            is_crusher,
            crusher_level,
            start_layer,
            dest_layer,
        } = request;
        let start_seed = self.grid.clamp_pos(start);
        let goal_seed = self.grid.clamp_pos(goal);
        let start_world = self
            .grid
            .grid_to_world_on_layer(start_seed, start_layer, ground_source);
        self.grid.query_from = Some(start_world);
        self.grid.query_orig_dest = Some(start_world);
        // The C++ search seeds the actual start even outside the logical
        // extent. Relocating it would skip the restricted neighbor admission.
        let outside_human_start = self.seeker_is_human && !self.grid.in_logical_extent(start_seed);
        let start = if outside_human_start {
            start_seed
        } else {
            self.grid
                .adjust_destination_on_layer(
                    start_seed,
                    surfaces,
                    is_crusher,
                    64,
                    self.seeker_player,
                    crusher_level,
                    start_layer,
                    ground_source,
                )
                .unwrap_or(start_seed)
        };
        if start != start_seed {
            self.grid.query_from = Some(self.grid.grid_to_world_on_layer(
                start,
                start_layer,
                ground_source,
            ));
        }
        self.grid.query_orig_dest = Some(self.grid.grid_to_world_on_layer(
            goal_seed,
            dest_layer,
            ground_source,
        ));
        let ignore_id = self.ignore_obstacle_id.map(|id| id.0).filter(|id| *id != 0);
        let ignore_covers = |grid: &PathfindingGrid, pos: GridPos| {
            ignore_id.is_some_and(|id| {
                grid.bit_index(pos).is_some_and(|idx| {
                    grid.cell_type_at_index(idx) == PathfindCellType::Obstacle
                        && grid.occ_obstacle_id[idx] == id
                })
            })
        };
        let goal_is_ignored = ignore_covers(&self.grid, goal_seed);
        let mut goal = if !self.adjust_goal
            || goal_is_ignored
            || (outside_human_start && goal_seed == start_seed)
        {
            goal_seed
        } else {
            self.grid
                .adjust_destination_on_layer(
                    goal_seed,
                    surfaces,
                    is_crusher,
                    400,
                    self.seeker_player,
                    crusher_level,
                    dest_layer,
                    ground_source,
                )
                .filter(|c| {
                    !matches!(
                        self.grid.resolved_cell_type(dest_layer, *c),
                        PathfindCellType::Impassable
                            | PathfindCellType::Obstacle
                            | PathfindCellType::BridgeImpassable
                    )
                })
                .unwrap_or(goal_seed)
        };
        self.grid.query_from = None;
        self.grid.query_orig_dest = None;
        let start_obstacle =
            self.grid.resolved_cell_type(start_layer, start) == PathfindCellType::Obstacle;
        // C++ internalFindPath bails before seeding when the goal fails
        // validMovementPosition (AIPathfind.cpp:6561-6568) — a wall click
        // must fail closed, never fall back to closest on the far side.
        let ignored_start = ignore_covers(&self.grid, start);
        let mut ignored_goal = ignore_covers(&self.grid, goal);
        if !ignored_goal
            && matches!(
                self.grid.resolved_cell_type(dest_layer, goal),
                PathfindCellType::Impassable
                    | PathfindCellType::Obstacle
                    | PathfindCellType::BridgeImpassable
            )
            && self.grid.cell_type(goal) == PathfindCellType::Impassable
        {
            return None;
        }
        // C++ ignoreObstacle / tunneling uses terrain zones (AIPathfind.cpp:6544-6550).
        if (surfaces & SURFACE_AIR) == 0 {
            let ignore_or_tunnel = start_obstacle || ignored_start || ignored_goal;
            if !ignore_or_tunnel
                && !self.grid.quick_path_exists_on_layers(
                    start,
                    start_layer,
                    goal,
                    dest_layer,
                    surfaces,
                    is_crusher,
                )
            {
                return None;
            }
        }
        if self
            .grid
            .has_allied_goal_on(goal, self.seeker_player, dest_layer)
        {
            if let Some(adj) = self.grid.adjust_destination_on_layer(
                goal,
                surfaces,
                is_crusher,
                64,
                self.seeker_player,
                crusher_level,
                dest_layer,
                ground_source,
            ) {
                if !self
                    .grid
                    .has_allied_goal_on(adj, self.seeker_player, dest_layer)
                {
                    goal = adj;
                    ignored_goal = ignore_covers(&self.grid, goal);
                }
            }
        }
        let start_passable =
            self.grid
                .cell_passable_for_layer(start, start_layer, surfaces, is_crusher);
        let goal_passable = self
            .grid
            .cell_passable_for_layer(goal, dest_layer, surfaces, is_crusher);
        if !start_passable || !goal_passable {
            // Still try — crusher fences / air / tunneling / ignoreObstacle may pass.
            if start_layer == PathfindLayerEnum::Ground
                && self.grid.is_static_blocked(start)
                && !self.grid.is_obstacle_fence(start)
                && !start_obstacle
                && !ignored_start
            {
                return None;
            }
        }
        if start == goal {
            let cell_pos = self.grid.adjust_coord_to_cell_on_layer(
                start,
                self.seeker_center_in_cell,
                start_layer,
                ground_source,
            );
            if from_pos.x == cell_pos.x && from_pos.z == cell_pos.z {
                return Some(Admission::Arrived(PathRoute::from_layered(
                    vec![cell_pos],
                    vec![start_layer as u8],
                )));
            }
            return Some(Admission::Arrived(PathRoute::from_layered(
                vec![from_pos, cell_pos],
                vec![start_layer as u8, start_layer as u8],
            )));
        }
        // Mirror `AStarPathfinder`'s entry passability rejection before building
        // `ignored_obstacle_cells()`, running hierarchical pruning, or zeroing
        // footprint cache state. Elevated ignored obstacles still defer to A*.
        let start_resolved_layer = self.grid.path_cell_on_layer(start, start_layer).0;
        let goal_resolved_layer = self.grid.path_cell_on_layer(goal, dest_layer).0;
        if !goal_passable
            && !ignored_goal
            && !(ignore_id.is_some() && goal_resolved_layer != PathfindLayerEnum::Ground)
        {
            return None;
        }
        if !start_obstacle
            && !start_passable
            && !ignored_start
            && !(ignore_id.is_some() && start_resolved_layer != PathfindLayerEnum::Ground)
        {
            return None;
        }
        let both_ground = start_resolved_layer == PathfindLayerEnum::Ground
            && goal_resolved_layer == PathfindLayerEnum::Ground;
        Some(Admission::Search(Endpoints {
            start,
            goal,
            both_ground,
            start_obstacle,
            ignore_id,
            ignored_goal,
        }))
    }

    pub(super) fn route_from_search(
        &self,
        request: RouteRequest,
        cells: &[generals_sim::pathfinding::SearchPathNode],
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        let RouteRequest {
            from_pos,
            surfaces,
            is_crusher,
            crusher_level,
            start_layer,
            ..
        } = request;
        // C++ prependCells walks goal-to-start, collapses same-cell layer
        // transitions, and pins the non-cliff side of each cliff boundary.
        let mut world = Vec::with_capacity(cells.len() + 1);
        let mut layers = Vec::with_capacity(cells.len() + 1);
        let mut flags: Vec<bool> = Vec::with_capacity(cells.len() + 1);
        let mut previous: Option<&generals_sim::pathfinding::SearchPathNode> = None;
        let mut blocked = false;
        for cell in cells.iter().skip(1).rev() {
            if let Some(prev) = previous {
                if cell.coord == prev.coord {
                    let layer = if cell.layer == PathfindLayerEnum::Ground {
                        prev.layer
                    } else {
                        cell.layer
                    };
                    *layers.last_mut().expect("transition has a preceding node") = layer as u8;
                    continue;
                }
                if cell.is_cliff && !prev.is_cliff {
                    *flags
                        .last_mut()
                        .expect("cliff boundary has a preceding node") = false;
                }
            }
            let can_optimize = !(!cell.is_cliff && previous.is_some_and(|prev| prev.is_cliff));
            world.push(self.grid.adjust_coord_to_cell_on_layer(
                GridPos::new(cell.coord.x, cell.coord.y),
                self.seeker_center_in_cell,
                cell.layer,
                ground_source,
            ));
            layers.push(cell.layer as u8);
            flags.push(can_optimize);
            blocked |= cell.blocked_by_ally;
            previous = Some(cell);
        }
        if world
            .last()
            .is_none_or(|first| first.x != from_pos.x || first.z != from_pos.z)
        {
            world.push(from_pos);
            layers.push(start_layer as u8);
            flags.push(false);
        }
        world.reverse();
        layers.reverse();
        flags.reverse();
        let mut route = self.grid.optimize_path_with_flags(
            &world,
            &layers,
            &flags,
            surfaces,
            is_crusher,
            self.seeker_player,
            crusher_level,
            ground_source,
        );
        route.blocked_by_ally = blocked;
        route
    }
}
