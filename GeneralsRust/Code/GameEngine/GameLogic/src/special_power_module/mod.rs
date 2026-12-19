//! Special Power Module System
//!
//! This module implements the complete special power/superweapon system for C&C Generals Zero Hour.
//! Includes support for various power types including airstrikes, nukes, cash bounties, and more.

// Core system modules
pub mod area_damage; // Area damage application system
pub mod baikonur_launch_power;
pub mod base_power;
pub mod cash_hack_power;
pub mod cash_power;
pub mod cleanup_area_power;
pub mod cooldown;
pub mod defector_power;
pub mod demoralize_power;
pub mod fire_weapon_power;
pub mod integration; // Integration layer with game engine systems
pub mod ocl_power;
pub mod player_money; // Player money/resource system
pub mod player_science; // Player science/rank system
pub mod registry;
pub mod spy_vision_power;
pub mod targeting;
pub mod types;

// Test module for improvements
#[cfg(test)]
mod test_improvements;

// Re-export key types and traits
pub use base_power::{SpecialPowerModule, SpecialPowerModuleData, SpecialPowerModuleInterface};
pub use cooldown::{CooldownManager, CooldownState};
pub use registry::{
    SpecialPowerRegistry, get_player_powers, get_power, get_power_registry, register_power,
};
pub use targeting::{TargetValidator, TargetingInfo};
pub use types::*;

// Re-export specific power implementations
pub use baikonur_launch_power::BaikonurLaunchPower;
pub use cash_hack_power::CashHackSpecialPower;
pub use cash_power::CashBountyPower;
pub use cleanup_area_power::CleanupAreaPower;
pub use defector_power::DefectorSpecialPower;
pub use demoralize_power::DemoralizeSpecialPower;
pub use fire_weapon_power::FireWeaponPower;
pub use ocl_power::OCLSpecialPower;
pub use spy_vision_power::SpyVisionSpecialPower;

/// Initialize the special power system
pub fn initialize() {
    registry::initialize_power_registry();
    player_money::initialize_player_money();
    player_science::initialize_player_science();
    integration::initialize_integration_context();
    // Ensure the integration context can resolve simulation frame timing immediately.
    integration::set_game_logic(std::sync::Arc::new(std::sync::RwLock::new(
        integration::TheGameLogicBridge,
    )));
    integration::set_partition_manager(std::sync::Arc::new(std::sync::RwLock::new(
        crate::helpers::ThePartitionManagerBridge::default(),
    )));
}

/// Update all active special powers
pub fn update() {
    let current_frame = crate::helpers::TheGameLogic::get_frame();
    area_damage::update_damage_over_time(current_frame);
    if let Some(registry) = get_power_registry() {
        // Release the grouped SpecialPowerStores lock before ticking individual
        // powers so no power callback can self-deadlock on money/science/integration.
        let powers = registry.write().update_cooldowns_and_collect_powers();
        let delta_time = crate::common::SECONDS_PER_LOGICFRAME_REAL;
        for power in powers {
            if let Ok(mut p) = power.lock() {
                p.update(delta_time);
            }
        }
    }
}
