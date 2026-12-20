use super::*;

pub(super) fn last_damage_overrides_nemesis(
    last_damage_source: ObjectID,
    existing_nemesis: ObjectID,
) -> ObjectID {
    if last_damage_source != crate::common::INVALID_ID {
        last_damage_source
    } else {
        existing_nemesis
    }
}

/// Stubbed attack aggressor state.
#[derive(Debug)]
pub struct AIGuardAttackAggressorState {
    base: GuardState,
    exit_conditions: ExitConditions,
    is_attacking: bool,
    pub(super) attack_state: Option<AIAttackObjectState>,
}

impl AIGuardAttackAggressorState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardAttackAggressor"),
            exit_conditions: ExitConditions::new(),
            is_attacking: false,
            attack_state: None,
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

pub(super) fn guard_attack_aggressor_condition(
    _state: &dyn StateImplementation,
    _user_data: &StateTransitionUserData,
) -> bool {
    false
}
