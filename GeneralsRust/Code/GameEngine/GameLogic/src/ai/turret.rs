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
pub const DEFAULT_PITCH_RATE: f32 = 0.01;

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

    pub fn update_turret_ai(&mut self) -> StateReturnType {
        let _ = self.owner_id;
        StateReturnType::Continue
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

    pub fn turret_mut(&mut self) -> &mut TurretAI {
        self.turret
            .as_mut()
            .expect("turret loaned via take_turret without restore")
    }

    pub fn take_turret(&mut self) -> Option<TurretAI> {
        self.turret.take()
    }

    pub fn restore_turret(&mut self, turret: TurretAI) {
        self.turret = Some(turret);
    }
}

#[derive(Debug)]
pub struct TurretState {
    _unused: (),
}

impl TurretState {
    pub(super) fn new(_machine: &StateMachine, _name: &str) -> Self {
        Self { _unused: () }
    }
}

#[derive(Debug)]
pub struct TurretAIFireWeaponState {
    id: StateId,
}

impl TurretAIFireWeaponState {
    pub fn new(_machine: &StateMachine, _name: &str) -> Self {
        Self { id: 0 }
    }
}

impl StateImplementation for TurretAIFireWeaponState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }

    fn get_name(&self) -> &str {
        "TurretAIFireWeaponState"
    }

    fn get_id(&self) -> StateId {
        self.id
    }

    fn set_id(&mut self, id: StateId) {
        self.id = id;
    }

    fn is_busy(&self) -> bool {
        true
    }
}

pub fn frame_to_sleep_time(
    _frame1: u32,
    _frame2: Option<u32>,
    _frame3: Option<u32>,
    _frame4: Option<u32>,
) -> StateReturnType {
    StateReturnType::Continue
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurretTargetKind {
    None,
    Object,
    Position,
}
