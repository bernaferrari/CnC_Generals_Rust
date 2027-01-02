//! Honesty / residual tests for the presentation snapshot.
//!
//! Split from the former monolithic `presentation_frame.rs` `mod tests`.

pub use super::*;
pub use crate::game_logic::{GameLogic, GameMode, KindOf, ObjectId, Player, Team, ThingTemplate};
pub use crate::skirmish_config::{apply_skirmish_config, golden_skirmish_config};
pub use glam::Vec3;

mod client_updates;
mod dual_tick_registry;
mod fow_own_team;
mod legacy_volley;
mod picking;
mod freeze_queries;
mod render_overlay;
mod runtime_heightmap;
mod shared_contract;
mod weapon_readiness;

mod shroud_ownership;

/// Retail CommandSet.ini slots (1-based) for the retail Objects these
/// presentation fixtures name. Each fixture authors the set into its world's
/// own catalog and names it from the template's `CommandSet` field
/// (ThingTemplate.cpp:132 m_commandSetString), as the retail Object INI does;
/// presentation never infers a set from a template name.
const RETAIL_COMMAND_SETS: &[(&str, &str, &[(usize, &str)])] = &[
    (
        "AmericaInfantryColonelBurton",
        "AmericaInfantryColonelBurtonCommandSet",
        &[(1, "Command_ColonelBurtonKnifeAttack"), (2, "Command_ColonelBurtonTimedDemoCharge"), (4, "Command_ColonelBurtonRemoteDemoCharge"), (6, "Command_ColonelBurtonDetonateCharges"), (11, "Command_AttackMove"), (13, "Command_Guard"), (14, "Command_Stop")],
    ),
    (
        "AmericaInfantryRanger",
        "AmericaInfantryRangerCommandSet",
        &[(1, "Command_AmericaRangerCaptureBuilding"), (2, "Command_AmericaRangerSwitchToMachineGun"), (4, "Command_AmericaRangerSwitchToFlagBangGrenades"), (11, "Command_AttackMove"), (13, "Command_Guard"), (14, "Command_Stop")],
    ),
    (
        "AmericaBarracks",
        "AmericaBarracksCommandSet",
        &[(1, "Command_ConstructAmericaInfantryRanger"), (7, "Command_UpgradeAmericaRangerFlashBangGrenade"), (8, "Command_UpgradeAmericaRangerCaptureBuilding"), (13, "Command_SetRallyPoint"), (14, "Command_Sell")],
    ),
    (
        "AmericaPowerPlant",
        "AmericaPowerPlantCommandSet",
        &[(1, "Command_UpgradeAmericaAdvancedControlRods"), (14, "Command_Sell")],
    ),
    (
        "AmericaVehicleChinook",
        "AmericaVehicleChinookCommandSet",
        &[(1, "Command_TransportExit"), (9, "Command_ChinookUnload"), (10, "Command_CombatDrop"), (14, "Command_Stop")],
    ),
    (
        "AmericaVehicleHumvee",
        "AmericaVehicleHumveeCommandSet",
        &[(4, "Command_TransportExit"), (9, "Command_Evacuate"), (11, "Command_AttackMove"), (13, "Command_Guard"), (14, "Command_Stop")],
    ),
    (
        "AmericaParticleCannonUplink",
        "AmericaParticleUplinkCannonCommandSet",
        &[(1, "Command_FireParticleUplinkCannon"), (14, "Command_Sell")],
    ),
    (
        "AmericaVehicleSentryDrone",
        "AmericaVehicleSentryDroneCommandSet",
        &[(11, "Command_AttackMove"), (13, "Command_Guard"), (14, "Command_Stop")],
    ),
];

fn author_retail_command_set(logic: &GameLogic, template: &mut ThingTemplate) {
    template.construction.command_set_name =
        author_command_slots(logic, &template.name, None).into();
}

/// Type a fixture button as CommandButton.ini does.
fn retail_button(button: &mut game_engine::common::ini::ini_command_button::CommandButton) {
    use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
    let targets = Options::NEED_TARGET_ENEMY_OBJECT;
    let (command, made, options) = match button.name.as_str() {
        "Command_AttackMove" => ("ATTACK_MOVE", "", Options::OK_FOR_MULTI_SELECT),
        "Command_Guard" => ("GUARD", "", Options::OK_FOR_MULTI_SELECT),
        "Command_Stop" => ("STOP", "", Options::OK_FOR_MULTI_SELECT),
        "Command_Sell" => ("SELL", "", Options::empty()),
        "Command_SetRallyPoint" => ("SET_RALLY_POINT", "", Options::NEED_TARGET_POS),
        "Command_TransportExit" => ("EXIT_CONTAINER", "", Options::empty()),
        "Command_Evacuate" | "Command_ChinookUnload" => ("EVACUATE", "", Options::empty()),
        "Command_CombatDrop" => ("COMBATDROP", "", Options::NEED_TARGET_POS),
        "Command_ConstructAmericaInfantryRanger" => {
            ("UNIT_BUILD", "AmericaInfantryRanger", Options::empty())
        }
        "Command_UpgradeAmericaRangerFlashBangGrenade" => {
            ("PLAYER_UPGRADE", "Upgrade_AmericaRangerFlashBangGrenade", Options::empty())
        }
        "Command_UpgradeAmericaRangerCaptureBuilding" => {
            ("PLAYER_UPGRADE", "Upgrade_InfantryCaptureBuilding", Options::empty())
        }
        "Command_UpgradeAmericaAdvancedControlRods" => {
            ("OBJECT_UPGRADE", "Upgrade_AmericaAdvancedControlRods", Options::empty())
        }
        "Command_AmericaRangerSwitchToMachineGun"
        | "Command_AmericaRangerSwitchToFlagBangGrenades" => ("SWITCH_WEAPON", "", Options::empty()),
        "Command_AmericaRangerCaptureBuilding" => {
            ("SPECIAL_POWER", "SpecialAbilityRangerCaptureBuilding", targets)
        }
        "Command_FireParticleUplinkCannon" => {
            ("SPECIAL_POWER", "SuperweaponParticleUplinkCannon", Options::NEED_TARGET_POS)
        }
        "Command_ColonelBurtonKnifeAttack" => ("FIRE_WEAPON", "", targets),
        "Command_ColonelBurtonTimedDemoCharge" => {
            ("SPECIAL_POWER", "SpecialAbilityColonelBurtonTimedCharges", targets)
        }
        "Command_ColonelBurtonRemoteDemoCharge" => {
            ("SPECIAL_POWER", "SpecialAbilityColonelBurtonRemoteCharges", targets)
        }
        "Command_ColonelBurtonDetonateCharges" => {
            ("SPECIAL_POWER", "SpecialAbilityColonelBurtonRemoteCharges", Options::empty())
        }
        other => panic!("{other} has no retail definition in this fixture"),
    };
    button.command = command.into();
    match command {
        "UNIT_BUILD" => button.object = made.into(),
        "PLAYER_UPGRADE" | "OBJECT_UPGRADE" => button.upgrade = made.into(),
        "SPECIAL_POWER" => button.special_power_template = Some(made.into()),
        _ => {}
    }
    button.options.ok_for_multi_select = options.contains(Options::OK_FOR_MULTI_SELECT);
    button.options_bits = options.bits();
}

/// A CommandSet references button definitions. Supply both sides of this
/// relationship so the fixture exercises the same catalog as a mounted game.
fn author_command_slots<'a>(
    logic: &GameLogic,
    template_name: &str,
    override_name: Option<&'a str>,
) -> &'a str {
    let (_, default_name, slots) = RETAIL_COMMAND_SETS
        .iter()
        .find(|(name, ..)| *name == template_name)
        .expect("retail CommandSet fixture for template");
    let name = override_name.unwrap_or(default_name);
    logic.edit_own_command_definitions_for_test(|buttons, manager| {
        let set = manager.new_command_set(name.into());
        for &(slot, command) in *slots {
            if buttons.find_command_button_resolved(command).is_none() {
                retail_button(buttons.new_command_button(command.into()));
            }
            set.set_button_at_position(slot - 1, command.into()).unwrap();
        }
    });
    name
}

/// Admit the same real Main objects used by presentation health-event controls.
fn admit_health_fixture_objects(logic: &mut GameLogic, count: u32) -> ObjectId {
    let mut template = ThingTemplate::new("PresentationHealthFixture");
    template.set_health(100.0);
    template.add_kind_of(KindOf::Infantry);
    logic
        .definitions.templates
        .insert("PresentationHealthFixture".into(), template);
    let mut target = ObjectId(0);
    for _ in 0..count {
        target = logic
            .create_object("PresentationHealthFixture", Team::USA, Vec3::ZERO)
            .expect("health fixture object");
    }
    assert_eq!(target.0, count);
    target
}
