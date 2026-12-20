//! Stubbed experience/veterancy methods for [`Object`].

use super::*;

impl Object {
    pub fn score_the_kill(&mut self, _victim: &Object) {}

    pub(crate) fn score_self_kill(&mut self) {}

    pub fn on_veterancy_level_changed(
        &mut self,
        _old_level: VeterancyLevel,
        _new_level: VeterancyLevel,
        _provide_feedback: bool,
    ) {
    }

    pub fn with_experience_tracker<R>(&self, _f: impl FnOnce(&ExperienceTracker) -> R) -> Option<R> {
        None
    }

    pub fn with_experience_tracker_mut<R>(
        &mut self,
        _f: impl FnOnce(&mut ExperienceTracker) -> R,
    ) -> Option<R> {
        None
    }

    pub fn get_veterancy_level(&self) -> VeterancyLevel {
        VeterancyLevel::Regular
    }

    pub fn set_veterancy_level_with_side_effects(
        &mut self,
        _new_level: VeterancyLevel,
        _provide_feedback: bool,
    ) -> bool {
        false
    }

    pub fn set_experience_and_level_with_side_effects(
        &mut self,
        _experience: i32,
        _provide_feedback: bool,
    ) -> bool {
        false
    }

    pub fn add_experience_points_with_side_effects(
        &mut self,
        _experience_gain: i32,
        _can_scale_for_bonus: bool,
    ) -> bool {
        false
    }

    pub fn gain_exp_for_level_with_side_effects(
        &mut self,
        _levels_to_gain: i32,
        _can_scale_for_bonus: bool,
    ) -> bool {
        false
    }
}
