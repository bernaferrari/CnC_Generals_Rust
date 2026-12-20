//! Stubbed AI target acquisition (signatures preserved for callers).
use super::*;

pub fn resolve_attack_priority_info_for_object(_owner_id: ObjectID) -> Option<AttackPriorityInfo> {
    None
}

pub(super) fn resolve_attack_priority_info_for_source(
    _owner: &Object,
) -> Option<AttackPriorityInfo> {
    None
}

impl AI {
    pub(crate) fn attack_priority_info_for_source(
        &self,
        _source: &Object,
    ) -> Option<AttackPriorityInfo> {
        None
    }

    pub fn find_closest_enemy(
        &self,
        _me: ObjectId,
        _range: Real,
        _qualifiers: u32,
        _info: Option<&AttackPriorityInfo>,
        _optional_filter: Option<&dyn PartitionFilter>,
    ) -> Result<Option<ObjectId>, AiError> {
        Ok(None)
    }

    pub(crate) fn find_closest_enemy_for_source(
        &self,
        _source: &Object,
        _range: Real,
        _qualifiers: u32,
        _info: Option<&AttackPriorityInfo>,
        _optional_filter: Option<&dyn PartitionFilter>,
    ) -> Result<Option<ObjectId>, AiError> {
        Ok(None)
    }

    pub fn get_adjusted_vision_range_for_object(
        &self,
        _object: ObjectId,
        _factors_to_consider: u32,
    ) -> Result<Real, AiError> {
        Ok(0.0)
    }

    pub(crate) fn get_adjusted_vision_range_for_source(
        &self,
        _source: &Object,
        _factors_to_consider: u32,
        _attitude: Option<AIAttitudeType>,
    ) -> Real {
        0.0
    }
}

pub(crate) fn select_enemy_candidates<E>(
    _candidates: impl IntoIterator<Item = ObjectID>,
    _range: Real,
    _uses_priorities: bool,
    _distance_modifier: Real,
    _filter: impl FnMut(ObjectID) -> Result<Option<Real>, E>,
    _priority: impl FnMut(ObjectID) -> Result<Option<(i32, Real)>, E>,
) -> Result<Option<ObjectID>, E> {
    Ok(None)
}

pub(crate) fn adjusted_vision_range(
    _ai_data: &AiData,
    _source: &Object,
    _factors_to_consider: u32,
    _attitude: Option<AIAttitudeType>,
    _controller_is_human: Option<bool>,
    _weapon_range: Real,
) -> Real {
    0.0
}
