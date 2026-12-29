//! Line-of-sight passability, path tightening, limited A* cost, and layered path optimization.
use super::*;

impl GridPos {
    /// Thin Bresenham walk, including both ends. The A* seed walk uses
    /// visit_cell_line instead because it must also visit diagonal corners.
    pub(in super::super) fn line_to(self, end: Self) -> impl Iterator<Item = Self> {
        let dx = (end.x - self.x).abs();
        let dy = -(end.y - self.y).abs();
        let sx = (end.x - self.x).signum();
        let sy = (end.y - self.y).signum();
        let mut error = dx + dy;
        std::iter::successors(Some(self), move |&cell| {
            if cell == end {
                return None;
            }
            let mut next = cell;
            let doubled = 2 * error;
            if doubled >= dy {
                error += dy;
                next.x += sx;
            }
            if doubled <= dx {
                error += dx;
                next.y += sy;
            }
            Some(next)
        })
    }
}

impl PathfindingGrid {
    pub(in super::super) fn occupancy_blocks_line_on(&self, pos: GridPos, layer: PathfindLayerEnum) -> bool {
        self.patch_occupant_blocks(pos, layer, false, self.query_seeker_infantry)
    }

    pub(in super::super) fn line_cell_ok_on(
        &self,
        cell: GridPos,
        travel: Traversal,
        allow_pinched: bool,
        layer: PathfindLayerEnum,
    ) -> bool {
        let Traversal {
            surfaces,
            is_crusher,
        } = travel;
        if !self.is_valid_pos(cell) {
            return false;
        }
        if !allow_pinched && self.is_pinched(cell) {
            return false;
        }
        if self.occupancy_blocks_line_on(cell, layer) {
            return false;
        }
        if !self.diameter_allows(is_crusher, cell) {
            return false;
        }

        self.cell_passable_for_layer(cell, layer, surfaces, is_crusher)
    }

    /// C++ `isLinePassable` on the **anchor node's layer** (AIPathfind.cpp:501-502).
    pub(in super::super) fn line_passable_on_layer(
        &self,
        from: GridPos,
        to: GridPos,
        travel: Traversal,
        allow_pinched: bool,
        layer: PathfindLayerEnum,
    ) -> bool {
        if from == to {
            return true;
        }
        // C++ iterateCellsAlongLine returns success immediately on a null cell.
        if !self.is_valid_pos(from) {
            return true;
        }
        let clear = |cell| self.line_cell_ok_on(cell, travel, allow_pinched, layer);
        if !clear(from) {
            return false;
        }
        let mut passable = true;
        generals_sim::pathfinding::visit_cell_line(
            (from.x, from.y), (to.x, to.y),
            |_, next| {
                let cell = GridPos::new(next.0, next.1);
                if !self.is_valid_pos(cell) {
                    return false;
                }
                passable = clear(cell);
                passable
            },
        );
        passable
    }

    /// C++ `Pathfinder::tightenPath` (AIPathfind.cpp:8414-8421).
    /// Walk Bresenham from `from` toward `to`; advance `from` to the last
    /// cell that still passes `destination_cell_ok`.
    pub fn tighten_path(
        &self,
        from: &mut Vec3,
        to: Vec3,
        destination: DestinationRules,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) {
        for cell in self.world_to_grid(*from).line_to(self.world_to_grid(to)) {
            let point = self.grid_to_world(cell, ground_source);
            if self.layer_for_destination(point, ground_source) != layer
                || !self.destination_cell_ok(cell, destination, layer, ground_source)
            {
                break;
            }
            *from = point;
        }
    }

    /// C++ `Pathfinder::checkPathCost` (AIPathfind.cpp:8338+).
    /// Limited A*; returns `0x7fff0000` when no path.
    pub fn check_path_cost(&self, surfaces: u32, is_crusher: bool, from: Vec3, to: Vec3) -> f32 {
        const MAX_COST: f32 = 0x7fff_0000u32 as f32;
        const MAX_CELL_COUNT: i32 = 500;
        const COST_ORTHO: i32 = 10;
        const COST_DIAG: i32 = 14;
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        if !self.is_valid_pos(start) || !self.is_valid_pos(goal) {
            return MAX_COST;
        }
        if !self.cell_passable_for(start, surfaces, is_crusher)
            && !(self.is_obstacle_fence(start) && is_crusher)
        {
            return MAX_COST;
        }
        if start == goal {
            return 0.0;
        }
        // C++ AIPathfind.cpp:1654-1676 costToGoal: 10*max(dx,dy) + 5*min(dx,dy).
        let heuristic = |c: GridPos| -> i32 {
            let dx = (goal.x - c.x).abs();
            let dy = (goal.y - c.y).abs();
            let dmin = dx.min(dy);
            let dmax = dx.max(dy);
            COST_ORTHO * dmax + (COST_ORTHO * dmin) / 2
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
        // C++ AIPathfind.cpp costSoFar: cost accumulates along the path, so the
        // direction a cell was entered with affects later turn penalties. State is
        // keyed by (x, y, incoming direction index); NO_DIR marks the start cell,
        // which has no parent and therefore never pays a turn penalty.
        const NO_DIR: i32 = 8;
        let mut open = BinaryHeap::new();
        let mut g_score: HashMap<(i32, i32, i32), i32> = HashMap::new();
        let mut closed: HashSet<(i32, i32, i32)> = HashSet::new();
        let h0 = heuristic(start);
        open.push(std::cmp::Reverse((h0, 0, start.x, start.y, NO_DIR)));
        g_score.insert((start.x, start.y, NO_DIR), 0);
        let mut cell_count = 0i32;
        while let Some(std::cmp::Reverse((_f, g, cx, cy, in_dir))) = open.pop() {
            if !closed.insert((cx, cy, in_dir)) {
                continue;
            }
            if cx == goal.x && cy == goal.y {
                return g as f32;
            }
            if cell_count > MAX_CELL_COUNT {
                continue;
            }
            let parent = GridPos::new(cx, cy);
            if let Some(link) = self.change_layer_xy(parent)
                && !closed.contains(&(link.x, link.y, in_dir))
            {
                let key = (link.x, link.y, in_dir);
                if !g_score.get(&key).is_some_and(|&og| g >= og) {
                    g_score.insert(key, g);
                    let f = g + heuristic(link);
                    open.push(std::cmp::Reverse((f, g, link.x, link.y, in_dir)));
                }
            }
            let mut neighbor_flags = [false; 8];
            for (i, (dx, dy)) in deltas.iter().enumerate() {
                let nx = cx + dx;
                let ny = cy + dy;
                let nc = GridPos::new(nx, ny);
                if !self.is_valid_pos(nc) {
                    continue;
                }
                if Self::skip_diagonal_if_squeezed(i, &neighbor_flags) {
                    continue;
                }
                if !self.cell_passable_for(nc, surfaces, is_crusher)
                    && !(self.is_obstacle_fence(nc) && is_crusher)
                {
                    continue;
                }
                neighbor_flags[i] = true;
                // C++ allocateInfo returns true for an already-allocated cell,
                // and checkPathCost increments cellCount before the open/closed
                // cost comparison. Every valid neighbor therefore consumes the
                // 500-cell budget, including already-visited and non-improving
                // states (AIPathfind.cpp:8573-8589, 1261-1268).
                cell_count += 1;
                // C++ costSoFar: diagonal moves cost more; pinched cells add
                // 1*COST_DIAGONAL; direction changes add 4/8/16 by turn angle.
                let mut step = if i >= 4 { COST_DIAG } else { COST_ORTHO };
                if self.is_pinched(nc) {
                    step += COST_DIAG;
                }
                if in_dir != NO_DIR {
                    let (pdx, pdy) = deltas[in_dir as usize];
                    if pdx != *dx || pdy != *dy {
                        let dot = pdx * dx + pdy * dy;
                        step += if dot > 0 {
                            4 // 45 degree turn
                        } else if dot == 0 {
                            8 // 90 degree turn
                        } else {
                            16 // 135 degree turn
                        };
                    }
                }
                let ng = g + step;
                let key = (nx, ny, i as i32);
                if closed.contains(&key) || g_score.get(&key).is_some_and(|&og| ng >= og) {
                    continue;
                }
                g_score.insert(key, ng);
                let f = ng + heuristic(nc);
                open.push(std::cmp::Reverse((f, ng, nx, ny, i as i32)));
            }
        }
        MAX_COST
    }

    pub(in super::super) fn line_cell_ok(
        &self,
        cell: GridPos,
        line: LineProbe<'_>,
        allow_pinched: bool,
    ) -> bool {
        let LineProbe {
            surfaces,
            is_crusher,
            ignore_obstacle,
            receiver,
        } = line;
        if !self.is_valid_pos(cell) {
            return false;
        }
        // C++ validMovementPosition returns before occupancy when the cell's
        // obstacle is the ignored structure (AIPathfind.cpp:4836-4838). The
        // structure also stamps a fixed occupant; that bit must not veto the
        // dozer who is allowed to leave the footprint.
        if let Some(ignore_id) = ignore_obstacle
            && ignore_id != 0
            && self.cell_type(cell) == PathfindCellType::Obstacle
            && self.obstacle_owner(cell).map(|(id, _, _)| id) == Some(ignore_id)
        {
            return true;
        }
        let occupied_by_ignored =
            ignore_obstacle.is_some_and(|id| id != 0 && self.ground_position_unit(cell) == id);
        if !allow_pinched && self.is_pinched(cell) && !occupied_by_ignored {
            return false;
        }
        if receiver.is_some_and(|receiver| receiver.blocked_by_occupant(
            self, cell, ignore_obstacle,
            PathfindLayerEnum::from_u32(receiver.mover.motion.pathfind_layer as u32),
        ))
        {
            return false;
        }

        self.cell_passable_for(cell, surfaces, is_crusher)
    }

    pub(in super::super) fn line_passable_for_receiver(
        &self,
        from: GridPos,
        to: GridPos,
        line: LineProbe<'_>,
        allow_pinched: bool,
    ) -> bool {
        from == to
            || from
                .line_to(to)
                .all(|cell| self.line_cell_ok(cell, line, allow_pinched))
    }

    pub(in crate::game_logic) fn line_passable_for_receiver_on_layer(
        &self,
        from: GridPos,
        to: GridPos,
        line: LineProbe<'_>,
        layer: PathfindLayerEnum,
    ) -> bool {
        let LineProbe {
            surfaces,
            is_crusher,
            ignore_obstacle,
            receiver,
        } = line;
        from == to
            || from.line_to(to).all(|cell| {
                let terrain_clear = if layer == PathfindLayerEnum::Ground {
                    self.line_cell_ok(
                        cell,
                        LineProbe {
                            receiver: None,
                            ..line
                        },
                        true,
                    )
                } else {
                    self.is_valid_pos(cell)
                        && self.cell_passable_for_layer(cell, layer, surfaces, is_crusher)
                };
                terrain_clear
                    && receiver
                        .is_none_or(|r| !r.blocked_by_occupant(self, cell, ignore_obstacle, layer))
            })
    }

    /// Leftover `Pathfinder::isLinePassable` (allowPinched=true variant)
    /// (occupancy.rs:265-273): is_crusher=false, no object occupancy.
    /// `allow_pinched` mirrors C++ isLinePassable's allowPinched flag
    /// (AIUpdate.cpp:1692 passes false; the leftover direct-path probe
    /// passed true, which let a straight line cross pinched cells).
    pub(in super::super) fn leftover_is_line_passable_for_surfaces(
        &self,
        from: GridPos,
        to: GridPos,
        surfaces: u32,
        allow_pinched: bool,
    ) -> bool {
        from == to
            || from.line_to(to).all(|cell| {
                self.is_valid_pos(cell)
                    && (allow_pinched || !self.is_pinched(cell))
                    && self.cell_passable_for(cell, surfaces, false)
            })
    }

    pub fn optimize_ground_path_ex(
        &self,
        waypoints: &[Vec3],
        travel: Traversal,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec<Vec3> {
        self.optimize_ground_path_ex_layered(waypoints, &[], travel, ground_source)
            .coords()
    }

    #[cfg(test)]
    pub(in super::super) fn optimize_path_ex_layered(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        travel: Traversal,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        self.optimize_layered_impl(waypoints, path_layers, travel, ground_source, None, false)
    }

    /// C++ `Path::optimizeGroundPath`, retaining searched PathNode layers.
    pub fn optimize_ground_path_ex_layered(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        travel: Traversal,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        self.optimize_layered_impl(waypoints, path_layers, travel, ground_source, None, true)
    }

    pub(in super::super) fn optimize_path_with_flags(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        can_optimize: &[bool],
        travel: Traversal,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        self.optimize_layered_impl(
            waypoints,
            path_layers,
            travel,
            ground_source,
            Some(can_optimize),
            false,
        )
    }

    fn optimize_layered_impl(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        travel: Traversal,
        ground_source: &PathfindingGround<'_>,
        can_optimize: Option<&[bool]>,
        ground_path: bool,
    ) -> PathRoute {
        let Traversal { surfaces, .. } = travel;
        let len = waypoints.len();
        let points = waypoints.iter().enumerate().map(|(i, &position)| {
            let layer = if path_layers.len() == len {
                path_layers[i]
            } else {
                self.layer_for_destination(position, ground_source) as u8
            };
            (position, layer, can_optimize.is_some_and(|flags| flags[i]))
        });
        PathRoute::optimize_grid_route(
            points,
            ground_path.then_some(self.grid_size),
            can_optimize.is_some(),
            |anchor, far, layer, layers_uniform| {
                if self.cuts_hazard(waypoints[anchor], waypoints[far], layer) {
                    return false;
                }
                // A straight chain already walked by A* only needs the
                // solid obstacle guard. Reject bent chains before scanning.
                if layers_uniform
                    && self.collinear_cells_force_passable(waypoints, anchor, far)
                    && !self.span_crosses_solid_obstacle(waypoints, anchor, far)
                {
                    return true;
                }
                // Path::optimize (AIPathfind.cpp:507) only excuses a node that
                // stands on a cliff itself. A line over a cliff between two
                // clear nodes would lead a walker into a face he cannot climb.
                self.line_passable_on_layer(
                    self.world_to_grid(waypoints[anchor]),
                    self.world_to_grid(waypoints[far]),
                    travel,
                    false,
                    layer,
                ) && (layer != PathfindLayerEnum::Ground
                    || self.footing_along(waypoints[anchor], waypoints[far], surfaces))
            },
        )
    }

    /// C++ `Path::optimize` H/V/diag force-passable (AIPathfind.cpp:511-551).
    /// A* already walked these cells; pinched occupancy on a straight jog
    /// must not keep every cell center.
    pub(in super::super) fn collinear_cells_force_passable(
        &self,
        waypoints: &[Vec3],
        from: usize,
        to: usize,
    ) -> bool {
        if to <= from {
            return true;
        }
        let cell = self.grid_size;
        let eps = cell * 0.15;
        let bx = waypoints[to].x - waypoints[from].x;
        let bz = waypoints[to].z - waypoints[from].z;
        if (bx.abs() - cell).abs() < eps && (bz.abs() - cell).abs() < eps {
            return true;
        }
        let horiz = bx.abs() < eps;
        let vert = bz.abs() < eps;
        let diag_pos = (bx - bz).abs() < eps;
        let diag_neg = (bx + bz).abs() < eps;
        if !horiz && !vert && !diag_pos && !diag_neg {
            return false;
        }
        for i in from..to {
            let dx = waypoints[i + 1].x - waypoints[i].x;
            let dz = waypoints[i + 1].z - waypoints[i].z;
            if horiz && dx.abs() >= eps {
                return false;
            }
            if vert && dz.abs() >= eps {
                return false;
            }
            if diag_pos && (dx - dz).abs() >= eps {
                return false;
            }
            if diag_neg && (dx + dz).abs() >= eps {
                return false;
            }
        }
        true
    }

    /// C++ `groundPathPassableCallback` / `clearCellForDiameter`
    /// (AIPathfind.cpp:9602-9613, 6721-6733): the optimize LOS walk refuses
    /// any solid CELL_OBSTACLE cell in the span. Crusher fences stay exempt.
    pub(in super::super) fn span_crosses_solid_obstacle(
        &self,
        waypoints: &[Vec3],
        from: usize,
        to: usize,
    ) -> bool {
        let a = self.world_to_grid(waypoints[from]);
        let b = self.world_to_grid(waypoints[to]);
        a.line_to(b).any(|cell| {
            self.cell_type(cell) == PathfindCellType::Obstacle && !self.is_obstacle_fence(cell)
        })
    }
}

#[cfg(test)]
mod line_tests {
    use super::GridPos;

    #[test]
    fn thin_lines_include_both_ends_and_break_half_cell_ties_toward_the_destination() {
        let start = GridPos::new(2, 2);
        assert_eq!(start.line_to(start).collect::<Vec<_>>(), [start]);
        for (dx, dy) in [
            (2, 1),
            (1, 2),
            (-1, 2),
            (-2, 1),
            (-2, -1),
            (-1, -2),
            (1, -2),
            (2, -1),
        ] {
            let end = GridPos::new(2 + dx, 2 + dy);
            let middle = GridPos::new(2 + dx.signum(), 2 + dy.signum());
            assert_eq!(start.line_to(end).collect::<Vec<_>>(), [start, middle, end]);
        }
    }
}
