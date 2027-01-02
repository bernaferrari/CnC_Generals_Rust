//! Stubbed Object Behavior Modules (Wave 23 zero-conflict gut).
//!
//! Runtime bodies and test/fixture files were removed while preserving:
//! - `behavior_module.rs` intact (core `BehaviorModule` / `BehaviorModuleData` and interfaces)
//! - Every `generals_sim::...` `*ModuleData` re-export and `ModuleData` trait impl
//! - Every `*_data_factory` / `*_module_factory` INI parser + stub constructor
//! - Every externally referenced runtime struct, `*Module` wrapper, trait, const, enum, and method signature



use game_engine::common::thing::module::OverchargeBehaviorInterface;

use crate::common::Bool;
use crate::modules::{
    PhysicsBehavior as PhysicsBehaviorTrait,
};

type BoxErr = Box<dyn std::error::Error + Send + Sync>;

pub mod behavior_module;


macro_rules! stub_factory {
    ($factory:ident, $beh:ident) => {
        #[derive(Debug, Default, Clone, Copy)]
        pub(crate) struct $factory;

        impl $factory {
        }
    };
}









// ============================================================================
// Re-export shims pointing to `object::update::*`
// ============================================================================


pub mod special_power_update_module {
    
}
pub mod update_module {
pub(crate) use crate::modules::BehaviorModuleInterface;
pub(crate) use crate::modules::UpdateModuleInterface;
pub(crate) use crate::modules::UpdateSleepTime;
}

// Most compatibility updates use the standard behavior, factory and wrapper.
// Keep their shared type argument in one place. Specialized modules below
// still supply their own distinct interfaces and construction logic.

// Keep each compatibility module in the original public namespace.
include!("core_behaviors.rs");
include!("structures.rs");
include!("combat.rs");
include!("abilities_and_formations.rs");
include!("vehicle_death.rs");
include!("weapon_updates.rs");

// ============================================================================
// Top-level re-exports (matching original `object/behavior/mod.rs`)
// ============================================================================

pub use radar_update::RadarUpdate;
pub(crate) use update_module::*;
