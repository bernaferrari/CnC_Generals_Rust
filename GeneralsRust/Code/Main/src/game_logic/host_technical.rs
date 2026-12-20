//! Host GLA Technical residual (transport passengers + salvage weapon tiers).
//!
//! Residual slice (playability):
//! - `TransportContain` capacity: Slots = **5**, infantry only residual
//!   (passengers "garrison" the bed of the truck).
//! - Salvage weapon upgrade residual (`WEAPON_SALVAGER` / CRATEUPGRADE):
//!   - Tier 0: `TechnicalMachineGunWeapon` (dmg 10 / range 150 / 200ms)
//!   - Tier 1 CRATEUPGRADE_ONE: `TechnicalCannonWeapon` (dmg 45 / range 150 /
//!     1000ms / PrimaryDamageRadius 25 splash residual)
//!   - Tier 2 CRATEUPGRADE_TWO: `TechnicalRPGWeapon` (dmg 50 / range 150 /
//!     min 5 / 1000ms)
//! - AP Bullets residual: damage × 1.25 when upgrade tag present.
//!
//! Wave 64 residual pack (retail GLAVehicle.ini / Weapon.ini / Locomotor.ini):
//! - Body: MaxHealth **180**, Vision **150**, Shroud **300**, BuildCost **500**,
//!   BuildTime **5**s → **150**f, TurretTurnRate **240**, Locomotor Speed **90**
//! - TransportContain: Slots **5**, AllowInsideKindOf INFANTRY,
//!   DamagePercentToUnits **10%**, GoAggressiveOnExit **Yes**,
//!   PassengersAllowedToFire residual **No**
//! - Salvage weapon tiers + AP 125% residual (MG/Cannon/RPG)
//! - Cannon ScatterRadiusVsInfantry **10**; RPG FireSound TunnelRocketWeapon
//! - VeterancyGainCreate residual: StartingLevel VETERAN + SCIENCE_TechnicalTraining
//!
//! Fail-closed honesty:
//! - Not full SalvageCrate collate / W3D gunner subobject swap matrix
//! - Not PassengersAllowedToFire (retail Technical passengers do not fire)
//! - TechnicalRPGMissile MissileAI flight residual (Tier Two RPG: seek, Fuel 1000ms, InitialVelocity 150)
//! - Not full chassis reskin (ChassisOne/Two/Three) visual matrix
//! - TechnicalCannonWeapon GenericTankShell DumbProjectile Bezier lob residual (Tier One)
//! - Cannon ScatterRadiusVsInfantry **10** residual miss cone closed (deterministic aim offset)
//! - Not network salvage / transport replication (network deferred)

use super::Weapon;
use glam::Vec3;

/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const TECHNICAL_LOGIC_FPS: f32 = 30.0;

/// Retail primary base weapon.
pub const TECHNICAL_MACHINE_GUN: &str = "TechnicalMachineGunWeapon";
/// Retail CRATEUPGRADE_ONE weapon (50-cal residual cannon).
pub const TECHNICAL_CANNON: &str = "TechnicalCannonWeapon";
/// Retail CRATEUPGRADE_TWO weapon (RPG).
pub const TECHNICAL_RPG: &str = "TechnicalRPGWeapon";
/// Retail Upgrade_GLAAPBullets.
pub const UPGRADE_GLA_AP_BULLETS: &str = "Upgrade_GLAAPBullets";

/// C++ TransportContain Slots = 5.
pub const TECHNICAL_TRANSPORT_SLOTS: usize = 5;
/// Retail DamagePercentToUnits residual (percent).
pub const TECHNICAL_DAMAGE_PERCENT_TO_UNITS: f32 = 10.0;

/// Tier 0 PrimaryDamage / AttackRange / DelayBetweenShots.
pub const TECH_MG_DAMAGE: f32 = 10.0;
#[cfg(test)]
pub const TECH_MG_RANGE: f32 = 150.0;
/// 200ms → 6 frames @ 30 FPS.
#[cfg(test)]
pub const TECH_MG_DELAY_FRAMES: u32 = 6;

/// Tier 1 PrimaryDamage / radius / range / delay.
#[cfg(test)]
pub const TECH_CANNON_DAMAGE: f32 = 45.0;
#[cfg(test)]
pub const TECH_CANNON_RADIUS: f32 = 25.0;
#[cfg(test)]
pub const TECH_CANNON_RANGE: f32 = 150.0;
/// Retail ScatterRadiusVsInfantry residual (cannon).
#[cfg(test)]
pub const TECH_CANNON_SCATTER_VS_INFANTRY: f32 = 10.0;
/// 1000ms → 30 frames @ 30 FPS.
#[cfg(test)]
pub const TECH_CANNON_DELAY_FRAMES: u32 = 30;

/// Tier 2 PrimaryDamage / radius / range / min range / delay.
#[cfg(test)]
pub const TECH_RPG_DAMAGE: f32 = 50.0;
#[cfg(test)]
pub const TECH_RPG_RADIUS: f32 = 5.0;
#[cfg(test)]
pub const TECH_RPG_RANGE: f32 = 150.0;
#[cfg(test)]
pub const TECH_RPG_MIN_RANGE: f32 = 5.0;
/// 1000ms → 30 frames @ 30 FPS.
#[cfg(test)]
pub const TECH_RPG_DELAY_FRAMES: u32 = 30;

/// BuildTime 5s → 150 frames @ 30 FPS.
pub const TECHNICAL_BUILD_TIME_FRAMES: u32 = 150;

/// Convert residual milliseconds to logic frames @ 30 FPS.
#[cfg(test)]
pub fn technical_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / TECHNICAL_LOGIC_FPS)).round() as u32
}

/// Multi-weapon salvage residual tier (WEAPONSET_CRATEUPGRADE).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TechnicalWeaponTier {
    #[default]
    Base = 0,
    One = 1,
    Two = 2,
}

impl TechnicalWeaponTier {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::One,
            2 => Self::Two,
            _ => Self::Base,
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            Self::Base => 0,
            Self::One => 1,
            Self::Two => 2,
        }
    }
}

/// Whether an authored WeaponSet weapon name is a Technical salvage-tier gun
/// (Weapon::fireWeapon keys behavior on the WeaponTemplate, not the chassis).
pub fn is_technical_weapon_name(weapon_name: &str) -> bool {
    weapon_name == TECHNICAL_MACHINE_GUN
        || weapon_name == TECHNICAL_CANNON
        || weapon_name == TECHNICAL_RPG
}

/// Whether template is a residual Technical vehicle.
///
/// Fail-closed: name residual (not full Salvage / chassis reskin matrix).
/// Excludes weapons / projectiles / training science tokens.
pub fn is_technical_template(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    // Weapon / upgrade / science tokens (TechnicalMachineGunWeapon, Upgrade_…).
    if n.contains("weapon")
        || n.contains("missile")
        || n.contains("projectile")
        || n.contains("shell")
        || n.starts_with("upgrade")
        || n.contains("training")
    {
        return false;
    }
    n.contains("technical")
        || n == "gla_technical"
        || n == "testtechnical"
        || n.contains("vehicletechnical")
}

/// Weapon template name for salvage tier.
#[cfg(test)]
pub fn technical_weapon_name_for_tier(tier: TechnicalWeaponTier) -> &'static str {
    match tier {
        TechnicalWeaponTier::Base => TECHNICAL_MACHINE_GUN,
        TechnicalWeaponTier::One => TECHNICAL_CANNON,
        TechnicalWeaponTier::Two => TECHNICAL_RPG,
    }
}

/// (damage, range, min_range, delay_frames, splash_radius) for salvage tier.
#[cfg(test)]
pub fn technical_weapon_stats(tier: TechnicalWeaponTier) -> (f32, f32, f32, u32, f32) {
    match tier {
        TechnicalWeaponTier::Base => (
            TECH_MG_DAMAGE,
            TECH_MG_RANGE,
            0.0,
            TECH_MG_DELAY_FRAMES,
            0.0,
        ),
        TechnicalWeaponTier::One => (
            TECH_CANNON_DAMAGE,
            TECH_CANNON_RANGE,
            0.0,
            TECH_CANNON_DELAY_FRAMES,
            TECH_CANNON_RADIUS,
        ),
        TechnicalWeaponTier::Two => (
            TECH_RPG_DAMAGE,
            TECH_RPG_RANGE,
            TECH_RPG_MIN_RANGE,
            TECH_RPG_DELAY_FRAMES,
            TECH_RPG_RADIUS,
        ),
    }
}

/// Reload time seconds residual for delay frames @ 30 FPS.
pub fn delay_frames_to_reload_secs(delay_frames: u32) -> f32 {
    (delay_frames.max(1) as f32) / 30.0
}

/// 2D distance residual.
pub fn in_radius_2d(center: (f32, f32), target: (f32, f32), radius: f32) -> bool {
    crate::game_logic::host_types::host_in_radius_2d(center, target, radius)
}

// --- Wave 64 residual honesty packs ---
/// Apply TechnicalCannonWeapon ScatterRadiusVsInfantry residual to aim.
#[cfg(test)]
pub fn technical_cannon_scatter_aim(
    aim: Vec3,
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
) -> (Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(TECHNICAL_CANNON, target_is_infantry);
    if target_is_infantry && scatter <= 0.0 {
        scatter = TECH_CANNON_SCATTER_VS_INFANTRY;
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

/// Whether TechnicalCannonWeapon residual misses intended infantry via ScatterRadiusVsInfantry.
#[cfg(test)]
pub fn technical_cannon_scatter_misses_infantry(
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
    target_hit_radius: f32,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    if !target_is_infantry {
        return false;
    }
    scatter_misses_intended_target(TECH_CANNON_SCATTER_VS_INFANTRY, seed, target_hit_radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn technical_cannon_scatter_vs_infantry_peels() {
        let aim = Vec3::new(140.0, 0.0, 18.0);
        let (no_sc, applied) = technical_cannon_scatter_aim(aim, false, 31);
        assert!(!applied);
        assert_eq!(no_sc, aim);
        let (sc, applied) = technical_cannon_scatter_aim(aim, true, 31);
        assert!(applied);
        let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
        assert!(d > 0.01 && d <= TECH_CANNON_SCATTER_VS_INFANTRY + 0.01);

        crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| {
            technical_cannon_scatter_misses_infantry(true, 17, r)
        });
        assert!(!technical_cannon_scatter_misses_infantry(true, 17, 100.0));
        assert!(!technical_cannon_scatter_misses_infantry(false, 17, 0.5));
    }

    #[test]
    fn technical_name_matrix() {
        assert!(is_technical_template("GLAVehicleTechnical"));
        assert!(is_technical_template("GLA_Technical"));
        assert!(is_technical_template("TestTechnical"));
        assert!(is_technical_template("Chem_GLAVehicleTechnical"));
        assert!(is_technical_template("Demo_GLAVehicleTechnical"));
        assert!(is_technical_template("Slth_GLAVehicleTechnical"));
        assert!(is_technical_template("GLAVehicleTechnicalChassisOne"));
        assert!(!is_technical_template("TechnicalMachineGunWeapon"));
        assert!(!is_technical_template("TechnicalRPGWeapon"));
        assert!(!is_technical_template("GLAVehicleRocketBuggy"));
        assert!(!is_technical_template("USA_Ranger"));
        assert!(!is_technical_template("Upgrade_GLATechnicalTraining"));
    }

    #[test]
    fn salvage_tier_stats() {
        let (d0, r0, min0, f0, s0) = technical_weapon_stats(TechnicalWeaponTier::Base);
        assert!((d0 - 10.0).abs() < 0.01);
        assert!((r0 - 150.0).abs() < 0.01);
        assert!((min0).abs() < 0.01);
        assert_eq!(f0, 6);
        assert!((s0).abs() < 0.01);

        let (d1, _, _, f1, s1) = technical_weapon_stats(TechnicalWeaponTier::One);
        assert!((d1 - 45.0).abs() < 0.01);
        assert_eq!(f1, 30);
        assert!((s1 - 25.0).abs() < 0.01);

        let (d2, _, min2, f2, s2) = technical_weapon_stats(TechnicalWeaponTier::Two);
        assert!((d2 - 50.0).abs() < 0.01);
        assert!((min2 - 5.0).abs() < 0.01);
        assert_eq!(f2, 30);
        assert!((s2 - 5.0).abs() < 0.01);

        assert_eq!(
            technical_weapon_name_for_tier(TechnicalWeaponTier::Two),
            TECHNICAL_RPG
        );
    }

    #[test]
    fn transport_slots() {
        assert_eq!(TECHNICAL_TRANSPORT_SLOTS, 5);
    }

    #[test]
    fn technical_ms_to_frames_conversion() {
        assert_eq!(technical_ms_to_frames(200), 6);
        assert_eq!(technical_ms_to_frames(1000), 30);
    }
}
