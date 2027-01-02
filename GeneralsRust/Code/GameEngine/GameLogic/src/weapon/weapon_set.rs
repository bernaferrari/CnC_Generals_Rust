//! WeaponSet Management System
//!
//! This module provides weapon set management functionality matching the C++ implementation,
//! including weapon selection, locking, bonus coordination, and multi-weapon targeting logic.

use super::{ WeaponSlotType, WeaponStatus, WeaponTemplate,
};
use crate::common::WEAPONSLOT_COUNT;
use game_engine::common::system::kind_of::KindOfMask;
use std::cmp::Reverse;
use std::sync::Arc;

#[path = "weapon_selection.rs"]
mod weapon_selection;
#[path = "weapon_set_able.rs"]
mod weapon_set_able;

pub(crate) use generals_sim::weapon::WeaponLockType;
pub(crate) use generals_sim::weapon::WeaponSetFlags;
pub(crate) use generals_sim::weapon::WeaponSetType;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;

    #[test]
    fn object_weapon_queries_follow_sparse_slots_and_lock_changes() {
        let mut object = Object::new_test(42, 100.0);
        let slot = WeaponSlotType::Secondary;
        let mut template = WeaponTemplate::new("Sidearm".into());
        template.damage_type = DamageType::SmallArms;
        template.primary_damage = 10.0;
        assert!(!object.has_any_weapon());
        assert!(!object.is_out_of_ammo());
        let mut base = WeaponTemplateSet::new();
        base.weapon_templates[slot as usize] = Some(Arc::new(template));
        object.weapon_set.add_weapon_template_set(base);
        let mut disarmed = WeaponTemplateSet::new();
        disarmed.conditions.set(WeaponSetType::PlayerUpgrade);
        object.weapon_set.add_weapon_template_set(disarmed);
        object.refresh_weapon_set().unwrap();
        assert!(object.get_current_weapon().is_none());
        assert!(object.has_any_weapon());
        assert!(object.has_any_damage_weapon());
        assert!(object.has_weapon_to_deal_damage_type(DamageType::SmallArms));
        assert!(!object.has_weapon_to_deal_damage_type(DamageType::Flame));
        assert!(object.set_weapon_lock(slot, WeaponLockType::LockedTemporarily));
        assert_eq!(object.get_current_weapon().unwrap().0.get_name(), "Sidearm");
        object.release_weapon_lock(WeaponLockType::LockedTemporarily);
        assert!(!object.weapon_set.is_current_weapon_locked());
        object.set_weapon_set_flag(WeaponSetType::PlayerUpgrade);
        assert!(object.weapon_set.weapons.is_none());
        assert!(!object.has_any_weapon());
        assert!(!object.has_any_damage_weapon());
        assert!(object.get_current_weapon().is_none());
    }

    #[test]
    fn typed_sets_resolve_in_the_owner_and_refresh_only_on_a_different_match() {
        use crate::weapon::{WeaponBonus, WeaponStore};
        use game_engine::thing::thing_template::ThingTemplate;

        let slot = WeaponSlotType::Secondary;
        let mut template = ThingTemplate::new();
        let mut base = EngineWeaponTemplateSet::new();
        base.set_weapon_template_name(slot as usize, Some("sidearm".into()));
        template.add_weapon_template_set(base);
        let mut upgrade = EngineWeaponTemplateSet::new();
        upgrade
            .types_mut()
            .set(WeaponSetType::PlayerUpgrade as usize, true);
        upgrade.set_weapon_template_name(slot as usize, Some("Rifle".into()));
        upgrade.set_weapon_lock_shared_across_sets(true);
        template.add_weapon_template_set(upgrade);
        let mut object = Object::new_test_from_template(
            19,
            100.0,
            crate::helpers::adapt_owned_thing_template(Arc::new(template)),
        );
        let owner = crate::system::engine_stores::new_world_services();
        object.bind_owner_world_for_test(&owner);
        let mut store = WeaponStore::new();
        let mut sidearm = WeaponTemplate::new("Sidearm".into());
        sidearm.clip_size = 3;
        sidearm.is_shows_ammo_pips = true;
        store.add_weapon_template(sidearm);
        store.add_weapon_template(WeaponTemplate::new("Rifle".into()));
        *owner.weapon_store().write() = Some(store);

        object.run_on_create();
        assert_eq!(object.get_ammo_pip_info(), (3, 3));
        assert!(object.set_weapon_lock(slot, WeaponLockType::LockedPermanently));
        let weapon = object.get_weapon_in_slot_mut(slot).unwrap();
        weapon.commit_accepted_shot(0, &WeaponBonus::new(), |lo, _| lo);
        object.refresh_weapon_set().unwrap();
        object.set_weapon_set_flag(WeaponSetType::Hero);
        assert_eq!(object.get_ammo_pip_info(), (3, 2));
        assert!(object.weapon_set.is_current_weapon_locked());

        object.set_weapon_set_flag(WeaponSetType::PlayerUpgrade);
        assert!(object.test_weapon_set_flag(WeaponSetType::PlayerUpgrade));
        assert_eq!(object.get_current_weapon().unwrap().0.get_name(), "Rifle");
        assert!(object.weapon_set.is_current_weapon_locked());
        object.clear_weapon_set_flag(WeaponSetType::PlayerUpgrade);
        assert!(!object.weapon_set.is_current_weapon_locked());
        assert!(object.get_current_weapon().is_none());
        assert_eq!(object.get_ammo_pip_info(), (3, 3));
    }

    #[test]
    fn shared_reload_copies_the_last_slots_clock_without_copying_ammo() {
        use crate::weapon::WeaponBonus;

        let mut object = Object::new_test(91, 100.0);
        let mut set = WeaponTemplateSet::new();
        set.is_reload_time_shared = true;
        for (index, size, reload) in [(0, 7, 4), (2, 3, 12)] {
            let mut gun = WeaponTemplate::new(format!("Weapon{index}"));
            gun.clip_size = size;
            gun.clip_reload_time = reload;
            gun.min_delay_between_shots = 6;
            gun.max_delay_between_shots = 6;
            set.weapon_templates[index] = Some(Arc::new(gun));
        }
        object.weapon_set.add_weapon_template_set(set);
        object.refresh_weapon_set().unwrap();
        assert!(object.set_weapon_lock(WeaponSlotType::Primary, WeaponLockType::LockedPermanently));
        assert!(
            object.set_weapon_lock(WeaponSlotType::Tertiary, WeaponLockType::LockedTemporarily)
        );
        object.release_weapon_lock(WeaponLockType::NotLocked);
        object.release_weapon_lock(WeaponLockType::LockedTemporarily);
        assert!(object.weapon_set.is_current_weapon_locked());
        let (weapon, slot) = object.get_current_weapon().unwrap();
        assert_eq!(slot, WeaponSlotType::Primary);
        assert_eq!(weapon.get_remaining_ammo_at(0), 7);
        object
            .get_weapon_in_slot_mut(slot)
            .unwrap()
            .commit_accepted_shot(0, &WeaponBonus::new(), |lo, _| lo);
        object.weapon_set.share_reload_from(slot);
        let peer = object.get_weapon_in_slot(WeaponSlotType::Tertiary).unwrap();
        assert_eq!(peer.peek_status_at(5), WeaponStatus::BetweenFiringShots);
        assert_eq!(peer.get_remaining_ammo_at(5), 3);
        assert_eq!(
            object
                .get_current_weapon()
                .unwrap()
                .0
                .get_remaining_ammo_at(5),
            6
        );
        object.reload_all_ammo(false).unwrap();
        assert_eq!(object.weapon_set.most_ready_at(6), 50);
        for weapon in object.weapon_set.equipped() {
            assert_eq!(weapon.peek_status_at(11), WeaponStatus::ReloadingClip);
            assert_eq!(weapon.peek_status_at(12), WeaponStatus::ReadyToFire);
        }
        object.reload_all_ammo(true).unwrap();
        assert_eq!(object.get_most_percent_ready_to_fire_any_weapon(), 100);
        assert_eq!(
            object
                .get_current_weapon()
                .unwrap()
                .0
                .get_remaining_ammo_at(0),
            7
        );
    }

    #[test]
    fn template_selection_prefers_overlap_then_fewer_missing_flags_then_authored_order() {
        let mut weapons = WeaponSet::new();
        let mut available = WeaponSetFlags::new();
        available.set(WeaponSetType::Veteran);
        let mut partial = WeaponTemplateSet::new();
        partial.conditions = available;
        partial.conditions.set(WeaponSetType::Hero);
        weapons.add_weapon_template_set(WeaponTemplateSet::new());
        weapons.add_weapon_template_set(partial);
        let selected = weapons.find_weapon_template_set(&available).unwrap();
        assert!(std::ptr::eq(selected, &weapons.weapon_template_sets[1]));
        let mut exact = WeaponTemplateSet::new();
        exact.conditions = available;
        weapons.add_weapon_template_set(exact.clone());
        weapons.add_weapon_template_set(exact);
        let selected = weapons.find_weapon_template_set(&available).unwrap();
        assert!(std::ptr::eq(selected, &weapons.weapon_template_sets[2]));
    }
}
