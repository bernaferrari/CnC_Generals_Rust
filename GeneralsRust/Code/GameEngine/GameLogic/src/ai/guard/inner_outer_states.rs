use super::*;

/// Stubbed inner guard state.
#[derive(Debug)]
pub struct AIGuardInnerState {
    base: GuardState,
    is_attacking: bool,
}

impl AIGuardInnerState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardInner"),
            is_attacking: false,
        }
    }

    pub fn is_attack(&self) -> bool {
        self.is_attacking
    }
}

impl StateImplementation for AIGuardInnerState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    fn is_attack(&self) -> bool {
        self.is_attacking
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

/// Stubbed outer guard state.
#[derive(Debug)]
pub struct AIGuardOuterState {
    base: GuardState,
    is_attacking: bool,
}

impl AIGuardOuterState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardOuter"),
            is_attacking: false,
        }
    }

    pub fn is_attack(&self) -> bool {
        self.is_attacking
    }
}

impl StateImplementation for AIGuardOuterState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    fn is_attack(&self) -> bool {
        self.is_attacking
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
