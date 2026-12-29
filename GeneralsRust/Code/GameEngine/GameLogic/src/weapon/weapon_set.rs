//! WeaponSet Management System
//!
//! This module provides weapon set management functionality matching the C++ implementation,
//! including weapon selection, locking, bonus coordination, and multi-weapon targeting logic.

use super::{DamageType, Weapon, WeaponSlotType, WeaponStatus, WeaponTemplate};
use crate::GameLogicResult;
use crate::common::{CommandSourceType, ObjectID, WEAPONSLOT_COUNT};
use game_engine::common::ascii_string::AsciiString;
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

/// Wave 419: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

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
        self.conditions.clear_all();
        self.weapon_templates = [None, None, None];
        self.auto_choose_mask = [0xffffffff; 3];
        self.preferred_against = [KindOfMask::empty(); 3];
        self.is_reload_time_shared = false;
        self.is_weapon_lock_shared_across_sets = false;
    }

    /// Build a game-logic weapon template set from an engine weapon set definition.
    pub fn from_engine_set<F>(
        engine_set: &EngineWeaponTemplateSet,
        mut resolver: F,
    ) -> Result<Self, WeaponSetConversionError>
    where
        F: FnMut(&AsciiString) -> Option<Arc<WeaponTemplate>>,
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
            if let Some(name) = engine_set.weapon_template_name(slot_index) {
                if !name.is_empty() {
                    let ascii_name = AsciiString::from(name.as_str());
                    if let Some(weapon) = resolver(&ascii_name) {
                        result.weapon_templates[slot_index] = Some(weapon);
                    }
                }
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

// DamageTypeFlags is defined in src/damage.rs
// Import with: use crate::damage::DamageTypeFlags;

/// Main weapon set managing multiple weapons and their coordination
#[derive(Debug)]
pub struct WeaponSet {
    /// Current active weapon template set
    current_weapon_template_set: Option<Arc<WeaponTemplateSet>>,
    /// All available weapon template sets
    weapon_template_sets: Vec<Arc<WeaponTemplateSet>>,
    /// Actual weapon instances
    weapons: [Option<Weapon>; 3], // PRIMARY, SECONDARY, TERTIARY
    /// Currently selected weapon
    current_weapon: WeaponSlotType,
    /// Current weapon lock status
    current_weapon_locked_status: WeaponLockType,
}

impl WeaponSet {
    pub fn new() -> Self {
        Self {
            current_weapon_template_set: None,
            weapon_template_sets: Vec::new(),
            weapons: [None, None, None],
            current_weapon: WeaponSlotType::Primary,
            current_weapon_locked_status: WeaponLockType::NotLocked,
        }
    }

    /// Add a weapon template set
    pub fn add_weapon_template_set(&mut self, template_set: WeaponTemplateSet) {
        self.weapon_template_sets.push(Arc::new(template_set));
    }

    pub fn has_weapon_template_sets(&self) -> bool {
        !self.weapon_template_sets.is_empty()
    }

    /// C++ SparseMatchFinder::findBestInfoSlow: maximize matched bits, then
    /// minimize missing bits. On a tie the first authored set wins.
    pub fn find_weapon_template_set(
        &self,
        conditions: &WeaponSetFlags,
    ) -> Option<Arc<WeaponTemplateSet>> {
        let available = conditions.bits();
        self.weapon_template_sets
            .iter()
            .min_by_key(|set| {
                let required = set.conditions.bits();
                (
                    Reverse((required & available).count_ones()),
                    (required & !available).count_ones(),
                )
            })
            .cloned()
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

    /// Set weapon lock for specific weapon
    ///
    /// Matches C++ WeaponSet::setWeaponLock() from WeaponSet.cpp lines 1035-1065
    ///
    /// Logic:
    /// - NOT_LOCKED: invalid call, returns false (use release_weapon_lock instead)
    /// - LOCKED_PERMANENTLY: always sets weapon and lock, overriding any existing lock
    /// - LOCKED_TEMPORARILY: only sets if current lock is NOT LOCKED_PERMANENTLY
    pub fn set_weapon_lock(
        &mut self,
        weapon_slot: WeaponSlotType,
        lock_type: WeaponLockType,
    ) -> bool {
        // C++ line 1037-1041: NOT_LOCKED is invalid for set
        if lock_type == WeaponLockType::NotLocked {
            log::warn!("set_weapon_lock called with NotLocked; use release_weapon_lock instead");
            return false;
        }

        // C++ line 1045: Verify weapon exists in the requested slot
        if self.get_weapon_in_slot(weapon_slot).is_none() {
            return false;
        }

        // C++ lines 1047-1063: Apply lock based on type
        if lock_type == WeaponLockType::LockedPermanently {
            // Permanent lock always wins (C++ line 1047-1051)
            self.current_weapon = weapon_slot;
            self.current_weapon_locked_status = lock_type;
            true
        } else if lock_type == WeaponLockType::LockedTemporarily {
            // Temporary lock only if not permanently locked (C++ line 1053-1055).
            // The slot exists, so C++ still returns true when the permanent lock wins.
            if self.current_weapon_locked_status != WeaponLockType::LockedPermanently {
                self.current_weapon = weapon_slot;
                self.current_weapon_locked_status = lock_type;
            }
            true
        } else {
            false
        }
    }

    /// Release weapon lock
    /// C++ Reference: WeaponSet.cpp:1070-1090
    ///
    /// - LOCKED_PERMANENTLY: releases ALL locks regardless of current lock type
    /// - LOCKED_TEMPORARILY: only releases if current lock is temporary
    pub fn release_weapon_lock(&mut self, lock_type: WeaponLockType) {
        if self.current_weapon_locked_status == WeaponLockType::NotLocked {
            return; // Nothing to do
        }

        if lock_type == WeaponLockType::LockedPermanently {
            // All locks released (matches C++ WeaponSet.cpp:1075-1078)
            self.current_weapon_locked_status = WeaponLockType::NotLocked;
        } else if lock_type == WeaponLockType::LockedTemporarily {
            // Only unlocked if the current lock is temporary
            // (matches C++ WeaponSet.cpp:1080-1084)
            if self.current_weapon_locked_status == WeaponLockType::LockedTemporarily {
                self.current_weapon_locked_status = WeaponLockType::NotLocked;
            }
        } else {
            debug_assert!(
                false,
                "release_weapon_lock called with NotLocked; this matches invalid C++ call path"
            );
            log::warn!(
                "release_weapon_lock called with NotLocked; call site should pass Temporary or Permanent"
            );
        }
    }

    /// Check if current weapon is locked
    pub fn is_current_weapon_locked(&self) -> bool {
        self.current_weapon_locked_status != WeaponLockType::NotLocked
    }

    /// Get weapon in specific slot
    pub fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapons.get(slot as usize)?.as_ref()
    }

    /// Get weapon in weapon slot (alias for compatibility)
    pub fn get_weapon_in_weapon_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.get_weapon_in_slot(slot)
    }

    /// Get mutable weapon in specific slot
    pub fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapons.get_mut(slot as usize)?.as_mut()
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
        self.weapons.iter().flatten()
    }

    /// Check if weapon set has any weapons
    pub fn has_any_weapon(&self) -> bool {
        self.weapons.iter().any(Option::is_some)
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
        self.equipped().all(|weapon| {
            weapon.peek_status_at(crate::helpers::TheGameLogic::get_frame())
                == WeaponStatus::OutOfAmmo
        })
    }

    /// C++ WeaponSet.cpp:1011-1029: unsigned percent 0..100, truncated, stop at 100.
    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        let mut most_ready = 0;
        for weapon in self.equipped() {
            most_ready = most_ready.max((weapon.get_percent_ready_to_fire() * 100.0) as u32);
            if most_ready >= 100 {
                break;
            }
        }
        most_ready
    }

    /// Clear leech range mode for all weapons
    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        for weapon in self.weapons.iter_mut().flatten() {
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
        object.weapon_set.weapons[slot as usize] = Some(Weapon::new(Arc::new(template), slot));
        assert!(object.has_any_weapon());
        assert!(object.has_any_damage_weapon());
        assert!(object.has_weapon_to_deal_damage_type(DamageType::SmallArms));
        assert!(!object.has_weapon_to_deal_damage_type(DamageType::Flame));
        assert!(object.set_weapon_lock(slot, WeaponLockType::LockedTemporarily));
        assert_eq!(object.get_current_weapon().unwrap().0.get_name(), "Sidearm");
        object.release_weapon_lock(WeaponLockType::LockedTemporarily);
        assert!(!object.weapon_set.is_current_weapon_locked());
        object.weapon_set.weapons[slot as usize] = None;
        assert!(!object.has_any_weapon());
        assert!(!object.has_any_damage_weapon());
        assert!(object.get_current_weapon().is_none());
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
        assert!(Arc::ptr_eq(&selected, &weapons.weapon_template_sets[1]));
        let mut exact = WeaponTemplateSet::new();
        exact.conditions = available;
        weapons.add_weapon_template_set(exact.clone());
        weapons.add_weapon_template_set(exact);
        let selected = weapons.find_weapon_template_set(&available).unwrap();
        assert!(Arc::ptr_eq(&selected, &weapons.weapon_template_sets[2]));
    }
}
