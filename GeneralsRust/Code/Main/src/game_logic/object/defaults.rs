use super::*;

pub(super) fn default_one_f32() -> f32 {
    1.0
}

pub(super) fn default_fast_as_possible() -> f32 {
    999_999.0
}

/// C++ `LAYER_GROUND` (`PathfindLayerEnum::Ground = 1`).
pub(super) fn default_pathfind_layer_ground() -> u8 {
    1
}

pub(super) fn default_pitch_roll_yaw_factor() -> f32 {
    2.0
}

/// C++ DEFAULT_TURN_RATE residual (radians/frame).
pub(crate) fn default_turret_turn_rate() -> f32 {
    0.01
}

/// C++ default recenter wait residual (2 * LOGICFRAMES_PER_SECOND).
pub(crate) fn default_turret_recenter_frames() -> u32 {
    60
}

pub(crate) fn default_mood_attack_check_rate() -> u32 {
    // C++ AIUpdateModuleData ctor: LOGICFRAMES_PER_SECOND * 2.
    60
}

pub(crate) fn default_vision_range() -> f32 {
    // C++ Object.cpp:270 copies ThingTemplate::m_visionRange (default 0).
    0.0
}

pub(super) fn default_max_shots() -> i32 {
    -1
}

pub(super) fn default_experience_scalar() -> f32 {
    1.0
}

pub(super) fn default_braking() -> f32 {
    crate::game_logic::locomotor_bootstrap::DEFAULT_HOST_BRAKING
}

pub(super) fn default_donut_timer() -> u32 {
    // C++ ctor seeds now+2.5s; MAX means start_move / first wheels apply stamps it.
    u32::MAX
}

pub(super) fn default_airborne_targeting_height() -> i32 {
    // C++ LocomotorTemplate::m_airborneTargetingHeight = INT_MAX (Locomotor.cpp:314).
    i32::MAX
}

pub(super) fn default_unset_pathfind_cell() -> (i32, i32) {
    (-1, -1)
}

pub(super) fn default_crushable_level() -> u8 {
    255
}

pub(super) fn default_true() -> bool {
    true
}

pub(super) fn default_physics_mass() -> f32 {
    1.0
}

pub(super) fn default_forward_friction() -> f32 {
    DEFAULT_FORWARD_FRICTION_RESIDUAL
}
pub(super) fn default_lateral_friction() -> f32 {
    DEFAULT_LATERAL_FRICTION_RESIDUAL
}
pub(super) fn default_z_friction() -> f32 {
    DEFAULT_Z_FRICTION_RESIDUAL
}
pub(super) fn default_invalid_vel_mag() -> f32 {
    -1.0
}

pub(super) fn default_min_fall_speed_for_damage() -> f32 {
    Object::min_fall_speed_for_damage()
}
pub(super) fn default_fall_height_damage_factor() -> f32 {
    1.0
}
