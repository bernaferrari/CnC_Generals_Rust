use super::*;

// --- StrategyCenterGun Bombardment turret residual ---
/// Retail Strategy Center PRIMARY weapon.
pub const STRATEGY_CENTER_GUN_WEAPON: &str = "StrategyCenterGun";
/// Retail StrategyCenterGun PrimaryDamage.
pub const STRATEGY_CENTER_GUN_DAMAGE: f32 = 200.0;
/// Retail StrategyCenterGun PrimaryDamageRadius.
pub const STRATEGY_CENTER_GUN_PRIMARY_RADIUS: f32 = 25.0;
/// Retail StrategyCenterGun ScatterRadius / ScatterRadiusVsInfantry residual.
pub const STRATEGY_CENTER_GUN_SCATTER: f32 = 15.0;
pub const STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY: f32 = 15.0;
/// Retail StrategyCenterGun AttackRange.
pub const STRATEGY_CENTER_GUN_RANGE: f32 = 400.0;
/// Retail StrategyCenterGun MinimumAttackRange.
pub const STRATEGY_CENTER_GUN_MIN_RANGE: f32 = 100.0;
/// Retail StrategyCenterGun DelayBetweenShots 7000ms → 210 frames @ 30 FPS.
pub const STRATEGY_CENTER_GUN_DELAY_FRAMES: u32 = 210;
/// Residual projectile speed (WeaponSpeed 150 residual honesty).
pub const STRATEGY_CENTER_GUN_PROJECTILE_SPEED: f32 = 150.0;

/// Host residual Bombardment turret recenter wait before pack (1 second @ 30 FPS).
///
/// C++ waits for `isTurretInNaturalPosition` after `recenterTurret`. Host uses
/// angle-based frames when pitch/yaw are off natural; busy-only residual
/// (attacking / target / recent fire with natural angles) falls back to this.
pub const BATTLE_PLAN_TURRET_RECENTER_FRAMES: u32 = 30;

// --- Strategy Center Turret natural-position pitch/yaw residual ---

/// Retail NaturalTurretAngle (deg) — turret points backwards normally.
pub const STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG: f32 = -90.0;
/// Retail NaturalTurretPitch (deg) — half way between land and sky.
pub const STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG: f32 = 45.0;
/// Retail FirePitch (deg) — aim pitch when firing residual.
pub const STRATEGY_CENTER_FIRE_PITCH_DEG: f32 = 45.0;
/// Retail TurretTurnRate (deg/sec).
pub const STRATEGY_CENTER_TURRET_TURN_RATE_DEG_PER_SEC: f32 = 60.0;
/// Retail TurretPitchRate (deg/sec).
pub const STRATEGY_CENTER_TURRET_PITCH_RATE_DEG_PER_SEC: f32 = 60.0;
/// Turn rate residual → deg per logic frame @ 30 FPS.
pub const STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME: f32 =
    STRATEGY_CENTER_TURRET_TURN_RATE_DEG_PER_SEC / BATTLE_PLAN_LOGIC_FPS;
/// Pitch rate residual → deg per logic frame @ 30 FPS.
pub const STRATEGY_CENTER_TURRET_PITCH_DEG_PER_FRAME: f32 =
    STRATEGY_CENTER_TURRET_PITCH_RATE_DEG_PER_SEC / BATTLE_PLAN_LOGIC_FPS;
/// Angle equality residual epsilon (deg).
pub const STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG: f32 = 0.05;

// --- TurretAI idle-scan residual (Strategy Center AIUpdateInterface Turret) ---

/// Retail MinIdleScanInterval 500ms → 15 frames @ 30 FPS.
pub const STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES: u32 = 15;
/// Retail MaxIdleScanInterval 1000ms → 30 frames @ 30 FPS.
pub const STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES: u32 = 30;
/// Retail MinIdleScanAngle (deg off natural).
pub const STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG: f32 = 0.0;
/// Retail MaxIdleScanAngle (deg off natural).
pub const STRATEGY_CENTER_MAX_IDLE_SCAN_ANGLE_DEG: f32 = 60.0;

/// Default TurretAI RecenterTime residual (C++ `2 * LOGICFRAMES_PER_SECOND`).
///
/// Strategy Center Turret block does not set RecenterTime, so HoldTurret waits
/// **60** frames after idle-scan (or fire exit to HOLD) before RECENTER.
pub const STRATEGY_CENTER_RECENTER_TIME_FRAMES: u32 = 60;

/// Absolute frame when a HoldTurret residual started at `frame` should end.
pub fn hold_turret_until_frame(frame: u32) -> u32 {
    frame.saturating_add(STRATEGY_CENTER_RECENTER_TIME_FRAMES)
}

/// Whether HoldTurret residual has elapsed (`frame >= hold_until`).
pub fn hold_turret_elapsed(frame: u32, hold_until_frame: u32) -> bool {
    hold_until_frame > 0 && frame >= hold_until_frame
}

/// TurretAIIdleState::resetIdleScan draws from the receiving world.
pub(crate) fn idle_scan_interval_frames(
    random: &game_engine::common::random_value::SessionRandom,
) -> u32 {
    let min_iv = STRATEGY_CENTER_MIN_IDLE_SCAN_INTERVAL_FRAMES;
    let max_iv = STRATEGY_CENTER_MAX_IDLE_SCAN_INTERVAL_FRAMES.max(min_iv);
    random.next_int(min_iv as i32, max_iv as i32) as u32
}

/// TurretAIIdleScanState::classic_on_enter draws an offset and then its sign.
pub(crate) fn idle_scan_desired_offset_deg(
    random: &game_engine::common::random_value::SessionRandom,
) -> f32 {
    let span = (STRATEGY_CENTER_MAX_IDLE_SCAN_ANGLE_DEG - STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG)
        .max(0.0);
    let mut off = STRATEGY_CENTER_MIN_IDLE_SCAN_ANGLE_DEG + random.next_real(0.0, span);
    if random.next_int(0, 1) == 0 {
        off = -off;
    }
    off
}

/// Absolute idle-scan target yaw = NaturalTurretAngle + offset.
pub(crate) fn idle_scan_desired_angle_deg(
    random: &game_engine::common::random_value::SessionRandom,
) -> f32 {
    normalize_angle_deg(
        STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG + idle_scan_desired_offset_deg(random),
    )
}

/// Whether residual turret angles match a target pitch/yaw (eps gate).
pub fn turret_angles_at(
    angle_deg: f32,
    pitch_deg: f32,
    target_angle_deg: f32,
    target_pitch_deg: f32,
) -> bool {
    shortest_angle_delta_deg(angle_deg, target_angle_deg).abs()
        <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG
        && (pitch_deg - target_pitch_deg).abs() <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG
}

/// Step residual turret angles one frame toward an arbitrary pitch/yaw target.
///
/// Shared by recenter (natural) and idle-scan residual rotation.
pub fn step_turret_toward_angles(
    angle_deg: f32,
    pitch_deg: f32,
    target_angle_deg: f32,
    target_pitch_deg: f32,
) -> (f32, f32) {
    let da = shortest_angle_delta_deg(angle_deg, target_angle_deg);
    let step_a = da.abs().min(STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME) * da.signum();
    let new_angle = if da.abs() <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG {
        normalize_angle_deg(target_angle_deg)
    } else {
        normalize_angle_deg(angle_deg + step_a)
    };

    let dp = target_pitch_deg - pitch_deg;
    let step_p = dp.abs().min(STRATEGY_CENTER_TURRET_PITCH_DEG_PER_FRAME) * dp.signum();
    let new_pitch = if dp.abs() <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG {
        target_pitch_deg
    } else {
        pitch_deg + step_p
    };
    (new_angle, new_pitch)
}

/// Shortest signed delta from `from` to `to` in degrees (−180, 180].
pub fn shortest_angle_delta_deg(from: f32, to: f32) -> f32 {
    let mut d = to - from;
    while d > 180.0 {
        d -= 360.0;
    }
    while d <= -180.0 {
        d += 360.0;
    }
    d
}

/// Normalize angle to (−180, 180].
pub fn normalize_angle_deg(angle: f32) -> f32 {
    let mut a = angle % 360.0;
    if a > 180.0 {
        a -= 360.0;
    } else if a <= -180.0 {
        a += 360.0;
    }
    a
}

/// Whether residual turret pitch/yaw match NaturalTurretAngle / NaturalTurretPitch.
pub fn turret_angles_are_natural(angle_deg: f32, pitch_deg: f32) -> bool {
    shortest_angle_delta_deg(angle_deg, STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG).abs()
        <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG
        && (pitch_deg - STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG).abs()
            <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG
}

/// Step residual turret angles one frame toward natural (recenterTurret residual).
pub fn step_turret_toward_natural(angle_deg: f32, pitch_deg: f32) -> (f32, f32) {
    step_turret_toward_angles(
        angle_deg,
        pitch_deg,
        STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG,
        STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
    )
}

/// Frames needed to recenter residual angles at TurretTurn/PitchRate.
pub fn turret_recenter_frames_for_angles(angle_deg: f32, pitch_deg: f32) -> u32 {
    let da = shortest_angle_delta_deg(angle_deg, STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG).abs();
    let dp = (pitch_deg - STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG).abs();
    let fa = if da <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG {
        0
    } else {
        (da / STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME).ceil() as u32
    };
    let fp = if dp <= STRATEGY_CENTER_TURRET_ANGLE_EPS_DEG {
        0
    } else {
        (dp / STRATEGY_CENTER_TURRET_PITCH_DEG_PER_FRAME).ceil() as u32
    };
    fa.max(fp).max(1)
}

/// Residual aim angles when StrategyCenterGun fires at a world target.
///
/// Angle = atan2(dx, dz) degrees; pitch = FirePitch **45**.
pub fn strategy_center_turret_aim_at(
    center_x: f32,
    center_z: f32,
    target_x: f32,
    target_z: f32,
) -> (f32, f32) {
    let dx = target_x - center_x;
    let dz = target_z - center_z;
    let angle = normalize_angle_deg(dx.atan2(dz).to_degrees());
    (angle, STRATEGY_CENTER_FIRE_PITCH_DEG)
}

/// Whether Bombardment turret residual is in natural position for pack.
///
/// C++ `isTurretInNaturalPosition`: NaturalTurretAngle/Pitch equality.
/// Host residual also treats busy gun (attacking / target / recent fire) as
/// non-natural so pack waits for recenter (fail-closed busy coast).
pub fn strategy_center_turret_is_natural(
    is_attacking: bool,
    has_target: bool,
    last_fire_age_frames: Option<u32>,
) -> bool {
    strategy_center_turret_is_natural_with_angles(
        is_attacking,
        has_target,
        last_fire_age_frames,
        STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG,
        STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
    )
}

/// Natural-position residual with explicit pitch/yaw (C++ TurretAI angles).
pub fn strategy_center_turret_is_natural_with_angles(
    is_attacking: bool,
    has_target: bool,
    last_fire_age_frames: Option<u32>,
    angle_deg: f32,
    pitch_deg: f32,
) -> bool {
    if is_attacking || has_target {
        return false;
    }
    // Recently fired residual: within recenter window frames.
    if let Some(age) = last_fire_age_frames {
        if age < BATTLE_PLAN_TURRET_RECENTER_FRAMES {
            return false;
        }
    }
    turret_angles_are_natural(angle_deg, pitch_deg)
}

/// Frames for recenter residual: angle-based, or busy-coast fallback.
pub fn strategy_center_turret_recenter_frames(
    is_busy_non_natural: bool,
    angle_deg: f32,
    pitch_deg: f32,
) -> u32 {
    if turret_angles_are_natural(angle_deg, pitch_deg) {
        // Busy gate only (attacking/target/recent fire) — fixed coast residual.
        if is_busy_non_natural {
            BATTLE_PLAN_TURRET_RECENTER_FRAMES
        } else {
            1
        }
    } else {
        turret_recenter_frames_for_angles(angle_deg, pitch_deg)
    }
}

/// Reload time seconds residual for delay frames @ 30 FPS.
pub fn strategy_center_gun_reload_secs() -> f32 {
    (STRATEGY_CENTER_GUN_DELAY_FRAMES.max(1) as f32) / 30.0
}

/// Build residual StrategyCenterGun Weapon (Bombardment turret residual).
pub fn strategy_center_gun_weapon() -> Weapon {
    Weapon {
        damage: STRATEGY_CENTER_GUN_DAMAGE,
        range: STRATEGY_CENTER_GUN_RANGE,
        min_range: STRATEGY_CENTER_GUN_MIN_RANGE,
        reload_time: strategy_center_gun_reload_secs(),
        last_fire_time: 0.0,
        last_fire_frame: 0,
        ammo: None,
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: false,
        can_target_ground: true,
        projectile_speed: STRATEGY_CENTER_GUN_PROJECTILE_SPEED,
        pre_attack_delay: 0.0,
        splash_radius: STRATEGY_CENTER_GUN_PRIMARY_RADIUS,
        suspend_fx_frame: 0,
        reloading_clip: false,
        last_bonus_rof: 0.0,
        next_fire_frame: 0,
        reload_started_frame: 0,
        frame_clock_active: false,
        frame_clock_status: Default::default(),
    }
}

/// Residual damage at distance from impact (intended / primary ring).
pub fn strategy_center_gun_damage_at(distance_from_impact: f32) -> f32 {
    if distance_from_impact <= STRATEGY_CENTER_GUN_PRIMARY_RADIUS {
        STRATEGY_CENTER_GUN_DAMAGE
    } else {
        0.0
    }
}

/// C++ StrategyCenterGun ScatterRadius (**15**) + ScatterRadiusVsInfantry (**15**).
pub fn strategy_center_gun_scatter_aim(
    aim: glam::Vec3,
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
) -> (glam::Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(STRATEGY_CENTER_GUN_WEAPON, target_is_infantry);
    if scatter <= 0.0 {
        scatter = if target_is_infantry {
            STRATEGY_CENTER_GUN_SCATTER + STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY
        } else {
            STRATEGY_CENTER_GUN_SCATTER
        };
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (glam::Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

/// Whether StrategyCenterGun residual misses intended via scatter (all targets).
pub fn strategy_center_gun_scatter_misses(
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
    target_hit_radius: f32,
    target_is_infantry: bool,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    let scatter = if target_is_infantry {
        STRATEGY_CENTER_GUN_SCATTER + STRATEGY_CENTER_GUN_SCATTER_VS_INFANTRY
    } else {
        STRATEGY_CENTER_GUN_SCATTER
    };
    scatter_misses_intended_target(scatter, seed, target_hit_radius)
}

/// Whether residual target is in StrategyCenterGun range band (min..=max).
pub fn strategy_center_gun_in_range(distance: f32) -> bool {
    distance >= STRATEGY_CENTER_GUN_MIN_RANGE && distance <= STRATEGY_CENTER_GUN_RANGE
}

// --- Turret bone pitch/yaw drawable residual (presentation feed) ---

/// Host residual of AIUpdateInterface Turret bone drawable angles.
///
/// C++ W3DModelDraw uses Turret / TurretPitch bones driven by TurretAI
/// angles. Host residual exposes pitch/yaw for presentation consumers without
/// a full W3D bone hierarchy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostTurretBoneDrawable {
    /// Absolute yaw residual (deg) — NaturalTurretAngle residual default **-90**.
    pub yaw_deg: f32,
    /// Absolute pitch residual (deg) — NaturalTurretPitch residual default **45**.
    pub pitch_deg: f32,
    /// Whether angles match natural position residual.
    pub is_natural: bool,
}

/// Build residual turret bone drawable from host TurretAI angles.
pub fn strategy_center_turret_bone_drawable(
    yaw_deg: f32,
    pitch_deg: f32,
) -> HostTurretBoneDrawable {
    HostTurretBoneDrawable {
        yaw_deg,
        pitch_deg,
        is_natural: turret_angles_are_natural(yaw_deg, pitch_deg),
    }
}

/// Legal residual Strategy Center artillery target.
pub fn is_legal_strategy_center_gun_target(
    is_alive: bool,
    same_team: bool,
    is_neutral: bool,
    under_construction: bool,
    combat_kind: bool,
    is_air: bool,
) -> bool {
    is_alive && !same_team && !is_neutral && !under_construction && combat_kind && !is_air
    // ground residual only (can_target_air false)
}
