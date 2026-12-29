//! Host LocomotorStore bootstrap for template → movement speed binding.
//!
//! # Why host Movement defaults to 10 u/s
//!
//! `Object::new` uses `Movement::default()` (max_speed 10, accel 5). Full
//! Locomotor.ini population happens when the engine loads BIG archives into
//! Common's `ini_locomotor` store. Headless unit tests and many host probes
//! never open archives, so rangers stayed at the host default and golden
//! skirmish had to lift them toward retail BasicHumanLocomotor (20).
//!
//! This module is the reliable host-side fill path (mirrors `weapon_bootstrap`):
//! - Prefer loading extracted / shipped `Data/INI/Locomotor.ini` when present
//! - Always seed a small set of golden-unit locomotors if still missing
//! - Bind SET_NORMAL locomotor names on known host unit templates
//!
//! Every `LocomotorTemplate` field the C++ reads is admitted through
//! `admit_locomotor_definition`: rates and their damaged variants, Braking,
//! MinSpeed/MinTurnSpeed, Z behavior, friction, lift, the Drawable ride
//! values (pitch/roll stiffness and damping, accel/decel pitch limits,
//! bounce, wheel extension and turn angle) and GroupMovementPriority.
//! MaximumWheelCompression is parsed and retained; the original never reads
//! it (Drawable.cpp:1912 and :2207 comment it out).
//! Common stores per-frame values (C++ parity); host Movement is dist/sec and
//! rads/sec, so rates are converted when resolving for Object.movement.

use game_engine::common::ini::ini_locomotor::{
    LocomotorAppearance as SourceLocomotorAppearance, LocomotorStore, LocomotorTemplate,
    parse_locomotor_template_definition,
};
use generals_sim::object::locomotor_definition::{admit_locomotor_definition, movement_rates};
pub use generals_sim::object::locomotor_definition::{
    LocomotorDefinition, LocomotorMovementRates, LocomotorVisualPhysics,
};
pub(crate) use generals_sim::object::locomotor_definition::{
    DEFAULT_LOCOMOTOR_BRAKING as DEFAULT_HOST_BRAKING,
    DEFAULT_LOCOMOTOR_LIFT_CAP as DEFAULT_HOST_LIFT_CAP,
};
use std::collections::HashMap;

/// Retail SET_NORMAL locomotor names used by host golden / skirmish unit templates.
pub const BASIC_HUMAN_LOCOMOTOR: &str = "BasicHumanLocomotor";
pub const REDGUARD_LOCOMOTOR: &str = "RedguardLocomotor";
pub const HUMVEE_LOCOMOTOR: &str = "HumveeLocomotor";
pub const CRUSADER_LOCOMOTOR: &str = "CrusaderLocomotor";
pub const SCORPION_LOCOMOTOR: &str = "ScorpionLocomotor";
pub const BATTLE_MASTER_LOCOMOTOR: &str = "BattleMasterLocomotor";
pub const TECHNICAL_LOCOMOTOR: &str = "TechnicalLocomotor";

// --- Wave 81 common-unit locomotor residual deepen ---
/// Retail Pathfinder / Colonel Burton ground.
pub const COLONEL_BURTON_GROUND_LOCOMOTOR: &str = "ColonelBurtonGroundLocomotor";
/// Retail AmericaVehicleTomahawk.
pub const TOMAHAWK_LOCOMOTOR: &str = "TomahawkLocomotor";
/// Retail GLAVehicleSCUDLauncher.
pub const SCUD_LAUNCHER_LOCOMOTOR: &str = "ScudLauncherLocomotor";
/// Retail GLAVehicleQuadCannon.
pub const QUAD_CANNON_LOCOMOTOR: &str = "QuadCannonLocomotor";
/// Retail AmericaJetRaptor.
pub const RAPTOR_JET_LOCOMOTOR: &str = "RaptorJetLocomotor";

// --- Wave 92 common-unit locomotor residual expand ---
/// Retail ChinaTankOverlord.
pub const OVERLORD_LOCOMOTOR: &str = "OverlordLocomotor";
/// Retail GLATankMarauder.
pub const MARAUDER_LOCOMOTOR: &str = "MarauderLocomotor";
/// Retail ChinaTankDragon.
pub const DRAGON_LOCOMOTOR: &str = "DragonLocomotor";
/// Retail AmericaVehicleComanche.
pub const COMANCHE_LOCOMOTOR: &str = "ComancheLocomotor";
/// Retail ChinaJetMIG.
pub const MIG_LOCOMOTOR: &str = "MIGLocomotor";
/// Retail GLAVehicleRocketBuggy.
pub const ROCKET_BUGGY_LOCOMOTOR: &str = "RocketBuggyLocomotor";
/// Retail GLAVehicleBattleBus.
pub const BATTLE_BUS_LOCOMOTOR: &str = "BattleBusLocomotor";
/// Retail SupplyTruck.
pub const SUPPLY_TRUCK_LOCOMOTOR: &str = "SupplyTruckLocomotor";
/// Retail AmericaVehicleAvenger.
pub const AVENGER_LOCOMOTOR: &str = "AvengerLocomotor";
/// Retail ChinaTankGattling.
pub const GATTLING_TANK_LOCOMOTOR: &str = "GattlingTankLocomotor";
/// Retail ChinaVehicleInfernoCannon.
pub const INFERNO_LOCOMOTOR: &str = "InfernoLocomotor";
/// Retail AmericaVehicleDozer.
pub const AMERICA_DOZER_LOCOMOTOR: &str = "AmericaVehicleDozerLocomotor";
/// Retail ChinaVehicleHelix.
pub const HELIX_LOCOMOTOR: &str = "HelixLocomotor";

// --- Wave 103 common-unit locomotor residual expand ---
/// Retail GLAVehicleBombTruck.
pub const BOMB_TRUCK_LOCOMOTOR: &str = "BombTruckLocomotor";
/// Retail ChinaVehicleTroopCrawler.
pub const TROOP_CRAWLER_LOCOMOTOR: &str = "TroopCrawlerLocomotor";
/// Retail GLAVehicleRadarVan.
pub const RADAR_VAN_LOCOMOTOR: &str = "RadarVanLocomotor";
/// Retail GLAVehicleToxinTruck.
pub const TOXIN_TRUCK_LOCOMOTOR: &str = "ToxinTruckLocomotor";
/// Retail AmericaVehicleChinook.
pub const CHINOOK_LOCOMOTOR: &str = "ChinookLocomotor";
/// Retail AmericaJetA10Thunderbolt.
pub const A10_THUNDERBOLT_LOCOMOTOR: &str = "A10ThunderboltLocomotor";
/// Retail AmericaJetB52.
pub const B52_LOCOMOTOR: &str = "B52Locomotor";
/// Retail GLAVehicleCombatBike.
pub const COMBAT_BIKE_GROUND_LOCOMOTOR: &str = "CombatBikeGroundLocomotor";
/// Retail cliff member of GLAVehicleCombatBike's SET_NORMAL row.
pub const COMBAT_BIKE_CLIFF_LOCOMOTOR: &str = "CombatBikeCliffLocomotor";
/// Retail SET_SLUGGISH ground member of GLAVehicleCombatBike.
pub const COMBAT_BIKE_TERRORIST_GROUND_LOCOMOTOR: &str = "CombatBikeTerroristGroundLocomotor";
/// Retail SET_SLUGGISH cliff member of GLAVehicleCombatBike.
pub const COMBAT_BIKE_TERRORIST_CLIFF_LOCOMOTOR: &str = "CombatBikeTerroristCliffLocomotor";
/// Retail jet SET_TAXIING template.
pub const AIRPLANE_TAXIING_LOCOMOTOR: &str = "BasicJetTaxiLocomotor";
/// Retail Raptor / Stealth taxiing template.
pub const RAPTOR_TAXIING_LOCOMOTOR: &str = AIRPLANE_TAXIING_LOCOMOTOR;
/// Retail helicopter SET_TAXIING template.
pub const HELICOPTER_TAXIING_LOCOMOTOR: &str = "BasicHelicopterTaxiLocomotor";
/// Retail Aurora flight sets; Raptors and MiGs do not author a supersonic set.
pub const AURORA_NORMAL_LOCOMOTOR: &str = "AuroraJetLocomotor";
pub const AURORA_SUPERSONIC_LOCOMOTOR: &str = "AuroraJetSupersonicLocomotor";
pub const AURORA_SLUGGISH_LOCOMOTOR: &str = "AuroraJetSluggishLocomotor";

/// Retail AmericaVehiclePOWTruck.
pub const POW_TRUCK_LOCOMOTOR: &str = "POWTruckLocomotor";
/// Retail Nuke_ChinaTankBattleMaster.
pub const NUCLEAR_BATTLE_MASTER_LOCOMOTOR: &str = "NuclearBattleMasterLocomotor";
/// Retail GLAInfantryJarmenKell.
pub const JARMEN_KELL_LOCOMOTOR: &str = "JarmenKellLocomotor";
/// Retail ChinaInfantryBlackLotus.
pub const BLACK_LOTUS_LOCOMOTOR: &str = "BlackLotusLocomotor";
/// Retail GLAInfantrySaboteur.
pub const SABOTEUR_GROUND_LOCOMOTOR: &str = "SaboteurGroundLocomotor";
/// Retail AmericaInfantryMissileDefender.
pub const MISSILE_DEFENDER_LOCOMOTOR: &str = "MissileDefenderLocomotor";
/// Retail GLAInfantryAngryMobNexus SET_NORMAL (Speed 18).
pub const ANGRY_MOB_NEXUS_LOCOMOTOR: &str = "AngryMobNexusLocomotor";
/// Retail cliff climber used on SET_NORMAL rows for Burton / Pathfinder / Saboteur.
pub const HUMAN_CLIFF_LOCOMOTOR: &str = "HumanCliffLocomotor";
/// Retail AmericaVehicleSpyDrone SET_NORMAL.
pub const SPY_DRONE_LOCOMOTOR: &str = "SpyDroneLocomotor";

/// Residual seed table: (name, Speed, Acceleration, TurnRate deg).
/// Values match retail Locomotor.ini for common host units.
pub const HOST_LOCOMOTOR_SEED_TABLE: &[(&str, f32, f32, f32)] = &[
    (BASIC_HUMAN_LOCOMOTOR, 20.0, 100.0, 500.0),
    (REDGUARD_LOCOMOTOR, 25.0, 100.0, 500.0),
    (HUMVEE_LOCOMOTOR, 60.0, 1000.0, 180.0),
    (CRUSADER_LOCOMOTOR, 30.0, 1000.0, 180.0),
    (SCORPION_LOCOMOTOR, 40.0, 1000.0, 180.0),
    (BATTLE_MASTER_LOCOMOTOR, 25.0, 1000.0, 180.0),
    (TECHNICAL_LOCOMOTOR, 90.0, 100.0, 180.0),
    (COLONEL_BURTON_GROUND_LOCOMOTOR, 30.0, 100.0, 500.0),
    (TOMAHAWK_LOCOMOTOR, 30.0, 1000.0, 180.0),
    (SCUD_LAUNCHER_LOCOMOTOR, 20.0, 160.0, 50.0),
    (QUAD_CANNON_LOCOMOTOR, 40.0, 1000.0, 180.0),
    (RAPTOR_JET_LOCOMOTOR, 175.0, 120.0, 120.0),
    (OVERLORD_LOCOMOTOR, 20.0, 15.0, 60.0),
    (MARAUDER_LOCOMOTOR, 40.0, 1000.0, 180.0),
    (DRAGON_LOCOMOTOR, 30.0, 1000.0, 180.0),
    (COMANCHE_LOCOMOTOR, 120.0, 60.0, 180.0),
    (MIG_LOCOMOTOR, 160.0, 110.0, 120.0),
    (ROCKET_BUGGY_LOCOMOTOR, 90.0, 90.0, 180.0),
    (BATTLE_BUS_LOCOMOTOR, 70.0, 1000.0, 90.0),
    (SUPPLY_TRUCK_LOCOMOTOR, 40.0, 240.0, 90.0),
    (AVENGER_LOCOMOTOR, 30.0, 1000.0, 180.0),
    (GATTLING_TANK_LOCOMOTOR, 40.0, 1000.0, 180.0),
    (INFERNO_LOCOMOTOR, 30.0, 1000.0, 120.0),
    (AMERICA_DOZER_LOCOMOTOR, 30.0, 30.0, 90.0),
    (HELIX_LOCOMOTOR, 75.0, 60.0, 180.0),
    (BOMB_TRUCK_LOCOMOTOR, 50.0, 1000.0, 90.0),
    (TROOP_CRAWLER_LOCOMOTOR, 40.0, 1000.0, 120.0),
    (RADAR_VAN_LOCOMOTOR, 40.0, 50.0, 180.0),
    (TOXIN_TRUCK_LOCOMOTOR, 30.0, 100.0, 180.0),
    (CHINOOK_LOCOMOTOR, 150.0, 60.0, 180.0),
    (A10_THUNDERBOLT_LOCOMOTOR, 120.0, 80.0, 200.0),
    (B52_LOCOMOTOR, 125.0, 60.0, 25.0),
    (COMBAT_BIKE_GROUND_LOCOMOTOR, 120.0, 90.0, 120.0),
    (POW_TRUCK_LOCOMOTOR, 60.0, 120.0, 120.0),
    (NUCLEAR_BATTLE_MASTER_LOCOMOTOR, 35.0, 1000.0, 180.0),
    (JARMEN_KELL_LOCOMOTOR, 30.0, 100.0, 500.0),
    (BLACK_LOTUS_LOCOMOTOR, 30.0, 100.0, 500.0),
    (SABOTEUR_GROUND_LOCOMOTOR, 30.0, 100.0, 500.0),
    (MISSILE_DEFENDER_LOCOMOTOR, 20.0, 100.0, 500.0),
    (ANGRY_MOB_NEXUS_LOCOMOTOR, 18.0, 100.0, 500.0),
    (SPY_DRONE_LOCOMOTOR, 75.0, 100.0, 180.0),
];

/// A complete authored C++ Locomotor set: every member resolves live and the
/// members' surface masks are pairwise disjoint, so the member for a position
/// is the unique surface intersection (C++ `LocomotorSet::findLocomotor`,
/// Locomotor.cpp:2773-2782).  Members may differ in behavior: retail
/// GLAVehicleCombatBike authors SET_SLUGGISH with ground Speed 90 vs cliff
/// Speed 60 dist/sec (INIZH Locomotor.ini), and C++ accepts that set verbatim
/// (`AIUpdateInterface::chooseLocomotorSetExplicit`, AIUpdate.cpp:819-833).
#[derive(Debug, Clone, PartialEq)]
pub struct HostCompleteLocomotorSet {
    /// First source declaration (the ground member in retail authoring),
    /// retained as the canonical active name for single-locomotor consumers.
    pub representative_name: String,
    /// Every exact authored locomotor name in source order.
    pub locomotor_names: Vec<String>,
    /// Union of the members' non-overlapping surface masks.
    pub locomotor_surfaces: u32,
}

/// C++ `TheLocomotorStore` of one match: the definitions its application and
/// map admitted, or (for a fixture that never admits any) this GameLogic's
/// own fallback catalog. Never shared with, or read from, another world.
#[derive(Debug, Clone, Default)]
pub struct ReceivingLocomotors {
    admitted: Option<LocomotorStore>,
    fallback: std::sync::OnceLock<LocomotorStore>,
}

impl ReceivingLocomotors {
    /// Whether an application/map catalog was admitted.
    pub fn is_admitted(&self) -> bool {
        self.admitted.is_some()
    }

    pub fn admitted(&self) -> Option<&LocomotorStore> {
        self.admitted.as_ref()
    }

    pub fn set_admitted(&mut self, definitions: Option<LocomotorStore>) {
        self.admitted = definitions;
    }

    /// The catalog this match resolves locomotors in.
    pub fn store(&self) -> &LocomotorStore {
        match &self.admitted {
            Some(store) => store,
            None => self.fallback.get_or_init(fallback_locomotor_store),
        }
    }

    /// [`Self::store`] for resolvers that take an optional catalog.
    pub fn receiving(&self) -> Option<&LocomotorStore> {
        Some(self.store())
    }

    /// Fixtures author extra definitions into this match's own catalog.
    pub fn store_mut(&mut self) -> &mut LocomotorStore {
        if self.admitted.is_none() {
            let _ = self.fallback.get_or_init(fallback_locomotor_store);
        }
        match &mut self.admitted {
            Some(store) => store,
            None => self.fallback.get_mut().expect("fallback catalog initialized"),
        }
    }
}

/// Each unadmitted match gets its own copy of the fallback catalog.
fn fallback_locomotor_store() -> LocomotorStore {
    default_host_locomotor_store()
}

/// Construct fallback content locally when an application has no archive data.
/// It never reads or publishes the process-wide compatibility store.
pub fn default_host_locomotor_store() -> LocomotorStore {
    let mut store = LocomotorStore::new_owned();
    try_load_locomotor_ini_from_disk(&mut store);
    seed_missing_host_locomotors(&mut store);
    ensure_chinook_helix_slide_into_place(&mut store);
    seed_set_switch_locomotors(&mut store);
    store
}

/// The set-switch members (panic / upgraded / taxi) a fallback catalog adds
/// where its source lacks them.
const SET_SWITCH_LOCOMOTORS: [&str; 8] = [
    "FastHumanLocomotor",
    "WorkerShoesLocomotor",
    "PanicHumanLocomotor",
    "WanderHumanLocomotor",
    "NuclearOverlordLocomotor",
    "NuclearBattleMasterLocomotor",
    "BasicJetTaxiLocomotor",
    "BasicHelicopterTaxiLocomotor",
];

fn seed_set_switch_locomotors(store: &mut LocomotorStore) {
    for name in SET_SWITCH_LOCOMOTORS {
        seed_set_switch_locomotor(store, name);
    }
}

fn seed_set_switch_locomotor(store: &mut LocomotorStore, name: &str) {
    if store.find_template(name).is_some() {
        return;
    }
    let (speed, accel, turn_deg, speed_dmg, accel_dmg, braking, appearance) = match name {
        // INIZH Locomotor.ini retail values (Speed 25 / SpeedDamaged 15).
        "FastHumanLocomotor" => ("25", "100", "500", "15", "50", None, "TWO_LEGS"),
        // INIZH.big/Data/INI/Locomotor.ini, WorkerShoesLocomotor.
        "WorkerShoesLocomotor" => ("30", "150", "500", "20", "75", Some("150"), "TWO_LEGS"),
        "PanicHumanLocomotor" => ("25", "100", "350", "10", "50", Some("100"), "TWO_LEGS"),
        "WanderHumanLocomotor" => ("10", "100", "350", "10", "50", None, "TWO_LEGS"),
        "NuclearOverlordLocomotor" => ("30", "15", "60", "30", "15", None, "TREADS"),
        "NuclearBattleMasterLocomotor" => ("35", "1000", "180", "32", "1000", None, "TREADS"),
        "BasicJetTaxiLocomotor" => ("50", "100", "180", "50", "100", Some("999999"), "TREADS"),
        "BasicHelicopterTaxiLocomotor" => ("30", "30", "90", "30", "8", Some("50"), "TREADS"),
        _ => return,
    };
    let mut props = HashMap::new();
    props.insert("Speed".to_string(), speed.to_string());
    props.insert("Acceleration".to_string(), accel.to_string());
    props.insert("TurnRate".to_string(), turn_deg.to_string());
    if name == "BasicHelicopterTaxiLocomotor" {
        props.insert("TurnRateDamaged".to_string(), "60".to_string());
    } else {
        props.insert("TurnRateDamaged".to_string(), turn_deg.to_string());
    }
    if name == "BasicJetTaxiLocomotor" || name == "BasicHelicopterTaxiLocomotor" {
        props.insert("MinTurnSpeed".to_string(), "0".to_string());
    }
    props.insert("SpeedDamaged".to_string(), speed_dmg.to_string());
    props.insert("AccelerationDamaged".to_string(), accel_dmg.to_string());
    let surfaces = if name == "WorkerShoesLocomotor" {
        props.insert("MinTurnSpeed".to_owned(), "0".to_owned());
        props.insert("StickToGround".to_owned(), "Yes".to_owned());
        props.insert("GroupMovementPriority".to_owned(), "MOVES_FRONT".to_owned());
        "GROUND RUBBLE"
    } else {
        "GROUND"
    };
    props.insert("Surfaces".to_owned(), surfaces.to_owned());
    props.insert("Appearance".to_string(), appearance.to_string());
    props.insert("ZAxisBehavior".to_string(), "NO_Z_MOTIVE_FORCE".to_string());
    if let Some(brake) = braking {
        props.insert("Braking".to_string(), brake.to_string());
    }
    if let Ok(template) = parse_locomotor_template_definition(name, &props) {
        let _ = store.add_template(template);
    }
}

/// A binding from a fresh fallback catalog (fixtures without a GameLogic).
#[cfg(not(test))]
pub fn fixture_locomotor_binding(name: &str) -> Option<LocomotorDefinition> {
    resolve_host_locomotor_binding_from_store(&default_host_locomotor_store(), name)
}

/// Each lib-test fixture builds its own copy of the default catalog; no
/// process-wide catalog exists for worlds to observe each other through.
#[cfg(test)]
pub(crate) fn fixture_locomotor_store() -> LocomotorStore {
    default_host_locomotor_store()
}

#[cfg(test)]
pub fn fixture_locomotor_binding(name: &str) -> Option<LocomotorDefinition> {
    resolve_host_locomotor_binding_from_store(&fixture_locomotor_store(), name)
}

/// Add the existing headless fallback definitions only where content is absent.
pub fn seed_missing_host_locomotors(store: &mut LocomotorStore) -> usize {
    let mut added = 0;
    added += seed_exact_combat_bike_normal_locomotors(store);
    added += seed_exact_combat_bike_sluggish_locomotors(store);
    added += seed_exact_aircraft_set_switch_locomotors(store);
    added += seed_exact_human_cliff_locomotor(store);
    added += seed_exact_spy_drone_locomotor(store);
    added += seed_exact_nuclear_cannon_shell_locomotor(store);
    added += seed_known_host_locomotors(store);
    added
}

pub fn locomotor_name_for_unit(template_name: &str) -> Option<&'static str> {
    if crate::game_logic::host_angry_mob::is_angry_mob_nexus_template(template_name) {
        return Some(ANGRY_MOB_NEXUS_LOCOMOTOR);
    }
    // Member AngryMob templates must author Locomotor= like C++; do not invent
    // BasicHumanLocomotor from a "AngryMob" name peel.
    match template_name {
        // USA infantry (AmericaInfantryRanger → BasicHumanLocomotor)
        "USA_Ranger" | "GoldenRanger" | "AmericaInfantryRanger" => Some(BASIC_HUMAN_LOCOMOTOR),
        // Pathfinder / Colonel Burton share ground locomotor.
        "USA_Pathfinder"
        | "AmericaInfantryPathfinder"
        | "AirF_AmericaInfantryPathfinder"
        | "SupW_AmericaInfantryPathfinder"
        | "Lazr_AmericaInfantryPathfinder"
        | "USA_ColonelBurton"
        | "AmericaInfantryColonelBurton" => Some(COLONEL_BURTON_GROUND_LOCOMOTOR),
        // GLA infantry (GLAInfantryRebel → BasicHumanLocomotor)
        "GLA_Soldier" | "GLA_Rebel" | "GLAInfantryRebel" => Some(BASIC_HUMAN_LOCOMOTOR),
        // China infantry (ChinaInfantryRedguard → RedguardLocomotor @ 25)
        "China_RedGuard" | "China_Soldier" | "ChinaInfantryRedguard" => Some(REDGUARD_LOCOMOTOR),
        // USA vehicles
        "USA_Humvee" | "AmericaVehicleHumvee" => Some(HUMVEE_LOCOMOTOR),
        "USA_Crusader" | "USA_CrusaderTank" | "AmericaTankCrusader" => Some(CRUSADER_LOCOMOTOR),
        "USA_Tomahawk" | "AmericaVehicleTomahawk" => Some(TOMAHAWK_LOCOMOTOR),
        "USA_Avenger" | "AmericaVehicleAvenger" | "AmericaTankAvenger" => Some(AVENGER_LOCOMOTOR),
        "USA_Dozer" | "AmericaVehicleDozer" | "AmericaDozer" => Some(AMERICA_DOZER_LOCOMOTOR),
        // GLA vehicles
        "GLA_Technical" | "GLAVehicleTechnical" => Some(TECHNICAL_LOCOMOTOR),
        "GLA_Scorpion" | "GLA_ScorpionTank" | "GLATankScorpion" => Some(SCORPION_LOCOMOTOR),
        "GLA_ScudLauncher" | "GLAVehicleSCUDLauncher" | "GLAVehicleScudLauncher" => {
            Some(SCUD_LAUNCHER_LOCOMOTOR)
        }
        "GLA_QuadCannon" | "GLAVehicleQuadCannon" => Some(QUAD_CANNON_LOCOMOTOR),
        "GLA_Marauder" | "GLATankMarauder" => Some(MARAUDER_LOCOMOTOR),
        "GLA_RocketBuggy" | "GLAVehicleRocketBuggy" => Some(ROCKET_BUGGY_LOCOMOTOR),
        "GLA_BattleBus" | "GLAVehicleBattleBus" => Some(BATTLE_BUS_LOCOMOTOR),
        // China vehicles
        "China_BattleTank" | "ChinaTankBattleMaster" => Some(BATTLE_MASTER_LOCOMOTOR),
        "China_Overlord" | "ChinaTankOverlord" => Some(OVERLORD_LOCOMOTOR),
        "China_Dragon" | "ChinaTankDragon" => Some(DRAGON_LOCOMOTOR),
        "China_Gattling" | "ChinaTankGattling" => Some(GATTLING_TANK_LOCOMOTOR),
        "China_Inferno" | "ChinaVehicleInfernoCannon" => Some(INFERNO_LOCOMOTOR),
        // USA aircraft
        "USA_Raptor" | "AmericaJetRaptor" => Some(RAPTOR_JET_LOCOMOTOR),
        "USA_Comanche" | "AmericaVehicleComanche" => Some(COMANCHE_LOCOMOTOR),
        // China aircraft
        "China_MIG" | "ChinaJetMIG" | "ChinaJetMiG" => Some(MIG_LOCOMOTOR),
        "China_Helix" | "ChinaVehicleHelix" => Some(HELIX_LOCOMOTOR),
        // Supply trucks (all factions share residual)
        "AmericaVehicleSupplyTruck" | "ChinaVehicleSupplyTruck" | "GLAVehicleSupplyTruck" => {
            Some(SUPPLY_TRUCK_LOCOMOTOR)
        }
        // Expand unit → SET_NORMAL residual
        "GLA_BombTruck" | "GLAVehicleBombTruck" => Some(BOMB_TRUCK_LOCOMOTOR),
        "China_TroopCrawler" | "ChinaVehicleTroopCrawler" => Some(TROOP_CRAWLER_LOCOMOTOR),
        "GLA_RadarVan" | "GLAVehicleRadarVan" => Some(RADAR_VAN_LOCOMOTOR),
        "GLA_ToxinTractor" | "GLAVehicleToxinTruck" => Some(TOXIN_TRUCK_LOCOMOTOR),
        "USA_Chinook" | "AmericaVehicleChinook" => Some(CHINOOK_LOCOMOTOR),
        "USA_A10" | "AmericaJetA10Thunderbolt" => Some(A10_THUNDERBOLT_LOCOMOTOR),
        "USA_B52" | "AmericaJetB52" => Some(B52_LOCOMOTOR),
        "GLA_CombatBike" | "GLAVehicleCombatBike" => Some(COMBAT_BIKE_GROUND_LOCOMOTOR),
        "USA_POWTruck" | "AmericaVehiclePOWTruck" => Some(POW_TRUCK_LOCOMOTOR),
        "Nuke_ChinaTankBattleMaster" | "China_NuclearBattleMaster" => {
            Some(NUCLEAR_BATTLE_MASTER_LOCOMOTOR)
        }
        "GLA_JarmenKell" | "GLAInfantryJarmenKell" => Some(JARMEN_KELL_LOCOMOTOR),
        "China_BlackLotus" | "ChinaInfantryBlackLotus" => Some(BLACK_LOTUS_LOCOMOTOR),
        "GLA_Saboteur" | "GLAInfantrySaboteur" => Some(SABOTEUR_GROUND_LOCOMOTOR),
        "USA_MissileDefender" | "AmericaInfantryMissileDefender" => {
            Some(MISSILE_DEFENDER_LOCOMOTOR)
        }
        "USA_SpyDrone" | "AmericaVehicleSpyDrone" => Some(SPY_DRONE_LOCOMOTOR),
        _ => None,
    }
}

/// Authored SET_NORMAL members in declaration order for known multi-surface units.
/// C++ `chooseGoodLocomotorFromCurrentSet` picks one by cell surface.
pub fn locomotor_set_names_for_unit(template_name: &str) -> Vec<String> {
    let names: &[&str] = match template_name {
        "GLA_CombatBike" | "GLAVehicleCombatBike" => {
            &[COMBAT_BIKE_GROUND_LOCOMOTOR, COMBAT_BIKE_CLIFF_LOCOMOTOR]
        }
        "USA_ColonelBurton"
        | "AmericaInfantryColonelBurton"
        | "USA_Pathfinder"
        | "AmericaInfantryPathfinder"
        | "Lazr_AmericaInfantryPathfinder" => {
            &[COLONEL_BURTON_GROUND_LOCOMOTOR, HUMAN_CLIFF_LOCOMOTOR]
        }
        "GLA_Saboteur" | "GLAInfantrySaboteur" => {
            &[SABOTEUR_GROUND_LOCOMOTOR, HUMAN_CLIFF_LOCOMOTOR]
        }
        _ => return Vec::new(),
    };
    names.iter().map(|n| (*n).to_string()).collect()
}

/// Resolve a definition from the catalog admitted by the receiving session.
pub fn resolve_host_locomotor_binding_from_store(
    store: &LocomotorStore,
    locomotor_name: &str,
) -> Option<LocomotorDefinition> {
    let template = store.find_template(locomotor_name)?;
    if !template.max_speed.is_finite() || template.max_speed < 0.0 {
        return None;
    }
    admit_locomotor_definition(template)
}

pub(crate) fn resolve_host_locomotor_binding_in(
    store: Option<&LocomotorStore>,
    name: &str,
) -> Option<LocomotorDefinition> {
    // A storeless call has no owning world. Production fails closed; lib
    // tests read the immutable fixture catalog instead.
    #[cfg(test)]
    if store.is_none() {
        return resolve_host_locomotor_binding_from_store(&fixture_locomotor_store(), name);
    }
    resolve_host_locomotor_binding_from_store(store?, name)
}

impl crate::game_logic::GameLogic {
    /// The locomotor catalog this match resolves in.
    pub fn locomotor_catalog(&self) -> &LocomotorStore {
        self.rules.combat_rules.locomotor_definitions.store()
    }

    /// Fixtures whose Objects author a retail Locomotor name rely on the
    /// application Locomotor catalog being loaded before any Object content
    /// (GameEngine.cpp:428-458). Admit the retail catalog once, and only while
    /// the world is still empty, so a later explicit admission is unchanged.
    #[cfg(test)]
    pub(crate) fn admit_default_locomotors_if_unadmitted(&mut self) {
        if self.rules.combat_rules.locomotor_definition_base.is_none()
            && self.definitions.object_content.receiving_module_content.is_none()
            && self.objects.registered_is_empty()
            && !self.has_unregistered_host_objects()
        {
            let _ = self.admit_locomotor_definitions(default_host_locomotor_store());
        }
    }

    /// Admit an application-owned immutable baseline before constructing units.
    pub fn admit_locomotor_definitions(
        &mut self,
        definitions: LocomotorStore,
    ) -> Result<(), String> {
        if !definitions.owns_name_namespace() {
            return Err("Locomotor definitions require an owned name namespace".into());
        }
        if self.definitions.object_content.receiving_module_content.is_some()
            || !self.objects.registered_is_empty()
            || self.has_unregistered_host_objects()
        {
            return Err(
                "Locomotor definitions must be admitted before Object content and instances".into(),
            );
        }
        self.rules.combat_rules.locomotor_definition_base = Some(definitions.clone());
        self.rules.combat_rules.locomotor_definitions.set_admitted(Some(definitions));
        self.rules.combat_rules.projectile_definitions = self.rules.combat_rules.projectile_definitions.clone()
            .with_locomotors(self.rules.combat_rules.locomotor_definitions.receiving());
        Ok(())
    }

    /// Apply ordered map companions to a detached copy of the application
    /// baseline. A failed parse cannot alter the running catalog.
    pub fn admit_locomotor_companion_sources(&mut self, sources: &[String]) -> Result<(), String> {
        if !self.objects.registered_is_empty() || self.has_unregistered_host_objects() {
            return Err(
                "Locomotor map overrides cannot replace definitions of live Objects".into(),
            );
        }
        let Some(mut candidate) = self.rules.combat_rules.locomotor_definition_base.clone() else {
            return Ok(());
        };
        for source in sources {
            candidate
                .apply_source(source)
                .map_err(|error| error.to_string())?;
        }
        self.rules.combat_rules.locomotor_definitions.set_admitted(Some(candidate));
        self.rules.combat_rules.projectile_definitions = self.rules.combat_rules.projectile_definitions.clone()
            .with_locomotors(self.rules.combat_rules.locomotor_definitions.receiving());
        Ok(())
    }

    pub(crate) fn resolve_receiving_locomotor(&self, name: &str) -> Option<LocomotorDefinition> {
        resolve_host_locomotor_binding_from_store(self.rules.combat_rules.locomotor_definitions.store(), name)
    }

    pub(crate) fn resolve_receiving_movement(&self, name: &str) -> Option<LocomotorMovementRates> {
        movement_from_store(self.rules.combat_rules.locomotor_definitions.store(), name)
    }
}

/// Resolve a C++ `Locomotor = SET_* ...` row as a complete authored set:
/// every member must resolve live with pairwise-disjoint surfaces.  C++ jams
/// the whole row into the AI's LocomotorSet verbatim
/// (`AIUpdateInterface::chooseLocomotorSetExplicit`, AIUpdate.cpp:819-833)
/// and picks the active member by terrain surface later
/// (`chooseGoodLocomotorFromCurrentSet`, AIUpdate.cpp:828-853, through
/// `LocomotorSet::findLocomotor`, Locomotor.cpp:2773-2782), so members may
/// differ in behavior (retail Combat Bike SET_SLUGGISH: 90 ground / 60 cliff).
pub(crate) fn resolve_complete_host_locomotor_set(
    locomotor_names: &[String],
    store: Option<&LocomotorStore>,
) -> Option<HostCompleteLocomotorSet> {
    let first_name = locomotor_names.first()?.trim();
    if first_name.is_empty() || first_name.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut canonical_names = Vec::with_capacity(locomotor_names.len());
    let mut surfaces = 0u32;
    for raw_name in locomotor_names {
        let name = raw_name.trim();
        if name.is_empty()
            || name.eq_ignore_ascii_case("none")
            || canonical_names
                .iter()
                .any(|prior: &String| prior.eq_ignore_ascii_case(name))
        {
            return None;
        }
        let binding = resolve_host_locomotor_binding_in(store, name)?;
        if binding.locomotor_surfaces == 0 || (surfaces & binding.locomotor_surfaces) != 0 {
            return None;
        }
        surfaces |= binding.locomotor_surfaces;
        canonical_names.push(name.to_string());
    }
    Some(HostCompleteLocomotorSet {
        representative_name: first_name.to_string(),
        locomotor_names: canonical_names,
        locomotor_surfaces: surfaces,
    })
}

/// C++ `AIUpdateInterface::chooseGoodLocomotorFromCurrentSet`
/// (AIUpdate.cpp:828-853): the first set member whose surfaces intersect the
/// position surface mask; when none intersects, the GROUND member
/// (AIUpdate.cpp:849-852); otherwise the first authored member.
pub(crate) fn choose_host_locomotor_set_member_for_surfaces(
    locomotor_names: &[String],
    acceptable: u32,
    store: Option<&LocomotorStore>,
) -> Option<(String, LocomotorDefinition)> {
    let mut candidates = [
        choose_best_locomotor_name_for_surfaces_in(locomotor_names, acceptable, store),
        choose_best_locomotor_name_for_surfaces_in(
            locomotor_names,
            crate::game_logic::object::LOCO_SURFACE_GROUND,
            store,
        ),
        locomotor_names.first().map(|name| name.trim().to_string()),
    ];
    for name in candidates.iter_mut().flatten() {
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            continue;
        }
        if let Some(binding) = resolve_host_locomotor_binding_in(store, name) {
            return Some((std::mem::take(name), binding));
        }
    }
    None
}

/// C++ `Pathfinder::validLocomotorSurfacesForCellType` (AIPathfind.cpp:4734-4757).
pub fn valid_locomotor_surfaces_for_cell_type(
    ty: generals_sim::pathfinding::PathfindCellType,
) -> u32 {
    use crate::game_logic::object::{
        LOCO_SURFACE_AIR, LOCO_SURFACE_CLIFF, LOCO_SURFACE_GROUND, LOCO_SURFACE_RUBBLE,
        LOCO_SURFACE_WATER,
    };
    use generals_sim::pathfinding::PathfindCellType;
    match ty {
        PathfindCellType::Obstacle
        | PathfindCellType::Impassable
        | PathfindCellType::BridgeImpassable => LOCO_SURFACE_AIR,
        PathfindCellType::Clear => LOCO_SURFACE_GROUND | LOCO_SURFACE_AIR,
        PathfindCellType::Water => LOCO_SURFACE_WATER | LOCO_SURFACE_AIR,
        PathfindCellType::Rubble => LOCO_SURFACE_RUBBLE | LOCO_SURFACE_AIR,
        PathfindCellType::Cliff => LOCO_SURFACE_CLIFF | LOCO_SURFACE_AIR,
    }
}

pub(crate) fn choose_best_locomotor_name_for_surfaces_in(
    locomotor_names: &[String],
    acceptable: u32,
    store: Option<&LocomotorStore>,
) -> Option<String> {
    for raw in locomotor_names {
        let name = raw.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            continue;
        }
        let Some(binding) = resolve_host_locomotor_binding_in(store, name) else {
            continue;
        };
        if (binding.locomotor_surfaces & acceptable) != 0 {
            return Some(name.to_string());
        }
    }
    None
}

/// Convert a Common LocomotorTemplate (per-frame) into host Movement units (per-sec).
///
/// C++ Locomotor.ini: Speed is dist/sec, stored as Speed/30 dist/frame.
/// Host `Movement.max_speed` is dist/sec (used with dt seconds).
pub fn movement_from_store(store: &LocomotorStore, name: &str) -> Option<LocomotorMovementRates> {
    let t = store.find_template(name)?;
    if !t.max_speed.is_finite() || t.max_speed < 0.0 {
        return None;
    }
    Some(movement_rates(t))
}

/// Apply every live Object field this binding owns, including damaged
/// speed/accel, INI Braking, and unique legs-wander phase
/// (C++ Locomotor.cpp:647-649). Single-member set shorthand for
/// [`apply_host_locomotor_facts`] + [`seed_locomotor_set_wander_phase`].
pub fn apply_host_locomotor_binding(
    object: &mut crate::game_logic::object::Object,
    binding: &LocomotorDefinition,
) {
    apply_host_locomotor_facts(object, binding);
    seed_locomotor_set_wander_phase(object, 1, Some((0, binding.wander_length_factor)));
    object.set_locomotor_physics_options();
}

/// Apply every non-random live Object field this binding owns (everything
/// except the wander-phase stream draws).
pub fn apply_host_locomotor_facts(
    object: &mut crate::game_logic::object::Object,
    binding: &LocomotorDefinition,
) {
    apply_host_locomotor_template_facts(object, binding);
    object.movement.max_speed = binding.movement.max_speed;
    object.movement.max_speed_damaged = binding.max_speed_damaged;
    object.movement.acceleration = binding.movement.acceleration;
    object.movement.acceleration_damaged = binding.acceleration_damaged;
    object.movement.turn_rate = binding.movement.turn_rate;
    object.movement.turn_rate_damaged = binding.turn_rate_damaged;
    object.motion.locomotor.braking = binding.braking;
    object.motion.locomotor.max_lift = DEFAULT_HOST_LIFT_CAP;
    object.motion.locomotor.loco_preferred_height = binding.preferred_height;
    object.motion.locomotor.loco_preferred_height_damping = binding.preferred_height_damping;
    if object.motion.navigation.close_enough_dist.is_none() {
        object.motion.navigation.close_enough_dist = Some(binding.close_enough_dist);
    }
    object.motion.navigation.close_enough_dist_3d = binding.close_enough_dist_3d;
    object.set_locomotor_physics_options();
}

/// C++ `AIUpdateInterface::chooseLocomotorSetExplicit` construction-order
/// wander seeding (AIUpdate.cpp:813-827 → Locomotor.cpp:647-649): every
/// template in the chosen set constructs its Locomotor — three shared-stream
/// draws (real angle offset, real increment draw, int increasing flag) — in
/// declaration order, and only then is the active member picked. `active` is
/// the `(member_index, wander_length_factor)` of the active binding; its
/// draws land at its position in the member order. Pass `None` when no
/// member was activated: the draws are still consumed.
pub fn seed_locomotor_set_wander_phase(
    object: &mut crate::game_logic::object::Object,
    member_count: usize,
    active: Option<(usize, f32)>,
) {
    use game_engine::common::random_value::{
        get_game_logic_random_value, get_game_logic_random_value_real,
    };
    let pi = std::f32::consts::PI;
    let mut active_draws = None;
    for index in 0..member_count.max(1) {
        let angle = get_game_logic_random_value_real(-pi / 6.0, pi / 6.0);
        let increment_draw = get_game_logic_random_value_real(0.8, 1.2);
        let increasing = get_game_logic_random_value(0, 1) != 0;
        if active.is_some_and(|(active_index, _)| active_index == index) {
            active_draws = Some((angle, increment_draw, increasing));
        }
    }
    if let (Some((angle, increment_draw, increasing)), Some((_, wander_length_factor))) =
        (active_draws, active)
    {
        let wander_len = if wander_length_factor.abs() < 1.0e-6 {
            1.0
        } else {
            wander_length_factor
        };
        object.motion.locomotor.wander_angle_offset = angle;
        object.motion.locomotor.wander_offset_increment = (pi / 40.0) * (increment_draw / wander_len);
        object.motion.locomotor.wander_offset_increasing = increasing;
    }
}

#[cfg(test)]
fn same_host_locomotor_behavior(left: &LocomotorDefinition, right: &LocomotorDefinition) -> bool {
    left.movement == right.movement
        && left.visual_physics == right.visual_physics
        && left.max_speed_damaged == right.max_speed_damaged
        && left.acceleration_damaged == right.acceleration_damaged
        && left.turn_rate_damaged == right.turn_rate_damaged
        && left.braking == right.braking
        && left.min_speed == right.min_speed
        && left.min_turn_speed == right.min_turn_speed
        && left.behavior_z == right.behavior_z
        && left.appearance == right.appearance
        && left.extra_2d_friction == right.extra_2d_friction
        && left.apply_2d_friction_when_airborne == right.apply_2d_friction_when_airborne
        && left.allow_motive_force_while_airborne == right.allow_motive_force_while_airborne
        && left.locomotor_works_when_dead == right.locomotor_works_when_dead
        && left.airborne_targeting_height == right.airborne_targeting_height
        && left.can_move_backward == right.can_move_backward
        && left.downhill_only == right.downhill_only
        && left.max_lift == right.max_lift
        && left.max_lift_damaged == right.max_lift_damaged
        && left.speed_limit_z == right.speed_limit_z
        && left.preferred_height == right.preferred_height
        && left.preferred_height_damping == right.preferred_height_damping
        && left.circling_radius == right.circling_radius
        && left.max_thrust_angle == right.max_thrust_angle
        && left.turn_pivot_offset == right.turn_pivot_offset
        && left.wander_width_factor == right.wander_width_factor
        && left.wander_length_factor == right.wander_length_factor
        && left.wander_about_point_radius == right.wander_about_point_radius
        && left.stick_to_ground == right.stick_to_ground
        && left.close_enough_dist == right.close_enough_dist
        && left.close_enough_dist_3d == right.close_enough_dist_3d
        && left.ultra_accurate_slide_factor == right.ultra_accurate_slide_factor
}

fn try_load_locomotor_ini_from_disk(store: &mut LocomotorStore) -> usize {
    let mut total = 0usize;
    for path in crate::assets::archive::loose_bootstrap_ini_paths(
        "Locomotor.ini",
        &["Data/INI", "Data/INI/Default", "INIZH/Data/INI"],
    ) {
        if !path.is_file() {
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(content) => match store.apply_source(&content) {
                Ok(n) if n > 0 => {
                    log::info!(
                        "Host LocomotorStore: loaded {} locomotor templates from {}",
                        n,
                        path.display()
                    );
                    total += n;
                    // One full Locomotor.ini is enough; further copies are overrides.
                    break;
                }
                Ok(_) => {}
                Err(e) => {
                    log::debug!(
                        "Host LocomotorStore: parse failed for {}: {e}",
                        path.display()
                    );
                }
            },
            Err(e) => {
                log::debug!("Host LocomotorStore: cannot read {}: {e}", path.display());
            }
        }
    }
    total
}

/// Seed minimal retail-ish stats for host golden units when INI is unavailable.
///
/// Values match retail Locomotor.ini Speed / Acceleration / TurnRate (dist/sec).
/// Uses [`HOST_LOCOMOTOR_SEED_TABLE`] (golden + common deepen).
fn seed_known_host_locomotors(store: &mut LocomotorStore) -> usize {
    let mut added = 0usize;
    for &(name, speed, accel, turn_deg) in HOST_LOCOMOTOR_SEED_TABLE {
        if store.find_template(name).is_some() {
            continue;
        }
        let mut props = HashMap::new();
        props.insert("Speed".to_string(), format!("{}", speed));
        props.insert("Acceleration".to_string(), format!("{}", accel));
        props.insert("TurnRate".to_string(), format!("{}", turn_deg));
        // Air residual locomotors; others GROUND (host seed surfaces residual only).
        let surfaces = if name == RAPTOR_JET_LOCOMOTOR
            || name == COMANCHE_LOCOMOTOR
            || name == MIG_LOCOMOTOR
            || name == HELIX_LOCOMOTOR
            || name == CHINOOK_LOCOMOTOR
            || name == A10_THUNDERBOLT_LOCOMOTOR
            || name == B52_LOCOMOTOR
            || name == SPY_DRONE_LOCOMOTOR
        {
            "AIR"
        } else {
            "GROUND"
        };
        props.insert("Surfaces".to_string(), surfaces.to_string());
        if matches!(
            name,
            BASIC_HUMAN_LOCOMOTOR
                | REDGUARD_LOCOMOTOR
                | COLONEL_BURTON_GROUND_LOCOMOTOR
                | JARMEN_KELL_LOCOMOTOR
                | BLACK_LOTUS_LOCOMOTOR
                | SABOTEUR_GROUND_LOCOMOTOR
                | MISSILE_DEFENDER_LOCOMOTOR
        ) {
            // Retail infantry locos: TWO_LEGS + wander weave + SpeedDamaged ~half.
            props.insert("Appearance".to_string(), "TWO_LEGS".to_string());
            props.insert("WanderWidthFactor".to_string(), "1.0".to_string());
            props.insert("WanderLengthFactor".to_string(), "1.0".to_string());
            props.insert("SpeedDamaged".to_string(), format!("{}", speed * 0.5));
            props.insert(
                "AccelerationDamaged".to_string(),
                format!("{}", accel * 0.5),
            );
        }
        if name == CHINOOK_LOCOMOTOR || name == HELIX_LOCOMOTOR {
            // Retail ChinookLocomotor / HelixLocomotor: HOVER + 100 msec slide.
            props.insert("Appearance".to_string(), "HOVER".to_string());
            props.insert("SlideIntoPlaceTime".to_string(), "100".to_string());
        }

        match parse_locomotor_template_definition(name, &props) {
            Ok(template) => match store.add_template(template) {
                Ok(()) => {
                    log::debug!("Host LocomotorStore: seeded locomotor {}", name);
                    added += 1;
                }
                Err(e) => {
                    log::warn!("Host LocomotorStore: failed to add {}: {e}", name);
                }
            },
            Err(e) => {
                log::warn!("Host LocomotorStore: failed to seed {}: {e}", name);
            }
        }
    }
    if added > 0 {
        log::info!(
            "Host LocomotorStore: seeded {} known golden-unit locomotors (INI data unavailable or incomplete)",
            added
        );
    }
    added
}

/// C++ ChinookLocomotor / HelixLocomotor `SlideIntoPlaceTime = 100` (msec).
/// Common stores raw msec; leftover `parse_duration_real` → 3 frames.
fn ensure_chinook_helix_slide_into_place(store: &mut LocomotorStore) -> usize {
    const RETAIL_SLIDE_MSEC: f32 = 100.0;
    let mut patched = 0usize;
    for name in [CHINOOK_LOCOMOTOR, HELIX_LOCOMOTOR] {
        if !store.find_template(name).is_some() {
            let (speed, accel, turn) = match name {
                CHINOOK_LOCOMOTOR => (150.0, 60.0, 180.0),
                _ => (75.0, 60.0, 180.0),
            };
            let mut props = HashMap::new();
            props.insert("Speed".to_string(), format!("{}", speed));
            props.insert("Acceleration".to_string(), format!("{}", accel));
            props.insert("TurnRate".to_string(), format!("{}", turn));
            props.insert("Surfaces".to_string(), "AIR".to_string());
            props.insert("Appearance".to_string(), "HOVER".to_string());
            props.insert(
                "SlideIntoPlaceTime".to_string(),
                format!("{}", RETAIL_SLIDE_MSEC),
            );
            match parse_locomotor_template_definition(name, &props) {
                Ok(template) => match store.add_template(template) {
                    Ok(()) => patched += 1,
                    Err(e) => log::warn!(
                        "Host LocomotorStore: cannot seed {name} SlideIntoPlaceTime: {e}"
                    ),
                },
                Err(e) => {
                    log::warn!("Host LocomotorStore: cannot parse {name} SlideIntoPlaceTime: {e}")
                }
            }
            continue;
        }
        if let Some(template) = store.find_template_mut(name) {
            let mut changed = false;
            if template.ultra_accurate_slide_into_place_factor <= 0.0 {
                template.ultra_accurate_slide_into_place_factor = RETAIL_SLIDE_MSEC;
                changed = true;
            }
            if template.appearance == SourceLocomotorAppearance::Other {
                template.appearance = SourceLocomotorAppearance::Hover;
                changed = true;
            }
            if changed {
                patched += 1;
            }
        }
    }
    patched
}

fn seed_exact_nuclear_cannon_shell_locomotor(store: &mut LocomotorStore) -> usize {
    const NAME: &str = "NuclearCannonShellLocomotor";
    if store.find_template(NAME).is_some() {
        return 0;
    }
    let props = HashMap::from([
        ("Surfaces".to_string(), "AIR".to_string()),
        ("Speed".to_string(), "300".to_string()),
        ("MinSpeed".to_string(), "120".to_string()),
        ("Acceleration".to_string(), "2160".to_string()),
        ("Braking".to_string(), "0".to_string()),
        ("TurnRate".to_string(), "225".to_string()),
        ("MaxThrustAngle".to_string(), "20".to_string()),
        ("AllowAirborneMotiveForce".to_string(), "Yes".to_string()),
        ("Appearance".to_string(), "THRUST".to_string()),
        ("GroupMovementPriority".to_string(), "MOVES_BACK".to_string()),
    ]);
    match parse_locomotor_template_definition(NAME, &props) {
        Ok(template) => match store.add_template(template) {
            Ok(()) => 1,
            Err(error) => {
                log::warn!("Host LocomotorStore: failed to add {NAME}: {error}");
                0
            }
        },
        Err(error) => {
            log::warn!("Host LocomotorStore: failed to seed {NAME}: {error}");
            0
        }
    }
}

fn seed_exact_combat_bike_normal_locomotors(store: &mut LocomotorStore) -> usize {
    let mut added = 0usize;
    for (name, surfaces) in [
        (COMBAT_BIKE_GROUND_LOCOMOTOR, "GROUND RUBBLE"),
        (COMBAT_BIKE_CLIFF_LOCOMOTOR, "CLIFF"),
    ] {
        if store.find_template(name).is_some() {
            continue;
        }
        let mut props = HashMap::new();
        props.insert("Surfaces".to_string(), surfaces.to_string());
        props.insert("Speed".to_string(), "120".to_string());
        props.insert("SpeedDamaged".to_string(), "90".to_string());
        props.insert("TurnRate".to_string(), "120".to_string());
        props.insert("TurnRateDamaged".to_string(), "120".to_string());
        props.insert("Acceleration".to_string(), "90".to_string());
        props.insert("AccelerationDamaged".to_string(), "80".to_string());
        props.insert("Braking".to_string(), "60".to_string());
        props.insert("MinTurnSpeed".to_string(), "20".to_string());
        props.insert("TurnPivotOffset".to_string(), "-0.60".to_string());
        props.insert("ZAxisBehavior".to_string(), "NO_Z_MOTIVE_FORCE".to_string());
        props.insert("Appearance".to_string(), "MOTORCYCLE".to_string());
        props.insert("UniformAxialDamping".to_string(), "0.9".to_string());
        props.insert("CanMoveBackwards".to_string(), "No".to_string());
        props.insert("HasSuspension".to_string(), "Yes".to_string());
        match parse_locomotor_template_definition(name, &props) {
            Ok(template) => match store.add_template(template) {
                Ok(()) => added += 1,
                Err(error) => log::warn!(
                    "Host LocomotorStore: cannot seed Combat Bike locomotor {name}: {error}"
                ),
            },
            Err(error) => log::warn!(
                "Host LocomotorStore: cannot parse Combat Bike locomotor {name}: {error}"
            ),
        }
    }
    added
}

fn seed_exact_human_cliff_locomotor(store: &mut LocomotorStore) -> usize {
    if store.find_template(HUMAN_CLIFF_LOCOMOTOR).is_some() {
        return 0;
    }
    let mut props = HashMap::new();
    props.insert("Surfaces".to_string(), "CLIFF".to_string());
    props.insert("Speed".to_string(), "30".to_string());
    props.insert("SpeedDamaged".to_string(), "20".to_string());
    props.insert("TurnRate".to_string(), "500".to_string());
    props.insert("TurnRateDamaged".to_string(), "500".to_string());
    props.insert("Acceleration".to_string(), "100".to_string());
    props.insert("AccelerationDamaged".to_string(), "80".to_string());
    props.insert("Braking".to_string(), "50".to_string());
    props.insert("ZAxisBehavior".to_string(), "NO_Z_MOTIVE_FORCE".to_string());
    props.insert("Appearance".to_string(), "CLIMBER".to_string());
    match parse_locomotor_template_definition(HUMAN_CLIFF_LOCOMOTOR, &props) {
        Ok(template) => match store.add_template(template) {
            Ok(()) => 1,
            Err(error) => {
                log::warn!("Host LocomotorStore: cannot seed {HUMAN_CLIFF_LOCOMOTOR}: {error}");
                0
            }
        },
        Err(error) => {
            log::warn!("Host LocomotorStore: cannot parse {HUMAN_CLIFF_LOCOMOTOR}: {error}");
            0
        }
    }
}

fn seed_exact_combat_bike_sluggish_locomotors(store: &mut LocomotorStore) -> usize {
    let mut added = 0usize;
    // Retail INIZH Locomotor.ini values.  SET_SLUGGISH is heterogeneous:
    // ground ";25% slower" Speed 90 vs cliff Speed 60.
    for (name, surfaces, speed, speed_damaged, accel, accel_damaged) in [
        (
            COMBAT_BIKE_TERRORIST_GROUND_LOCOMOTOR,
            "GROUND RUBBLE",
            "90",
            "68",
            "68",
            "60",
        ),
        (
            COMBAT_BIKE_TERRORIST_CLIFF_LOCOMOTOR,
            "CLIFF",
            "60",
            "45",
            "50",
            "40",
        ),
    ] {
        if store.find_template(name).is_some() {
            continue;
        }
        let mut props = HashMap::new();
        props.insert("Surfaces".to_string(), surfaces.to_string());
        props.insert("Speed".to_string(), speed.to_string());
        props.insert("SpeedDamaged".to_string(), speed_damaged.to_string());
        props.insert("TurnRate".to_string(), "120".to_string());
        props.insert("TurnRateDamaged".to_string(), "120".to_string());
        props.insert("Acceleration".to_string(), accel.to_string());
        props.insert("AccelerationDamaged".to_string(), accel_damaged.to_string());
        props.insert("Braking".to_string(), "60".to_string());
        props.insert("MinTurnSpeed".to_string(), "20".to_string());
        props.insert("TurnPivotOffset".to_string(), "-0.60".to_string());
        props.insert("ZAxisBehavior".to_string(), "NO_Z_MOTIVE_FORCE".to_string());
        props.insert("Appearance".to_string(), "MOTORCYCLE".to_string());
        props.insert("UniformAxialDamping".to_string(), "0.9".to_string());
        props.insert("CanMoveBackwards".to_string(), "No".to_string());
        props.insert("HasSuspension".to_string(), "Yes".to_string());
        match parse_locomotor_template_definition(name, &props) {
            Ok(template) => match store.add_template(template) {
                Ok(()) => added += 1,
                Err(error) => log::warn!(
                    "Host LocomotorStore: cannot seed sluggish Combat Bike locomotor {name}: {error}"
                ),
            },
            Err(error) => log::warn!(
                "Host LocomotorStore: cannot parse sluggish Combat Bike locomotor {name}: {error}"
            ),
        }
    }
    added
}

fn seed_exact_aircraft_set_switch_locomotors(store: &mut LocomotorStore) -> usize {
    let mut added = 0usize;
    for (name, surfaces, appearance, speed, accel, turn, braking) in [
        (
            AIRPLANE_TAXIING_LOCOMOTOR,
            "GROUND",
            "TREADS",
            "50",
            "100",
            "180",
            Some("999999"),
        ),
        (
            HELICOPTER_TAXIING_LOCOMOTOR,
            "GROUND",
            "TREADS",
            "30",
            "30",
            "90",
            Some("50"),
        ),
    ] {
        if store.find_template(name).is_some() {
            continue;
        }
        let mut props = HashMap::new();
        props.insert("Surfaces".to_string(), surfaces.to_string());
        props.insert("Appearance".to_string(), appearance.to_string());
        props.insert("Speed".to_string(), speed.to_string());
        props.insert("SpeedDamaged".to_string(), speed.to_string());
        props.insert("Acceleration".to_string(), accel.to_string());
        props.insert("AccelerationDamaged".to_string(), accel.to_string());
        props.insert("TurnRate".to_string(), turn.to_string());
        props.insert("TurnRateDamaged".to_string(), turn.to_string());
        if let Some(brake) = braking {
            props.insert("Braking".to_string(), brake.to_string());
        }
        if name == HELICOPTER_TAXIING_LOCOMOTOR {
            props.insert("AccelerationDamaged".to_string(), "8".to_string());
            props.insert("TurnRateDamaged".to_string(), "60".to_string());
        }
        if surfaces == "GROUND" {
            props.insert("MinTurnSpeed".to_string(), "0".to_string());
            props.insert("MinSpeed".to_string(), "0".to_string());
            props.insert("ZAxisBehavior".to_string(), "NO_Z_MOTIVE_FORCE".to_string());
        }
        if surfaces == "AIR" {
            props.insert("AllowAirborneMotiveForce".to_string(), "Yes".to_string());
        }
        match parse_locomotor_template_definition(name, &props) {
            Ok(template) => match store.add_template(template) {
                Ok(()) => added += 1,
                Err(error) => log::warn!(
                    "Host LocomotorStore: cannot seed aircraft set locomotor {name}: {error}"
                ),
            },
            Err(error) => log::warn!(
                "Host LocomotorStore: cannot parse aircraft set locomotor {name}: {error}"
            ),
        }
    }
    added + seed_aurora_flight_locomotors(store)
}

/// Authored Aurora flight definitions share their physical/presentation fields.
/// Source: retail Locomotor.ini AuroraJet{Sluggish,Supersonic}Locomotor.
fn seed_aurora_flight_locomotors(store: &mut LocomotorStore) -> usize {
    let mut added = 0;
    for (
        name,
        speed,
        damaged_speed,
        minimum,
        turn,
        damaged_turn,
        accel,
        damaged_accel,
        braking,
        minimum_turn,
    ) in [
        (
            AURORA_NORMAL_LOCOMOTOR,
            "180",
            "120",
            "60",
            "180",
            "90",
            "180",
            "120",
            "10",
            "120",
        ),
        (
            AURORA_SLUGGISH_LOCOMOTOR,
            "150",
            "100",
            "100",
            "90",
            "60",
            "90",
            "60",
            "90",
            "60",
        ),
        (
            AURORA_SUPERSONIC_LOCOMOTOR,
            "480",
            "240",
            "60",
            "180",
            "90",
            "480",
            "240",
            "10",
            "180",
        ),
    ] {
        if store.find_template(name).is_some() {
            continue;
        }
        let props: HashMap<String, String> = [
            ("Surfaces", "AIR"),
            ("Speed", speed),
            ("SpeedDamaged", damaged_speed),
            ("MinSpeed", minimum),
            ("TurnRate", turn),
            ("TurnRateDamaged", damaged_turn),
            ("Acceleration", accel),
            ("AccelerationDamaged", damaged_accel),
            ("Lift", "120"),
            ("LiftDamaged", "80"),
            ("Braking", braking),
            ("MinTurnSpeed", minimum_turn),
            ("PreferredHeight", "100"),
            ("AllowAirborneMotiveForce", "Yes"),
            ("ZAxisBehavior", "SURFACE_RELATIVE_HEIGHT"),
            ("CirclingRadius", "100"),
            ("Appearance", "WINGS"),
            ("PitchInDirectionOfZVelFactor", "1.0"),
            ("PitchStiffness", "0.5"),
            ("RollStiffness", "0.4"),
            ("PitchDamping", "0.9"),
            ("RollDamping", "0.8"),
            ("ForwardVelocityPitchFactor", "0"),
            ("LateralVelocityRollFactor", "0.2"),
            ("Apply2DFrictionWhenAirborne", "Yes"),
            ("AirborneTargetingHeight", "30"),
            ("LocomotorWorksWhenDead", "Yes"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
        match parse_locomotor_template_definition(name, &props) {
            Ok(template) => match store.add_template(template) {
                Ok(()) => added += 1,
                Err(error) => log::warn!("Cannot seed Aurora locomotor {name}: {error}"),
            },
            Err(error) => log::warn!("Cannot parse Aurora locomotor {name}: {error}"),
        }
    }
    added
}

fn seed_exact_spy_drone_locomotor(store: &mut LocomotorStore) -> usize {
    if store.find_template(SPY_DRONE_LOCOMOTOR).is_some() {
        return 0;
    }
    let mut props = HashMap::new();
    props.insert("Surfaces".to_string(), "AIR".to_string());
    props.insert("Appearance".to_string(), "HOVER".to_string());
    props.insert("Speed".to_string(), "75".to_string());
    props.insert("SpeedDamaged".to_string(), "75".to_string());
    props.insert("Acceleration".to_string(), "100".to_string());
    props.insert("AccelerationDamaged".to_string(), "100".to_string());
    props.insert("TurnRate".to_string(), "180".to_string());
    props.insert("TurnRateDamaged".to_string(), "180".to_string());
    props.insert("MinSpeed".to_string(), "0".to_string());
    props.insert("Braking".to_string(), "50".to_string());
    props.insert("PreferredHeight".to_string(), "40".to_string());
    props.insert("PreferredHeightDamping".to_string(), "0.8".to_string());
    props.insert(
        "ZAxisBehavior".to_string(),
        "SURFACE_RELATIVE_HEIGHT".to_string(),
    );
    props.insert("AllowAirborneMotiveForce".to_string(), "Yes".to_string());
    props.insert("StickToGround".to_string(), "No".to_string());
    match parse_locomotor_template_definition(SPY_DRONE_LOCOMOTOR, &props) {
        Ok(template) => match store.add_template(template) {
            Ok(()) => 1,
            Err(error) => {
                log::warn!("Host LocomotorStore: cannot seed SpyDroneLocomotor: {error}");
                0
            }
        },
        Err(error) => {
            log::warn!("Host LocomotorStore: cannot parse SpyDroneLocomotor: {error}");
            0
        }
    }
}

#[cfg(test)]
mod tests;

mod template_facts;
pub(crate) use template_facts::apply_host_locomotor_template_facts;

#[cfg(test)]
mod mixed_source_rate_admission_tests;

#[cfg(test)]

#[cfg(test)]
mod aircraft_taxi_seed_retail_tests;

#[cfg(test)]
mod source_zero_speed_admission_tests;
