//! Stubbed TurretAI module (signatures preserved for callers).

use crate::common::*;
use crate::object::registry::SharedObjectHandle;
use crate::state_machine::*;
use crate::weapon::WeaponSlotType;

mod aiming;
mod config;
mod states;
mod targeting;

pub use states::{
    TurretAIAimTurretState, TurretAIHoldTurretState, TurretAIIdleScanState, TurretAIIdleState,
    TurretAIRecenterTurretState,
};

pub const DEFAULT_TURN_RATE: f32 = 0.01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurretStateType {
    Idle,
    IdleScan,
    Aim,
    Fire,
    Recenter,
    Hold,
}

impl From<TurretStateType> for u32 {
    fn from(state: TurretStateType) -> Self {
        state as u32
    }
}

pub struct TurretAI {
    current_angle: f32,
    current_pitch: f32,
    turrets_linked_cached: bool,
    attack_ok_cached: bool,
    enabled: bool,
}

impl TurretAI {
    pub fn get_current_state_id(&self) -> Option<u32> {
        None
    }

}

pub struct TurretStateMachine {
    turret: Option<TurretAI>,
}

impl TurretStateMachine {
    pub fn new(turret: TurretAI) -> Self {
        Self {
            turret: Some(turret),
        }
    }

    pub fn turret(&self) -> Option<&TurretAI> {
        self.turret.as_ref()
    }

    pub fn take_turret(&mut self) -> Option<TurretAI> {
        self.turret.take()
    }

}

