#![allow(clippy::too_many_arguments)]
#![allow(clippy::type_complexity)]
#![allow(clippy::module_inception)]
#![allow(nonstandard_style)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

//! Game Logic System - Rust Implementation
//!
//! This crate provides the core game logic systems for Command & Conquer Generals Zero Hour,
//! converted from the original C++ implementation to idiomatic Rust.
//!
//! The main systems include:
//! - AI system with pathfinding and group management (`ai/`; C++ `AI.cpp`)
//! - Damage and weapon systems
//! - Behavior and update systems
//! - Scripting engine integration
//! - Object management and lifecycle
//!

// Public modules
pub mod action_manager;
pub mod ai;
pub mod error;
pub mod helpers;
pub mod system;

pub mod contain_module_overrides;
pub mod game_logic;
pub mod modules;
pub mod object;
pub mod scripting;
pub mod weapon;

pub mod attack;
pub mod build_list_info;
pub mod command_button;
pub mod commands;
pub mod control_bar;
pub mod damage;
pub mod drawable;
pub mod economy;
pub mod effects;
pub mod experience;
pub mod locomotor;
pub mod path;
pub mod physics;
pub mod player;
pub mod polygon_trigger;
pub mod resource;
pub mod special_power;
pub mod squad;
pub mod stealth_update;
pub mod supply_system;
pub mod waypoint;
pub mod object_creation_list;
pub mod object_manager;
pub mod state_machine;
pub mod team;
pub mod terrain;

pub mod thing_template;
pub mod tunnel_tracker;
pub mod upgrade;

// Internal/common modules
pub mod common;
pub mod prelude;

// Integration tests (disabled - needs API updates)
// #[cfg(test)]
// mod integration_tests;

pub(crate) use game_engine::common::system::critical_section::lock_or_recover;
pub(crate) use game_engine::common::system::critical_section::read_or_recover;
pub(crate) use game_engine::common::system::critical_section::unwrap_lock_result;
pub(crate) use game_engine::common::system::critical_section::write_or_recover;

// Re-export commonly used types from the AI module



pub use weapon::WeaponStore;
pub use weapon::WeaponTemplate;
pub use weapon::initialize_weapon_store;
pub use weapon::with_weapon_store;
pub use weapon::with_weapon_store_mut;


pub use player::player_list;

pub use scripting::get_script_engine;


// Re-export singleton stubs from helpers for gameplay systems

// Re-export ModuleFactory from game_engine for convenient access

pub use generals_sim::GameLogicError;
pub use generals_sim::GameLogicResult;

#[cfg(test)]
pub mod test_sync {
    use std::sync::{Mutex, MutexGuard};

    static GLOBAL_TEST_LOCK: Mutex<()> = Mutex::new(());

    pub(crate) fn lock() -> MutexGuard<'static, ()> {
        crate::lock_or_recover(&GLOBAL_TEST_LOCK)
    }
}
