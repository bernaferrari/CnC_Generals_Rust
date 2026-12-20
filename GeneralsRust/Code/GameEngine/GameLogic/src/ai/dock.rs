//! Stubbed AIDock module (signatures preserved for callers and `dock_context.rs`).

use std::sync::{Arc, RwLock};

use crate::common::*;
#[path = "dock_context.rs"]
mod execution;
use crate::game_logic::ai_internal_move_to_state::AIInternalMoveToState;
use crate::game_logic::object::Object;
use crate::game_logic::state_machine::{
    State, StateConditionInfo, StateExitType, StateMachine, StateReturnType,
    StateTransitionUserData,
};
use execution::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AIDockState {
    Approach,
    WaitForClearance,
    AdvancePosition,
    MoveToEntry,
    MoveToDock,
    ProcessDock,
    MoveToExit,
    MoveToRally,
}

impl From<AIDockState> for u32 {
    fn from(state: AIDockState) -> u32 {
        match state {
            AIDockState::Approach => 0,
            AIDockState::WaitForClearance => 1,
            AIDockState::AdvancePosition => 2,
            AIDockState::MoveToEntry => 3,
            AIDockState::MoveToDock => 4,
            AIDockState::ProcessDock => 5,
            AIDockState::MoveToExit => 6,
            AIDockState::MoveToRally => 7,
        }
    }
}

#[derive(Debug)]
pub struct AIDockMachine {
    state_machine: StateMachine,
    context: DockContext,
}

impl AIDockMachine {
    pub fn new(owner: Arc<RwLock<Object>>) -> Result<Self, String> {
        Ok(Self {
            state_machine: StateMachine::new(Some(Arc::downgrade(&owner)), "AIDockMachine"),
            context: DockContext::default(),
        })
    }

    pub(crate) fn start_with_ai(
        &mut self,
        _goal_id: ObjectID,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Failure
    }

    pub(crate) fn update_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Failure
    }

    pub(crate) fn start(&mut self, _goal_id: ObjectID) -> StateReturnType {
        StateReturnType::Failure
    }

    pub(crate) fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn halt(&mut self) -> Result<(), String> {
        let _ = (&self.state_machine, &self.context);
        Ok(())
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

macro_rules! stub_dock_state {
    ($name:ident $(, $($extra:tt)*)?) => {
        #[derive(Debug)]
        pub struct $name {
            base: State,
        }

        impl $name {
            pub(crate) fn new(owner_id: ObjectID) -> Self {
                let mut base = State::with_machine(None, stringify!($name));
                base.owner_id = owner_id;
                Self { base }
            }
            $($($extra)*)?
        }

        impl DockState for $name {
            fn base_state(&self) -> &State {
                &self.base
            }

            fn base_state_mut(&mut self) -> &mut State {
                &mut self.base
            }

            fn dock_on_enter(
                &mut self,
                _context: &mut DockContext,
                _ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
            ) -> Result<StateReturnType, String> {
                Ok(StateReturnType::Failure)
            }

            fn dock_on_update(
                &mut self,
                _context: &mut DockContext,
                _ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
            ) -> Result<StateReturnType, String> {
                Ok(StateReturnType::Failure)
            }

            fn dock_on_exit(
                &mut self,
                _exit: StateExitType,
                _ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
            ) -> Result<(), String> {
                Ok(())
            }
        }
    };
}

stub_dock_state!(AIDockApproachState);
stub_dock_state!(
    AIDockWaitForClearanceState,
    fn able_to_advance(&self, _approach_position: i32) -> Result<bool, String> {
        Ok(false)
    }
);
stub_dock_state!(AIDockAdvancePositionState);
stub_dock_state!(AIDockMoveToEntryState);
stub_dock_state!(AIDockMoveToDockState);
stub_dock_state!(AIDockProcessDockState);
stub_dock_state!(AIDockMoveToExitState);
stub_dock_state!(AIDockMoveToRallyState);

#[cfg(test)]
#[path = "dock_owner_tests.rs"]
mod owner_tests;

#[cfg(test)]
pub(crate) fn with_started_test_machines(f: impl FnOnce(AIDockMachine, AIDockMachine)) {
    owner_tests::with_started_machine_pair(f);
}
