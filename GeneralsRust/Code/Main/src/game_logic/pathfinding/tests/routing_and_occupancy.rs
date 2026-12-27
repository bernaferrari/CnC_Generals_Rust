use super::{open_grid, sphere};
use generals_sim::object::locomotor::FinalPosition;
use super::super::*;

fn stamp_position(grid: &mut PathfindingGrid, actor: &crate::game_logic::Object) {
    let footprint = grid.path_position_footprint(actor);
    grid.update_path_position_cell(&footprint, (-1, -1), actor.get_position());
    // AIIdleState::doInitIdleState registers the same cell as the idle goal.
    grid.update_ground_goal_cell(actor.id.0, footprint.radius, false, (-1, -1), actor.get_position());
}

mod route_optimization;
mod traversal_zones;
mod destination_occupancy;
mod aircraft_and_obstacles;
mod path_cost_and_goals;
mod route_clusters;
