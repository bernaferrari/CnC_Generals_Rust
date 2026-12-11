//! Weapon bonus composition decisions from C++ `Weapon::computeBonus`.
//!
//! Hosts own the live object, container, player difficulty, and session
//! content state. They supply those facts at the moment of firing; this module
//! owns the C++ flag-composition and global/extra bonus ordering.

use super::{WeaponBonus, WeaponBonusConditionFlags, WeaponBonusSet};

/// Container facts read from C++ `source->getContainedBy()->getContain()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponBonusContainerFacts {
    /// `ContainModuleInterface::isWeaponBonusPassedToPassengers`.
    pub passes_to_passengers: bool,
    /// The container object's own `getWeaponBonusCondition` mask.
    pub condition_flags: WeaponBonusConditionFlags,
}

/// Facts consumed by C++ `Weapon::computeBonus` (Weapon.cpp:1797-1816).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeaponBonusCompositionFacts {
    /// `source->getWeaponBonusCondition()` at this exact use.
    pub source_condition_flags: WeaponBonusConditionFlags,
    /// The caller-supplied projectile detonation or launch extra flags.
    pub extra_bonus_flags: WeaponBonusConditionFlags,
    /// Present only when the source is contained. The decision to inherit is
    /// still owned here through `passes_to_passengers`.
    pub container: Option<WeaponBonusContainerFacts>,
}

/// Compose the effective condition mask exactly as Weapon.cpp:1800-1810:
/// source bits, caller extra bits, then the contained object's bits only when
/// its contain module passes weapon bonuses to passengers.
#[inline]
pub fn compose_weapon_bonus_condition_flags(
    facts: WeaponBonusCompositionFacts,
) -> WeaponBonusConditionFlags {
    let mut flags = facts.source_condition_flags;
    flags.union(facts.extra_bonus_flags);
    if let Some(container) = facts.container {
        if container.passes_to_passengers {
            flags.union(container.condition_flags);
        }
    }
    flags
}

/// Append the already composed condition mask in C++ order: the session
/// GameData set first, then the firing weapon template's extra set
/// (Weapon.cpp:1812-1816). Each set itself iterates ascending condition
/// indexes (Weapon.cpp:3494-3505), and each entry adds field deltas rather
/// than multiplying (Weapon.cpp:3463-3468).
#[inline]
pub fn compute_weapon_bonus_from_composed_flags(
    flags: WeaponBonusConditionFlags,
    global_bonus_set: Option<&WeaponBonusSet>,
    weapon_extra_bonus_set: Option<&WeaponBonusSet>,
) -> WeaponBonus {
    let mut bonus = WeaponBonus::new();
    if flags.is_empty() {
        return bonus;
    }
    if let Some(global) = global_bonus_set {
        global.append_bonuses(flags, &mut bonus);
    }
    if let Some(extra) = weapon_extra_bonus_set {
        extra.append_bonuses(flags, &mut bonus);
    }
    bonus
}

/// C++ `Weapon::computeBonus` (Weapon.cpp:1797-1816).
#[inline]
pub fn compute_weapon_bonus(
    facts: WeaponBonusCompositionFacts,
    global_bonus_set: Option<&WeaponBonusSet>,
    weapon_extra_bonus_set: Option<&WeaponBonusSet>,
) -> WeaponBonus {
    compute_weapon_bonus_from_composed_flags(
        compose_weapon_bonus_condition_flags(facts),
        global_bonus_set,
        weapon_extra_bonus_set,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::{WeaponBonusConditionType, WeaponBonusField};

    fn bonus(field: WeaponBonusField, value: f32) -> WeaponBonus {
        let mut bonus = WeaponBonus::new();
        bonus.set_field(field, value);
        bonus
    }

    fn set(
        condition: WeaponBonusConditionType,
        field: WeaponBonusField,
        value: f32,
    ) -> WeaponBonusSet {
        let mut set = WeaponBonusSet::new();
        set.set_bonus(condition, bonus(field, value));
        set
    }

    fn facts(
        source: WeaponBonusConditionFlags,
        container: Option<WeaponBonusContainerFacts>,
    ) -> WeaponBonusCompositionFacts {
        WeaponBonusCompositionFacts {
            source_condition_flags: source,
            extra_bonus_flags: WeaponBonusConditionFlags::new(),
            container,
        }
    }

    #[test]
    fn composes_source_extra_and_inherited_container_flags() {
        let mut source = WeaponBonusConditionFlags::new();
        source.set(WeaponBonusConditionType::Horde);
        let mut inherited = WeaponBonusConditionFlags::new();
        inherited.set(WeaponBonusConditionType::Enthusiastic);
        let mut extra = WeaponBonusConditionFlags::new();
        extra.set(WeaponBonusConditionType::PlayerUpgrade);
        let mut input = facts(
            source,
            Some(WeaponBonusContainerFacts {
                passes_to_passengers: true,
                condition_flags: inherited,
            }),
        );
        input.extra_bonus_flags = extra;

        let composed = compose_weapon_bonus_condition_flags(input);
        assert!(composed.has(WeaponBonusConditionType::Horde));
        assert!(composed.has(WeaponBonusConditionType::Enthusiastic));
        assert!(composed.has(WeaponBonusConditionType::PlayerUpgrade));
    }

    #[test]
    fn container_bits_are_not_inherited_without_pass_through() {
        let mut inherited = WeaponBonusConditionFlags::new();
        inherited.set(WeaponBonusConditionType::Enthusiastic);
        let composed = compose_weapon_bonus_condition_flags(facts(
            WeaponBonusConditionFlags::new(),
            Some(WeaponBonusContainerFacts {
                passes_to_passengers: false,
                condition_flags: inherited,
            }),
        ));
        assert!(!composed.has(WeaponBonusConditionType::Enthusiastic));
    }

    #[test]
    fn global_then_extra_sets_append_field_deltas() {
        let mut flags = WeaponBonusConditionFlags::new();
        flags.set(WeaponBonusConditionType::Horde);
        flags.set(WeaponBonusConditionType::PlayerUpgrade);
        let global = set(
            WeaponBonusConditionType::Horde,
            WeaponBonusField::RateOfFire,
            3.0,
        );
        let extra = set(
            WeaponBonusConditionType::PlayerUpgrade,
            WeaponBonusField::Damage,
            1.5,
        );
        let bonus = compute_weapon_bonus(facts(flags, None), Some(&global), Some(&extra));
        assert_eq!(bonus.get_field(WeaponBonusField::RateOfFire), 3.0);
        assert_eq!(bonus.get_field(WeaponBonusField::Damage), 1.5);
        assert_eq!(bonus.get_field(WeaponBonusField::Range), 1.0);
    }

    #[test]
    fn same_condition_in_global_and_extra_composes_additively_in_order() {
        let mut flags = WeaponBonusConditionFlags::new();
        flags.set(WeaponBonusConditionType::Veteran);
        let global = set(
            WeaponBonusConditionType::Veteran,
            WeaponBonusField::Damage,
            1.1,
        );
        let extra = set(
            WeaponBonusConditionType::Veteran,
            WeaponBonusField::Damage,
            1.2,
        );
        let bonus = compute_weapon_bonus(facts(flags, None), Some(&global), Some(&extra));
        // 1.0 + (1.1 - 1.0) + (1.2 - 1.0), not multiplication.
        assert!((bonus.get_field(WeaponBonusField::Damage) - 1.3).abs() < 1e-6);
    }
}
