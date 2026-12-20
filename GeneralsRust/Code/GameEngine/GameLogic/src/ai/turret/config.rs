//! Stubbed TurretAI config and accessors (signatures preserved for callers).
use super::*;

impl TurretAI {
    pub(crate) fn apply_config(
        &mut self,
        _data: &game_engine::common::thing::ai_update_data::TurretAIData,
    ) {
    }

    pub fn new(owner_id: ObjectID) -> Self {
        Self {
            owner_id,
            current_angle: 0.0,
            current_pitch: 0.0,
            natural_angle: 0.0,
            natural_pitch: 0.0,
            turn_rate: DEFAULT_TURN_RATE,
            recenter_time: 0,
            min_idle_scan_interval: 0,
            max_idle_scan_interval: 0,
            min_idle_scan_angle: 0.0,
            max_idle_scan_angle: 0.0,
            sleep_until: 0,
            did_fire: false,
            turrets_linked_cached: false,
            attack_ok_cached: false,
            enabled: false,
            inter_turret_delay: 0,
        }
    }

    pub fn get_current_angle(&self) -> f32 {
        self.current_angle
    }

    pub fn set_current_angle(&mut self, angle: f32) {
        self.current_angle = angle;
    }

    pub fn get_current_pitch(&self) -> f32 {
        self.current_pitch
    }

    pub fn set_current_pitch(&mut self, pitch: f32) {
        self.current_pitch = pitch;
    }

    pub fn get_natural_angle(&self) -> f32 {
        self.natural_angle
    }

    pub fn set_natural_angle(&mut self, angle: f32) {
        self.natural_angle = angle;
    }

    pub fn get_natural_pitch(&self) -> f32 {
        self.natural_pitch
    }

    pub fn set_natural_pitch(&mut self, pitch: f32) {
        self.natural_pitch = pitch;
    }

    pub fn get_turn_rate(&self) -> f32 {
        self.turn_rate
    }

    pub fn set_turn_rate(&mut self, rate: f32) {
        self.turn_rate = rate;
    }

    pub fn set_pitch_rate(&mut self, _rate: f32) {}

    pub fn get_recenter_time(&self) -> u32 {
        self.recenter_time
    }

    pub fn set_recenter_time(&mut self, time: u32) {
        self.recenter_time = time;
    }

    pub fn get_min_idle_scan_interval(&self) -> u32 {
        self.min_idle_scan_interval
    }

    pub fn get_max_idle_scan_interval(&self) -> u32 {
        self.max_idle_scan_interval
    }

    pub fn set_idle_scan_interval_range(&mut self, min: u32, max: u32) {
        self.min_idle_scan_interval = min;
        self.max_idle_scan_interval = max;
    }

    pub fn get_min_idle_scan_angle(&self) -> f32 {
        self.min_idle_scan_angle
    }

    pub fn get_max_idle_scan_angle(&self) -> f32 {
        self.max_idle_scan_angle
    }

    pub fn set_idle_scan_angle_range(&mut self, min: f32, max: f32) {
        self.min_idle_scan_angle = min;
        self.max_idle_scan_angle = max;
    }

    pub fn get_continuous_fire_expiration_frame(&self) -> u32 {
        0
    }

    pub fn get_sleep_until(&self) -> u32 {
        self.sleep_until
    }

    pub fn set_sleep_until(&mut self, frame: u32) {
        self.sleep_until = frame;
    }

    pub fn get_did_fire(&self) -> bool {
        self.did_fire
    }

    pub fn set_did_fire(&mut self, value: bool) {
        self.did_fire = value;
    }

    pub fn set_turrets_linked_cached(&mut self, value: bool) {
        self.turrets_linked_cached = value;
    }

    pub fn set_attack_ok_cached(&mut self, value: bool) {
        self.attack_ok_cached = value;
    }

    pub fn attack_ok_cached(&self) -> bool {
        self.attack_ok_cached
    }

    pub fn set_goal_object_id_cached(&mut self, _id: crate::common::ObjectID) {}

    pub fn set_last_command_source_cached(&mut self, _source: crate::common::CommandSourceType) {}

    pub fn turrets_linked_cached(&self) -> bool {
        self.turrets_linked_cached
    }

    pub fn set_next_mood_check_cached(&mut self, _frame: u32) {}

    pub fn take_reset_mood_check(&mut self) -> bool {
        false
    }

    pub fn take_clear_turret_sync(&mut self) -> Option<TurretType> {
        None
    }

    pub fn take_idle_mood_check(&mut self) -> bool {
        false
    }

    pub fn get_play_rot_sound(&self) -> bool {
        false
    }

    pub fn get_play_pitch_sound(&self) -> bool {
        false
    }

    pub fn set_turret_weapon_slots_mask(&mut self, _mask: u32) {}

    pub fn is_weapon_slot_on_turret(&self, _slot: WeaponSlotType) -> bool {
        false
    }

    pub fn is_owners_cur_weapon_on_turret(&self) -> bool {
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

    pub fn get_turret_fire_angle_sweep_for_weapon_slot(&self, _slot: WeaponSlotType) -> f32 {
        0.0
    }

    pub fn set_turret_fire_angle_sweep_for_weapon_slot(
        &mut self,
        _slot: WeaponSlotType,
        _sweep: f32,
    ) {
    }

    pub fn get_turret_sweep_speed_modifier_for_weapon_slot(&self, _slot: WeaponSlotType) -> f32 {
        1.0
    }

    pub fn set_turret_sweep_speed_modifier_for_weapon_slot(
        &mut self,
        _slot: WeaponSlotType,
        _modifier: f32,
    ) {
    }

    pub fn set_min_pitch(&mut self, _pitch: f32) {}

    pub fn set_ground_unit_pitch(&mut self, _pitch: f32) {}

    pub fn set_turret_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn is_turret_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_initially_disabled(&mut self, _disabled: bool) {}

    pub fn set_fires_while_turning(&mut self, _fires: bool) {}

    pub fn set_inter_turret_delay(&mut self, delay: u32) {
        self.inter_turret_delay = delay;
    }

    pub fn get_inter_turret_delay(&self) -> u32 {
        self.inter_turret_delay
    }

    pub fn recenter_turret(&mut self) {}

    pub fn is_turret_in_natural_position(&self) -> bool {
        true
    }

    pub fn friend_is_sweep_enabled(&self) -> bool {
        false
    }

    pub fn set_allows_pitch(&mut self, _value: bool) {}

    pub fn set_fire_pitch(&mut self, _pitch: f32) {}

    pub fn friend_get_next_idle_mood_target_frame(&self) -> u32 {
        0
    }
}
