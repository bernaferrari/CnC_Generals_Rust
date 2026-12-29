//! Live path requests, waypoint orders, route installation and movement retries.
//! The AI phase drains this world's queue after refreshing moving targets.

mod attack_and_waypoints;
mod attack_path_requests;
mod compute_and_apply;
mod follow_path;
mod groups_and_queue;
mod requests;

#[cfg(test)]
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
