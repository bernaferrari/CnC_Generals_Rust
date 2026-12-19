//! Host tick `impl GameLogic` — `airfield`.
#![allow(unused_imports, non_snake_case)]
use generals_sim::helipad_motion::{HELIPAD_ARRIVAL_DISTANCE_SQUARED, HelipadMotion, HelipadMotionSnapshot};
use super::super::*;

/// C++ `HEAL_RATE_FRAMES` (`LOGICFRAMES_PER_SECOND / 5`).
use generals_sim::airfield_healing::{AirfieldHealing, HEAL_RATE_FRAMES};

#[path = "airfield_parking_death.rs"]
mod parking_death;

#[path = "airfield_flight.rs"]
mod flight;

mod geometry;
mod healing_and_snapshots;
mod jet_ai_tick;
mod landing_and_rtb;
mod parking;
mod takeoff;

use geometry::{HostAirfieldPPInfo, horiz_dist_sq, taxi_intermediate_point};

#[cfg(test)]
#[path = "airfield_heli_motion_tests.rs"]
pub(in crate::game_logic) mod heli_motion_tests;

#[cfg(test)]
#[path = "airfield_sell_owner_tests.rs"]
mod sell_owner_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "afterburner_owner_tests.rs"]
mod afterburner_owner_tests;

#[cfg(test)]
#[path = "airfield_healing_save_tests.rs"]
mod airfield_healing_save_tests;
