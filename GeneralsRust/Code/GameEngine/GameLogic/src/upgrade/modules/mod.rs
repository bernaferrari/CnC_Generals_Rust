//! Upgrade Modules
//!
//! Object modules that respond to player upgrades by modifying object stats.
//! Matches C++ UpgradeModule.h and various specific upgrade modules.
//!
//! Original C++ Authors: Graham Smallwood, Chris Brue, Chris Huybregts, March-July 2002

pub mod armor;
pub mod cost_modifier;
pub mod experience_scalar;
pub mod locomotor_set;
pub mod max_health;
pub mod model_condition;
pub mod object_creation;
pub mod status_bits;
pub mod stealth;
pub mod subobjects;
pub mod upgrade_mux;
pub mod weapon_bonus;
pub mod weapon_set;

// Re-export main types
