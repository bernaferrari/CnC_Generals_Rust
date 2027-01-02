//! Legacy body adapters. Active bodies own a simulation ledger and the last
//! hit packet. Authored module data stays shared with the main simulation.


use std::sync::Arc;


use crate::common::{AsciiString, INVALID_ID, ThingTemplate};
use crate::system::engine_stores::WorldServices;

pub mod body_module;
pub(crate) use body_module::*;


pub mod active_body;

pub mod inactive_body {
    

}

pub mod structure_body {
    
    

    pub use generals_sim::object::structure_body::*;
}

pub mod highlander_body {
    
    
}

pub mod immortal_body {
    
    
}

pub mod hive_structure_body {
    

    pub use generals_sim::object::hive_structure_body::*;

}

pub mod undead_body {
    
    

    pub use generals_sim::object::undead_body::*;

}
