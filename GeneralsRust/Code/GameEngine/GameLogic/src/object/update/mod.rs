//! Object Update Modules (gutted shell; authored `*ModuleData` live in `generals_sim`/`game_engine`).
//!
//! All `*ModuleData` types are re-exported verbatim so their `TypeId` and INI
//! parsing stay identical. Heavyweight runtime structs are minimal zero-logic
//! no-op stubs matching every externally referenced type, enum, constant,
//! constructor, field, method, and trait implementation.


// ---------------------------------------------------------------------------
// Thin re-export shims (forwarded from `object::behavior` / `modules`)
// ---------------------------------------------------------------------------


pub mod base_renerate_update {
}

pub mod special_power_update_module {
    
}

pub mod update_module {
}

pub mod production_exit_update {
    pub mod default_production_exit_update {
    }

    pub mod queue_production_exit_update {
    }

    pub mod spawn_point_production_exit_update {
    }

    pub mod supply_center_production_exit_update {
    }

    
    
    
    
}

// ---------------------------------------------------------------------------
// Gutted runtime modules (real `*ModuleData` re-exports + zero-logic stubs)
// ---------------------------------------------------------------------------

pub mod ai_update_interface;

pub mod bone_fx_update;

pub mod command_button_hunt_update;


pub mod helicopter_slow_death_update;

pub mod missile_ai_update;

pub mod neutron_missile_update;

pub mod ocl_update;

pub mod production_update;

pub mod slaved_update;

pub mod special_power_update;

pub mod spy_vision_update;

pub mod ai_update;

pub use ai_update::*;
pub use production_exit_update::*;
