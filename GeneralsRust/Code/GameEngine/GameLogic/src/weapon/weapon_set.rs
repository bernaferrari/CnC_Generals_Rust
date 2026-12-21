//! WeaponSet Management System
//!
//! This module provides weapon set management functionality matching the C++ implementation,
//! including weapon selection, locking, bonus coordination, and multi-weapon targeting logic.

use super::{DamageType, Weapon, WeaponBonusConditionFlags, WeaponSlotType, WeaponStatus, WeaponTemplate};
use crate::common::{CommandSourceType, ModelConditionFlags, ObjectID, WEAPONSLOT_COUNT};
use crate::GameLogicResult;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::system::kind_of::KindOfMask;
use game_engine::thing::thing_template::WeaponTemplateSet as EngineWeaponTemplateSet;
use std::collections::HashMap;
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

pub use generals_sim::weapon::{WeaponChoiceCriteria, WeaponLockType, WeaponSetFlags, WeaponSetType};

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

    /// Check if this template set matches the given conditions
    pub fn matches_conditions(&self, conditions: &WeaponSetFlags) -> bool {
        // Check if all required conditions are met
        for weapon_set_type in [
            WeaponSetType::Veteran,
            WeaponSetType::Elite,
            WeaponSetType::Hero,
            WeaponSetType::PlayerUpgrade,
            WeaponSetType::CrateUpgradeOne,
            WeaponSetType::CrateUpgradeTwo,
            WeaponSetType::VehicleHijack,
            WeaponSetType::CarBomb,
            WeaponSetType::MineClearingDetail,
            WeaponSetType::WeaponRider1,
            WeaponSetType::WeaponRider2,
            WeaponSetType::WeaponRider3,
            WeaponSetType::WeaponRider4,
            WeaponSetType::WeaponRider5,
            WeaponSetType::WeaponRider6,
            WeaponSetType::WeaponRider7,
            WeaponSetType::WeaponRider8,
        ] {
            if self.conditions.test(weapon_set_type) && !conditions.test(weapon_set_type) {
                return false;
            }
        }
        true
    }

    /// Check if this set has any weapons
    pub fn has_any_weapons(&self) -> bool {
        self.weapon_templates.iter().any(|w| w.is_some())
    }

    /// Get weapon template for specific slot
    pub fn get_weapon_template(&self, slot: WeaponSlotType) -> Option<&Arc<WeaponTemplate>> {
        self.weapon_templates.get(slot as usize)?.as_ref()
    }

    /// Set weapon template for specific slot
    pub fn set_weapon_template(&mut self, slot: WeaponSlotType, template: Arc<WeaponTemplate>) {
        if let Some(slot_ref) = self.weapon_templates.get_mut(slot as usize) {
            *slot_ref = Some(template);
        }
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

/// Weapon set condition types for state tracking
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WeaponSetConditionType {
    None,
    Firing,
    Between,
    Reloading,
    PreAttack,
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
    /// Mask of filled weapon slots
    filled_weapon_slot_mask: u8,
    /// Combined anti-mask of all weapons
    total_anti_mask: u32,
    /// Combined damage type mask of all weapons
    total_damage_type_mask: crate::damage::DamageTypeFlags,
    /// Whether any weapon has pitch limitations
    has_pitch_limit: bool,
    /// Whether any weapon does damage
    has_damage_weapon: bool,
    /// Thing-template name written before wsFlags (C++ WeaponSet::xfer ttName).
    thing_template_name: String,
}

impl WeaponSet {
    pub fn new() -> Self {
        Self {
            current_weapon_template_set: None,
            weapon_template_sets: Vec::new(),
            weapons: [None, None, None],
            current_weapon: WeaponSlotType::Primary,
            current_weapon_locked_status: WeaponLockType::NotLocked,
            filled_weapon_slot_mask: 0,
            total_anti_mask: 0,
            total_damage_type_mask: crate::damage::DamageTypeFlags::empty(),
            has_pitch_limit: false,
            has_damage_weapon: false,
            thing_template_name: String::new(),
        }
    }

    /// Add a weapon template set
    pub fn add_weapon_template_set(&mut self, template_set: WeaponTemplateSet) {
        self.weapon_template_sets.push(Arc::new(template_set));
    }

    pub fn has_weapon_template_sets(&self) -> bool {
        !self.weapon_template_sets.is_empty()
    }

    /// Serialize WeaponSet state for save/load parity with C++ WeaponSet::xfer.

    /// Same record with the driving logic's frame supplied by the caller, so a
    /// save that already holds TheGameLogic never re-enters it for the clock.

    /// Preserve WeaponSet.cpp:197-299 wire ordering with supplied immutable definitions.
    /// The owner has installed sets for its exact remembered ThingTemplate name.
    /// A different saved name is rejected rather than using another template's
    /// definitions. SparseMatchFinder selection and constructor time use this
    /// receiving owner; full fresh Object admission supplies these dependencies.

    /// Resolve the serialized Thing name through this session's effective
    /// definitions, then use the same SparseMatchFinder and original wire.

    /// Update from the borrowed owner's conditions and source/container bonus mask.
    /// Resolve bonuses only when the set changes, as C++ does. Never reborrow the owner.
    pub fn update_weapon_set(
        &mut self,
        object_id: ObjectID,
        conditions: &WeaponSetFlags,
        owner_bonus_flags: impl FnOnce() -> crate::common::types::WeaponBonusConditionFlags,
    ) -> GameLogicResult<()> {
        self.update_weapon_set_inner(object_id, conditions, owner_bonus_flags, None)
    }
    /// Admit effective definitions and a clock without selecting a global world.
    pub fn update_weapon_set_with_services(
        &mut self,
        object_id: ObjectID,
        conditions: &WeaponSetFlags,
        owner_bonus_flags: crate::common::types::WeaponBonusConditionFlags,
        frame: u32,
        bonuses: &super::WeaponBonusSet,
    ) -> GameLogicResult<()> {
        self.update_weapon_set_inner(
            object_id,
            conditions,
            || owner_bonus_flags,
            Some((frame, bonuses)),
        )
    }
    fn update_weapon_set_inner(
        &mut self,
        object_id: ObjectID,
        conditions: &WeaponSetFlags,
        owner_bonus_flags: impl FnOnce() -> crate::common::types::WeaponBonusConditionFlags,
        services: Option<(u32, &super::WeaponBonusSet)>,
    ) -> GameLogicResult<()> {
        // Find best matching weapon template set
        let best_set = self.find_best_weapon_template_set(conditions);

        if let Some(best_set) = best_set {
            if self
                .current_weapon_template_set
                .as_ref()
                .map_or(true, |current| !Arc::ptr_eq(current, &best_set))
            {
                // Switch to new weapon template set
                self.switch_weapon_template_set(
                    best_set,
                    object_id,
                    owner_bonus_flags(),
                    services,
                )?;
            }
        }

        // Update weapon statistics
        self.update_weapon_statistics();

        Ok(())
    }

    /// Find the best weapon template set for given conditions
    fn find_best_weapon_template_set(
        &self,
        conditions: &WeaponSetFlags,
    ) -> Option<Arc<WeaponTemplateSet>> {
        Self::find_best_weapon_template_set_in(&self.weapon_template_sets, conditions)
    }

    fn find_best_weapon_template_set_in(
        sets: &[Arc<WeaponTemplateSet>],
        conditions: &WeaponSetFlags,
    ) -> Option<Arc<WeaponTemplateSet>> {
        // C++ SparseMatchFinder::findBestInfoSlow: maximize bits the set
        // requires that the object has, then minimize yes-bits the object lacks.
        // A set that requires a missing bit can still win on a larger overlap.
        let object_bits = conditions.bits();
        let mut best_set: Option<Arc<WeaponTemplateSet>> = None;
        let mut best_yes_match = 0i32;
        let mut best_extraneous = 999i32;

        for template_set in sets {
            let yes_bits = template_set.conditions.bits();
            let yes_match = (object_bits & yes_bits).count_ones() as i32;
            let extraneous = (yes_bits & !object_bits).count_ones() as i32;
            if yes_match > best_yes_match
                || (yes_match >= best_yes_match && extraneous < best_extraneous)
            {
                best_yes_match = yes_match;
                best_extraneous = extraneous;
                best_set = Some(Arc::clone(template_set));
            }
        }

        best_set
    }

    /// Find the best weapon template set for the given conditions (public wrapper).
    pub fn find_weapon_template_set(
        &self,
        conditions: &WeaponSetFlags,
    ) -> Option<Arc<WeaponTemplateSet>> {
        self.find_best_weapon_template_set(conditions)
    }

    /// Switch to a new weapon template set
    fn switch_weapon_template_set(
        &mut self,
        new_set: Arc<WeaponTemplateSet>,
        object_id: ObjectID,
        owner_bonus_flags: crate::common::types::WeaponBonusConditionFlags,
        services: Option<(u32, &super::WeaponBonusSet)>,
    ) -> GameLogicResult<()> {
        // C++ WeaponSet.cpp:281-286: If weapon lock is NOT shared across sets,
        // release ALL locks and reset curWeapon to PRIMARY.
        if !new_set.is_weapon_lock_shared_across_sets {
            if self.current_weapon_locked_status != WeaponLockType::NotLocked {
                log::debug!(
                    "changing WeaponSet while Weapon is Locked... implicit unlock occurring!"
                );
            }
            self.current_weapon_locked_status = WeaponLockType::NotLocked;
            self.current_weapon = WeaponSlotType::Primary;
        }

        self.filled_weapon_slot_mask = 0;
        for slot in [
            WeaponSlotType::Tertiary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Primary,
        ] {
            let slot_index = slot as usize;

            if let Some(template) = new_set.get_weapon_template(slot) {
                // Create new weapon
                let mut new_weapon = match services {
                    Some((frame, _)) => Weapon::new_at(Arc::clone(template), slot, frame),
                    None => Weapon::new(Arc::clone(template), slot),
                };

                // C++ WeaponSet.cpp:303: loadAmmoNow - start with full clips
                let flags = super::map_common_bonus_flags(owner_bonus_flags);
                match services {
                    Some((frame, bonuses)) => {
                        let bonus = new_weapon.bonus_from_supplied_flags(flags, Some(bonuses));
                        new_weapon.reload_with_bonus_at(object_id, &bonus, true, frame)?;
                    }
                    None => {
                        let bonus = new_weapon.bonus_from_flags(flags);
                        new_weapon.reload_with_bonus(object_id, &bonus, true)?;
                    }
                }

                self.weapons[slot_index] = Some(new_weapon);
                self.filled_weapon_slot_mask |= 1 << slot_index;
            } else {
                self.weapons[slot_index] = None;
                self.filled_weapon_slot_mask &= !(1 << slot_index);
            }
        }

        self.current_weapon_template_set = Some(new_set);
        Ok(())
    }

    /// Update weapon statistics and capabilities
    fn update_weapon_statistics(&mut self) {
        self.total_anti_mask = 0;
        self.total_damage_type_mask.clear_all();
        self.has_pitch_limit = false;
        self.has_damage_weapon = false;

        for weapon_opt in &self.weapons {
            if let Some(weapon) = weapon_opt {
                let template = weapon.get_template();

                // Combine anti-masks
                self.total_anti_mask |= template.anti_mask.bits();

                // Combine damage types
                self.total_damage_type_mask |= crate::damage::DamageTypeFlags::from_bits_truncate(
                    1 << template.damage_type as u64,
                );

                // Check capabilities
                if weapon.is_pitch_limited() {
                    self.has_pitch_limit = true;
                }

                if weapon.is_damage_weapon() {
                    self.has_damage_weapon = true;
                }
            }
        }
        let shared = self.is_shared_reload_time();
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                weapon.shares_reload_time = shared;
            }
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
            .expect("registry selector has no fallible supplied world observations");
        Ok(self.apply_weapon_selection(selection))
    }

    pub fn get_model_condition_for_weapon_slot(
        slot: WeaponSlotType,
        condition: WeaponSetConditionType,
    ) -> ModelConditionFlags {
        let mut flags = ModelConditionFlags::empty();
        let condition_flag = match (slot, condition) {
            (WeaponSlotType::Primary, WeaponSetConditionType::Firing) => {
                ModelConditionFlags::FiringA
            }
            (WeaponSlotType::Primary, WeaponSetConditionType::Between) => {
                ModelConditionFlags::BetweenFiringShotsA
            }
            (WeaponSlotType::Primary, WeaponSetConditionType::Reloading) => {
                ModelConditionFlags::ReloadingA
            }
            (WeaponSlotType::Primary, WeaponSetConditionType::PreAttack) => {
                ModelConditionFlags::PreAttackA
            }
            (WeaponSlotType::Secondary, WeaponSetConditionType::Firing) => {
                ModelConditionFlags::FiringB
            }
            (WeaponSlotType::Secondary, WeaponSetConditionType::Between) => {
                ModelConditionFlags::BetweenFiringShotsB
            }
            (WeaponSlotType::Secondary, WeaponSetConditionType::Reloading) => {
                ModelConditionFlags::ReloadingB
            }
            (WeaponSlotType::Secondary, WeaponSetConditionType::PreAttack) => {
                ModelConditionFlags::PreAttackB
            }
            (WeaponSlotType::Tertiary, WeaponSetConditionType::Firing) => {
                ModelConditionFlags::FiringC
            }
            (WeaponSlotType::Tertiary, WeaponSetConditionType::Between) => {
                ModelConditionFlags::BetweenFiringShotsC
            }
            (WeaponSlotType::Tertiary, WeaponSetConditionType::Reloading) => {
                ModelConditionFlags::ReloadingC
            }
            (WeaponSlotType::Tertiary, WeaponSetConditionType::PreAttack) => {
                ModelConditionFlags::PreAttackC
            }
            _ => ModelConditionFlags::empty(),
        };

        if condition_flag != ModelConditionFlags::empty() {
            flags |= condition_flag;
        }

        if condition != WeaponSetConditionType::None {
            let using_flag = match slot {
                WeaponSlotType::Primary => ModelConditionFlags::UsingWeaponA,
                WeaponSlotType::Secondary => ModelConditionFlags::UsingWeaponB,
                WeaponSlotType::Tertiary => ModelConditionFlags::UsingWeaponC,
            };
            flags |= using_flag;
        }

        flags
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

    pub fn restore_weapon(&mut self, slot: WeaponSlotType, weapon: Weapon) {
        if let Some(entry) = self.weapons.get_mut(slot as usize) {
            *entry = Some(weapon);
        }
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

    /// Get current weapon slot
    pub fn get_current_weapon_slot(&self) -> WeaponSlotType {
        self.current_weapon
    }

    /// Check if weapon set has any weapons
    pub fn has_any_weapon(&self) -> bool {
        self.filled_weapon_slot_mask != 0
    }

    /// Legacy alias used by object code during the C++ parity port.
    pub fn has_any_weapons(&self) -> bool {
        self.has_any_weapon()
    }

    /// Check if weapon set has any damage-dealing weapons
    pub fn has_any_damage_weapon(&self) -> bool {
        self.has_damage_weapon
    }

    /// Check if weapon set can deal specific damage type
    pub fn has_weapon_to_deal_damage_type(&self, damage_type: crate::damage::DamageType) -> bool {
        self.total_damage_type_mask.test(damage_type)
    }

    /// True when every filled slot is OUT_OF_AMMO. Empty slots do not count.
    /// An all-empty set is true, matching WeaponSet.cpp:968-980.
    pub fn is_out_of_ammo(&self) -> bool {
        self.is_out_of_ammo_with_status(|weapon| weapon.peek_status_at(crate::helpers::TheGameLogic::get_frame()))
    }

    pub(crate) fn is_out_of_ammo_at(&self, frame: u32) -> bool {
        self.is_out_of_ammo_with_status(|weapon| weapon.peek_status_at(frame))
    }

    /// Pure WeaponSet.cpp:968-980 check: never writes stored status.
    pub(crate) fn peek_out_of_ammo_at(&self, frame: u32) -> bool {
        self.is_out_of_ammo_with_status(|weapon| weapon.peek_status_at(frame))
    }

    /// Mutable-owner WeaponSet.cpp:968-980: each slot's getStatus refreshes
    /// stored status through `observe_status_at` (hq-2qedt.77).
    pub(crate) fn observe_out_of_ammo_at(&mut self, frame: u32) -> bool {
        for weapon in self.weapons.iter_mut().flatten() {
            if weapon.observe_status_at(frame) != WeaponStatus::OutOfAmmo {
                return false;
            }
        }
        true
    }

    fn is_out_of_ammo_with_status(&self, status: impl Fn(&Weapon) -> WeaponStatus) -> bool {
        for weapon_opt in &self.weapons {
            if let Some(weapon) = weapon_opt {
                if status(weapon) != WeaponStatus::OutOfAmmo {
                    return false;
                }
            }
        }
        true
    }

    /// Reload every slot. Callers must pass the bonus flags they already hold.
    /// An empty mask reloads at the unbonused rate and drops garrison or horde ROF.
    pub fn reload_all_ammo_with_flags(
        &mut self,
        source_obj: ObjectID,
        flags: crate::common::types::WeaponBonusConditionFlags,
        reload_now: bool,
    ) -> GameLogicResult<()> {
        let mapped = super::helpers::map_common_bonus_flags(flags);
        let shared = self.is_shared_reload_time();
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                weapon.shares_reload_time = shared;
                let bonus = weapon.bonus_from_flags(mapped);
                weapon.reload_with_bonus(source_obj, &bonus, reload_now)?;
            }
        }
        self.apply_pending_shared_fire();
        Ok(())
    }

    /// C++ WeaponSet.cpp:1011-1029: unsigned percent 0..100, truncated, stop at 100.
    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        let mut most_ready = 0u32;

        for weapon_opt in &self.weapons {
            if let Some(weapon) = weapon_opt {
                let percentage = (weapon.get_percent_ready_to_fire() * 100.0) as u32;
                if percentage > most_ready {
                    most_ready = percentage;
                }
                if most_ready >= 100 {
                    return most_ready;
                }
            }
        }

        most_ready
    }

    /// Find weapon capable of following waypoints
    ///
    /// Matches C++ WeaponSet::findWaypointFollowingCapableWeapon() from WeaponSet.cpp line 998
    /// C++ iterates REVERSE (WEAPONSLOT_COUNT-1 down to PRIMARY) so tertiary is preferred.
    pub fn find_waypoint_following_capable_weapon(&mut self) -> Option<&mut Weapon> {
        // First pass: find the index (avoids borrow checker issues)
        let mut found_idx: Option<usize> = None;
        for slot_idx in (0..crate::common::WEAPONSLOT_COUNT).rev() {
            if let Some(weapon) = &self.weapons[slot_idx] {
                if weapon.get_template().capable_of_following_waypoint {
                    found_idx = Some(slot_idx);
                    break;
                }
            }
        }

        // Second pass: return mutable reference at found index
        if let Some(idx) = found_idx {
            self.weapons[idx].as_mut()
        } else {
            None
        }
    }

    /// Find weapon that shows ammo pips
    pub fn find_ammo_pip_showing_weapon(&self) -> Option<&Weapon> {
        for weapon_opt in &self.weapons {
            if let Some(weapon) = weapon_opt {
                if weapon.get_template().is_shows_ammo_pips {
                    return Some(weapon);
                }
            }
        }
        None
    }

    /// Update all weapons when weapon bonus changes
    pub fn weapon_set_on_weapon_bonus_change(
        &mut self,
        flags: crate::common::types::WeaponBonusConditionFlags,
    ) -> GameLogicResult<()> {
        let mapped = super::helpers::map_common_bonus_flags(flags);
        let shared = self.is_shared_reload_time();
        for index in 0..self.weapons.len() {
            let when = {
                let Some(weapon) = self.weapons[index].as_mut() else {
                    continue;
                };
                weapon.on_weapon_bonus_change(mapped)?
            };
            // C++ Weapon.cpp:1961-1970 runs before the next slot is examined,
            // so a later slot is already RELOADING_CLIP and uses clip time.
            if shared {
                if let Some(when) = when {
                    for weapon_opt in &mut self.weapons {
                        if let Some(weapon) = weapon_opt {
                            weapon.set_possible_next_shot_frame(when);
                            weapon.set_status(crate::weapon::WeaponStatus::ReloadingClip);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Copy a post-fire or reload share onto every filled slot.
    /// The status is whatever the firing weapon stored (`BETWEEN_FIRING_SHOTS`
    /// or `RELOADING_CLIP`). No object lock.
    pub fn apply_pending_shared_fire(&mut self) {
        if !self.is_shared_reload_time() {
            for weapon_opt in &mut self.weapons {
                if let Some(weapon) = weapon_opt {
                    weapon.shared_fire_sync = None;
                }
            }
            return;
        }
        let pending = self.weapons.iter().rev().find_map(|weapon_opt| {
            weapon_opt
                .as_ref()
                .and_then(|weapon| weapon.shared_fire_sync)
        });
        let Some((when, status)) = pending else {
            return;
        };
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                weapon.set_possible_next_shot_frame(when);
                weapon.set_status(status);
                weapon.shared_fire_sync = None;
            }
        }
    }

    pub fn take_pending_assaults(&mut self) -> Vec<Option<crate::common::ObjectID>> {
        let mut pending = Vec::new();
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                if let Some(target) = weapon.take_pending_assault() {
                    pending.push(target.map(|id| id as crate::common::ObjectID));
                }
            }
        }
        pending
    }

    pub fn take_pending_mine_cleared(&mut self) -> bool {
        let mut pending = false;
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                pending |= weapon.take_pending_mine_cleared();
            }
        }
        pending
    }

    pub fn take_pending_self_damage(&mut self) -> Option<crate::damage::DamageInfo> {
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                if let Some(info) = weapon.take_pending_self_damage() {
                    return Some(info);
                }
            }
        }
        None
    }

    /// Clear leech range mode for all weapons
    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        for weapon_opt in &mut self.weapons {
            if let Some(weapon) = weapon_opt {
                weapon.set_leech_range_active(false);
            }
        }
    }

    /// Check if reload time is shared across weapons
    pub fn is_shared_reload_time(&self) -> bool {
        self.current_weapon_template_set
            .as_ref()
            .map_or(false, |set| set.is_reload_time_shared)
    }

    /// Get the command source mask for a specific weapon slot
    ///
    /// Matches C++ WeaponSet::getNthCommandSourceMask() from WeaponSet.h line 215
    pub fn get_nth_command_source_mask(&self, slot: WeaponSlotType) -> u32 {
        self.current_weapon_template_set
            .as_ref()
            .map(|set| set.get_auto_choose_mask(slot))
            .unwrap_or(0)
    }
}

impl Default for WeaponSet {
    fn default() -> Self {
        Self::new()
    }
}
