use super::*;

/// Stubbed attack aggressor state.
#[derive(Debug)]
pub struct AIGuardAttackAggressorState {
    base: GuardState,
    is_attacking: bool,
}

impl AIGuardAttackAggressorState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardAttackAggressor"),
            is_attacking: false,
        }
    }

    pub fn is_attack(&self) -> bool {
        self.is_attacking
    }
}

impl StateImplementation for AIGuardAttackAggressorState {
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

