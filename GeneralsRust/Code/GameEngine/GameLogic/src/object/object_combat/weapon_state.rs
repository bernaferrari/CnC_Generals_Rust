//! Weapon/armor set flags, bonus conditions, slots, locks, ammo, and model-condition updates for [`Object`].

use super::*;

impl Object {
    ///
    /// Matches C++ Object::getWeaponBonusCondition() from Object.h line 541
    pub fn get_weapon_bonus_condition(&self) -> WeaponBonusConditionFlags {
        self.weapon_bonus_condition
    }

    pub fn set_weapon_bonus_condition(&mut self, condition: WeaponBonusConditionType) {
        // C++ Object.cpp:4650-4659 — notify WeaponSet only when the mask changes
        // so in-flight RELOADING_CLIP / BETWEEN_FIRING_SHOTS restart at the new ROF.
        let old = self.weapon_bonus_condition;
        self.weapon_bonus_condition.set_condition(condition);
        if old != self.weapon_bonus_condition {
            let flags = self.weapon_bonus_condition
                | crate::weapon::weapon_bonus::container_passenger_bonus_flags(
                    self.get_contained_by(),
                );
            let _ = self.weapon_set.weapon_set_on_weapon_bonus_change(flags);
        }
    }

    pub fn clear_weapon_bonus_condition(&mut self, condition: WeaponBonusConditionType) {
        // C++ Object.cpp:4663-4672
        let old = self.weapon_bonus_condition;
        self.weapon_bonus_condition.clear(condition);
        if old != self.weapon_bonus_condition {
            let flags = self.weapon_bonus_condition
                | crate::weapon::weapon_bonus::container_passenger_bonus_flags(
                    self.get_contained_by(),
                );
            let _ = self.weapon_set.weapon_set_on_weapon_bonus_change(flags);
        }
    }

    /// Set a multiplicative weapon bonus (e.g., from upgrades/veterancy).
    /// Matches C++ Object::setWeaponBonusMultiplier.
    pub fn set_weapon_bonus_multiplier(&mut self, multiplier: f32) {
        self.weapon_bonus_multiplier = multiplier.max(0.0);
    }

    /// Get current weapon bonus multiplier.
    pub fn weapon_bonus_multiplier(&self) -> f32 {
        self.weapon_bonus_multiplier
    }

    /// Rebuild weapons from this owner's current conditions without borrowing it again.
    /// C++ WeaponSet::updateWeaponSet receives the already borrowed Object.
    pub fn refresh_weapon_set(&mut self) -> crate::GameLogicResult<()> {
        let source_flags = self.weapon_bonus_condition;
        let container_id = self.get_contained_by();
        self.weapon_set
            .update_weapon_set(self.id, &self.cur_weapon_set_flags, || {
                source_flags
                    | crate::weapon::weapon_bonus::container_passenger_bonus_flags(container_id)
            })
    }

    /// Set/unset the player-upgrade weapon set flag.
    /// C++: obj->setWeaponSetFlag(WEAPONSET_PLAYER_UPGRADE)
    pub fn set_weapon_set_flag_player_upgrade(&mut self, flag: bool) {
        if flag {
            self.cur_weapon_set_flags
                .set(crate::weapon::WeaponSetType::PlayerUpgrade);
        } else {
            self.cur_weapon_set_flags
                .clear(crate::weapon::WeaponSetType::PlayerUpgrade);
        }
        let _ = self.refresh_weapon_set();
    }

    // Weapon management
    pub fn get_weapon_in_weapon_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapon_set.get_weapon_in_weapon_slot(slot)
    }

    pub fn get_current_weapon(&self) -> Option<(&Weapon, WeaponSlotType)> {
        self.weapon_set.get_current_weapon()
    }

    /// Set the max shots-to-fire limit on the current weapon (C++ Weapon::setMaxShotCount).
    pub fn set_current_weapon_max_shot_count(&mut self, max_shots: i32) {
        if let Some(weapon) = self.weapon_set.get_current_weapon_mut() {
            weapon.set_max_shot_count(max_shots);
        }
    }

    pub fn has_any_weapon(&self) -> bool {
        self.weapon_set.has_any_weapon()
    }

    pub fn has_any_damage_weapon(&self) -> bool {
        self.weapon_set.has_any_damage_weapon()
    }

    pub fn is_out_of_ammo(&self) -> bool {
        self.weapon_set.is_out_of_ammo()
    }

    /// Mutable-owner WeaponSet.cpp:968-980 (hq-2qedt.77).
    pub(crate) fn observe_out_of_ammo_at(&mut self, frame: UnsignedInt) -> bool {
        self.weapon_set.observe_out_of_ammo_at(frame)
    }

    /// C++ WeaponSet.cpp:968-980 at the driving operation's supplied frame.
    pub(crate) fn is_out_of_ammo_at(&self, frame: UnsignedInt) -> bool {
        self.weapon_set.is_out_of_ammo_at(frame)
    }

    /// Check if current weapon is locked
    ///
    /// Matches C++ Object::isCurWeaponLocked() from Object.h line 525
    pub fn is_cur_weapon_locked(&self) -> bool {
        self.weapon_set.is_current_weapon_locked()
    }

    /// Get largest weapon range across all weapon slots
    ///
    /// Matches C++ Object::getLargestWeaponRange() from Object.h line 455
    pub fn get_largest_weapon_range(&self) -> f32 {
        let mut max_range: f32 = 0.0;
        for slot in [
            WeaponSlotType::Primary,
            WeaponSlotType::Secondary,
            WeaponSlotType::Tertiary,
        ] {
            if let Some(weapon) = self.weapon_set.get_weapon_in_slot(slot) {
                let range = weapon.get_attack_range_for_object(self);
                if range > max_range {
                    max_range = range;
                }
            }
        }
        max_range
    }

    /// Check if weapon set can deal a specific damage type
    ///
    /// Matches C++ Object::hasWeaponToDealDamageType() from Object.h line 454
    pub fn has_weapon_to_deal_damage_type(&self, damage_type: crate::weapon::DamageType) -> bool {
        self.weapon_set
            .has_weapon_to_deal_damage_type(damage_type.into())
    }

    /// Check if this object shares reload time across all weapons
    ///
    /// When true, firing any weapon sets the cooldown on all weapons.
    /// Used by multi-weapon units like aircraft to prevent simultaneous firing.
    ///
    /// Matches C++ Object::isReloadTimeShared() from Object.h
    pub fn is_reload_time_shared(&self) -> bool {
        self.weapon_set.is_shared_reload_time()
    }

    /// Flag helpers for salvage-style weapon upgrades.
    pub fn test_weapon_set_flag(&self, flag: WeaponSetType) -> bool {
        self.cur_weapon_set_flags.test(flag)
    }

    pub fn set_weapon_set_flag(&mut self, flag: WeaponSetType) {
        let _ = self.change_weapon_set_flag(flag, true, Self::refresh_weapon_set);
    }

    /// C++ Object's immediate flag/rebuild/model-condition operation using the
    /// admitted owner's frame and immutable bonus definitions. Callers supply
    /// the complete source/inherited bonus flags before borrowing this object.
    pub(crate) fn set_weapon_set_flag_with_services(
        &mut self,
        flag: WeaponSetType,
        enabled: bool,
        bonus_flags: WeaponBonusConditionFlags,
        frame: u32,
        bonuses: &crate::weapon::WeaponBonusSet,
    ) -> crate::GameLogicResult<()> {
        self.change_weapon_set_flag(flag, enabled, |owner| {
            owner.weapon_set.update_weapon_set_with_services(
                owner.id,
                &owner.cur_weapon_set_flags,
                bonus_flags,
                frame,
                bonuses,
            )
        })
    }

    fn change_weapon_set_flag(
        &mut self,
        flag: WeaponSetType,
        enabled: bool,
        refresh: impl FnOnce(&mut Self) -> crate::GameLogicResult<()>,
    ) -> crate::GameLogicResult<()> {
        if enabled {
            self.cur_weapon_set_flags.set(flag);
        } else {
            self.cur_weapon_set_flags.clear(flag);
        }
        let result = refresh(self);
        if let Some(condition) = weapon_set_model_condition(flag) {
            if enabled {
                self.set_model_condition_state(condition);
            } else {
                self.clear_model_condition_state(condition);
            }
        }
        result
    }

    pub fn has_weapon_set_template(&self, flag: WeaponSetType) -> bool {
        let mut flags = WeaponSetFlags::new();
        flags.set(flag);
        self.weapon_set.find_weapon_template_set(&flags).is_some()
    }

    pub fn clear_weapon_set_flag(&mut self, flag: WeaponSetType) {
        let _ = self.change_weapon_set_flag(flag, false, Self::refresh_weapon_set);
    }

    /// Flag helpers for salvage armor upgrades.
    pub fn test_armor_set_flag(&self, flag: ArmorSetFlag) -> bool {
        if let Some(body) = &self.body {
            if let Ok(body_guard) = body.lock() {
                return body_guard.test_armor_set_flag(armor_set_type_for_flag(flag));
            }
        }
        self.armor_set_flags.test(flag)
    }

    pub fn set_armor_set_flag(&mut self, flag: ArmorSetFlag) {
        if let Some(body) = &self.body {
            if let Ok(mut body_guard) = body.lock() {
                let _ = body_guard.set_armor_set_flag(armor_set_type_for_flag(flag));
            }
        }
        self.armor_set_flags.set(flag);
    }

    pub fn clear_armor_set_flag(&mut self, flag: ArmorSetFlag) {
        if let Some(body) = &self.body {
            if let Ok(mut body_guard) = body.lock() {
                let _ = body_guard.clear_armor_set_flag(armor_set_type_for_flag(flag));
            }
        }
        self.armor_set_flags.clear(flag);
    }

    pub fn get_ammo_pip_info(&self) -> (i32, i32) {
        match self.weapon_set.find_ammo_pip_showing_weapon() {
            Some(w) => (
                w.get_template().get_clip_size(),
                w.get_remaining_ammo() as i32,
            ),
            None => (0, 0),
        }
    }

    pub fn reload_all_ammo(&mut self, now: bool) -> GameLogicResult<()> {
        let flags = self.weapon_bonus_condition
            | crate::weapon::weapon_bonus::container_passenger_bonus_flags(self.get_contained_by());
        self.weapon_set
            .reload_all_ammo_with_flags(self.id, flags, now)
    }

    pub fn release_weapon_lock(&mut self, lock_type: WeaponLockType) {
        self.weapon_set.release_weapon_lock(lock_type);
    }

    /// Get weapon in a specific slot (alias for get_weapon_in_weapon_slot for compatibility)
    pub fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.get_weapon_in_weapon_slot(slot)
    }

    /// Get a mutable reference to weapon in the specified slot
    pub fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapon_set.get_weapon_in_slot_mut(slot)
    }

    /// Set weapon lock state for a specific weapon slot
    /// C++ Reference: Object.cpp - weapon locking mechanism
    pub fn set_weapon_lock(
        &mut self,
        weapon_slot: WeaponSlotType,
        lock_type: WeaponLockType,
    ) -> bool {
        let locked = self.weapon_set.set_weapon_lock(weapon_slot, lock_type);
        if !locked {
            log::debug!(
                "Object {} failed to set weapon lock {:?} on slot {:?}",
                self.id,
                lock_type,
                weapon_slot
            );
        }
        locked
    }

    pub(in super::super) fn all_weapon_fire_flags(slot: WeaponSlotType) -> ModelConditionFlags {
        match slot {
            WeaponSlotType::Primary => {
                ModelConditionFlags::FiringA
                    | ModelConditionFlags::BetweenFiringShotsA
                    | ModelConditionFlags::ReloadingA
                    | ModelConditionFlags::PreAttackA
                    | ModelConditionFlags::UsingWeaponA
            }
            WeaponSlotType::Secondary => {
                ModelConditionFlags::FiringB
                    | ModelConditionFlags::BetweenFiringShotsB
                    | ModelConditionFlags::ReloadingB
                    | ModelConditionFlags::PreAttackB
                    | ModelConditionFlags::UsingWeaponB
            }
            WeaponSlotType::Tertiary => {
                ModelConditionFlags::FiringC
                    | ModelConditionFlags::BetweenFiringShotsC
                    | ModelConditionFlags::ReloadingC
                    | ModelConditionFlags::PreAttackC
                    | ModelConditionFlags::UsingWeaponC
            }
        }
    }

    pub fn adjust_model_condition_for_weapon_status(&mut self) {
        self.adjust_model_condition_for_weapon_status_at(crate::helpers::TheGameLogic::get_frame());
    }

    pub(crate) fn adjust_model_condition_for_weapon_status_at(&mut self, now: UnsignedInt) {
        let drawable = self.drawable.clone();
        let current_slot = self.weapon_set.get_current_weapon_slot();

        for slot_index in 0..WEAPONSLOT_COUNT {
            let slot = match slot_index {
                0 => WeaponSlotType::Primary,
                1 => WeaponSlotType::Secondary,
                _ => WeaponSlotType::Tertiary,
            };

            let Some(weapon) = self.weapon_set.get_weapon_in_slot(slot) else {
                self.last_weapon_condition[slot_index] =
                    crate::weapon::WeaponSetConditionType::None as u8;
                continue;
            };
            let condition_to_set = if slot != current_slot {
                crate::weapon::WeaponSetConditionType::None
            } else if weapon.get_last_shot_frame() == now {
                crate::weapon::WeaponSetConditionType::Firing
            } else if !self.test_status(ObjectStatusTypes::IsAttacking) {
                crate::weapon::WeaponSetConditionType::None
            } else {
                let weapon_status = weapon.peek_status_at(now);
                let mut condition = match weapon_status {
                    WeaponStatus::BetweenFiringShots => {
                        crate::weapon::WeaponSetConditionType::Between
                    }
                    WeaponStatus::ReloadingClip => crate::weapon::WeaponSetConditionType::Reloading,
                    WeaponStatus::PreAttack => crate::weapon::WeaponSetConditionType::PreAttack,
                    _ => crate::weapon::WeaponSetConditionType::None,
                };
                if weapon_status == WeaponStatus::ReadyToFire
                    && condition == crate::weapon::WeaponSetConditionType::None
                    && (self.test_status(ObjectStatusTypes::IsAimingWeapon)
                        || self.test_status(ObjectStatusTypes::IsFiringWeapon))
                {
                    condition = crate::weapon::WeaponSetConditionType::Between;
                }
                condition
            };

            // C++ records missing slots without a drawable, but present slot
            // condition caches and clip/model callbacks require a drawable.
            let Some(drawable) = drawable.as_ref() else {
                continue;
            };
            let remaining_ammo = weapon.get_remaining_ammo_at(now);
            let clip_size = weapon.get_template().clip_size as u32;
            if let Ok(mut draw_guard) = drawable.write() {
                draw_guard.update_drawable_clip_status(remaining_ammo, clip_size, slot);
            }

            let last_condition = self.last_weapon_condition[slot_index];
            if condition_to_set as u8 != last_condition {
                self.last_weapon_condition[slot_index] = condition_to_set as u8;
                let set_flags =
                    WeaponSet::get_model_condition_for_weapon_slot(slot, condition_to_set);
                if let Err(err) = self.clear_and_set_model_condition_flags(
                    Self::all_weapon_fire_flags(slot),
                    set_flags,
                ) {
                    log::debug!("Object::update_weapon_firing_status set flags failed: {err}");
                }
                self.stretch_preattack_animation_at(condition_to_set, slot, now);
            }
        }
    }

    // ========================================================================
    // WEAPON COMBAT (5 methods)
    // C++ Reference: Object.cpp getMostPercentReadyToFireAnyWeapon, etc.
    // ========================================================================

    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        self.weapon_set.get_most_percent_ready_to_fire_any_weapon()
    }

    pub fn get_weapon_in_weapon_slot_command_source_mask(&self, slot: WeaponSlotType) -> u32 {
        self.weapon_set.get_nth_command_source_mask(slot)
    }


    pub fn find_waypoint_following_capable_weapon(&mut self) -> Option<&mut Weapon> {
        self.weapon_set.find_waypoint_following_capable_weapon()
    }

    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        self.weapon_set.clear_leech_range_mode_for_all_weapons();
    }
}
