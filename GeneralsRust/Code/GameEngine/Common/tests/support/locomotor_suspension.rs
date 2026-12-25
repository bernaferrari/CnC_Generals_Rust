//! Shared input fixture only: callers independently choose the production boundary.
use game_engine::common::ini::ini::INI;
use game_engine::common::ini::ini_locomotor::LocomotorTemplate;
use game_engine::common::common_services::CommonServices;
use std::sync::Arc;

const ORIGINAL: &str = include_str!("../fixtures/suspension_original.txt");
const FIELDS: [&str; 5] = [
    "PitchStiffness",
    "RollStiffness",
    "PitchDamping",
    "RollDamping",
    "UniformAxialDamping",
];

pub fn common(t: &LocomotorTemplate) -> [f32; 5] {
    [
        t.pitch_stiffness,
        t.roll_stiffness,
        t.pitch_damping,
        t.roll_damping,
        t.uniform_axial_damping,
    ]
}
