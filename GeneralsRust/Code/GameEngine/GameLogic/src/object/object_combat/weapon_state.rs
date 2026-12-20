//! Stubbed weapon/armor state methods for [`Object`].

use super::*;

impl Object {
    pub fn get_weapon_bonus_condition(&self) -> WeaponBonusConditionFlags {
        WeaponBonusConditionFlags::default()
    }

    pub fn set_weapon_bonus_condition(&mut self, _condition: WeaponBonusConditionType) {}

    pub fn clear_weapon_bonus_condition(&mut self, _condition: WeaponBonusConditionType) {}

    pub fn weapon_bonus_multiplier(&self) -> f32 {
        1.0
    }

    pub fn refresh_weapon_set(&mut self) -> crate::GameLogicResult<()> {
        Ok(())
    }

    pub fn get_weapon_in_weapon_slot(&self, _slot: WeaponSlotType) -> Option<&Weapon> {
        None
    }

    pub fn get_current_weapon(&self) -> Option<(&Weapon, WeaponSlotType)> {
        None
    }

    pub fn has_any_weapon(&self) -> bool {
        false
    }

    pub fn has_any_damage_weapon(&self) -> bool {
        false
    }

    pub fn is_out_of_ammo(&self) -> bool {
        false
    }

    pub(crate) fn observe_out_of_ammo_at(&mut self, _frame: UnsignedInt) -> bool {
        false
    }

    pub(crate) fn is_out_of_ammo_at(&self, _frame: UnsignedInt) -> bool {
        false
    }

    pub fn get_largest_weapon_range(&self) -> f32 {
        0.0
    }

    pub fn has_weapon_to_deal_damage_type(&self, _damage_type: crate::weapon::DamageType) -> bool {
        false
    }

    pub fn is_reload_time_shared(&self) -> bool {
        false
    }

    pub fn test_weapon_set_flag(&self, _flag: WeaponSetType) -> bool {
        false
    }

    pub fn set_weapon_set_flag(&mut self, _flag: WeaponSetType) {}

    pub(crate) fn set_weapon_set_flag_with_services(
        &mut self,
        _flag: WeaponSetType,
        _enabled: bool,
        _bonus_flags: WeaponBonusConditionFlags,
        _frame: u32,
        _bonuses: &crate::weapon::WeaponBonusSet,
    ) -> crate::GameLogicResult<()> {
        Ok(())
    }

    pub fn has_weapon_set_template(&self, _flag: WeaponSetType) -> bool {
        false
    }

    pub fn test_armor_set_flag(&self, _flag: ArmorSetFlag) -> bool {
        false
    }

    pub fn set_armor_set_flag(&mut self, _flag: ArmorSetFlag) {}

    pub fn clear_armor_set_flag(&mut self, _flag: ArmorSetFlag) {}

    pub fn get_ammo_pip_info(&self) -> (i32, i32) {
        (0, 0)
    }

    pub fn reload_all_ammo(&mut self, _now: bool) -> GameLogicResult<()> {
        Ok(())
    }

    pub fn release_weapon_lock(&mut self, _lock_type: WeaponLockType) {}

    pub fn get_weapon_in_slot(&self, _slot: WeaponSlotType) -> Option<&Weapon> {
        None
    }

    pub fn get_weapon_in_slot_mut(&mut self, _slot: WeaponSlotType) -> Option<&mut Weapon> {
        None
    }

    pub fn set_weapon_lock(
        &mut self,
        _weapon_slot: WeaponSlotType,
        _lock_type: WeaponLockType,
    ) -> bool {
        false
    }

    pub(in super::super) fn all_weapon_fire_flags(_slot: WeaponSlotType) -> ModelConditionFlags {
        ModelConditionFlags::empty()
    }

    pub fn adjust_model_condition_for_weapon_status(&mut self) {}

    pub(crate) fn adjust_model_condition_for_weapon_status_at(&mut self, _now: UnsignedInt) {}

    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        0
    }

    pub fn get_weapon_in_weapon_slot_command_source_mask(&self, _slot: WeaponSlotType) -> u32 {
        0
    }

    pub fn find_waypoint_following_capable_weapon(&mut self) -> Option<&mut Weapon> {
        None
    }

    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {}
}
