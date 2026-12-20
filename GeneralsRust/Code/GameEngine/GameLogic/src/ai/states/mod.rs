#![allow(
    deprecated,
    unused_imports,
    dead_code,
    hidden_glob_reexports,
    ambiguous_glob_reexports
)]

//! Slim zero-logic stub for `ai::states`.
//!
//! Heavyweight state implementations were deleted while preserving every
//! externally referenced type, enum, field, trait, and method signature.
//! `attack_machine.rs` and `attack_entry_aim.rs` remain unmounted on disk
//! solely for `object/object_combat.rs` `#[cfg(test)]` `include_str!` checks.

use std::sync::{Arc, Mutex, RwLock, Weak};

use crate::ai::pathfind::Path;
use crate::ai::squad::Squad;
use crate::ai::{AiCommandInterface, AiCommandParams};
use crate::command_button::CommandButton;
use crate::common::{Bool, CommandSourceType, Coord3D, INVALID_ID, ObjectID};
use crate::damage::DamageInfo;
use crate::object::Object;
use crate::polygon_trigger::PolygonTrigger;
use crate::state_machine::cpp_state::CppState;
use crate::state_machine::*;
use crate::team::Team;
use crate::waypoint::{Waypoint, WaypointId};
use crate::weapon::Weapon;

/// AI state types (exact C++ ordering preserved).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AIStateType {
    Idle,
    MoveTo,
    FollowWaypointPathAsTeam,
    FollowWaypointPathAsIndividuals,
    FollowWaypointPathAsTeamExact,
    FollowWaypointPathAsIndividualsExact,
    FollowPath,
    FollowExitProductionPath,
    Wait,
    AttackPosition,
    AttackObject,
    ForceAttackObject,
    AttackAndFollowObject,
    Dead,
    Dock,
    Enter,
    Guard,
    Hunt,
    Wander,
    Panic,
    AttackSquad,
    GuardTunnelNetwork,
    GetRepaired,
    MoveOutOfTheWay,
    MoveAndTighten,
    MoveAndEvacuate,
    MoveAndEvacuateAndExit,
    MoveAndDelete,
    AttackArea,
    HackInternet,
    AttackMoveTo,
    AttackFollowWaypointPathAsIndividuals,
    AttackFollowWaypointPathAsTeam,
    FaceObject,
    FacePosition,
    RappelInto,
    CombatDrop,
    Exit,
    PickUpCrate,
    MoveAwayFromRepulsors,
    WanderInPlace,
    Busy,
    ExitInstantly,
    GuardRetaliate,
}

impl From<AIStateType> for u32 {
    fn from(state: AIStateType) -> Self {
        state as u32
    }
}

pub type AICommandType = crate::ai::AiCommandType;
pub type AiCommandType = AICommandType;

/// AI command parameters.
pub struct AICommandParms {
    pub cmd: AICommandType,
    pub cmd_source: CommandSourceType,
    pub pos: Coord3D,
    pub obj: ObjectID,
    pub other_obj: ObjectID,
    pub team: Option<Arc<RwLock<Team>>>,
    pub waypoint: Option<Arc<Waypoint>>,
    pub polygon: Option<Arc<PolygonTrigger>>,
    pub int_value: i32,
    pub damage: DamageInfo,
    pub command_button: Option<Arc<CommandButton>>,
    pub command_button_name: String,
    pub path: Option<Arc<Mutex<Path>>>,
    pub coords: Vec<Coord3D>,
}

impl AICommandParms {
    pub fn new(cmd: AICommandType, cmd_source: CommandSourceType) -> Self {
        Self {
            cmd,
            cmd_source,
            pos: Coord3D::new(0.0, 0.0, 0.0),
            obj: INVALID_ID,
            other_obj: INVALID_ID,
            team: None,
            waypoint: None,
            polygon: None,
            int_value: 0,
            damage: DamageInfo::new(),
            command_button: None,
            command_button_name: String::new(),
            path: None,
            coords: Vec::new(),
        }
    }
}

/// Storage for AI command parameters (for serialization).
pub struct AICommandParmsStorage {
    pub cmd: AICommandType,
    pub cmd_source: CommandSourceType,
    pub pos: Coord3D,
    pub obj: ObjectID,
    pub other_obj: ObjectID,
    pub team_name: String,
    pub coords: Vec<Coord3D>,
    pub waypoint: Option<Arc<Waypoint>>,
    pub polygon: Option<Arc<PolygonTrigger>>,
    pub int_value: i32,
    pub damage: DamageInfo,
    pub command_button: Option<Arc<CommandButton>>,
    pub command_button_name: String,
    pub path: Option<Arc<Mutex<Path>>>,
}

impl AICommandParmsStorage {
    pub fn store(&mut self, parms: &AICommandParms) {
        self.cmd = parms.cmd;
        self.cmd_source = parms.cmd_source;
        self.pos = parms.pos;
        self.obj = parms.obj;
        self.other_obj = parms.other_obj;
        self.team_name = String::new();
        self.coords = parms.coords.clone();
        self.waypoint = parms.waypoint.clone();
        self.polygon = parms.polygon.clone();
        self.int_value = parms.int_value;
        self.damage = parms.damage.clone();
        self.command_button = parms.command_button.clone();
        self.command_button_name = parms.command_button_name.clone();
        self.path = parms.path.clone();
    }
}

/// Full attack command emitted by native terminal callbacks.
#[derive(Debug)]
pub(crate) struct TerminalAttackCommand {
    params: AiCommandParams,
}

impl TerminalAttackCommand {
    pub(crate) fn params(&self) -> &AiCommandParams {
        &self.params
    }
}

#[derive(Debug, Clone)]
pub(crate) struct TemporaryLifecycleObservation {
    pub(crate) phase: &'static str,
    pub(crate) callback_state: u32,
    pub(crate) published_temporary: Option<u32>,
    pub(crate) ordinary_state: Option<u32>,
    pub(crate) path_index: Option<i32>,
    pub(crate) through_units: Option<bool>,
    pub(crate) current_victim: Option<ObjectID>,
}

#[derive(Debug, Default)]
pub(super) struct AIStateMachineData {
    #[cfg(test)]
    observations: Vec<TemporaryLifecycleObservation>,
    goal_path: Vec<Coord3D>,
    goal_waypoint: Option<Arc<Waypoint>>,
    pending_goal_waypoint_name: Option<String>,
    goal_squad: Option<Arc<Squad>>,
    goal_polygon: Option<Arc<PolygonTrigger>>,
    temporary_state_id: Option<u32>,
    temporary_state_frame_end: u32,
}

/// Short-lived mutable loan of the native AI machine's control and data.
pub(crate) struct AIStateMachineDriver<'a> {
    base: &'a mut StateMachine,
    data: &'a mut AIStateMachineData,
}

impl<'a> AIStateMachineDriver<'a> {
    pub(super) fn new(base: &'a mut StateMachine, data: &'a mut AIStateMachineData) -> Self {
        Self { base, data }
    }
}

impl AIStateMachineDriver<'_> {
    pub(crate) fn clear(&mut self) {}

    pub(crate) fn clear_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        Ok(())
    }

    pub(crate) fn reset_to_default_state(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn set_state(&mut self, _new_state_id: u32) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn set_state_with_ai(
        &mut self,
        _new_state_id: u32,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn set_goal_object(&mut self, obj_id: ObjectID) {
        self.base.set_goal_object_by_id(Some(obj_id));
    }

    pub(crate) fn set_goal_position(&mut self, pos: Coord3D) {
        self.base.set_goal_position(pos);
    }

    pub(crate) fn set_goal_path(&mut self, _path: &[Coord3D]) {}

    pub(crate) fn install_follow_exit_path(&mut self, _path: &[Coord3D]) {}

    pub(crate) fn add_to_goal_path(&mut self, _path_point: &Coord3D) {}

    pub(crate) fn set_goal_waypoint(&mut self, _waypoint: Option<Arc<Waypoint>>) {}

    pub(crate) fn set_goal_team(&mut self, _team: &Arc<RwLock<Team>>) {}

    pub(crate) fn set_goal_squad(&mut self, _squad: Option<Arc<Squad>>) {}

    pub(crate) fn set_goal_polygon(&mut self, _polygon: Option<Arc<PolygonTrigger>>) {}

    pub(crate) fn set_temporary_state(
        &mut self,
        _new_state_id: u32,
        _frame_limit: u32,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn enter_temporary_with_ai(
        &mut self,
        _new_state_id: u32,
        _frame_limit: u32,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn ai_do_command(&mut self, _params: &AiCommandParams) -> Result<(), crate::ai::AiError> {
        Ok(())
    }

    pub(crate) fn ai_do_command_with_ai(
        &mut self,
        _params: &AiCommandParams,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), crate::ai::AiError> {
        Ok(())
    }

    pub(crate) fn get_current_state_id(&self) -> Option<u32> {
        self.base.get_current_state_id()
    }

    pub(crate) fn get_current_state_name(&self) -> String {
        String::new()
    }

    pub(crate) fn get_goal_object(&self) -> Option<Arc<RwLock<Object>>> {
        None
    }

    pub(crate) fn get_goal_object_id(&self) -> ObjectID {
        self.base.get_goal_object_id()
    }

    pub(crate) fn get_goal_path_size(&self) -> usize {
        self.data.goal_path.len()
    }

    pub(crate) fn get_goal_position(&self) -> Option<Coord3D> {
        Some(self.base.get_goal_position())
    }

    pub(crate) fn get_temporary_state(&self) -> Option<u32> {
        self.data.temporary_state_id
    }

    pub(crate) fn is_attack_state(&self) -> bool {
        self.base.is_in_attack_state()
    }

    pub(crate) fn is_busy(&self) -> bool {
        false
    }

    pub(crate) fn is_idle(&self) -> bool {
        false
    }

    pub(crate) fn is_in_attack_state(&self) -> bool {
        self.base.is_in_attack_state()
    }

    pub(crate) fn is_in_guard_idle_state(&self) -> bool {
        self.base.is_in_guard_idle_state()
    }

    pub(crate) fn is_locked(&self) -> bool {
        self.base.is_locked()
    }

    pub(crate) fn lock(&mut self) {
        self.base.lock();
    }

    pub(crate) fn unlock(&mut self) {
        self.base.unlock();
    }

    pub(crate) fn get_goal_path_position(&self, i: usize) -> Option<&Coord3D> {
        self.data.goal_path.get(i)
    }

    pub(crate) fn get_goal_squad(&self) -> Option<&Arc<Squad>> {
        self.data.goal_squad.as_ref()
    }

    pub(crate) fn get_goal_waypoint(&self) -> Option<&Arc<Waypoint>> {
        self.data.goal_waypoint.as_ref()
    }
}

/// Stubbed AI state machine preserving exact external fields and method signatures.
#[derive(Debug)]
pub struct AIStateMachine {
    pub(crate) base: StateMachine,
    pub(super) data: AIStateMachineData,
}

impl AIStateMachine {
    pub(crate) fn driver(&mut self) -> AIStateMachineDriver<'_> {
        AIStateMachineDriver::new(&mut self.base, &mut self.data)
    }

    pub fn new(owner: Weak<RwLock<Object>>, name: &str) -> Self {
        Self {
            base: StateMachine::new(Some(owner), name),
            data: AIStateMachineData::default(),
        }
    }

    pub(crate) fn define_ai_states(&mut self) {}

    pub(crate) fn notify_state_machine_changed(&self) {}

    pub fn clear(&mut self) {}

    pub(crate) fn clear_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        Ok(())
    }

    pub fn reset_to_default_state(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    pub fn get_current_state_id(&self) -> Option<u32> {
        self.base.get_current_state_id()
    }

    pub fn get_goal_position(&self) -> Option<Coord3D> {
        Some(self.base.get_goal_position())
    }

    pub fn set_state(&mut self, _new_state_id: u32) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn set_state_with_ai(
        &mut self,
        _new_state_id: u32,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub fn lock(&mut self) {
        self.base.lock();
    }

    pub fn unlock(&mut self) {
        self.base.unlock();
    }

    pub fn is_locked(&self) -> bool {
        self.base.is_locked()
    }

    pub fn set_goal_object(&mut self, obj_id: ObjectID) {
        self.base.set_goal_object_by_id(Some(obj_id));
    }

    pub fn set_goal_position(&mut self, pos: Coord3D) {
        self.base.set_goal_position(pos);
    }

    pub fn get_goal_object(&self) -> Option<Arc<RwLock<Object>>> {
        None
    }

    pub fn get_goal_object_id(&self) -> ObjectID {
        self.base.get_goal_object_id()
    }

    pub fn is_idle(&self) -> bool {
        false
    }

    pub(crate) fn updates_idle_state(&mut self) -> bool {
        false
    }

    pub fn is_busy(&self) -> bool {
        false
    }

    pub fn is_attack_state(&self) -> bool {
        self.base.is_in_attack_state()
    }

    pub fn is_in_attack_state(&self) -> bool {
        self.base.is_in_attack_state()
    }

    pub fn is_in_guard_idle_state(&self) -> bool {
        self.base.is_in_guard_idle_state()
    }

    pub fn set_goal_path(&mut self, _path: &[Coord3D]) {}

    pub fn install_follow_exit_path(&mut self, _path: &[Coord3D]) {}

    pub fn add_to_goal_path(&mut self, _path_point: &Coord3D) {}

    pub fn get_goal_path_position(&self, i: usize) -> Option<&Coord3D> {
        self.data.goal_path.get(i)
    }

    pub fn get_goal_path_size(&self) -> usize {
        self.data.goal_path.len()
    }

    pub(crate) fn stage_loaded_goal_waypoint(
        &self,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<Option<Option<Arc<Waypoint>>>, String> {
        Ok(None)
    }

    pub(crate) fn commit_loaded_goal_waypoint(&mut self, _staged: Option<Option<Arc<Waypoint>>>) {}

    pub fn set_goal_waypoint(&mut self, _waypoint: Option<Arc<Waypoint>>) {}

    pub fn get_goal_waypoint(&self) -> Option<&Arc<Waypoint>> {
        self.data.goal_waypoint.as_ref()
    }

    pub fn set_goal_team(&mut self, _team: &Arc<RwLock<Team>>) {}

    pub fn set_goal_squad(&mut self, _squad: Option<Arc<Squad>>) {}

    pub fn set_goal_polygon(&mut self, _polygon: Option<Arc<PolygonTrigger>>) {}

    pub fn get_goal_squad(&self) -> Option<&Arc<Squad>> {
        self.data.goal_squad.as_ref()
    }

    pub fn set_temporary_state(
        &mut self,
        _new_state_id: u32,
        _frame_limit: u32,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    #[cfg(test)]
    pub(crate) fn temporary_lifecycle_observations(&self) -> &[TemporaryLifecycleObservation] {
        &self.data.observations
    }

    #[cfg(test)]
    pub(crate) fn temporary_frame_end_for_test(&self) -> u32 {
        self.data.temporary_state_frame_end
    }

    pub fn get_temporary_state(&self) -> Option<u32> {
        self.data.temporary_state_id
    }

    pub(crate) fn update_state_machine<A: StateMachineAI + ?Sized>(
        &mut self,
        _ai: &mut A,
        _after_body: impl FnMut(&mut AIStateMachineDriver<'_>, &mut A, &mut dyn std::any::Any),
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn update_with_synchronous_commands<A: StateMachineAI + ?Sized>(
        &mut self,
        _ai: &mut A,
        _dispatch: impl FnMut(
            &mut AIStateMachineDriver<'_>,
            &mut A,
            TerminalAttackCommand,
        ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>,
    ) -> Result<StateReturnType, Box<dyn std::error::Error + Send + Sync>> {
        Ok(StateReturnType::Continue)
    }

    pub fn get_current_state_name(&self) -> String {
        String::new()
    }

    pub(crate) fn ai_do_command_with_ai(
        &mut self,
        _params: &AiCommandParams,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), crate::ai::AiError> {
        Ok(())
    }
}

impl AiCommandInterface for AIStateMachine {
    fn ai_do_command(&mut self, _params: &AiCommandParams) -> Result<(), crate::ai::AiError> {
        Ok(())
    }
}

macro_rules! impl_noop_state {
    ($ty:ty, $($field:ident).+) => {
        impl StateImplementation for $ty {
            fn update(&mut self) -> StateReturnType {
                StateReturnType::Continue
            }
        }

        impl CppState for $ty {
            fn base_state(&self) -> &State {
                &self $(. $field)+
            }

            fn base_state_mut(&mut self) -> &mut State {
                &mut self $(. $field)+
            }

            fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
                Ok(StateReturnType::Continue)
            }

            fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
                Ok(StateReturnType::Continue)
            }

            fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
                Ok(())
            }
        }
    };
}

/// Stubbed `AIMoveToState` preserving fields used by embedded states and tests.
#[derive(Debug)]
pub struct AIMoveToState {
    pub(crate) base: State,
    pub(crate) goal_position: Coord3D,
    pub(crate) preset_owner: Option<Arc<RwLock<Object>>>,
}

impl AIMoveToState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIMoveTo"),
            goal_position: Coord3D::new(0.0, 0.0, 0.0),
            preset_owner: None,
        }
    }
}

impl_noop_state!(AIMoveToState, base);

/// Stubbed `AIAttackObjectState`.
#[derive(Debug)]
pub struct AIAttackObjectState {
    pub(crate) base: State,
    pub(crate) target_id: ObjectID,
    pub(crate) preset_owner: Option<Arc<RwLock<Object>>>,
    pub(crate) preset_goal_id: ObjectID,
}

impl AIAttackObjectState {
    pub fn new(machine: &StateMachine, _force_attack: Bool, _follow_target: Bool) -> Self {
        Self {
            base: State::new(machine, "AIAttackObject"),
            target_id: INVALID_ID,
            preset_owner: None,
            preset_goal_id: INVALID_ID,
        }
    }
}

impl_noop_state!(AIAttackObjectState, base);

/// Stubbed `AIPickUpCrateState`.
#[derive(Debug)]
pub struct AIPickUpCrateState {
    pub(crate) base: AIMoveToState,
    pub(crate) goal_position: Coord3D,
    pub(crate) preset_goal_id: ObjectID,
}

impl AIPickUpCrateState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: AIMoveToState::new(machine),
            goal_position: Coord3D::new(0.0, 0.0, 0.0),
            preset_goal_id: INVALID_ID,
        }
    }
}

impl_noop_state!(AIPickUpCrateState, base.base);

/// Stubbed `AIEnterState`.
#[derive(Debug)]
pub struct AIEnterState {
    pub(crate) base: AIMoveToState,
    pub(crate) goal_position: Coord3D,
    pub(crate) preset_owner: Option<Arc<RwLock<Object>>>,
    pub(crate) preset_goal_id: ObjectID,
}

impl AIEnterState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: AIMoveToState::new(machine),
            goal_position: Coord3D::new(0.0, 0.0, 0.0),
            preset_owner: None,
            preset_goal_id: INVALID_ID,
        }
    }

    pub(crate) fn is_within_goal_border(_owner: &Object, _goal: &Object) -> bool {
        false
    }
}

impl_noop_state!(AIEnterState, base.base);

/// Stubbed `AIIdleState`.
#[derive(Debug)]
pub struct AIIdleState {
    pub(crate) base: State,
}

impl AIIdleState {
    pub fn new(machine: &StateMachine, _should_look_for_targets: bool) -> Self {
        Self {
            base: State::new(machine, "AIIdle"),
        }
    }
}

impl_noop_state!(AIIdleState, base);

/// Stubbed `AIBusyState`.
#[derive(Debug)]
pub struct AIBusyState {
    pub(crate) base: State,
}

impl AIBusyState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIBusy"),
        }
    }
}

impl_noop_state!(AIBusyState, base);

pub mod helpers {
    use super::*;

    pub(crate) fn resolve_waypoint_by_id(_id: WaypointId) -> Option<Arc<Waypoint>> {
        None
    }
}

pub mod attack_machine {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AttackSubStateId {
        PursueTarget = 0,
        ApproachTarget = 1,
        AimAtTarget = 2,
        FireWeapon = 3,
    }

    pub trait AttackExitConditionsInterface: Send + Sync {
        fn should_exit(&self, machine: &StateMachine) -> bool;
    }

    pub struct AttackStateMachine {
        pub(crate) base: StateMachine,
        pub(crate) exit_conditions: Option<Box<dyn AttackExitConditionsInterface>>,
        pub(crate) follow: Bool,
        pub(crate) attacking_object: Bool,
        pub(crate) force_attacking: Bool,
    }

    impl std::fmt::Debug for AttackStateMachine {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("AttackStateMachine")
                .field("base", &self.base)
                .field("follow", &self.follow)
                .field("attacking_object", &self.attacking_object)
                .field("force_attacking", &self.force_attacking)
                .finish()
        }
    }

    impl AttackStateMachine {
        pub fn new(
            owner: Weak<RwLock<Object>>,
            name: &str,
            follow: Bool,
            attacking_object: Bool,
            force_attacking: Bool,
        ) -> Self {
            Self {
                base: StateMachine::new(Some(owner), name),
                exit_conditions: None,
                follow,
                attacking_object,
                force_attacking,
            }
        }

        pub fn should_exit_attack(&self) -> bool {
            false
        }

        pub fn set_goal_object(&mut self, obj_id: Option<ObjectID>) {
            self.base.set_goal_object_by_id(obj_id);
        }

        pub fn get_goal_object_id(&self) -> ObjectID {
            self.base.get_goal_object_id()
        }

        pub fn set_goal_position(&mut self, pos: Coord3D) {
            self.base.set_goal_position(pos);
        }

        pub fn init_default_state(&mut self) -> StateReturnType {
            StateReturnType::Continue
        }

        pub(crate) fn init_default_state_with_ai(
            &mut self,
            _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        ) -> StateReturnType {
            StateReturnType::Continue
        }

        pub fn set_state(&mut self, _state: AttackSubStateId) -> StateReturnType {
            StateReturnType::Continue
        }

        pub fn update(&mut self) -> StateReturnType {
            StateReturnType::Continue
        }

        pub(crate) fn update_with_exit_conditions(
            &mut self,
            _conditions: &dyn AttackExitConditionsInterface,
        ) -> StateReturnType {
            StateReturnType::Continue
        }

        pub(crate) fn update_with_exit_conditions_and_ai(
            &mut self,
            _conditions: &dyn AttackExitConditionsInterface,
            _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        ) -> StateReturnType {
            StateReturnType::Continue
        }

        pub fn update_with_ai(
            &mut self,
            _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        ) -> StateReturnType {
            StateReturnType::Continue
        }

        pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            Ok(())
        }

        pub fn load_post_process(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    pub(crate) fn seed_team_target_if_attack_common(_team: &mut Team, _victim_id: ObjectID) {}

    pub(crate) fn attack_can_pursue(_source: &Object, _weapon: &Weapon, _victim: &Object) -> bool {
        false
    }
}

pub mod follow_path {
    use super::*;

    #[derive(Debug)]
    pub struct AIFollowPathState {
        pub(crate) base: AIMoveToState,
        pub(crate) path: Vec<Coord3D>,
    }

    impl AIFollowPathState {
        pub fn new(machine: &StateMachine, _follow_exit_production: bool) -> Self {
            Self {
                base: AIMoveToState::new(machine),
                path: Vec::new(),
            }
        }

        pub fn set_path(&mut self, path: Vec<Coord3D>) {
            self.path = path;
        }

        pub fn append_path(&mut self, pos: Coord3D) {
            self.path.push(pos);
        }

        pub fn set_ignore_object_id(&mut self, _object_id: Option<ObjectID>) {}
    }

    impl_noop_state!(AIFollowPathState, base.base);

    #[derive(Debug)]
    pub struct AIFollowExitProductionPathState {
        pub(crate) base: AIFollowPathState,
    }

    impl AIFollowExitProductionPathState {
        pub fn new(machine: &StateMachine) -> Self {
            Self {
                base: AIFollowPathState::new(machine, true),
            }
        }

        pub fn set_path(&mut self, path: Vec<Coord3D>) {
            self.base.set_path(path);
        }

        pub fn append_path(&mut self, pos: Coord3D) {
            self.base.append_path(pos);
        }
    }

    impl_noop_state!(AIFollowExitProductionPathState, base.base.base);
}

pub mod waypoint {
    use super::*;

    #[derive(Debug, Default)]
    pub(crate) struct FollowWaypointPathCore;

    impl FollowWaypointPathCore {
        pub(crate) fn resolve_loaded_waypoints(
            &mut self,
            _runtime: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    #[derive(Debug)]
    pub struct AIFollowWaypointPathAsTeamState {
        pub(crate) base: State,
        pub(crate) core: FollowWaypointPathCore,
    }

    impl AIFollowWaypointPathAsTeamState {
        pub fn new(machine: &StateMachine) -> Self {
            Self {
                base: State::new(machine, "AIFollowWaypointPathAsTeam"),
                core: FollowWaypointPathCore,
            }
        }
    }

    impl_noop_state!(AIFollowWaypointPathAsTeamState, base);

    #[derive(Debug)]
    pub struct AIFollowWaypointPathAsIndividualsState {
        pub(crate) base: State,
        pub(crate) core: FollowWaypointPathCore,
    }

    impl AIFollowWaypointPathAsIndividualsState {
        pub fn new(machine: &StateMachine) -> Self {
            Self {
                base: State::new(machine, "AIFollowWaypointPathAsIndividuals"),
                core: FollowWaypointPathCore,
            }
        }
    }

    impl_noop_state!(AIFollowWaypointPathAsIndividualsState, base);

    #[derive(Debug)]
    pub struct AIFollowWaypointPathAsTeamExactState {
        pub(crate) base: State,
    }

    impl AIFollowWaypointPathAsTeamExactState {
        pub fn new(machine: &StateMachine) -> Self {
            Self {
                base: State::new(machine, "AIFollowWaypointPathAsTeamExact"),
            }
        }

        pub(crate) fn resolve_last_waypoint(
            &mut self,
            _ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    impl_noop_state!(AIFollowWaypointPathAsTeamExactState, base);

    #[derive(Debug)]
    pub struct AIFollowWaypointPathAsIndividualsExactState {
        pub(crate) base: State,
    }

    impl AIFollowWaypointPathAsIndividualsExactState {
        pub fn new(machine: &StateMachine) -> Self {
            Self {
                base: State::new(machine, "AIFollowWaypointPathAsIndividualsExact"),
            }
        }

        pub(crate) fn resolve_last_waypoint(
            &mut self,
            _ai: Option<&dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    impl_noop_state!(AIFollowWaypointPathAsIndividualsExactState, base);
}

pub use attack_machine::{AttackExitConditionsInterface, AttackStateMachine, AttackSubStateId};
pub(crate) use attack_machine::seed_team_target_if_attack_common;
pub use follow_path::{AIFollowExitProductionPathState, AIFollowPathState};
pub use waypoint::{
    AIFollowWaypointPathAsIndividualsExactState, AIFollowWaypointPathAsIndividualsState,
    AIFollowWaypointPathAsTeamExactState, AIFollowWaypointPathAsTeamState,
};
