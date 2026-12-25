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
    owner_id: ObjectID,
    current_angle: f32,
    current_pitch: f32,
    natural_angle: f32,
    natural_pitch: f32,
    turn_rate: f32,
    recenter_time: u32,
    min_idle_scan_interval: u32,
    max_idle_scan_interval: u32,
    min_idle_scan_angle: f32,
    max_idle_scan_angle: f32,
    sleep_until: u32,
    did_fire: bool,
    turrets_linked_cached: bool,
    attack_ok_cached: bool,
    enabled: bool,
    inter_turret_delay: u32,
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

    pub fn turret(&self) -> &TurretAI {
        self.turret
            .as_ref()
            .expect("turret loaned via take_turret without restore")
    }

    pub fn take_turret(&mut self) -> Option<TurretAI> {
        self.turret.take()
    }

}

