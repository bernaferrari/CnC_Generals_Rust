//! Selected locomotor template facts and archived mode ordinals.
//!
//! C++ Locomotor.cpp:417–488 defines the authored field units, and
//! LocomotorSet selects one of these definitions for the actor's surface.

const LOGIC_FPS: f32 = crate::common::game_common::LOGICFRAMES_PER_SECOND as f32;
use super::ini_locomotor::{
    LocomotorAppearance as SourceLocomotorAppearance,
    LocomotorBehaviorZ as SourceLocomotorBehaviorZ, LocomotorTemplate,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Actors retain a specific admitted template across future catalog overrides.
pub type LocomotorBinding = Arc<LocomotorDefinition>;

const LOCO_BIGNUM: f32 = 99999.0;
pub const DEFAULT_MIN_TURN_SPEED: f32 = LOCO_BIGNUM;
pub const DEFAULT_LOCOMOTOR_LIFT_CAP: f32 = LOCO_BIGNUM;
pub const DEFAULT_LOCOMOTOR_BRAKING: f32 = LOCO_BIGNUM * LOGIC_FPS * LOGIC_FPS;

/// C++ INI::parseDurationReal for LocomotorTemplate::SlideIntoPlaceTime.
pub fn slide_into_place_frames(milliseconds: f32) -> f32 {
    milliseconds * LOGIC_FPS / 1000.0
}

/// C++ `LocomotorBehaviorZ` (`Locomotor.h:68-78`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum LocomotorBehaviorZ {
    #[default]
    NoZMotiveForce = 0,
    SeaLevel = 1,
    SurfaceRelativeHeight = 2,
    AbsoluteHeight = 3,
    FixedSurfaceRelativeHeight = 4,
    FixedAbsoluteHeight = 5,
    RelativeToGroundAndBuildings = 6,
    SmoothRelativeToHighestLayer = 7,
}

impl LocomotorBehaviorZ {
    pub fn to_ordinal(self) -> u8 {
        self as u8
    }
    pub fn from_ordinal(v: u8) -> Self {
        match v {
            1 => LocomotorBehaviorZ::SeaLevel,
            2 => LocomotorBehaviorZ::SurfaceRelativeHeight,
            3 => LocomotorBehaviorZ::AbsoluteHeight,
            4 => LocomotorBehaviorZ::FixedSurfaceRelativeHeight,
            5 => LocomotorBehaviorZ::FixedAbsoluteHeight,
            6 => LocomotorBehaviorZ::RelativeToGroundAndBuildings,
            7 => LocomotorBehaviorZ::SmoothRelativeToHighestLayer,
            _ => LocomotorBehaviorZ::NoZMotiveForce,
        }
    }
}

/// Locomotor appearance with the persisted Rust ordinal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum LocomotorAppearance {
    #[default]
    Other = 0,
    LegsTwo = 1,
    WheelsFour = 2,
    Treads = 3,
    Hover = 4,
    Wings = 5,
    Thrust = 6,
    Motorcycle = 7,
    Climber = 8,
}

impl LocomotorAppearance {
    pub fn is_wheeled(self) -> bool {
        matches!(self, Self::WheelsFour | Self::Motorcycle)
    }

    pub fn turn_scaled(self) -> bool {
        matches!(self, Self::Treads | Self::LegsTwo | Self::Climber)
    }

    pub fn to_ordinal(self) -> u8 {
        self as u8
    }
    pub fn from_ordinal(v: u8) -> Self {
        match v {
            1 => LocomotorAppearance::LegsTwo,
            2 => LocomotorAppearance::WheelsFour,
            3 => LocomotorAppearance::Treads,
            4 => LocomotorAppearance::Hover,
            5 => LocomotorAppearance::Wings,
            6 => LocomotorAppearance::Thrust,
            7 => LocomotorAppearance::Motorcycle,
            8 => LocomotorAppearance::Climber,
            _ => LocomotorAppearance::Other,
        }
    }
}

impl From<SourceLocomotorAppearance> for LocomotorAppearance {
    fn from(source: SourceLocomotorAppearance) -> Self {
        use SourceLocomotorAppearance as Source;
        match source {
            Source::LegsTWO => Self::LegsTwo,
            Source::WheelsFOUR => Self::WheelsFour,
            Source::Treads => Self::Treads,
            Source::Hover => Self::Hover,
            Source::Thrust => Self::Thrust,
            Source::Wings => Self::Wings,
            Source::Climber => Self::Climber,
            Source::Motorcycle => Self::Motorcycle,
            Source::Other => Self::Other,
        }
    }
}

impl From<SourceLocomotorBehaviorZ> for LocomotorBehaviorZ {
    fn from(source: SourceLocomotorBehaviorZ) -> Self {
        use SourceLocomotorBehaviorZ as Source;
        match source {
            Source::NoZMotiveForce => Self::NoZMotiveForce,
            Source::SeaLevel => Self::SeaLevel,
            Source::SurfaceRelativeHeight => Self::SurfaceRelativeHeight,
            Source::AbsoluteHeight => Self::AbsoluteHeight,
            Source::FixedSurfaceRelativeHeight => Self::FixedSurfaceRelativeHeight,
            Source::FixedAbsoluteHeight => Self::FixedAbsoluteHeight,
            Source::RelativeToGroundAndBuildings => Self::RelativeToGroundAndBuildings,
            Source::SmoothRelativeToHighestLayer => Self::SmoothRelativeToHighestLayer,
        }
    }
}

/// Movement rates resolved from a LocomotorTemplate (dist/sec, rads/sec).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocomotorMovementRates {
    pub max_speed: f32,
    pub acceleration: f32,
    pub turn_rate: f32,
}

/// Locomotor constants consumed by C++ `Drawable::calcPhysicsXform*`.
///
/// These values intentionally remain in the source `Locomotor.ini` units.
/// Unlike [`LocomotorMovementRates`], they are not converted to per-second host
/// units. GameClient applies these spring and damping coefficients at the
/// 30 Hz logic cadence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocomotorVisualPhysics {
    pub accel_pitch_limit: f32,
    pub decel_pitch_limit: f32,
    pub bounce_kick: f32,
    pub pitch_stiffness: f32,
    pub roll_stiffness: f32,
    pub pitch_damping: f32,
    pub roll_damping: f32,
    pub pitch_by_z_vel_coef: f32,
    pub thrust_roll: f32,
    pub wobble_rate: f32,
    pub min_wobble: f32,
    pub max_wobble: f32,
    pub forward_vel_coef: f32,
    pub lateral_vel_coef: f32,
    pub forward_accel_coef: f32,
    pub lateral_accel_coef: f32,
    pub uniform_axial_damping: f32,
    pub has_suspension: bool,
    pub maximum_wheel_extension: f32,
    pub maximum_wheel_compression: f32,
    pub wheel_turn_angle: f32,
    pub rudder_correction_degree: f32,
    pub rudder_correction_rate: f32,
    pub elevator_correction_degree: f32,
    pub elevator_correction_rate: f32,
}

/// Completed immutable facts for the selected authored locomotor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocomotorDefinition {
    pub movement: LocomotorMovementRates,
    /// Authored inputs for the Drawable physics transform.
    pub visual_physics: LocomotorVisualPhysics,
    pub max_speed_damaged: f32,
    pub acceleration_damaged: f32,
    pub turn_rate_damaged: f32,
    pub braking: f32,
    /// Common retains these authored INI values in units/second, unlike
    /// Speed/Acceleration/TurnRate/Braking which its parser converts to frames.
    pub min_speed: f32,
    pub min_turn_speed: f32,
    pub behavior_z: LocomotorBehaviorZ,
    pub appearance: LocomotorAppearance,
    pub extra_2d_friction: f32,
    pub apply_2d_friction_when_airborne: bool,
    /// C++ LocomotorTemplate::m_allowMotiveForceWhileAirborne.
    pub allow_motive_force_while_airborne: bool,
    /// C++ LocomotorTemplate::m_locomotorWorksWhenDead.
    pub locomotor_works_when_dead: bool,
    /// C++ LocomotorTemplate::m_airborneTargetingHeight (INT_MAX if omitted).
    pub airborne_targeting_height: i32,
    pub can_move_backward: bool,
    pub downhill_only: bool,
    pub max_lift: f32,
    pub max_lift_damaged: f32,
    pub speed_limit_z: f32,
    pub preferred_height: f32,
    pub preferred_height_damping: f32,
    pub circling_radius: f32,
    /// C++ LocomotorTemplate::m_maxThrustAngle (radians).
    pub max_thrust_angle: f32,
    pub turn_pivot_offset: f32,
    /// C++ LocomotorTemplate::m_wanderWidthFactor (0 = weave off).
    pub wander_width_factor: f32,
    /// C++ LocomotorTemplate::m_wanderLengthFactor (phase increment divisor).
    pub wander_length_factor: f32,
    /// C++ AIWanderInPlaceState reads this from the current locomotor.
    pub wander_about_point_radius: f32,
    pub stick_to_ground: bool,
    /// C++ LocomotorTemplate::m_closeEnoughDist (default 1.0).
    pub close_enough_dist: f32,
    /// C++ `LocomotorTemplate::m_isCloseEnoughDist3D`.
    pub close_enough_dist_3d: bool,
    /// Authored `SlideIntoPlaceTime` expressed in logic frames (Locomotor.cpp:474).
    pub ultra_accurate_slide_factor: f32,
    pub locomotor_surfaces: u32,
    /// C++ `LocomotorTemplate::m_movePriority` (`GroupMovementPriority`):
    /// 0 = MOVES_BACK, 1 = MOVES_MIDDLE (default), 2 = MOVES_FRONT.
    pub move_priority: i32,
}

pub fn movement_rates(t: &LocomotorTemplate) -> LocomotorMovementRates {
    // Store: dist/frame, dist/frame², rads/frame → host: dist/sec, dist/sec², rads/sec.
    let max_speed = t.max_speed * LOGIC_FPS;
    // Source ctor zeros are valid (notably FreeFallLocomotor). Omitted
    // damaged fields use a negative sentinel, not authored zero.
    let acceleration = t.acceleration * LOGIC_FPS * LOGIC_FPS;
    let turn_rate = t.max_turn_rate * LOGIC_FPS;
    LocomotorMovementRates {
        max_speed,
        acceleration,
        turn_rate,
    }
}

pub fn admit_locomotor_definition(t: &LocomotorTemplate) -> Option<LocomotorBinding> {
    const FPS: f32 = LOGIC_FPS;
    let movement = movement_rates(t);
    let acceleration = |value: f32| {
        if value >= 0.0 {
            value * FPS * FPS
        } else {
            movement.acceleration
        }
    };
    let turn_rate = |value: f32| {
        if value >= 0.0 {
            value * FPS
        } else {
            movement.turn_rate
        }
    };
    let surface_mask = t.surfaces.0;
    // A valid C++ Locomotor set can contain distinct ground and cliff
    // templates.  This binding is one selected template, so its own source
    // surface mask—not the object's generic KindOf fallback—is authoritative.
    if surface_mask == 0 {
        return None;
    }
    Some(Arc::new(LocomotorDefinition {
        movement,
        visual_physics: LocomotorVisualPhysics {
            accel_pitch_limit: t.accel_pitch_limit,
            decel_pitch_limit: t.decel_pitch_limit,
            bounce_kick: t.bounce_kick,
            pitch_stiffness: t.pitch_stiffness,
            roll_stiffness: t.roll_stiffness,
            pitch_damping: t.pitch_damping,
            roll_damping: t.roll_damping,
            pitch_by_z_vel_coef: t.pitch_by_z_vel_coef,
            thrust_roll: t.thrust_roll,
            wobble_rate: t.wobble_rate,
            min_wobble: t.min_wobble,
            max_wobble: t.max_wobble,
            forward_vel_coef: t.forward_vel_coef,
            lateral_vel_coef: t.lateral_vel_coef,
            forward_accel_coef: t.forward_accel_coef,
            lateral_accel_coef: t.lateral_accel_coef,
            uniform_axial_damping: t.uniform_axial_damping,
            has_suspension: t.has_suspension,
            maximum_wheel_extension: t.maximum_wheel_extension,
            maximum_wheel_compression: t.maximum_wheel_compression,
            wheel_turn_angle: t.wheel_turn_angle,
            rudder_correction_degree: t.rudder_correction_degree,
            rudder_correction_rate: t.rudder_correction_rate,
            elevator_correction_degree: t.elevator_correction_degree,
            elevator_correction_rate: t.elevator_correction_rate,
        },
        max_speed_damaged: if t.max_speed_damaged >= 0.0 {
            t.max_speed_damaged * FPS
        } else {
            movement.max_speed
        },
        acceleration_damaged: acceleration(t.acceleration_damaged),
        turn_rate_damaged: turn_rate(t.max_turn_rate_damaged),
        braking: {
            // C++ ctor/getBraking apply an independent BIGNUM cap in frame².
            // Convert the effective value to host sec², including the default;
            // authored zero/negative values retain their meaning and sign.
            let braking = if t.braking > LOCO_BIGNUM {
                LOCO_BIGNUM
            } else {
                t.braking
            };
            braking * FPS * FPS
        },
        min_speed: t.min_speed,
        // C++ LocomotorTemplate ctor leaves m_minTurnSpeed = BIGNUM (Locomotor.cpp:272).
        min_turn_speed: if t.min_turn_speed == 0.0 {
            DEFAULT_MIN_TURN_SPEED
        } else {
            t.min_turn_speed
        },
        behavior_z: t.behavior_z.into(),
        appearance: t.appearance.into(),
        extra_2d_friction: t.extra_2d_friction,
        apply_2d_friction_when_airborne: t.apply_2d_friction_when_airborne,
        allow_motive_force_while_airborne: t.allow_motive_force_while_airborne,
        locomotor_works_when_dead: t.locomotor_works_when_dead,
        airborne_targeting_height: t.airborne_targeting_height,
        can_move_backward: t.can_move_backward,
        downhill_only: t.downhill_only,
        // Common already stored Lift/LiftDamaged as parseAccelerationReal (/900).
        // handleBehaviorZ / calcLiftToUseAtPt are dt-less per-frame Euler, so
        // do not inflate back to per-sec² (C++ Locomotor.cpp:428-437).
        max_lift: t.lift,
        max_lift_damaged: if t.lift_damaged >= 0.0 {
            t.lift_damaged
        } else {
            t.lift
        },
        // Common stores SpeedLimitZ as raw dist/sec. Omitted BIGNUM stays
        // in its sentinel domain.
        speed_limit_z: if t.speed_limit_z >= 1_000_000.0 {
            999_999.0
        } else {
            t.speed_limit_z / FPS
        },
        preferred_height: t.preferred_height,
        preferred_height_damping: t.preferred_height_damping,
        circling_radius: t.circling_radius,
        // Common INI store keeps authored degrees; C++ parseAngleReal → radians.
        max_thrust_angle: t.max_thrust_angle * std::f32::consts::PI / 180.0,
        turn_pivot_offset: t.turn_pivot_offset,
        wander_width_factor: t.wander_width_factor,
        wander_length_factor: if t.wander_length_factor.abs() < 1.0e-6 {
            1.0
        } else {
            t.wander_length_factor
        },
        wander_about_point_radius: t.wander_about_point_radius,
        stick_to_ground: t.stick_to_ground,
        close_enough_dist: if t.close_enough_dist.is_finite() && t.close_enough_dist >= 0.0 {
            t.close_enough_dist
        } else {
            1.0
        },
        close_enough_dist_3d: t.is_close_enough_dist_3d,
        ultra_accurate_slide_factor: slide_into_place_frames(
            t.ultra_accurate_slide_into_place_factor,
        ),
        locomotor_surfaces: surface_mask,
        move_priority: t.move_priority as i32,
    }))
}
