//! Stubbed AITNGuard module (signatures preserved for callers).

use crate::ai::GuardMode;
use crate::ai::states::AttackExitConditionsInterface;
use crate::common::*;
use crate::object::Object;
use crate::player::Player;
use crate::state_machine::*;
use std::sync::{RwLock, Weak};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TNGuardStateType {
    Inner = 5000,
    Idle = 5001,
    Outer = 5002,
    Return = 5003,
    GetCrate = 5004,
    AttackAggressor = 5005,
}

#[derive(Debug)]
pub struct AITNGuardMachine {
    position_to_guard: Coord3D,
    nemesis_to_attack: ObjectID,
    guard_mode: GuardMode,
}

impl AITNGuardMachine {
    pub fn new(_owner: Weak<RwLock<Object>>) -> Self {
        Self {
            position_to_guard: Coord3D::new(0.0, 0.0, 0.0),
            nemesis_to_attack: INVALID_ID,
            guard_mode: GuardMode::default(),
        }
    }

    pub fn set_guard_mode(&mut self, guard_mode: GuardMode) {
        self.guard_mode = guard_mode;
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn set_state(&mut self, _state: TNGuardStateType) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub fn is_in_attack_state(&self) -> bool {
        false
    }

    pub fn is_in_guard_idle_state(&self) -> bool {
        false
    }

    pub fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    pub fn get_std_guard_range(_obj_id: ObjectID) -> f32 {
        0.0
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

macro_rules! stub_tn_guard_state {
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

stub_tn_guard_state!(
    AITNGuardInnerState,
    pub fn is_attack(&self) -> bool {
        false
    }
    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
);
stub_tn_guard_state!(
    AITNGuardIdleState,
    pub fn is_guard_idle(&self) -> bool {
        false
    }
    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
);
stub_tn_guard_state!(
    AITNGuardOuterState,
    pub fn is_attack(&self) -> bool {
        false
    }
    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
);
stub_tn_guard_state!(
    AITNGuardReturnState,
    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
);
stub_tn_guard_state!(AITNGuardPickUpCrateState);
stub_tn_guard_state!(
    AITNGuardAttackAggressorState,
    pub fn is_attack(&self) -> bool {
        false
    }
    pub fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
);

pub fn find_best_tunnel(_owner_player: &Player, _pos: &Coord3D) -> Option<ObjectID> {
    None
}
