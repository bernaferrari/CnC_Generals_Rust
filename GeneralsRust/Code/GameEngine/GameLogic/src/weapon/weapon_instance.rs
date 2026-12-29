//! Minimal no-op stub for `Weapon` matching externally referenced signatures.

use std::sync::Arc;

use super::helpers::ObjectId;
use super::masks_enums::{WeaponBonus, WeaponError, WeaponSlotType, WeaponStatus};
use super::template::WeaponTemplate;
use crate::GameLogicResult;
use crate::common::Coord3D;
use crate::damage::DamageType;

/// This compatibility handle identifies a weapon and its slot. Source and
/// target observations belong to the individual range or bonus query.
#[derive(Debug)]
pub struct Weapon {
    pub(crate) template: Arc<WeaponTemplate>,
    weapon_slot: WeaponSlotType,
}

impl Weapon {
    pub fn new(template: Arc<WeaponTemplate>, weapon_slot: WeaponSlotType) -> Self {
        Self {
            template,
            weapon_slot,
        }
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
