//! Navigation cost grids, filtered surface/clearance views, and choke-point detection.

use std::collections::VecDeque;

use glam::Vec2;

use crate::pathfinding::astar::AStarPathfinder;
use crate::pathfinding::cell::{GridCoord, LocomotorSurfaceTypeMask, PathfindCellType};

use super::reservation::PassageSpan;
use super::{
    CLEAR_TRAVERSAL_COST, IMPASSABLE_COST, NEIGHBOR_DIRS, PassageId, cell_to_world_with,
    grid_index, world_to_cell_with,
};

/// Inclusive rectangular region of pathfinding cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GridRect {
    pub min: GridCoord,
    pub max: GridCoord,
}

#[inline]
fn grid_max_coords(width: usize, height: usize) -> Option<(i32, i32)> {
    (width > 0 && height > 0).then_some((width as i32 - 1, height as i32 - 1))
}

impl GridRect {
    /// Creates an inclusive rectangle, normalizing inverted min/max corners.
    pub fn new(a: GridCoord, b: GridCoord) -> Self {
        Self {
            min: GridCoord::new(a.x.min(b.x), a.y.min(b.y)),
            max: GridCoord::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// Creates a single-cell rectangle.
    pub fn single(cell: GridCoord) -> Self {
        Self {
            min: cell,
            max: cell,
        }
    }

    /// Returns true if `self` and `other` share at least one cell.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.min.x <= other.max.x
            && self.max.x >= other.min.x
            && self.min.y <= other.max.y
            && self.max.y >= other.min.y
    }

    /// Returns the smallest rectangle containing both `self` and `other`.
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: GridCoord::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: GridCoord::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    /// Expands this rectangle by `margin` cells on every side, clamped to grid bounds.
    pub fn expanded_clamped(&self, margin: i32, width: usize, height: usize) -> Option<Self> {
        let (max_x, max_y) = grid_max_coords(width, height)?;
        let min_x = self.min.x.saturating_sub(margin).clamp(0, max_x);
        let min_y = self.min.y.saturating_sub(margin).clamp(0, max_y);
        let hi_x = self.max.x.saturating_add(margin).clamp(0, max_x);
        let hi_y = self.max.y.saturating_add(margin).clamp(0, max_y);
        (min_x <= hi_x && min_y <= hi_y).then_some(Self {
            min: GridCoord::new(min_x, min_y),
            max: GridCoord::new(hi_x, hi_y),
        })
    }

    /// Clamps this rectangle to `[0..width, 0..height)`, returning `None` if empty.
    pub fn clamp_to_grid(&self, width: usize, height: usize) -> Option<Self> {
        let (max_x, max_y) = grid_max_coords(width, height)?;
        if self.max.x < 0 || self.max.y < 0 || self.min.x > max_x || self.min.y > max_y {
            return None;
        }
        Some(Self {
            min: GridCoord::new(self.min.x.clamp(0, max_x), self.min.y.clamp(0, max_y)),
            max: GridCoord::new(self.max.x.clamp(0, max_x), self.max.y.clamp(0, max_y)),
        })
    }

    /// Number of cells covered by this inclusive rectangle.
    pub fn area(&self) -> usize {
        if self.max.x < self.min.x || self.max.y < self.min.y {
            return 0;
        }
        let w = (self.max.x - self.min.x + 1) as usize;
        let h = (self.max.y - self.min.y + 1) as usize;
        w.saturating_mul(h)
    }

    /// Returns true if `coord` lies inside this inclusive rectangle.
    pub fn contains(&self, coord: GridCoord) -> bool {
        coord.x >= self.min.x
            && coord.x <= self.max.x
            && coord.y >= self.min.y
            && coord.y <= self.max.y
    }
}

/// Decoupled read-only view of a navigation cost grid.
pub trait CostField {
    fn width(&self) -> usize;
    fn height(&self) -> usize;
    fn cell_size(&self) -> f32;
    fn world_origin(&self) -> Vec2;
    fn revision(&self) -> u64;
    /// Per-cell traversal weight where [`IMPASSABLE_COST`] (`u16::MAX`) blocks movement.
    fn traversal_cost(&self, coord: GridCoord) -> u16;

    /// Returns true when `coord` lies within `[0..width, 0..height)`.
    fn in_bounds(&self, coord: GridCoord) -> bool {
        grid_index(coord, self.width(), self.height()).is_some()
    }

    /// Returns true when `coord` is in bounds and passable.
    fn is_passable(&self, coord: GridCoord) -> bool {
        self.in_bounds(coord) && self.traversal_cost(coord) != IMPASSABLE_COST
    }

    /// Converts a world-space 2D coordinate to the containing grid cell.
    fn world_to_cell(&self, pos: Vec2) -> GridCoord {
        world_to_cell_with(pos, self.world_origin(), self.cell_size())
    }

    /// Converts a grid cell coordinate to its world-space center.
    fn cell_to_world(&self, coord: GridCoord) -> Vec2 {
        cell_to_world_with(coord, self.world_origin(), self.cell_size())
    }
}

#[inline]
fn is_blocked_cell_type(cell_type: PathfindCellType) -> bool {
    matches!(
        cell_type,
        PathfindCellType::Obstacle | PathfindCellType::Impassable | PathfindCellType::BridgeImpassable
    )
}

/// Concrete, instance-owned walkability and traversal cost map.
#[derive(Debug, Clone)]
pub struct WalkabilityMap {
    width: usize,
    height: usize,
    cell_size: f32,
    world_origin: Vec2,
    revision: u64,
    costs: Vec<u16>,
    cell_types: Vec<PathfindCellType>,
    choke_tags: Vec<PassageId>,
}

impl WalkabilityMap {
    /// Creates a clear walkability map initialized with [`CLEAR_TRAVERSAL_COST`].
    pub fn new(width: usize, height: usize, cell_size: f32, world_origin: Vec2) -> Self {
        let len = width.saturating_mul(height);
        Self {
            width,
            height,
            cell_size: cell_size.max(f32::EPSILON),
            world_origin,
            revision: 0,
            costs: vec![CLEAR_TRAVERSAL_COST; len],
            cell_types: vec![PathfindCellType::Clear; len],
            choke_tags: vec![0; len],
        }
    }

    /// Builds a walkability map snapshot from an existing [`AStarPathfinder`].
    pub fn from_pathfinder(
        pathfinder: &AStarPathfinder,
        surface_mask: LocomotorSurfaceTypeMask,
        is_crusher: bool,
        cell_size: f32,
        world_origin: Vec2,
        revision: u64,
    ) -> Self {
        let width = pathfinder.width();
        let height = pathfinder.height();
        let mut map = Self::new(width, height, cell_size, world_origin);
        map.revision = revision;
        for y in 0..height {
            for x in 0..width {
                let coord = GridCoord::new(x as i32, y as i32);
                let idx = y * width + x;
                if pathfinder.is_passable(coord, surface_mask, is_crusher) {
                    map.costs[idx] = CLEAR_TRAVERSAL_COST;
                    map.cell_types[idx] = PathfindCellType::Clear;
                } else {
                    map.costs[idx] = IMPASSABLE_COST;
                    map.cell_types[idx] = PathfindCellType::Impassable;
                }
            }
        }
        map
    }

    #[inline]
    fn idx(&self, coord: GridCoord) -> Option<usize> {
        grid_index(coord, self.width, self.height)
    }

    /// Advances the map revision by 1 and returns the new revision.
    pub fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.wrapping_add(1);
        self.revision
    }

    /// Sets a cell's traversal cost. Does not automatically bump revision so batched edits
    /// can emit a single [`GridRect`] invalidation with [`Self::bump_revision`].
    pub fn set_cost(&mut self, coord: GridCoord, cost: u16) -> bool {
        let Some(i) = self.idx(coord) else {
            return false;
        };
        self.costs[i] = cost;
        if cost == IMPASSABLE_COST {
            self.cell_types[i] = PathfindCellType::Obstacle;
        } else if is_blocked_cell_type(self.cell_types[i]) {
            self.cell_types[i] = PathfindCellType::Clear;
        }
        true
    }

    /// Marks a cell blocked ([`IMPASSABLE_COST`]) or clear ([`CLEAR_TRAVERSAL_COST`]).
    pub fn set_blocked(&mut self, coord: GridCoord, blocked: bool) -> bool {
        let cost = if blocked { IMPASSABLE_COST } else { CLEAR_TRAVERSAL_COST };
        self.set_cost(coord, cost)
    }

    /// Sets a cell's terrain surface type and updates impassability consistently.
    pub fn set_cell_type(&mut self, coord: GridCoord, cell_type: PathfindCellType) -> bool {
        let Some(i) = self.idx(coord) else {
            return false;
        };
        self.cell_types[i] = cell_type;
        if is_blocked_cell_type(cell_type) {
            self.costs[i] = IMPASSABLE_COST;
        } else if self.costs[i] == IMPASSABLE_COST {
            self.costs[i] = CLEAR_TRAVERSAL_COST;
        }
        true
    }

    /// Returns the terrain surface type stored for `coord`.
    pub fn cell_type(&self, coord: GridCoord) -> Option<PathfindCellType> {
        self.idx(coord).map(|i| self.cell_types[i])
    }

    /// Sets a rectangular block of cells to `cost` and bumps revision once.
    pub fn fill_rect_cost(&mut self, rect: GridRect, cost: u16) -> u64 {
        if let Some(clamped) = rect.clamp_to_grid(self.width, self.height) {
            for y in clamped.min.y..=clamped.max.y {
                for x in clamped.min.x..=clamped.max.x {
                    self.set_cost(GridCoord::new(x, y), cost);
                }
            }
        }
        self.bump_revision()
    }

    /// Assigns a choke-point / narrow-passage ID to `coord` (`0` clears the tag).
    pub fn set_choke_tag(&mut self, coord: GridCoord, passage_id: PassageId) -> bool {
        let Some(i) = self.idx(coord) else {
            return false;
        };
        self.choke_tags[i] = passage_id;
        true
    }

    /// Returns the choke-point ID assigned to `coord` (`0` means open terrain).
    pub fn choke_tag(&self, coord: GridCoord) -> PassageId {
        self.idx(coord).map(|i| self.choke_tags[i]).unwrap_or(0)
    }

    /// Returns true if `coord` is tagged as a narrow passage / choke point.
    pub fn is_choke_point(&self, coord: GridCoord) -> bool {
        self.choke_tag(coord) != 0
    }

    /// Scans the map deterministically for narrow horizontal and vertical corridors
    /// flanked on both sides by impassable cells with width `<= max_width`, tags their
    /// cells, and returns [`PassageSpan`] descriptors suitable for
    /// [`super::PassageReservationTable`].
    pub fn detect_choke_points(&mut self, max_width: usize) -> Vec<PassageSpan> {
        self.choke_tags.fill(0);
        if max_width == 0 || self.width == 0 || self.height == 0 {
            return Vec::new();
        }
        let len = self.width.saturating_mul(self.height);
        let mut is_candidate = vec![false; len];
        self.scan_choke_runs(max_width, true, &mut is_candidate);
        self.scan_choke_runs(max_width, false, &mut is_candidate);
        self.group_candidate_passages(&is_candidate, max_width)
    }

    /// Marks passable runs of length `<= max_width` bounded by impassable walls or map edges.
    fn scan_choke_runs(&self, max_width: usize, horizontal: bool, is_candidate: &mut [bool]) {
        let (outer_len, inner_len) = if horizontal {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let cell_at = |outer: usize, inner: usize| {
            if horizontal {
                GridCoord::new(inner as i32, outer as i32)
            } else {
                GridCoord::new(outer as i32, inner as i32)
            }
        };

        for outer in 0..outer_len {
            let mut inner = 0;
            while inner < inner_len {
                if !self.is_passable(cell_at(outer, inner)) {
                    inner += 1;
                    continue;
                }
                let start = inner;
                while inner < inner_len && self.is_passable(cell_at(outer, inner)) {
                    inner += 1;
                }
                let span_len = inner - start;
                let start_blocked = start == 0 || !self.is_passable(cell_at(outer, start - 1));
                let end_blocked = inner == inner_len || !self.is_passable(cell_at(outer, inner));
                if span_len <= max_width && start_blocked && end_blocked {
                    for pos in start..inner {
                        if let Some(i) = self.idx(cell_at(outer, pos)) {
                            is_candidate[i] = true;
                        }
                    }
                }
            }
        }
    }

    /// Groups 4-connected candidate choke cells into contiguous corridor passages.
    fn group_candidate_passages(
        &mut self,
        is_candidate: &[bool],
        max_width: usize,
    ) -> Vec<PassageSpan> {
        let mut visited = vec![false; self.width.saturating_mul(self.height)];
        let mut passages = Vec::new();
        let mut next_id: PassageId = 1;
        let mut queue = VecDeque::new();

        for y in 0..self.height {
            for x in 0..self.width {
                let start_idx = y * self.width + x;
                if !is_candidate[start_idx] || visited[start_idx] {
                    continue;
                }
                if next_id == PassageId::MAX {
                    return passages;
                }
                let id = next_id;
                next_id += 1;
                visited[start_idx] = true;
                queue.push_back(GridCoord::new(x as i32, y as i32));

                let mut cells = Vec::new();
                while let Some(cur) = queue.pop_front() {
                    if let Some(ci) = self.idx(cur) {
                        self.choke_tags[ci] = id;
                    }
                    cells.push(cur);
                    for &(dx, dy) in &NEIGHBOR_DIRS[..4] {
                        let nxt = GridCoord::new(cur.x + dx, cur.y + dy);
                        if let Some(ni) = self.idx(nxt)
                            && is_candidate[ni]
                            && !visited[ni]
                        {
                            visited[ni] = true;
                            queue.push_back(nxt);
                        }
                    }
                }
                cells.sort();
                let capacity = estimate_passage_capacity(&cells).clamp(1, max_width);
                let traversal_ticks = (cells.len() as u32 / capacity as u32).max(1);
                passages.push(PassageSpan {
                    id,
                    cells,
                    capacity,
                    traversal_ticks,
                });
            }
        }
        passages
    }

    /// Creates a [`FlowGridView`] filtering this map by surface mask and clearance radius.
    pub fn view(
        &self,
        surface_mask: LocomotorSurfaceTypeMask,
        clearance_radius: u8,
    ) -> FlowGridView<'_> {
        FlowGridView::new(self, surface_mask, clearance_radius)
    }
}

fn estimate_passage_capacity(cells: &[GridCoord]) -> usize {
    if cells.is_empty() {
        return 1;
    }
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
    for c in cells {
        min_x = min_x.min(c.x);
        max_x = max_x.max(c.x);
        min_y = min_y.min(c.y);
        max_y = max_y.max(c.y);
    }
    let span_x = (max_x - min_x + 1) as usize;
    let span_y = (max_y - min_y + 1) as usize;
    span_x.min(span_y).max(1)
}

impl CostField for WalkabilityMap {
    fn width(&self) -> usize {
        self.width
    }

    fn height(&self) -> usize {
        self.height
    }

    fn cell_size(&self) -> f32 {
        self.cell_size
    }

    fn world_origin(&self) -> Vec2 {
        self.world_origin
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn traversal_cost(&self, coord: GridCoord) -> u16 {
        self.idx(coord)
            .map(|i| self.costs[i])
            .unwrap_or(IMPASSABLE_COST)
    }
}

/// Lightweight filtered view over a [`WalkabilityMap`] applying surface and clearance rules.
#[derive(Debug, Clone, Copy)]
pub struct FlowGridView<'a> {
    map: &'a WalkabilityMap,
    surface_mask: LocomotorSurfaceTypeMask,
    clearance_radius: u8,
}

impl<'a> FlowGridView<'a> {
    /// Creates a view over `map` with explicit surface mask and Chebyshev cell clearance.
    pub fn new(
        map: &'a WalkabilityMap,
        surface_mask: LocomotorSurfaceTypeMask,
        clearance_radius: u8,
    ) -> Self {
        Self {
            map,
            surface_mask,
            clearance_radius,
        }
    }

    pub fn surface_mask(&self) -> LocomotorSurfaceTypeMask {
        self.surface_mask
    }

    pub fn clearance_radius(&self) -> u8 {
        self.clearance_radius
    }

    pub fn choke_tag(&self, coord: GridCoord) -> PassageId {
        self.map.choke_tag(coord)
    }

    #[inline]
    fn cell_surface_passable(&self, coord: GridCoord) -> bool {
        let Some(cell_type) = self.map.cell_type(coord) else {
            return false;
        };
        if self.map.traversal_cost(coord) == IMPASSABLE_COST {
            return false;
        }
        let valid = AStarPathfinder::valid_locomotor_surfaces_for_cell_type(cell_type);
        (valid & self.surface_mask) != 0
    }
}

impl CostField for FlowGridView<'_> {
    fn width(&self) -> usize {
        self.map.width()
    }

    fn height(&self) -> usize {
        self.map.height()
    }

    fn cell_size(&self) -> f32 {
        self.map.cell_size()
    }

    fn world_origin(&self) -> Vec2 {
        self.map.world_origin()
    }

    fn revision(&self) -> u64 {
        self.map.revision()
    }

    fn traversal_cost(&self, coord: GridCoord) -> u16 {
        if !self.cell_surface_passable(coord) {
            return IMPASSABLE_COST;
        }
        let r = self.clearance_radius as i32;
        if r > 0 {
            for dy in -r..=r {
                for dx in -r..=r {
                    if !self.cell_surface_passable(GridCoord::new(coord.x + dx, coord.y + dy)) {
                        return IMPASSABLE_COST;
                    }
                }
            }
        }
        self.map.traversal_cost(coord)
    }
}
