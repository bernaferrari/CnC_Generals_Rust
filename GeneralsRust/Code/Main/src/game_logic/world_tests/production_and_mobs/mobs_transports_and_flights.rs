//! Behavior suite extracted from `production_and_mobs`.
use super::*;

#[path = "mobs_transports_and_flights/fire_and_flammability.rs"]
mod fire_and_flammability;

#[path = "mobs_transports_and_flights/tunnel_network.rs"]
mod tunnel_network;

mod creation_and_veterancy;
mod object_creation;
mod bombing_runs;
mod artillery_and_missiles;
mod unit_behaviors;
mod transport_flights;
