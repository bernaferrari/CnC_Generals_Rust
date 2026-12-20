//! Stubbed TurretAI state implementations (signatures preserved for callers).
use super::*;

macro_rules! stub_turret_state {
    ($name:ident) => {
        #[derive(Debug)]
        pub struct $name {
            id: StateId,
        }

        impl $name {
            pub fn new(_machine: &StateMachine, _name: &str) -> Self {
                Self { id: 0 }
            }
        }

        impl StateImplementation for $name {
            fn update(&mut self) -> StateReturnType {
                StateReturnType::Continue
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

stub_turret_state!(TurretAIIdleState);
stub_turret_state!(TurretAIIdleScanState);
stub_turret_state!(TurretAIAimTurretState);
stub_turret_state!(TurretAIRecenterTurretState);
stub_turret_state!(TurretAIHoldTurretState);
