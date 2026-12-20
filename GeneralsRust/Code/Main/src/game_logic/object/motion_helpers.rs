use super::*;

pub(crate) fn actual_speed_is_zero(o: &Object) -> bool {
    o.movement.velocity.x.abs() < 1e-4 && o.movement.velocity.z.abs() < 1e-4
}

/// C++ calcSlowDownDist residual (host units).
/// C++ AIStates isSamePosition residual (2D, dist/10 tolerance).
pub fn is_same_position_residual(
    our_pos: glam::Vec3,
    prev_target: glam::Vec3,
    cur_target: glam::Vec3,
) -> bool {
    let dx = cur_target.x - prev_target.x;
    let dz = cur_target.z - prev_target.z;
    let to_x = cur_target.x - our_pos.x;
    let to_z = cur_target.z - our_pos.z;
    const TOLERANCE_FACTOR: f32 = 1.0 / 100.0;
    let tolerance_sqr = (to_x * to_x + to_z * to_z) * TOLERANCE_FACTOR;
    dx * dx + dz * dz <= tolerance_sqr
}

pub fn calc_slow_down_dist(cur_speed: f32, desired_speed: f32, max_braking: f32) -> f32 {
    let delta = cur_speed - desired_speed;
    if delta <= 0.0 {
        return 0.0;
    }
    // Locomotor.cpp:62-73 has no epsilon floor. Zero divides as authored;
    // negative braking contributes its magnitude after the early return.
    let braking = max_braking.abs();
    let dist = (delta * delta / braking) * 0.5;
    const FUDGE: f32 = 1.05;
    dist * FUDGE
}

/// C++ PhysicsBehavior default friction residuals (per-frame).
/// C++ MOTIVE_FRAMES = LOGICFRAMES_PER_SECOND/3 residual.
pub const MOTIVE_FRAMES_RESIDUAL: u32 = 10;
/// C++ AIAttackApproachTargetState::MIN_RECOMPUTE_TIME residual.
pub const MIN_RECOMPUTE_TIME_RESIDUAL: u32 = 10;
pub const DEFAULT_FORWARD_FRICTION_RESIDUAL: f32 = 0.15;
pub const DEFAULT_LATERAL_FRICTION_RESIDUAL: f32 = 0.15;
pub const DEFAULT_Z_FRICTION_RESIDUAL: f32 = 0.8;
pub const DEFAULT_AERO_FRICTION_RESIDUAL: f32 = 0.0;
pub const MIN_AERO_FRICTION_RESIDUAL: f32 = 0.0;
/// C++ MIN_NON_AERO_FRICTION residual.
pub const MIN_NON_AERO_FRICTION_RESIDUAL: f32 = 0.01;
pub const MAX_FRICTION_RESIDUAL: f32 = 0.99;

/// C++ PhysicsBehavior isVerySmall3D residual threshold.
pub const VERY_SMALL_VEL: f32 = 0.01;
/// Authored BounceSound event name used by OCL debris / tests. Not a default.
pub const BOUNCE_SOUND_DEFAULT: &str = "BodyFallGeneric";
/// C++ doBounceSound NORMAL_VEL_Z residual.
pub const BOUNCE_NORMAL_VEL_Z: f32 = 0.25;
/// C++ doBounceSound NORMAL_MASS residual.
pub const BOUNCE_NORMAL_MASS: f32 = 50.0;

/// C++ MuLaw residual used by doBounceSound volume adjust.
pub fn bounce_mulaw(x: f32, max_x: f32, mu: f32) -> f32 {
    let max_x = max_x.max(1e-6);
    let ax = (x.abs() / max_x).min(1.0);
    let s = if x >= 0.0 { 1.0 } else { -1.0 };
    s * (1.0 + mu * ax).ln() / (1.0 + mu).ln()
}

/// C++ NormalizeToRange residual.
pub fn bounce_normalize_to_range(v: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    if (b - a).abs() < 1e-9 {
        return c;
    }
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    c + t * (d - c)
}

/// C++ doBounceSound volume residual from fall dy and mass.
pub fn bounce_sound_volume_residual(fall_dy: f32, mass: f32) -> f32 {
    let mut vel = fall_dy.abs();
    if vel > BOUNCE_NORMAL_VEL_Z {
        vel = BOUNCE_NORMAL_VEL_Z;
    }
    let mut m = mass.abs();
    if m > BOUNCE_NORMAL_MASS {
        m = BOUNCE_NORMAL_MASS;
    }
    let mut vol = bounce_normalize_to_range(
        bounce_mulaw(vel, BOUNCE_NORMAL_VEL_Z, 500.0),
        -1.0,
        1.0,
        0.25,
        1.0,
    );
    vol *= bounce_normalize_to_range(
        bounce_mulaw(m, BOUNCE_NORMAL_MASS, 500.0),
        -1.0,
        1.0,
        0.25,
        1.0,
    );
    vol.clamp(0.25, 1.0)
}
