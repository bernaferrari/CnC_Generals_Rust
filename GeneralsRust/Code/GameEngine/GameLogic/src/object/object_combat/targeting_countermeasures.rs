//! Stubbed targeting/countermeasure methods for [`Object`].

use super::*;

impl Object {
    pub fn choose_best_weapon_for_target(
        &mut self,
        _target: &Object,
        _criteria: WeaponChoiceCriteria,
        _cmd_source: CommandSourceType,
    ) -> bool {
        false
    }

    pub fn is_able_to_attack(&self) -> bool {
        false
    }

    pub(crate) fn is_able_to_attack_with_world(
        &self,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<bool, String> {
        Ok(false)
    }

    pub fn get_able_to_attack_specific_object(
        &self,
        _attack_type: AbleToAttackType,
        _target: &Object,
        _cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }

    pub(crate) fn get_able_to_attack_specific_object_for_objects(
        &self,
        _attack_type: AbleToAttackType,
        _target: &Object,
        _cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }

    pub(crate) fn get_able_to_attack_specific_object_with_world(
        &self,
        _attack_type: AbleToAttackType,
        _target: &Object,
        _cmd_source: CommandSourceType,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<CanAttackResult, String> {
        Ok(CanAttackResult::NotPossible)
    }

    pub fn get_able_to_use_weapon_against_target(
        &self,
        _attack_type: AbleToAttackType,
        _victim: &Object,
        _pos: &Coord3D,
        _cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }

    pub fn get_able_to_use_weapon_against_position(
        &self,
        _attack_type: AbleToAttackType,
        _pos: &Coord3D,
        _cmd_source: CommandSourceType,
    ) -> CanAttackResult {
        CanAttackResult::NotPossible
    }

    pub fn get_current_victim_id(&self) -> Option<ObjectID> {
        None
    }

    pub fn get_current_victim(&self) -> Option<Arc<RwLock<Object>>> {
        None
    }

    pub fn get_current_victim_pos(&self) -> Option<Coord3D> {
        None
    }

    pub fn get_crusher_level(&self) -> u32 {
        0
    }

    pub fn get_crushable_level(&self) -> u32 {
        0
    }

    pub fn can_crush_or_squish(&self, _other: &Object, _test_type: CrushSquishTestType) -> bool {
        false
    }

    pub fn get_anti_mask(&self) -> u32 {
        0
    }

    pub fn calculate_countermeasure_to_divert_to(&self, _victim: &Object) -> ObjectID {
        INVALID_ID
    }

    pub fn is_attacking(&self) -> bool {
        false
    }

    pub fn has_countermeasures(&self) -> bool {
        false
    }

    pub fn report_missile_for_countermeasures(&self, _missile_id: ObjectID) {}

    pub fn get_countermeasures_behavior_interface(&self) -> Option<BehaviorInterfaceHandle> {
        None
    }
}
