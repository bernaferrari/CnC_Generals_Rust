//! Minimal no-op stub for `Weapon` matching externally referenced signatures.

use std::sync::{Arc, RwLock};

use super::helpers::ObjectId;
use super::masks_enums::{WeaponBonus, WeaponBonusConditionFlags, WeaponError, WeaponSlotType, WeaponStatus};
use super::template::WeaponTemplate;
use crate::GameLogicResult;
use crate::common::Coord3D;
use crate::damage::DamageType;

/// Transient source values borrowed during a synchronous weapon call.
#[derive(Debug)]
pub(crate) struct WeaponSource {
    pub(crate) id: ObjectId,
    pub(crate) position: Coord3D,
    pub(crate) geometry: crate::common::GeometryInfo,
    pub(crate) is_bridge: bool,
    pub(crate) is_structure: bool,
    pub(crate) bonus_flags: WeaponBonusConditionFlags,
}

/// Minimal `Weapon` stub preserving fields and signatures required outside `weapon/`.
#[derive(Debug)]
pub struct Weapon {
    pub(crate) template: Arc<WeaponTemplate>,
    pub(crate) weapon_slot: WeaponSlotType,
    pub(crate) ammo_in_clip: u32,
    pub(crate) last_fire_frame: u32,
    pub(crate) shared_fire_sync: Option<(u32, WeaponStatus)>,
    pub(crate) shares_reload_time: bool,
    pub(crate) caller_held_source: Option<WeaponSource>,
    #[cfg(test)]
    pub(crate) when_last_reload_started: u32,
}

impl Weapon {
    pub fn new(template: Arc<WeaponTemplate>, weapon_slot: WeaponSlotType) -> Self {
        Self::new_at(template, weapon_slot, 0)
    }

    pub(crate) fn new_at(
        template: Arc<WeaponTemplate>,
        weapon_slot: WeaponSlotType,
        _frame: u32,
    ) -> Self {
        Self {
            template,
            weapon_slot,
            ammo_in_clip: 0,
            last_fire_frame: 0,
            shared_fire_sync: None,
            shares_reload_time: false,
            caller_held_source: None,
            #[cfg(test)]
            when_last_reload_started: 0,
        }
    }

    pub(crate) fn caller_source(&self, id: ObjectId) -> Option<&WeaponSource> {
        self.caller_held_source.as_ref().filter(|s| s.id == id)
    }

    pub fn is_within_target_pitch(&self, _source_obj: ObjectId, _target_obj: ObjectId) -> bool {
        false
    }

    pub(crate) fn is_within_target_pitch_for_objects(
        &self,
        _source: &crate::object::Object,
        _target: &crate::object::Object,
    ) -> bool {
        false
    }

    pub fn fire_weapon(
        &mut self,
        _source_id: ObjectId,
        _target_id: ObjectId,
        _current_frame: u32,
        _source_bonus_flags: crate::common::types::WeaponBonusConditionFlags,
        _container_bonus_flags: Option<crate::common::types::WeaponBonusConditionFlags>,
    ) -> Result<(), WeaponError> {
        Ok(())
    }

    pub fn estimate_weapon_damage(
        &self,
        _source_obj: ObjectId,
        _target_obj: Option<ObjectId>,
        _target_pos: Option<&Coord3D>,
    ) -> f32 {
        0.0
    }

    pub(crate) fn estimate_weapon_damage_for_objects(
        &self,
        _source: &crate::object::Object,
        _target: &crate::object::Object,
    ) -> f32 {
        0.0
    }

    pub(crate) fn estimate_weapon_damage_for_objects_with_bonus(
        &self,
        _source: &crate::object::Object,
        _target: &crate::object::Object,
        _bonus: &WeaponBonus,
        _status: WeaponStatus,
    ) -> f32 {
        0.0
    }

    pub(crate) fn get_attack_range_for_object(&self, _source: &crate::object::Object) -> f32 {
        0.0
    }

    pub fn load_ammo_now(&mut self, _source: ObjectId) -> GameLogicResult<()> {
        Ok(())
    }

    pub fn get_status(&self) -> WeaponStatus {
        WeaponStatus::OutOfAmmo
    }

    pub fn peek_status_at(&self, _current_frame: u32) -> WeaponStatus {
        WeaponStatus::OutOfAmmo
    }

    pub fn observe_status_at(&mut self, _current_frame: u32) -> WeaponStatus {
        WeaponStatus::OutOfAmmo
    }

    pub fn observe_status(&mut self) -> WeaponStatus {
        WeaponStatus::OutOfAmmo
    }

    pub fn get_percent_ready_to_fire(&self) -> f32 {
        0.0
    }

    pub fn get_attack_range(&self, _source: ObjectId) -> f32 {
        0.0
    }

    pub fn get_minimum_attack_range(&self) -> f32 {
        self.template.get_minimum_attack_range()
    }

    pub fn get_clip_reload_time(&self, _source: ObjectId) -> i32 {
        0
    }

    pub fn get_primary_damage_radius(&self, _source: ObjectId) -> f32 {
        0.0
    }

    pub fn is_damage_weapon(&self) -> bool {
        self.template.is_damage_weapon()
    }

    pub fn is_contact_weapon(&self) -> bool {
        self.template.is_contact_weapon()
    }

    pub fn get_damage_type(&self) -> DamageType {
        self.template.get_damage_type()
    }

    pub fn set_leech_range_active(&mut self, _active: bool) {}

    pub fn set_status(&mut self, _status: WeaponStatus) {}

    pub fn get_template(&self) -> &Arc<WeaponTemplate> {
        &self.template
    }

    pub fn get_weapon_slot(&self) -> WeaponSlotType {
        self.weapon_slot
    }

    pub fn get_name(&self) -> &str {
        &self.template.name
    }

    pub fn get_possible_next_shot_frame(&self) -> u32 {
        0
    }

    pub fn get_last_reload_started_frame(&self) -> u32 {
        0
    }

    pub fn get_continue_attack_range(&self) -> crate::common::Real {
        0.0
    }

    pub fn get_scatter_radius(&self) -> f32 {
        0.0
    }

    pub fn get_scatter_target_scalar(&self) -> f32 {
        0.0
    }

    pub fn is_clear_goal_firing_line_of_sight_terrain(
        &self,
        _source_obj: ObjectId,
        _goal_pos: &Coord3D,
        _target_obj: ObjectId,
    ) -> bool {
        false
    }

}
