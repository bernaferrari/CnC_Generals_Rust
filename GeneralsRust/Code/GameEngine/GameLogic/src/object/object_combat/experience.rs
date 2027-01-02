//! Stubbed experience/veterancy methods for [`Object`].

use super::*;

impl Object {
    pub(crate) fn score_the_kill(&mut self, _victim: &Object) {}

    pub(crate) fn get_veterancy_level(&self) -> VeterancyLevel {
        VeterancyLevel::Regular
    }

    pub(crate) fn set_experience_and_level_with_side_effects(
        &mut self,
        _experience: i32,
        _provide_feedback: bool,
    ) -> bool {
        false
    }
}
