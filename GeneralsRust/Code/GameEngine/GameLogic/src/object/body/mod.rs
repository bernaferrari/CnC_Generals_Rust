//! Legacy body adapters. Active bodies own a simulation ledger and the last
//! hit packet. Authored module data stays shared with the main simulation.

pub mod body_module;
pub use body_module::*;

pub mod active_body;

pub mod structure_body {
    pub use generals_sim::object::structure_body::*;
}

pub mod hive_structure_body {
    pub use generals_sim::object::hive_structure_body::*;
}

pub mod undead_body {
    pub use generals_sim::object::undead_body::*;
}
