//! Behavior suite extracted from `network_and_scripts`.
use super::*;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

#[path = "host_polygon_owner_tests.rs"]
mod host_polygon_owner_tests;

fn script_radar_event(kind: ScriptActionType, target: Parameter, ordinal: i32) -> ScriptAction {
    let mut action = ScriptAction::new(kind);
    action.add_parameter(target).unwrap();
    action.add_parameter(Parameter::with_int(ParameterType::Int, ordinal)).unwrap();
    action
}

mod script_queries;
mod map_and_radar;
mod visibility;
mod transport_and_ai_states;
mod capture_and_hacking;
