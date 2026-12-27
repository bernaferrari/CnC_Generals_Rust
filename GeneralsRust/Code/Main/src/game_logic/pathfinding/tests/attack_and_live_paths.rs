use super::{open_grid, sphere};
use super::super::*;

// C++ updatePos/updateGoal are object-lifecycle events, not roster scans.
fn stamp_fixed(grid: &mut PathfindingGrid, object: &crate::game_logic::Object, old: (i32, i32)) -> (i32, i32) {
    let footprint = grid.path_position_footprint(object);
    let radius = footprint.radius;
    let position = object.get_position();
    let cell = grid.update_path_position_cell(&footprint, old, position);
    grid.update_ground_goal_cell(object.id.0, radius, false, old, position);
    cell
}

mod attack_approach;
mod reachable_cells;
mod live_search;
mod traversal_and_walls;
