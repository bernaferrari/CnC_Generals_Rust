//! Host China Tank Hunter residual (RPG missile + TNT special + horde/nationalism ROF).
//!
//! Residual slice (playability):
//! - `ChinaInfantryTankHunter` / variants spawn with PRIMARY
//!   `ChinaInfantryTankHunterMissileLauncher` (dmg **40** / radius **5** /
//!   range **175** / min **5** / Delay **1000**ms → 30 frames / AA+ground).
//! - Fire residual: intended + PrimaryDamageRadius **5** splash take full PrimaryDamage.
//! - Horde residual (same China infantry HordeUpdate as Red Guard: KindOf INFANTRY,
//!   Radius **30**, Count **5**): RATE_OF_FIRE **150%** → floor(30/1.5)=**20** frames.
//! - Nationalism residual while in horde: additional ROF **125%** → **16** frames.
//! - TNT special residual (`SpecialAbilityTankHunterTNTAttack`): plant sticky
//!   timed charge (`TNTStickyBomb` / TNTDetonationWeapon 500/10 + 150/50) with
//!   ReloadTime **7500**ms residual cooldown and StartAbilityRange **5**.
//!
//! Wave 67 residual pack (retail ChinaInfantry.ini / Weapon.ini / Locomotor.ini):
//! - Weapon residual: DamageType **INFANTRY_MISSILE**, DeathType **EXPLODED**,
//!   ScatterRadiusVsInfantry **10**, Projectile **TankHunterMissile**,
//!   FireFX **FX_BuggyMissileIgnition**, DetonationFX **WeaponFX_RocketBuggyMissileDetonation**,
//!   Delay **1000**ms → **30**f, ClipSize **0**, AutoReloadsClip **Yes**.
//! - TNT residual: DamageType **EXPLOSION**, FireSound **BombTruckDefaultBombDetonation**,
//!   Reload **7500**ms → **225**f, Lifetime **10000**ms → **300**f.
//! - Body residual: MaxHealth **100**, Vision **150**, Shroud **400**,
//!   BuildCost **300**, BuildTime **5**s → **150**f, TransportSlotCount **1**,
//!   Locomotor Speed **20**/Damaged **10**, Geometry CYLINDER r**10**/h**12**.
//!
//! Fail-closed honesty:
//! - Not full SpecialAbilityUpdate flee-after / MaxSpecialObjects=8 list / attach bones
//! - TankHunterMissile projectile flight residual closed (MissileAI peels + splash)
//! - ScatterRadiusVsInfantry **10** residual miss cone closed (deterministic aim offset)
//! - Not full projectile exhaust FX matrix
//! - Not full HordeUpdate RubOffRadius honorary-member matrix
//! - Fanaticism weapon-bonus nests under Nationalism (C++ evaluateMoraleBonus)

//! - Not network TNT / RPG replication (network deferred)

use super::Weapon;
use crate::game_logic::host_battlemaster::has_nationalism_upgrade;
use crate::game_logic::host_red_guard::{
    INFANTRY_HORDE_ROF_MULT, INFANTRY_NATIONALISM_ROF_MULT, delay_frames_to_reload_secs,
};
use glam::Vec3;

/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const TANK_HUNTER_LOGIC_FPS: f32 = 30.0;

/// Retail primary weapon.
pub const TANK_HUNTER_MISSILE_WEAPON: &str = "ChinaInfantryTankHunterMissileLauncher";

/// Retail PrimaryDamage.
pub const TANK_HUNTER_DAMAGE: f32 = 40.0;
/// Retail PrimaryDamageRadius residual splash.
pub const TANK_HUNTER_SPLASH_RADIUS: f32 = 5.0;
/// Retail AttackRange.
pub const TANK_HUNTER_RANGE: f32 = 175.0;
/// Retail MinimumAttackRange.
pub const TANK_HUNTER_MIN_RANGE: f32 = 5.0;
/// Retail DelayBetweenShots 1000ms → 30 frames @ 30 FPS.
pub const TANK_HUNTER_BASE_DELAY_FRAMES: u32 = 30;
/// Retail WeaponSpeed residual (missile flight residual; host hits still residual-instant).
pub const TANK_HUNTER_PROJECTILE_SPEED: f32 = 600.0;
/// Retail ScatterRadiusVsInfantry residual.
#[cfg(test)]
pub const TANK_HUNTER_SCATTER_VS_INFANTRY: f32 = 10.0;

/// TNT special: SpecialPower ReloadTime residual (msec).
pub const TNT_RELOAD_MS: u32 = 7_500;
/// SpecialAbilityUpdate StartAbilityRange residual.
pub const TNT_START_ABILITY_RANGE: f32 = 5.0;

/// Residual TNT initiate voice.
pub const TNT_INITIATE_AUDIO: &str = "TankHunterVoiceTNT";

// --- Body residual (ChinaInfantryTankHunter) ---

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
#[cfg(test)]
pub fn tank_hunter_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * TANK_HUNTER_LOGIC_FPS / 1000.0).round() as u32
}

/// Authored Tank Hunter PRIMARY weapon (hq-2qedt.262).
pub fn is_tank_hunter_missile_weapon(weapon_name: &str) -> bool {
    weapon_name.eq_ignore_ascii_case(TANK_HUNTER_MISSILE_WEAPON)
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    crate::game_logic::host_types::host_contains_ascii_ci(haystack, needle_lower)
}

/// Whether template is a residual Tank Hunter infantry.
///
/// Fail-closed: name residual. Excludes weapons/debris/science tokens.
pub fn is_tank_hunter_template(template_name: &str) -> bool {
    if !(contains_ascii_ci(template_name, "tankhunter")
        || contains_ascii_ci(template_name, "tank_hunter"))
    {
        return false;
    }
    let n = template_name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    if n.contains("weapon")
        || n.contains("projectile")
        || n.contains("missile")
        || n.contains("debris")
        || n.contains("hulk")
        || n.contains("dead")
        || n.starts_with("upgrade")
        || n.contains("science")
        || n.contains("crate")
        || n.contains("locomotor")
        || n.contains("voice")
        || n.contains("stickybomb")
        || n.contains("sticky_bomb")
        || n.contains("detonation")
    {
        return false;
    }
    n.contains("tankhunter") || n.contains("tank_hunter") || n == "testtankhunter"
}

/// Combined ROF multiplier residual (HORDE * NATIONALISM when both active).
pub fn tank_hunter_rof_multiplier(in_horde: bool, has_nationalism: bool) -> f32 {
    let mut rof = 1.0_f32;
    if in_horde {
        rof *= INFANTRY_HORDE_ROF_MULT;
        if has_nationalism {
            rof *= INFANTRY_NATIONALISM_ROF_MULT;
        }
    }
    rof
}

/// Delay frames residual: floor(base / ROF), min 1.
pub fn tank_hunter_delay_frames(in_horde: bool, has_nationalism: bool) -> u32 {
    let base = TANK_HUNTER_BASE_DELAY_FRAMES as f32;
    let rof = tank_hunter_rof_multiplier(in_horde, has_nationalism);
    (base / rof).floor().max(1.0) as u32
}

/// (damage, range, min_range, delay_frames, splash_radius, projectile_speed).
pub fn tank_hunter_weapon_stats(
    in_horde: bool,
    has_nationalism: bool,
) -> (f32, f32, f32, u32, f32, f32) {
    let delay = tank_hunter_delay_frames(in_horde, has_nationalism);
    (
        TANK_HUNTER_DAMAGE,
        TANK_HUNTER_RANGE,
        TANK_HUNTER_MIN_RANGE,
        delay,
        TANK_HUNTER_SPLASH_RADIUS,
        TANK_HUNTER_PROJECTILE_SPEED,
    )
}

/// Build residual RPG Weapon with horde/nationalism ROF residual.
pub fn tank_hunter_weapon(in_horde: bool, has_nationalism: bool) -> Weapon {
    let (damage, range, min_range, delay, splash, speed) =
        tank_hunter_weapon_stats(in_horde, has_nationalism);
    Weapon {
        damage,
        range,
        min_range,
        reload_time: delay_frames_to_reload_secs(delay),
        last_fire_time: 0.0,
        last_fire_frame: 0,
        ammo: None,
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: true,
        can_target_ground: true,
        projectile_speed: speed,
        pre_attack_delay: 0.0,
        splash_radius: splash,
        suspend_fx_frame: 0,
        reloading_clip: false,
        last_bonus_rof: 0.0,
        next_fire_frame: 0,
        reload_started_frame: 0,
        frame_clock_active: false,
        frame_clock_status: Default::default(),
    }
}

/// Splash residual damage at distance from impact.
///
/// Intended target takes full PrimaryDamage; others within PrimaryDamageRadius
/// take full PrimaryDamage residual (fail-closed vs continuous falloff).
#[cfg(test)]
pub fn tank_hunter_splash_damage_at(
    is_intended_target: bool,
    distance_from_impact: f32,
    damage: f32,
) -> f32 {
    if is_intended_target {
        return damage;
    }
    if distance_from_impact <= TANK_HUNTER_SPLASH_RADIUS {
        damage
    } else {
        0.0
    }
}

/// Whether planter is within StartAbilityRange residual for TNT plant.
pub fn tnt_in_start_range(distance: f32) -> bool {
    distance <= TNT_START_ABILITY_RANGE
}

/// Whether target is legal for TNT residual (structure or ground vehicle).
#[cfg(test)]
pub fn is_legal_tnt_target(
    target_alive: bool,
    target_is_structure: bool,
    target_is_vehicle: bool,
    target_is_airborne: bool,
    same_team: bool,
) -> bool {
    target_alive
        && !same_team
        && (target_is_structure || (target_is_vehicle && !target_is_airborne))
}

/// Nationalism tag detect residual.
#[cfg(test)]
pub fn tank_hunter_has_nationalism(applied_upgrades: &std::collections::HashSet<String>) -> bool {
    has_nationalism_upgrade(applied_upgrades)
}

/// Apply Tank Hunter missile ScatterRadiusVsInfantry residual to aim.
#[cfg(test)]
pub fn tank_hunter_scatter_aim(
    aim: Vec3,
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
) -> (Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(TANK_HUNTER_MISSILE_WEAPON, target_is_infantry);
    if target_is_infantry && scatter <= 0.0 {
        scatter = TANK_HUNTER_SCATTER_VS_INFANTRY;
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

/// Whether ChinaInfantryTankHunterMissileLauncher residual misses intended infantry.
#[cfg(test)]
pub fn tank_hunter_scatter_misses_infantry(
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
    target_hit_radius: f32,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    if !target_is_infantry {
        return false;
    }
    scatter_misses_intended_target(TANK_HUNTER_SCATTER_VS_INFANTRY, seed, target_hit_radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tank_hunter_scatter_vs_infantry_peels() {
        let aim = Vec3::new(120.0, 0.0, 15.0);
        let (no_sc, applied) = tank_hunter_scatter_aim(aim, false, 19);
        assert!(!applied);
        assert_eq!(no_sc, aim);
        let (sc, applied) = tank_hunter_scatter_aim(aim, true, 19);
        assert!(applied);
        let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
        assert!(d > 0.01 && d <= TANK_HUNTER_SCATTER_VS_INFANTRY + 0.01);

        crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| {
            tank_hunter_scatter_misses_infantry(true, 19, r)
        });
        assert!(!tank_hunter_scatter_misses_infantry(true, 19, 100.0));
        assert!(!tank_hunter_scatter_misses_infantry(false, 19, 0.5));
    }
    use std::collections::HashSet;

    #[test]
    fn tank_hunter_name_matrix() {
        assert!(is_tank_hunter_template("ChinaInfantryTankHunter"));
        assert!(is_tank_hunter_template("China_TankHunter"));
        assert!(is_tank_hunter_template("Tank_ChinaInfantryTankHunter"));
        assert!(is_tank_hunter_template("Nuke_ChinaInfantryTankHunter"));
        assert!(is_tank_hunter_template("Infa_ChinaInfantryTankHunter"));
        assert!(is_tank_hunter_template("TestTankHunter"));
        assert!(!is_tank_hunter_template(
            "ChinaInfantryTankHunterMissileLauncher"
        ));
        assert!(!is_tank_hunter_template("TankHunterMissile"));
        assert!(!is_tank_hunter_template("TNTStickyBomb"));
        assert!(!is_tank_hunter_template("TNTDetonationWeapon"));
        assert!(!is_tank_hunter_template("ChinaInfantryRedguard"));
        assert!(!is_tank_hunter_template("TankHunterMissileLocomotor"));
    }

    #[test]
    fn base_rpg_stats() {
        let (d, r, min_r, f, s, sp) = tank_hunter_weapon_stats(false, false);
        assert!((d - 40.0).abs() < 0.01);
        assert!((r - 175.0).abs() < 0.01);
        assert!((min_r - 5.0).abs() < 0.01);
        assert_eq!(f, 30);
        assert!((s - 5.0).abs() < 0.01);
        assert!((sp - 600.0).abs() < 0.01);
        let w = tank_hunter_weapon(false, false);
        assert!((w.damage - 40.0).abs() < 0.01);
        assert!((w.reload_time - 1.0).abs() < 0.01);
        assert!(w.can_target_air && w.can_target_ground);
    }

    #[test]
    fn horde_and_nationalism_rof_stack() {
        assert_eq!(tank_hunter_delay_frames(true, false), 20);
        assert_eq!(tank_hunter_delay_frames(false, true), 30);
        assert_eq!(tank_hunter_delay_frames(true, true), 16);
        let w_horde = tank_hunter_weapon(true, false);
        let w_both = tank_hunter_weapon(true, true);
        let w_base = tank_hunter_weapon(false, false);
        assert!(w_horde.reload_time < w_base.reload_time - 0.05);
        assert!(w_both.reload_time < w_horde.reload_time - 0.01);
    }

    #[test]
    fn splash_radius_5() {
        assert!((tank_hunter_splash_damage_at(true, 100.0, 40.0) - 40.0).abs() < 0.01);
        assert!((tank_hunter_splash_damage_at(false, 4.0, 40.0) - 40.0).abs() < 0.01);
        assert!((tank_hunter_splash_damage_at(false, 5.0, 40.0) - 40.0).abs() < 0.01);
        assert!((tank_hunter_splash_damage_at(false, 5.1, 40.0)).abs() < 0.01);
    }

    #[test]
    fn legal_tnt_target() {
        assert!(is_legal_tnt_target(true, true, false, false, false));
        assert!(is_legal_tnt_target(true, false, true, false, false));
        assert!(!is_legal_tnt_target(true, false, true, true, false));
        assert!(!is_legal_tnt_target(true, true, false, false, true));
        assert!(!is_legal_tnt_target(false, true, false, false, false));
        assert!((TNT_START_ABILITY_RANGE - 5.0).abs() < 0.01);
    }

    #[test]
    fn nationalism_tag() {
        let mut tags = HashSet::new();
        tags.insert("Upgrade_Nationalism".to_string());
        assert!(tank_hunter_has_nationalism(&tags));
    }

    #[test]
    fn tank_hunter_ms_to_frames_conversion() {
        assert_eq!(tank_hunter_ms_to_frames(1_000), 30);
        assert_eq!(tank_hunter_ms_to_frames(7_500), 225);
    }
}
