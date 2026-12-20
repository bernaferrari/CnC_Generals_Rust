use super::*;

/// Stubbed inner guard state.
#[derive(Debug)]
pub struct AIGuardInnerState {
    base: GuardState,
    exit_conditions: ExitConditions,
    is_attacking: bool,
    pub(super) attack_state: Option<AIAttackObjectState>,
}

impl AIGuardInnerState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardInner"),
            exit_conditions: ExitConditions::new(),
            is_attacking: false,
            attack_state: None,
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
    exit_conditions: ExitConditions,
    is_attacking: bool,
    pub(super) attack_state: Option<AIAttackObjectState>,
}

impl AIGuardOuterState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardOuter"),
            exit_conditions: ExitConditions::new(),
            is_attacking: false,
            attack_state: None,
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
