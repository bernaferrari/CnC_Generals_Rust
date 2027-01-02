//! C++ `Weapon::computeBonus` (Weapon.cpp:1797-1816).


use generals_sim::weapon::{
    WeaponBonusCompositionFacts, WeaponBonusContainerFacts, compose_weapon_bonus_condition_flags,
    compute_weapon_bonus_from_composed_flags,
};

use super::helpers::{ObjectId, map_common_bonus_flags};
use super::masks_enums::{WeaponBonus, WeaponBonusConditionFlags};
use super::weapon_instance::Weapon;

impl Weapon {
    /// Gather source + container + global + template extra bonuses.
    pub(crate) fn compute_bonus(
        &self,
        source: ObjectId,
        extra_bonus_flags: WeaponBonusConditionFlags,
    ) -> WeaponBonus {
        let mut source_condition_flags = WeaponBonusConditionFlags::new();
        let mut container_facts = None;
        

        let flags = compose_weapon_bonus_condition_flags(WeaponBonusCompositionFacts {
            source_condition_flags,
            extra_bonus_flags,
            container: container_facts,
        });
        self.bonus_from_flags(flags)
    }

    /// Same bonus math as `compute_bonus`, but the caller already holds the object.
    pub(crate) fn bonus_from_flags(&self, flags: WeaponBonusConditionFlags) -> WeaponBonus {
        let world = crate::system::engine_stores::try_active_services();
        self.bonus_from_supplied_flags(flags, world.as_ref().map(|w| w.global_weapon_bonus_set()))
    }

    /// Original bonus composition, with effective match definitions supplied.
    /// The source/container flags are resolved by their canonical owner first.
    pub(crate) fn bonus_from_supplied_flags(
        &self,
        flags: WeaponBonusConditionFlags,
        global: Option<&super::masks_enums::WeaponBonusSet>,
    ) -> WeaponBonus {
        compute_weapon_bonus_from_composed_flags(flags, global, self.template.extra_bonus.as_ref())
    }
}
