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

    pub fn pre_fire_current_weapon(&mut self, _victim: Option<ObjectID>) {}

    pub fn set_firing_condition_for_current_weapon(&mut self) {}

    pub fn cancel_pre_attack_for_current_weapon(&mut self) {}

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

}
