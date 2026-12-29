//! Behavior suite extracted from the original test module.
use super::*;

// Only blocking fixtures use this: an absent current locomotor deliberately
// returns false in C++ isDoingGroundMovement (AIUpdate.cpp:2353-2356).
fn bind_blocking_fixture_locomotor(object: &mut Object, name: &str) {
    use crate::game_logic::locomotor_bootstrap::{
        apply_host_locomotor_binding, fixture_locomotor_binding,
    };
    let binding = fixture_locomotor_binding(name).expect("authored ground locomotor");
    object.motion.locomotor.cur_locomotor_name = Some(name.to_owned());
    object.motion.locomotor.locomotor_set_names = vec![name.to_owned()];
    apply_host_locomotor_binding(object, &binding);
    assert!(crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(object));
}

mod acceleration_and_rearming;
mod impacts_and_crushing;
mod airborne_and_stun;
mod landing_and_bounce;
mod jet_takeoff;
mod movement_and_status;
