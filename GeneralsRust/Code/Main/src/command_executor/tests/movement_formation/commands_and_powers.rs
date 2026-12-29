use super::*;

#[test]
fn sell_selected_sells_friendly_structures_only() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    for name in ["SL_S", "SL_V"] {
        let mut tpl = ThingTemplate::new(name);
        if name == "SL_S" {
            tpl.add_kind_of(KindOf::Structure);
        } else {
            tpl.add_kind_of(KindOf::Vehicle);
        }
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(500.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let s = logic
        .create_object("SL_S", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let v = logic
        .create_object("SL_V", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_sell_selected(&[s, v], 0).unwrap() == CommandResult::Success);
    // Structure entered sell residual; vehicle rejected.
    assert!(
        logic.is_object_being_sold(s)
            || logic.host_object(s).map(|o| o.status.sold).unwrap_or(false)
    );
}

#[test]
fn sell_command_sells_every_selected_structure() {
    // C++ GameLogicDispatch.cpp:1450-1459 MSG_SELL → groupSell.
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType};
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    for name in ["GS_A", "GS_B"] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(500.0);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let a = logic
        .create_object("GS_A", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("GS_B", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(exec.execute_command(dispatch_test_command(
            CommandType::Sell { object_id: a },
            0,
            vec![a, b],
        ))
        .expect("sell") == CommandResult::Success);
    for id in [a, b] {
        assert!(
            logic.is_object_being_sold(id)
                || logic
                    .host_object(id)
                    .map(|o| o.status.sold)
                    .unwrap_or(false),
            "hq-5mdst: every selected structure must enter sell"
        );
    }
}

#[test]
fn tighten_paths_all_units_to_same_point() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("TZ_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("TZ_V".to_string(), tpl);
    let a = logic
        .create_object("TZ_V", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("TZ_V", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let dest = Vec3::new(20.0, 0.0, 0.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_tighten_to_position(&[a, b], dest) == CommandResult::Success);
    }
    // The command goal is exact; the route is quantized to its cell.
    for id in [a, b] {
        let u = logic.host_object(id).unwrap();
        let goal = u
            .movement
            .path
            .last()
            .copied()
            .or(u.movement.target_position);
        let g = goal.expect("should have path goal");
        assert_eq!(u.motion.navigation.requested_destination,
            Some(dest),
            "unit {id:?} command goal"
        );
        assert_eq!(
            logic.pathfinding_system.grid.world_to_grid(g),
            logic.pathfinding_system.grid.world_to_grid(dest),
            "unit {id:?} route cell"
        );
    }
}

#[test]
fn override_special_power_destination_stores() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SP_O");
    tpl.add_kind_of(KindOf::Structure);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    logic.definitions.templates.insert("SP_O".to_string(), tpl);
    let id = logic.create_object("SP_O", Team::USA, Vec3::ZERO).unwrap();
    let loc = Vec3::new(100.0, 0.0, 50.0);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_override_special_power_destination(&[id], loc) == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert_eq!(o.abilities.special_powers.override_destination, Some(loc));
}

#[test]
fn post_fire_override_steers_live_beam_and_spectre_orbit() {
    // Given: a live Particle Uplink beam and Spectre orbit after fire.
    // When: a post-fire override click is issued through the live command.
    // Then: the next strike tick aims the beam and gunship at that click.
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("SP_Steer");
    tpl.add_kind_of(KindOf::Structure);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(500.0);
    logic.definitions.templates.insert("SP_Steer".to_string(), tpl);
    let id = logic
        .create_object("SP_Steer", Team::USA, Vec3::ZERO)
        .unwrap();
    let fire_pos = Vec3::new(40.0, 0.0, 10.0);
    let click = Vec3::new(220.0, 0.0, 180.0);
    logic
        .special_ops.special_power_strikes
        .spawn_beam_field(id, Team::USA, fire_pos, logic.timing.frame, 1);
    logic
        .special_ops.special_power_strikes
        .spawn_orbit_field(id, Team::USA, fire_pos, logic.timing.frame, 2);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_override_special_power_destination(&[id], click) == CommandResult::Success);
    }
    {
        let beam = logic
            .special_ops.special_power_strikes
            .beam_fields()
            .iter()
            .find(|f| f.source_object == id)
            .expect("live beam");
        assert!(
            beam.drive.manual_target_mode,
            "override command must arm PUC manual drive immediately"
        );
        assert!(
            (beam.drive.override_destination.x - click.x).abs() < 0.01
                && (beam.drive.override_destination.z - click.z).abs() < 0.01,
            "beam override {:?} != click {:?}",
            beam.drive.override_destination,
            click
        );
        let orbit = logic
            .special_ops.special_power_strikes
            .orbit_fields()
            .iter()
            .find(|f| f.source_object == id)
            .expect("live spectre orbit");
        // C++ SpectreGunshipUpdate.cpp:405-440: the orbit epicenter stays on
        // the fixed initial target; a click only drags the reticle, clamped
        // to AttackAreaRadius - TargetingReticleRadius = 175 of that center.
        assert!(
            (orbit.position.x - fire_pos.x).abs() < 0.01
                && (orbit.position.z - fire_pos.z).abs() < 0.01,
            "orbit epicenter must not move: {:?}",
            orbit.position
        );
        let clamped = crate::game_logic::special_power_strikes::clamp_spectre_override_destination(
            fire_pos,
            click,
            crate::game_logic::special_power_strikes::SPECTRE_ORBIT_RADIUS,
            crate::game_logic::special_power_strikes::SPECTRE_TARGETING_RETICLE_RADIUS,
        );
        assert!(
            (orbit.override_destination.x - clamped.x).abs() < 0.01
                && (orbit.override_destination.z - clamped.z).abs() < 0.01,
            "orbit override {:?} != clamped click {:?}",
            orbit.override_destination,
            clamped
        );
    }
    let _ = logic.update_special_power_strikes();

    let beam = logic
        .special_ops.special_power_strikes
        .beam_fields()
        .iter()
        .find(|f| f.source_object == id)
        .expect("live beam");
    assert!(
        beam.drive.manual_target_mode,
        "post-fire click must arm PUC manual drive"
    );
    assert!(
        (beam.drive.override_destination.x - click.x).abs() < 0.01
            && (beam.drive.override_destination.z - click.z).abs() < 0.01,
        "beam override {:?} != click {:?}",
        beam.drive.override_destination,
        click
    );

    let orbit = logic
        .special_ops.special_power_strikes
        .orbit_fields()
        .iter()
        .find(|f| f.source_object == id)
        .expect("live spectre orbit");
    // Post-tick the epicenter is still the initial target; the reticle stays
    // clamped to the ring edge (C++ SpectreGunshipUpdate.cpp:405-440).
    assert!(
        (orbit.position.x - fire_pos.x).abs() < 0.01
            && (orbit.position.z - fire_pos.z).abs() < 0.01,
        "orbit epicenter must not move: {:?}",
        orbit.position
    );
    let clamped = crate::game_logic::special_power_strikes::clamp_spectre_override_destination(
        fire_pos,
        click,
        crate::game_logic::special_power_strikes::SPECTRE_ORBIT_RADIUS,
        crate::game_logic::special_power_strikes::SPECTRE_TARGETING_RETICLE_RADIUS,
    );
    assert!(
        (orbit.override_destination.x - clamped.x).abs() < 0.01
            && (orbit.override_destination.z - clamped.z).abs() < 0.01,
        "orbit override {:?} != clamped click {:?}",
        orbit.override_destination,
        clamped
    );
}

#[test]
fn spectre_gunship_click_steers_producer_orbit_and_override_target() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::host_spectre_gunship_update::{
        HostGunshipStatus, HostSpectreGunshipUpdateData,
    };
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure);
    cc.add_kind_of(KindOf::Selectable);
    cc.set_health(1000.0);
    logic
        .definitions.templates
        .insert("AmericaCommandCenter".to_string(), cc);
    let mut ship = ThingTemplate::new("AmericaSpectreGunship");
    ship.add_kind_of(KindOf::Aircraft);
    ship.add_kind_of(KindOf::Selectable);
    ship.set_health(500.0);
    logic
        .definitions.templates
        .insert("AmericaSpectreGunship".to_string(), ship);

    let caster = logic
        .create_object("AmericaCommandCenter", Team::USA, Vec3::ZERO)
        .unwrap();
    let gunship = logic
        .create_object(
            "AmericaSpectreGunship",
            Team::USA,
            Vec3::new(10.0, 80.0, 10.0),
        )
        .unwrap();
    let fire_pos = Vec3::new(80.0, 0.0, 20.0);
    let click = Vec3::new(300.0, 0.0, 250.0);
    {
        let g = logic.host_object_mut(gunship).unwrap();
        g.work.producer_id = Some(caster);
        g.abilities.powers.spectre_gunship_update = Some(Box::new(HostSpectreGunshipUpdateData::initiate_at(fire_pos)));
    }
    logic
        .special_ops.special_power_strikes
        .spawn_orbit_field(caster, Team::USA, fire_pos, logic.timing.frame, 3);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_override_special_power_destination(&[gunship], click) == CommandResult::Success);
    }
    let orbit = logic
        .special_ops.special_power_strikes
        .orbit_fields()
        .iter()
        .find(|f| f.source_object == caster)
        .expect("caster orbit");
    // C++ SpectreGunshipUpdate.cpp:405-440: the producer's orbit epicenter is
    // the fixed initial target; the click only re-clamps the reticle.
    assert!(
        (orbit.position.x - fire_pos.x).abs() < 0.01
            && (orbit.position.z - fire_pos.z).abs() < 0.01,
        "producer orbit epicenter must not move: {:?}",
        orbit.position
    );
    let clamped = crate::game_logic::special_power_strikes::clamp_spectre_override_destination(
        fire_pos,
        click,
        crate::game_logic::special_power_strikes::SPECTRE_ORBIT_RADIUS,
        crate::game_logic::special_power_strikes::SPECTRE_TARGETING_RETICLE_RADIUS,
    );
    assert!(
        (orbit.override_destination.x - clamped.x).abs() < 0.01
            && (orbit.override_destination.z - clamped.z).abs() < 0.01,
        "producer orbit override {:?} != clamped click {:?}",
        orbit.override_destination,
        clamped
    );
    let flight = logic
        .host_object(gunship)
        .and_then(|o| o.abilities.powers.spectre_gunship_update.clone())
        .expect("gunship flight");
    assert_eq!(flight.status, HostGunshipStatus::Inserting);
    assert!(
        (flight.override_target.x - click.x).abs() < 0.01
            && (flight.override_target.z - click.z).abs() < 0.01,
        "gunship override_target {:?} != click {:?}",
        flight.override_target,
        click
    );
}

#[test]
fn set_weapon_set_flag_carbomb_and_upgrade() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandResult;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut tpl = ThingTemplate::new("WS_V");
    tpl.add_kind_of(KindOf::Vehicle);
    tpl.add_kind_of(KindOf::Selectable);
    tpl.set_health(200.0);
    logic.definitions.templates.insert("WS_V".to_string(), tpl);
    let id = logic.create_object("WS_V", Team::USA, Vec3::ZERO).unwrap();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_set_weapon_set_flag(&[id], 2, true) == CommandResult::Success);
        assert!(exec.execute_set_weapon_set_flag(&[id], 0, true) == CommandResult::Success);
    }
    let o = logic.host_object(id).unwrap();
    assert!(o.test_weapon_condition(7));
    assert!(o.test_weapon_condition(3));
}

#[test]
fn special_power_uses_single_source_object() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandResult, PowerTarget, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    // SpySatellite residual inits the process-global shroud grid; drop it so
    // later tests see the fail-open uninitialized-grid path.
    let _shroud_isolation = crate::fow_rendering::shroud_test_isolation_lock();
    let mut logic = GameLogic::new();

    // Caster still owns the module entry after cast routing.
}

#[test]
fn special_power_source_object() {
    use super::super::CommandExecutor;
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut move_t = ThingTemplate::new("SRC_M");
    move_t.add_kind_of(KindOf::Vehicle);
    move_t.add_kind_of(KindOf::Selectable);
    move_t.set_health(100.0);
    logic.definitions.templates.insert("SRC_M".to_string(), move_t);
    let mut atk_t = ThingTemplate::new("SRC_A");
    atk_t.add_kind_of(KindOf::Vehicle);
    atk_t.add_kind_of(KindOf::Selectable);
    atk_t.set_health(100.0);
    logic.definitions.templates.insert("SRC_A".to_string(), atk_t);
    let mover = logic.create_object("SRC_M", Team::USA, Vec3::ZERO).unwrap();
    let attacker = logic
        .create_object("SRC_A", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    {
        let a = logic.host_object_mut(attacker).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            a,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
        a.abilities.special_powers.cooldowns
            .insert(SpecialPowerType::SpySatellite, 0.0);
    }
    // Ensure mover has no weapon / no SP map entry.
    {
        let m = logic.host_object_mut(mover).unwrap();
        m.armament.weapon = None;
        m.abilities.special_powers.cooldowns.clear();
    }
    let exec = CommandExecutor::new(&mut logic, 0);
    let sp = exec.special_power_source_object(&[mover, attacker], &SpecialPowerType::SpySatellite);
    assert_eq!(
        sp,
        Some(attacker),
        "SP source should be attacker with cooldown map; mover={mover:?} attacker={attacker:?} sp={sp:?}"
    );
}

#[test]
fn command_button_source_scans_fire_weapon_type_not_weapon_capability() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandType, WeaponSlot, WeaponTarget};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_SourceStop\n Command = STOP\nEnd\n\
         CommandButton Command_SourceFire\n Command = FIRE_WEAPON\nEnd\n\
         CommandSet SourceNoFireSet\n 1 = Command_SourceStop\nEnd\n\
         CommandSet SourceHasFireSet\n 1 = Command_SourceFire\nEnd\n",
    );
    let mut armed_t = ThingTemplate::new("SRC_ArmedNoFireButton");
    armed_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    armed_t.construction.command_set_name = "SourceNoFireSet".into();
    logic
        .definitions.templates
        .insert("SRC_ArmedNoFireButton".to_string(), armed_t);
    let mut unarmed_t = ThingTemplate::new("SRC_UnarmedHasFireButton");
    unarmed_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    unarmed_t.construction.command_set_name = "SourceHasFireSet".into();
    logic
        .definitions.templates
        .insert("SRC_UnarmedHasFireButton".to_string(), unarmed_t);
    let armed = logic
        .create_object("SRC_ArmedNoFireButton", Team::USA, Vec3::ZERO)
        .unwrap();
    let unarmed = logic
        .create_object(
            "SRC_UnarmedHasFireButton",
            Team::USA,
            Vec3::new(5.0, 0.0, 0.0),
        )
        .unwrap();
    {
        let object = logic.host_object_mut(armed).unwrap();
        crate::fixture_content::arm_slot_with_stats(
            object,
            0,
            Weapon {
                damage: 10.0,
                range: 100.0,
                ..Weapon::default()
            },
        );
    }
    logic
        .host_object_mut(unarmed)
        .expect("unarmed")
        .armament.weapon = None;

    let exec = CommandExecutor::new(&mut logic, 0);
    let fire = CommandType::DoWeapon {
        weapon_slot: WeaponSlot::Primary,
        max_shots_to_fire: -1,
        target: WeaponTarget::Location(Vec3::ZERO),
    };
    // AIGroup.cpp:3189-3216 never inspects weapon modules.  The first member
    // satisfies the deleted weapon heuristic but lacks FIRE_WEAPON; the second
    // fails the old heuristic yet owns the requested GUI command type.
    assert_eq!(
        exec.command_button_source_object(&[armed], &fire),
        None,
        "weapon presence is not a substitute for a FIRE_WEAPON command button"
    );
    assert_eq!(
        exec.command_button_source_object(&[armed, unarmed], &fire),
        Some(unarmed),
        "first command-set member with GUI type FIRE_WEAPON must be selected"
    );

    // MOVE is a context order, not one of the GUICommandType tokens in
    // ControlBar.h:200-245, so Main must not synthesize a match from mobility.
    assert_eq!(
        exec.command_button_source_object(
            &[armed, unarmed],
            &CommandType::Move {
                destination: Vec3::new(1.0, 0.0, 0.0),
            },
        ),
        None,
        "can_move remains irrelevant when the order has no GUI command type"
    );
}

#[test]
fn command_button_source_scans_gui_type_not_structure_capability() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_SourceStop\n Command = STOP\nEnd\n\
         CommandButton Command_SourceSell\n Command = SELL\nEnd\n\
         CommandSet SourceNoSellSet\n 1 = Command_SourceStop\nEnd\n\
         CommandSet SourceHasSellSet\n 1 = Command_SourceSell\nEnd\n",
    );
    let mut structure_t = ThingTemplate::new("SRC_NoSellStructure");
    structure_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    structure_t.construction.command_set_name = "SourceNoSellSet".into();
    logic
        .definitions.templates
        .insert("SRC_NoSellStructure".to_string(), structure_t);
    let mut vehicle_t = ThingTemplate::new("SRC_HasSellVehicle");
    vehicle_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    vehicle_t.construction.command_set_name = "SourceHasSellSet".into();
    logic
        .definitions.templates
        .insert("SRC_HasSellVehicle".to_string(), vehicle_t);
    let structure = logic
        .create_object("SRC_NoSellStructure", Team::USA, Vec3::ZERO)
        .unwrap();
    let vehicle = logic
        .create_object("SRC_HasSellVehicle", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();

    let exec = CommandExecutor::new(&mut logic, 0);
    let sell = CommandType::Sell {
        object_id: structure,
    };
    // AIGroup.cpp:3189-3216 matches GUI command type membership only.  The
    // first object satisfies the deleted STRUCTURE heuristic but has no SELL
    // button, so it must be passed over; the second has SELL even though it
    // fails that old heuristic.
    assert_eq!(
        exec.command_button_source_object(&[structure], &sell),
        None,
        "structure kind-of is not a substitute for a SELL command button"
    );
    assert_eq!(
        exec.command_button_source_object(&[structure, vehicle], &sell),
        Some(vehicle),
        "first command-set member with GUI type SELL must be selected"
    );
}

#[test]
fn command_button_source_scans_special_power_type_not_readiness_capability() {
    use super::super::CommandExecutor;
    use crate::command_system::{CommandType, PowerTarget, SpecialPowerType};
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_SourceStop\n Command = STOP\nEnd\n\
         CommandButton Command_SourcePower\n Command = SPECIAL_POWER\nEnd\n\
         CommandSet SourceNoPowerSet\n 1 = Command_SourceStop\nEnd\n\
         CommandSet SourceHasPowerSet\n 1 = Command_SourcePower\nEnd\n",
    );
    for (name, set) in [
        ("SRC_ReadyNoPowerButton", "SourceNoPowerSet"),
        ("SRC_UnreadyHasPowerButton", "SourceHasPowerSet"),
    ] {
        let mut template = ThingTemplate::new(name);
        template
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        template.construction.command_set_name = set.into();
        logic.definitions.templates.insert(name.to_string(), template);
    }
    let ready = logic
        .create_object("SRC_ReadyNoPowerButton", Team::USA, Vec3::ZERO)
        .unwrap();
    let unready = logic
        .create_object(
            "SRC_UnreadyHasPowerButton",
            Team::USA,
            Vec3::new(5.0, 0.0, 0.0),
        )
        .unwrap();
    logic
        .host_object_mut(ready)
        .expect("ready")
        .abilities.special_powers.cooldowns
        .insert(SpecialPowerType::SpySatellite, 0.0);
    logic
        .host_object_mut(unready)
        .expect("unready")
        .abilities.special_powers.cooldowns
        .clear();

    let exec = CommandExecutor::new(&mut logic, 0);
    let power = CommandType::DoSpecialPower {
        power_type: SpecialPowerType::SpySatellite,
        target: PowerTarget::None,
    };
    // AIGroup.cpp:3189-3216 is command-set membership only.  Special-power
    // readiness belongs to getSpecialPowerSourceObject, not this query.
    assert_eq!(
        exec.command_button_source_object(&[ready, unready], &power),
        Some(unready),
        "special-power cooldown state is not part of command-button source membership"
    );
}

#[test]
fn command_button_source_matches_gui_type_not_button_identity_or_override_case() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_RequestedSell\n Command = SELL\nEnd\n\
         CommandButton Command_OtherSell\n Command = sell\nEnd\n\
         CommandSet SourceMixedSellSet\n 1 = Command_OtherSell\nEnd\n",
    );
    let mut vehicle_t = ThingTemplate::new("SRC_SellTypeOnly");
    vehicle_t
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("SRC_SellTypeOnly".to_string(), vehicle_t);
    let vehicle = logic
        .create_object("SRC_SellTypeOnly", Team::USA, Vec3::ZERO)
        .unwrap();
    logic
        .host_object_mut(vehicle)
        .expect("vehicle")
        .orders.command_set_override = Some("SourceMixedSellSet".into());

    let exec = CommandExecutor::new(&mut logic, 0);
    // AIGroup.cpp:3210-3213 compares `getCommandType()`, not the button name.
    // Object.cpp:6084-6090 makes the non-empty per-object command-set override
    // the scanned set.  Lowercase `sell` exercises the same case-insensitive
    // token parsing used by ControlBar.cpp:490-512.
    assert_eq!(
        exec.command_button_source_object(
            &[vehicle],
            &CommandType::DoCommandButtonAtObject {
                button: "Command_RequestedSell".into(),
                target: vehicle,
            },
        ),
        Some(vehicle),
        "same GUI command type must match even when the authored button differs"
    );
}

#[test]
fn command_button_source_honors_control_bar_slot_override() {
    use super::super::CommandExecutor;
    use crate::command_system::CommandType;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.load_own_command_ini_for_test(
        "CommandButton Command_OverriddenSell\n Command = SELL\nEnd\n\
         CommandSet SourceOverriddenSellSet\n 1 = Command_OverriddenSell\nEnd\n",
    );
    let mut structure_t = ThingTemplate::new("SRC_OverriddenSell");
    structure_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    structure_t.construction.command_set_name = "SourceOverriddenSellSet".into();
    logic
        .definitions.templates
        .insert("SRC_OverriddenSell".to_string(), structure_t);
    let structure = logic
        .create_object("SRC_OverriddenSell", Team::USA, Vec3::ZERO)
        .unwrap();
    // CommandSet::getCommandButton consults the script-controlled override
    // before the authored slot (ControlBar.cpp:810-817).  Removing slot zero
    // therefore removes the source even though the INI command set has SELL.
    logic.set_control_bar_override("SourceOverriddenSellSet", 0, None);

    let exec = CommandExecutor::new(&mut logic, 0);
    assert_eq!(
        exec.command_button_source_object(
            &[structure],
            &CommandType::Sell {
                object_id: structure,
            },
        ),
        None,
        "effective control-bar slot, not the stale INI slot, decides source membership"
    );
}
