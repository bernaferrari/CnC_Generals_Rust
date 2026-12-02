// pathfind_astar.rs
// A* Pathfinding Algorithm - Faithful C++ Port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
//
// The hierarchical block path finder: coarse 10x10 block A* over zone blocks
// (C++ internal_findHierarchicalPath) plus the Pathfinder::findPath
// clearPassableFlags / corridor-marking dance.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::astar::AStarPathfinder;
use super::cell::{GridCoord, PathfindLayerEnum, SURFACE_AIR};

#[derive(Clone, Copy)]
pub(super) struct ZoneVisit {
    generation: u32,
    cost: i32,
    parent: Option<(i32, i32)>,
    closed: bool,
}

impl ZoneVisit {
    const UNSEEN: Self = Self {
        generation: 0,
        cost: 0,
        parent: None,
        closed: false,
    };

    fn blocks_candidate(&self, generation: u32, cost: i32) -> bool {
        self.generation == generation && (self.closed || cost >= self.cost)
    }
}

impl AStarPathfinder {
    /// C++ `Pathfinder::findPath` hierarchical passable dance (AIPathfind.cpp:6375-6381).
    ///
    /// `clearPassableFlags` → coarse `ZONE_BLOCK_SIZE` search (plus bridge
    /// start/end jumps) → mark corridor + start box, or `setAllPassable`.
    pub fn apply_hierarchical_zone_prune(
        &mut self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        bridge_jumps: &[(GridCoord, GridCoord)],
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
        if let Some(path) =
            self.find_hierarchical_block_path(start, goal, surfaces, is_crusher, bridge_jumps)
        {
            for c in path {
                self.set_zone_passable(c, true);
            }
            // The clipped start box touches at most three blocks on each axis.
            let (start_bx, start_by) = Self::zone_block_index(start);
            let last_bx = self.zone_blocks_wide as i32 - 1;
            let last_by = self.zone_blocks_high as i32 - 1;
            for bx in (start_bx - 1).max(0)..=(start_bx + 1).min(last_bx) {
                for by in (start_by - 1).max(0)..=(start_by + 1).min(last_by) {
                    self.set_zone_passable(
                        GridCoord::new(bx * Self::ZONE_BLOCK_SIZE, by * Self::ZONE_BLOCK_SIZE),
                        true,
                    );
                }
            }
            true
        } else {
            self.clear_zone_passable_flags();
            false
        }
    }

    #[inline]
    fn zone_block_index(coord: GridCoord) -> (i32, i32) {
        (
            coord.x.div_euclid(Self::ZONE_BLOCK_SIZE),
            coord.y.div_euclid(Self::ZONE_BLOCK_SIZE),
        )
    }

    fn collect_connect_layer_jumps(&self) -> Vec<(GridCoord, GridCoord)> {
        let mut ends = [None; PathfindLayerEnum::LAST as usize + 1];
        for &coord in &self.ground_connections {
            let Some(layer) = self.get_cell_connect_layer(coord) else {
                continue;
            };
            let (lo, hi) = ends[layer as usize].get_or_insert((coord, coord));
            // Strict comparisons retain the original x-first tie order.
            let distance = coord.x + coord.y;
            if distance < lo.x + lo.y {
                *lo = coord;
            }
            if distance > hi.x + hi.y {
                *hi = coord;
            }
        }
        ends.into_iter().flatten().filter(|(lo, hi)| lo != hi).collect()
    }

    fn zone_blocks_share_passable_edge(
        &self,
        a: (i32, i32),
        b: (i32, i32),
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        let size = Self::ZONE_BLOCK_SIZE;
        let dx = b.0 - a.0;
        let dy = b.1 - a.1;
        if dx.abs() + dy.abs() != 1 {
            return false;
        }
        let w = self.width as i32;
        let h = self.height as i32;
        if dx != 0 {
            let x0 = if dx > 0 {
                a.0 * size + size - 1
            } else {
                a.0 * size
            };
            let x1 = x0 + dx;
            let y0 = (a.1 * size).max(0);
            let y1 = ((a.1 + 1) * size).min(h);
            if x0 < 0 || x1 < 0 || x0 >= w || x1 >= w {
                return false;
            }
            for y in y0..y1 {
                if self.is_passable(GridCoord::new(x0, y), surfaces, is_crusher)
                    && self.is_passable(GridCoord::new(x1, y), surfaces, is_crusher)
                {
                    return true;
                }
            }
        } else {
            let y0 = if dy > 0 {
                a.1 * size + size - 1
            } else {
                a.1 * size
            };
            let y1 = y0 + dy;
            let x0 = (a.0 * size).max(0);
            let x1 = ((a.0 + 1) * size).min(w);
            if y0 < 0 || y1 < 0 || y0 >= h || y1 >= h {
                return false;
            }
            for x in x0..x1 {
                if self.is_passable(GridCoord::new(x, y0), surfaces, is_crusher)
                    && self.is_passable(GridCoord::new(x, y1), surfaces, is_crusher)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Coarse 10×10 block A* (C++ `internal_findHierarchicalPath`).
    fn find_hierarchical_block_path(
        &mut self,
        start: GridCoord,
        goal: GridCoord,
        surfaces: u32,
        is_crusher: bool,
        bridge_jumps: &[(GridCoord, GridCoord)],
    ) -> Option<Vec<GridCoord>> {
        let start_b = Self::zone_block_index(start);
        let goal_b = Self::zone_block_index(goal);
        if start_b == goal_b {
            return Some(vec![start, goal]);
        }
        let width = self.zone_blocks_wide;
        let height = self.zone_blocks_high;
        let slot = |(x, y): (i32, i32)| y as usize * width + x as usize;
        let in_bounds = |(x, y): (i32, i32)| (x as usize) < width && (y as usize) < height;
        let jumps: Vec<_> = self
            .collect_connect_layer_jumps()
            .into_iter()
            .chain(bridge_jumps.iter().copied())
            .map(|(a, b)| (Self::zone_block_index(a), Self::zone_block_index(b)))
            .collect();

        let mut generation = self.zone_visit_generation.wrapping_add(1);
        if generation == 0 {
            self.zone_visits.fill(ZoneVisit::UNSEEN);
            generation = 1;
        }
        self.zone_visit_generation = generation;
        self.zone_visits.resize(width * height, ZoneVisit::UNSEEN);
        self.zone_visits[slot(start_b)] = ZoneVisit {
            generation,
            ..ZoneVisit::UNSEEN
        };

        let hier_h = |b: (i32, i32)| (b.0 - goal_b.0).abs() + (b.1 - goal_b.1).abs();
        // Keep the original heap key, including its coordinate tie-break.
        let mut open = BinaryHeap::from([Reverse((hier_h(start_b), 0, start_b.0, start_b.1))]);
        while let Some(Reverse((_f, g, bx, by))) = open.pop() {
            let block = (bx, by);
            let visit = &mut self.zone_visits[slot(block)];
            if visit.closed {
                continue;
            }
            visit.closed = true;
            if block == goal_b {
                let mut cells = Vec::new();
                let mut cur = goal_b;
                loop {
                    cells.push(GridCoord::new(
                        cur.0 * Self::ZONE_BLOCK_SIZE,
                        cur.1 * Self::ZONE_BLOCK_SIZE,
                    ));
                    if cur == start_b {
                        break;
                    }
                    cur = self.zone_visits[slot(cur)].parent?;
                }
                cells.reverse();
                cells.push(start);
                cells.push(goal);
                return Some(cells);
            }

            let cost = g + 1;
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let next = (bx + dx, by + dy);
                if !in_bounds(next) {
                    continue;
                }
                let idx = slot(next);
                let neighbor = self.zone_visits[idx];
                if neighbor.blocks_candidate(generation, cost)
                    || !self.zone_blocks_share_passable_edge(block, next, surfaces, is_crusher)
                {
                    continue;
                }
                self.zone_visits[idx] = ZoneVisit {
                    generation,
                    cost,
                    parent: Some(block),
                    closed: false,
                };
                open.push(Reverse((cost + hier_h(next), cost, next.0, next.1)));
            }
            for &(near, far) in &jumps {
                let next = if near == block {
                    far
                } else if far == block {
                    near
                } else {
                    continue;
                };
                if !in_bounds(next) {
                    continue;
                }
                let neighbor = &mut self.zone_visits[slot(next)];
                if neighbor.blocks_candidate(generation, cost) {
                    continue;
                }
                *neighbor = ZoneVisit {
                    generation,
                    cost,
                    parent: Some(block),
                    closed: false,
                };
                open.push(Reverse((cost + hier_h(next), cost, next.0, next.1)));
            }
        }
        None
    }
}
