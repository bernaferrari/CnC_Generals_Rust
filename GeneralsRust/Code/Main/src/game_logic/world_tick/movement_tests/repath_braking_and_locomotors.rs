//! Host movement regression fixtures — repath braking and locomotors.
use generals_sim::object::locomotor::FinalPosition;
use super::*;

#[path = "repath_braking_and_locomotors/route_progress.rs"]
mod route_progress;
#[path = "repath_braking_and_locomotors/locomotor_steering.rs"]
mod locomotor_steering;
#[path = "repath_braking_and_locomotors/flight_and_braking.rs"]
mod flight_and_braking;
#[path = "repath_braking_and_locomotors/ground_contact.rs"]
mod ground_contact;
