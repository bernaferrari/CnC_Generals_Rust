//! Stubbed weapon-firing methods for [`Object`].
// Original fire paths used weapon.observe_status() for position and weapon.observe_status() for target_id.

use super::*;

impl Object {
    pub fn fire_current_weapon_at_position(
        &mut self,
        _pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub fn fire_linked_turret_slot_at_position(&mut self, _slot: WeaponSlotType, _pos: &Coord3D) {}

    pub(crate) fn pre_fire_current_weapon_with_observations(
        &mut self,
        _frame: u32,
        _victim: ObjectID,
        _bonus: &crate::weapon::WeaponBonus,
    ) -> crate::GameLogicResult<()> {
        Ok(())
    }

    pub fn pre_fire_current_weapon(&mut self, _victim: Option<ObjectID>) {}

    pub fn set_firing_condition_for_current_weapon(&mut self) {}

    pub fn cancel_pre_attack_for_current_weapon(&mut self) {}

    pub fn fire_linked_turrets_at_position(&mut self, _position: &Coord3D) {}

    pub fn fire_current_weapon_at_target_id(
        &mut self,
        _target_id: ObjectID,
    ) -> Result<(), ObjectError> {
        Ok(())
    }

    pub(crate) fn fire_current_weapon_at_target_id_with_targeter(
        &mut self,
        _target_id: ObjectID,
        _base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<(), ObjectError> {
        Ok(())
    }

    pub fn get_last_shot_fired_frame(&self) -> u32 {
        0
    }

    pub fn get_num_consecutive_shots_fired_at_target(&self, _victim_id: ObjectID) -> i32 {
        0
    }
}
