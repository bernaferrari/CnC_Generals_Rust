#![allow(
    deprecated,
    unused_imports,
    dead_code,
    hidden_glob_reexports,
    ambiguous_glob_reexports
)]

//! Legacy AI states and adapters for the parent state machine.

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

/// AI state machine goals and temporary state.
#[derive(Debug, Default)]
pub(super) struct AIStateMachineData {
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
    pub(crate) fn clear(&mut self) {
        self.base.clear();
    }

    pub(crate) fn set_state(&mut self, id: u32) -> StateReturnType {
        if self.base.is_locked() {
            return StateReturnType::Blocked;
        }
        if id == AIStateType::Idle as u32 {
            self.clear();
            return StateReturnType::Continue;
        }
        let states = [
            AIStateType::AttackObject,
            AIStateType::ForceAttackObject,
            AIStateType::AttackAndFollowObject,
            AIStateType::AttackPosition,
        ];
        let Some(state) = states.into_iter().find(|state| *state as u32 == id) else {
            return StateReturnType::Failure;
        };
        match self.start_attack(state, None) {
            Ok(()) => StateReturnType::Continue,
            Err(_) => StateReturnType::Failure,
        }
    }

    pub(crate) fn set_goal_object(&mut self, obj_id: ObjectID) {
        let goal = attack_machine::resolve_goal(self.base, obj_id);
        self.base.set_goal_object(goal.as_ref().map(Arc::downgrade));
    }

    pub(crate) fn set_goal_position(&mut self, pos: Coord3D) {
        self.base.set_goal_position(pos);
    }

    pub(crate) fn set_temporary_state(
        &mut self,
        _new_state_id: u32,
        _frame_limit: u32,
    ) -> StateReturnType {
        StateReturnType::Continue
    }

    pub(crate) fn ai_do_command(
        &mut self,
        params: &AiCommandParams,
    ) -> Result<(), crate::ai::AiError> {
        let state = match params.cmd {
            AiCommandType::AttackObject => AIStateType::AttackObject,
            AiCommandType::ForceAttackObject => AIStateType::ForceAttackObject,
            AiCommandType::AttackPosition => AIStateType::AttackPosition,
            AiCommandType::Idle => {
                if self.base.is_locked() {
                    return Err(crate::ai::AiError::LockFailed);
                }
                self.clear();
                return Ok(());
            }
            _ => return Err(crate::ai::AiError::InvalidCommand),
        };
        self.start_attack(state, Some(params))
    }

    pub(crate) fn get_current_state_id(&self) -> Option<u32> {
        self.base.get_current_state_id()
    }

    pub(crate) fn get_goal_object(&self) -> Option<Arc<RwLock<Object>>> {
        attack_machine::resolve_goal(self.base, self.get_goal_object_id())
    }

    pub(crate) fn get_goal_object_id(&self) -> ObjectID {
        self.base.get_goal_object_id()
    }

    pub(crate) fn get_goal_position(&self) -> Option<Coord3D> {
        Some(self.base.get_goal_position())
    }

    pub(crate) fn is_busy(&self) -> bool {
        !self.is_idle()
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.get_current_state_id().is_none()
    }

    pub(crate) fn is_in_attack_state(&self) -> bool {
        !self.is_idle() && self.base.is_in_attack_state()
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

    pub(crate) fn get_goal_squad(&self) -> Option<&Arc<Squad>> {
        self.data.goal_squad.as_ref()
    }

    pub(crate) fn get_goal_waypoint(&self) -> Option<&Arc<Waypoint>> {
        self.data.goal_waypoint.as_ref()
    }
}

/// Parent AI state machine. Attack orders share the same driver as nested states.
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

    pub fn clear(&mut self) {
        self.driver().clear();
    }

    pub fn update(&mut self) -> StateReturnType {
        if self.is_idle() {
            return StateReturnType::Success;
        }
        let Some(owner) = self.base.get_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner) = owner.try_read() else {
            return StateReturnType::Blocked;
        };
        let Some(world) = owner.owning_world_services() else {
            return StateReturnType::Failure;
        };
        drop(owner);
        self.base
            .update_with_owner_at_frame(&mut (), world.logic_frame())
    }

    pub fn get_current_state_id(&self) -> Option<u32> {
        self.base.get_current_state_id()
    }

    pub fn get_goal_position(&self) -> Option<Coord3D> {
        Some(self.base.get_goal_position())
    }

    pub fn set_state(&mut self, id: u32) -> StateReturnType {
        self.driver().set_state(id)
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
        self.driver().set_goal_object(obj_id);
    }

    pub fn set_goal_position(&mut self, pos: Coord3D) {
        self.base.set_goal_position(pos);
    }

    pub fn get_goal_object(&self) -> Option<Arc<RwLock<Object>>> {
        attack_machine::resolve_goal(&self.base, self.get_goal_object_id())
    }

    pub fn get_goal_object_id(&self) -> ObjectID {
        self.base.get_goal_object_id()
    }

    pub fn is_idle(&self) -> bool {
        self.get_current_state_id().is_none()
    }

    pub fn is_busy(&self) -> bool {
        !self.is_idle()
    }

    pub fn is_in_attack_state(&self) -> bool {
        !self.is_idle() && self.base.is_in_attack_state()
    }

    pub fn is_in_guard_idle_state(&self) -> bool {
        self.base.is_in_guard_idle_state()
    }

    pub fn get_goal_waypoint(&self) -> Option<&Arc<Waypoint>> {
        self.data.goal_waypoint.as_ref()
    }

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
}

impl AiCommandInterface for AIStateMachine {
    fn ai_do_command(&mut self, params: &AiCommandParams) -> Result<(), crate::ai::AiError> {
        self.driver().ai_do_command(params)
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

pub use attack_machine::AIAttackObjectState;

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

pub mod helpers {
    use super::*;

    pub(crate) fn resolve_waypoint_by_id(_id: WaypointId) -> Option<Arc<Waypoint>> {
        None
    }
}

pub mod attack_machine;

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
    }

    impl_noop_state!(AIFollowPathState, base.base);
}

pub use attack_machine::{AttackExitConditionsInterface, AttackStateMachine, AttackSubStateId};
pub use follow_path::AIFollowPathState;
