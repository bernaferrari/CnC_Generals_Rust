//! Legacy weapon types tied to GameLogic coordinates and status conversions.


pub(crate) use generals_sim::weapon::WeaponDamageStatus as ObjectStatusTypes;

pub(crate) use generals_sim::weapon::Coord2D;
pub(crate) use generals_sim::weapon::WeaponAffectsMask;
pub(crate) use generals_sim::weapon::WeaponAntiMask;
pub(crate) use generals_sim::weapon::WeaponBonus;
pub(crate) use generals_sim::weapon::WeaponBonusConditionFlags;
pub(crate) use generals_sim::weapon::WeaponBonusConditionType;
pub(crate) use generals_sim::weapon::WeaponBonusField;
pub(crate) use generals_sim::weapon::WeaponBonusSet;
pub(crate) use generals_sim::weapon::WeaponCollideMask;
pub(crate) use generals_sim::weapon::WeaponPrefireType;
pub(crate) use generals_sim::weapon::WeaponReloadType;

pub(crate) use generals_sim::weapon::WeaponSlotType;

// damage_system now re-exports canonical types from crate::damage,
// so no From<> conversion impls needed between the two.

pub(crate) use generals_sim::weapon::WeaponFireStatus as WeaponStatus;

