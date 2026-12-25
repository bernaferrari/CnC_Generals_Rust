//! Stubbed AI target acquisition (signatures preserved for callers).
use super::*;

impl AI {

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

