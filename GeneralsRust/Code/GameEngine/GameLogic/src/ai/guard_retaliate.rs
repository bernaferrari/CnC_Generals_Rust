//! Stubbed AIGuardRetaliate module (signatures preserved for callers).

use crate::ai::states::AttackExitConditionsInterface;
use crate::common::*;
use crate::object::Object;
use crate::state_machine::*;
use std::sync::{RwLock, Weak};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardRetaliateStateType {
    Inner = 5000,
    Idle = 5001,
    Outer = 5002,
    Return = 5003,
    GetCrate = 5004,
    AttackAggressor = 5005,
}

#[derive(Debug, Clone)]
pub struct GuardRetaliateExitConditions {
    _unused: (),
}

pub mod guard_retaliate_exit_conditions {
    pub const ATTACK_EXIT_IF_OUTSIDE_RADIUS: u32 = 0x01;
    pub const ATTACK_EXIT_IF_EXPIRED_DURATION: u32 = 0x02;
    pub const ATTACK_EXIT_IF_NO_UNIT_FOUND: u32 = 0x04;
}

impl GuardRetaliateExitConditions {
    pub fn new() -> Self {
        Self { _unused: () }
    }

    pub fn should_exit(&self, _machine: &StateMachine) -> bool {
        false
    }

    pub fn set_conditions(&mut self, _conditions: u32) {}
    pub fn set_center(&mut self, _center: Coord3D) {}
    pub fn set_radius_sqr(&mut self, _radius_sqr: f32) {}
    pub fn set_attack_give_up_frame(&mut self, _frame: u32) {}
}

impl AttackExitConditionsInterface for GuardRetaliateExitConditions {
    fn should_exit(&self, machine: &StateMachine) -> bool {
        GuardRetaliateExitConditions::should_exit(self, machine)
    }
}

#[derive(Debug)]
pub struct AIGuardRetaliateMachine {
    position_to_guard: Coord3D,
    nemesis_to_attack: ObjectID,
}

impl AIGuardRetaliateMachine {
    pub fn new(_owner: Weak<RwLock<Object>>) -> Self {
        Self {
            position_to_guard: Coord3D::new(0.0, 0.0, 0.0),
            nemesis_to_attack: INVALID_ID,
        }
    }

    pub fn is_idle(&self) -> bool {
        false
    }

    pub fn get_position_to_guard(&self) -> &Coord3D {
        &self.position_to_guard
    }

    pub fn set_target_position_to_guard(&mut self, pos: &Coord3D) {
        self.position_to_guard = *pos;
    }

    pub fn set_nemesis_id(&mut self, id: ObjectID) {
        self.nemesis_to_attack = id;
    }

    pub fn get_nemesis_id(&self) -> ObjectID {
        self.nemesis_to_attack
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    pub(crate) fn init_default_state_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn set_state(&mut self, _state: GuardRetaliateStateType) -> StateReturnType {
        StateReturnType::Failure
    }

    pub(crate) fn set_state_with_ai(
        &mut self,
        _state: GuardRetaliateStateType,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub(crate) fn finish_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) {
    }

    pub fn is_in_attack_state(&self) -> bool {
        false
    }

    pub fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    pub(crate) fn update_with_ai(
        &mut self,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn get_std_guard_range(_obj_id: ObjectID) -> f32 {
        0.0
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

macro_rules! stub_retaliate_state {
    ($name:ident $(, $($extra:tt)*)?) => {
        #[derive(Debug)]
        pub struct $name {
            id: StateId,
        }

        impl $name {
            pub fn new(_machine: &StateMachine) -> Self {
                Self { id: 0 }
            }
            $($($extra)*)?
        }

        impl StateImplementation for $name {
            fn update(&mut self) -> StateReturnType {
                StateReturnType::Failure
            }
            fn get_name(&self) -> &str {
                stringify!($name)
            }
            fn get_id(&self) -> StateId {
                self.id
            }
            fn set_id(&mut self, id: StateId) {
                self.id = id;
            }
        }
    };
}

stub_retaliate_state!(
    AIGuardRetaliateInnerState,
    pub fn is_attack(&self) -> bool {
        false
    }
);
stub_retaliate_state!(
    AIGuardRetaliateIdleState,
    pub fn is_guard_idle(&self) -> bool {
        false
    }
);
stub_retaliate_state!(
    AIGuardRetaliateOuterState,
    pub fn is_attack(&self) -> bool {
        false
    }
);
stub_retaliate_state!(AIGuardRetaliateReturnState);
stub_retaliate_state!(AIGuardRetaliatePickUpCrateState);
stub_retaliate_state!(
    AIGuardRetaliateAttackAggressorState,
    pub fn is_attack(&self) -> bool {
        false
    }
);
