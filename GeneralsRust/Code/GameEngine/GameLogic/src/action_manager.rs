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


