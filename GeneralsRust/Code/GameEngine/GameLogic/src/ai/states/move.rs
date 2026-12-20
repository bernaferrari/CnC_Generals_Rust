#![allow(deprecated, unused_imports, dead_code)]

use game_engine::common::audio::AudioEventRts;
use crate::modules::ai_state_runtime::AiStateRuntime;
use crate::modules::ai_world::AiWorld;

use super::attack::*;
use super::attack_machine::*;
use super::dead::*;
use super::dock::*;
use super::enter::*;
use super::face::*;
use super::follow_path::*;
use super::follow_path_core::*;
use super::guard::*;
use super::hack::*;
use super::helpers::*;
use super::hunt::*;
use super::idle::*;
use super::rappel::*;
use super::state_machine::*;
use super::types::*;
use super::wait_busy::*;
use super::wander_panic::*;
use super::waypoint::*;
use super::*;

use crate::action_manager::{CanEnterType, TheActionManager};
use crate::ai::dock::AIDockMachine;
use crate::ai::group::AIGroup;
use crate::ai::guard::{AIGuardMachine, GuardStateType};
use crate::ai::guard_retaliate::AIGuardRetaliateMachine;
use crate::ai::object_registry::get_legacy_object;
use crate::ai::pathfind::Path;
use crate::ai::squad::Squad;
use crate::ai::tn_guard::{AITNGuardMachine, TNGuardStateType};
use crate::ai::{
    AiCommandInterface, AiCommandParams, GuardMode, MoodMatrixAction, PartitionFilter,
    mood_matrix_adjustment, mood_matrix_parameters, resolve_attack_priority_info_for_object,
    search_qualifiers, the_ai,
};
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::command_button::CommandButton;
use crate::common::coord::*;
use crate::common::*;
use crate::damage::DamageInfo;
use crate::helpers::{TheAudio, TheGameLogic, ThePartitionManager, get_game_logic_random_value};
use crate::locomotor::LocomotorAppearance;
use crate::modules::{
    AIUpdateInterfaceExt, BodyModuleInterfaceExt, ContainModuleInterfaceExt, ContainWant,
    ExitDoorType, FAST_AS_POSSIBLE, PhysicsBehaviorExt,
};
use crate::object::production::AIFreeToExitType;
use crate::object::registry::OBJECT_REGISTRY;
use crate::object::*;
use crate::path::PATHFIND_CELL_SIZE_F;
use crate::physics::GRAVITY;
use crate::player::PlayerType;
use crate::polygon_trigger::PolygonTrigger;
use crate::scripting::engine::get_script_engine;
use crate::state_machine::cpp_state::{CppState, cpp_transition, register_cpp_state};
use crate::state_machine::*;
use crate::team::{Team, TeamID, TheTeamFactory};
use crate::terrain::get_terrain_logic;
use crate::waypoint::{Waypoint, WaypointId};
use crate::weapon::{
    NO_MAX_SHOTS_LIMIT, Weapon, WeaponChoiceCriteria, WeaponLockType, WeaponSlotType, WeaponStatus,
};
use game_engine::common::system::GeometryType;
use generals_sim::object::ai::{
    WanderInPlace, repulsor_scan_interval, sample_wander_in_place_offset,
    try_sample_wander_in_place_offset,
};

use crate::common::INVALID_ID;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock, Weak};

#[path = "move/delete_and_evacuate.rs"]
mod delete_and_evacuate;
#[path = "move/move_to.rs"]
mod move_to;
#[path = "move/out_of_way_and_tighten.rs"]
mod out_of_way_and_tighten;
#[path = "move/repulsors.rs"]
mod repulsors;
#[path = "move/wander_in_place.rs"]
mod wander_in_place;

pub use delete_and_evacuate::{AIMoveAndDeleteState, AIMoveAndEvacuateState};
pub use move_to::AIMoveToState;
pub(crate) use move_to::{MIN_REPATH_TIME, RepathLimit};
pub use out_of_way_and_tighten::{AIMoveAndTightenState, AIMoveOutOfTheWayState};
pub use repulsors::AIMoveAwayFromRepulsorsState;
pub use wander_in_place::AIWanderInPlaceState;

impl AIStateMachine {
    pub(crate) fn restore_repulsor_movement_sound(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        world: &mut dyn AiWorld,
    ) -> Result<(), String> {
        use crate::state_machine::cpp_state::CppStateAdapter;

        let Some(id) = self.get_current_state_id().filter(|&id| {
            id == AIStateType::MoveAwayFromRepulsors as u32
                || id == AIStateType::WanderInPlace as u32
        }) else {
            return Ok(());
        };
        let state = self.base.get_state_mut(id).ok_or("restored movement state missing")?;
        let state = state.as_mut() as &mut dyn std::any::Any;
        let movement = if id == AIStateType::MoveAwayFromRepulsors as u32 {
            &mut state
                .downcast_mut::<CppStateAdapter<AIMoveAwayFromRepulsorsState>>()
                .ok_or("restored repulsor movement state has the wrong implementation")?
                .inner_mut()
                .base
        } else {
            &mut state
                .downcast_mut::<CppStateAdapter<AIWanderInPlaceState>>()
                .ok_or("restored wander state has the wrong implementation")?
                .inner_mut()
                .base
        };
        // Both original derived states call AIInternalMoveToState::loadPostProcess.
        movement.start_move_sound_with_world(owner, world)
    }
}
