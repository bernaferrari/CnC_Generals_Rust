//! Stubbed damage/healing methods for [`Object`].

use super::*;

impl Object {
    pub fn apply_structure_rubble_pose(&mut self) {}

    pub(crate) fn apply_structure_rubble_pose_for_state(
        &mut self,
        _state: crate::common::BodyDamageType,
    ) {
    }

    pub fn attempt_damage(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub(crate) fn set_body_max_health_with_owner(
        &mut self,
        _max_health: f32,
        _change_type: crate::object::body::MaxHealthChangeType,
    ) -> bool {
        false
    }

    pub(crate) fn set_body_initial_health_with_owner(&mut self, _initial_health: i32) -> bool {
        false
    }

    pub(crate) fn attempt_damage_with_attacker(
        &mut self,
        _damage_info: &mut DamageInfo,
        _attacker: Option<&mut Object>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub(crate) fn attempt_damage_with_attacker_targeter(
        &mut self,
        _damage_info: &mut DamageInfo,
        _attacker: Option<&mut Object>,
        _base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub fn attempt_healing(
        &mut self,
        _amount: Real,
        _source: Option<&Object>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    pub fn attempt_healing_from_sole_benefactor(
        &mut self,
        _amount: Real,
        _source: Option<&Object>,
        _duration: UnsignedInt,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }

    pub fn get_sole_healing_benefactor(&self) -> ObjectID {
        INVALID_ID
    }

    pub fn estimate_damage(&self, _damage_info: &DamageInfoInput) -> Real {
        0.0
    }

    pub fn kill(&mut self, _damage_type: Option<DamageType>, _death_type: Option<DeathType>) {}

    pub fn notify_subdual_damage(&mut self, _amount: Real) {}

    pub fn do_status_damage(&mut self, _status: ObjectStatusTypes, _duration: Real) {}

    pub fn do_temp_weapon_bonus(
        &mut self,
        _status: WeaponBonusConditionType,
        _duration: UnsignedInt,
    ) {
    }

    pub fn get_health_percentage(&self) -> f32 {
        1.0
    }

    pub fn get_health(&self) -> f32 {
        0.0
    }

    pub fn get_last_damage_info(&self) -> Option<DamageInfo> {
        None
    }

    pub fn get_last_death_type(&self) -> Option<DeathType> {
        None
    }

    pub fn get_max_health(&self) -> f32 {
        0.0
    }

    pub fn set_health(&mut self, _new_health: f32) -> Result<(), ObjectError> {
        Ok(())
    }

    pub fn heal(&mut self, _amount: f32) -> Result<(), ObjectError> {
        Ok(())
    }

    pub fn heal_completely(&mut self) -> Result<(), ObjectError> {
        Ok(())
    }

    pub fn attempt_damage_with_return(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<f32, ObjectError> {
        Ok(0.0)
    }

    pub(crate) fn attempt_minefield_drain(
        &mut self,
        _amount: Real,
        _current: &UpdateModulePtr,
        _destroy: &mut dyn FnMut(&mut Object),
    ) -> Result<f32, ObjectError> {
        Ok(0.0)
    }

    pub fn kill_with_type(
        &mut self,
        _damage_type: Option<DamageType>,
        _death_type: Option<DeathType>,
    ) -> Result<(), ObjectError> {
        Ok(())
    }
}
