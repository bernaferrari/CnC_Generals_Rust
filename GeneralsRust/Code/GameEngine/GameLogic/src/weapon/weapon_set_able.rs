//! Minimal no-op stubs for `WeaponSet` targeting eligibility.

use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::{CommandSourceType, Coord3D, ObjectID, Relationship};
use crate::modules::ai_world::AiWorld;

use super::super::masks_enums::{WeaponAntiMask, WeaponSlotType};
use super::WeaponSet;

/// Exclusive victim anti-mask stub.
pub fn get_victim_anti_mask(_victim_id: ObjectID) -> u32 {
    WeaponAntiMask::GROUND
}

pub(super) fn get_victim_anti_mask_for_object(_victim: &crate::object::Object) -> u32 {
    WeaponAntiMask::GROUND
}

/// Apparent-controller player block check stub.
#[inline]
pub fn apparent_controller_blocks_player(
    _apparent_controller_present: bool,
    _source_team_to_apparent_default: Relationship,
    _from_player: bool,
    _script_targetable: bool,
    _source_to_victim: Relationship,
) -> bool {
    false
}

impl WeaponSet {
    pub fn get_able_to_attack_specific_object(
        &self,
        _attack_type: AbleToAttackType,
        _source_obj: ObjectID,
        _target_obj: ObjectID,
        _command_source: CommandSourceType,
        _specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }

    pub(crate) fn get_able_to_attack_specific_object_for_objects(
        &self,
        _attack_type: AbleToAttackType,
        _source: &crate::object::Object,
        _target: &crate::object::Object,
        _command_source: CommandSourceType,
        _specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }

    pub(crate) fn get_able_to_attack_specific_object_with_world(
        &self,
        _attack_type: AbleToAttackType,
        _source: &crate::object::Object,
        _target: &crate::object::Object,
        _command_source: CommandSourceType,
        _specific_slot: Option<WeaponSlotType>,
        _world: &dyn AiWorld,
    ) -> Result<CanAttackResult, String> {
        Ok(CanAttackResult::NotPossible)
    }

    pub fn get_able_to_use_weapon_against_target(
        &self,
        _attack_type: AbleToAttackType,
        _source_obj: ObjectID,
        _target_obj: Option<ObjectID>,
        _target_pos: Option<&Coord3D>,
        _command_source: CommandSourceType,
        _specific_slot: Option<WeaponSlotType>,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }
}
