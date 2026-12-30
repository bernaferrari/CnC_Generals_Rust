//! WeaponSet Management System
//!
//! This module provides weapon set management functionality matching the C++ implementation,
//! including weapon selection, locking, bonus coordination, and multi-weapon targeting logic.

use super::{
    DamageType, Weapon, WeaponSlotType, WeaponStatus, WeaponTemplate,
    dual_world_registry_unavailable,
};
use crate::GameLogicResult;
use crate::common::{CommandSourceType, ObjectID, WEAPONSLOT_COUNT};
use game_engine::common::system::kind_of::KindOfMask;
use game_engine::thing::thing_template::WeaponTemplateSet as EngineWeaponTemplateSet;
use std::cmp::Reverse;
use std::sync::Arc;
use thiserror::Error;

#[path = "weapon_selection.rs"]
mod weapon_selection;
#[path = "weapon_set_able.rs"]
mod weapon_set_able;
pub use weapon_set_able::{apparent_controller_blocks_player, get_victim_anti_mask};

pub use generals_sim::weapon::{
    WeaponChoiceCriteria, WeaponLockType, WeaponSetFlags, WeaponSetType,
};

#[derive(Debug, Error)]
pub enum WeaponSetConversionError {
    #[error("unknown weapon set condition '{0}'")]
    UnknownCondition(String),
    #[error("weapon template '{0}' not found")]
    MissingWeaponTemplate(String),
}

/// Weapon template set defining weapons for specific conditions
#[derive(Debug, Clone)]
pub struct WeaponTemplateSet {
    /// Conditions when this weapon set applies
    pub conditions: WeaponSetFlags,
    /// Weapon templates for each slot
    pub weapon_templates: [Option<Arc<WeaponTemplate>>; 3], // PRIMARY, SECONDARY, TERTIARY
    /// Auto-choose mask for each weapon slot
    pub auto_choose_mask: [u32; 3],
    /// Preferred target kinds for each weapon
    pub preferred_against: [KindOfMask; 3],
    /// Whether reload time is shared across weapons
    pub is_reload_time_shared: bool,
    /// Whether weapon locks are shared across weapon sets
    pub is_weapon_lock_shared_across_sets: bool,
}

impl WeaponTemplateSet {
    pub fn new() -> Self {
        Self {
            conditions: WeaponSetFlags::new(),
            weapon_templates: [None, None, None],
            auto_choose_mask: [0xffffffff; 3], // Allow all command sources by default
            preferred_against: [KindOfMask::empty(); 3], // No preference by default
            is_reload_time_shared: false,
            is_weapon_lock_shared_across_sets: false,
        }
    }

    /// Clear all weapon template data
    pub fn clear(&mut self) {
        *self = Self::new();
    }

    /// Build a game-logic weapon template set from an engine weapon set definition.
    pub fn from_engine_set<F>(
        engine_set: &EngineWeaponTemplateSet,
        mut resolver: F,
    ) -> Result<Self, WeaponSetConversionError>
    where
        F: FnMut(&str) -> Option<Arc<WeaponTemplate>>,
    {
        let mut result = WeaponTemplateSet::new();
        let engine_flags = engine_set.types();
        for index in 0..engine_flags.size() {
            if engine_flags.test(index) {
                let weapon_set_type = WeaponSetType::from_index(index).ok_or_else(|| {
                    let name = engine_flags
                        .get_bit_name_if_set(index)
                        .unwrap_or("<unknown>");
                    WeaponSetConversionError::UnknownCondition(name.to_string())
                })?;
                result.conditions.set(weapon_set_type);
            }
        }

        for slot_index in 0..WEAPONSLOT_COUNT {
            if let Some(name) = engine_set.weapon_template_name(slot_index)
                && !name.is_empty()
                && !name.as_str().eq_ignore_ascii_case("NONE")
            {
                let template = resolver(name);
                if template.is_none() {
                    log::warn!(
                        "Weapon set slot {slot_index} references unavailable weapon '{name}'"
                    );
                }
                result.weapon_templates[slot_index] = template;
            }

            result.auto_choose_mask[slot_index] = engine_set.auto_choose_mask(slot_index);
            result.preferred_against[slot_index] = engine_set.preferred_against_mask(slot_index);
        }

        result.is_reload_time_shared = engine_set.is_reload_time_shared();
        result.is_weapon_lock_shared_across_sets = engine_set.is_weapon_lock_shared_across_sets();

        Ok(result)
    }

    /// Check if this set has any weapons
    pub fn has_any_weapons(&self) -> bool {
        self.weapon_templates.iter().any(|w| w.is_some())
    }

    /// Get weapon template for specific slot
    pub fn get_weapon_template(&self, slot: WeaponSlotType) -> Option<&Arc<WeaponTemplate>> {
        self.weapon_templates.get(slot as usize)?.as_ref()
    }

    /// Get auto-choose mask for specific slot
    pub fn get_auto_choose_mask(&self, slot: WeaponSlotType) -> u32 {
        self.auto_choose_mask
            .get(slot as usize)
            .copied()
            .unwrap_or(0xffffffff)
    }

    /// Get preferred against mask for specific slot
    pub fn get_preferred_against_mask(&self, slot: WeaponSlotType) -> KindOfMask {
        *self
            .preferred_against
            .get(slot as usize)
            .unwrap_or(&KindOfMask::empty())
    }
}

impl Default for WeaponTemplateSet {
    fn default() -> Self {
        Self::new()
    }
}

/// Main weapon set managing multiple weapons and their coordination
#[derive(Debug)]
pub struct WeaponSet {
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
    pub fn new() -> Self {
        Self {
            selected_set: None,
            weapon_template_sets: Vec::new(),
            weapons: None,
            conditions: WeaponSetFlags::new(),
            current_weapon: WeaponSlotType::Primary,
            current_weapon_locked_status: WeaponLockType::NotLocked,
        }
    }

    /// Add a weapon template set
    pub fn add_weapon_template_set(&mut self, template_set: WeaponTemplateSet) {
        self.weapon_template_sets.push(template_set);
    }

    pub(crate) fn install_template_sets(
        &mut self,
        sets: &[EngineWeaponTemplateSet],
        store: &super::WeaponStore,
        object: ObjectID,
    ) {
        self.weapon_template_sets.reserve_exact(sets.len());
        for definition in sets {
            match WeaponTemplateSet::from_engine_set(definition, |name| {
                store.find_weapon_template_ci(name).cloned()
            }) {
                Ok(set) => self.add_weapon_template_set(set),
                Err(error) => log::warn!("Object {object} weapon set skipped: {error}"),
            }
        }
    }

    pub fn has_weapon_template_sets(&self) -> bool {
        !self.weapon_template_sets.is_empty()
    }

    fn selected_template(&self) -> Option<&WeaponTemplateSet> {
        self.weapon_template_sets.get(self.selected_set?)
    }

    pub fn find_weapon_template_set(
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

    pub(crate) fn test_condition(&self, condition: WeaponSetType) -> bool {
        self.conditions.test(condition)
    }

    pub(crate) fn set_condition(&mut self, condition: WeaponSetType, enabled: bool, frame: u32) {
        if enabled {
            self.conditions.set(condition);
        } else {
            self.conditions.clear(condition);
        }
        self.refresh(frame);
    }

    /// WeaponSet.cpp:275. An unchanged match keeps all per-instance state.
    /// A new, unshared set starts on primary even for secondary-only spells.
    pub(crate) fn refresh(&mut self, frame: u32) {
        let Some((index, set)) = Self::best_match(&self.weapon_template_sets, self.conditions)
        else {
            return;
        };
        if self.selected_set == Some(index) {
            return;
        }
        if !set.is_weapon_lock_shared_across_sets {
            self.current_weapon_locked_status = WeaponLockType::NotLocked;
            self.current_weapon = WeaponSlotType::Primary;
        }
        if set.has_any_weapons() {
            let weapons = self.weapons.get_or_insert_with(Default::default);
            for slot in Self::SLOTS.into_iter().rev() {
                weapons[slot as usize] = set.get_weapon_template(slot).map(|template| {
                    let mut weapon = Weapon::new(Arc::clone(template), slot);
                    weapon.load_ammo_at(frame);
                    weapon
                });
            }
        } else {
            self.weapons = None;
        }
        self.selected_set = Some(index);
    }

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

    /// Choose best weapon for target using the shared borrowed/registry selector.
    pub fn choose_best_weapon_for_target(
        &mut self,
        source_obj: ObjectID,
        target_obj: ObjectID,
        criteria: WeaponChoiceCriteria,
        command_source: CommandSourceType,
    ) -> GameLogicResult<bool> {
        if dual_world_registry_unavailable() {
            return Ok(false);
        }

        self.observe_selection_statuses_at(
            crate::helpers::TheGameLogic::get_frame(),
            command_source,
        );
        let selection = self
            .select_weapon_inner(source_obj, target_obj, criteria, command_source, None, None)
            .map_err(crate::GameLogicError::ModuleError)?;
        Ok(self.apply_weapon_selection(selection))
    }

    /// WeaponSet.cpp:1035. A temporary request for a populated slot is
    /// valid even when a permanent lock prevents switching to it.
    pub fn set_weapon_lock(
        &mut self,
        weapon_slot: WeaponSlotType,
        lock_type: WeaponLockType,
    ) -> bool {
        if lock_type == WeaponLockType::NotLocked || self.get_weapon_in_slot(weapon_slot).is_none()
        {
            return false;
        }
        if lock_type == WeaponLockType::LockedPermanently
            || self.current_weapon_locked_status != WeaponLockType::LockedPermanently
        {
            self.current_weapon = weapon_slot;
            self.current_weapon_locked_status = lock_type;
        }
        true
    }

    /// WeaponSet.cpp:1070. A permanent release also clears temporary locks.
    pub fn release_weapon_lock(&mut self, lock_type: WeaponLockType) {
        if lock_type == WeaponLockType::LockedPermanently
            || lock_type == self.current_weapon_locked_status
        {
            self.current_weapon_locked_status = WeaponLockType::NotLocked;
        }
    }

    /// Check if current weapon is locked
    pub fn is_current_weapon_locked(&self) -> bool {
        self.current_weapon_locked_status != WeaponLockType::NotLocked
    }

    /// Get weapon in specific slot
    pub fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapons.as_deref()?[slot as usize].as_ref()
    }

    /// Get weapon in weapon slot (alias for compatibility)
    pub fn get_weapon_in_weapon_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.get_weapon_in_slot(slot)
    }

    /// Get mutable weapon in specific slot
    pub fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapons.as_deref_mut()?[slot as usize].as_mut()
    }

    /// Get current weapon
    pub fn get_current_weapon(&self) -> Option<(&Weapon, WeaponSlotType)> {
        self.get_weapon_in_slot(self.current_weapon)
            .map(|weapon| (weapon, self.current_weapon))
    }

    /// Get mutable current weapon
    pub fn get_current_weapon_mut(&mut self) -> Option<&mut Weapon> {
        self.get_weapon_in_slot_mut(self.current_weapon)
    }

    /// Filled slots in primary, secondary, tertiary order.
    pub(crate) fn equipped(&self) -> impl Iterator<Item = &Weapon> {
        self.weapons.as_deref().into_iter().flatten().flatten()
    }

    /// Check if weapon set has any weapons
    pub fn has_any_weapon(&self) -> bool {
        self.weapons.is_some()
    }

    /// Legacy alias used by object code during the C++ parity port.
    pub fn has_any_weapons(&self) -> bool {
        self.has_any_weapon()
    }

    /// Check if weapon set has any damage-dealing weapons
    pub fn has_any_damage_weapon(&self) -> bool {
        self.equipped().any(Weapon::is_damage_weapon)
    }

    /// Check if weapon set can deal specific damage type
    pub fn has_weapon_to_deal_damage_type(&self, damage_type: DamageType) -> bool {
        self.equipped()
            .any(|weapon| weapon.get_damage_type() == damage_type)
    }

    /// True when every filled slot is OUT_OF_AMMO. Empty slots do not count.
    /// An all-empty set is true, matching WeaponSet.cpp:968-980.
    pub fn is_out_of_ammo(&self) -> bool {
        self.equipped()
            .all(|weapon| weapon.get_status() == WeaponStatus::OutOfAmmo)
    }

    /// C++ WeaponSet.cpp:1011-1029: unsigned percent 0..100, truncated, stop at 100.
    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        self.most_ready(Weapon::get_percent_ready_to_fire)
    }

    pub(crate) fn most_ready_at(&self, frame: u32) -> u32 {
        self.most_ready(|weapon| weapon.get_percent_ready_to_fire_at(frame))
    }

    fn most_ready(&self, readiness: impl Fn(&Weapon) -> f32) -> u32 {
        let mut most_ready = 0;
        for weapon in self.equipped() {
            most_ready = most_ready.max((readiness(weapon) * 100.0) as u32);
            if most_ready >= 100 {
                break;
            }
        }
        most_ready
    }

    /// Clear leech range mode for all weapons
    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        for weapon in self.weapons.as_deref_mut().into_iter().flatten().flatten() {
            weapon.set_leech_range_active(false);
        }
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
