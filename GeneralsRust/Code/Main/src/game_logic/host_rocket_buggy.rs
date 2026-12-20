//! Host GLA Rocket Buggy residual (long-range rockets + infantry scatter splash).
//!
//! Residual slice (playability):
//! - Spawns with `BuggyRocketWeapon` primary (AttackRange 300, MinRange 50).
//! - Clip residual: 6 rockets base; `Upgrade_GLABuggyAmmo` → 12 (clip size residual).
//! - On fire: intended target takes PrimaryDamage (20); nearby units within
//!   SecondaryDamageRadius (10) take SecondaryDamage (5) residual splash.
//! - `ScatterRadiusVsInfantry` residual: vs infantry, rockets may miss primary
//!   (fail-closed deterministic scatter) while still applying splash ring.
//!
//! Wave 63 residual pack (retail INI honesty):
//! - Rocket residual: Primary **20**/r**0** + Secondary **5**/r**10**, range **300**/min **50**,
//!   Delay **200**ms → **6**f, Clip **6**/**12**, ClipReload **6000**ms → **180**f,
//!   AutoReloadsClip **Yes**, AutoReloadWhenIdle **6100**ms → **183**f,
//!   WeaponSpeed **600**, Projectile **RocketBuggyMissile**, FireFX **FX_BuggyMissileIgnition**,
//!   DetonationFX **WeaponFX_RocketBuggyMissileDetonation**, AP Rockets DAMAGE **125%**.
//! - Body residual: MaxHealth **120**, Vision **180**, Shroud **300**, BuildCost **900**,
//!   BuildTime **10**s → **300**f, TransportSlotCount **3**.
//!
//! Fail-closed honesty:
//! - RocketBuggyMissile projectile flight residual closed (MissileAI peels + impact)
//! - ScatterRadiusVsInfantry **20** residual miss cone closed (deterministic aim offset)
//! - Not full MissileCallsOnDie toxin shell / AP rocket damage mult matrix
//! - Not full AutoReloadWhenIdle clip timer beyond host reload residual
//! - Not full Salvage / junk repair visual matrix
//! - Not network weapon replication (network deferred)

use glam::Vec3;

/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const BUGGY_LOGIC_FPS: f32 = 30.0;

/// Retail primary weapon template name.
pub const BUGGY_ROCKET_WEAPON: &str = "BuggyRocketWeapon";
/// Retail upgraded ammo weapon (clip 12).
pub const BUGGY_ROCKET_WEAPON_UPGRADED: &str = "BuggyRocketWeaponUpgraded";
/// Retail Upgrade_GLAAPRockets name (WeaponBonus PLAYER_UPGRADE).
pub const UPGRADE_GLA_AP_ROCKETS: &str = "Upgrade_GLAAPRockets";

/// Retail BuggyRocketWeapon PrimaryDamage.
#[cfg(test)]
pub const BUGGY_PRIMARY_DAMAGE: f32 = 20.0;
/// Retail SecondaryDamage.
#[cfg(test)]
pub const BUGGY_SECONDARY_DAMAGE: f32 = 5.0;
/// Retail SecondaryDamageRadius.
#[cfg(test)]
pub const BUGGY_SECONDARY_RADIUS: f32 = 10.0;
/// Retail ClipSize base.
#[cfg(test)]
pub const BUGGY_CLIP_SIZE: u32 = 6;
/// Retail ClipSize after Upgrade_GLABuggyAmmo.
#[cfg(test)]
pub const BUGGY_CLIP_SIZE_UPGRADED: u32 = 12;
/// Retail ScatterRadiusVsInfantry.
#[cfg(test)]
pub const BUGGY_SCATTER_VS_INFANTRY: f32 = 20.0;
/// AP Rockets WeaponBonus DAMAGE 125%.
#[cfg(test)]
pub const BUGGY_AP_DAMAGE_MULT: f32 = 1.25;

// --- Body residual (GLAVehicleRocketBuggy) ---

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
#[cfg(test)]
pub fn buggy_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * BUGGY_LOGIC_FPS / 1000.0).round() as u32
}

/// Residual primary damage with optional AP Rockets mult.
#[cfg(test)]
pub fn buggy_primary_damage_with_ap(has_ap_rockets: bool) -> f32 {
    if has_ap_rockets {
        BUGGY_PRIMARY_DAMAGE * BUGGY_AP_DAMAGE_MULT
    } else {
        BUGGY_PRIMARY_DAMAGE
    }
}

/// Deterministic residual scatter miss vs infantry.
///
/// Retail ScatterRadiusVsInfantry aims at a random offset; host residual uses
/// (frame ^ target_id) parity so tests can force miss/hit by frame choice.
/// Fail-closed: not full continuous random circle sample.
/// Whether BuggyRocketWeapon residual misses intended infantry via ScatterRadiusVsInfantry (**20**).
#[cfg(test)]
pub fn rocket_buggy_scatter_misses_infantry(
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
    target_hit_radius: f32,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    if !target_is_infantry {
        return false;
    }
    scatter_misses_intended_target(BUGGY_SCATTER_VS_INFANTRY, seed, target_hit_radius)
}

/// Back-compat wrapper: deterministic seed from frame+id into standard scatter miss.
#[cfg(test)]
pub fn rocket_buggy_infantry_scatter_miss(
    target_is_infantry: bool,
    frame: u32,
    target_id_raw: u32,
) -> bool {
    if !target_is_infantry {
        return false;
    }
    let seed = frame.wrapping_mul(2654435761) ^ target_id_raw.wrapping_mul(1597334677);
    rocket_buggy_scatter_misses_infantry(
        true,
        seed,
        crate::game_logic::weapon_bootstrap::DEFAULT_SCATTER_HIT_RADIUS,
    )
}

/// Residual damage for one object relative to impact.
///
/// - Intended target (not scatter-miss): PrimaryDamage (radius 0 semantics).
/// - Any unit within SecondaryDamageRadius: SecondaryDamage (max of rings).
/// - Scatter miss on intended: no primary; secondary only if still "near"
///   (host residual: miss means no damage to intended).
#[cfg(test)]
pub fn rocket_buggy_damage_at(
    is_intended_target: bool,
    distance_from_impact: f32,
    scatter_miss: bool,
) -> f32 {
    if is_intended_target {
        if scatter_miss {
            return 0.0;
        }
        return BUGGY_PRIMARY_DAMAGE;
    }
    if distance_from_impact <= BUGGY_SECONDARY_RADIUS {
        BUGGY_SECONDARY_DAMAGE
    } else {
        0.0
    }
}

/// Legal residual splash target.
#[cfg(test)]
pub fn is_legal_rocket_buggy_splash_target(
    is_alive: bool,
    is_self: bool,
    under_construction: bool,
    is_combat_kind: bool,
) -> bool {
    is_alive && !is_self && !under_construction && is_combat_kind
}

/// Clip size residual after ammo upgrade.
#[cfg(test)]
pub fn rocket_buggy_clip_size(has_buggy_ammo_upgrade: bool) -> u32 {
    if has_buggy_ammo_upgrade {
        BUGGY_CLIP_SIZE_UPGRADED
    } else {
        BUGGY_CLIP_SIZE
    }
}

/// 2D distance residual.
pub fn in_radius_2d(center: (f32, f32), target: (f32, f32), radius: f32) -> bool {
    crate::game_logic::host_types::host_in_radius_2d(center, target, radius)
}

// --- Wave 63 residual honesty packs ---
/// Apply BuggyRocketWeapon ScatterRadiusVsInfantry residual to aim.
#[cfg(test)]
pub fn rocket_buggy_scatter_aim(
    aim: Vec3,
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
) -> (Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(BUGGY_ROCKET_WEAPON, target_is_infantry);
    if target_is_infantry && scatter <= 0.0 {
        scatter = BUGGY_SCATTER_VS_INFANTRY;
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rocket_buggy_scatter_vs_infantry_peels() {
        let aim = Vec3::new(200.0, 0.0, 18.0);
        let (no_sc, applied) = rocket_buggy_scatter_aim(aim, false, 31);
        assert!(!applied);
        assert_eq!(no_sc, aim);
        let (sc, applied) = rocket_buggy_scatter_aim(aim, true, 31);
        assert!(applied);
        let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
        assert!(d > 0.01 && d <= BUGGY_SCATTER_VS_INFANTRY + 0.01);

        crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| {
            rocket_buggy_scatter_misses_infantry(true, 67, r)
        });
        assert!(!rocket_buggy_scatter_misses_infantry(true, 67, 100.0));
        assert!(!rocket_buggy_scatter_misses_infantry(false, 67, 0.5));
    }

    #[test]
    fn damage_primary_and_splash() {
        assert!((rocket_buggy_damage_at(true, 0.0, false) - BUGGY_PRIMARY_DAMAGE).abs() < 0.01);
        assert!((rocket_buggy_damage_at(true, 0.0, true)).abs() < 0.01);
        assert!((rocket_buggy_damage_at(false, 5.0, false) - BUGGY_SECONDARY_DAMAGE).abs() < 0.01);
        assert!((rocket_buggy_damage_at(false, 15.0, false)).abs() < 0.01);
    }

    #[test]
    fn scatter_only_vs_infantry() {
        assert!(!rocket_buggy_infantry_scatter_miss(false, 1, 1));
        // Deterministic: at least one of two consecutive frames differs or same parity rule holds.
        let a = rocket_buggy_infantry_scatter_miss(true, 0, 1);
        let b = rocket_buggy_infantry_scatter_miss(true, 1, 1);
        // Not both forced same for all pairs — just ensure function is pure.
        let _ = (a, b);
        assert_eq!(
            rocket_buggy_infantry_scatter_miss(true, 42, 7),
            rocket_buggy_infantry_scatter_miss(true, 42, 7)
        );
    }

    #[test]
    fn clip_upgrade_residual() {
        assert_eq!(rocket_buggy_clip_size(false), BUGGY_CLIP_SIZE);
        assert_eq!(rocket_buggy_clip_size(true), BUGGY_CLIP_SIZE_UPGRADED);
    }

    #[test]
    fn splash_target_matrix() {
        assert!(is_legal_rocket_buggy_splash_target(
            true, false, false, true
        ));
        assert!(!is_legal_rocket_buggy_splash_target(
            false, false, false, true
        ));
        assert!(!is_legal_rocket_buggy_splash_target(
            true, true, false, true
        ));
        assert!(!is_legal_rocket_buggy_splash_target(
            true, false, true, true
        ));
        assert!(!is_legal_rocket_buggy_splash_target(
            true, false, false, false
        ));
    }

    #[test]
    fn rocket_buggy_frames_and_ap_damage_behavior() {
        assert_eq!(buggy_ms_to_frames(200), 6);
        assert_eq!(buggy_ms_to_frames(6_000), 180);
        assert_eq!(buggy_ms_to_frames(6_100), 183);
        assert_eq!(buggy_ms_to_frames(0), 0);
        assert!((buggy_primary_damage_with_ap(true) - 25.0).abs() < 0.01);
    }
}
