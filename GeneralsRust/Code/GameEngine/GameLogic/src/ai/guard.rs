#![allow(dead_code, unused_imports)]

//! Slim zero-logic stub for `ai::guard`.
//!
//! Preserves all public and `pub(super)` types, enum discriminants, fields,
//! and method signatures. `AIGuardMachine::get_std_guard_range` remains live
//! for `GameClient`'s radius cursor overlay.

use crate::ai::states::{AIAttackObjectState, AIEnterState, AIPickUpCrateState};
use crate::ai::{GuardMode, the_ai, vision_factors};
use crate::common::{Coord3D, ObjectID};
use crate::game_logic::ai_internal_move_to_state::AIInternalMoveToState;
use crate::object::Object;
use crate::polygon_trigger::PolygonTrigger;
use crate::state_machine::*;
use std::sync::{Arc, RwLock, Weak};

mod aggressor_state;
mod idle_return_states;
mod inner_outer_states;
mod machine;
mod targeting;

pub use aggressor_state::AIGuardAttackAggressorState;
pub use idle_return_states::{AIGuardIdleState, AIGuardPickUpCrateState, AIGuardReturnState};
pub use inner_outer_states::{AIGuardInnerState, AIGuardOuterState};
pub use machine::AIGuardMachine;

/// Guard state enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardStateType {
    /// Attack anything within this area till death
    Inner = 5000,
    /// Wait till something shows up to attack
    Idle = 5001,
    /// Attack anything within this area that has been aggressive, until the timer expires
    Outer = 5002,
    /// Restore to a position within the inner circle
    Return = 5003,
    /// Pick up a crate from an enemy we killed
    GetCrate = 5004,
    /// Attack something that attacked me (that I can attack)
    AttackAggressor = 5005,
}

/// Exit conditions for attack states
#[derive(Debug, Clone)]
pub struct ExitConditions {
    /// Bitmask of conditions to consider
    conditions_to_consider: u32,
    /// Center position for radius checks
    center: Coord3D,
    /// Radius squared for distance checks
    radius_sqr: f32,
    /// Frame at which we give up attacking
    attack_give_up_frame: u32,
}

/// Exit condition flags
pub mod exit_conditions {
    pub const ATTACK_EXIT_IF_OUTSIDE_RADIUS: u32 = 0x01;
    pub const ATTACK_EXIT_IF_EXPIRED_DURATION: u32 = 0x02;
    pub const ATTACK_EXIT_IF_NO_UNIT_FOUND: u32 = 0x04;
}

/// Shared helper for guard state implementations
#[derive(Debug)]
pub struct GuardState {
    base: State,
}

impl GuardState {
    fn new(machine: &StateMachine, name: &str) -> Self {
        Self {
            base: State::new(machine, name),
        }
    }

    fn state(&self) -> &State {
        &self.base
    }

    fn state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn owner_arc(&self) -> Option<Arc<RwLock<Object>>> {
        self.base.get_machine_owner()
    }

    fn downcast_machine(owner: &mut dyn std::any::Any) -> Option<&mut AIGuardMachine> {
        owner.downcast_mut::<AIGuardMachine>()
    }
}
