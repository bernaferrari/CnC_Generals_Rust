//! Stubbed AI target acquisition (signatures preserved for callers).
use super::*;

impl AI {

    pub(crate) fn get_adjusted_vision_range_for_source(
        &self,
        _source: &Object,
        _factors_to_consider: u32,
        _attitude: Option<AIAttitudeType>,
    ) -> Real {
        0.0
    }
}

