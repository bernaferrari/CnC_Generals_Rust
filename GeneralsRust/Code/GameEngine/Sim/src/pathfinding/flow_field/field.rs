//! Exact integer Dijkstra flow field, corner-safe direction smoothing, and turn lookahead.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use glam::Vec2;

use crate::pathfinding::cell::{COST_DIAGONAL, COST_ORTHOGONAL, GridCoord};

use super::cost_map::{CostField, GridRect};
use super::{
    IMPASSABLE_COST, NEIGHBOR_DIRS, UNREACHABLE_COST, cell_to_world_with, grid_index,
    neighbor_step_allowed, step_allowed, world_to_cell_with,
};

pub(super) const NO_PARENT: u32 = u32::MAX;

#[inline]
pub(super) fn edge_traversal_cost(is_diagonal: bool, enter_cell_cost: u16) -> u32 {
    let base = if is_diagonal {
        COST_DIAGONAL
    } else {
        COST_ORTHOGONAL
    };
    base.saturating_mul(enter_cell_cost.max(1) as u32)
}

#[inline]
fn quantize_axis(v: f32) -> i32 {
    if v > 0.25 {
        1
    } else if v < -0.25 {
        -1
    } else {
        0
    }
}

/// Upcoming bend prediction sampled ahead along a [`FlowField`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurnLookahead {
    pub current_dir: Vec2,
    pub lookahead_dir: Vec2,
    /// Dot product in `[-1.0, 1.0]` (`1.0` straight, `0.0` 90° bend, `-1.0` reversal).
    pub cos_angle: f32,
    /// Absolute turn angle in radians (`0.0..=PI`).
    pub turn_angle_rad: f32,
    /// Sign of turn (`+` CCW/left, `-` CW/right, `0` straight).
    pub turn_sign: f32,
    /// Recommended speed multiplier in `[0.35, 1.0]` to bank smoothly before corners.
    pub recommended_speed_scale: f32,
    /// True if lookahead reached a goal cell.
    pub reached_goal: bool,
}

impl Default for TurnLookahead {
    fn default() -> Self {
        Self {
            current_dir: Vec2::ZERO,
            lookahead_dir: Vec2::ZERO,
            cos_angle: 1.0,
            turn_angle_rad: 0.0,
            turn_sign: 0.0,
            recommended_speed_scale: 1.0,
            reached_goal: false,
        }
    }
}

/// Shared integer-cost integration field and smoothed direction vector field.
#[derive(Debug, Clone)]
pub struct FlowField {
    width: usize,
    height: usize,
    cell_size: f32,
    world_origin: Vec2,
    grid_revision: u64,
    goals: Vec<GridCoord>,
    integration: Vec<u32>,
    parent: Vec<u32>,
    directions: Vec<Vec2>,
    computed_bounds: Option<GridRect>,
}

impl FlowField {
    /// Builds a flow field toward a single goal cell.
    pub fn build(grid: &impl CostField, goal: GridCoord) -> Self {
        Self::build_multi_goal(grid, &[goal])
    }

    /// Builds a flow field toward one or more goal cells simultaneously.
    pub fn build_multi_goal(grid: &impl CostField, goals: &[GridCoord]) -> Self {
        let width = grid.width();
        let height = grid.height();
        let len = width.saturating_mul(height);
        let mut dedup_goals: Vec<GridCoord> = goals
            .iter()
            .copied()
            .filter(|&c| grid.is_passable(c))
            .collect();
        dedup_goals.sort();
        dedup_goals.dedup();

        let mut field = Self {
            width,
            height,
            cell_size: grid.cell_size().max(f32::EPSILON),
            world_origin: grid.world_origin(),
            grid_revision: grid.revision(),
            goals: dedup_goals,
            integration: vec![UNREACHABLE_COST; len],
            parent: vec![NO_PARENT; len],
            directions: vec![Vec2::ZERO; len],
            computed_bounds: None,
        };
        field.full_dijkstra(grid);
        field
    }

    /// Builds a flow field targeting all passable cells within `radius_cells` of `center`.
    pub fn build_radius_goal(grid: &impl CostField, center: GridCoord, radius_cells: i32) -> Self {
        let r = radius_cells.max(0);
        let r_sq = (r as i64) * (r as i64);
        let mut goals = Vec::new();
        for dy in -r..=r {
            for dx in -r..=r {
                if (dx as i64) * (dx as i64) + (dy as i64) * (dy as i64) <= r_sq {
                    let c = GridCoord::new(center.x + dx, center.y + dy);
                    if grid.is_passable(c) {
                        goals.push(c);
                    }
                }
            }
        }
        Self::build_multi_goal(grid, &goals)
    }

    pub(super) fn full_dijkstra(&mut self, grid: &impl CostField) {
        self.integration.fill(UNREACHABLE_COST);
        self.parent.fill(NO_PARENT);
        self.directions.fill(Vec2::ZERO);
        self.grid_revision = grid.revision();
        self.computed_bounds = None;

        if self.width == 0 || self.height == 0 || self.goals.is_empty() {
            return;
        }

        let mut heap: BinaryHeap<Reverse<(u32, i32, i32)>> = BinaryHeap::new();
        let mut bounds: Option<GridRect> = None;

        for &goal in &self.goals {
            if !grid.is_passable(goal) {
                continue;
            }
            let Some(gi) = self.idx(goal) else {
                continue;
            };
            if self.integration[gi] > 0 {
                self.integration[gi] = 0;
                self.parent[gi] = NO_PARENT;
                heap.push(Reverse((0, goal.y, goal.x)));
                let r = GridRect::single(goal);
                bounds = Some(bounds.map(|b| b.union(&r)).unwrap_or(r));
            }
        }

        self.relax_from_heap(grid, &mut heap, |u| {
            let r = GridRect::single(u);
            bounds = Some(bounds.map(|b| b.union(&r)).unwrap_or(r));
        });

        self.computed_bounds = bounds.and_then(|b| b.expanded_clamped(1, self.width, self.height));
        for y in 0..self.height {
            for x in 0..self.width {
                self.recompute_cell_direction(grid, GridCoord::new(x as i32, y as i32));
            }
        }
    }

    /// Runs exact integer Dijkstra expansion from `heap`, invoking `on_relax` for each improved cell.
    pub(super) fn relax_from_heap(
        &mut self,
        grid: &impl CostField,
        heap: &mut BinaryHeap<Reverse<(u32, i32, i32)>>,
        mut on_relax: impl FnMut(GridCoord),
    ) {
        while let Some(Reverse((cost_v, vy, vx))) = heap.pop() {
            let v = GridCoord::new(vx, vy);
            let Some(vi) = self.idx(v) else {
                continue;
            };
            if cost_v != self.integration[vi] {
                continue;
            }
            let v_cost = grid.traversal_cost(v);
            if v_cost == IMPASSABLE_COST {
                continue;
            }
            for &(dx, dy) in &NEIGHBOR_DIRS {
                let Some(u) = neighbor_step_allowed(grid, v, dx, dy) else {
                    continue;
                };
                let Some(ui) = self.idx(u) else {
                    continue;
                };
                let cand = cost_v.saturating_add(edge_traversal_cost(dx != 0 && dy != 0, v_cost));
                if cand < self.integration[ui] {
                    self.integration[ui] = cand;
                    self.parent[ui] = vi as u32;
                    heap.push(Reverse((cand, u.y, u.x)));
                    on_relax(u);
                }
            }
        }
    }

    pub(super) fn recompute_cell_direction(&mut self, grid: &impl CostField, coord: GridCoord) {
        let Some(idx) = self.idx(coord) else {
            return;
        };
        let my_cost = self.integration[idx];
        if my_cost == 0 || my_cost == UNREACHABLE_COST || !grid.is_passable(coord) {
            self.directions[idx] = Vec2::ZERO;
            return;
        }

        let mut best: Option<(u32, u32, i32, i32, i32, i32)> = None;
        for &(dx, dy) in &NEIGHBOR_DIRS {
            let Some(n) = neighbor_step_allowed(grid, coord, dx, dy) else {
                continue;
            };
            let Some(ni) = self.idx(n) else {
                continue;
            };
            let n_int = self.integration[ni];
            if n_int == UNREACHABLE_COST {
                continue;
            }
            let total =
                n_int.saturating_add(edge_traversal_cost(dx != 0 && dy != 0, grid.traversal_cost(n)));
            let key = (total, n_int, n.y, n.x, dx, dy);
            if best.is_none_or(|b| (key.0, key.1, key.2, key.3) < (b.0, b.1, b.2, b.3)) {
                best = Some(key);
            }
        }

        self.directions[idx] = best
            .map(|(_, _, _, _, dx, dy)| Vec2::new(dx as f32, dy as f32).normalize_or_zero())
            .unwrap_or(Vec2::ZERO);
    }

    #[inline]
    pub(super) fn idx(&self, coord: GridCoord) -> Option<usize> {
        grid_index(coord, self.width, self.height)
    }

    pub(super) fn set_grid_revision(&mut self, revision: u64) {
        self.grid_revision = revision;
    }

    pub(super) fn reset_for_grid_resize(&mut self, grid: &impl CostField) -> usize {
        self.width = grid.width();
        self.height = grid.height();
        let len = self.width.saturating_mul(self.height);
        self.integration = vec![UNREACHABLE_COST; len];
        self.parent = vec![NO_PARENT; len];
        self.directions = vec![Vec2::ZERO; len];
        self.full_dijkstra(grid);
        len
    }

    pub(super) fn buffers_mut(&mut self) -> (&[GridCoord], &mut [u32], &mut [u32]) {
        (&self.goals, &mut self.integration, &mut self.parent)
    }

    pub(super) fn expand_computed_bounds(&mut self, expanded: GridRect) {
        self.computed_bounds = self
            .computed_bounds
            .map(|b| b.union(&expanded))
            .unwrap_or(expanded)
            .expanded_clamped(0, self.width, self.height);
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    pub fn world_origin(&self) -> Vec2 {
        self.world_origin
    }

    pub fn grid_revision(&self) -> u64 {
        self.grid_revision
    }

    pub fn goals(&self) -> &[GridCoord] {
        &self.goals
    }

    /// Returns true if `rect` overlaps the active explored region of this flow field.
    pub fn overlaps_rect(&self, rect: &GridRect) -> bool {
        match self.computed_bounds {
            Some(bounds) => bounds.overlaps(rect),
            None => rect.clamp_to_grid(self.width, self.height).is_some(),
        }
    }

    /// Returns the exact integer integration cost at `coord`, or [`UNREACHABLE_COST`].
    pub fn integration_cost(&self, coord: GridCoord) -> u32 {
        self.idx(coord)
            .map(|i| self.integration[i])
            .unwrap_or(UNREACHABLE_COST)
    }

    /// Returns the discrete unit direction vector stored at `coord`.
    pub fn flow_direction(&self, coord: GridCoord) -> Vec2 {
        self.idx(coord)
            .map(|i| self.directions[i])
            .unwrap_or(Vec2::ZERO)
    }

    /// Returns true if `coord` is a goal cell of this flow field.
    pub fn is_goal_cell(&self, coord: GridCoord) -> bool {
        self.integration_cost(coord) == 0
    }

    /// Returns true if `coord` is reachable from this field's goals.
    pub fn is_reachable(&self, coord: GridCoord) -> bool {
        self.integration_cost(coord) != UNREACHABLE_COST
    }

    /// Converts a world-space point to the field's grid cell.
    pub fn world_to_cell(&self, pos: Vec2) -> GridCoord {
        world_to_cell_with(pos, self.world_origin, self.cell_size)
    }

    /// Converts a grid cell to its world-space center.
    pub fn cell_to_world(&self, coord: GridCoord) -> Vec2 {
        cell_to_world_with(coord, self.world_origin, self.cell_size)
    }

    /// Samples a corner-safe bilinearly smoothed unit direction vector at world position `pos`.
    pub fn sample_direction(&self, grid: &impl CostField, pos: Vec2) -> Vec2 {
        let cur_cell = self.world_to_cell(pos);
        if !grid.is_passable(cur_cell) {
            return Vec2::ZERO;
        }
        let cur_cost = self.integration_cost(cur_cell);
        if cur_cost == 0 || cur_cost == UNREACHABLE_COST {
            return Vec2::ZERO;
        }
        let fallback = self.flow_direction(cur_cell);

        let fx = (pos.x - self.world_origin.x) / self.cell_size - 0.5;
        let fy = (pos.y - self.world_origin.y) / self.cell_size - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = (fx - x0 as f32).clamp(0.0, 1.0);
        let ty = (fy - y0 as f32).clamp(0.0, 1.0);

        let samples = [
            (GridCoord::new(x0, y0), (1.0 - tx) * (1.0 - ty)),
            (GridCoord::new(x0 + 1, y0), tx * (1.0 - ty)),
            (GridCoord::new(x0, y0 + 1), (1.0 - tx) * ty),
            (GridCoord::new(x0 + 1, y0 + 1), tx * ty),
        ];

        let mut acc = Vec2::ZERO;
        for (cell, weight) in samples {
            if weight <= 0.0 || !step_allowed(grid, cur_cell, cell) {
                continue;
            }
            let d = self.flow_direction(cell);
            if d.length_squared() > 0.0 {
                acc += d * weight;
            }
        }

        let smoothed = acc.normalize_or_zero();
        if smoothed == Vec2::ZERO || !smoothed.is_finite() {
            return fallback;
        }

        // Guard against bilinear smoothing pushing across a blocked wall or diagonal corner.
        let sx = quantize_axis(smoothed.x);
        let sy = quantize_axis(smoothed.y);
        if (sx != 0 || sy != 0) && neighbor_step_allowed(grid, cur_cell, sx, sy).is_none() {
            return fallback;
        }
        smoothed
    }

    /// Marches ahead along the flow field from `pos` up to `lookahead_dist` to predict
    /// upcoming direction changes so squads slow and bank smoothly before corners.
    pub fn sample_lookahead_turn(
        &self,
        grid: &impl CostField,
        pos: Vec2,
        speed: f32,
        lookahead_dist: f32,
    ) -> TurnLookahead {
        let current_dir = self.sample_direction(grid, pos);
        if current_dir == Vec2::ZERO {
            return TurnLookahead {
                reached_goal: self.is_goal_cell(self.world_to_cell(pos)),
                ..TurnLookahead::default()
            };
        }

        let dist = lookahead_dist.max(0.0);
        if dist <= 1e-4 {
            return TurnLookahead {
                current_dir,
                lookahead_dir: current_dir,
                ..TurnLookahead::default()
            };
        }

        let step = (self.cell_size * 0.5).max(0.25);
        let max_steps = 64usize;
        let mut cursor = pos;
        let mut traveled = 0.0f32;
        let mut worst_cos = 1.0f32;
        let mut worst_dir = current_dir;
        let mut worst_sign = 0.0f32;
        let mut reached_goal = false;

        for _ in 0..max_steps {
            if traveled >= dist {
                break;
            }
            let advance = step.min(dist - traveled);
            let dir_here = self.sample_direction(grid, cursor);
            if dir_here == Vec2::ZERO {
                reached_goal = self.is_goal_cell(self.world_to_cell(cursor));
                break;
            }
            let next_cursor = cursor + dir_here * advance;
            let next_cell = self.world_to_cell(next_cursor);
            if !grid.is_passable(next_cell) {
                break;
            }
            cursor = next_cursor;
            traveled += advance;

            let dir_ahead = self.sample_direction(grid, cursor);
            if dir_ahead == Vec2::ZERO {
                reached_goal = self.is_goal_cell(next_cell);
                break;
            }
            let cos_a = current_dir.dot(dir_ahead).clamp(-1.0, 1.0);
            if cos_a < worst_cos {
                worst_cos = cos_a;
                worst_dir = dir_ahead;
                worst_sign = current_dir.perp_dot(dir_ahead);
            }
        }

        // Higher speeds bank slightly harder on sharp upcoming corners.
        let speed_factor = if speed > 0.0 {
            (speed / (self.cell_size * 2.0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let min_floor = 0.40 - 0.05 * speed_factor;
        let recommended_speed_scale =
            (min_floor + (1.0 - min_floor) * ((worst_cos + 1.0) * 0.5)).clamp(0.35, 1.0);

        TurnLookahead {
            current_dir,
            lookahead_dir: worst_dir,
            cos_angle: worst_cos,
            turn_angle_rad: worst_cos.acos(),
            turn_sign: worst_sign,
            recommended_speed_scale,
            reached_goal,
        }
    }
}
