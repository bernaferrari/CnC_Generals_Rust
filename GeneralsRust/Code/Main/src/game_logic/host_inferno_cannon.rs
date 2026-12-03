//! Host China Inferno Cannon residual fire zone (FireFieldSmall / upgraded).
//!
//! Residual slice (playability):
//! - Inferno Cannon attack impact spawns a residual fire damage zone at the
//!   impact point (retail InfernoTankShell FireWeaponWhenDeadBehavior →
//!   SmallFireFieldCreationWeapon → OCL_FireFieldSmall → FireFieldSmall).
//! - Zones tick FLAME damage on DelayBetweenShots residual interval for a
//!   DeletionUpdate lifetime residual so units take fire DoT after the shell.
//! - BlackNapalm PLAYER_UPGRADE residual (`Upgrade_ChinaBlackNapalm`):
//!   WeaponSet → `InfernoCannonGunUpgraded` → FireFieldUpgradedSmall with
//!   `SmallFireFieldWeaponUpgraded` (**7.5** dmg / r**30**, same lifetime/tick).
//! - Honesty counters/flags for residual gates and tests.
//!
//! Wave 70 residual pack (retail Weapon.ini / ChinaVehicle.ini / System.ini):
//! - Weapon residual: InfernoCannonGun Primary **30**/r**15**, range **300**/min **50**,
//!   Delay **4000**ms → **120**f, ScatterVsInfantry **30**, DamageType **EXPLOSION**,
//!   Projectile **InfernoTankShell**, FireFX **WeaponFX_GenericTankGunNoTracer**.
//! - Fire field residual: SmallFireFieldWeapon **5**/r**30** / tick **250**ms → **8**f /
//!   lifetime **2500**ms → **75**f; upgraded **7.5** damage; DamageType **FLAME**.
//! - Body residual: MaxHealth **120**, BuildCost **900**, BuildTime **15**s → **450**f,
//!   Vision **180**/Shroud **300**, slots **3**, Geometry BOX **15**/**10**/**15**,
//!   Speed **30**/Damaged **20**.
//! - Runtime counters record shell, scatter, fire-field, damage, and expiry outcomes.
//!
//! Fail-closed honesty:
//! - InfernoTankShell DumbProjectile Bezier flight residual closed (50/150, 20%/90%)
//! - ScatterRadiusVsInfantry **30** residual miss cone closed (deterministic aim offset)
//! - OCL_FireFieldSmall / FireFieldSmall object spawn residual (DeletionUpdate 2500ms)
//! - Not full FireWeaponWhenDeadBehavior multi-shell HistoricBonus matrix
//! - Not HistoricBonus FirestormSmallCreationWeapon multi-shell matrix
//! - Not upgraded particle bone attach (InfernoCannonFireUpgraded) matrix
//! - Not multiplayer shared-synced fire field / particle bone attach parity

#[cfg(test)]
use super::ObjectId;
use glam::Vec3;
pub use generals_sim::inferno_fire::{
    INFERNO_FIRE_DAMAGE_PER_TICK, INFERNO_FIRE_DAMAGE_PER_TICK_UPGRADED,
    INFERNO_FIRE_DURATION_FRAMES, INFERNO_FIRE_RADIUS, INFERNO_FIRE_TICK_INTERVAL_FRAMES,
    InfernoFireDamageHit as HostInfernoFireDamageHit, InfernoFireTickPlan as HostInfernoFireTickPlan,
    InfernoFireZone as HostInfernoFireZone, InfernoFireZoneRegistry as HostInfernoFireZoneRegistry,
};

/// Logic frames per second (host fixed step).
pub const INFERNO_LOGIC_FPS: f32 = 30.0;


/// Retail InfernoCannonGun AttackRange residual.
pub const INFERNO_CANNON_ATTACK_RANGE: f32 = 300.0;

/// Retail InfernoCannonGun MinimumAttackRange residual.
pub const INFERNO_CANNON_MIN_RANGE: f32 = 50.0;

/// Retail InfernoCannonGun DelayBetweenShots residual (msec).
pub const INFERNO_CANNON_DELAY_MS: u32 = 4_000;
/// Retail InfernoCannonGun DelayBetweenShots 4000 ms → 120 frames @ 30 FPS.
pub const INFERNO_CANNON_DELAY_FRAMES: u32 = 120;
/// Retail InfernoCannonGun ScatterRadiusVsInfantry residual.
pub const INFERNO_CANNON_SCATTER_VS_INFANTRY: f32 = 30.0;
/// Retail InfernoCannonGun DamageType residual.
pub const INFERNO_CANNON_DAMAGE_TYPE: &str = "EXPLOSION";
/// Retail InfernoCannonGun DeathType residual.
pub const INFERNO_CANNON_DEATH_TYPE: &str = "EXPLODED";
/// Retail InfernoCannonGun ProjectileObject residual.
pub const INFERNO_CANNON_GUN: &str = "InfernoCannonGun";
pub const INFERNO_CANNON_GUN_UPGRADED: &str = "InfernoCannonGunUpgraded";
pub const INFERNO_CANNON_PROJECTILE: &str = "InfernoTankShell";
/// Retail InfernoTankShell MaxHealth residual.
pub const INFERNO_SHELL_MAX_HEALTH: f32 = 100.0;
/// DumbProjectileBehavior FirstHeight residual.
pub const INFERNO_SHELL_FIRST_HEIGHT: f32 = 50.0;
/// DumbProjectileBehavior SecondHeight residual.
pub const INFERNO_SHELL_SECOND_HEIGHT: f32 = 150.0;
/// FirstPercentIndent residual (20%).
pub const INFERNO_SHELL_FIRST_PERCENT_INDENT: f32 = 0.20;
/// SecondPercentIndent residual (90%).
pub const INFERNO_SHELL_SECOND_PERCENT_INDENT: f32 = 0.90;
/// Retail InfernoCannonGun WeaponSpeed residual (dist/sec).
pub const INFERNO_CANNON_WEAPON_SPEED: f32 = 250.0;
/// Retail InfernoCannonGunUpgraded ProjectileObject residual.
pub const INFERNO_CANNON_PROJECTILE_UPGRADED: &str = "InfernoTankShellUpgraded";
/// Retail InfernoCannonGun FireFX residual.
pub const INFERNO_CANNON_FIRE_FX: &str = "WeaponFX_GenericTankGunNoTracer";
/// Retail InfernoCannonGun ProjectileDetonationFX residual.
pub const INFERNO_CANNON_DETONATION_FX: &str = "WeaponFX_InfernoTankShellDetonation";
/// Retail SmallFireFieldWeapon DamageType residual.
pub const INFERNO_FIRE_DAMAGE_TYPE: &str = "FLAME";
/// Retail SmallFireFieldWeapon DeathType residual.
pub const INFERNO_FIRE_DEATH_TYPE: &str = "BURNED";
/// Retail SmallFireFieldWeapon DelayBetweenShots residual (msec).
pub const INFERNO_FIRE_TICK_MS: u32 = 250;
/// Retail FireFieldSmall DeletionUpdate Min/MaxLifetime residual (msec).
pub const INFERNO_FIRE_DURATION_MS: u32 = 2_500;
/// Retail FireFieldSmall / OCL residual name.
pub const INFERNO_FIRE_FIELD_OCL: &str = "OCL_FireFieldSmall";
/// Retail FireFieldSmall object residual.
pub const INFERNO_FIRE_FIELD_TEMPLATE: &str = "FireFieldSmall";
/// Retail OCL_FireFieldUpgradedSmall residual.
pub const INFERNO_FIRE_FIELD_OCL_UPGRADED: &str = "OCL_FireFieldUpgradedSmall";
/// Retail FireFieldUpgradedSmall object residual.
pub const INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED: &str = "FireFieldUpgradedSmall";
/// Retail FireFieldSmall InactiveBody residual MaxHealth honesty.
pub const INFERNO_FIRE_FIELD_MAX_HEALTH: f32 = 50.0;

/// Retail SmallFireFieldWeapon template name.
pub const INFERNO_SMALL_FIRE_FIELD_WEAPON: &str = "SmallFireFieldWeapon";
/// Retail SmallFireFieldWeaponUpgraded template name.
pub const INFERNO_SMALL_FIRE_FIELD_WEAPON_UPGRADED: &str = "SmallFireFieldWeaponUpgraded";
/// Retail ChinaVehicleInfernoCannon MaxHealth residual.
pub const INFERNO_MAX_HEALTH: f32 = 120.0;
/// Retail VisionRange residual.
pub const INFERNO_VISION_RANGE: f32 = 180.0;
/// Retail ShroudClearingRange residual.
pub const INFERNO_SHROUD_CLEARING_RANGE: f32 = 300.0;
/// Retail BuildCost residual.
pub const INFERNO_BUILD_COST: u32 = 900;
/// Retail BuildTime residual (seconds).
pub const INFERNO_BUILD_TIME_SEC: f32 = 15.0;
/// BuildTime 15s → 450 frames @ 30 FPS.
pub const INFERNO_BUILD_TIME_FRAMES: u32 = 450;
/// Retail TransportSlotCount residual.
pub const INFERNO_TRANSPORT_SLOT_COUNT: u32 = 3;
/// Retail Geometry BOX MajorRadius residual.
pub const INFERNO_GEOMETRY_MAJOR: f32 = 15.0;
/// Retail Geometry BOX MinorRadius residual.
pub const INFERNO_GEOMETRY_MINOR: f32 = 10.0;
/// Retail GeometryHeight residual.
pub const INFERNO_GEOMETRY_HEIGHT: f32 = 15.0;
/// Retail InfernoLocomotor Speed residual.
pub const INFERNO_LOCOMOTOR_SPEED: f32 = 30.0;
/// Retail InfernoLocomotor SpeedDamaged residual.
pub const INFERNO_LOCOMOTOR_SPEED_DAMAGED: f32 = 20.0;
/// Retail ExperienceValue residual.
pub const INFERNO_EXPERIENCE_VALUE: [u32; 4] = [50, 50, 100, 150];
/// Retail ExperienceRequired residual.
pub const INFERNO_EXPERIENCE_REQUIRED: [u32; 4] = [0, 100, 200, 400];
/// Retail Upgrade_ChinaBlackNapalm tag residual.
pub const UPGRADE_CHINA_BLACK_NAPALM: &str = "Upgrade_ChinaBlackNapalm";

/// Retail InfernoCannonGun PrimaryDamage (shell impact residual).
pub const INFERNO_CANNON_SHELL_DAMAGE: f32 = 30.0;

/// Retail InfernoCannonGun PrimaryDamageRadius.
pub const INFERNO_CANNON_SHELL_RADIUS: f32 = 15.0;

/// Retail primary weapon template name.
pub const INFERNO_CANNON_PRIMARY_WEAPON: &str = "InfernoCannonGun";

/// Retail upgraded primary (BlackNapalm WeaponSet PLAYER_UPGRADE).
pub const INFERNO_CANNON_UPGRADED_WEAPON: &str = "InfernoCannonGunUpgraded";

/// Fire / detonation audio residual.
pub const INFERNO_CANNON_FIRE_AUDIO: &str = "InfernoCannonWeapon";

/// Ambient fire residual cue name (particle / field residual).
pub const INFERNO_FIRE_BURN_AUDIO: &str = "InfernoCannonFire";

/// Whether template is a residual Inferno Cannon that spawns fire zones.
///
/// Fail-closed: name residual (not full INI WeaponSet / Artillery style matrix).
/// Excludes projectile shells (`InfernoTankShell`).

/// Cubic Bezier residual sample for InfernoTankShell DumbProjectileBehavior.
pub fn inferno_shell_bezier_point(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    let t = t.clamp(0.0, 1.0);
    let delta = to - from;
    let p0 = from;
    let p3 = to;
    let p1 =
        from + delta * INFERNO_SHELL_FIRST_PERCENT_INDENT + Vec3::Y * INFERNO_SHELL_FIRST_HEIGHT;
    let p2 =
        from + delta * INFERNO_SHELL_SECOND_PERCENT_INDENT + Vec3::Y * INFERNO_SHELL_SECOND_HEIGHT;
    let u = 1.0 - t;
    let tt = t * t;
    let uu = u * u;
    let uuu = uu * u;
    let ttt = tt * t;
    p0 * uuu + p1 * (3.0 * uu * t) + p2 * (3.0 * u * tt) + p3 * ttt
}

/// Flight frame residual from ground distance @ WeaponSpeed 250.
pub fn inferno_shell_flight_frames(from: Vec3, to: Vec3) -> u32 {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    let dist = (dx * dx + dz * dz).sqrt().max(1.0);
    let frames = (dist / (INFERNO_CANNON_WEAPON_SPEED / INFERNO_LOGIC_FPS)).ceil() as u32;
    frames.clamp(8, 240)
}

/// Shell primary splash residual at distance.
pub fn inferno_shell_damage_at(distance: f32) -> f32 {
    if distance <= INFERNO_CANNON_SHELL_RADIUS {
        INFERNO_CANNON_SHELL_DAMAGE
    } else {
        0.0
    }
}

pub fn is_inferno_cannon_template(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n == "testinfernocannon" || n == "test_inferno_cannon" {
        return true;
    }
    // Projectile / shell / fire-field objects are not the cannon vehicle.
    if n.contains("shell")
        || n.contains("projectile")
        || n.contains("firefield")
        || n.contains("fire_field")
    {
        return false;
    }
    n.contains("infernocannon") || n.contains("inferno_cannon") || n.contains("vehicleinferno")
}

/// Whether BlackNapalm upgrade is active on residual Inferno (tag present).
pub fn has_black_napalm_upgrade(applied_upgrades: &std::collections::HashSet<String>) -> bool {
    applied_upgrades.iter().any(|u| {
        let n = u.to_ascii_lowercase();
        n == "upgrade_chinablacknapalm" || n.contains("blacknapalm")
    })
}

// --- Wave 70 residual honesty peels ---

/// Convert residual msec → logic frames @ 30 FPS.
pub fn inferno_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * INFERNO_LOGIC_FPS / 1000.0).round() as u32
}


/// Apply InfernoCannonGun ScatterRadiusVsInfantry residual to aim.
pub fn inferno_cannon_scatter_aim(aim: Vec3, target_is_infantry: bool, seed: u32) -> (Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(INFERNO_CANNON_GUN, target_is_infantry);
    if target_is_infantry && scatter <= 0.0 {
        scatter = INFERNO_CANNON_SCATTER_VS_INFANTRY;
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

/// Whether InfernoCannonGun residual misses intended infantry via ScatterRadiusVsInfantry.
///
/// Miss = aim offset exceeds hit radius **and** impact outside shell splash (**15**).
pub fn inferno_cannon_scatter_misses_infantry(
    target_is_infantry: bool,
    seed: u32,
    target_hit_radius: f32,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    if !target_is_infantry {
        return false;
    }
    scatter_misses_intended_target(INFERNO_CANNON_SCATTER_VS_INFANTRY, seed, target_hit_radius)
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inferno_cannon_scatter_vs_infantry_peels() {
        let aim = Vec3::new(200.0, 0.0, 18.0);
        let (no_sc, applied) = inferno_cannon_scatter_aim(aim, false, 31);
        assert!(!applied);
        assert_eq!(no_sc, aim);
        let (sc, applied) = inferno_cannon_scatter_aim(aim, true, 31);
        assert!(applied);
        let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
        assert!(d > 0.01 && d <= INFERNO_CANNON_SCATTER_VS_INFANTRY + 0.01);

        crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| inferno_cannon_scatter_misses_infantry(true, 59, r));
        assert!(!inferno_cannon_scatter_misses_infantry(true, 59, 100.0));
        assert!(!inferno_cannon_scatter_misses_infantry(false, 59, 0.5));
    }
    use crate::game_logic::Team;

    #[test]
    fn fire_field_object_peels() {
        assert_eq!(INFERNO_FIRE_FIELD_TEMPLATE, "FireFieldSmall");
        assert_eq!(
            INFERNO_FIRE_FIELD_TEMPLATE_UPGRADED,
            "FireFieldUpgradedSmall"
        );
    }

    #[test]
    fn inferno_cannon_name_matrix() {
        assert!(is_inferno_cannon_template("ChinaVehicleInfernoCannon"));
        assert!(is_inferno_cannon_template("China_InfernoCannon"));
        assert!(is_inferno_cannon_template("Nuke_ChinaVehicleInfernoCannon"));
        assert!(is_inferno_cannon_template("TestInfernoCannon"));
        assert!(!is_inferno_cannon_template("ChinaTankBattleMaster"));
        assert!(!is_inferno_cannon_template("USA_Ranger"));
        assert!(!is_inferno_cannon_template("InfernoTankShell"));
        assert!(!is_inferno_cannon_template("FireFieldSmall"));
    }

    #[test]
    fn spawn_and_tick_damages_enemy_in_radius() {
        let mut reg = HostInfernoFireZoneRegistry::new();
        let id = reg.spawn_zone(
            ObjectId(1),
            Team::China,
            Vec3::new(100.0, 0.0, 0.0),
            0,
            false,
        );
        assert_eq!(reg.zones_spawned, 1);
        assert_eq!(reg.damage_applications, 0);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.active_zones()[0].id, id);

        let impact = reg.active_zones()[0].position;
        let objects = vec![
            (ObjectId(1), Vec3::new(0.0, 0.0, 0.0), Team::China, true),
            (ObjectId(2), impact, Team::GLA, true),
            (ObjectId(3), Vec3::new(0.0, 0.0, 500.0), Team::GLA, true),
        ];
        let plans = reg.plan_due_ticks(0, &objects);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].hits.len(), 1);
        assert_eq!(plans[0].hits[0].target_id, ObjectId(2));
        assert!((plans[0].hits[0].damage - INFERNO_FIRE_DAMAGE_PER_TICK).abs() < 0.01);

        reg.record_tick_complete(id, INFERNO_FIRE_DAMAGE_PER_TICK, 1, 0, 0);
        assert_eq!(reg.damage_applications, 1);
        assert!(reg.total_damage_applied > 0.0);
        assert_eq!(
            reg.active_zones()[0].next_tick_frame,
            INFERNO_FIRE_TICK_INTERVAL_FRAMES
        );

        // Not due again until interval elapses.
        assert!(reg.plan_due_ticks(1, &objects).is_empty());
        assert!(
            !reg.plan_due_ticks(INFERNO_FIRE_TICK_INTERVAL_FRAMES, &objects)
                .is_empty()
        );
    }

    #[test]
    fn prune_expired_after_duration() {
        let mut reg = HostInfernoFireZoneRegistry::new();
        reg.spawn_zone(
            ObjectId(1),
            Team::China,
            Vec3::new(50.0, 0.0, 0.0),
            10,
            false,
        );
        reg.prune_expired(10 + INFERNO_FIRE_DURATION_FRAMES - 1);
        assert_eq!(reg.active_count(), 1);
        reg.prune_expired(10 + INFERNO_FIRE_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations, 1);
    }

    #[test]
    fn upgraded_zone_deals_higher_damage() {
        let mut reg = HostInfernoFireZoneRegistry::new();
        reg.spawn_zone(ObjectId(1), Team::China, Vec3::new(0.0, 0.0, 0.0), 0, true);
        assert!(
            (reg.active_zones()[0].damage_per_tick - INFERNO_FIRE_DAMAGE_PER_TICK_UPGRADED).abs()
                < 0.01
        );
        let objects = vec![(ObjectId(2), Vec3::ZERO, Team::USA, true)];
        let plans = reg.plan_due_ticks(0, &objects);
        assert_eq!(plans[0].hits.len(), 1);
        assert!((plans[0].hits[0].damage - INFERNO_FIRE_DAMAGE_PER_TICK_UPGRADED).abs() < 0.01);
    }

    #[test]
    fn black_napalm_tag_helper() {
        let mut tags = std::collections::HashSet::new();
        assert!(!has_black_napalm_upgrade(&tags));
        tags.insert("Upgrade_ChinaBlackNapalm".to_string());
        assert!(has_black_napalm_upgrade(&tags));
    }

}
