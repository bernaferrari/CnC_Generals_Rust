//! Owned `Pathfinder::findGroundPath` group request (AIPathfind.cpp:6980).
use super::*;

#[path = "group_ground_optimize.rs"]
mod optimize;
#[path = "group_ground_search.rs"]
mod search;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Cell {
    pos: GridPos,
    layer: u8,
}

impl PathfindingGrid {
    /// The hierarchical corridor is prepared by the receiving pathfinder;
    /// it is deliberately an explicit input rather than an ambient active finder.
    pub(super) fn find_group_ground_path_owned(
        &self,
        from: Vec3,
        to: Vec3,
        objects: HostObjectRead<'_>,
        passable: impl Fn(GridPos) -> bool,
        cleanup_cells: &mut usize,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<Vec<Vec3>> {
        if !from.is_finite()
            || !to.is_finite()
            || (to.x == 0.0 && to.z == 0.0)
            || self.width <= 0
            || self.height <= 0
        {
            return None;
        }
        let start_layer = self.layer_for_destination(from, ground_source) as u8;
        let (clipped_from_pos, clipped_to_pos) = pathfinder_clip::clip(self, from, to);
        // C++ worldToCell clamps after the segment clip, including when the
        // segment lies wholly outside the extent (AIPathfind.h:935-945).
        let clipped_from = self.clamp_pos(self.world_to_grid(clipped_from_pos));
        let mut goal = Cell {
            pos: self.clamp_pos(self.world_to_grid(clipped_to_pos)),
            layer: self.layer_for_destination(clipped_to_pos, ground_source) as u8,
        };
        // One formation observes one immutable grid. Reuse its corridor
        // probes through goal selection, search and line-of-sight smoothing.
        // Compare the complete layered key so eviction only costs a rescan.
        let mut memo = [None; 256];
        let mut clearance = |cell: Cell| {
            let index =
                (cell.pos.x as usize).wrapping_add((cell.pos.y as usize).wrapping_mul(37)) & 255;
            if let Some((key, value)) = memo[index]
                && key == cell
            {
                return value;
            }
            let value = self.group_clearance(cell, 6, objects);
            memo[index] = Some((cell, value));
            value
        };
        if clearance(goal) != 6 {
            let original = goal.pos;
            let mut found = None;
            'rings: for radius in 1..8 {
                for (dx, dy) in [
                    (1, 0),
                    (1, 1),
                    (0, 1),
                    (-1, 1),
                    (-1, 0),
                    (-1, -1),
                    (0, -1),
                    (1, -1),
                ] {
                    let candidate = Cell {
                        pos: GridPos::new(original.x + radius * dx, original.y + radius * dy),
                        ..goal
                    };
                    if clearance(candidate) == 6 {
                        found = Some(candidate);
                        break 'rings;
                    }
                }
            }
            goal = found?;
        }
        if !self.is_valid_pos(clipped_from) {
            return None;
        }
        goal = self.group_cell(goal.pos, goal.layer);
        let start = self.group_cell(clipped_from, start_layer);
        if !self.zones_connected(start.pos, goal.pos, SURFACE_GROUND, false) {
            return None;
        }
        let (cells, _) = search::find(
            self, start, goal, &mut clearance, &passable, cleanup_cells, usize::MAX,
        )?;
        Some(optimize::build(self, from, &cells, &mut clearance, ground_source))
    }

    /// Compare walking distances without claiming a destination, changing
    /// seeker state or spending the movement queue's cell allowance. A single
    /// infantry column can contest an objective through a narrow pass, so
    /// use one-cell clearance and keep the exact goal instead of snapping it
    /// to a spot that fits an entire formation.
    pub(in crate::game_logic) fn ground_route_distance(
        &self,
        from: Vec3,
        to: Vec3,
        ground: &PathfindingGround<'_>,
        remaining: &mut usize,
    ) -> Option<f32> {
        use glam::Vec3Swizzles as _;
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        if !from.is_finite() || !to.is_finite()
            || !self.is_valid_pos(start) || !self.is_valid_pos(goal)
            || !self.in_logical_extent(goal)
            || !self.cell_passable_for(goal, SURFACE_GROUND, false)
        {
            return None;
        }
        let layer = self.layer_for_destination(from, ground);
        let direct = from.xz().distance(to.xz());
        if layer == PathfindLayerEnum::Ground && self.ground_leg_clear(from, to, SURFACE_GROUND, false) {
            return Some(direct);
        }
        if *remaining == 0 || !self.quick_path_exists_on_layers(
            start, layer, goal, PathfindLayerEnum::Ground, SURFACE_GROUND, false,
        ) {
            return None;
        }
        let mut clearance = |cell: Cell| {
            let layer = PathfindLayerEnum::from_u32(cell.layer as u32);
            if self.resolved_cell_type(layer, cell.pos) == PathfindCellType::Clear
                && (layer != PathfindLayerEnum::Ground || (self.in_logical_extent(cell.pos) && !self.is_pinched(cell.pos)))
            {
                6
            } else {
                0
            }
        };
        let mut visited = 0;
        let result = search::find(
            self,
            self.group_cell(start, layer as u8),
            self.group_cell(goal, PathfindLayerEnum::Ground as u8),
            &mut clearance,
            &|p| self.in_logical_extent(p),
            &mut visited,
            (*remaining).min(4096),
        );
        *remaining = remaining.saturating_sub(visited);
        let (cells, _) = result?;
        let path = optimize::build(self, from, &cells, &mut clearance, ground);
        let mut distance: f32 = path.windows(2).map(|p| p[0].xz().distance(p[1].xz())).sum();
        distance += path.last()?.xz().distance(to.xz());
        Some(distance.max(direct))
    }

    #[cfg(test)]
    pub(super) fn group_ground_raw_trace(
        &self,
        start: GridPos,
        goal: GridPos,
        objects: HostObjectRead<'_>,
    ) -> Option<(Vec<GridPos>, u32)> {
        let (cells, cost) = self.group_ground_layer_trace(start, goal, objects)?;
        Some((cells.into_iter().map(|(pos, _)| pos).collect(), cost))
    }

    #[cfg(test)]
    pub(super) fn group_ground_layer_trace(
        &self,
        start: GridPos,
        goal: GridPos,
        objects: HostObjectRead<'_>,
    ) -> Option<(Vec<(GridPos, u8)>, u32)> {
        let (cells, cost) = search::find(
            self,
            Cell {
                pos: start,
                layer: PathfindLayerEnum::Ground as u8,
            },
            Cell {
                pos: goal,
                layer: PathfindLayerEnum::Ground as u8,
            },
            &mut |cell| self.group_clearance(cell, 6, objects),
            &|_| true,
            &mut 0,
            usize::MAX,
        )?;
        Some((cells.into_iter().map(|c| (c.pos, c.layer)).collect(), cost))
    }

    fn group_cell(&self, pos: GridPos, layer: u8) -> Cell {
        let layer = if layer > PathfindLayerEnum::Ground as u8
            && self
                .layer_cell_type(layer, pos)
                .is_some_and(|ty| ty != PathfindCellType::Impassable)
        {
            layer
        } else {
            PathfindLayerEnum::Ground as u8
        };
        Cell { pos, layer }
    }

    fn group_clearance(&self, cell: Cell, diameter: i32, objects: HostObjectRead<'_>) -> i32 {
        let radius = diameter / 2;
        let above = if radius == 0 { 1 } else { radius };
        let mut clear = true;
        for x in cell.pos.x - radius..cell.pos.x + above {
            for y in cell.pos.y - radius..cell.pos.y + above {
                if radius > 1
                    && (x == cell.pos.x - radius || x == cell.pos.x + above - 1)
                    && (y == cell.pos.y - radius || y == cell.pos.y + above - 1)
                {
                    continue;
                }
                let p = GridPos::new(x, y);
                if !self.is_valid_pos(p) {
                    return 0;
                }
                let actual = self.group_cell(p, cell.layer);
                let layer = PathfindLayerEnum::from_u32(actual.layer as u32);
                if self.resolved_cell_type(layer, p) != PathfindCellType::Clear {
                    clear = false;
                }
                let occ = self.occupancy_bits(p, layer);
                // Original single posUnit lookup, not aggregate player/crush masks.
                if diameter >= 2
                    && occ.pos_unit != 0
                    && !occ.pos_moving
                    && objects
                        .lookup(&ObjectId(occ.pos_unit))
                        .is_some_and(|o| o.motion.collision.crushable_level > 0)
                {
                    clear = false;
                }
                if !clear {
                    break;
                }
            }
        }
        if clear {
            if radius == 0 { 1 } else { 2 * radius }
        } else if diameter < 2 {
            0
        } else {
            self.group_clearance(cell, diameter - 2, objects)
        }
    }
}

/// Original line iterator includes the intermediate orthogonal cell at every
/// numerator crossing, including the final crossing (AIPathfind.cpp:9097).
pub(crate) fn line_cells(start: GridPos, end: GridPos) -> impl Iterator<Item = GridPos> {
    let dx = (end.x - start.x).abs();
    let dy = (end.y - start.y).abs();
    let sx = if end.x >= start.x { 1 } else { -1 };
    let sy = if end.y >= start.y { 1 } else { -1 };
    let (x1, y1, x2, y2, den, add) = if dx >= dy {
        (0, sy, sx, 0, dx, dy)
    } else {
        (sx, 0, 0, sy, dy, dx)
    };
    let mut num = den / 2;
    let mut p = start;
    (0..=den).flat_map(move |_| {
        let first = p;
        num += add;
        let extra = (num >= den).then(|| {
            num -= den;
            p.x += x1;
            p.y += y1;
            p
        });
        p.x += x2;
        p.y += y2;
        std::iter::once(first).chain(extra)
    })
}
