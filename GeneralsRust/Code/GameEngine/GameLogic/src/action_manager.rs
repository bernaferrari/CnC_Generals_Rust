//! ActionManager bridge for GameLogic object validation.
//!
//! Implements targeted C++ parity checks (starting with canPickUpPrisoner).

#[cfg(test)]
use crate::ai::CommandSourceType;
#[cfg(test)]
use crate::attack::{ATTACKRESULT_NOT_POSSIBLE, AbleToAttackType, CanAttackResult};
#[cfg(test)]
use crate::common::{DisabledType, KindOf, ObjectID, Relationship};
#[cfg(test)]
use crate::helpers::ThePartitionManager;
#[cfg(test)]
use crate::modules::SpecialPowerModuleInterface;
#[cfg(test)]
use crate::object::Object;
#[cfg(test)]
use crate::object::special_power_types::SpecialPowerType;
#[cfg(test)]
use crate::weapon::{DamageType, WeaponSlotType};
#[cfg(test)]
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanEnterType {
    CheckCapacity,
    DontCheckCapacity,
    CombatDropInto,
}

/// GameLogic-facing ActionManager entrypoint (matches C++ TheActionManager usage).
pub struct TheActionManager;

/// Legacy-compatible alias (matches C++ ActionManager usage sites).
pub type ActionManager = TheActionManager;

pub use self::executor::{GameLogicActionExecutor, get_rts_action_manager};

mod combat;
mod entry_garrison;
mod executor;
mod helpers;
mod infiltration;
mod special_powers;
mod support;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "action_attack_order_tests.rs"]
mod attack_order_tests;
