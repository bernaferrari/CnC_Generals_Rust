//! C++ `Weapon::computeBonus` (Weapon.cpp:1797-1816).

use crate::helpers::TheGameLogic;
use crate::object::registry::OBJECT_REGISTRY;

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
        if let Some(source) = self.caller_source(source) {
            // Object fire already borrowed the exact source and combined the
            // passenger mask. C++ reads that same Object directly here; the
            // caller-supplied extra flags still compose in sim.
            let flags = compose_weapon_bonus_condition_flags(WeaponBonusCompositionFacts {
                source_condition_flags: source.bonus_flags,
                extra_bonus_flags,
                container: None,
            });
            return self.bonus_from_flags(flags);
        }

        let mut source_condition_flags = WeaponBonusConditionFlags::new();
        let mut container_facts = None;
        if let Some((source_flags, container_id)) = OBJECT_REGISTRY.with_object(source, |guard| {
            (
                map_common_bonus_flags(guard.get_weapon_bonus_condition()),
                guard.get_contained_by(),
            )
        }) {
            source_condition_flags = source_flags;
            if let Some(container_id) = container_id {
                container_facts = OBJECT_REGISTRY
                    .with_object(container_id, |container| {
                        let contain = container.get_contain()?;
                        let contain_guard = contain.try_lock().ok()?;
                        Some(WeaponBonusContainerFacts {
                            passes_to_passengers: contain_guard.passes_weapon_bonus_to_passengers(),
                            condition_flags: map_common_bonus_flags(
                                container.get_weapon_bonus_condition(),
                            ),
                        })
                    })
                    .flatten();
            }
        }

        let flags = compose_weapon_bonus_condition_flags(WeaponBonusCompositionFacts {
            source_condition_flags,
            extra_bonus_flags,
            container: container_facts,
        });
        self.bonus_from_flags(flags)
    }

    /// Same bonus math as `compute_bonus`, but the caller already holds the object.
    pub(crate) fn bonus_from_flags(&self, flags: WeaponBonusConditionFlags) -> WeaponBonus {
        let global = TheGameLogic::get_global_weapon_bonus_set();
        self.bonus_from_supplied_flags(flags, global.as_ref())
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

/// C++ `Weapon::computeBonus` ORs the container mask when passengers inherit it.
/// The source object is already borrowed; this only looks up the container.
pub(crate) fn container_passenger_bonus_flags(
    container_id: Option<super::helpers::ObjectId>,
) -> crate::common::types::WeaponBonusConditionFlags {
    let empty = crate::common::types::WeaponBonusConditionFlags::empty();
    let Some(container_id) = container_id else {
        return empty;
    };
    OBJECT_REGISTRY
        .with_object(container_id, |container| {
            let Some(contain) = container.get_contain() else {
                return empty;
            };
            let Ok(contain_guard) = contain.try_lock() else {
                return empty;
            };
            if !contain_guard.passes_weapon_bonus_to_passengers() {
                return empty;
            }
            container.get_weapon_bonus_condition()
        })
        .unwrap_or(empty)
}
