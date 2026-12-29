//! Object-facing weapon and armor queries. Equipped slots and locks belong to [`WeaponSet`].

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

    pub fn get_weapon_in_weapon_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.get_weapon_in_slot(slot)
    }

    pub fn get_current_weapon(&self) -> Option<(&Weapon, WeaponSlotType)> {
        self.weapon_set.get_current_weapon()
    }

    pub fn has_any_weapon(&self) -> bool {
        self.weapon_set.has_any_weapon()
    }

    pub fn has_any_damage_weapon(&self) -> bool {
        self.weapon_set.has_any_damage_weapon()
    }

    pub fn is_out_of_ammo(&self) -> bool {
        // An unarmed object has no ammo state. The set itself treats an
        // empty list as all slots exhausted.
        self.has_any_weapon() && self.weapon_set.is_out_of_ammo()
    }

    pub fn has_weapon_to_deal_damage_type(&self, damage_type: crate::weapon::DamageType) -> bool {
        self.weapon_set.has_weapon_to_deal_damage_type(damage_type)
    }

    pub fn is_reload_time_shared(&self) -> bool {
        false
    }

    pub fn test_weapon_set_flag(&self, _flag: WeaponSetType) -> bool {
        false
    }

    pub fn set_weapon_set_flag(&mut self, _flag: WeaponSetType) {}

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

    pub fn release_weapon_lock(&mut self, lock_type: WeaponLockType) {
        self.weapon_set.release_weapon_lock(lock_type);
    }

    pub fn get_weapon_in_slot(&self, slot: WeaponSlotType) -> Option<&Weapon> {
        self.weapon_set.get_weapon_in_slot(slot)
    }

    pub fn get_weapon_in_slot_mut(&mut self, slot: WeaponSlotType) -> Option<&mut Weapon> {
        self.weapon_set.get_weapon_in_slot_mut(slot)
    }

    pub fn set_weapon_lock(
        &mut self,
        weapon_slot: WeaponSlotType,
        lock_type: WeaponLockType,
    ) -> bool {
        self.weapon_set.set_weapon_lock(weapon_slot, lock_type)
    }

    pub fn adjust_model_condition_for_weapon_status(&mut self) {}

    pub fn get_most_percent_ready_to_fire_any_weapon(&self) -> u32 {
        self.weapon_set.get_most_percent_ready_to_fire_any_weapon()
    }

    pub fn clear_leech_range_mode_for_all_weapons(&mut self) {
        self.weapon_set.clear_leech_range_mode_for_all_weapons();
    }
}
