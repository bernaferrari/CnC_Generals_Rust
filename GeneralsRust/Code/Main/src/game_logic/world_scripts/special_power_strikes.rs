//! Host scripts `impl GameLogic` — `special_power_strikes`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! queue/update special power strikes / field effects
#![allow(unused_imports, non_snake_case)]
use super::super::*;

use crate::read_or_recover;

mod bank_breach;
mod hazard_fields;
mod neutron_and_waves;
mod particle_cannon;
mod queue_dispatch;
mod spectre_gunship;
mod strike_update;

#[cfg(all(test, feature = "game_client"))]
#[path = "beam_fx_owner_tests.rs"]
mod beam_fx_owner_tests;

#[cfg(test)]
#[path = "terrain_consumer_owner_tests.rs"]
mod terrain_consumer_owner_tests;

#[cfg(test)]
#[path = "particle_waypoint_owner_tests.rs"]
mod particle_waypoint_owner_tests;

#[cfg(test)]
#[path = "particle_drive_parity_tests.rs"]
mod particle_drive_parity_tests;
