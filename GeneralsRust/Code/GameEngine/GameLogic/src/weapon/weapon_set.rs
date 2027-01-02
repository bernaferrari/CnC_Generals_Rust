//! WeaponSet Management System
//!
//! This module provides weapon set management functionality matching the C++ implementation,
//! including weapon selection, locking, bonus coordination, and multi-weapon targeting logic.

use super::{
    Weapon, WeaponSlotType, WeaponStatus, WeaponTemplate,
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

/// Weapon template set defining weapons for specific conditions
#[derive(Debug, Clone)]
pub(crate) struct WeaponTemplateSet {
    /// Conditions when this weapon set applies
    pub(crate) conditions: WeaponSetFlags,
    /// Weapon templates for each slot
    pub(crate) weapon_templates: [Option<Arc<WeaponTemplate>>; 3], // PRIMARY, SECONDARY, TERTIARY
    /// Auto-choose mask for each weapon slot
    pub(crate) auto_choose_mask: [u32; 3],
    /// Preferred target kinds for each weapon
    pub(crate) preferred_against: [KindOfMask; 3],
    /// Whether reload time is shared across weapons
    pub(crate) is_reload_time_shared: bool,
    /// Whether weapon locks are shared across weapon sets
    pub(crate) is_weapon_lock_shared_across_sets: bool,
}

impl WeaponTemplateSet {
    pub(crate) fn new() -> Self {
        Self {
            conditions: WeaponSetFlags::new(),
            weapon_templates: [None, None, None],
            auto_choose_mask: [0xffffffff; 3], // Allow all command sources by default
            preferred_against: [KindOfMask::empty(); 3], // No preference by default
            is_reload_time_shared: false,
            is_weapon_lock_shared_across_sets: false,
        }
    }
}

impl Default for WeaponTemplateSet {
    fn default() -> Self {
        Self::new()
    }
}

/// Main weapon set managing multiple weapons and their coordination
#[derive(Debug)]
pub(crate) struct WeaponSet {
    /// Append-only, in authored order. The index survives vector growth.
    weapon_template_sets: Vec<WeaponTemplateSet>,
    selected_set: Option<usize>,
    /// Only an armed set needs per-slot ammo, barrel and shot clocks.
    weapons: Option<Box<[Option<Weapon>; WEAPONSLOT_COUNT]>>,
    conditions: WeaponSetFlags,
    /// Currently selected weapon
    current_weapon: WeaponSlotType,
    /// Current weapon lock status
    current_weapon_locked_status: WeaponLockType,
}

impl WeaponSet {
    pub(crate) fn new() -> Self {
        Self {
            selected_set: None,
            weapon_template_sets: Vec::new(),
            weapons: None,
            conditions: WeaponSetFlags::new(),
            current_weapon: WeaponSlotType::Primary,
            current_weapon_locked_status: WeaponLockType::NotLocked,
        }
    }

    fn selected_template(&self) -> Option<&WeaponTemplateSet> {
        self.weapon_template_sets.get(self.selected_set?)
    }

    pub(crate) fn find_weapon_template_set(
        &self,
        conditions: &WeaponSetFlags,
    ) -> Option<&WeaponTemplateSet> {
        Self::best_match(&self.weapon_template_sets, *conditions).map(|(_, set)| set)
    }

    /// SparseMatchFinder::findBestInfoSlow maximizes matched bits, then
    /// minimizes missing bits. On a tie the first authored set wins.
    fn best_match(
        sets: &[WeaponTemplateSet],
        conditions: WeaponSetFlags,
    ) -> Option<(usize, &WeaponTemplateSet)> {
        let available = conditions.bits();
        sets.iter().enumerate().min_by_key(|(_, set)| {
            let required = set.conditions.bits();
            (
                Reverse((required & available).count_ones()),
                (required & !available).count_ones(),
            )
        })
    }

    pub(crate) const SLOTS: [WeaponSlotType; WEAPONSLOT_COUNT] = [
        WeaponSlotType::Primary,
        WeaponSlotType::Secondary,
        WeaponSlotType::Tertiary,
    ];

    pub(crate) fn is_reload_time_shared(&self) -> bool {
        self.selected_template()
            .is_some_and(|set| set.is_reload_time_shared)
    }

    /// Reloading the set and changing a bonus visit slots in order. Each
    /// changed shared clock affects the next slot before it is evaluated.
    pub(crate) fn update_reload_clocks(
        &mut self,
        mut update: impl FnMut(&mut Weapon, bool) -> bool,
    ) {
        let shared = self.is_reload_time_shared();
        for slot in Self::SLOTS {
            let Some(weapon) = self.get_weapon_in_slot_mut(slot) else {
                continue;
            };
            if update(weapon, shared) && shared {
                // Weapon.cpp:1961 forces a clip reload even when a bonus
                // restarted a delay between shots.
                weapon.set_status(WeaponStatus::ReloadingClip);
                self.share_reload_from(slot);
            }
        }
    }

    /// A shared set copies the firing slot's deadline and status, never
    /// the other slots' ammo, barrel counters or reload start times.
    pub(crate) fn share_reload_from(&mut self, slot: WeaponSlotType) {
        if !self.is_reload_time_shared() {
            return;
        }
        let Some(weapons) = self.weapons.as_deref_mut() else {
            return;
        };
        let (before, rest) = weapons.split_at_mut(slot as usize);
        let Some((Some(source), after)) = rest.split_first_mut() else {
            return;
        };
        for peer in before.iter_mut().chain(after).flatten() {
            peer.share_reload_from(source);
        }
    }

    /// Get weapon in specific slot
    pub(crate) fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapons.as_deref()?[slot as usize].as_ref()
    }

    /// Get mutable weapon in specific slot
    pub(crate) fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapons.as_deref_mut()?[slot as usize].as_mut()
    }

    /// Check if weapon set has any weapons
    pub(crate) fn has_any_weapon(&self) -> bool {
        self.weapons.is_some()
    }
}

impl Default for WeaponSet {
    fn default() -> Self {
        Self::new()
    }
}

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
