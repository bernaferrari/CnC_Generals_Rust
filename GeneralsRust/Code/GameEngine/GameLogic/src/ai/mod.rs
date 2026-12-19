//! AI module - Artificial Intelligence subsystem
//!
//! This module provides the AI behaviors for all game entities, pathfinding,
//! and group management functionality.
//!
//! Author: Converted from C++ by Claude, original by Michael S. Booth, November 2000

use std::sync::{Arc, RwLock};

use generals_sim::pathfinding::PathfindCellType;
use serde::{Deserialize, Serialize};

use crate::attack::{AbleToAttackType, CanAttackResult};
pub use crate::common::{
    CommandSourceType, Coord2D, Coord3D, ICoord2D, Real, SpecialPowerType, WeaponLockType,
    WeaponSetType, WeaponSlotType,
};
use crate::common::{FROM_BOUNDING_SPHERE_2D, INVALID_ID, KindOf, ObjectID, Relationship};
use crate::helpers::ThePartitionManager;
use crate::modules::AIAttitudeType;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::player::PlayerType;
pub use crate::scripting::engine::AttackPriorityInfo;
use crate::scripting::engine::get_script_engine;
use crate::team::get_team_factory;

pub type ObjectId = ObjectID;
pub type PlayerId = u32;
pub type FormationId = u32;
pub type TeamName = String;
pub type GUICommandType = u32;
pub type HackerAttackMode = u32;
pub use game_engine::common::rts::ScienceType;

pub mod integration;
pub mod object_registry;
mod pathfinder_attack_view;
pub(crate) mod target_acquisition;

// Constants
pub const MAX_AI_UPGRADES: usize = 20;
pub const NO_FORMATION_ID: FormationId = 0xFFFFFFFF;

pub(super) fn elevated_eye(obj: &Object, pos: &Coord3D) -> Coord3D {
    let z = pos.z + obj.get_geometry_info().get_max_height_above_position();
    Coord3D::new(pos.x, pos.y, z)
}

pub(super) fn to_collide_coord(pos: &Coord3D) -> crate::object::collide::Coord3D {
    crate::object::collide::Coord3D::new(pos.x, pos.y, pos.z)
}

// Debug options for AI visualization
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiDebugOptions {
    None = 0,
    Paths,
    Terrain,
    Cells,
    GroundPaths,
    Zones,
}

// Vision factor flags
pub mod vision_factors {
    pub const OWNER_TYPE: u32 = 0x01;
    pub const MOOD: u32 = 0x02;
    pub const GUARD_INNER: u32 = 0x04;
}

// AI enemy search qualifiers
pub mod search_qualifiers {
    pub const CAN_SEE: u32 = 1 << 0;
    pub const CAN_ATTACK: u32 = 1 << 1;
    pub const IGNORE_INSIGNIFICANT_BUILDINGS: u32 = 1 << 2;
    pub const ATTACK_BUILDINGS: u32 = 1 << 3;
    pub const WITHIN_ATTACK_RANGE: u32 = 1 << 4;
    pub const UNFOGGED: u32 = 1 << 5;
}

pub use target_acquisition::resolve_attack_priority_info_for_object;

// AI attitude behavior modifiers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttitudeType {
    Sleep = -2,
    Passive = -1,
    Normal = 0,
    Alert = 1,
    Aggressive = 2,
    Invalid = 3,
}

/// Mood matrix actions used for behavior adjustments (matches C++ MM_Action_*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoodMatrixAction {
    Move,
    Idle,
    Attack,
    AttackMove,
}

/// Mood matrix bitflags (matches C++ MoodMatrixParameters).
pub mod mood_matrix_parameters {
    pub const CONTROLLER_PLAYER: u32 = 0x0000_0001;
    pub const CONTROLLER_AI: u32 = 0x0000_0002;
    pub const CONTROLLER_BITMASK: u32 = CONTROLLER_PLAYER | CONTROLLER_AI;

    pub const UNITTYPE_NON_TURRETED: u32 = 0x0000_0010;
    pub const UNITTYPE_TURRETED: u32 = 0x0000_0020;
    pub const UNITTYPE_AIR: u32 = 0x0000_0040;
    pub const UNITTYPE_BITMASK: u32 = UNITTYPE_NON_TURRETED | UNITTYPE_TURRETED | UNITTYPE_AIR;

    pub const MOOD_SLEEP: u32 = 0x0000_0100;
    pub const MOOD_PASSIVE: u32 = 0x0000_0200;
    pub const MOOD_NORMAL: u32 = 0x0000_0400;
    pub const MOOD_ALERT: u32 = 0x0000_0800;
    pub const MOOD_AGGRESSIVE: u32 = 0x0000_1000;
    pub const MOOD_BITMASK: u32 =
        MOOD_SLEEP | MOOD_PASSIVE | MOOD_NORMAL | MOOD_ALERT | MOOD_AGGRESSIVE;
}

/// Mood matrix action adjustment flags (matches C++ MAA_Action_*).
pub mod mood_matrix_adjustment {
    /// Matches C++ MAA_Action_Ok.
    pub const ACTION_OK: u32 = 0x0000_0001;
    /// Matches C++ MAA_Action_To_Idle.
    pub const ACTION_TO_IDLE: u32 = 0x0000_0002;
    /// Matches C++ MAA_Action_To_AttackMove.
    pub const ACTION_TO_ATTACK_MOVE: u32 = 0x0000_0004;

    /// Matches C++ MAA_Affect_Range_IgnoreAll.
    pub const AFFECT_RANGE_IGNORE_ALL: u32 = 0x0000_0010;
    /// Matches C++ MAA_Affect_Range_WaitForAttack.
    pub const AFFECT_RANGE_WAIT_FOR_ATTACK: u32 = 0x0000_0020;
    /// Matches C++ MAA_Affect_Range_Alert.
    pub const AFFECT_RANGE_ALERT: u32 = 0x0000_0040;
    /// Matches C++ MAA_Affect_Range_Aggressive.
    pub const AFFECT_RANGE_AGGRESSIVE: u32 = 0x0000_0080;
}

pub use game_engine::common::game_common::AiCommandType;

/// Wave 263: host-only path has no dual-world factory objects.
#[inline]
pub(super) fn dual_world_registry_unavailable() -> bool {
    OBJECT_REGISTRY.is_empty()
}

mod config;
pub use config::{AiData, AiSideBuildList, AiSideInfo, SkillSet};

// AI Command Parameters
#[derive(Debug, Clone)]
pub struct AiCommandParams {
    pub cmd: AiCommandType,
    pub cmd_source: CommandSourceType,
    pub pos: Coord3D,
    pub obj: Option<ObjectId>,
    pub other_obj: Option<ObjectId>,
    pub team: Option<TeamName>,
    pub coords: Vec<Coord3D>,
    pub waypoint: Option<WaypointId>,
    pub polygon: Option<PolygonTriggerId>,
    pub int_value: i32,
    pub damage: DamageInfo,
    pub command_button: Option<String>,
    pub path: Option<PathId>,
}

impl AiCommandParams {
    pub fn new(cmd: AiCommandType, cmd_source: CommandSourceType) -> Self {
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

pub type WaypointId = crate::waypoint::WaypointId;
pub type PolygonTriggerId = crate::polygon_trigger::PolygonTriggerId;
pub type PathId = crate::path::PathId;

pub use crate::damage::DamageInfo;

// AI Command Interface trait
pub trait AiCommandInterface {
    fn ai_do_command(&mut self, params: &AiCommandParams) -> Result<(), AiError>;

    // Convenience methods for common commands
    fn ai_move_to_position(
        &mut self,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::MoveToPosition, cmd_source);
        params.pos = *pos;
        self.ai_do_command(&params)
    }

    fn ai_move_to_object(
        &mut self,
        obj: ObjectId,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::MoveToObject, cmd_source);
        params.obj = Some(obj);
        self.ai_do_command(&params)
    }

    fn ai_tighten_to_position(
        &mut self,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::TightenToPosition, cmd_source);
        params.pos = *pos;
        self.ai_do_command(&params)
    }

    fn ai_follow_exit_production_path(
        &mut self,
        path: &[Coord3D],
        ignore_object: Option<ObjectId>,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::FollowExitProductionPath, cmd_source);
        params.coords = path.to_vec();
        params.obj = ignore_object;
        self.ai_do_command(&params)
    }

    fn ai_follow_path(
        &mut self,
        path: &[Coord3D],
        ignore_object: Option<ObjectId>,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::FollowPath, cmd_source);
        params.coords = path.to_vec();
        params.obj = ignore_object;
        self.ai_do_command(&params)
    }

    fn ai_follow_path_append(
        &mut self,
        pos: &Coord3D,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::FollowPathAppend, cmd_source);
        params.pos = *pos;
        self.ai_do_command(&params)
    }

    fn ai_move_away_from_unit(
        &mut self,
        obj: ObjectId,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::MoveAwayFromUnit, cmd_source);
        params.obj = Some(obj);
        self.ai_do_command(&params)
    }

    fn ai_idle(&mut self, cmd_source: CommandSourceType) -> Result<(), AiError> {
        let params = AiCommandParams::new(AiCommandType::Idle, cmd_source);
        self.ai_do_command(&params)
    }

    fn ai_attack_object(
        &mut self,
        victim: ObjectId,
        max_shots: i32,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::AttackObject, cmd_source);
        params.obj = Some(victim);
        params.int_value = max_shots;
        self.ai_do_command(&params)
    }

    fn ai_guard_position(
        &mut self,
        pos: &Coord3D,
        guard_mode: GuardMode,
        cmd_source: CommandSourceType,
    ) -> Result<(), AiError> {
        let mut params = AiCommandParams::new(AiCommandType::GuardPosition, cmd_source);
        params.pos = *pos;
        params.int_value = guard_mode.as_i32();
        self.ai_do_command(&params)
    }

    fn ai_hunt(&mut self, cmd_source: CommandSourceType) -> Result<(), AiError> {
        let params = AiCommandParams::new(AiCommandType::Hunt, cmd_source);
        self.ai_do_command(&params)
    }
}

// AI Group runtime values retain the same fields and public type path.
mod group_commands;
pub(crate) mod group_owned_motion;
mod group_runtime;
pub use group_runtime::AiGroup;

pub use generals_sim::error::AiError;

// Main AI subsystem
mod ai_system;
pub use ai_system::AI;

// Classic pathfinder facade
mod pathfinder;
pub use pathfinder::Pathfinder;
pub(crate) use pathfinder::{object_footprint_positions, object_footprint_positions_with_height};

pub trait PartitionFilter {
    fn allow(&self, obj: ObjectId) -> bool;
    fn debug_get_name(&self) -> &str;
}

/// C++ `TheAI` accessor: the active GameLogic world's AI store
/// (C++ AI.cpp:280). Resolves through the GameLogic-owned
/// [`crate::system::engine_stores`] context: worlds install a fresh bundle
/// at their start/commit boundaries, so per-world AI/AiData mutations and
/// lock poisoning die with the world instead of leaking across tests or
/// matches. While no world is active this resolves to the engine-lifetime
/// fallback bundle (C++ has one process-lifetime engine).
pub fn the_ai() -> Arc<RwLock<AI>> {
    crate::system::engine_stores::the_ai()
}

/// Boundary lookup of the active world's classic pathfinder handle, for module
/// callbacks that receive no pathfinder from their driver. Callees take the
/// handle explicitly; they must not resolve `the_ai()` themselves.
pub(crate) fn active_pathfinder_handle() -> Option<Arc<RwLock<Pathfinder>>> {
    the_ai().read().ok().and_then(|ai| ai.pathfinder())
}

// AI behavior modules
pub mod ai_group;
pub mod dock;
pub mod formations; // Formation offset calculations for group movement
pub mod group;

pub mod guard;
pub mod guard_retaliate;

// AI player systems
pub mod ai_player; // Base AIPlayer implementation

pub mod skirmish_player; // Skirmish-specific AI

pub use self::group::AIGroup;
pub use self::group::GuardMode;

// Pathfinding modules
pub mod pathfind; // Legacy pathfinding
pub mod pathfinding_system; // Production pathfinding system

// NEW: Complete pathfinding system - faithful C++ port
// Reference: /GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp
// These modules provide 100% C++ compatible pathfinding with all constants matching exactly
pub mod group_pathfinding;
pub mod path_optimization; // Path smoothing (AIPathfind.cpp:450-696)
#[path = "pathfind_complete/mod.rs"]
pub mod pathfind_complete; // Complete system (all features integrated) // Group/formation pathfinding

#[cfg(test)]
mod pathfinding_tests;

pub mod squad;
#[path = "states/mod.rs"]
pub mod states;
pub mod tn_guard;
pub mod turret;
pub mod turret_ai;

// AI Update Modules - Specialized AI behaviors for different unit types
pub mod modules;

#[cfg(test)]
mod tests;
