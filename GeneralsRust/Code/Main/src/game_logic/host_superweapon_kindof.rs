//! Wave 80: Object KindOf residual packs for common superweapon buildings.
//!
//! Retail `FactionBuilding.ini` KindOf / BuildCost / BuildTime / MaxHealth /
//! EnergyProduction residual for:
//! - AmericaParticleCannonUplink
//! - GLAScudStorm
//! - ChinaNuclearMissileLauncher
//!
//! Shared residual tokens: STRUCTURE SELECTABLE IMMOBILE CAPTURABLE
//! FS_TECHNOLOGY FS_SUPERWEAPON MP_COUNT_FOR_VICTORY (+ faction SCORE variants).
//!
//! Fail-closed:
//! - Not full ThingTemplate KindOf bit matrix / INI parse
//! - Not live MaxSimultaneousOfType superweapon restriction UI
//! - Shell `playable_claim` stays false; network deferred

use serde::{Deserialize, Serialize};

/// Retail superweapon building BuildCost residual (all three baseline SW).
pub const SUPERWEAPON_BUILD_COST: i32 = 5000;
/// Retail superweapon building BuildTime residual (seconds).
pub const SUPERWEAPON_BUILD_TIME_SEC: f32 = 60.0;
/// Retail superweapon StructureBody MaxHealth residual.
pub const SUPERWEAPON_MAX_HEALTH: f32 = 4000.0;
/// Retail EnergyProduction residual for powered superweapons (Particle / Nuke).
pub const SUPERWEAPON_ENERGY_DRAIN: i32 = -10;
/// Retail EnergyProduction residual for unpowered Scud Storm.
pub const SCUD_STORM_ENERGY_PRODUCTION: i32 = 0;

/// Retail MaxSimultaneousLinkKey residual string ("Superweapon").
/// Counts all FS_SUPERWEAPON buildings **and** GLA Scud Storm rebuild holes as one type.
pub const SUPERWEAPON_LINK_KEY: &str = "Superweapon";
/// Retail multiplayer DeterminedBySuperweaponRestriction residual when limited.
pub const SUPERWEAPON_MAX_SIMULTANEOUS_WHEN_LIMITED: u32 = 1;

/// Object template residual names.
pub const AMERICA_PARTICLE_CANNON_UPLINK: &str = "AmericaParticleCannonUplink";
pub const GLA_SCUD_STORM: &str = "GLAScudStorm";
pub const CHINA_NUCLEAR_MISSILE_LAUNCHER: &str = "ChinaNuclearMissileLauncher";

/// DisplayName residual keys.
pub const PARTICLE_CANNON_DISPLAY_NAME: &str = "OBJECT:ParticleCannon";
pub const NUCLEAR_MISSILE_DISPLAY_NAME: &str = "OBJECT:NuclearMissile";

/// CommandSet residual names.
pub const PARTICLE_CANNON_COMMAND_SET: &str = "AmericaParticleUplinkCannonCommandSet";
pub const SCUD_STORM_COMMAND_SET: &str = "GLAScudStormCommandSet";
pub const NUCLEAR_MISSILE_COMMAND_SET: &str = "ChinaNuclearMissileCommandSet";

/// Shared KindOf residual tokens present on all three superweapon buildings.
pub const SUPERWEAPON_SHARED_KINDOF_TOKENS: &[&str] = &[
    "PRELOAD",
    "STRUCTURE",
    "SELECTABLE",
    "IMMOBILE",
    "CAPTURABLE",
    "FS_TECHNOLOGY",
    "MP_COUNT_FOR_VICTORY",
    "FS_SUPERWEAPON",
];

/// KindOf residual string for AmericaParticleCannonUplink.
pub const PARTICLE_CANNON_KINDOF: &str = "PRELOAD STRUCTURE SELECTABLE IMMOBILE SCORE CAPTURABLE FS_TECHNOLOGY POWERED MP_COUNT_FOR_VICTORY FS_SUPERWEAPON";
/// KindOf residual string for GLAScudStorm (SCORE_CREATE, no POWERED).
pub const SCUD_STORM_KINDOF: &str = "PRELOAD STRUCTURE SELECTABLE IMMOBILE CAPTURABLE FS_TECHNOLOGY MP_COUNT_FOR_VICTORY SCORE_CREATE FS_SUPERWEAPON";
/// KindOf residual string for ChinaNuclearMissileLauncher.
pub const NUCLEAR_MISSILE_KINDOF: &str = "PRELOAD STRUCTURE SELECTABLE IMMOBILE SCORE CAPTURABLE FS_TECHNOLOGY POWERED MP_COUNT_FOR_VICTORY FS_SUPERWEAPON";

/// Common superweapon building residual pack.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SuperweaponBuildingKindOfResidual {
    pub object_name: &'static str,
    pub kind_of: &'static str,
    pub build_cost: i32,
    pub build_time_sec: f32,
    pub max_health: f32,
    pub energy_production: i32,
    pub command_set: &'static str,
    pub is_powered: bool,
    pub has_score: bool,
    pub has_score_create: bool,
}

/// America Particle Uplink residual pack.
pub fn particle_cannon_kindof_residual() -> SuperweaponBuildingKindOfResidual {
    SuperweaponBuildingKindOfResidual {
        object_name: AMERICA_PARTICLE_CANNON_UPLINK,
        kind_of: PARTICLE_CANNON_KINDOF,
        build_cost: SUPERWEAPON_BUILD_COST,
        build_time_sec: SUPERWEAPON_BUILD_TIME_SEC,
        max_health: SUPERWEAPON_MAX_HEALTH,
        energy_production: SUPERWEAPON_ENERGY_DRAIN,
        command_set: PARTICLE_CANNON_COMMAND_SET,
        is_powered: true,
        has_score: true,
        has_score_create: false,
    }
}

/// GLA Scud Storm residual pack.
pub fn scud_storm_kindof_residual() -> SuperweaponBuildingKindOfResidual {
    SuperweaponBuildingKindOfResidual {
        object_name: GLA_SCUD_STORM,
        kind_of: SCUD_STORM_KINDOF,
        build_cost: SUPERWEAPON_BUILD_COST,
        build_time_sec: SUPERWEAPON_BUILD_TIME_SEC,
        max_health: SUPERWEAPON_MAX_HEALTH,
        energy_production: SCUD_STORM_ENERGY_PRODUCTION,
        command_set: SCUD_STORM_COMMAND_SET,
        is_powered: false,
        has_score: false,
        has_score_create: true,
    }
}

/// China Nuclear Missile Launcher residual pack.
pub fn nuclear_missile_kindof_residual() -> SuperweaponBuildingKindOfResidual {
    SuperweaponBuildingKindOfResidual {
        object_name: CHINA_NUCLEAR_MISSILE_LAUNCHER,
        kind_of: NUCLEAR_MISSILE_KINDOF,
        build_cost: SUPERWEAPON_BUILD_COST,
        build_time_sec: SUPERWEAPON_BUILD_TIME_SEC,
        max_health: SUPERWEAPON_MAX_HEALTH,
        energy_production: SUPERWEAPON_ENERGY_DRAIN,
        command_set: NUCLEAR_MISSILE_COMMAND_SET,
        is_powered: true,
        has_score: true,
        has_score_create: false,
    }
}

/// All three common superweapon building residual packs.
pub fn common_superweapon_kindof_packs() -> [SuperweaponBuildingKindOfResidual; 3] {
    [
        particle_cannon_kindof_residual(),
        scud_storm_kindof_residual(),
        nuclear_missile_kindof_residual(),
    ]
}

/// True when KindOf residual string contains every shared superweapon token.
pub fn kindof_has_shared_superweapon_tokens(kind_of: &str) -> bool {
    SUPERWEAPON_SHARED_KINDOF_TOKENS
        .iter()
        .all(|tok| kind_of.split_whitespace().any(|t| t == *tok))
}
/// True when template is counted under MaxSimultaneousLinkKey=Superweapon residual.
///
/// Includes baseline PUC / Nuke / Scud + rebuild-hole residual name tokens.
/// The static table matches EXACT retail identity names only: the C++
/// MaxSimultaneousLinkKey comes from authored Object INI module data, not
/// from the template's name, so a substring heuristic here would rope
/// name-spoof structures (no SpecialPower module, no authored link key)
/// into the superweapon arm limit ("...drive_arm_limit_energy_and_
/// presentation_not_names").
pub fn is_superweapon_link_key_template(template_name: &str) -> bool {
    let n = template_name.to_ascii_lowercase();
    if n.contains("rebuildhole") && (n.contains("scud") || n.contains("superweapon")) {
        return true;
    }
    // Exact retail names residual.
    matches!(
        template_name,
        AMERICA_PARTICLE_CANNON_UPLINK
            | GLA_SCUD_STORM
            | CHINA_NUCLEAR_MISSILE_LAUNCHER
            | "AmericaParticleUplinkCannon"
            | "SupW_AmericaParticleCannonUplink"
            | "Lazr_AmericaParticleCannonUplink"
            | "Nuke_ChinaNuclearMissileLauncher"
            | "Chem_GLAScudStorm"
            | "Boss_ParticleCannonUplink"
            | "Boss_ScudStorm"
            | "Boss_GLAScudStorm"
            | "Boss_NuclearMissileLauncher"
    )
}

/// C++ MaxSimultaneousOfType=DeterminedBySuperweaponRestriction residual.
///
/// When `limit_superweapons` is false (default skirmish/SP residual), unlimited.
/// When true (MP option residual), max simultaneous = 1 across Superweapon link key.
pub fn superweapon_max_simultaneous_allowed(limit_superweapons: bool) -> Option<u32> {
    if limit_superweapons {
        Some(SUPERWEAPON_MAX_SIMULTANEOUS_WHEN_LIMITED)
    } else {
        None
    }
}

/// Honesty pack residual for MaxSimultaneous link key.

/// C++ EnergyProduction residual for a superweapon template name.
///
/// Returns `Some(energy)` where negative values drain power (PUC/Nuke **-10**),
/// Scud Storm **0**. Non-superweapon templates return `None`.

/// Map a superweapon structure template to its host SpecialPowerType residual.
///
/// Used by C++ SpecialPowerModule::onSpecialPowerCreation / startPowerRecharge
/// when a SW structure finishes construction (or is map-placed fully built).
pub fn special_power_for_superweapon_structure(
    template_name: &str,
) -> Option<crate::command_system::SpecialPowerType> {
    use crate::command_system::SpecialPowerType as P;
    if !is_superweapon_link_key_template(template_name) {
        return None;
    }
    let n = template_name.to_ascii_lowercase();
    if n.contains("rebuildhole") {
        return None;
    }
    if n.contains("particlecannon") || n.contains("particleuplink") {
        return Some(P::ParticleCannon);
    }
    if n.contains("scudstorm") || n.contains("scud_storm") {
        return Some(P::ScudStorm);
    }
    if n.contains("nuclearmissile")
        || n.contains("nuclear_missile")
        || (n.contains("nuke") && n.contains("launcher"))
    {
        return Some(P::NuclearMissile);
    }
    None
}

pub fn superweapon_energy_production_for_template(template_name: &str) -> Option<i32> {
    if !is_superweapon_link_key_template(template_name) {
        return None;
    }
    let n = template_name.to_ascii_lowercase();
    // Rebuild holes do not drain (not live SW structure residual).
    if n.contains("rebuildhole") {
        return Some(0);
    }
    if n.contains("scudstorm") || n.contains("scud_storm") {
        return Some(SCUD_STORM_ENERGY_PRODUCTION);
    }
    // Particle Cannon / Nuclear Missile powered SW residual.
    Some(SUPERWEAPON_ENERGY_DRAIN)
}

/// Map EnergyProduction residual onto Object power_provided / power_consumed.
///
/// C++ negative EnergyProduction → power_consumed = abs(energy); positive → power_provided.
pub fn apply_energy_production_to_power(energy_production: i32) -> (i32, i32) {
    if energy_production >= 0 {
        (energy_production, 0)
    } else {
        (0, energy_production.abs())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_superweapon_kindof_packs_retail_shapes() {
        let puc = particle_cannon_kindof_residual();
        let scud = scud_storm_kindof_residual();
        let nuke = nuclear_missile_kindof_residual();
        let packs = common_superweapon_kindof_packs();
        assert_eq!(packs.len(), 3);
        assert!(packs
            .iter()
            .all(|p| kindof_has_shared_superweapon_tokens(p.kind_of)));
        assert!(!kindof_has_shared_superweapon_tokens(
            "STRUCTURE SELECTABLE"
        ));

        assert!(puc.is_powered);
        assert!(puc.has_score);
        assert!(!puc.has_score_create);
        assert_eq!(puc.energy_production, -10);
        assert_eq!(puc.command_set, "AmericaParticleUplinkCannonCommandSet");

        assert!(!scud.is_powered);
        assert!(scud.has_score_create);
        assert!(!scud.has_score);
        assert_eq!(scud.energy_production, 0);
        assert!(scud.kind_of.contains("SCORE_CREATE"));
        assert!(!scud.kind_of.split_whitespace().any(|t| t == "POWERED"));
        assert_eq!(scud.command_set, "GLAScudStormCommandSet");

        assert!(nuke.is_powered);
        assert!(nuke.has_score);
        assert_eq!(nuke.energy_production, -10);
        assert_eq!(nuke.kind_of, puc.kind_of);
        assert_eq!(nuke.command_set, "ChinaNuclearMissileCommandSet");

        assert!(packs.iter().all(|p| p.build_cost == 5000
            && (p.build_time_sec - 60.0).abs() < 0.01
            && (p.max_health - 4000.0).abs() < 0.01));
    }

    #[test]
    fn max_simultaneous_energy_and_power_mappings_match_retail() {
        assert!(is_superweapon_link_key_template(AMERICA_PARTICLE_CANNON_UPLINK));
        assert!(is_superweapon_link_key_template(GLA_SCUD_STORM));
        assert!(is_superweapon_link_key_template(CHINA_NUCLEAR_MISSILE_LAUNCHER));
        assert!(is_superweapon_link_key_template("GLAScudStormRebuildHole"));
        assert!(!is_superweapon_link_key_template("AmericaCommandCenter"));
        assert_eq!(superweapon_max_simultaneous_allowed(false), None);
        assert_eq!(superweapon_max_simultaneous_allowed(true), Some(1));
        assert_eq!(
            superweapon_energy_production_for_template(AMERICA_PARTICLE_CANNON_UPLINK),
            Some(SUPERWEAPON_ENERGY_DRAIN)
        );
        assert_eq!(
            superweapon_energy_production_for_template(CHINA_NUCLEAR_MISSILE_LAUNCHER),
            Some(SUPERWEAPON_ENERGY_DRAIN)
        );
        assert_eq!(
            superweapon_energy_production_for_template(GLA_SCUD_STORM),
            Some(SCUD_STORM_ENERGY_PRODUCTION)
        );
        assert_eq!(apply_energy_production_to_power(SUPERWEAPON_ENERGY_DRAIN), (0, 10));
        assert_eq!(apply_energy_production_to_power(0), (0, 0));

        // C++ BossGeneral.ini: Boss superweapons share the Superweapon link key and power drain.
        for (name, energy, power) in [
            (
                "Boss_ParticleCannonUplink",
                SUPERWEAPON_ENERGY_DRAIN,
                crate::command_system::SpecialPowerType::ParticleCannon,
            ),
            (
                "Boss_ScudStorm",
                SCUD_STORM_ENERGY_PRODUCTION,
                crate::command_system::SpecialPowerType::ScudStorm,
            ),
            (
                "Boss_GLAScudStorm",
                SCUD_STORM_ENERGY_PRODUCTION,
                crate::command_system::SpecialPowerType::ScudStorm,
            ),
            (
                "Boss_NuclearMissileLauncher",
                SUPERWEAPON_ENERGY_DRAIN,
                crate::command_system::SpecialPowerType::NuclearMissile,
            ),
        ] {
            assert!(is_superweapon_link_key_template(name), "{name} should be link-key");
            assert_eq!(superweapon_energy_production_for_template(name), Some(energy), "{name}");
            assert_eq!(special_power_for_superweapon_structure(name), Some(power), "{name}");
        }
        assert_eq!(
            special_power_for_superweapon_structure(AMERICA_PARTICLE_CANNON_UPLINK),
            Some(crate::command_system::SpecialPowerType::ParticleCannon)
        );
        assert_eq!(
            special_power_for_superweapon_structure(GLA_SCUD_STORM),
            Some(crate::command_system::SpecialPowerType::ScudStorm)
        );
        assert_eq!(
            special_power_for_superweapon_structure(CHINA_NUCLEAR_MISSILE_LAUNCHER),
            Some(crate::command_system::SpecialPowerType::NuclearMissile)
        );
        assert_eq!(
            special_power_for_superweapon_structure("GLAScudStormRebuildHole"),
            None
        );
    }
}
