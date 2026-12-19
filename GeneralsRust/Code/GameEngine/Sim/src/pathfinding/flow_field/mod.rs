//! Deterministic, instance-owned crowd navigation engine.
//!
//! Provides shared integer-cost flow fields, localized obstruction invalidation,
//! cost-based formation slot assignment, narrow-passage reservations, and
//! deterministic local steering with wall-slide clamping.
//!
//! # Architecture
//!
//! | Module | Responsibility |
//! |---|---|
//! | [`cost_map`] | [`GridRect`], [`CostField`] trait, [`WalkabilityMap`], [`FlowGridView`], choke-point detection |
//! | [`field`] | [`FlowField`], exact integer Dijkstra integration, corner-safe smoothing, [`TurnLookahead`] |
//! | [`cache`] | [`FlowFieldCache`], [`FlowFieldKey`], LRU eviction, dirty-rect invalidation |
//! | [`formation`] | Formation slot generation, Hungarian (`<= 96`) and 2-opt (`> 96`) assignment |
//! | [`reservation`] | [`PassageReservationTable`] narrow-passage capacity scheduling |
//! | [`steering`] | [`steer_crowd_unit`] and [`steer_crowd_batch`] with wall-slide clamping |
//!
//! Every structure in this module is owned by a caller's world or pathfinder
//! instance: zero process statics, zero TLS, zero `HashMap`/`HashSet`, zero
//! `unsafe`, and deterministic tie-breaking throughout.

mod cache;
mod cost_map;
mod field;
mod formation;
mod reservation;
mod steering;

#[cfg(test)]
mod tests;

use glam::Vec2;

use crate::pathfinding::cell::GridCoord;

pub use cache::{FlowFieldCache, FlowFieldKey, LocalRecomputeStats};
pub use cost_map::{CostField, FlowGridView, GridRect, WalkabilityMap};
pub use field::{FlowField, TurnLookahead};
pub use formation::{
    FormationLayout, FormationSlot, SlotAssignment, UnitRequest, assign_formation_slots,
    generate_formation_slots,
};
pub use reservation::{PassageReservation, PassageReservationTable, PassageSpan};
pub use steering::{
    CrowdUnitState, SteeringConfig, SteeringOutput, steer_crowd_batch, steer_crowd_unit,
};

/// Default traversal weight for clear ground.
///
/// Edge cost for stepping from cell `u` to cell `v` is:
/// `(orthogonal_or_diagonal_base) * max(traversal_cost(v), 1)`.
pub const CLEAR_TRAVERSAL_COST: u16 = 2;
/// Faster traversal weight for paved roads.
pub const ROAD_TRAVERSAL_COST: u16 = 1;
/// Slower traversal weight for mud/rough terrain.
pub const MUD_TRAVERSAL_COST: u16 = 6;
/// Sentinel traversal cost marking an impassable cell.
pub const IMPASSABLE_COST: u16 = u16::MAX;
/// Sentinel integration cost marking an unreachable or impassable cell.
pub const UNREACHABLE_COST: u32 = u32::MAX;

/// Corridor / choke-point identifier stored on maps and reservation tables.
pub type PassageId = u16;

/// 8-neighbor offsets matching `GridCoord::neighbors()` order (cardinals first).
pub(super) const NEIGHBOR_DIRS: [(i32, i32); 8] = [
    (1, 0),   // E
    (0, 1),   // N
    (-1, 0),  // W
    (0, -1),  // S
    (1, 1),   // NE
    (-1, 1),  // NW
    (-1, -1), // SW
    (1, -1),  // SE
];

/// Converts `coord` into a row-major flat index when within `[0..width, 0..height)`.
#[inline]
pub(super) fn grid_index(coord: GridCoord, width: usize, height: usize) -> Option<usize> {
    if coord.x >= 0 && coord.y >= 0 && (coord.x as usize) < width && (coord.y as usize) < height {
        Some(coord.y as usize * width + coord.x as usize)
    } else {
        None
    }
}

/// Returns true when a step by `(dx, dy)` from `from` does not clip either adjacent wall corner.
#[inline]
pub(super) fn diagonal_allowed(grid: &impl CostField, from: GridCoord, dx: i32, dy: i32) -> bool {
    if dx == 0 || dy == 0 {
        return true;
    }
    grid.is_passable(GridCoord::new(from.x + dx, from.y))
        && grid.is_passable(GridCoord::new(from.x, from.y + dy))
}

/// Returns true when moving from `from` to `to` enters a passable cell without cutting a corner.
#[inline]
pub(super) fn step_allowed(grid: &impl CostField, from: GridCoord, to: GridCoord) -> bool {
    if !grid.is_passable(to) {
        return false;
    }
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    !(dx.abs() <= 1 && dy.abs() <= 1) || diagonal_allowed(grid, from, dx, dy)
}

/// Returns the neighbor coordinate if stepping by `(dx, dy)` in `[-1..=1]` is passable and
/// corner-safe.
#[inline]
pub(super) fn neighbor_step_allowed(
    grid: &impl CostField,
    from: GridCoord,
    dx: i32,
    dy: i32,
) -> Option<GridCoord> {
    let next = GridCoord::new(from.x + dx, from.y + dy);
    (grid.is_passable(next) && diagonal_allowed(grid, from, dx, dy)).then_some(next)
}

/// Converts a world-space 2D coordinate to its containing grid cell.
#[inline]
pub(super) fn world_to_cell_with(pos: Vec2, origin: Vec2, cell_size: f32) -> GridCoord {
    let rel = (pos - origin) / cell_size.max(f32::EPSILON);
    GridCoord::new(rel.x.floor() as i32, rel.y.floor() as i32)
}

/// Converts a grid cell coordinate to its world-space center.
#[inline]
pub(super) fn cell_to_world_with(coord: GridCoord, origin: Vec2, cell_size: f32) -> Vec2 {
    origin + Vec2::new((coord.x as f32 + 0.5) * cell_size, (coord.y as f32 + 0.5) * cell_size)
}
