//! Stubbed TurretAI aiming methods (signatures preserved for callers).
use super::*;

impl TurretAI {
    pub fn compute_desired_aim_pitch(
        &self,
        _origin: &Coord3D,
        _target: &Coord3D,
        _origin_height_above: f32,
        _attack_range: f32,
    ) -> f32 {
        0.0
    }

    pub(super) fn start_rot_or_pitch_sound(&mut self) {}

    pub(super) fn stop_rot_or_pitch_sound(&mut self) {}

    pub fn friend_turn_towards_angle(
        &mut self,
        _desired_angle: f32,
        _rate_modifier: f32,
        _rel_thresh: f32,
    ) -> bool {
        false
    }

    pub fn friend_turn_towards_pitch(&mut self, _desired_pitch: f32, _rate_modifier: f32) -> bool {
        false
    }

    pub fn calculate_angle_to_target(&self, _target_id: ObjectID) -> Option<f32> {
        None
    }

    pub fn rotate_towards_angle(&mut self, _desired_angle: f32) -> bool {
        false
    }

    pub fn pitch_towards_angle(&mut self, _desired_pitch: f32) -> bool {
        false
    }

    pub fn is_aimed_at_target(&self, _target_id: ObjectID) -> bool {
        false
    }

    pub fn can_fire_at_target(&self, _target_id: ObjectID) -> bool {
        false
    }

    pub fn is_target_in_weapon_range(&self, _target_id: ObjectID) -> bool {
        false
    }

    pub fn friend_is_any_weapon_in_range_of(&self, _target_id: ObjectID) -> bool {
        false
    }

    pub fn update_aim_state(&mut self) -> StateReturnType {
        StateReturnType::Continue
    }
}
