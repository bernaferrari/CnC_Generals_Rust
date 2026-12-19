//! Shared crowd flow field: a deterministic Dijkstra cost field over a
//! bounded window of pathing cells, with per-cell travel direction,
//! clearance width, and bilinear sampling used by crowd steering and
//! formation slot assignment. Pure runtime data: no globals, no save/load
//! state, and Classic mode never builds one.

use glam::Vec2;

/// Bounded Dijkstra flow field over a rectangular cell window.
#[derive(Debug, Clone)]
pub struct FlowField {
    /// Minimum cell (inclusive) of the bounded window, in world cell space.
    pub origin_cell: (i32, i32),
    pub width: usize,
    pub height: usize,
    pub cell_size: f32,
    pub goal_cell: (i32, i32),
    /// Dijkstra cost in tenths of a cell (orthogonal step 10, diagonal 14).
    /// `u32::MAX` for blocked/unreachable cells.
    pub integration: Vec<u32>,
    /// Unit XZ direction down the integration gradient; zero at goal/blocked.
    pub directions: Vec<[f32; 2]>,
    /// Chebyshev distance to the nearest blocked cell, capped at 4
    /// (0 = blocked). 1 identifies single-file chokepoints.
    pub clearance: Vec<u8>,
    /// World-space origin of the host grid: world cell coordinates are
    /// `(world - world_origin) / cell_size`. Required because host grids
    /// are centered on the map, not anchored at (0, 0).
    pub world_origin: Vec2,
}

const MAX_WINDOW: usize = 160;

impl FlowField {
    fn index(&self, cx: i32, cy: i32) -> Option<usize> {
        let lx = cx - self.origin_cell.0;
        let ly = cy - self.origin_cell.1;
        if lx < 0 || ly < 0 || lx >= self.width as i32 || ly >= self.height as i32 {
            return None;
        }
        Some(ly as usize * self.width + lx as usize)
    }

    /// Cell-space window membership check (cache coverage test).
    pub fn contains_cell(&self, cx: i32, cy: i32) -> bool {
        self.index(cx, cy).is_some()
    }

    /// Build a field over `[min_cell, max_cell]` (inclusive) toward
    /// `goal_cell`. `is_passable` receives world cell coordinates.
    pub fn build(
        goal_cell: (i32, i32),
        min_cell: (i32, i32),
        max_cell: (i32, i32),
        cell_size: f32,
        world_origin: Vec2,
        is_passable: impl Fn(i32, i32) -> bool,
    ) -> Self {
        let width = ((max_cell.0 - min_cell.0 + 1).max(1) as usize).min(MAX_WINDOW);
        let height = ((max_cell.1 - min_cell.1 + 1).max(1) as usize).min(MAX_WINDOW);
        let mut field = Self {
            origin_cell: min_cell,
            width,
            height,
            cell_size,
            goal_cell,
            integration: vec![u32::MAX; width * height],
            directions: vec![[0.0; 2]; width * height],
            clearance: vec![0; width * height],
            world_origin,
        };

        let (ocx, ocy, w32, h32) = (min_cell.0, min_cell.1, width as i32, height as i32);
        let in_window = move |cx: i32, cy: i32| {
            cx - ocx >= 0 && cy - ocy >= 0 && cx - ocx < w32 && cy - ocy < h32
        };
        let passable = |cx: i32, cy: i32| -> bool {
            in_window(cx, cy) && is_passable(cx, cy)
        };

        // Snap a blocked goal to the nearest passable cell in expanding rings.
        let mut goal = goal_cell;
        if !passable(goal.0, goal.1) {
            let mut found = None;
            'rings: for radius in 1..=6i32 {
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        if dx.abs().max(dy.abs()) != radius {
                            continue;
                        }
                        let (cx, cy) = (goal_cell.0 + dx, goal_cell.1 + dy);
                        if passable(cx, cy) {
                            found = Some((cx, cy));
                            break 'rings;
                        }
                    }
                }
            }
            if let Some(snapped) = found {
                goal = snapped;
            }
        }
        field.goal_cell = goal;

        // Deterministic 8-connected Dijkstra from the goal. Orthogonal cost
        // 10, diagonal 14, no diagonal corner cutting past blocked cardinals.
        let goal_index = match field.index(goal.0, goal.1) {
            Some(index) if passable(goal.0, goal.1) => index,
            _ => return field,
        };
        field.integration[goal_index] = 0;
        let mut heap = std::collections::BinaryHeap::new();
        heap.push(std::cmp::Reverse((0u32, goal.0, goal.1)));
        const STEPS: [(i32, i32, u32); 8] = [
            (1, 0, 10),
            (-1, 0, 10),
            (0, 1, 10),
            (0, -1, 10),
            (1, 1, 14),
            (1, -1, 14),
            (-1, 1, 14),
            (-1, -1, 14),
        ];
        while let Some(std::cmp::Reverse((cost, cx, cy))) = heap.pop() {
            let Some(index) = field.index(cx, cy) else {
                continue;
            };
            if cost != field.integration[index] {
                continue;
            }
            for (dx, dy, step) in STEPS {
                let (nx, ny) = (cx + dx, cy + dy);
                if !passable(nx, ny) {
                    continue;
                }
                if dx != 0 && dy != 0
                    && (!passable(cx + dx, cy) || !passable(cx, cy + dy))
                {
                    continue;
                }
                let next = cost + step;
                let Some(nindex) = field.index(nx, ny) else {
                    continue;
                };
                if next < field.integration[nindex] {
                    field.integration[nindex] = next;
                    heap.push(std::cmp::Reverse((next, nx, ny)));
                }
            }
        }

        // Clearance: multi-source BFS from blocked/out-of-bounds cells,
        // Chebyshev distance capped at 4.
        let mut queue = std::collections::VecDeque::new();
        for ly in 0..field.height as i32 {
            for lx in 0..field.width as i32 {
                let (cx, cy) = (field.origin_cell.0 + lx, field.origin_cell.1 + ly);
                let idx = ly as usize * field.width + lx as usize;
                if !passable(cx, cy) {
                    field.clearance[idx] = 0;
                } else {
                    // Seed passable cells adjacent to blocked ones at distance 1.
                    let near_blocked = (-1..=1).any(|dy| {
                        (-1..=1).any(|dx| {
                            (dx != 0 || dy != 0) && !passable(cx + dx, cy + dy)
                        })
                    });
                    if near_blocked {
                        field.clearance[idx] = 1;
                        queue.push_back((cx, cy, 1u8));
                    } else {
                        field.clearance[idx] = u8::MAX;
                    }
                }
            }
        }
        while let Some((cx, cy, dist)) = queue.pop_front() {
            if dist >= 4 {
                continue;
            }
            for dy in -1..=1i32 {
                for dx in -1..=1i32 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let (nx, ny) = (cx + dx, cy + dy);
                    let Some(nidx) = field.index(nx, ny) else {
                        continue;
                    };
                    if field.clearance[nidx] == u8::MAX {
                        field.clearance[nidx] = dist + 1;
                        queue.push_back((nx, ny, dist + 1));
                    }
                }
            }
        }
        for c in field.clearance.iter_mut() {
            if *c == u8::MAX {
                *c = 4;
            }
        }

        // Directions: lowest-cost passable neighbor, then one smoothing pass
        // averaging with passable 4-neighbors so corners curve.
        let mut raw = vec![[0.0f32; 2]; field.width * field.height];
        for ly in 0..field.height as i32 {
            for lx in 0..field.width as i32 {
                let (cx, cy) = (field.origin_cell.0 + lx, field.origin_cell.1 + ly);
                let idx = ly as usize * field.width + lx as usize;
                let cost = field.integration[idx];
                if cost == u32::MAX || cost == 0 {
                    continue;
                }
                let mut best: Option<(u32, i32, i32)> = None;
                for (dx, dy, _) in STEPS {
                    let (nx, ny) = (cx + dx, cy + dy);
                    let Some(nidx) = field.index(nx, ny) else {
                        continue;
                    };
                    let ncost = field.integration[nidx];
                    if ncost == u32::MAX {
                        continue;
                    }
                    if dx != 0 && dy != 0 {
                        let (ax, ay) = (cx + dx, cy);
                        let (bx, by) = (cx, cy + dy);
                        let corner_open = field
                            .index(ax, ay)
                            .is_some_and(|i| field.integration[i] != u32::MAX)
                            && field
                                .index(bx, by)
                                .is_some_and(|i| field.integration[i] != u32::MAX);
                        if !corner_open {
                            continue;
                        }
                    }
                    if ncost < cost && best.is_none_or(|(b, _, _)| ncost < b) {
                        best = Some((ncost, dx, dy));
                    }
                }
                if let Some((_, dx, dy)) = best {
                    let len = ((dx * dx + dy * dy) as f32).sqrt();
                    raw[idx] = [dx as f32 / len, dy as f32 / len];
                }
            }
        }
        for ly in 0..field.height as i32 {
            for lx in 0..field.width as i32 {
                let idx = ly as usize * field.width + lx as usize;
                let base = raw[idx];
                if base == [0.0, 0.0] {
                    continue;
                }
                let (cx, cy) = (field.origin_cell.0 + lx, field.origin_cell.1 + ly);
                let mut acc = Vec2::new(base[0], base[1]);
                let mut count = 1.0f32;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let Some(nidx) = field.index(cx + dx, cy + dy) else {
                        continue;
                    };
                    let n = raw[nidx];
                    if n != [0.0, 0.0] {
                        acc += Vec2::new(n[0], n[1]);
                        count += 1.0;
                    }
                }
                let avg = acc / count;
                if avg.length_squared() > 1e-8 {
                    let unit = avg.normalize();
                    field.directions[idx] = [unit.x, unit.y];
                } else {
                    field.directions[idx] = base;
                }
            }
        }
        field
    }

    fn cell_of(&self, world_xz: Vec2) -> (f32, f32) {
        (
            (world_xz.x - self.world_origin.x) / self.cell_size - self.origin_cell.0 as f32,
            (world_xz.y - self.world_origin.y) / self.cell_size - self.origin_cell.1 as f32,
        )
    }

    pub fn contains_world(&self, world_xz: Vec2) -> bool {
        let (lx, ly) = self.cell_of(world_xz);
        lx >= 0.0 && ly >= 0.0 && lx < self.width as f32 && ly < self.height as f32
    }

    /// Bilinear direction sample across the four nearest passable cells.
    /// Blocked/zero-direction cells contribute nothing, so the result never
    /// points into a wall; returns `None` outside the window or when no
    /// usable cell contributes.
    pub fn sample_direction(&self, world_xz: Vec2) -> Option<Vec2> {
        let (lx, ly) = self.cell_of(world_xz);
        let (cx, cy) = (lx - 0.5, ly - 0.5);
        let x0 = cx.floor();
        let y0 = cy.floor();
        let fx = (cx - x0).clamp(0.0, 1.0);
        let fy = (cy - y0).clamp(0.0, 1.0);
        let mut acc = Vec2::ZERO;
        let mut weight_sum = 0.0f32;
        for (ox, oy, w) in [
            (0i32, 0i32, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            if w <= 0.0 {
                continue;
            }
            let (gx, gy) = (x0 as i32 + ox, y0 as i32 + oy);
            if gx < 0 || gy < 0 || gx >= self.width as i32 || gy >= self.height as i32 {
                continue;
            }
            let idx = gy as usize * self.width + gx as usize;
            let dir = self.directions[idx];
            if dir == [0.0, 0.0] {
                continue;
            }
            acc += Vec2::new(dir[0], dir[1]) * w;
            weight_sum += w;
        }
        if weight_sum <= 0.0 || acc.length_squared() < 1e-8 {
            return None;
        }
        Some(acc.normalize())
    }

    /// Travel distance to the goal in world units at `world_xz`.
    pub fn sample_cost_world(&self, world_xz: Vec2) -> Option<f32> {
        let (lx, ly) = self.cell_of(world_xz);
        let (gx, gy) = (lx.floor() as i32, ly.floor() as i32);
        if gx < 0 || gy < 0 || gx >= self.width as i32 || gy >= self.height as i32 {
            return None;
        }
        let idx = gy as usize * self.width + gx as usize;
        let cost = self.integration[idx];
        if cost == u32::MAX {
            return None;
        }
        Some(cost as f32 * (self.cell_size / 10.0))
    }

    /// Corridor clearance width at `world_xz` (0 outside/blocked).
    pub fn sample_clearance(&self, world_xz: Vec2) -> u8 {
        let (lx, ly) = self.cell_of(world_xz);
        let (gx, gy) = (lx.floor() as i32, ly.floor() as i32);
        if gx < 0 || gy < 0 || gx >= self.width as i32 || gy >= self.height as i32 {
            return 0;
        }
        self.clearance[gy as usize * self.width + gx as usize]
    }

    /// Blend the local flow direction (65%) with the direction at the
    /// lookahead point (35%) so units anticipate upcoming turns.
    pub fn predict_turn_direction(
        &self,
        world_xz: Vec2,
        velocity_xz: Vec2,
        lookahead_s: f32,
    ) -> Option<Vec2> {
        let here = self.sample_direction(world_xz)?;
        let ahead = world_xz + velocity_xz * lookahead_s;
        let Some(ahead_dir) = self.sample_direction(ahead) else {
            return Some(here);
        };
        let blend = here * 0.65 + ahead_dir * 0.35;
        if blend.length_squared() < 1e-8 {
            return Some(here);
        }
        Some(blend.normalize())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Open field with a rectangular wall. `blocked` lists blocked cells.
    fn field_with_walls(
        blocked: &[(i32, i32)],
        goal: (i32, i32),
        min: (i32, i32),
        max: (i32, i32),
    ) -> FlowField {
        FlowField::build(goal, min, max, 10.0, Vec2::ZERO, move |cx, cy| {
            !blocked.contains(&(cx, cy))
        })
    }

    fn world_of(cell: (i32, i32)) -> Vec2 {
        Vec2::new((cell.0 as f32 + 0.5) * 10.0, (cell.1 as f32 + 0.5) * 10.0)
    }

    #[test]
    fn open_field_costs_follow_chebyshev_geometry() {
        let f = field_with_walls(&[], (5, 5), (0, 0), (9, 9));
        // Orthogonal neighbor costs 10, diagonal 14.
        let idx = |x, y| f.index(x, y).unwrap();
        assert_eq!(f.integration[idx(5, 5)], 0);
        assert_eq!(f.integration[idx(6, 5)], 10);
        assert_eq!(f.integration[idx(6, 6)], 14);
        assert_eq!(f.integration[idx(7, 5)], 20);
    }

    #[test]
    fn flow_wraps_around_obstacle_without_corner_cutting() {
        // Vertical wall at x=4 for y in 0..=6, gap at y=7.
        let wall: Vec<(i32, i32)> = (0..=6).map(|y| (4, y)).collect();
        let f = field_with_walls(&wall, (6, 3), (0, 0), (9, 9));
        let idx = |x, y| f.index(x, y).unwrap();
        // Cell (4, 3) is blocked: unreachable.
        assert_eq!(f.integration[idx(4, 3)], u32::MAX);
        // Cell (3, 3) is across the wall from the goal: must go around the
        // gap at y=7, so its cost strictly exceeds the straight-line cost.
        let straight = 30u32; // 3 orthogonal steps if no wall
        assert!(f.integration[idx(3, 3)] > straight, "wall forces detour: {}", f.integration[idx(3, 3)]);
        // Direction at (3,3) must NOT point through the wall (+x is blocked).
        let dir = f.sample_direction(world_of((3, 3))).expect("direction");
        assert!(dir.x <= 0.5, "flow must not push straight into the wall: {dir:?}");
    }

    #[test]
    fn bilinear_sample_never_points_into_walls() {
        // Wall directly +x of probe cell (3, 5).
        let wall: Vec<(i32, i32)> = (0..=9).map(|y| (4, y)).collect();
        let f = field_with_walls(&wall, (2, 5), (0, 0), (9, 9));
        // Goal is on the open side; direction near the wall should hug -x or +-y.
        let dir = f.sample_direction(world_of((3, 5))).expect("direction");
        assert!(dir.x < 0.9, "never into the wall: {dir:?}");
    }

    #[test]
    fn clearance_identifies_gap_vs_open_field() {
        // Wall at x=10 leaving a one-cell gap at (10, 10), in a window large
        // enough that the open-field probe is far from the out-of-bounds edge
        // (out-of-bounds counts as blocked for clearance).
        let mut wall: Vec<(i32, i32)> = Vec::new();
        for y in 0..=19 {
            if y != 10 {
                wall.push((10, y));
            }
        }
        let f = field_with_walls(&wall, (5, 10), (0, 0), (19, 19));
        assert_eq!(f.sample_clearance(world_of((10, 10))), 1, "single-file gap");
        assert!(f.sample_clearance(world_of((4, 4))) >= 3, "open field: {}", f.sample_clearance(world_of((4, 4))));
    }

    #[test]
    fn turn_prediction_bends_toward_upcoming_corner() {
        // Corridor going +y that turns +x at the top: wall at x=5 except
        // passage row y=8..9 open... simpler: L-shaped open region.
        let mut blocked = Vec::new();
        for x in 0..=9 {
            for y in 0..=9 {
                let in_vertical = x == 2 && (1..=8).contains(&y);
                let in_horizontal = y == 8 && (2..=8).contains(&x);
                if !in_vertical && !in_horizontal {
                    blocked.push((x, y));
                }
            }
        }
        let f = field_with_walls(&blocked, (8, 8), (0, 0), (9, 9));
        let pos = world_of((2, 4));
        // World-units velocity: cell size is 10, so 80 u/s * 0.35 s lookahead
        // lands ~2.8 cells ahead, past the corner influence zone.
        let vel = Vec2::new(0.0, 80.0);
        let plain = f.sample_direction(pos).expect("plain");
        let predicted = f.predict_turn_direction(pos, vel, 0.35).expect("predicted");
        assert!(plain.x.abs() < 0.35, "corridor flow is mostly +y: {plain:?}");
        assert!(
            predicted.x > plain.x + 0.05,
            "lookahead bends toward the +x turn: plain={plain:?} predicted={predicted:?}"
        );
    }

    #[test]
    fn cost_world_scales_by_cell_size() {
        let f = field_with_walls(&[], (5, 5), (0, 0), (9, 9));
        let cost = f.sample_cost_world(world_of((7, 5))).expect("cost");
        assert!((cost - 20.0).abs() < 1e-3, "two orthogonal steps * 10.0: {cost}");
    }

    #[test]
    fn blocked_goal_snaps_to_nearest_passable_ring() {
        let f = field_with_walls(&[(5, 5)], (5, 5), (0, 0), (9, 9));
        assert_ne!(f.goal_cell, (5, 5), "goal snaps off the blocked cell");
        let idx = f.index(f.goal_cell.0, f.goal_cell.1).unwrap();
        assert_eq!(f.integration[idx], 0);
    }
}
