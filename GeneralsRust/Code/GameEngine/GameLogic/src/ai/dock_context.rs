//! Borrowed execution of the dock's owned state and queue position.
//!
//! C++ child states reach these fields through AIDockMachine*. The Rust
//! machine lends one context for the complete enter/update/transition chain.

use super::*;
use crate::state_machine::StateImplementation;
use std::any::Any;

#[derive(Debug)]
pub(super) struct DockContext {
    pub(super) approach_position: i32,
}

impl Default for DockContext {
    fn default() -> Self {
        Self {
            approach_position: -1,
        }
    }
}

pub(super) trait DockState: std::fmt::Debug + Send + Sync + 'static {
    fn base_state(&self) -> &State;
    fn base_state_mut(&mut self) -> &mut State;
    fn move_helper(&mut self) -> Option<&mut AIInternalMoveToState> {
        None
    }
    fn dock_on_enter(
        &mut self,
        context: &mut DockContext,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String>;
    fn dock_on_update(
        &mut self,
        context: &mut DockContext,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String>;
    fn dock_on_exit(
        &mut self,
        exit: StateExitType,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(), String>;
    fn dock_after_exit(
        &mut self,
        _exit: StateExitType,
        _ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn dock_unlocks_on_exit(&self) -> bool {
        self.dock_locks_machine()
    }
    fn dock_locks_machine(&self) -> bool {
        false
    }
}

