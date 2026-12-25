//! Legacy weapon types tied to GameLogic coordinates and status conversions.

use crate::common::Coord3D;

pub use generals_sim::weapon::WeaponDamageStatus as ObjectStatusTypes;

pub use generals_sim::weapon::{Coord2D, WEAPON_AFFECTS_MASK_NAMES, WEAPON_BONUS_CONDITION_COUNT, WEAPON_BONUS_NAMES, WEAPON_COLLIDE_MASK_NAMES, WeaponAffectsMask, WeaponAntiMask, WeaponBonus, WeaponBonusConditionFlags, WeaponBonusConditionType, WeaponBonusField, WeaponBonusSet, WeaponCollideMask, WeaponPrefireType, WeaponReloadType};

/// Historic weapon damage tracking
#[derive(Debug, Clone)]
pub struct HistoricWeaponDamageInfo {
    pub frame: u32,
    pub location: Coord3D,
}

impl HistoricWeaponDamageInfo {
    pub fn new(frame: u32, location: Coord3D) -> Self {
        Self { frame, location }
    }
}

pub use generals_sim::weapon::WeaponSlotType;

/// Veterancy levels
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VeterancyLevel {
    Regular = 0,
    Veteran = 1,
    Elite = 2,
    Heroic = 3,
}

// damage_system now re-exports canonical types from crate::damage,
// so no From<> conversion impls needed between the two.

pub use generals_sim::error::WeaponError;
pub use generals_sim::weapon::WeaponFireStatus as WeaponStatus;

/// Object type for scatter calculations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectType {
    Infantry,
    Vehicle,
    Structure,
    Projectile,
    Unknown,
}
