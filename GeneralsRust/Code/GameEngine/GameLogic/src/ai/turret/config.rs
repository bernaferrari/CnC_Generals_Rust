//! Stubbed TurretAI config and accessors (signatures preserved for callers).
use super::*;

impl TurretAI {

    pub fn new(_owner_id: ObjectID) -> Self {
        Self {
            current_angle: 0.0,
            current_pitch: 0.0,
            turrets_linked_cached: false,
            attack_ok_cached: false,
            enabled: false,
        }
    }

    pub fn get_current_angle(&self) -> f32 {
        self.current_angle
    }

    pub fn get_current_pitch(&self) -> f32 {
        self.current_pitch
    }

    pub fn set_pitch_rate(&mut self, _rate: f32) {}

    pub fn attack_ok_cached(&self) -> bool {
        self.attack_ok_cached
    }

    pub fn turrets_linked_cached(&self) -> bool {
        self.turrets_linked_cached
    }

    pub fn is_weapon_slot_on_turret(&self, _slot: WeaponSlotType) -> bool {
        false
    }

    pub fn get_turret_angle(&self) -> f32 {
        self.current_angle
    }

    pub fn get_turret_pitch(&self) -> f32 {
        self.current_pitch
    }

    pub fn is_trying_to_aim_at_target(&self, _target: ObjectID) -> bool {
        false
    }

    pub fn set_turret_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_turret_enabled(&self) -> bool {
        self.enabled
    }

    pub fn recenter_turret(&mut self) {}

    pub fn is_turret_in_natural_position(&self) -> bool {
        true
    }

}
