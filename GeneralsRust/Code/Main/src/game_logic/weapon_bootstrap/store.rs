use super::*;
use crate::game_logic::host_mines::{
    DOZER_MINE_CLEAR_CLIP_RELOAD_FRAMES, DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES,
    DOZER_MINE_CLEAR_RANGE, WORKER_MINE_CLEAR_DELAY_FRAMES, WORKER_MINE_CLEAR_PRE_ATTACK_FRAMES,
};

/// Populate the actual catalog once per store. Never retain a store guard
/// across disk parsing or registration: both paths borrow the catalog again.
pub fn ensure_host_weapon_store() -> usize {
    if matches!(
        with_weapon_store(|store| store.host_bootstrap_is_complete()),
        Ok(true)
    ) {
        return 0;
    }
    if let Err(e) = gamelogic::initialize_weapon_store() {
        log::warn!("Host WeaponStore: failed to initialize: {e}");
        return 0;
    }
    let mut added = 0usize;
    if !store_has(RANGER_PRIMARY_WEAPON) {
        added += try_load_weapon_ini_from_disk();
    }
    added += seed_known_host_weapons();
    if let Err(e) = with_weapon_store_mut(|store| store.mark_host_bootstrap_complete()) {
        log::warn!("Host WeaponStore: failed to record admission: {e}");
    }
    added
}

/// Read readiness and the requested rules in the same catalog borrow.
/// The first incomplete/absent-store path drops that borrow before admission.
/// Existing ambient WeaponStore access remains a compatibility boundary.
pub(in crate::game_logic) fn with_host_weapon_store<F, R>(query: F) -> generals_sim::GameLogicResult<R>
where
    F: FnOnce(&gamelogic::weapon::WeaponStore) -> R,
{
    let mut query = Some(query);
    match with_weapon_store(|store| {
        if store.host_bootstrap_is_complete() {
            Some(query.take().expect("query runs once")(store))
        } else {
            None
        }
    }) {
        Ok(Some(result)) => return Ok(result),
        Ok(None) | Err(generals_sim::GameLogicError::SystemNotInitialized(_)) => {}
        Err(error) => return Err(error),
    }
    ensure_host_weapon_store();
    with_weapon_store(query.take().expect("pending query remains unexecuted"))
}

pub(super) fn store_has(name: &str) -> bool {
    with_weapon_store(|store| store.find_weapon_template(name).is_some()).unwrap_or(false)
}

pub(super) fn try_load_weapon_ini_from_disk() -> usize {
    let mut total = 0usize;
    for path in crate::assets::archive::loose_bootstrap_ini_paths(
        "Weapon.ini",
        &["Data/INI", "INIZH/Data/INI"],
    ) {
        if !path.is_file() {
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(content) => {
                let n =
                    crate::assets::ini_template_loader::register_weapons_from_ini_text(&content);
                if n > 0 {
                    log::info!(
                        "Host WeaponStore: loaded {} weapon templates from {}",
                        n,
                        path.display()
                    );
                    total += n;
                    // One full Weapon.ini is enough; further copies are overrides.
                    break;
                }
            }
            Err(e) => {
                log::debug!("Host WeaponStore: cannot read {}: {e}", path.display());
            }
        }
    }
    total
}

/// Seed minimal real-ish stats for host golden units when INI is unavailable.
///
/// Values match retail Weapon.ini entries used by those units (damage/range).
/// Delay is stored in logic frames (30 FPS) after msec conversion.

pub(super) fn seed_death_type_for(
    name: &str,
    damage_type: generals_sim::damage::DamageType,
) -> generals_sim::damage::DeathType {
    use generals_sim::damage::{DamageType as Dmg, DeathType as Dth};
    let n = name.to_ascii_lowercase();
    // Weapon.ini AvengerAirLaserOne/Two use SMALL_ARMS / NORMAL despite
    // their names. Preserve authored death semantics before name heuristics.
    if matches!(n.as_str(), "avengerairlaserone" | "avengerairlasertwo") {
        return Dth::Normal;
    }
    // Weapon.ini both Missile Defender missile rules declare NORMAL;
    // "LaserGuided" describes guidance, not LASERED death.
    if matches!(
        n.as_str(),
        "missiledefendermissileweapon" | "missiledefenderlaserguidedmissileweapon"
    ) {
        return Dth::Normal;
    }
    if n.contains("terrorist") || n.contains("suicide") || n.contains("demo_trap") {
        return Dth::Suicided;
    }
    if n.contains("laser") {
        return Dth::Lasered;
    }
    if n.contains("toxin") || n.contains("anthrax") || n.contains("poison") {
        return Dth::Poisoned;
    }
    if n.contains("flame") || n.contains("dragon") || n.contains("napalm") || n.contains("inferno")
    {
        return Dth::Burned;
    }
    if n.contains("bomb")
        || n.contains("scud")
        || n.contains("missile")
        || n.contains("rocket")
        || n.contains("aurora")
        || n.contains("grenade")
    {
        return Dth::Exploded;
    }
    match damage_type {
        Dmg::Flame => Dth::Burned,
        Dmg::Laser => Dth::Lasered,
        Dmg::Poison => Dth::Poisoned,
        Dmg::Explosion | Dmg::AuroraBomb | Dmg::LandMine | Dmg::MolotovCocktail => Dth::Exploded,
        Dmg::Radiation => Dth::Detonated,
        _ => Dth::Normal,
    }
}

pub(super) fn seed_damage_type_for(name: &str, weapon_speed: f32) -> generals_sim::damage::DamageType {
    use generals_sim::damage::DamageType as D;
    let n = name.to_ascii_lowercase();
    // WeaponSet.cpp:845-855 estimates armor-adjusted damage before choosing
    // a slot. LASER would incorrectly make these SMALL_ARMS shots harmless
    // against AirplaneArmor and prevent their admission entirely.
    if matches!(n.as_str(), "avengerairlaserone" | "avengerairlasertwo") {
        return D::SmallArms;
    }
    // Exact Weapon.ini types precede generic name categories. A guided
    // missile is ARMOR_PIERCING, not the LASER type TankArmor resists fully.
    match n.as_str() {
        "missiledefenderlaserguidedmissileweapon" => return D::ArmorPiercing,
        "missiledefendermissileweapon" => return D::InfantryMissile,
        // Retail Weapon.ini DamageType=AURORA_BOMB (ordinal 25), not Explosion.
        "aurorabombweapon" | "airf_aurorabombweapon" | "supw_aurorafuelbombweapon" => {
            return D::AuroraBomb;
        }
        _ => {}
    }
    if n.contains("laser") || n.contains("point_defense") || n.contains("pointdefense") {
        return D::Laser;
    }
    if n.contains("flame")
        || n.contains("dragon")
        || n.contains("napalm")
        || n.contains("inferno")
        || n.contains("fire")
    {
        return D::Flame;
    }
    if n.contains("toxin") || n.contains("anthrax") || n.contains("poison") {
        return D::Poison;
    }
    if n.contains("neutron") || n.contains("nuke") || n.contains("radiation") {
        return D::Radiation;
    }
    if n.contains("buildingclearer") || n.contains("killgarrison") || n.contains("clearbuilding") {
        return D::KillGarrisoned;
    }
    if n.contains("emp") || n.contains("microwave") {
        return D::Microwave;
    }
    if n.contains("gattling") || n.contains("gatling") {
        return D::Gattling;
    }
    // C++ Weapon.ini DamageType=SURRENDER: RangerFlashBangGrenadeWeapon
    // must keep Surrender (VoiceSubdue / VoiceClearBuilding path), so the
    // flashbang peel runs BEFORE the generic grenade→Explosion name match.
    if n.contains("flashbang") {
        return D::Surrender;
    }
    if n.contains("aurora") {
        return D::AuroraBomb;
    }
    if n.contains("bomb")
        || n.contains("scud")
        || n.contains("missile")
        || n.contains("rocket")
        || n.contains("tomahawk")
        || n.contains("grenade")
        || n.contains("demo")
    {
        return D::Explosion;
    }
    // C++ Weapon.ini DamageType=DISARM: mine-clearing detail weapons
    // (DozerMineDisarmingWeapon / WorkerMineDisarmingWeapon) must seed Disarm
    // so the ground-fire path destroys armed mines via disarm_mine_safe
    // instead of dealing 1 HP SmallArms.
    if crate::game_logic::weapon_bootstrap::host_weapon_is_disarm_damage(name) {
        return D::Disarm;
    }
    if weapon_speed >= 999_000.0 || weapon_speed <= 0.0 {
        if n.contains("gun") || n.contains("rifle") || n.contains("machine") {
            return D::SmallArms;
        }
        // many instant hits are small arms hitscan residual in host seeds
        return D::SmallArms;
    }
    if n.contains("tankgun") || n.contains("tank_gun") || n.contains("cannon") {
        return D::ArmorPiercing;
    }
    D::SmallArms
}

/// Seed velocities are authored in distance/second, like Weapon.ini.
/// Preserve the explicit host instant sentinel; native finite rules use
/// distance/logic-frame (CPP INI::parseVelocityReal / GameCommon.h).
pub(super) fn seed_velocity_per_logic_frame(speed: f32) -> f32 {
    if speed >= 999_999.0 {
        speed
    } else {
        speed * (1.0 / generals_game_domain::primitives::LOGICFRAMES_PER_SECOND as f32)
    }
}

struct SeedWeapon {
    name: &'static str,
    primary_damage: f32,
    attack_range: f32,
    delay_frames: i32,
    clip_size: i32,
    weapon_speed: f32,
}

const fn seed(
    name: &'static str,
    primary_damage: f32,
    attack_range: f32,
    delay_frames: i32,
    clip_size: i32,
    weapon_speed: f32,
) -> SeedWeapon {
    SeedWeapon { name, primary_damage, attack_range, delay_frames, clip_size, weapon_speed }
}

// Headless fixtures and partial archives may omit individual definitions.
// The catalog is immutable. Never overwrite a parsed entry, including explicit zeros.
// Columns are name, damage, range, delay in frames, clip size, and speed per second.
const FALLBACK_WEAPONS: &[SeedWeapon] = &[
    // AmericaInfantryRanger PRIMARY — PrimaryDamage 5, AttackRange 100,
    // DelayBetweenShots 100ms → 3 frames @ 30 FPS.
    seed(RANGER_PRIMARY_WEAPON, 5.0, 100.0, 3, 3, 999_999.0),
    // GLAInfantryRebel PRIMARY
    seed(GLA_REBEL_PRIMARY_WEAPON, 5.0, 100.0, 3, 3, 999_999.0),
    // ChinaInfantryRedguard PRIMARY — PrimaryDamage 15, Delay 1000ms → 30 frames
    seed(REDGUARD_PRIMARY_WEAPON, 15.0, 100.0, 30, 0, 999_999.0),
    // ChinaInfantryTankHunter PRIMARY — PrimaryDamage 40, range 175, Delay 1000ms → 30 frames
    seed(TANK_HUNTER_PRIMARY_WEAPON, 40.0, 175.0, 30, 0, 600.0),
    // AmericaVehicleHumvee PRIMARY — damage 10, range 150, delay 200ms → 6 frames
    seed(HUMVEE_PRIMARY_WEAPON, 10.0, 150.0, 6, 0, 600.0),
    // AmericaInfantryRanger SECONDARY — RangerFlashBangGrenadeWeapon
    // PrimaryDamage 35, AttackRange 175, ClipReload 2000ms → 60 frames
    seed(RANGER_SECONDARY_WEAPON, 35.0, 175.0, 60, 1, 120.0),
    // AmericaVehicleHumvee SECONDARY — HumveeMissileWeapon
    // PrimaryDamage 30, AttackRange 150, Delay 1000ms → 30 frames
    seed(HUMVEE_SECONDARY_WEAPON, 30.0, 150.0, 30, 1, 600.0),
    // AmericaPatriotBattery PRIMARY — PrimaryDamage 30, AttackRange 225,
    // ClipReload 2000ms residual cadence → 60 frames @ 30 FPS.
    seed(PATRIOT_PRIMARY_WEAPON, 30.0, 225.0, 60, 4, 600.0),
    // AmericaPatriotBattery SECONDARY AA — PrimaryDamage 25, AttackRange 350.
    seed(PATRIOT_SECONDARY_WEAPON, 25.0, 350.0, 60, 4, 600.0),
    // Weapon.ini PatriotMissileAssistWeapon (+Lazr/SupW): PrimaryDamage
    // 25/35/25, AttackRange 450, DelayBetweenShots 250ms -> 8f, ClipSize 4,
    // ClipReloadTime 1000ms, AntiAirborne + AntiGround. Authored SECONDARY
    // slot of the retail Patriot WeaponSet.
    seed(crate::game_logic::host_base_defense::PATRIOT_ASSIST_WEAPON, 25.0, 450.0, 8, 4, 600.0),
    seed(crate::game_logic::host_base_defense::LAZR_PATRIOT_ASSIST_WEAPON, 35.0, 450.0, 8, 4, 999999.0),
    seed(crate::game_logic::host_base_defense::SUPW_PATRIOT_ASSIST_WEAPON, 25.0, 450.0, 8, 4, 600.0),
    // GLA Stinger Site (soldier PRIMARY) — PrimaryDamage 20, range 225,
    // ClipReload 2000ms → 60 frames. SPAWNS_ARE_THE_WEAPONS structure residual.
    seed(STINGER_PRIMARY_WEAPON, 20.0, 225.0, 60, 1, 750.0),
    // GLA Stinger Site (soldier SECONDARY AA) — PrimaryDamage 30, range 400.
    seed(STINGER_SECONDARY_WEAPON, 30.0, 400.0, 60, 1, 600.0),
    // ChinaGattlingCannon PRIMARY — PrimaryDamage 10, AttackRange 225,
    // DelayBetweenShots 250ms → 8 frames @ 30 FPS. Instant hit.
    seed(GATTLING_BUILDING_PRIMARY_WEAPON, 10.0, 225.0, 8, 0, 999_999.0),
    // ChinaGattlingCannon SECONDARY AA — PrimaryDamage 5, AttackRange 400,
    // DelayBetweenShots 250ms → 8 frames. Continuous-fire ramp shares structure residual.
    seed(GATTLING_BUILDING_SECONDARY_WEAPON, 5.0, 400.0, 8, 0, 999_999.0),
    // ChinaVehicleNukeCannon PRIMARY — NukeCannonGun residual seed.
    // PrimaryDamage 400 retail shell; host residual area path uses 400/50 + 20/60.
    seed(NUKE_CANNON_PRIMARY_WEAPON, 400.0, 350.0, 300, 0, 200.0),
    // NukeCannonNeutronWeapon SECONDARY — PrimaryDamage 1 (blast does work),
    // AttackRange 350, Delay 10000ms → 300 frames. Blast via host residual.
    seed(NUKE_CANNON_NEUTRON_WEAPON, 1.0, 350.0, 300, 0, 200.0),
    // PaladinPointDefenseLaser — PrimaryDamage 100, AttackRange 65,
    // DelayBetweenShots 1000ms → 30 frames. Instant laser.
    seed(PALADIN_POINT_DEFENSE_LASER, 100.0, 65.0, 30, 0, 999_999.0),
    // AvengerPointDefenseLaserOne — PrimaryDamage 100, AttackRange 100,
    // DelayBetweenShots 500ms → 15 frames.
    seed(AVENGER_POINT_DEFENSE_LASER, 100.0, 100.0, 15, 0, 999_999.0),
    // CrusaderTankGun PRIMARY — PrimaryDamage 60, AttackRange 150,
    // DelayBetweenShots 2000ms → 60 frames.
    seed(CRUSADER_TANK_GUN, 60.0, 150.0, 60, 0, 400.0),
    // PaladinTankGun PRIMARY — same residual stats as CrusaderTankGun.
    seed(PALADIN_TANK_GUN, 60.0, 150.0, 60, 0, 300.0),
    // Lazr_CrusaderTankGun PRIMARY — PrimaryDamage 80, AttackRange 150,
    // DelayBetweenShots 2000ms → 60 frames. Instant laser residual.
    seed(LAZR_CRUSADER_TANK_GUN, 80.0, 150.0, 60, 0, 99999.0),
    // Lazr_PaladinTankGun PRIMARY — PrimaryDamage 70, AttackRange 150,
    // DelayBetweenShots 1000ms → 30 frames.
    seed(LAZR_PALADIN_TANK_GUN, 70.0, 150.0, 30, 0, 99999.0),
    // Lazr_PatriotMissileWeapon PRIMARY — PrimaryDamage 40, Range 225,
    // ClipReload residual cadence 2000ms → 60 frames.
    seed(LAZR_PATRIOT_PRIMARY_WEAPON, 40.0, 225.0, 60, 3, 999999.0),
    // Lazr_PatriotMissileWeaponAir residual secondary — PrimaryDamage 35, Range 350.
    seed(LAZR_PATRIOT_SECONDARY_WEAPON, 35.0, 350.0, 60, 4, 999999.0),
    // SupW_PatriotMissileWeapon PRIMARY — PrimaryDamage 15, Range 275,
    // EMP detonation (DISABLED_EMP r10 / 10s).
    seed(SUPW_PATRIOT_PRIMARY_WEAPON, 15.0, 275.0, 60, 4, 600.0),
    // SupW_PatriotMissileWeaponAir residual secondary — PrimaryDamage 30, Range 400.
    seed(SUPW_PATRIOT_SECONDARY_WEAPON, 30.0, 400.0, 60, 4, 400.0),
    // TunnelNetworkGun PRIMARY — PrimaryDamage 15, Range 175,
    // DelayBetweenShots 250ms → 8 frames.
    seed(TUNNEL_NETWORK_GUN, 15.0, 175.0, 8, 0, 600.0),
    // AvengerTargetDesignator PRIMARY — STATUS duration in milliseconds,
    // not HP damage (ActiveBody.cpp:460-467). A zero definition duration
    // would be rejected by the ordinary WeaponSet estimate/chooser.
    seed(AVENGER_TARGET_DESIGNATOR, crate::game_logic::host_avenger::AVENGER_FAERIE_FIRE_DURATION_MS as f32, 200.0, 6, 0, 999_999.0),
    // AvengerAirLaserOne residual secondary AA — PrimaryDamage 10, Range 300,
    // Delay 200ms → 6 frames. Anti-air only (seeded separately below).
    seed(AVENGER_AIR_LASER, 10.0, 300.0, 6, 0, 999_999.0),
    // The independent second turret laser has the same authored weapon
    // metadata; it is not a point-defense LASER damage weapon either.
    seed(crate::game_logic::host_avenger::AVENGER_AIR_LASER_TWO, 10.0, 300.0, 6, 0, 999_999.0),
    // HumveeMissileWeaponAir tertiary residual — PrimaryDamage 50, Range 320,
    // Delay+ClipReload residual cycle → 90 frames. Anti-air only.
    seed(HUMVEE_MISSILE_WEAPON_AIR, 50.0, 320.0, 90, 1, 600.0),
    // InfernoCannonGun PRIMARY — PrimaryDamage 30, AttackRange 300,
    // DelayBetweenShots 4000ms → 120 frames. FireFieldSmall residual on impact.
    seed(INFERNO_CANNON_PRIMARY_WEAPON, 30.0, 300.0, 120, 0, 250.0),
    // AuroraBombWeapon PRIMARY — PrimaryDamage 400, AttackRange 300,
    // ClipReload 5000ms → 150 frames. Delayed dive residual applies AOE.
    seed(AURORA_BOMB_PRIMARY_WEAPON, 400.0, 300.0, 150, 1, 99999.0),
    // AirF_AuroraBombWeapon — tiny primary; FuelAir detonation residual.
    seed(AIRF_AURORA_BOMB_PRIMARY_WEAPON, 2.0, 300.0, 150, 1, 99999.0),
    // SupW_AuroraFuelBombWeapon — FuelAir residual path.
    seed(SUPW_AURORA_FUEL_BOMB_WEAPON, 400.0, 300.0, 150, 1, 99999.0),
    // StealthJetMissileWeapon PRIMARY — PrimaryDamage 100, AttackRange 220,
    // Delay 200ms → 6 frames. Bunker-buster residual on impact when upgraded.
    seed(STEALTH_JET_MISSILE_WEAPON, 100.0, 220.0, 6, 2, 1000.0),
    // NapalmMissileWeapon PRIMARY — PrimaryDamage 75, Range 320, min 80,
    // Delay 300ms → 9 frames. ClipSize 2. FireField residual on impact.
    seed(NAPALM_MISSILE_WEAPON, 75.0, 320.0, 9, 2, 1000.0),
    // BlackNapalmMissileWeapon — same primary, upgraded secondary/field residual.
    seed(BLACK_NAPALM_MISSILE_WEAPON, 75.0, 320.0, 9, 2, 1000.0),
    // Nuke_MiGMissileWeapon — PrimaryDamage 100 residual.
    seed(NUKE_MIG_MISSILE_WEAPON, 100.0, 320.0, 9, 2, 1000.0),
    // Nuke_NukeMissileWeapon — PrimaryDamage 150 residual.
    seed(NUKE_NUKE_MISSILE_WEAPON, 150.0, 320.0, 9, 2, 1000.0),
    // FireBaseHowitzerGun PRIMARY — PrimaryDamage 75, Range 275, min 50,
    // Delay 2000ms → 60 frames.
    seed(FIRE_BASE_HOWITZER_WEAPON, 75.0, 275.0, 60, 0, 300.0),
    // RaptorJetMissileWeapon PRIMARY — PrimaryDamage 100, Range 320, min 100,
    // Delay 150ms → 5 frames. ClipSize 4 honesty.
    seed(RAPTOR_JET_MISSILE_WEAPON, 100.0, 320.0, 5, 4, 1000.0),
    // AirF_RaptorJetMissileWeapon — PrimaryDamage 125, Range 350, Delay 75ms → 3 frames.
    seed(AIRF_RAPTOR_JET_MISSILE_WEAPON, 125.0, 350.0, 3, 6, 1000.0),
    // BattleDroneMachineGun — PrimaryDamage 1, Range 110, Delay 100ms → 3 frames.
    seed(BATTLE_DRONE_MACHINE_GUN, 1.0, 110.0, 3, 0, 999_999.0),
    // ChinaInfantryTankHunterMissileLauncher — PrimaryDamage 40, AttackRange 175,
    // DelayBetweenShots 1000ms → 30 frames, WeaponSpeed 600 (hq-2qedt.132:
    // authored source for Tank Hunter PRIMARY at create).
    seed(crate::game_logic::host_tank_hunter::TANK_HUNTER_MISSILE_WEAPON, crate::game_logic::host_tank_hunter::TANK_HUNTER_DAMAGE, crate::game_logic::host_tank_hunter::TANK_HUNTER_RANGE, 30, 0, crate::game_logic::host_tank_hunter::TANK_HUNTER_PROJECTILE_SPEED),
    // MicrowaveTankBuildingClearer — PrimaryDamage 1 (kills 1 garrisoned unit),
    // AttackRange 125, DelayBetweenShots 100ms → 3 frames @ 30 FPS.
    // KILL_GARRISONED residual via host combat path.
    seed(MICROWAVE_BUILDING_CLEARER_WEAPON, 1.0, 125.0, 3, 0, 999_999.0),
    // Comanche20mmCannonWeapon PRIMARY — PrimaryDamage 6, AttackRange 200,
    // DelayBetweenShots 100ms → 3 frames @ 30 FPS.
    seed(COMANCHE_PRIMARY_WEAPON, 6.0, 200.0, 3, 0, 999_999.0),
    // HelixMinigunWeapon PRIMARY — PrimaryDamage 6, AttackRange 115,
    // DelayBetweenShots 100ms → 3 frames @ 30 FPS. Intended-only residual.
    seed(HELIX_MINIGUN_WEAPON, 6.0, 115.0, 3, 0, 999_999.0),
    // ComancheAntiTankMissileWeapon residual SECONDARY — PrimaryDamage 50,
    // radius dual residual via host (50/5 + 30/25), Range 200, Delay 500ms → 15 frames.
    seed(COMANCHE_ANTITANK_WEAPON, 50.0, 200.0, 15, 4, 99999.0),
    // ComancheRocketPodWeapon residual TERTIARY after upgrade.
    // PrimaryDamage 30, AttackRange 200, Delay 200ms → 6 frames.
    // Area damage applied by host (primary/secondary rings).
    seed(COMANCHE_ROCKET_POD_WEAPON, 30.0, 200.0, 6, 20, 99999.0),
    // SentryDroneGun PRIMARY after PLAYER_UPGRADE — PrimaryDamage 8, Range 150,
    // Delay 200ms → 6 frames.
    seed(SENTRY_DRONE_GUN_WEAPON, 8.0, 150.0, 6, 0, 600.0),
    // HellfireMissileWeapon PRIMARY — PrimaryDamage 40, Range 150,
    // Delay+ClipReload ~3000ms → 90 frames.
    seed(HELLFIRE_MISSILE_WEAPON, 40.0, 150.0, 90, 1, 600.0),
    // GLA Angry Mob residual aggregate fire — PrimaryDamage 20 (5 members × 4),
    // AttackRange 100, Delay 250ms → 8 frames. update_angry_mobs deals real residual.
    seed(ANGRY_MOB_RESIDUAL_WEAPON, 20.0, 100.0, 8, 0, 999_999.0),
    // GLA Rocket Buggy BuggyRocketWeapon — PrimaryDamage 20, Range 300,
    // Delay 200ms → 6 frames, clip 6. Min range / splash residual via host.
    seed(BUGGY_ROCKET_WEAPON, 20.0, 300.0, 6, 6, 600.0),
    // BuggyRocketWeaponUpgraded — same damage, clip 12 residual.
    seed(BUGGY_ROCKET_WEAPON_UPGRADED, 20.0, 300.0, 6, 12, 600.0),
    // QuadCannonGun ground — PrimaryDamage 10, Range 150, Delay 100ms → 3 frames.
    seed(QUAD_CANNON_GUN, 10.0, 150.0, 3, 0, 999_999.0),
    // QuadCannonGunUpgradeOne — dmg 8, Delay 50ms → 2 frames.
    seed(QUAD_CANNON_GUN_UPGRADE_ONE, 8.0, 150.0, 2, 0, 999_999.0),
    // QuadCannonGunUpgradeTwo — dmg 8, Delay 25ms → 1 frame.
    seed(QUAD_CANNON_GUN_UPGRADE_TWO, 8.0, 150.0, 1, 0, 999_999.0),
    // TechnicalMachineGunWeapon — dmg 10, range 150, Delay 200ms → 6 frames.
    seed(TECHNICAL_MACHINE_GUN, 10.0, 150.0, 6, 0, 999_999.0),
    // TechnicalCannonWeapon — dmg 45, range 150, Delay 1000ms → 30 frames.
    seed(TECHNICAL_CANNON, 45.0, 150.0, 30, 0, 300.0),
    // TechnicalRPGWeapon — dmg 50, range 150, Delay 1000ms → 30 frames.
    seed(TECHNICAL_RPG, 50.0, 150.0, 30, 0, 200.0),
    // ToxinTruckGun — poison stream dmg 10, range 100, Delay 40ms → 2 frames.
    seed(TOXIN_TRUCK_GUN, 10.0, 100.0, 2, 30, 600.0),
    // ToxinTruckGunUpgraded — anthrax stream dmg 12.5.
    seed(TOXIN_TRUCK_GUN_UPGRADED, 12.5, 100.0, 2, 30, 600.0),
    // Retail ToxinShellWeapon — no direct damage; FireOCL lays the poison field.
    seed("ToxinShellWeapon", 0.0, 100.0, 0, 1, 99_999.0),
    // Retail DemoTrapDetonationWeapon — detonation-only payload; it has no
    // authored AttackRange because the host mine/demotrap path fires it at self.
    seed("DemoTrapDetonationWeapon", 600.0, 0.0, 0, 1, 99_999.0),
    // ToxinTruckSprayer — contaminate residual (retail PrimaryDamage 0; host
    // store needs >0 to bind — spray area dmg is SecondaryDamage 2 via residual).
    seed(TOXIN_TRUCK_SPRAYER, 0.001, 15.0, 6, 0, 600.0),
    // ToxinTruckSprayerUpgraded — anthrax spray residual.
    seed(TOXIN_TRUCK_SPRAYER_UPGRADED, 0.001, 15.0, 6, 0, 600.0),
    // MarauderTankGun — dmg 60, range 170, Delay 2000ms → 60 frames.
    seed(MARAUDER_TANK_GUN, 60.0, 170.0, 60, 0, 300.0),
    // BattleMasterTankGun — dmg 60, range 150, Delay 2000ms → 60 frames.
    // UraniumShells PLAYER_UPGRADE DAMAGE 125% applied at host residual fire time.
    seed(BATTLE_MASTER_TANK_GUN, 60.0, 150.0, 60, 0, 400.0),
    // ScorpionTankGun — dmg 20, range 150, Delay 1000ms → 30 frames.
    seed(SCORPION_TANK_GUN, 20.0, 150.0, 30, 0, 400.0),
    // ScorpionTankGunPlusOne — salvage dmg 25.
    seed(SCORPION_TANK_GUN_PLUS_ONE, 25.0, 150.0, 30, 0, 400.0),
    // ScorpionMissileWeapon — dmg 100, range 150, ClipReload 15000ms → 450 frames.
    seed(SCORPION_MISSILE_WEAPON, 100.0, 150.0, 450, 1, 600.0),
    // Weapon.ini: DelayBetweenShots 1ms → 1 frame; ClipReloadTime 7000ms → 210 frames.
    seed(TOMAHAWK_MISSILE_WEAPON, 150.0, 350.0, 1, 1, 200.0),
    // OverlordTankGun — dmg 80, range 175, ClipReload 2000ms → 60 frames, clip 2.
    seed(OVERLORD_TANK_GUN, 80.0, 175.0, 60, 2, 300.0),
    // MarauderTankGunUpgradeOne — same dmg, Delay 1500ms → 45 frames.
    seed(MARAUDER_TANK_GUN_UPGRADE_ONE, 60.0, 170.0, 45, 0, 400.0),
    // MarauderTankGunUpgradeTwo — same dmg, Delay 750ms → 23 frames, clip 2.
    seed(MARAUDER_TANK_GUN_UPGRADE_TWO, 60.0, 170.0, 23, 2, 500.0),
    // GLARebelBikerMachineGun — dmg 8, range 150, Delay 100ms → 3 frames, clip 6.
    seed(REBEL_BIKER_MG, 8.0, 150.0, 3, 6, 999_999.0),
    // TunnelDefenderBikerRocketWeapon — dmg 40, range 175, Delay 1000ms → 30 frames.
    seed(TUNNEL_DEFENDER_BIKER_ROCKET, 40.0, 175.0, 30, 0, 600.0),
    // TerroristSuicideWeapon residual — host binds as short-range suicide flag.
    seed(TERRORIST_SUICIDE_WEAPON, 500.0, 5.0, 1, 1, 999_999.0),
    // SuicideDynamitePack residual — FireWeaponWhenDead for infantry Terrorist.
    seed(SUICIDE_DYNAMITE_PACK, 500.0, 5.0, 1, 1, 999_999.0),
    // MissileDefenderMissileWeapon — dmg 40, range 175, Delay 1000ms → 30 frames.
    seed(MISSILE_DEFENDER_MISSILE_WEAPON, 40.0, 175.0, 30, 0, 600.0),
    // MissileDefenderLaserGuidedMissileWeapon — dmg 40, range 300, Delay 500ms → 15 frames.
    seed(MISSILE_DEFENDER_LASER_GUIDED_WEAPON, 40.0, 300.0, 15, 0, 600.0),
    // DragonTankFlameWeapon — dmg 10, range 75, Delay 40ms → 2 frames, splash residual.
    seed(DRAGON_TANK_FLAME_WEAPON, 10.0, 75.0, 2, 30, 600.0),
    // DragonTankFlameWeaponUpgraded — BlackNapalm dmg 12.5.
    seed(DRAGON_TANK_FLAME_WEAPON_UPGRADED, 12.5, 75.0, 2, 0, 600.0),
    // GattlingTankGun — dmg 15, range 150, Delay 400ms → 12 frames.
    seed(GATTLING_TANK_GUN, 15.0, 150.0, 12, 0, 999_999.0),
    // Infa_MiniGunnerGun — dmg 10, range 125, Delay 500ms → 15 frames.
    seed(MINIGUNNER_GUN, 10.0, 125.0, 15, 0, 999_999.0),
    // TunnelDefenderRocketWeapon — dmg 40, range 175, min 5, Delay 1000ms → 30 frames.
    seed(TUNNEL_DEFENDER_ROCKET_WEAPON, 40.0, 175.0, 30, 0, 600.0),
    // DozerMineDisarmingWeapon — AttackRange 5, PreAttackDelay 1200ms → 36f,
    // ClipReloadTime 4000ms → 120f. DAMAGE_DISARM safe-clear residual
    // resolves via host_weapon_is_disarm_damage name match.
    seed(DOZER_MINE_DISARMING_WEAPON, 1.0, DOZER_MINE_CLEAR_RANGE, WORKER_MINE_CLEAR_DELAY_FRAMES as i32, 1, 999_999.0),
    // WorkerMineDisarmingWeapon — AttackRange 5, PreAttackDelay 1000ms → 30f,
    // DelayBetweenShots 1000ms → 30f. DAMAGE_DISARM safe-clear residual.
    seed(WORKER_MINE_DISARMING_WEAPON, 1.0, DOZER_MINE_CLEAR_RANGE, WORKER_MINE_CLEAR_DELAY_FRAMES as i32, 1, 999_999.0),
];

fn fallback_template(seed: &SeedWeapon) -> WeaponTemplate {
    let mut t = WeaponTemplate::new(seed.name.to_string());
    // This is the explicit host-only definition constructor. Preserve its
    // existing fallback stream here, without overriding parsed empty data.
    t.projectile_stream_name = seed_projectile_stream_name_for(seed.name);
    t.primary_damage = seed.primary_damage;
    t.attack_range = seed.attack_range;
    t.min_delay_between_shots = seed.delay_frames;
    t.max_delay_between_shots = seed.delay_frames;
    t.clip_size = seed.clip_size;
    t.weapon_speed = seed_velocity_per_logic_frame(seed.weapon_speed);
    t.damage_type = seed_damage_type_for(seed.name, seed.weapon_speed);
    // Retail Weapon.ini's exact Avenger rule declares FAERIE_FIRE.
    // Parsed definitions bypass seeding; their default/explicit NONE stays NONE.
    if seed.name == AVENGER_TARGET_DESIGNATOR {
        t.damage_type = generals_sim::damage::DamageType::Status;
        t.damage_status_type = generals_sim::object::ObjectStatusTypes::FaerieFire.into();
    }
    t.death_type = seed_death_type_for(seed.name, t.damage_type);
    t.allow_attack_garrisoned_bldgs = seed.name == DRAGON_TANK_FLAME_WEAPON
        || seed.name == DRAGON_TANK_FLAME_WEAPON_UPGRADED
        || seed.name == RANGER_SECONDARY_WEAPON
        || seed.name == MICROWAVE_BUILDING_CLEARER_WEAPON;
    {
        let fs = seed_fire_sound_for(seed.name);
        if !fs.is_empty() {
            t.fire_sound = generals_sim::weapon::WeaponSound::new(fs);
        }
        let pname = seed_projectile_name_for(seed.name);
        if !pname.is_empty() {
            t.projectile_name = pname;
        }
    }
    t.anti_mask.insert(WeaponAntiMask::GROUND);
    // Min-range residual for long-range GLA artillery / rockets.
    if seed.name == BUGGY_ROCKET_WEAPON || seed.name == BUGGY_ROCKET_WEAPON_UPGRADED {
        t.minimum_attack_range = 50.0;
    }
    if seed.name == TECHNICAL_RPG {
        t.minimum_attack_range = 5.0;
    }
    if seed.name == TECHNICAL_CANNON {
        t.primary_damage_radius = 25.0;
    }
    if seed.name == MARAUDER_TANK_GUN
        || seed.name == MARAUDER_TANK_GUN_UPGRADE_ONE
        || seed.name == MARAUDER_TANK_GUN_UPGRADE_TWO
        || seed.name == BATTLE_MASTER_TANK_GUN
        || seed.name == SCORPION_TANK_GUN
        || seed.name == SCORPION_TANK_GUN_PLUS_ONE
    {
        t.primary_damage_radius = 5.0;
    }
    if seed.name == SCORPION_MISSILE_WEAPON {
        t.primary_damage_radius = 5.0;
        t.secondary_damage = 80.0;
        t.secondary_damage_radius = 25.0;
        t.minimum_attack_range = 40.0;
    }
    // Weapon.ini FireBaseHowitzerGun MinimumAttackRange = 50,
    // WeaponSpeed 300, MinWeaponSpeed 75, ScaleWeaponSpeed Yes. Keep the
    // lob data in the catalog itself; consumers must not synthesize it.
    if seed.name == FIRE_BASE_HOWITZER_WEAPON {
        t.minimum_attack_range = 50.0;
        t.min_weapon_speed = seed_velocity_per_logic_frame(75.0);
        t.is_scale_weapon_speed = true;
    }
    if seed.name == TOMAHAWK_MISSILE_WEAPON {
        t.primary_damage_radius = 10.0;
        t.secondary_damage = 50.0;
        t.secondary_damage_radius = 25.0;
        t.minimum_attack_range = 100.0;
        t.clip_reload_time = 210;
        t.pre_attack_delay = 8; // 250ms @ 30 FPS residual
    }
    // Retail StealthJetMissileWeapon MinimumAttackRange 60 / PrimaryDamageRadius 5
    // (authored source for Stealth Fighter PRIMARY at create, hq-2qedt.110).
    if seed.name == STEALTH_JET_MISSILE_WEAPON {
        t.primary_damage_radius = 5.0;
        t.minimum_attack_range = 60.0;
    }
    // Retail MiG missile rows author dual radii, an 80-unit minimum range,
    // and loadout-specific secondary damage / clip reload timings.
    if seed.name == NAPALM_MISSILE_WEAPON
        || seed.name == BLACK_NAPALM_MISSILE_WEAPON
        || seed.name == NUKE_MIG_MISSILE_WEAPON
        || seed.name == NUKE_NUKE_MISSILE_WEAPON
    {
        t.primary_damage_radius = if seed.name == NUKE_NUKE_MISSILE_WEAPON { 50.0 } else { 5.0 };
        t.secondary_damage = match seed.name {
            BLACK_NAPALM_MISSILE_WEAPON | NUKE_NUKE_MISSILE_WEAPON => 50.0,
            _ => 40.0,
        };
        t.secondary_damage_radius = if seed.name == NUKE_NUKE_MISSILE_WEAPON { 60.0 } else { 30.0 };
        t.minimum_attack_range = 80.0;
        t.clip_reload_time = if seed.name == BLACK_NAPALM_MISSILE_WEAPON || seed.name == NUKE_NUKE_MISSILE_WEAPON {
            60
        } else {
            240
        };
    }
    // Retail ChinaInfantryTankHunterMissileLauncher MinimumAttackRange 5 /
    // PrimaryDamageRadius 5 / AntiAirborneVehicle+Infantry.
    if seed.name == crate::game_logic::host_tank_hunter::TANK_HUNTER_MISSILE_WEAPON {
        t.primary_damage_radius = crate::game_logic::host_tank_hunter::TANK_HUNTER_SPLASH_RADIUS;
        t.minimum_attack_range = crate::game_logic::host_tank_hunter::TANK_HUNTER_MIN_RANGE;
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    if seed.name == DRAGON_TANK_FLAME_WEAPON || seed.name == DRAGON_TANK_FLAME_WEAPON_UPGRADED {
        t.primary_damage_radius = 5.0;
        t.secondary_damage = if seed.name == DRAGON_TANK_FLAME_WEAPON_UPGRADED {
            1.25
        } else {
            1.0
        };
        t.secondary_damage_radius = 10.0;
    }
    if seed.name == TUNNEL_DEFENDER_BIKER_ROCKET {
        t.minimum_attack_range = 5.0;
        t.primary_damage_radius = 5.0;
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    if seed.name == TUNNEL_DEFENDER_ROCKET_WEAPON {
        t.minimum_attack_range = 5.0;
        t.primary_damage_radius = 5.0;
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    // Mine-clearing detail weapons: MINE + GROUND anti residual so the
    // FIRE_WEAPON ground-position carve-out (weapons.rs) and the mine
    // victim lookup both pass. PreAttackDelay / ClipReloadTime retail
    // residual (host_mines.rs constants).
    if seed.name == DOZER_MINE_DISARMING_WEAPON {
        t.pre_attack_delay = DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES as i32;
        t.clip_reload_time = DOZER_MINE_CLEAR_CLIP_RELOAD_FRAMES as i32;
        t.anti_mask.insert(WeaponAntiMask::MINE);
    }
    if seed.name == WORKER_MINE_DISARMING_WEAPON {
        t.pre_attack_delay = WORKER_MINE_CLEAR_PRE_ATTACK_FRAMES as i32;
        // Retail Worker ClipReloadTime 4000ms → 120f — same as Dozer
        // (host_mines.rs has no separate worker clip-reload constant).
        t.clip_reload_time = DOZER_MINE_CLEAR_CLIP_RELOAD_FRAMES as i32;
        t.anti_mask.insert(WeaponAntiMask::MINE);
    }
    // Weapon.ini MissileDefenderMissileWeapon: AntiAirborneVehicle /
    // AntiAirborneInfantry Yes alongside AntiGround (the
    // create-time name peel that carried these flags is gone).
    if seed.name == crate::game_logic::host_missile_defender::MISSILE_DEFENDER_MISSILE_WEAPON {
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    // Avenger designator can paint air + ground.
    if seed.name == AVENGER_TARGET_DESIGNATOR {
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    // Weapon.ini AvengerAirLaserOne/Two: airborne Vehicle only;
    // airborne Infantry and Ground are explicitly disabled.
    if seed.name == AVENGER_AIR_LASER
        || seed.name == crate::game_logic::host_avenger::AVENGER_AIR_LASER_TWO
    {
        t.anti_mask = WeaponAntiMask::new(WeaponAntiMask::AIRBORNE_VEHICLE);
    }
    // Humvee air TOW retains its own airborne categories.
    if seed.name == HUMVEE_MISSILE_WEAPON_AIR {
        t.anti_mask = WeaponAntiMask::new(0);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    // Base-defense AA secondaries: airborne only residual.
    if seed.name == PATRIOT_SECONDARY_WEAPON
        || seed.name == LAZR_PATRIOT_SECONDARY_WEAPON
        || seed.name == SUPW_PATRIOT_SECONDARY_WEAPON
        || seed.name == STINGER_SECONDARY_WEAPON
        || seed.name == GATTLING_BUILDING_SECONDARY_WEAPON
    {
        t.anti_mask = WeaponAntiMask::new(0);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    if seed.name == crate::game_logic::host_base_defense::PATRIOT_ASSIST_WEAPON
        || seed.name == crate::game_logic::host_base_defense::LAZR_PATRIOT_ASSIST_WEAPON
        || seed.name == crate::game_logic::host_base_defense::SUPW_PATRIOT_ASSIST_WEAPON
    {
        t.clip_reload_time =
            crate::game_logic::host_base_defense::PATRIOT_ASSIST_CLIP_RELOAD_FRAMES as i32;
        t.anti_mask.insert(WeaponAntiMask::GROUND);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
        t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    }
    // Stinger / Patriot primary splash.
    if seed.name == STINGER_PRIMARY_WEAPON
        || seed.name == PATRIOT_PRIMARY_WEAPON
        || seed.name == PATRIOT_SECONDARY_WEAPON
        || seed.name == LAZR_PATRIOT_PRIMARY_WEAPON
        || seed.name == LAZR_PATRIOT_SECONDARY_WEAPON
        || seed.name == STINGER_SECONDARY_WEAPON
    {
        t.primary_damage_radius = if seed.name == LAZR_PATRIOT_PRIMARY_WEAPON
            || seed.name == LAZR_PATRIOT_SECONDARY_WEAPON
        {
            3.0
        } else {
            5.0
        };
    }
    // C++ Weapon.ini RequestAssistRange 200 — leftover store field live fire reads.
    if seed.name == PATRIOT_PRIMARY_WEAPON
        || seed.name == PATRIOT_SECONDARY_WEAPON
        || seed.name == LAZR_PATRIOT_PRIMARY_WEAPON
        || seed.name == LAZR_PATRIOT_SECONDARY_WEAPON
        || seed.name == SUPW_PATRIOT_PRIMARY_WEAPON
        || seed.name == SUPW_PATRIOT_SECONDARY_WEAPON
    {
        t.request_assist_range = 200.0;
    }
    if seed.name == STINGER_SECONDARY_WEAPON {
        t.primary_damage_radius = 10.0;
    }
    // Retail Weapon.ini Lazr Patriot rows author fire-time FX. Seed the
    // base row into every veterancy slot, matching parseAllVetLevelsFXList.
    if seed.name == LAZR_PATRIOT_PRIMARY_WEAPON
        || seed.name == LAZR_PATRIOT_SECONDARY_WEAPON
        || seed.name == crate::game_logic::host_base_defense::LAZR_PATRIOT_ASSIST_WEAPON
    {
        let fx_name = if seed.name == LAZR_PATRIOT_PRIMARY_WEAPON {
            "Lazr_WeaponFX_LaserCrusader"
        } else {
            "Lazr_WeaponFX_Laser"
        };
        t.fire_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(fx_name))
        });
    }
    // Retail Weapon.ini CrusaderTankGun: MinTargetPitch -15 / MaxTargetPitch 15,
    // FireFX WeaponFX_GenericTankGunNoTracer (HEROIC override), and
    // ProjectileDetonationFX WeaponFX_GenericTankShellDetonation.
    if seed.name == CRUSADER_TANK_GUN {
        t.min_target_pitch = (-15.0_f32).to_radians();
        t.max_target_pitch = 15.0_f32.to_radians();
        t.fire_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(
                "WeaponFX_GenericTankGunNoTracer",
            ))
        });
        t.fire_fx[generals_sim::object::VeterancyLevel::Heroic as usize] =
            Some(generals_sim::weapon::WeaponFxName::new(
                "WeaponFX_HeroicGenericTankGunNoTracer",
            ));
        t.projectile_detonate_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(
                "WeaponFX_GenericTankShellDetonation",
            ))
        });
    }
    // Retail Weapon.ini ChinaInfantryTankHunterMissileLauncher exact effect references.
    if seed.name == TANK_HUNTER_PRIMARY_WEAPON {
        t.fire_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(
                "FX_BuggyMissileIgnition",
            ))
        });
        t.projectile_detonate_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(
                "WeaponFX_RocketBuggyMissileDetonation",
            ))
        });
        t.projectile_exhaust_names =
            std::array::from_fn(|_| Some("MissileExhaust".to_string()));
        t.projectile_exhaust_names[generals_sim::object::VeterancyLevel::Heroic as usize] =
            Some("HeroicMissileExhaust".to_string());
    }
    // Retail ToxinShellWeapon: EXPLOSION/EXPLODED payload with FireOCL
    // OCL_PoisonFieldSmall and DamageDealtAtSelfPosition; AutoReloadsClip No.
    if seed.name == "ToxinShellWeapon" {
        t.primary_damage_radius = 1.0;
        t.damage_type = generals_sim::damage::DamageType::Explosion;
        t.death_type = generals_sim::damage::DeathType::Exploded;
        t.damage_dealt_at_self_position = true;
        t.reload_type = generals_sim::weapon::WeaponReloadType::NoReload;
        t.fire_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(
                "WeaponFX_ToxinShellWeapon",
            ))
        });
        t.fire_ocl_names =
            std::array::from_fn(|_| Some("OCL_PoisonFieldSmall".to_string()));
    }
    // Retail DemoTrapDetonationWeapon: Primary 600/r25 + Secondary 400/r50,
    // FireFX WeaponFX_DemoTrapDetonation, PlayFXWhenStealthed Yes,
    // AutoReloadsClip No.
    if seed.name == "DemoTrapDetonationWeapon" {
        t.primary_damage_radius = 25.0;
        t.secondary_damage = 400.0;
        t.secondary_damage_radius = 50.0;
        t.reload_type = generals_sim::weapon::WeaponReloadType::NoReload;
        t.play_fx_when_stealthed = true;
        t.fire_fx = std::array::from_fn(|_| {
            Some(generals_sim::weapon::WeaponFxName::new(
                "WeaponFX_DemoTrapDetonation",
            ))
        });
    }
    if seed.name == RANGER_PRIMARY_WEAPON {
        seed_ranger_drone_spotting_extra(&mut t);
    }

    t
}

fn airborne_template(name: &str, damage: f32, delay: i32) -> WeaponTemplate {
    let mut t = WeaponTemplate::new(name.to_owned());
    t.primary_damage = damage;
    t.attack_range = 350.0;
    t.min_delay_between_shots = delay;
    t.max_delay_between_shots = delay;
    t.clip_size = 0;
    t.weapon_speed = 999_999.0;
    t.anti_mask = WeaponAntiMask::new(0);
    t.anti_mask.insert(WeaponAntiMask::AIRBORNE_VEHICLE);
    t.anti_mask.insert(WeaponAntiMask::AIRBORNE_INFANTRY);
    t
}

fn register_missing_weapon(name: &str, template: impl FnOnce() -> WeaponTemplate) -> usize {
    if store_has(name) {
        return 0;
    }
    let weapon = template();
    match with_weapon_store_mut(|store| {
        store.add_weapon_template(weapon);
    }) {
        Ok(()) => 1,
        Err(error) => {
            log::warn!("Host WeaponStore: failed to seed {name}: {error}");
            0
        }
    }
}

pub(super) fn seed_known_host_weapons() -> usize {
    let mut added = 0;
    for seed in FALLBACK_WEAPONS {
        added += register_missing_weapon(seed.name, || fallback_template(seed));
    }
    for (name, damage, delay) in [
        (QUAD_CANNON_GUN_AIR, 5.0, 3),
        (QUAD_CANNON_GUN_UPGRADE_ONE_AIR, 5.0, 2),
        (QUAD_CANNON_GUN_UPGRADE_TWO_AIR, 5.0, 1),
        (GATTLING_TANK_GUN_AIR, 12.0, 12),
        (MINIGUNNER_GUN_AIR, 10.0, 15),
    ] {
        added += register_missing_weapon(name, || airborne_template(name, damage, delay));
    }
    if added > 0 {
        log::info!(
            "Host WeaponStore: seeded {} known golden-unit weapons (INI data unavailable or incomplete)",
            added
        );
    }
    added
}

#[cfg(test)]
mod seed_velocity_tests {
    use super::seed_velocity_per_logic_frame;
    #[test]
    fn finite_seed_velocity_uses_cpp_frame_factor_and_instant_stays_distinct() {
        // CPP GameCommon.h46/57-60 multiplies by the rounded f32 frame factor.
        let cpp_factor = 1.0_f32 / 30.0;
        for seconds in [0.0_f32, 120.0, 600.0, 750.0] {
            assert_eq!(
                seed_velocity_per_logic_frame(seconds).to_bits(),
                (seconds * cpp_factor).to_bits()
            );
        }
        assert_eq!(seed_velocity_per_logic_frame(999_999.0), 999_999.0);
    }
}
