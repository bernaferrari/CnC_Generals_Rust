//! C++ `Weapon::computeBonus` (Weapon.cpp:1797-1816).

use generals_sim::weapon::{
    WeaponBonusCompositionFacts, WeaponBonusContainerFacts, compose_weapon_bonus_condition_flags,
    compute_weapon_bonus_from_composed_flags,
};

use super::masks_enums::{WeaponBonus, WeaponBonusConditionFlags};

