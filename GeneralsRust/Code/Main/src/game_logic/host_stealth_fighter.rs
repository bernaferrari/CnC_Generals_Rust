//! Host America Stealth Fighter residual (science production + combat missiles).
//!
//! Residual slice (playability):
//! - SCIENCE_StealthFighter production unlock residual (gated airfield construct).
//!   Airforce General `AirF_*` variants are free (no science Prerequisite).
//! - `AmericaJetStealthFighter` / USA_ / SupW_/Lazr_ + AirF_ spawn with PRIMARY
//!   `StealthJetMissileWeapon` residual: PrimaryDamage **100** / radius **5**,
//!   range **220**, min **60**, Delay **200**ms → 6 frames. ClipSize **2** honesty
//!   (RETURN_TO_BASE full clip matrix fail-closed).
//! - Fire residual: intended + PrimaryDamageRadius **5** splash take full PrimaryDamage.
//!   Ground residual only (retail AntiAirborneVehicle/Infantry = No).
//! - Bunker Buster PLAYER_UPGRADE residual remains in host_bunker_buster (structure
//!   garrison kill + bunker mult — applied from combat residual path).
//!
//! Wave 59 residual pack (retail Weapon.ini / WeaponObjects.ini honesty):
//! - StealthJetMissile residual: Primary **100**/r**5**, ScatterVsInfantry **10**,
//!   range **220**, min **60**, Delay **200**ms → **6**f, ClipSize **2**,
//!   ClipReload **8000**ms → **240**f, DamageType **STEALTHJET_MISSILES**,
//!   DeathType **EXPLODED**, Projectile **StealthJetMissile**, FireSound
//!   **StealthJetMissileWeapon**, DetonationFX **WeaponFX_JetMissileDetonation**,
//!   AutoReloadsClip **RETURN_TO_BASE**, AntiAirborneVehicle/Infantry **No**,
//!   WeaponBonus PLAYER_UPGRADE DAMAGE **125%**
//! - KillSelfDelay residual: MissileAIUpdate KillSelfDelay **2000**ms → **60**f,
//!   DetonateCallsKill **Yes**, MaxHealth **100**, Physics Mass **1**
//! - Bunker buster related residual (shared with host_bunker_buster):
//!   UpgradeRequired **Upgrade_AmericaBunkerBusters**, SeismicRadius **200**,
//!   Magnitude **5**, Shockwave **BunkerBusterShockwaveWeaponSmall**
//!
//! Fail-closed honesty:
//! - Not full PrerequisiteSciences rank tree / control-bar science visibility
//! - JetAIUpdate RETURN_TO_BASE ClipReload airfield rearm residual (8000ms)
//! - StealthJetMissile MissileAI flight residual closed (seeker + KillSelfDelay 60f)
//! - ScatterRadiusVsInfantry **10** residual miss cone closed (deterministic aim offset)
//! - Not full crash-through bone FX matrix
//! - Not full BunkerBusterBehavior seismic sim path (see host_bunker_buster)
//! - Not network stealth-fighter / science replication (network deferred)

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Logic frames per second residual.
pub const STEALTH_FIGHTER_LOGIC_FPS: f32 = 30.0;

/// Retail science that gates Stealth Fighter production.
pub const SCIENCE_STEALTH_FIGHTER: &str = "SCIENCE_StealthFighter";

/// Canonical retail USA Stealth Fighter object name.
pub const AMERICA_JET_STEALTH_FIGHTER: &str = "AmericaJetStealthFighter";

/// Host residual alias used by some USA seed tables / HUD labels.
pub const USA_STEALTH_FIGHTER: &str = "USA_StealthFighter";

/// Retail StealthJetMissileWeapon template name.
pub const STEALTH_JET_MISSILE_WEAPON: &str = "StealthJetMissileWeapon";
/// Retail StealthJetMissile projectile object residual.
pub const STEALTH_JET_MISSILE_PROJECTILE: &str = "StealthJetMissile";

/// Retail BuildCost residual (AmericaAir.ini AmericaJetStealthFighter).
pub const STEALTH_FIGHTER_BUILD_COST: u32 = 1600;

/// Retail BuildTime residual seconds (AmericaAir.ini = 25.0).
pub const STEALTH_FIGHTER_BUILD_TIME: f32 = 25.0;

/// Retail StealthJetMissileWeapon PrimaryDamage.
pub const STEALTH_FIGHTER_DAMAGE: f32 = 100.0;
/// Retail PrimaryDamageRadius.
pub const STEALTH_FIGHTER_PRIMARY_RADIUS: f32 = 5.0;
/// Retail ScatterRadiusVsInfantry residual.
pub const STEALTH_FIGHTER_SCATTER_VS_INFANTRY: f32 = 10.0;
/// Retail AttackRange.
pub const STEALTH_FIGHTER_RANGE: f32 = 220.0;
/// Retail MinimumAttackRange.
pub const STEALTH_FIGHTER_MIN_RANGE: f32 = 60.0;
/// Retail DelayBetweenShots residual (msec).
pub const STEALTH_FIGHTER_DELAY_MS: u32 = 200;
/// Retail DelayBetweenShots 200ms → 6 frames @ 30 FPS.
pub const STEALTH_FIGHTER_DELAY_FRAMES: u32 = 6;
/// Retail ClipSize honesty (full RETURN_TO_BASE rearm fail-closed).
pub const STEALTH_FIGHTER_CLIP_SIZE: u32 = 2;
/// Retail ClipReloadTime residual (msec).
pub const STEALTH_FIGHTER_CLIP_RELOAD_MS: u32 = 8000;
/// Retail ClipReloadTime 8000ms → 240 frames honesty residual.
pub const STEALTH_FIGHTER_CLIP_RELOAD_FRAMES: u32 = 240;
/// Residual projectile speed.
pub const STEALTH_FIGHTER_PROJECTILE_SPEED: f32 = 1000.0;
/// Retail DamageType residual.
pub const STEALTH_FIGHTER_DAMAGE_TYPE: &str = "STEALTHJET_MISSILES";
/// Retail DeathType residual.
pub const STEALTH_FIGHTER_DEATH_TYPE: &str = "EXPLODED";
/// Retail ProjectileDetonationFX residual.
pub const STEALTH_FIGHTER_DETONATION_FX: &str = "WeaponFX_JetMissileDetonation";
/// Retail RadiusDamageAffects residual tokens.
pub const STEALTH_FIGHTER_RADIUS_AFFECTS: &str = "ALLIES ENEMIES NEUTRALS NOT_SIMILAR";
/// Retail AutoReloadsClip residual.
pub const STEALTH_FIGHTER_AUTO_RELOADS: &str = "RETURN_TO_BASE";
/// Retail AntiAirborneVehicle residual.
pub const STEALTH_FIGHTER_ANTI_AIRBORNE_VEHICLE: bool = false;
/// Retail AntiAirborneInfantry residual.
pub const STEALTH_FIGHTER_ANTI_AIRBORNE_INFANTRY: bool = false;
/// Retail WeaponBonus PLAYER_UPGRADE DAMAGE residual (125% → 1.25x).
pub const STEALTH_FIGHTER_PLAYER_UPGRADE_DAMAGE_MULT: f32 = 1.25;

/// Retail MissileAIUpdate KillSelfDelay residual (msec) — bunker crash path.
pub const STEALTH_JET_MISSILE_KILL_SELF_DELAY_MS: u32 = 2000;
/// KillSelfDelay 2000ms → 60 frames @ 30 FPS.
pub const STEALTH_JET_MISSILE_KILL_SELF_DELAY_FRAMES: u32 = 60;
/// MissileAI FuelLifetime 10000ms → 300 frames @ 30 FPS.
pub const STEALTH_MISSILE_FUEL_MS: u32 = 10_000;
pub const STEALTH_MISSILE_FUEL_FRAMES: u32 = 300;
/// MissileAI InitialVelocity residual (dist/sec).
pub const STEALTH_MISSILE_INITIAL_VELOCITY: f32 = 75.0;
/// MissileAI IgnitionDelay 30ms → 1 frame @ 30 FPS.
pub const STEALTH_MISSILE_IGNITION_DELAY_MS: u32 = 30;
pub const STEALTH_MISSILE_IGNITION_DELAY_FRAMES: u32 = 1;
/// Retail DetonateCallsKill residual on StealthJetMissile.
pub const STEALTH_JET_MISSILE_DETONATE_CALLS_KILL: bool = true;
/// Retail projectile MaxHealth residual.
pub const STEALTH_JET_MISSILE_MAX_HEALTH: f32 = 100.0;
/// Retail PhysicsBehavior Mass residual.
pub const STEALTH_JET_MISSILE_MASS: f32 = 1.0;

/// Shared bunker-buster residual (BunkerBusterBehavior on StealthJetMissile).
pub const STEALTH_BUNKER_BUSTER_UPGRADE: &str = "Upgrade_AmericaBunkerBusters";
/// Retail SeismicEffectRadius residual.
pub const STEALTH_BUNKER_BUSTER_SEISMIC_RADIUS: f32 = 200.0;
/// Retail SeismicEffectMagnitude residual.
pub const STEALTH_BUNKER_BUSTER_SEISMIC_MAGNITUDE: f32 = 5.0;
/// Retail ShockwaveWeaponTemplate residual.
pub const STEALTH_BUNKER_BUSTER_SHOCKWAVE_WEAPON: &str = "BunkerBusterShockwaveWeaponSmall";
/// Retail CrashThroughBunkerFXFrequency residual (msec).
pub const STEALTH_BUNKER_BUSTER_CRASH_FX_FREQ_MS: u32 = 571;
/// Retail leftover CrashThroughBunkerFX (WeaponObjects.ini authored typo).
pub const STEALTH_BUNKER_BUSTER_CRASH_THROUGH_FX: &str =
    crate::game_logic::host_bunker_buster::BUNKER_BUSTER_CRASH_THROUGH_FX;

/// Residual fire audio.
pub const STEALTH_FIGHTER_FIRE_AUDIO: &str = "StealthJetMissileWeapon";

/// Convert msec residual → logic frames @ 30 FPS.
pub fn stealth_fighter_ms_to_frames(ms: u32) -> u32 {
    if ms == 0 {
        return 0;
    }
    ((ms as f32) * STEALTH_FIGHTER_LOGIC_FPS / 1000.0).round() as u32
}

/// Normalize science / template identity (alphanumeric lower).
pub fn normalize_identity(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Whether a science / purchase name is SCIENCE_StealthFighter residual.
pub fn is_stealth_fighter_science(name: &str) -> bool {
    let n = normalize_identity(name);
    n == "sciencestealthfighter" || n == "stealthfighter"
}

/// Whether a unit template requires SCIENCE_StealthFighter for production.
///
/// Explicitly **not** gated: AirF_AmericaJetStealthFighter (Airforce General free).
pub fn requires_stealth_fighter_science(template_name: &str) -> bool {
    let n = normalize_identity(template_name);
    if n.is_empty() {
        return false;
    }
    // Airforce General residual: no science Prerequisite in retail.
    if n.starts_with("airf") {
        return false;
    }
    if n.contains("stealthfighter") || n.contains("jetstealth") {
        return true;
    }
    false
}

/// Production gate: science-gated templates require unlock; others always ok.
pub fn player_may_produce_stealth_aircraft(has_science: bool, template_name: &str) -> bool {
    if !requires_stealth_fighter_science(template_name) {
        return true;
    }
    has_science
}

/// Residual damage at distance from impact (intended / primary ring).
pub fn stealth_fighter_damage_at(distance_from_impact: f32) -> f32 {
    if distance_from_impact <= STEALTH_FIGHTER_PRIMARY_RADIUS {
        STEALTH_FIGHTER_DAMAGE
    } else {
        0.0
    }
}

/// Legal residual splash / fire target.
pub fn is_legal_stealth_fighter_target(
    is_alive: bool,
    is_self: bool,
    under_construction: bool,
    is_combat_kind: bool,
) -> bool {
    is_alive && !is_self && !under_construction && is_combat_kind
}

/// Whether residual attack range is legal for Stealth Fighter missiles.
pub fn stealth_fighter_range_ok(distance: f32) -> bool {
    distance >= STEALTH_FIGHTER_MIN_RANGE && distance <= STEALTH_FIGHTER_RANGE
}

/// Residual damage with PLAYER_UPGRADE WeaponBonus (125%).
pub fn stealth_fighter_damage_with_player_upgrade(base: f32) -> f32 {
    base * STEALTH_FIGHTER_PLAYER_UPGRADE_DAMAGE_MULT
}

/// Apply StealthJetMissileWeapon ScatterRadiusVsInfantry residual to aim.
pub fn stealth_jet_scatter_aim(
    aim: Vec3,
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
) -> (Vec3, bool) {
    use crate::game_logic::weapon_bootstrap::{host_effective_scatter_radius, scatter_aim_offset};
    let mut scatter = host_effective_scatter_radius(STEALTH_JET_MISSILE_WEAPON, target_is_infantry);
    if target_is_infantry && scatter <= 0.0 {
        scatter = STEALTH_FIGHTER_SCATTER_VS_INFANTRY;
    }
    if scatter <= 0.0 {
        return (aim, false);
    }
    let off = scatter_aim_offset(seed, scatter);
    (Vec3::new(aim.x + off.x, aim.y, aim.z + off.z), true)
}

/// Whether StealthJetMissileWeapon residual misses intended infantry via ScatterRadiusVsInfantry.
pub fn stealth_jet_scatter_misses_infantry(
    target_is_infantry: bool,
    seed: impl crate::game_logic::weapon_bootstrap::ScatterDrawInput,
    target_hit_radius: f32,
) -> bool {
    use crate::game_logic::weapon_bootstrap::scatter_misses_intended_target;
    if !target_is_infantry {
        return false;
    }
    scatter_misses_intended_target(STEALTH_FIGHTER_SCATTER_VS_INFANTRY, seed, target_hit_radius)
}

/// Host residual honesty registry for Stealth Fighter science → production.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostStealthFighterRegistry {
    /// Times SCIENCE_StealthFighter was unlocked on a player (session residual).
    pub science_unlock_count: u32,
    /// Times a science-gated stealth aircraft was accepted into a production queue.
    pub production_enqueue_count: u32,
    /// Times a science-gated stealth aircraft finished production and spawned.
    pub production_spawn_count: u32,
    /// Times production was rejected solely due to missing science.
    pub production_denied_count: u32,
}

impl HostStealthFighterRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn record_science_unlock(&mut self) {
        self.science_unlock_count = self.science_unlock_count.saturating_add(1);
    }

    pub fn record_production_enqueue(&mut self) {
        self.production_enqueue_count = self.production_enqueue_count.saturating_add(1);
    }

    pub fn record_production_spawn(&mut self) {
        self.production_spawn_count = self.production_spawn_count.saturating_add(1);
    }

    pub fn record_production_denied(&mut self) {
        self.production_denied_count = self.production_denied_count.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stealth_jet_scatter_vs_infantry_peels() {
        assert!((STEALTH_FIGHTER_SCATTER_VS_INFANTRY - 10.0).abs() < 0.01);
        let aim = Vec3::new(180.0, 0.0, 18.0);
        let (no_sc, applied) = stealth_jet_scatter_aim(aim, false, 31);
        assert!(!applied);
        assert_eq!(no_sc, aim);
        let (sc, applied) = stealth_jet_scatter_aim(aim, true, 31);
        assert!(applied);
        let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
        assert!(d > 0.01 && d <= STEALTH_FIGHTER_SCATTER_VS_INFANTRY + 0.01);

        crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| {
            stealth_jet_scatter_misses_infantry(true, 67, r)
        });
        assert!(!stealth_jet_scatter_misses_infantry(true, 67, 100.0));
        assert!(!stealth_jet_scatter_misses_infantry(false, 67, 0.5));
    }

    #[test]
    fn science_name_recognition() {
        assert!(is_stealth_fighter_science(SCIENCE_STEALTH_FIGHTER));
        assert!(is_stealth_fighter_science("SCIENCE_StealthFighter"));
        assert!(is_stealth_fighter_science("stealthfighter"));
        assert!(!is_stealth_fighter_science("SCIENCE_StealthFighter_x"));
        assert!(!is_stealth_fighter_science("SCIENCE_CashBounty1"));
        assert!(!is_stealth_fighter_science("SCIENCE_Paladin"));
    }

    #[test]
    fn template_science_gate_matrix() {
        assert!(requires_stealth_fighter_science(
            AMERICA_JET_STEALTH_FIGHTER
        ));
        assert!(requires_stealth_fighter_science(
            "SupW_AmericaJetStealthFighter"
        ));
        assert!(requires_stealth_fighter_science(
            "Lazr_AmericaJetStealthFighter"
        ));
        assert!(requires_stealth_fighter_science(
            "CINE_AmericaJetStealthFighter"
        ));
        assert!(requires_stealth_fighter_science(USA_STEALTH_FIGHTER));
        assert!(!requires_stealth_fighter_science(
            "AirF_AmericaJetStealthFighter"
        ));
        assert!(!requires_stealth_fighter_science("USA_Raptor"));
        assert!(!requires_stealth_fighter_science("TestAircraft"));
    }

    #[test]
    fn production_gate_requires_science() {
        assert!(!player_may_produce_stealth_aircraft(
            false,
            AMERICA_JET_STEALTH_FIGHTER
        ));
        assert!(player_may_produce_stealth_aircraft(
            true,
            AMERICA_JET_STEALTH_FIGHTER
        ));
        assert!(player_may_produce_stealth_aircraft(
            false,
            "AirF_AmericaJetStealthFighter"
        ));
        assert!(player_may_produce_stealth_aircraft(false, "USA_Raptor"));
    }

    #[test]
    fn weapon_and_splash() {
        assert!((stealth_fighter_damage_at(0.0) - 100.0).abs() < 0.01);
        assert!((stealth_fighter_damage_at(5.0) - 100.0).abs() < 0.01);
        assert!((stealth_fighter_damage_at(6.0)).abs() < 0.01);
    }

    #[test]
    fn registry_tracks_unlock_produce_spawn() {
        let mut reg = HostStealthFighterRegistry::new();
        assert_eq!(reg.science_unlock_count, 0);
        assert_eq!(reg.production_enqueue_count, 0);
        reg.record_science_unlock();
        assert_eq!(reg.science_unlock_count, 1);
        assert_eq!(reg.production_enqueue_count, 0);
        reg.record_production_enqueue();
        assert_eq!(reg.production_enqueue_count, 1);
        assert_eq!(reg.production_spawn_count, 0);
        reg.record_production_spawn();
        assert_eq!(reg.production_spawn_count, 1);
        reg.record_production_denied();
        assert_eq!(reg.production_denied_count, 1);
    }

    #[test]
    fn stealth_fighter_timing_constants_match_retail() {
        assert_eq!(stealth_fighter_ms_to_frames(200), 6);
        assert_eq!(stealth_fighter_ms_to_frames(8000), 240);
        assert_eq!(stealth_fighter_ms_to_frames(2000), 60);
        assert_eq!(STEALTH_FIGHTER_DELAY_FRAMES, 6);
        assert_eq!(STEALTH_FIGHTER_CLIP_RELOAD_FRAMES, 240);
        assert_eq!(STEALTH_JET_MISSILE_KILL_SELF_DELAY_FRAMES, 60);
    }
}
