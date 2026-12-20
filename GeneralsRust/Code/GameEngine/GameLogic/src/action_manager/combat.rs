use super::TheActionManager;
use crate::ai::CommandSourceType;
use crate::attack::{ATTACKRESULT_NOT_POSSIBLE, AbleToAttackType, CanAttackResult};
use crate::object::Object;
use crate::weapon::WeaponSlotType;

impl TheActionManager {
    pub fn can_fire_weapon_at_location(
        _obj: &Object,
        _loc: &crate::common::Coord3D,
        _command_source: CommandSourceType,
        _slot: WeaponSlotType,
        _object_in_way: Option<&Object>,
    ) -> bool {
        false
    }

    pub fn can_fire_weapon_at_object(
        _obj: &Object,
        _target: &Object,
        _command_source: CommandSourceType,
        _slot: WeaponSlotType,
    ) -> bool {
        false
    }

    pub fn get_can_attack_object(
        _obj: &Object,
        _object_to_attack: &Object,
        _command_source: CommandSourceType,
        _attack_type: AbleToAttackType,
    ) -> CanAttackResult {
        ATTACKRESULT_NOT_POSSIBLE
    }

    pub(crate) fn get_can_attack_object_with_world(
        _obj: &Object,
        _object_to_attack: &Object,
        _command_source: CommandSourceType,
        _attack_type: AbleToAttackType,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<CanAttackResult, String> {
        Ok(ATTACKRESULT_NOT_POSSIBLE)
    }

    pub(super) fn get_can_attack_object_inner(
        obj: &Object,
        object_to_attack: &Object,
        _command_source: CommandSourceType,
        _attack_type: AbleToAttackType,
        _world: Option<&dyn crate::modules::ai_world::AiWorld>,
        ability: impl FnOnce() -> Result<bool, String>,
    ) -> Result<CanAttackResult, String> {
        if obj.is_effectively_dead()
            || object_to_attack.is_effectively_dead()
            || obj.get_id() == object_to_attack.get_id()
        {
            return Ok(ATTACKRESULT_NOT_POSSIBLE);
        }
        let _ = ability()?;
        Ok(ATTACKRESULT_NOT_POSSIBLE)
    }
}
