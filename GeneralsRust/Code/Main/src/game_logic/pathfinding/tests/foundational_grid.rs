use super::open_grid;
use super::super::*;

/// C++ AIUpdate movement needs a current locomotor (isDoingGroundMovement,
/// AIUpdate.cpp:2339-2380); a template without one cannot walk.
fn bind_authored_locomotor(unit: &mut crate::game_logic::Object, name: &str) {
    use crate::game_logic::locomotor_bootstrap::{
        apply_host_locomotor_binding, fixture_locomotor_binding,
    };
    let binding = fixture_locomotor_binding(name).expect("authored fixture locomotor");
    unit.motion.locomotor.locomotor_set_names = vec![name.to_owned()];
    unit.motion.locomotor.cur_locomotor_name = Some(name.to_owned());
    apply_host_locomotor_binding(unit, &binding);
}

mod coordinates_and_requests;
mod traversal_layers;
mod occupancy;
mod route_assignment;
mod structure_footprints;
