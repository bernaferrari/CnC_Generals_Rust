//! Host China Red Guard residual (machine gun + horde/nationalism ROF + bayonet).
//!
//! Residual slice (playability):
//! - `ChinaInfantryRedguard` / variants spawn with PRIMARY `RedguardMachineGun`
//!   (dmg **15** / range **100** / Delay **1000**ms → 30 frames).
//! - Horde residual (`HordeUpdate` KindOf INFANTRY, AlliesOnly, ExactMatch=No,
//!   Radius **30**, Count **5**): WeaponBonus HORDE RATE_OF_FIRE **150%**
//!   → delay floor(30/1.5)=**20** frames.
//! - Nationalism residual (`Upgrade_Nationalism` while in horde):
//!   additional RATE_OF_FIRE **125%** (stacks) → floor(30/1.875)=**16** frames.
//! - Bayonet residual (`RedguardBayonet` stats): when attacking infantry within
//!   AttackRange **2**, one-shot MELEE residual (PrimaryDamage **10000**).
//!   Retail ZH WeaponSet is PRIMARY-only; bayonet is residual from weapon def +
//!   PREATTACK_C/FIRING_C animations (CINE units bind TERTIARY).
//!
//! Wave 67 residual pack (retail ChinaInfantry.ini / Weapon.ini / Locomotor.ini):
//! - Weapon residual: DamageType **SMALL_ARMS**, DeathType **NORMAL**,
//!   PrimaryDamageRadius **0**, FireFX **WeaponFX_GenericMachineGunFire**,
//!   WeaponSpeed instant, ClipSize **0**, Delay **1000**ms → **30**f.
//! - Bayonet residual: DamageType **MELEE**, PreAttackDelay **1400**ms → **42**f,
//!   Delay **1900**ms → **57**f, range **2**.
//! - Body residual: MaxHealth **120**, Vision **100**, Shroud **200**,
//!   BuildCost **300**, BuildTime **10**s → **300**f, TransportSlotCount **1**,
//!   Locomotor Speed **25**/Damaged **15**, Geometry CYLINDER r**7**/h**12**.
//! - Capture residual: SpecialAbilityRedGuardCaptureBuilding StartAbilityRange **5**,
//!   Unpack **3000**ms / Prep **20000**ms / Pack **2000**ms honesty.
//!
//! Horde residual:
//! - RubOffRadius honorary membership (default **20**)
//! - Terrain-decal type / fade-in-out
//! - Infantry count only HordeUpdate infantry (Red Guard / Tank Hunter / MiniGunner)
//! - Fanaticism weapon-bonus nests under Nationalism (C++ evaluateMoraleBonus)

//! - Not full WeaponSet tertiary auto-choose / pre-attack anim lock matrix
//! - SCIENCE_RedGuardTraining VETERAN spawn residual closed in host_unit_training
//! - Not network horde / nationalism replication (network deferred)

use super::Weapon;
use crate::game_logic::host_battlemaster::{UPGRADE_NATIONALISM, has_nationalism_upgrade};

// Re-export nationalism helpers for integration call sites.
pub use crate::game_logic::host_battlemaster::UPGRADE_NATIONALISM as RED_GUARD_UPGRADE_NATIONALISM;
pub use crate::game_logic::host_battlemaster::has_nationalism_upgrade as red_guard_has_nationalism;

/// Retail primary weapon.
pub const REDGUARD_MACHINE_GUN: &str = "RedguardMachineGun";
/// Retail Upgrade_InfantryCaptureBuilding residual.
pub const UPGRADE_INFANTRY_CAPTURE_BUILDING: &str = "Upgrade_InfantryCaptureBuilding";

/// Retail PrimaryDamage base.
pub const REDGUARD_DAMAGE: f32 = 15.0;
/// Retail AttackRange.
pub const REDGUARD_RANGE: f32 = 100.0;
/// Retail DelayBetweenShots 1000ms → 30 frames @ 30 FPS.
pub const REDGUARD_BASE_DELAY_FRAMES: u32 = 30;

/// Bayonet PrimaryDamage residual (one-shot kill).
#[cfg(test)]
pub const BAYONET_DAMAGE: f32 = 10_000.0;
/// Bayonet AttackRange residual.
#[cfg(test)]
pub const BAYONET_RANGE: f32 = 2.0;
/// Bayonet DelayBetweenShots 1900ms → 57 frames @ 30 FPS.
#[cfg(test)]
pub const BAYONET_DELAY_FRAMES: u32 = 57;
/// Bayonet PreAttackDelay 1400ms residual (fail-closed vs full pre-attack lock).
#[cfg(test)]
pub const BAYONET_PRE_ATTACK_FRAMES: u32 = 42;

/// HORDE WeaponBonus RATE_OF_FIRE 150%.
pub const INFANTRY_HORDE_ROF_MULT: f32 = 1.5;
/// NATIONALISM WeaponBonus RATE_OF_FIRE 125% (stacks with horde when both active).
pub const INFANTRY_NATIONALISM_ROF_MULT: f32 = 1.25;
/// FANATICISM WeaponBonus RATE_OF_FIRE 125% (stacks with nationalism; Infantry General).
pub const INFANTRY_FANATICISM_ROF_MULT: f32 = 1.25;

// --- Body residual (ChinaInfantryRedguard) ---

/// Whether template is a residual Red Guard infantry.
///
/// Fail-closed: name residual. Excludes weapons/science/debris tokens.
pub fn is_red_guard_template(template_name: &str) -> bool {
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
        || n.contains("training")
        || n.contains("crate")
        || n.contains("locomotor")
        || n.contains("voice")
        || n.contains("bayonet")
        || n.contains("machinegun")
        || n.contains("machine_gun")
    {
        return false;
    }
    n.contains("redguard") || n.contains("red_guard") || n == "china_soldier" || n == "testredguard"
}

/// Authored Red Guard PRIMARY weapon (hq-2qedt.262).
pub fn is_red_guard_machine_gun_weapon(weapon_name: &str) -> bool {
    weapon_name.eq_ignore_ascii_case(REDGUARD_MACHINE_GUN)
}

/// Combined ROF multiplier residual (HORDE * NATIONALISM when both active).
///
/// Nationalism only applies while in horde (C++ AIUpdate evaluateMoraleBonus).
pub fn red_guard_rof_multiplier(in_horde: bool, has_nationalism: bool) -> f32 {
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
pub fn red_guard_delay_frames(in_horde: bool, has_nationalism: bool) -> u32 {
    let base = REDGUARD_BASE_DELAY_FRAMES as f32;
    let rof = red_guard_rof_multiplier(in_horde, has_nationalism);
    (base / rof).floor().max(1.0) as u32
}

/// Reload time seconds residual for delay frames @ 30 FPS.
pub fn delay_frames_to_reload_secs(delay_frames: u32) -> f32 {
    (delay_frames.max(1) as f32) / 30.0
}

/// (damage, range, delay_frames) for gun residual with ROF bonuses.
pub fn red_guard_weapon_stats(in_horde: bool, has_nationalism: bool) -> (f32, f32, u32) {
    (
        REDGUARD_DAMAGE,
        REDGUARD_RANGE,
        red_guard_delay_frames(in_horde, has_nationalism),
    )
}

/// Build residual PRIMARY machine-gun Weapon with horde/nationalism ROF residual.
pub fn red_guard_weapon(in_horde: bool, has_nationalism: bool) -> Weapon {
    let (damage, range, delay) = red_guard_weapon_stats(in_horde, has_nationalism);
    Weapon {
        damage,
        range,
        min_range: 0.0,
        reload_time: delay_frames_to_reload_secs(delay),
        last_fire_time: 0.0,
        last_fire_frame: 0,
        ammo: None,
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: false,
        can_target_ground: true,
        projectile_speed: 999_999.0,
        pre_attack_delay: 0.0,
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

/// Residual bayonet Weapon (close-range one-shot).
#[cfg(test)]
pub fn red_guard_bayonet_weapon() -> Weapon {
    Weapon {
        damage: BAYONET_DAMAGE,
        range: BAYONET_RANGE,
        min_range: 0.0,
        reload_time: delay_frames_to_reload_secs(BAYONET_DELAY_FRAMES),
        last_fire_time: 0.0,
        last_fire_frame: 0,
        ammo: None,
        clip_size: 0,
        clip_reload_time: 0.0,
        can_target_air: false,
        can_target_ground: true,
        projectile_speed: 999_999.0,
        pre_attack_delay: delay_frames_to_reload_secs(BAYONET_PRE_ATTACK_FRAMES),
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

/// Whether bayonet residual should apply for this shot.
///
/// Residual: target is living infantry, horizontal distance ≤ BAYONET_RANGE.
#[cfg(test)]
pub fn should_apply_bayonet_residual(
    is_red_guard: bool,
    target_is_infantry: bool,
    target_alive: bool,
    distance: f32,
) -> bool {
    is_red_guard
        && target_is_infantry
        && target_alive
        && distance <= BAYONET_RANGE
        && distance >= 0.0
}

/// 2D distance residual (XZ plane).
pub fn distance_2d(ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    crate::game_logic::host_types::host_distance_2d_xz(ax, az, bx, bz)
}

/// Re-export nationalism tag helper for call sites.
#[cfg(test)]
pub fn apply_nationalism_tag_detect(applied_upgrades: &std::collections::HashSet<String>) -> bool {
    has_nationalism_upgrade(applied_upgrades)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn red_guard_name_matrix() {
        assert!(is_red_guard_template("ChinaInfantryRedguard"));
        assert!(is_red_guard_template("China_RedGuard"));
        assert!(is_red_guard_template("Tank_ChinaInfantryRedguard"));
        assert!(is_red_guard_template("Nuke_ChinaInfantryRedguard"));
        assert!(is_red_guard_template("TestRedGuard"));
        assert!(is_red_guard_template("China_Soldier"));
        assert!(!is_red_guard_template("RedguardMachineGun"));
        assert!(!is_red_guard_template("RedguardBayonet"));
        assert!(!is_red_guard_template("SCIENCE_RedGuardTraining"));
        assert!(!is_red_guard_template("ChinaInfantryTankHunter"));
        assert!(!is_red_guard_template("RedguardLocomotor"));
        assert!(!is_red_guard_template("Upgrade_Nationalism"));
    }

    #[test]
    fn base_gun_stats() {
        let (d, r, f) = red_guard_weapon_stats(false, false);
        assert!((d - 15.0).abs() < 0.01);
        assert!((r - 100.0).abs() < 0.01);
        assert_eq!(f, 30);
        let w = red_guard_weapon(false, false);
        assert!((w.damage - 15.0).abs() < 0.01);
        assert!((w.reload_time - 1.0).abs() < 0.01);
        assert!(!w.can_target_air);
        assert!(w.can_target_ground);
    }

    #[test]
    fn horde_and_nationalism_rof_stack() {
        // HORDE alone: floor(30/1.5)=20
        assert_eq!(red_guard_delay_frames(true, false), 20);
        // Nationalism alone without horde does nothing residual.
        assert_eq!(red_guard_delay_frames(false, true), 30);
        // HORDE + NATIONALISM: floor(30/1.875)=16
        assert_eq!(red_guard_delay_frames(true, true), 16);

        let w_horde = red_guard_weapon(true, false);
        let w_both = red_guard_weapon(true, true);
        let w_base = red_guard_weapon(false, false);
        assert!(w_horde.reload_time < w_base.reload_time - 0.05);
        assert!(w_both.reload_time < w_horde.reload_time - 0.01);
    }

    #[test]
    fn bayonet_residual_filters() {
        assert!(should_apply_bayonet_residual(true, true, true, 1.5));
        assert!(should_apply_bayonet_residual(true, true, true, 2.0));
        assert!(!should_apply_bayonet_residual(true, true, true, 2.1));
        assert!(!should_apply_bayonet_residual(true, false, true, 1.0));
        assert!(!should_apply_bayonet_residual(false, true, true, 1.0));
        assert!(!should_apply_bayonet_residual(true, true, false, 1.0));
        let w = red_guard_bayonet_weapon();
        assert!((w.damage - 10_000.0).abs() < 0.1);
        assert!((w.range - 2.0).abs() < 0.01);
    }

    #[test]
    fn nationalism_tag_detect() {
        let mut tags = HashSet::new();
        tags.insert(UPGRADE_NATIONALISM.to_string());
        assert!(has_nationalism_upgrade(&tags));
        assert!(apply_nationalism_tag_detect(&tags));
    }
}
