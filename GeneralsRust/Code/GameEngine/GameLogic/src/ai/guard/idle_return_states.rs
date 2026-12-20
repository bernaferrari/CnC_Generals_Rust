use super::*;

/// Stubbed idle guard state.
#[derive(Debug)]
pub struct AIGuardIdleState {
    base: GuardState,
}

impl AIGuardIdleState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardIdleState"),
        }
    }

    pub fn is_guard_idle(&self) -> bool {
        true
    }
}

impl StateImplementation for AIGuardIdleState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    fn is_guard_idle(&self) -> bool {
        true
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}

/// Stubbed return guard state.
#[derive(Debug)]
pub struct AIGuardReturnState {
    base: GuardState,
    pub(super) move_helper: AIInternalMoveToState,
}

impl AIGuardReturnState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardReturn"),
            move_helper: AIInternalMoveToState::new_with_owner_id(
                machine.get_owner_id(),
                "AIGuardReturn".to_string(),
            ),
        }
    }
}

impl StateImplementation for AIGuardReturnState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}

/// Stubbed pick-up-crate guard state.
#[derive(Debug)]
pub struct AIGuardPickUpCrateState {
    base: GuardState,
    pub(super) crate_state: Option<AIPickUpCrateState>,
}

impl AIGuardPickUpCrateState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardPickUpCrate"),
            crate_state: None,
        }
    }
}

impl StateImplementation for AIGuardPickUpCrateState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}
