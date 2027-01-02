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
use crate::modules::AIAttitudeType;
use crate::object::Object;

pub(crate) type ObjectId = ObjectID;
pub(crate) type FormationId = u32;
pub(crate) type TeamName = String;

pub mod integration;
pub mod object_registry;
pub(crate) mod target_acquisition;

// Constants
pub(crate) const NO_FORMATION_ID: FormationId = 0xFFFFFFFF;

// Vision factor flags
pub mod vision_factors {
    pub(crate) const OWNER_TYPE: u32 = 0x01;
    pub(crate) const MOOD: u32 = 0x02;
    pub(crate) const GUARD_INNER: u32 = 0x04;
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
#[derive(Debug, Clone)]
pub(crate) struct AiCommandParams {
    pub(crate) cmd: AiCommandType,
    pub(crate) cmd_source: CommandSourceType,
    pub(crate) pos: Coord3D,
    pub(crate) obj: Option<ObjectId>,
    pub(crate) other_obj: Option<ObjectId>,
    pub(crate) team: Option<TeamName>,
    pub(crate) coords: Vec<Coord3D>,
    pub(crate) waypoint: Option<WaypointId>,
    pub(crate) polygon: Option<PolygonTriggerId>,
    pub(crate) int_value: i32,
    pub(crate) damage: DamageInfo,
    pub(crate) command_button: Option<String>,
    pub(crate) path: Option<PathId>,
}

impl AiCommandParams {
    pub(crate) fn new(cmd: AiCommandType, cmd_source: CommandSourceType) -> Self {
        Self {
            cmd,
            cmd_source,
            pos: Coord3D::new(0.0, 0.0, 0.0),
            obj: None,
            other_obj: None,
            team: None,
            coords: Vec::new(),
            waypoint: None,
            polygon: None,
            int_value: 0,
            damage: DamageInfo::default(),
            command_button: None,
            path: None,
        }
    }
}

pub(crate) type WaypointId = crate::waypoint::WaypointId;
pub(crate) type PolygonTriggerId = crate::polygon_trigger::PolygonTriggerId;
pub(crate) type PathId = crate::path::PathId;

pub(crate) use crate::damage::DamageInfo;

// AI Command Interface trait

// AI Group runtime values retain the same fields and public type path.
mod group_commands;
mod group_runtime;
pub(crate) use group_runtime::AiGroup;

pub(crate) use generals_sim::error::AiError;

// Main AI subsystem
mod ai_system;
pub(crate) use ai_system::AI;

pub(crate) use pathfind_complete::PathfindingSystem as Pathfinder;

/// C++ `TheAI` accessor: the active GameLogic world's AI store
/// (C++ AI.cpp:280). Resolves through the GameLogic-owned
/// [`crate::system::engine_stores`] context: worlds install a fresh bundle
/// at their start/commit boundaries, so per-world AI/AiData mutations and
/// lock poisoning die with the world instead of leaking across tests or
/// matches. While no world is active this resolves to the engine-lifetime
/// fallback bundle (C++ has one process-lifetime engine).
pub(crate) fn the_ai() -> Arc<RwLock<AI>> {
    crate::system::engine_stores::the_ai()
}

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
