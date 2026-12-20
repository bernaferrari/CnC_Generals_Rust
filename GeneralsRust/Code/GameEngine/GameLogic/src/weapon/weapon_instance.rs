//! Minimal no-op stub for `Weapon` matching externally referenced signatures.

use std::sync::{Arc, RwLock};

use super::DisarmDamageReaction;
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

    pub fn set_caller_held_source(
        &mut self,
        _source: &crate::object::Object,
        _bonus_flags: WeaponBonusConditionFlags,
    ) {
    }

    pub(crate) fn caller_source(&self, id: ObjectId) -> Option<&WeaponSource> {
        self.caller_held_source.as_ref().filter(|s| s.id == id)
    }

    pub fn clear_caller_held_source(&mut self) {}

    pub fn set_caller_veterancy(&mut self, _level: crate::common::VeterancyLevel) {}

    pub fn set_caller_team(&mut self, _team: Option<Arc<RwLock<crate::team::Team>>>) {}

    pub fn set_caller_barrel_count(&mut self, _count: i32) {}

    pub fn set_caller_player_mask(&mut self, _mask: crate::common::PlayerMaskType) {}

    pub fn set_caller_player(&mut self, _player: Option<Arc<RwLock<crate::player::Player>>>) {}

    pub fn take_pending_self_damage(&mut self) -> Option<crate::damage::DamageInfo> {
        None
    }

    pub fn take_pending_assault(&mut self) -> Option<Option<ObjectId>> {
        None
    }

    pub fn take_pending_mine_cleared(&mut self) -> bool {
        false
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

    pub fn fire_weapon_at_position(
        &mut self,
        _source: ObjectId,
        _position: &Coord3D,
    ) -> Result<(), WeaponError> {
        Ok(())
    }

    pub(crate) fn fire_weapon_at_position_with_bonus_and_reload_flag_with_source(
        &mut self,
        _source: ObjectId,
        _position: &Coord3D,
        _source_bonus_flags: crate::common::types::WeaponBonusConditionFlags,
        _container_bonus_flags: Option<crate::common::types::WeaponBonusConditionFlags>,
        _borrowed_source: Option<&mut crate::object::Object>,
    ) -> Result<bool, WeaponError> {
        Ok(false)
    }

    pub(crate) fn fire_weapon_at_position_no_range_check_with_source(
        &mut self,
        _source: ObjectId,
        _position: &Coord3D,
        _held_flags: WeaponBonusConditionFlags,
        _borrowed_source: Option<&mut crate::object::Object>,
    ) -> Result<bool, WeaponError> {
        Ok(false)
    }

    pub fn fire_projectile_detonation_weapon(
        &mut self,
        _source: ObjectId,
        _target: Option<ObjectId>,
        _position: Option<&Coord3D>,
        _extra_bonus_flags: crate::common::types::WeaponBonusConditionFlags,
        _inflict_damage: bool,
    ) -> Result<(), WeaponError> {
        Ok(())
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fire_weapon_with_bonus_and_reload_flag_with_source(
        &mut self,
        _source_id: ObjectId,
        _target_id: ObjectId,
        _current_frame: u32,
        _source_bonus_flags: crate::common::types::WeaponBonusConditionFlags,
        _container_bonus_flags: Option<crate::common::types::WeaponBonusConditionFlags>,
        _borrowed_source: Option<&mut crate::object::Object>,
        _base_targeter: Option<crate::object::unit::BaseAimTargeter<'_>>,
    ) -> Result<bool, WeaponError> {
        Ok(false)
    }

    pub fn pre_fire_weapon_with_consecutive(
        &mut self,
        _source: ObjectId,
        _victim: ObjectId,
        _consecutive_shots: Option<i32>,
        _held_bonus_flags: Option<WeaponBonusConditionFlags>,
    ) -> GameLogicResult<()> {
        Ok(())
    }

    pub(crate) fn pre_fire_with_observations_at(
        &mut self,
        _consecutive_shots: i32,
        _bonus: &WeaponBonus,
        _frame: u32,
    ) -> GameLogicResult<()> {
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

    pub(crate) fn compute_bonus_for_object(&self, _source: &crate::object::Object) -> WeaponBonus {
        WeaponBonus::new()
    }

    pub fn load_ammo_now(&mut self, _source: ObjectId) -> GameLogicResult<()> {
        Ok(())
    }

    pub(crate) fn reload_with_bonus(
        &mut self,
        _source: ObjectId,
        _bonus: &WeaponBonus,
        _load_instantly: bool,
    ) -> GameLogicResult<()> {
        Ok(())
    }

    pub(crate) fn reload_with_bonus_at(
        &mut self,
        _source: ObjectId,
        _bonus: &WeaponBonus,
        _load_instantly: bool,
        _frame: u32,
    ) -> GameLogicResult<()> {
        Ok(())
    }

    pub(crate) fn load_status(&self) -> WeaponStatus {
        WeaponStatus::OutOfAmmo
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

    pub fn get_status_at(&self, _current_frame: u32) -> WeaponStatus {
        WeaponStatus::OutOfAmmo
    }

    pub fn get_remaining_ammo(&self) -> u32 {
        0
    }

    pub(crate) fn get_remaining_ammo_at(&self, _frame: u32) -> u32 {
        0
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

    pub fn is_pitch_limited(&self) -> bool {
        false
    }

    pub fn set_leech_range_active(&mut self, _active: bool) {}

    pub fn has_leech_range(&self) -> bool {
        false
    }

    pub fn set_possible_next_shot_frame(&mut self, _frame: u32) {}

    pub fn set_status(&mut self, _status: WeaponStatus) {}

    pub fn set_max_shot_count(&mut self, _max_shots: i32) {}

    pub fn set_clip_percent_full(&mut self, _percent: f32, _allow_reduction: bool) {}

    pub fn on_weapon_bonus_change(
        &mut self,
        _flags: WeaponBonusConditionFlags,
    ) -> GameLogicResult<Option<u32>> {
        Ok(None)
    }

    pub fn get_template(&self) -> &Arc<WeaponTemplate> {
        &self.template
    }

    pub fn get_weapon_slot(&self) -> WeaponSlotType {
        self.weapon_slot
    }

    pub fn get_name(&self) -> &str {
        &self.template.name
    }

    pub fn get_last_shot_frame(&self) -> u32 {
        self.last_fire_frame
    }

    pub fn get_possible_next_shot_frame(&self) -> u32 {
        0
    }

    pub fn get_pre_attack_finished_frame(&self) -> u32 {
        0
    }

    pub fn set_pre_attack_finished_frame(&mut self, _frame: u32) {}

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

    pub fn is_clear_goal_firing_line_of_sight_terrain_pos(
        &self,
        _source_obj: ObjectId,
        _goal_pos: &Coord3D,
        _victim_pos: &Coord3D,
    ) -> bool {
        false
    }

    pub(crate) fn fire_with_disarm_damage(
        &mut self,
        _source_obj_id: ObjectId,
        _target_obj_id: ObjectId,
        _disarm_damage: Option<&mut DisarmDamageReaction<'_>>,
    ) -> Result<(), WeaponError> {
        Ok(())
    }
}
