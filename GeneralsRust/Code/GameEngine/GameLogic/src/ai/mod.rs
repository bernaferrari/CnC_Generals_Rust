//! AI module - Artificial Intelligence subsystem
//!
//! This module provides the AI behaviors for all game entities, pathfinding,
//! and group management functionality.
//!
//! Author: Converted from C++ by Claude, original by Michael S. Booth, November 2000

use std::sync::{Arc, RwLock};

pub(crate) use crate::common::CommandSourceType;
pub use crate::common::Coord3D;
pub(crate) use crate::common::Real;
use crate::common::ObjectID;

pub mod integration;
pub(crate) mod target_acquisition;

// Constants

// Vision factor flags
pub mod vision_factors {
}

// AI enemy search qualifiers
pub mod search_qualifiers {
}

// AI attitude behavior modifiers

/// Mood matrix bitflags (matches C++ MoodMatrixParameters).
pub mod mood_matrix_parameters {
}

/// Mood matrix action adjustment flags (matches C++ MAA_Action_*).
pub mod mood_matrix_adjustment {
}

pub(crate) use game_engine::common::game_common::AiCommandType;

mod config;

// AI Command Parameters


// AI Command Interface trait

// AI Group runtime values retain the same fields and public type path.
mod group_commands;
mod group_runtime;

pub(crate) use generals_sim::error::AiError;

// Main AI subsystem
mod ai_system;


// AI behavior modules
pub mod dock;
pub mod group;

pub mod guard;
pub mod guard_retaliate;

// Pathfinding modules
pub mod pathfind; // Legacy pathfinding
pub mod pathfinding_system; // Production pathfinding system

// Route smoothing is shared by the host grid and Sim through PathRoute.
#[path = "pathfind_complete/mod.rs"]
pub mod pathfind_complete;

pub mod squad;
#[path = "states/mod.rs"]
pub mod states;
pub mod tn_guard;
pub mod turret;

// AI Update Modules - Specialized AI behaviors for different unit types
