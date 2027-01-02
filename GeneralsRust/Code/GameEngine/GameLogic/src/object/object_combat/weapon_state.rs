//! Object-facing weapon and armor queries. Equipped slots and locks belong to [`WeaponSet`].

use super::*;

use crate::system::engine_stores::WorldServices;
use crate::weapon::{WeaponBonus, map_common_bonus_flags};
use game_engine::common::common_services::{LogicRandom, ReceivingLogicRandom};
use generals_sim::weapon::{
    WeaponBonusCompositionFacts, WeaponBonusContainerFacts, compose_weapon_bonus_condition_flags,
};

/// Gather the source and carrier once, before mutably borrowing any weapon.
/// This object may already be write-locked by the caller.
struct WeaponContext {
    world: Option<Arc<WorldServices>>,
    flags: crate::weapon::WeaponBonusConditionFlags,
}

impl WeaponContext {
    fn new(source: &Object) -> Self {
        let world = source.owning_world_services();
        let container = source
            .get_contained_by()
            .filter(|id| *id != source.id)
            .and_then(|id| {
                let owner = world.as_ref()?.object_registry().get_object(id)?;
                let carrier = owner.try_read().ok()?;
                let contain = carrier.get_contain()?;
                let guard = contain.try_lock().ok()?;
                Some(WeaponBonusContainerFacts {
                    passes_to_passengers: guard.passes_weapon_bonus_to_passengers(),
                    condition_flags: map_common_bonus_flags(carrier.get_weapon_bonus_condition()),
                })
            });
        let flags = compose_weapon_bonus_condition_flags(WeaponBonusCompositionFacts {
            source_condition_flags: map_common_bonus_flags(source.get_weapon_bonus_condition()),
            extra_bonus_flags: crate::weapon::WeaponBonusConditionFlags::new(),
            container,
        });
        Self { world, flags }
    }

    fn bonus(&self, weapon: &Weapon) -> WeaponBonus {
        weapon.bonus_from_supplied_flags(
            self.flags,
            self.world.as_ref().map(|w| w.global_weapon_bonus_set()),
        )
    }

    fn random(&self, lo: i32, hi: i32) -> i32 {
        // Detached objects have no simulation RNG and must not borrow another world's stream.
        self.world.as_ref().map_or(lo, |world| {
            ReceivingLogicRandom::new(world.common()).next_int(lo, hi)
        })
    }
}

impl Object {

    pub(crate) fn get_weapon_bonus_condition(&self) -> WeaponBonusConditionFlags {
        self.weapon_bonus_condition
    }

    pub(crate) fn set_weapon_bonus_condition(&mut self, condition: WeaponBonusConditionType) {
        self.update_weapon_bonus_condition(condition, true);
    }

    pub(crate) fn clear_weapon_bonus_condition(&mut self, condition: WeaponBonusConditionType) {
        self.update_weapon_bonus_condition(condition, false);
    }

    fn update_weapon_bonus_condition(
        &mut self,
        condition: WeaponBonusConditionType,
        enabled: bool,
    ) {
        let mask = WeaponBonusConditionFlags::for_condition(condition);
        if self.weapon_bonus_condition.contains(mask) == enabled {
            return;
        }
        self.weapon_bonus_condition.set(mask, enabled);
        if !self.has_any_weapon() {
            return;
        }

        let context = WeaponContext::new(self);
        let frame = context
            .world
            .as_ref()
            .map_or(0, |world| world.logic_frame());
        self.weapon_set.update_reload_clocks(|weapon, _| {
            weapon.adjust_reload_at(frame, &context.bonus(weapon), |lo, hi| {
                context.random(lo, hi)
            })
        });
    }

    pub(crate) fn get_weapon_in_weapon_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.get_weapon_in_slot(slot)
    }

    pub(crate) fn has_any_weapon(&self) -> bool {
        self.weapon_set.has_any_weapon()
    }

    pub(crate) fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapon_set.get_weapon_in_slot(slot)
    }

    pub(crate) fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapon_set.get_weapon_in_slot_mut(slot)
    }
}


// WeaponSet.cpp:324. Each slot has four consecutive pose bits, plus
// one separate USING_WEAPON bit. Keep other model conditions untouched.


#[cfg(test)]
mod tests {
    use super::*;
    use crate::weapon::{WeaponBonusSet, WeaponTemplate, WeaponTemplateSet};

    #[test]
    fn bonus_changes_retime_active_shots() {
        let mut object = Object::new_test(501, 100.0);
        let mut gun = WeaponTemplate::new("BonusGun".into());
        gun.min_delay_between_shots = 10;
        gun.max_delay_between_shots = 10;
        let mut bonus = WeaponBonus::new();
        bonus.set_field(WeaponBonusField::Damage, 1.5);
        bonus.set_field(WeaponBonusField::RateOfFire, 2.0);
        let mut bonuses = WeaponBonusSet::new();
        bonuses.set_bonus(WeaponBonusConditionType::Veteran, bonus);
        gun.extra_bonus = Some(bonuses);
        let mut set = WeaponTemplateSet::new();
        set.weapon_templates[0] = Some(Arc::new(gun));
        object.weapon_set.add_weapon_template_set(set);
        object.refresh_weapon_set().unwrap();
        let gun = object.weapon_set.get_current_weapon_mut().unwrap();
        gun.commit_accepted_shot(0, &WeaponBonus::new(), |lo, _| lo);
        assert_eq!(gun.get_possible_next_shot_frame(), 10);
        object.set_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
        assert_eq!(object.weapon_bonus_multiplier(), 1.5);
        assert_eq!(
            object
                .get_current_weapon()
                .unwrap()
                .0
                .get_possible_next_shot_frame(),
            5
        );
        object.clear_weapon_bonus_condition(WeaponBonusConditionType::Veteran);
        assert_eq!(object.weapon_bonus_multiplier(), 1.0);
        assert_eq!(
            object
                .get_current_weapon()
                .unwrap()
                .0
                .get_possible_next_shot_frame(),
            10
        );
    }

    #[test]
    fn salvage_armor_flags_are_independent_of_weapon_upgrades() {
        let mut object = Object::new_test(504, 100.0);
        object.set_armor_set_flag(ArmorSetFlag::CrateUpgradeOne);
        assert!(object.test_armor_set_flag(ArmorSetFlag::CrateUpgradeOne));
        assert!(!object.test_weapon_set_flag(WeaponSetType::CrateUpgradeOne));
        object.clear_armor_set_flag(ArmorSetFlag::CrateUpgradeOne);
        assert!(!object.test_armor_set_flag(ArmorSetFlag::CrateUpgradeOne));
    }

    #[test]
    fn disarming_releases_the_weapon_pose_and_leaves_scripted_poses_alone() {
        use crate::object::drawable::{Drawable, DrawableType};
        let mut object = Object::new_test(505, 100.0);
        let drawable = Arc::new(RwLock::new(Drawable::new(
            1,
            object.id,
            "Test".into(),
            DrawableType::Animated,
        )));
        object.drawable = Some(Arc::clone(&drawable));
        let mut base = WeaponTemplateSet::new();
        base.weapon_templates[1] = Some(Arc::new(WeaponTemplate::new("Sidearm".into())));
        object.weapon_set.add_weapon_template_set(base);
        let mut disarmed = WeaponTemplateSet::new();
        disarmed.conditions.set(WeaponSetType::PlayerUpgrade);
        object.weapon_set.add_weapon_template_set(disarmed);
        object.refresh_weapon_set().unwrap();
        assert!(
            object.set_weapon_lock(WeaponSlotType::Secondary, WeaponLockType::LockedTemporarily)
        );
        object.set_firing_condition_for_current_weapon();
        assert_eq!(
            drawable.get_model_condition_flags() & WEAPON_POSES,
            Pose::FIRING_B | Pose::USING_WEAPON_B
        );
        object.set_weapon_set_flag(WeaponSetType::PlayerUpgrade);
        assert!((drawable.get_model_condition_flags() & WEAPON_POSES).is_empty());
        object.set_model_condition_state(Pose::FIRING_A);
        object.adjust_model_condition_for_weapon_status();
        assert!(
            drawable
                .get_model_condition_flags()
                .contains(Pose::FIRING_A | Pose::WEAPONSET_PLAYER_UPGRADE)
        );
    }
}
