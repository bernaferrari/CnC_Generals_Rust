//! Host pathfinding, movement, and line-of-sight state.
//!
//! Submodules under `world_paths/` own cohesive parts of this domain:
//! - `requests`: route/layer resolution, bridge indestructibility, and single-unit path request admission.
//! - `compute_and_apply`: flying/aircraft quick paths, route computation, and computed-path installation.
//! - `groups_and_queue`: shared group/formation paths, pending move retries, pathfind queue draining, and waited-path callbacks.
//! - `attack_and_waypoints`: destination adjustment, attack paths, terrain/view LOS checks, approach states, and waypoint appending.
//! - `group_lane_tests`: group lateral lane and final-hop adjustment regression tests.
#![allow(unused_imports, non_snake_case)]

#[path = "world_paths/requests.rs"]
mod requests;
#[path = "world_paths/compute_and_apply.rs"]
mod compute_and_apply;
#[path = "world_paths/groups_and_queue.rs"]
mod groups_and_queue;
#[path = "world_paths/attack_and_waypoints.rs"]
mod attack_and_waypoints;
#[cfg(test)]
#[path = "world_paths/group_lane_tests.rs"]
mod group_lane_tests;

use generals_sim::object::locomotor::FinalPosition;
use super::*;

use crate::read_or_recover;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PathRequestKind {
    Move,
    PlayerRedirect,
    Approach,
}

/// Request admission and final-hop recovery must agree. Parachutes and
/// controlled landings already have a destination chosen by their owner.
fn allows_final_adjustment(unit: &Object) -> bool {
    use generals_sim::chinook::ChinookFlightStatus;
    !unit.is_parachuting()
        && !unit.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status == ChinookFlightStatus::Landed || unit.motion.navigation.allow_invalid_position
        })
        && unit.adjust_destinations()
}
