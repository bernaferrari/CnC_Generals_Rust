//! Object module - Rust conversion of C++ Object class
//!
//! Simple base object for all game entities. Objects are manipulated via the GameLogic singleton.
//! Author: Michael S. Booth, October 2000 (C++ version)
//! Rust conversion: 2025

pub mod behavior;
pub mod body;
pub mod collide;
pub mod contain;
pub mod crate_system;
pub mod damage;
pub mod draw;
pub mod production;
pub mod special_power_module;
pub mod special_power_template;
pub mod special_power_types;
pub mod special_powers;
pub mod update;
pub mod upgrade;
pub mod weapon;
// pub mod update_modules;
// pub mod concrete_update_modules;
pub mod drawable;
pub mod ghost_object;
pub mod locomotor;
pub mod object_creation_list;
pub mod partition_manager;

pub mod w3d_ghost_object;

// Constants

// Enumerations (moved to generals_game_domain::primitives under hq-z1ahpj.1;
// re-exported so `gamelogic::object::X` keeps resolving for logic-side users)

// PartitionData lives in `partition_data.rs` (C++ PartitionData::getShroudedStatus).

/// Command button for UI interaction.
pub use crate::command_button::CommandButton;
