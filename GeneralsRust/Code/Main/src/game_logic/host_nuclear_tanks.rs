//! Host China Nuclear Tanks (death blast + locomotor speed + radiation).
//!
//! `Upgrade_ChinaNuclearTanks` applies to eligible China tanks
//! (Battlemaster / Overlord / Emperor chassis):
//! - Speed: Battlemaster **25 → 35**, Overlord/Emperor **20 → 30**.
//! - On death: dual-radius `NuclearTankDeathWeapon`
//!   Primary **25**/r**25** + Secondary **10**/r**75** (Nuke_ general: **110**/r**80** +
//!   **70**/r**100**), DamageType `EXPLOSION`, FireOCL `OCL_RadiationFieldSmall`.
//! - Radiation: `SmallRadiationFieldWeapon` **5** dmg / r**15** / tick **750**ms (**23**f)
//!   / lifetime **2500**ms (**75**f), DamageType `RADIATION`.
//! - Upgrade: BuildCost **2000**, BuildTime **60**s (**1800**f).
//!
//! Limitations: not full `FireWeaponWhenDeadBehavior` / `LocomotorSetUpgrade`
//! visual matrix, Nuke_ fusion locomotor FX, or network replication.

use super::ObjectId;
pub use crate::game_logic::host_contamination::{
    FieldHit as HostSmallRadiationDamageHit, RadiationTickPlan as HostSmallRadiationTickPlan,
    RadiationZone as HostSmallRadiationZone,
};
use crate::game_logic::host_contamination::{FieldTargets, ObjectGeometry, RadiationProfile, radiation_hit_plans};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Retail Upgrade_ChinaNuclearTanks.
pub const UPGRADE_CHINA_NUCLEAR_TANKS: &str = "Upgrade_ChinaNuclearTanks";

/// Retail NuclearBattleMasterLocomotor Speed (33% faster).
#[cfg(test)]
pub const BATTLEMASTER_NUCLEAR_SPEED: f32 = 35.0;
/// Retail NuclearOverlordLocomotor Speed (50% faster residual).
#[cfg(test)]
pub const OVERLORD_NUCLEAR_SPEED: f32 = 30.0;

/// Retail NuclearTankDeathWeapon PrimaryDamage.
pub const NUCLEAR_TANK_PRIMARY_DAMAGE: f32 = 25.0;
/// Retail PrimaryDamageRadius.
pub const NUCLEAR_TANK_PRIMARY_RADIUS: f32 = 25.0;
/// Retail SecondaryDamage.
pub const NUCLEAR_TANK_SECONDARY_DAMAGE: f32 = 10.0;
/// Retail SecondaryDamageRadius.
pub const NUCLEAR_TANK_SECONDARY_RADIUS: f32 = 75.0;

/// Retail Nuke_NuclearTankDeathWeapon PrimaryDamage.
pub const NUKE_GEN_PRIMARY_DAMAGE: f32 = 110.0;
/// Retail Nuke_ PrimaryDamageRadius.
pub const NUKE_GEN_PRIMARY_RADIUS: f32 = 80.0;
/// Retail Nuke_ SecondaryDamage.
pub const NUKE_GEN_SECONDARY_DAMAGE: f32 = 70.0;
/// Retail Nuke_ SecondaryDamageRadius.
pub const NUKE_GEN_SECONDARY_RADIUS: f32 = 100.0;

/// Retail SmallRadiationFieldWeapon PrimaryDamage.
pub const SMALL_RADIATION_DAMAGE: f32 = 5.0;
/// Retail SmallRadiationFieldWeapon PrimaryDamageRadius.
pub const SMALL_RADIATION_RADIUS: f32 = 15.0;
/// Retail SmallRadiationFieldWeapon DelayBetweenShots 750ms → 23 frames @ 30 FPS.
pub const SMALL_RADIATION_TICK_FRAMES: u32 = 23;
/// Retail RadiationFieldSmall LifetimeUpdate 2500ms → 75 frames.
pub const SMALL_RADIATION_DURATION_FRAMES: u32 = 75;
/// Retail NuclearTankDeathWeapon DamageType.
pub const NUCLEAR_TANK_DAMAGE_TYPE: &str = "EXPLOSION";
/// Retail NuclearTankDeathWeapon DeathType.
pub const NUCLEAR_TANK_DEATH_TYPE: &str = "EXPLODED";
/// Retail NuclearTankDeathWeapon FireOCL.
#[cfg(test)]
pub const NUCLEAR_TANK_FIRE_OCL: &str = "OCL_RadiationFieldSmall";
/// Retail object spawned by that OCL.
pub const SMALL_RADIATION_FIELD_OBJECT: &str = "RadiationFieldSmall";
/// Retail RadiationFieldSmall Body MaxHealth.
pub const SMALL_RADIATION_FIELD_MAX_HEALTH: f32 = 100.0;

pub(in crate::game_logic) const SMALL_RADIATION: RadiationProfile = RadiationProfile {
    template: SMALL_RADIATION_FIELD_OBJECT,
    max_health: SMALL_RADIATION_FIELD_MAX_HEALTH,
    radius: SMALL_RADIATION_RADIUS,
    damage: SMALL_RADIATION_DAMAGE,
    duration: SMALL_RADIATION_DURATION_FRAMES,
};

/// Retail SmallRadiationFieldWeapon DamageType.
#[cfg(test)]
pub const SMALL_RADIATION_DAMAGE_TYPE: &str = "RADIATION";
/// Logic frames per second (host fixed step).
#[cfg(test)]
pub const NUCLEAR_TANKS_LOGIC_FPS: f32 = 30.0;
/// Retail Upgrade_ChinaNuclearTanks BuildCost.
#[cfg(test)]
pub const NUCLEAR_TANKS_UPGRADE_BUILD_COST: u32 = 2_000;
/// BuildTime 60s → 1800 frames @ 30 FPS.
#[cfg(test)]
pub const NUCLEAR_TANKS_UPGRADE_BUILD_TIME_FRAMES: u32 = 1_800;

/// Detonation audio.
pub const NUCLEAR_TANK_DEATH_AUDIO: &str = "NuclearTankDeathWeapon";
/// Radiation ambient audio.
pub const SMALL_RADIATION_AUDIO: &str = "RadiationPoolAmbientLoop";

/// Whether template is eligible for Nuclear Tanks residual (Battlemaster / Overlord / Emperor).
///
/// Excludes portable payloads, shells, Helix, Dragon, Inferno.
pub fn is_nuclear_tanks_eligible(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.is_empty() {
        return false;
    }
    if n.contains("gattling")
        || n.contains("gatling")
        || n.contains("propaganda")
        || n.contains("bunker")
        || n.contains("weapon")
        || n.contains("shell")
        || n.contains("projectile")
        || n.contains("debris")
        || n.contains("hulk")
        || n.contains("dead")
        || n.starts_with("upgrade")
        || n.contains("science")
        || n.contains("command")
        || n.contains("helix")
        || n.contains("dragon")
        || n.contains("inferno")
        || n.contains("nuke cannon")
        || n.contains("nukecannon")
        || n.contains("troopcrawler")
        || n.contains("listening")
        || n.contains("ecm")
        || n.contains("locomotor")
    {
        return false;
    }
    // Explicit residual test / shorthand names.
    if n == "testbattlemaster"
        || n == "testoverlord"
        || n == "testemperor"
        || n == "china_battlemastertank"
        || n == "china_overlordtank"
        || n == "china_overlord"
        || n == "tank_chinatankemperor"
    {
        return true;
    }
    // Battlemaster chassis.
    if n.contains("battlemaster") || n.contains("battlemastertank") {
        return true;
    }
    // Overlord chassis (not portable gattling/propaganda payloads — filtered above).
    if n.contains("overlord") {
        return true;
    }
    // Emperor (innate propaganda Overlord general variant).
    if n.contains("emperor") && n.contains("tank") {
        return true;
    }
    false
}

/// Whether template uses Nuke General death weapon residual numbers.
pub fn is_nuke_general_nuclear_tanks(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    n.starts_with("nuke_") || n.contains("nuke_chinatank") || n.contains("fusionbattlemaster")
}

/// Whether template is an Overlord / Emperor chassis for nuclear speed residual.
pub fn is_overlord_chassis_for_nuclear_speed(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.contains("gattling") || n.contains("propaganda") || n.contains("bunker") {
        return false;
    }
    n.contains("overlord") || (n.contains("emperor") && n.contains("tank")) || n == "testemperor"
}

/// Upgraded max_speed after Nuclear Tanks upgrade.
#[cfg(test)]
pub fn nuclear_tanks_upgraded_speed(template_name: &str) -> f32 {
    if is_overlord_chassis_for_nuclear_speed(template_name) {
        OVERLORD_NUCLEAR_SPEED
    } else {
        BATTLEMASTER_NUCLEAR_SPEED
    }
}

/// Whether unit has Nuclear Tanks residual upgrade tag applied.
pub fn has_nuclear_tanks_upgrade(applied_upgrades: &HashSet<String>) -> bool {
    applied_upgrades.iter().any(|u| {
        let n: String = u
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect();
        n.contains("nucleartanks")
            || n.contains("upgradenucleartanks")
            || n.contains("upgradenucleartank")
            || n == "upgradechinanucleartanks"
    })
}

/// Dual-radius death blast damage at distance (nuke-general variant when flagged).
pub fn nuclear_tank_death_damage_at(distance: f32, nuke_general: bool) -> f32 {
    let (p_dmg, p_r, s_dmg, s_r) = if nuke_general {
        (
            NUKE_GEN_PRIMARY_DAMAGE,
            NUKE_GEN_PRIMARY_RADIUS,
            NUKE_GEN_SECONDARY_DAMAGE,
            NUKE_GEN_SECONDARY_RADIUS,
        )
    } else {
        (
            NUCLEAR_TANK_PRIMARY_DAMAGE,
            NUCLEAR_TANK_PRIMARY_RADIUS,
            NUCLEAR_TANK_SECONDARY_DAMAGE,
            NUCLEAR_TANK_SECONDARY_RADIUS,
        )
    };
    if distance <= p_r {
        p_dmg
    } else if distance <= s_r {
        s_dmg
    } else {
        0.0
    }
}

/// Splash outer radius for death.
pub fn nuclear_tank_death_splash_radius(nuke_general: bool) -> f32 {
    if nuke_general {
        NUKE_GEN_SECONDARY_RADIUS
    } else {
        NUCLEAR_TANK_SECONDARY_RADIUS
    }
}

/// Legal residual splash target (alive combat unit/structure; includes allies/neutrals).
pub fn is_legal_nuclear_death_target(
    is_alive: bool,
    is_self: bool,
    under_construction: bool,
    combat_kind: bool,
) -> bool {
    is_alive && !is_self && !under_construction && combat_kind
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostNuclearTanksRegistry {
    next_id: u32,
    active: Vec<HostSmallRadiationZone>,
    /// Tanks that received Nuclear Tanks upgrade residual.
    pub upgrades_applied: u32,
    /// Death detonations fired.
    pub death_detonations: u32,
    /// Units hit by death dual-radius.
    pub death_units_hit: u32,
    /// Small radiation zones spawned.
    pub radiation_zones_spawned: u32,
    pub radiation_expirations: u32,
    pub radiation_total_damage: f32,
    pub radiation_damage_applications: u32,
    pub radiation_objects_destroyed: u32,
    /// Nuke-general death residual path used at least once.
    pub nuke_general_detonations: u32,
}

impl HostNuclearTanksRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }

    pub fn active_zones(&self) -> &[HostSmallRadiationZone] {
        &self.active
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn record_upgrade_applied(&mut self, count: u32) {
        self.upgrades_applied = self.upgrades_applied.saturating_add(count);
    }

    pub fn record_death_detonation(&mut self, units_hit: u32, nuke_general: bool) {
        self.death_detonations = self.death_detonations.saturating_add(1);
        self.death_units_hit = self.death_units_hit.saturating_add(units_hit);
        if nuke_general {
            self.nuke_general_detonations = self.nuke_general_detonations.saturating_add(1);
        }
    }

    pub fn spawn_radiation_zone(
        &mut self,
        source_object: ObjectId,
        source_team: super::Team,
        impact_pos: Vec3,
        activate_frame: u32,
    ) -> u32 {
        let id = self.alloc_id();
        let zone = SMALL_RADIATION.spawn(id, source_object, source_team, impact_pos, activate_frame);
        self.active.push(zone);
        self.radiation_zones_spawned = self.radiation_zones_spawned.saturating_add(1);
        id
    }

    pub fn bind_radiation_object(&mut self, zone_id: u32, object_id: ObjectId) -> bool {
        HostSmallRadiationZone::bind(&mut self.active, zone_id, object_id)
    }

    pub fn plan_due_ticks_with_geometry(
        &self,
        frame: u32,
        objects: &[ObjectGeometry],
    ) -> Vec<HostSmallRadiationTickPlan> {
        radiation_hit_plans(&self.active, frame, || FieldTargets::geometry(objects))
    }

    pub fn plan_due_ticks(
        &self,
        frame: u32,
        objects: &[(ObjectId, Vec3, super::Team, bool)],
    ) -> Vec<HostSmallRadiationTickPlan> {
        radiation_hit_plans(&self.active, frame, || {
            FieldTargets::Planar(objects.iter()
                .filter_map(|&(id, pos, _, alive)| alive.then_some((id, pos)))
                .collect())
        })
    }

    pub fn record_tick_complete(
        &mut self,
        zone_id: u32,
        total_damage: f32,
        applications: u32,
        destroyed: u32,
        current_frame: u32,
    ) {
        if let Some(zone) = self.active.iter_mut().find(|z| z.id == zone_id) {
            zone.total_damage_applied += total_damage;
            zone.damage_applications = zone.damage_applications.saturating_add(applications);
            zone.objects_destroyed = zone.objects_destroyed.saturating_add(destroyed);
            zone.next_tick_frame = current_frame.saturating_add(SMALL_RADIATION_TICK_FRAMES);
        }
        self.radiation_total_damage += total_damage;
        self.radiation_damage_applications = self
            .radiation_damage_applications
            .saturating_add(applications);
        self.radiation_objects_destroyed =
            self.radiation_objects_destroyed.saturating_add(destroyed);
    }

    pub fn prune_expired(&mut self, current_frame: u32) {
        HostSmallRadiationZone::prune(&mut self.active, current_frame, &mut self.radiation_expirations);
    }

}

/// Convert msec residual → logic frames @ 30 FPS (round half-up).
#[cfg(test)]
pub fn nuclear_tanks_ms_to_frames(ms: u32) -> u32 {
    crate::game_logic::host_types::host_ms_to_frames_round_mul(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::Team;

    #[test]
    fn gate_eligibility() {
        assert!(is_nuclear_tanks_eligible("ChinaTankBattleMaster"));
        assert!(is_nuclear_tanks_eligible("ChinaTankOverlord"));
        assert!(is_nuclear_tanks_eligible("Tank_ChinaTankEmperor"));
        assert!(is_nuclear_tanks_eligible("Nuke_ChinaTankBattleMaster"));
        assert!(is_nuclear_tanks_eligible("TestBattlemaster"));
        assert!(!is_nuclear_tanks_eligible("ChinaTankDragon"));
        assert!(!is_nuclear_tanks_eligible("ChinaVehicleInfernoCannon"));
        assert!(!is_nuclear_tanks_eligible("ChinaOverlordGattlingCannon"));
        assert!(!is_nuclear_tanks_eligible("Upgrade_ChinaNuclearTanks"));
    }

    #[test]
    fn speed_and_damage() {
        assert!((nuclear_tanks_upgraded_speed("ChinaTankBattleMaster") - 35.0).abs() < 0.01);
        assert!((nuclear_tanks_upgraded_speed("ChinaTankOverlord") - 30.0).abs() < 0.01);
        assert!((nuclear_tank_death_damage_at(0.0, false) - 25.0).abs() < 0.01);
        assert!((nuclear_tank_death_damage_at(50.0, false) - 10.0).abs() < 0.01);
        assert!((nuclear_tank_death_damage_at(0.0, true) - 110.0).abs() < 0.01);
        assert!((nuclear_tank_death_splash_radius(false) - 75.0).abs() < 0.01);
    }

    #[test]
    fn upgrade_tag_and_radiation() {
        let mut tags = HashSet::new();
        tags.insert(UPGRADE_CHINA_NUCLEAR_TANKS.to_string());
        assert!(has_nuclear_tanks_upgrade(&tags));
        assert!(!has_nuclear_tanks_upgrade(&HashSet::new()));

        let mut reg = HostNuclearTanksRegistry::new();
        let id = reg.spawn_radiation_zone(ObjectId(1), Team::China, Vec3::ZERO, 10);
        assert_eq!(id, 0);
        assert_eq!(reg.radiation_zones_spawned, 1);
        assert_eq!(reg.active_count(), 1);
        reg.record_upgrade_applied(1);
        reg.record_death_detonation(2, false);
        assert_eq!(reg.upgrades_applied, 1);
        assert_eq!(reg.death_detonations, 1);
        assert_eq!(reg.death_units_hit, 2);
    }

    #[test]
    fn nuclear_tanks_timing_and_constant_matrix() {
        assert_eq!(nuclear_tanks_ms_to_frames(750), 23);
        assert_eq!(nuclear_tanks_ms_to_frames(2_500), 75);
        assert_eq!(SMALL_RADIATION_TICK_FRAMES, 23);
        assert_eq!(SMALL_RADIATION_DURATION_FRAMES, 75);
        assert_eq!(NUCLEAR_TANKS_UPGRADE_BUILD_TIME_FRAMES, 1_800);
        assert_eq!(NUCLEAR_TANKS_UPGRADE_BUILD_COST, 2_000);
        assert_eq!(NUCLEAR_TANK_FIRE_OCL, "OCL_RadiationFieldSmall");
        assert_eq!(SMALL_RADIATION_DAMAGE_TYPE, "RADIATION");
        assert_eq!(NUCLEAR_TANK_DAMAGE_TYPE, "EXPLOSION");
        assert_eq!(UPGRADE_CHINA_NUCLEAR_TANKS, "Upgrade_ChinaNuclearTanks");
        assert!((BATTLEMASTER_NUCLEAR_SPEED - 35.0).abs() < 0.01);
        assert!((OVERLORD_NUCLEAR_SPEED - 30.0).abs() < 0.01);
    }
}
