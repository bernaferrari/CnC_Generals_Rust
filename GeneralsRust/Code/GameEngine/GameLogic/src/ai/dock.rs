//! Stubbed AIDock module (signatures preserved for callers and `dock_context.rs`).

use std::sync::{Arc, RwLock};

use crate::common::*;
#[path = "dock_context.rs"]
mod execution;
use crate::game_logic::object::Object;
use crate::game_logic::state_machine::{StateMachine, StateReturnType};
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

    pub fn halt(&mut self) -> Result<(), String> {
        let _ = (&self.state_machine, &self.context);
        Ok(())
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

macro_rules! stub_dock_state {
    ($name:ident) => {
        #[derive(Debug)]
        pub struct $name;
    };
}

stub_dock_state!(AIDockApproachState);
stub_dock_state!(AIDockWaitForClearanceState);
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
