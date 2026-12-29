//! Behavior suite extracted from `combat_particles_and_economy`.
use super::*;

mod supply_spawn_and_warehouses;
mod supply_deposits_and_docking;
mod supply_selection_and_queues;
mod anthrax_and_cash_theft;
mod sensor_special_powers;
#[path = "supply_and_superweapons/firewall_special_power.rs"]
mod firewall_special_power;
mod angry_mob_and_upgrades;

const SUPPLY_SPAWN_EXIT: &str = "Behavior = SupplyCenterProductionExitUpdate ExitTag\n UnitCreatePoint = X:12 Y:-8 Z:0\n NaturalRallyPoint = X:24 Y:0 Z:0\n End\n";

/// A finite warehouse authored in the same content as the supply center
/// (SupplyWarehouseDockUpdate StartingBoxes; ThingFactory loads every
/// definition before the first Object exists).
const FINITE_WAREHOUSE: &str = "Object FiniteWarehouse\n KindOf = SUPPLY_SOURCE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyWarehouseDockUpdate DockTag\n StartingBoxes = 100\n End\nEnd\n";

fn admit_supply_spawn_fixture(logic: &mut GameLogic, center: &str, child: &str, exit: bool) {
    admit_supply_spawn_fixture_with(logic, center, child, if exit { SUPPLY_SPAWN_EXIT } else { "" }, "");
}

fn admit_supply_spawn_fixture_with(
    logic: &mut GameLogic,
    center: &str,
    child: &str,
    exit_module: &str,
    other_objects: &str,
) {
    admit_supply_spawn_fixture_full(logic, center, child, exit_module, other_objects, "");
}

fn admit_supply_spawn_fixture_full(
    logic: &mut GameLogic,
    center: &str,
    child: &str,
    exit_module: &str,
    other_objects: &str,
    child_modules: &str,
) {
    logic.admit_object_ini_sources([(
        "SupplySpawnFixture.ini".into(),
        format!("Object {center}\n KindOf = STRUCTURE FS_SUPPLY_CENTER SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = SupplyCenterCreate CenterCreate\n End\n Behavior = SpawnBehavior SpawnTag\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = {child}\n End\n {exit_module}End\nObject {child}\n KindOf = VEHICLE HARVESTER SCORE SELECTABLE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n End\n {child_modules}End\n{other_objects}"),
    )]).expect("authored supply fixture");
}

fn advance_supply_spawns(logic: &mut GameLogic) {
    for _ in 0..32 {
        logic.timing.frame += 1;
        logic.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();
    }
}

/// Supply truck + center (+ optional warehouse) authored as INI content:
/// SupplyTruckAIUpdate, SupplyCenterDockUpdate and SupplyWarehouseDockUpdate
/// make these Objects a collector and docks; the center's dock ring is its
/// authored GeometryMajorRadius (C++ default geometry is a radius-1 sphere).
fn supply_deposit_fixture_ini(
    truck: &str,
    center: &str,
    center_health: u32,
    warehouse: Option<&str>,
) -> String {
    let mut ini = format!(
        "Object {truck}\n KindOf = HARVESTER\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = SupplyTruckAIUpdate TruckAI\n  MaxBoxes = 4\n  SupplyWarehouseScanDistance = 700\n  SupplyWarehouseActionDelay = 0\n  SupplyCenterActionDelay = 0\n End\nEnd\n\
         Object {center}\n KindOf = STRUCTURE\n Geometry = CYLINDER\n GeometryMajorRadius = 25.0\n GeometryMinorRadius = 25.0\n GeometryHeight = 20.0\n Body = ActiveBody BodyTag\n  MaxHealth = {center_health}\n  InitialHealth = {center_health}\n End\n Behavior = SupplyCenterDockUpdate DockTag\n End\nEnd\n"
    );
    if let Some(warehouse) = warehouse {
        ini.push_str(&format!(
            "Object {warehouse}\n KindOf = SUPPLY_SOURCE\n Body = ActiveBody BodyTag\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = SupplyWarehouseDockUpdate DockTag\n End\nEnd\n"
        ));
    }
    ini
}

/// Author the retail Object INI `SpecialPowerModule` on the shared TestTank
/// caster fixture.
///
/// C++ `SpecialPowerStore::canUseSpecialPower` (SpecialPower.cpp:300-336)
/// refuses any caster whose object lacks a `SpecialPowerModule` for the
/// power, and `SpecialPowerModule::triggerSpecialPower` →
/// `startPowerRecharge` (SpecialPowerModule.cpp:450-460 / 365-405) drops
/// readiness and restarts the ReloadTime countdown on execute.  Residual
/// cast tests must arm the module — with its retail ReloadTime — before
/// issuing the DoSpecialPower command so the live executor finds a real
/// caster and restarts its countdown like C++.
///
/// Retail ReloadTime: SpecialPowerRadarVanScan 30000ms (SpecialPower.ini:118043),
/// SpecialPowerSpySatellite 60000ms (:118018), SuperweaponCIAIntelligence
/// 300000ms (:118244).  Retail Dragon Tank FireWall is a FIRE_WEAPON
/// (CommandButton Command_ChinaDragonTankFireWall, SpecialPower.ini:3674) with
/// DragonTankFireWallWeapon DelayBetweenShots 40ms (Weapon.ini:131722); the
/// host residual models that as the module reload.
fn arm_test_tank_special_power(
    game_logic: &mut GameLogic,
    power: crate::command_system::SpecialPowerType,
    template: &str,
    reload_time_ms: u32,
) {
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    ensure_test_tank_template(game_logic);
    let Some(tpl) = game_logic.definitions.templates.get_mut("TestTank") else {
        return;
    };
    if tpl
        .powers.special_power_modules
        .iter()
        .any(|module| module.command_power.as_ref() == Some(&power))
    {
        return;
    }
    tpl.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: tpl.powers.special_power_modules.len() as u32,
        module_tag: Some(format!("ModuleTag_Test{:?}", power)),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: template.to_string(),
        special_power_template_id: 1,
        command_power: Some(power),
        reload_time_frames: reload_time_ms * 30 / 1000,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
}
