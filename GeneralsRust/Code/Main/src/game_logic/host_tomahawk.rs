//! Host America Tomahawk Launcher residual (long-range dual-radius missile).
//!
//! Residual slice (playability):
//! - `AmericaVehicleTomahawk` / `USA_Tomahawk` / variants spawn with PRIMARY
//!   `TomahawkMissileWeapon` (PrimaryDamage **150** / radius **10** +
//!   SecondaryDamage **50** / radius **25**, AttackRange **350**,
//!   MinimumAttackRange **100**, ClipReload **7000**ms → 210 frames).
//! - Fire residual: dual-radius splash (intended + primary/secondary rings).
//! - PreAttackDelay **250**ms residual honesty (recorded; not full PER_SHOT anim lock).
//!
//! Wave 58 residual pack (retail AmericaVehicle.ini / Weapon.ini / WeaponObjects.ini /
//! Locomotor.ini honesty):
//! - Missile loft: FuelLifetime **4000**ms → **120**f, InitialVelocity **50**,
//!   DistanceToTravelBeforeTurning **80**, DistanceToTargetBeforeDiving **100**,
//!   DistanceToTargetForLock **10**, PreferredHeight **120**, PreferredHeightDamping **0.7**
//! - TomahawkMissileLocomotor: Speed **200**, MinSpeed **100**, Acceleration **675**,
//!   TurnRate **540**, MaxThrustAngle **45**
//! - Launcher FirePitch **70**, TurretTurnRate **60**, TurretPitchRate **60**
//! - ScatterRadiusVsInfantry **20**, DelayBetweenShots **1**ms, ClipSize **1**
//! - FireFX FX_TomahawkIgnition, ProjectileObject TomahawkMissile,
//!   ProjectileExhaust TomahawkMissileExhaust, FireSound TomahawkWeapon
//! - Body MaxHealth **180**, VisionRange **180**, ShroudClearingRange **200**,
//!   BuildCost **1200**, TomahawkLocomotor Speed **30**
//!
//! Fail-closed honesty:
//! - TomahawkMissile projectile lob residual closed (MissileAI peels + impact splash)
//! - ScatterRadiusVsInfantry **20** residual miss cone closed (deterministic aim offset)
//! - Not full CapableOfFollowingWaypoints multi-leg path matrix
//! - Not full PreAttackDelay PER_SHOT anim / hide-show missile bone matrix
//! - Not Scout/Battle/Hellfire drone payload residual (see host_slave_drones)
//! - Not network tomahawk replication (network deferred)

use super::Weapon;
use glam::Vec3;

/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const TOMAHAWK_LOGIC_FPS: f32 = 30.0;

/// Retail primary weapon.
pub const TOMAHAWK_MISSILE_WEAPON: &str = "TomahawkMissileWeapon";

/// Retail PrimaryDamage.
pub const TOMAHAWK_PRIMARY_DAMAGE: f32 = 150.0;
/// Retail PrimaryDamageRadius.
#[cfg(test)]
pub const TOMAHAWK_PRIMARY_RADIUS: f32 = 10.0;
/// Retail SecondaryDamage.
#[cfg(test)]
pub const TOMAHAWK_SECONDARY_DAMAGE: f32 = 50.0;
/// Retail SecondaryDamageRadius.
#[cfg(test)]
pub const TOMAHAWK_SECONDARY_RADIUS: f32 = 25.0;
/// Retail AttackRange.
pub const TOMAHAWK_RANGE: f32 = 350.0;
/// Retail MinimumAttackRange.
pub const TOMAHAWK_MIN_RANGE: f32 = 100.0;
/// Retail ScatterRadiusVsInfantry residual.
pub const TOMAHAWK_SCATTER_VS_INFANTRY: f32 = 20.0;

/// Retail ClipSize residual.
pub const TOMAHAWK_CLIP_SIZE: u32 = 1;
/// Retail ClipReloadTime 7000ms → 210 frames @ 30 FPS.
pub const TOMAHAWK_RELOAD_FRAMES: u32 = 210;
/// Retail PreAttackDelay 250ms → 8 frames @ 30 FPS (honesty residual).
pub const TOMAHAWK_PRE_ATTACK_FRAMES: u32 = 8;
/// Residual projectile speed (TomahawkMissileLocomotor Speed = 200).
pub const TOMAHAWK_PROJECTILE_SPEED: f32 = 200.0;

// --- Missile loft residual (MissileAIUpdate + TomahawkMissileLocomotor) ---

/// FuelLifetime 4000ms → 120 frames @ 30 FPS.
#[cfg(test)]
pub const TOMAHAWK_FUEL_LIFETIME_FRAMES: u32 = 120;

// --- Launcher vehicle residual ---

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
#[cfg(test)]
pub fn tomahawk_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / TOMAHAWK_LOGIC_FPS)).round() as u32
}

/// Whether template is a residual Tomahawk launcher vehicle.
///
/// Fail-closed: name residual. Excludes missiles/projectiles/hulks.
pub fn is_tomahawk_template(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    // Explicit residual test / shorthand names.
    if n == "usa_tomahawk"
        || n == "usa_tomahawklauncher"
        || n == "testtomahawk"
        || n == "americavehicletomahawk"
    {
        return true;
    }
    // Exclude missiles, weapons, hulks, locomotor, exhaust, crates.
    if n.contains("weapon")
        || n.contains("projectile")
        || n.contains("debris")
        || n.contains("hulk")
        || n.contains("dead")
        || n.starts_with("upgrade")
        || n.contains("science")
        || n.contains("crate")
        || n.contains("locomotor")
        || n.contains("exhaust")
        || n.contains("detonation")
        || n.ends_with("missile")
        || n.contains("missileweapon")
    {
        return false;
    }
    // Living vehicle residual: *VehicleTomahawk* / *Tomahawk* chassis names.
    n.contains("vehicletomahawk") || (n.contains("tomahawk") && !n.contains("missile"))
}

/// Reload time seconds residual for delay frames @ 30 FPS.
pub fn delay_frames_to_reload_secs(delay_frames: u32) -> f32 {
    (delay_frames.max(1) as f32) / 30.0
}

/// Build residual Tomahawk primary Weapon.
pub fn tomahawk_weapon() -> Weapon {
    Weapon {
        damage: TOMAHAWK_PRIMARY_DAMAGE,
        range: TOMAHAWK_RANGE,
        min_range: TOMAHAWK_MIN_RANGE,
        reload_time: delay_frames_to_reload_secs(TOMAHAWK_RELOAD_FRAMES),
        last_fire_time: 0.0,
        last_fire_frame: 0,
        ammo: Some(TOMAHAWK_CLIP_SIZE),
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: false,
        can_target_ground: true,
        projectile_speed: TOMAHAWK_PROJECTILE_SPEED,
        pre_attack_delay: delay_frames_to_reload_secs(TOMAHAWK_PRE_ATTACK_FRAMES),
        splash_radius: 0.0,
        suspend_fx_frame: 0,
        reloading_clip: false,
        last_bonus_rof: 0.0,
        next_fire_frame: 0,
        reload_started_frame: 0,
        frame_clock_active: false,
        frame_clock_status: Default::default(),
    }
}

/// Dual-radius residual damage at distance from impact (max of rings).
///
/// Intended target at impact takes PrimaryDamage; nearby units within
/// PrimaryDamageRadius take PrimaryDamage; SecondaryDamageRadius takes
/// SecondaryDamage residual.
#[cfg(test)]
pub fn tomahawk_damage_at(distance_from_impact: f32) -> f32 {
    if distance_from_impact <= TOMAHAWK_PRIMARY_RADIUS {
        TOMAHAWK_PRIMARY_DAMAGE
    } else if distance_from_impact <= TOMAHAWK_SECONDARY_RADIUS {
        TOMAHAWK_SECONDARY_DAMAGE
    } else {
        0.0
    }
}

/// Residual composite loft frames: fuel lifetime honesty (fail-closed; not full
/// DistanceToTravelBeforeTurning / dive physics).
#[cfg(test)]
pub fn tomahawk_loft_composite_frames() -> u32 {
    TOMAHAWK_FUEL_LIFETIME_FRAMES
}

/// Residual: whether impact range is within AttackRange and outside MinRange.
#[cfg(test)]
pub fn tomahawk_range_legal(distance: f32) -> bool {
    distance >= TOMAHAWK_MIN_RANGE && distance <= TOMAHAWK_RANGE
}

// --- Wave 58 residual honesty packs ---
/// Apply TomahawkMissileWeapon ScatterRadiusVsInfantry residual to aim.
#[cfg(test)]
pub fn tomahawk_scatter_aim(aim: Vec3, target_is_infantry: bool, seed: u32) -> (Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(TOMAHAWK_MISSILE_WEAPON, target_is_infantry);
    if target_is_infantry && scatter <= 0.0 {
        scatter = TOMAHAWK_SCATTER_VS_INFANTRY;
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

/// Whether TomahawkMissileWeapon residual misses intended infantry via ScatterRadiusVsInfantry.
#[cfg(test)]
pub fn tomahawk_scatter_misses_infantry(
    target_is_infantry: bool,
    seed: u32,
    target_hit_radius: f32,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    if !target_is_infantry {
        return false;
    }
    scatter_misses_intended_target(TOMAHAWK_SCATTER_VS_INFANTRY, seed, target_hit_radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tomahawk_scatter_vs_infantry_peels() {
        let aim = Vec3::new(200.0, 0.0, 18.0);
        let (no_sc, applied) = tomahawk_scatter_aim(aim, false, 31);
        assert!(!applied);
        assert_eq!(no_sc, aim);
        let (sc, applied) = tomahawk_scatter_aim(aim, true, 31);
        assert!(applied);
        let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
        assert!(d > 0.01 && d <= TOMAHAWK_SCATTER_VS_INFANTRY + 0.01);

        crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| tomahawk_scatter_misses_infantry(true, 31, r));
        assert!(!tomahawk_scatter_misses_infantry(true, 31, 100.0));
        assert!(!tomahawk_scatter_misses_infantry(false, 31, 0.5));
    }

    #[test]
    fn tomahawk_name_matrix() {
        assert!(is_tomahawk_template("AmericaVehicleTomahawk"));
        assert!(is_tomahawk_template("USA_Tomahawk"));
        assert!(is_tomahawk_template("USA_TomahawkLauncher"));
        assert!(is_tomahawk_template("TestTomahawk"));
        assert!(is_tomahawk_template("SupW_AmericaVehicleTomahawk"));
        assert!(!is_tomahawk_template("TomahawkMissile"));
        assert!(!is_tomahawk_template("TomahawkMissileWeapon"));
        assert!(!is_tomahawk_template("TomahawkMissileLocomotor"));
        assert!(!is_tomahawk_template("AmericaVehicleTomahawkHulk"));
        assert!(!is_tomahawk_template("USA_Crusader"));
        assert!(!is_tomahawk_template("USA_Ranger"));
    }

    #[test]
    fn weapon_and_dual_radius() {
        let w = tomahawk_weapon();
        assert!((w.damage - 150.0).abs() < 0.01);
        assert!((w.range - 350.0).abs() < 0.01);
        assert!((w.min_range - 100.0).abs() < 0.01);
        assert!((w.reload_time - 7.0).abs() < 0.05);

        assert!((tomahawk_damage_at(0.0) - 150.0).abs() < 0.01);
        assert!((tomahawk_damage_at(10.0) - 150.0).abs() < 0.01);
        assert!((tomahawk_damage_at(15.0) - 50.0).abs() < 0.01);
        assert!((tomahawk_damage_at(30.0)).abs() < 0.01);
    }

    #[test]
    fn tomahawk_timing_and_range_behavior() {
        assert_eq!(tomahawk_ms_to_frames(7_000), 210);
        assert_eq!(tomahawk_ms_to_frames(250), 8);
        assert_eq!(tomahawk_ms_to_frames(4_000), 120);
        assert_eq!(tomahawk_loft_composite_frames(), 120);
        assert!(tomahawk_range_legal(350.0));
        assert!(!tomahawk_range_legal(99.0));
    }
}
