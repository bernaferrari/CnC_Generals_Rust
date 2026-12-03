//! Host GLA Rebel BoobyTrap residual (plant on structure → detonate on capture/death).
//!
//! Residual slice (playability):
//! - `Upgrade_GLAInfantryRebelBoobyTrapAttack` PLAYER_UPGRADE residual unlocks
//!   `SpecialAbilityBoobyTrap` for Rebel infantry.
//! - Plant residual: walk to enemy/ally/neutral structure within StartAbilityRange **5**
//!   → mark structure `OBJECT_STATUS_BOOBY_TRAPPED` (host residual flag).
//! - Reload residual: **7500** ms (**225** frames).
//! - Detonate residual when:
//!   - Enemy (or non-ally) captures / completes capture of the structure, or
//!   - Structure dies, or
//!   - Residual explicit trigger (enter / special-ability on trapped structure).
//! - Detonation: `BoobyTrapDetonationWeapon` dual-radius residual
//!   Primary **200** / (r**5** + geometry) + Secondary **50** / (r**15** + geometry).
//! - Allies of planter do not trigger detonation (C++ checkAndDetonateBoobyTrap).
//!
//! Wave 68 residual pack (retail Weapon.ini / SpecialPower.ini / Upgrade.ini /
//! WeaponObjects.ini / GLAInfantry.ini honesty):
//! - Weapon: Primary **200**/r**5**, Secondary **50**/r**15**, DamageType EXPLOSION,
//!   DeathType EXPLODED; GeometryBasedDamageWeapon/FX residual
//! - Ability: StartAbilityRange **5**, ReloadTime **7500**ms → **225**f,
//!   MaxSpecialObjects **100**, SpecialObjectsPersistent **Yes**
//! - Upgrade: BuildCost **1000**, BuildTime **30**s → **900**f
//! - Object: Vision/Shroud **25**, MaxHealth **1**, KindOf BOOBY_TRAP NO_COLLIDE MINE,
//!   Geometry CYLINDER **8**/ **8**, StealthDelay **0**, InnateStealth **Yes**
//!
//! Fail-closed honesty:
//! - BoobyTrap SpecialObject spawn + MaxSpecialObjects residual closed
//!   (StickyBomb bone matrix / stealth GPU / geometry partition fail-closed)
//! - Not full geometry-based partition iterate FROM_BOUNDINGSPHERE_3D matrix
//! - Not network booby-trap replication (network deferred)

#[cfg(test)]
use super::ObjectId;
use glam::Vec3;
pub use generals_sim::combat::booby_trap::{
    BOOBY_MAX_SPECIAL_OBJECTS, BOOBY_RELOAD_FRAMES, BoobyTrapRegistry as HostBoobyTrapRegistry,
    booby_trap_ready,
};

/// Logic frames per second (host fixed step).
pub const BOOBY_LOGIC_FPS: f32 = 30.0;

/// Retail Upgrade_GLAInfantryRebelBoobyTrapAttack.
pub const UPGRADE_GLA_REBEL_BOOBY_TRAP: &str = "Upgrade_GLAInfantryRebelBoobyTrapAttack";
/// Retail SpecialAbilityBoobyTrap.
pub const SPECIAL_ABILITY_BOOBY_TRAP: &str = "SpecialAbilityBoobyTrap";
/// Retail SpecialObject name.
pub const BOOBY_TRAP_OBJECT: &str = "BoobyTrap";
/// Retail BoobyTrapDetonationWeapon name residual.
pub const BOOBY_DETONATION_WEAPON: &str = "BoobyTrapDetonationWeapon";

/// Retail BoobyTrapDetonationWeapon PrimaryDamage.
pub const BOOBY_PRIMARY_DAMAGE: f32 = 200.0;
/// Retail PrimaryDamageRadius (added past bounding circle).
pub const BOOBY_PRIMARY_RADIUS: f32 = 5.0;
/// Retail SecondaryDamage.
pub const BOOBY_SECONDARY_DAMAGE: f32 = 50.0;
/// Retail SecondaryDamageRadius (added past bounding circle).
pub const BOOBY_SECONDARY_RADIUS: f32 = 15.0;
/// Retail DamageType residual.
pub const BOOBY_DAMAGE_TYPE: &str = "EXPLOSION";
/// Retail DeathType residual.
pub const BOOBY_DEATH_TYPE: &str = "EXPLODED";
/// Retail StartAbilityRange.
pub const BOOBY_START_ABILITY_RANGE: f32 = 5.0;
/// Retail SpecialPower ReloadTime residual (msec).
pub const BOOBY_RELOAD_MS: u32 = 7500;
/// C++ BOOBY_TRAP_SCAN_RANGE residual honesty (Object VisionRange).
pub const BOOBY_TRAP_SCAN_RANGE: f32 = 25.0;
/// Retail ShroudClearingRange residual.
pub const BOOBY_TRAP_SHROUD_CLEARING_RANGE: f32 = 25.0;
/// Retail SpecialObjectsPersistent residual.
pub const BOOBY_SPECIAL_OBJECTS_PERSISTENT: bool = true;
/// Retail SpecialObjectsPersistWhenOwnerDies residual.
pub const BOOBY_SPECIAL_OBJECTS_PERSIST_WHEN_OWNER_DIES: bool = true;
/// Retail PreparationTime residual (msec).
pub const BOOBY_PREPARATION_TIME_MS: u32 = 0;

/// Residual plant audio (StickyBombCreated / InitiateSound residual).
pub const BOOBY_TRAP_INSTALL_AUDIO: &str = "BoobyTrapInstall";
/// Retail GeometryBasedDamageWeapon residual.
pub const BOOBY_GEOMETRY_DAMAGE_WEAPON: &str = "BoobyTrapDetonationWeapon";
/// Retail GeometryBasedDamageFX — C++ `FXList::doFXPos`, never an audio event.
pub const BOOBY_GEOMETRY_DAMAGE_FX: &str = "FX_BoobyTrapExplosion";

/// Retail Upgrade BuildCost residual.
pub const BOOBY_UPGRADE_BUILD_COST: u32 = 1000;
/// Retail Upgrade BuildTime residual (seconds).
pub const BOOBY_UPGRADE_BUILD_TIME_SEC: f32 = 30.0;
/// Upgrade BuildTime 30s → 900 frames @ 30 FPS.
pub const BOOBY_UPGRADE_BUILD_TIME_FRAMES: u32 = 900;
/// Retail ResearchSound residual.
pub const BOOBY_UPGRADE_RESEARCH_SOUND: &str = "RebelVoiceUpgradeBoobyTrap";
/// Retail InitiateSound residual on SpecialAbility.
pub const BOOBY_INITIATE_SOUND: &str = "RebelVoiceBoobyTrapInstall";

/// Retail BoobyTrap Object MaxHealth residual.
pub const BOOBY_TRAP_MAX_HEALTH: f32 = 1.0;
/// Retail KindOf residual tokens.
pub const BOOBY_TRAP_KIND_OF: &str = "BOOBY_TRAP NO_COLLIDE MINE";
/// Retail Geometry major radius residual.
pub const BOOBY_TRAP_GEOMETRY_MAJOR_RADIUS: f32 = 8.0;
/// Retail Geometry height residual.
pub const BOOBY_TRAP_GEOMETRY_HEIGHT: f32 = 8.0;
/// Retail StealthDelay residual (msec).
pub const BOOBY_TRAP_STEALTH_DELAY_MS: u32 = 0;
/// Retail InnateStealth residual.
pub const BOOBY_TRAP_INNATE_STEALTH: bool = true;
/// Retail FriendlyOpacityMin residual (percent).
pub const BOOBY_TRAP_FRIENDLY_OPACITY_MIN_PERCENT: f32 = 50.0;
/// Retail Physics Mass residual.
pub const BOOBY_TRAP_PHYSICS_MASS: f32 = 5.0;
/// Retail SpecialPower Enum residual.
pub const BOOBY_SPECIAL_ENUM: &str = "SPECIAL_BOOBY_TRAP";

/// Convert residual milliseconds to logic frames @ 30 FPS.
pub fn booby_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) / (1000.0 / BOOBY_LOGIC_FPS)).round() as u32
}

/// Whether template is a residual Rebel that can plant BoobyTrap after upgrade.
///
/// Fail-closed: name residual (not full CommandSet / UnpauseSpecialPowerUpgrade matrix).
pub fn is_booby_trap_planter_template(template_name: &str) -> bool {
    crate::game_logic::host_gla_rebel::is_gla_rebel_template(template_name)
}

/// Whether unit has BoobyTrap residual upgrade tag.
pub fn has_booby_trap_upgrade(applied_upgrades: &std::collections::HashSet<String>) -> bool {
    applied_upgrades.iter().any(|u| {
        let n: String = u
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect();
        n.contains("boobytrap")
            || n.contains("rebelbooby")
            || n == "upgradeglainfantryrebelboobytrapattack"
    })
}

/// Dual-radius detonation damage at distance (geometry radius already added to rings).
pub fn booby_trap_damage_at(distance: f32, geometry_radius: f32) -> f32 {
    let primary_r = BOOBY_PRIMARY_RADIUS + geometry_radius;
    let secondary_r = BOOBY_SECONDARY_RADIUS + geometry_radius;
    if distance <= primary_r {
        BOOBY_PRIMARY_DAMAGE
    } else if distance <= secondary_r {
        BOOBY_SECONDARY_DAMAGE
    } else {
        0.0
    }
}

/// Outer splash radius including geometry residual.
pub fn booby_trap_splash_radius(geometry_radius: f32) -> f32 {
    BOOBY_SECONDARY_RADIUS + geometry_radius
}

/// 2D distance residual.
pub fn distance_2d(ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let dx = ax - bx;
    let dz = az - bz;
    (dx * dx + dz * dz).sqrt()
}

/// Legal residual detonation victim (alive combat kind).
///
/// C++ `StickyBombUpdate::detonate` applies the geometry weapon to every
/// `FROM_BOUNDINGSPHERE_3D` object, including the trapped structure at dist 0
/// (primary ring). Leftover `sticky_bomb_update.rs` already matches.
pub fn is_legal_booby_victim(is_alive: bool, under_construction: bool, combat_kind: bool) -> bool {
    is_alive && !under_construction && combat_kind
}

/// Whether trigger unit is an ally of planter (should NOT detonate).
pub fn is_planter_ally(planter_team: super::Team, trigger_team: super::Team) -> bool {
    planter_team == trigger_team
}


/// Residual plant range check (StartAbilityRange + radii pad).
pub fn in_plant_range(
    planter_pos: Vec3,
    target_pos: Vec3,
    planter_radius: f32,
    target_radius: f32,
) -> bool {
    let dist = distance_2d(planter_pos.x, planter_pos.z, target_pos.x, target_pos.z);
    dist <= BOOBY_START_ABILITY_RANGE + planter_radius + target_radius
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;
    use std::collections::HashSet;

    #[test]
    fn residual_gate_planter_and_upgrade() {
        assert!(is_booby_trap_planter_template("GLAInfantryRebel"));
        assert!(is_booby_trap_planter_template("Demo_GLAInfantryRebel"));
        assert!(!is_booby_trap_planter_template("GLAInfantryTerrorist"));
        let mut tags = HashSet::new();
        tags.insert(UPGRADE_GLA_REBEL_BOOBY_TRAP.to_string());
        assert!(has_booby_trap_upgrade(&tags));
        assert!(!has_booby_trap_upgrade(&HashSet::new()));
    }

    #[test]
    fn residual_damage_and_reload() {
        assert!((booby_trap_damage_at(0.0, 10.0) - 200.0).abs() < 0.01);
        // primary_r = 5+10=15, secondary_r=15+10=25
        assert!((booby_trap_damage_at(20.0, 10.0) - 50.0).abs() < 0.01);
        assert!((booby_trap_damage_at(30.0, 10.0)).abs() < 0.01);
        assert!(booby_trap_ready(0, None));
        assert!(!booby_trap_ready(100, Some(0)));
        assert!(booby_trap_ready(225, Some(0)));
        assert!(is_planter_ally(Team::GLA, Team::GLA));
        assert!(!is_planter_ally(Team::GLA, Team::USA));
    }

    #[test]
    fn residual_registry_plant_and_detonate() {
        let mut reg = HostBoobyTrapRegistry::new();
        reg.install(
            ObjectId(10),
            ObjectId(1),
            Team::GLA,
            5,
            12.0,
            Some(ObjectId(99)),
        );
        assert!(reg.can_place_special_object(ObjectId(1))); // 1 < 100
        assert_eq!(reg.active_special_objects_for_planter(ObjectId(1)), 1);
        assert!(reg.is_booby_trapped(ObjectId(10)));
        assert_eq!(reg.plants_total, 1);
        let plant = reg.take_plant(ObjectId(10)).expect("plant");
        assert_eq!(plant.planter_team, Team::GLA);
        assert!((plant.geometry_radius - 12.0).abs() < 0.01);
        reg.record_detonation(3, true, false);
        assert_eq!(reg.detonations_total, 1);
        assert_eq!(reg.units_hit_total, 3);
        assert_eq!(reg.capture_triggers, 1);
        assert_eq!(reg.death_triggers, 0);
    }

    #[test]
    fn booby_trap_timing_and_constant_matrix() {
        assert_eq!(booby_ms_to_frames(7500), 225);
        assert_eq!(booby_ms_to_frames(0), 0);
        assert_eq!(BOOBY_DETONATION_WEAPON, "BoobyTrapDetonationWeapon");
        assert_eq!(BOOBY_GEOMETRY_DAMAGE_WEAPON, "BoobyTrapDetonationWeapon");
        assert_eq!(BOOBY_GEOMETRY_DAMAGE_FX, "FX_BoobyTrapExplosion");
        assert_eq!(BOOBY_DAMAGE_TYPE, "EXPLOSION");
        assert_eq!(BOOBY_DEATH_TYPE, "EXPLODED");
        assert_eq!(SPECIAL_ABILITY_BOOBY_TRAP, "SpecialAbilityBoobyTrap");
        assert_eq!(BOOBY_TRAP_OBJECT, "BoobyTrap");
        assert_eq!(BOOBY_RELOAD_MS, 7_500);
        assert_eq!(BOOBY_RELOAD_FRAMES, 225);
        assert_eq!(BOOBY_MAX_SPECIAL_OBJECTS, 100);
        assert!(BOOBY_SPECIAL_OBJECTS_PERSISTENT);
        assert!(BOOBY_SPECIAL_OBJECTS_PERSIST_WHEN_OWNER_DIES);
        assert_eq!(BOOBY_PREPARATION_TIME_MS, 0);
        assert_eq!(BOOBY_SPECIAL_ENUM, "SPECIAL_BOOBY_TRAP");
        assert_eq!(BOOBY_INITIATE_SOUND, "RebelVoiceBoobyTrapInstall");
        assert_eq!(BOOBY_TRAP_INSTALL_AUDIO, "BoobyTrapInstall");
        assert_ne!(BOOBY_GEOMETRY_DAMAGE_FX, BOOBY_TRAP_INSTALL_AUDIO);
        assert_eq!(UPGRADE_GLA_REBEL_BOOBY_TRAP, "Upgrade_GLAInfantryRebelBoobyTrapAttack");
        assert_eq!(BOOBY_UPGRADE_BUILD_COST, 1_000);
        assert_eq!(BOOBY_UPGRADE_BUILD_TIME_FRAMES, 900);
        assert_eq!(BOOBY_UPGRADE_RESEARCH_SOUND, "RebelVoiceUpgradeBoobyTrap");
        assert_eq!(BOOBY_TRAP_KIND_OF, "BOOBY_TRAP NO_COLLIDE MINE");
        assert_eq!(BOOBY_TRAP_STEALTH_DELAY_MS, 0);
        assert!(BOOBY_TRAP_INNATE_STEALTH);
        assert!((BOOBY_PRIMARY_DAMAGE - 200.0).abs() < 0.01);
        assert!((BOOBY_SECONDARY_DAMAGE - 50.0).abs() < 0.01);
        assert!((BOOBY_START_ABILITY_RANGE - 5.0).abs() < 0.01);
        assert!((BOOBY_TRAP_SCAN_RANGE - 25.0).abs() < 0.01);
        assert!((BOOBY_TRAP_SHROUD_CLEARING_RANGE - 25.0).abs() < 0.01);
        assert!((BOOBY_TRAP_MAX_HEALTH - 1.0).abs() < 0.01);
        assert!((BOOBY_TRAP_GEOMETRY_MAJOR_RADIUS - 8.0).abs() < 0.01);
        assert!((BOOBY_TRAP_GEOMETRY_HEIGHT - 8.0).abs() < 0.01);
        assert!((BOOBY_TRAP_FRIENDLY_OPACITY_MIN_PERCENT - 50.0).abs() < 0.01);
        assert!((BOOBY_TRAP_PHYSICS_MASS - 5.0).abs() < 0.01);
    }
}
