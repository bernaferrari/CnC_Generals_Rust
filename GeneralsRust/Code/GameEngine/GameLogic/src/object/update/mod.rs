//! Object Update Modules (gutted shell; authored `*ModuleData` live in `generals_sim`/`game_engine`).
//!
//! All `*ModuleData` types are re-exported verbatim so their `TypeId` and INI
//! parsing stay identical. Heavyweight runtime structs are minimal zero-logic
//! no-op stubs matching every externally referenced type, enum, constant,
//! constructor, field, method, and trait implementation.

#![allow(ambiguous_glob_reexports)]

// ---------------------------------------------------------------------------
// Thin re-export shims (forwarded from `object::behavior` / `modules`)
// ---------------------------------------------------------------------------

pub use crate::object::behavior::{
    assisted_targeting_update,
    auto_deposit_update,
    auto_find_healing_update,
    checkpoint_update,
    cleanup_hazard_update,
    demo_trap_update,
    dynamic_geometry_info_update,
    dynamic_shroud_clearing_range_update,
    emp_update,
    enemy_near_update,
    fire_ocl_after_weapon_cooldown_update,
    firestorm_dynamic_geometry_info_update,
    float_update,
    height_die_update,
    hijacker_update,
    horde_update,
    missile_launcher_building_update,
    mob_member_slaved_update,
    neutron_missile_slow_death_update,
    particle_uplink_cannon_update,
    physics_update,
    pilot_find_vehicle_update,
    point_defense_laser_update,
    power_plant_update,
    projectile_stream_update,
    prone_update,
    radius_decal_update,
    smart_bomb_target_homing_update,
    special_ability_update,
    spectre_gunship_deployment_update,
    spectre_gunship_update,
    sticky_bomb_update,
    structure_collapse_update,
    structure_topple_update,
    tensile_formation_update,
    topple_update,
    wave_guide_update,
    weapon_bonus_update,
};

pub mod base_renerate_update {
    pub use crate::object::behavior::base_regenerate_update::{
        BaseRegenerateUpdate as BaseRenerateUpdate,
        BaseRegenerateUpdateModule as BaseRenerateUpdateModule,
        BaseRegenerateUpdateModuleData as BaseRenerateUpdateModuleData,
    };
}

pub mod special_power_update_module {
    pub use super::special_power_update::{SpecialPowerCommandOption, SpecialPowerUpdateModule, SpecialPowerUpdateModuleData};
}

pub mod update_module {
    pub use crate::modules::{
        BehaviorModule, BehaviorModuleInterface, UPDATE_SLEEP_FOREVER, UPDATE_SLEEP_NONE,
        UpdateModuleInterface, UpdateSleepTime,
    };
}

pub mod production_exit_update {
    pub mod default_production_exit_update {
        pub use crate::object::behavior::default_production_exit_behavior::{
            DefaultProductionExitBehavior as DefaultProductionExitUpdate,
            DefaultProductionExitBehaviorModule as DefaultProductionExitUpdateModule,
            DefaultProductionExitModuleData as DefaultProductionExitUpdateModuleData,
        };
    }

    pub mod queue_production_exit_update {
        pub use crate::object::behavior::queue_production_exit_behavior::{QueueProductionExitBehavior as QueueProductionExitUpdate, QueueProductionExitModuleData as QueueProductionExitUpdateModuleData};
    }

    pub mod spawn_point_production_exit_update {
        pub use crate::object::behavior::spawn_point_production_exit_behavior::{
            SpawnPointProductionExitBehavior as SpawnPointProductionExitUpdate,
            SpawnPointProductionExitBehaviorModule as SpawnPointProductionExitUpdateModule,
            SpawnPointProductionExitModuleData as SpawnPointProductionExitUpdateModuleData,
        };
    }

    pub mod supply_center_production_exit_update {
        pub use crate::object::behavior::supply_center_production_exit_behavior::{
            SupplyCenterProductionExitBehavior as SupplyCenterProductionExitUpdate,
            SupplyCenterProductionExitBehaviorModule as SupplyCenterProductionExitUpdateModule,
            SupplyCenterProductionExitModuleData as SupplyCenterProductionExitUpdateModuleData,
        };
    }

    pub use default_production_exit_update::*;
    pub use queue_production_exit_update::*;
    pub use spawn_point_production_exit_update::*;
    pub use supply_center_production_exit_update::*;
}

// ---------------------------------------------------------------------------
// Gutted runtime modules (real `*ModuleData` re-exports + zero-logic stubs)
// ---------------------------------------------------------------------------

pub mod ai_update_interface;

pub mod bone_fx_update;

pub mod command_button_hunt_update;

pub mod fire_spread_update;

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
pub use ai_update_interface::*;
pub use assisted_targeting_update::*;
pub use auto_deposit_update::*;
pub use auto_find_healing_update::*;
pub use base_renerate_update::*;
pub use bone_fx_update::*;
pub use checkpoint_update::*;
pub use cleanup_hazard_update::*;
pub use command_button_hunt_update::*;
pub use demo_trap_update::*;
pub use dynamic_geometry_info_update::*;
pub use dynamic_shroud_clearing_range_update::*;
pub use emp_update::*;
pub use enemy_near_update::*;
pub use fire_ocl_after_weapon_cooldown_update::*;
pub use fire_spread_update::*;
pub use firestorm_dynamic_geometry_info_update::*;
pub use float_update::*;
pub use height_die_update::*;
pub use helicopter_slow_death_update::*;
pub use hijacker_update::*;
pub use horde_update::*;
pub use missile_ai_update::*;
pub use missile_launcher_building_update::*;
pub use mob_member_slaved_update::*;
pub use neutron_missile_slow_death_update::*;
pub use neutron_missile_update::*;
pub use ocl_update::*;
pub use particle_uplink_cannon_update::*;
pub use physics_update::*;
pub use pilot_find_vehicle_update::*;
pub use point_defense_laser_update::*;
pub use power_plant_update::*;
pub use production_exit_update::*;
pub use production_update::*;
pub use projectile_stream_update::*;
pub use prone_update::*;
pub use radius_decal_update::*;
pub use slaved_update::*;
pub use smart_bomb_target_homing_update::*;
pub use special_ability_update::*;
pub use special_power_update::*;
pub use special_power_update_module::*;
pub use spectre_gunship_deployment_update::*;
pub use spectre_gunship_update::*;
pub use spy_vision_update::*;
pub use sticky_bomb_update::*;
pub use structure_collapse_update::*;
pub use structure_topple_update::*;
pub use tensile_formation_update::*;
pub use topple_update::*;
pub use update_module::*;
pub use wave_guide_update::*;
pub use weapon_bonus_update::*;
