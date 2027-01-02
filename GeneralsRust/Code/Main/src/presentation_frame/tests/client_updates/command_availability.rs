use super::*;

#[test]
fn ranger_command_set_does_not_invent_buttons() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut t);
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
        p.science_purchase_points = 5;
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let names: Vec<_> = cmds
        .iter()
        .map(|c| c.command_name.to_ascii_lowercase())
        .collect();
    for invented in [
        "command_patrol",
        "command_scatter",
        "command_cheer",
        "command_deploy",
        "command_purchasescience",
        "command_attitudeaggressive",
    ] {
        assert!(
            !names.iter().any(|n| n == invented),
            "ranger must not invent {invented}: {:?}",
            names
        );
    }
    assert!(
        names.iter().any(|n| n == "command_stop"),
        "ranger CommandSet must keep Stop: {:?}",
        names
    );
}

#[test]
fn script_disabled_and_unmanned_hide_command_strip() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
        o.status.selected = true;
        o.set_script_disabled_with_partition_owner(true, fixture_partition);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    assert!(
        cmds.is_empty(),
        "SCRIPT_DISABLED must hide entire strip: {:?}",
        cmds
    );

    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.set_script_disabled_with_partition_owner(false, fixture_partition);
        o.set_status_disabled_unmanned(true);
    }
    let unmanned = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    assert!(
        unmanned.is_empty(),
        "UNMANNED must hide entire strip: {:?}",
        unmanned
    );
}

#[test]
fn transport_exit_slots_bind_occupant_portraits() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    author_retail_command_set(&logic, &mut humvee);
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let hid = logic
        .create_object("AmericaVehicleHumvee", Team::USA, glam::Vec3::ZERO)
        .expect("humvee");
    let rid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(hid) {
        o.status.selected = true;
        o.transit.occupants.push(rid);
    }
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(rid) {
        o.set_contained_by_with_partition_owner(Some(hid), true, fixture_partition);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![hid];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let exit = cmds.iter().find(|c| {
        let n = c.command_name.to_ascii_lowercase();
        n.contains("exit") || n.contains("transport")
    });
    assert!(
        exit.is_some_and(|c| c.exit_object_id == Some(rid.0)),
        "EXIT slot must bind occupant object_id: {:?}",
        cmds
    );
}

#[test]
fn a_power_button_follows_the_module_of_its_power() {
    use generals_presentation::SpecialPowerModulePresentationState as Module;

    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger.add_kind_of(KindOf::Infantry).add_kind_of(KindOf::Selectable).set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), ranger);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    logic.get_player_mut(0).unwrap().selected_objects = vec![id];
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let capture = |ready, in_use| Module {
        template_name: "SpecialAbilityRangerCaptureBuilding".into(),
        ready,
        in_use,
        ..Default::default()
    };
    let other = Module { template_name: "SpecialAbilityOther".into(), ready: true, ..Default::default() };
    for (modules, enabled) in [
        (vec![other.clone(), capture(true, false)], true),
        (vec![other.clone(), capture(false, false)], false),
        (vec![other.clone(), capture(true, true)], false),
        (vec![other], false),
    ] {
        frame.objects.iter_mut().find(|row| row.id == id).unwrap().special_power.module_states =
            modules.clone().into();
        let buttons = frame.unit_command_buttons();
        assert_eq!(buttons[0].command_name, "Command_AmericaRangerCaptureBuilding");
        assert_eq!(buttons[0].enabled, enabled, "{modules:?}");
    }
}

#[test]
fn evacuate_disabled_with_zero_occupants() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    author_retail_command_set(&logic, &mut humvee);
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let hid = logic
        .create_object("AmericaVehicleHumvee", Team::USA, glam::Vec3::ZERO)
        .expect("humvee");
    let rid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 0.0),
        )
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(hid) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![hid];
    }
    let empty = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let evac = empty
        .iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("evacuate"))
        .expect("evacuate");
    assert!(!evac.enabled, "empty transport evacuate must be gray");

    if let Some(o) = logic.host_object_mut(hid) {
        o.transit.occupants.push(rid);
    }
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(rid) {
        o.set_contained_by_with_partition_owner(Some(hid), true, fixture_partition);
    }
    let loaded = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let evac_loaded = loaded
        .iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("evacuate"))
        .expect("evacuate loaded");
    assert!(
        evac_loaded.enabled,
        "occupied transport evacuate must be live"
    );
}

#[test]
fn command_set_strip_keeps_authored_holes() {
    let mut logic = GameLogic::new();
    // Controlling-player provenance: C++ evaluateContextUI populates only the
    // local player's selection (ControlBar.cpp:1359-1580).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut t);
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), t);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    assert!(
        cmds.len() >= 14,
        "CommandSet strip must keep 14 WND slots: {:?}",
        cmds.iter()
            .map(|c| c.command_name.as_str())
            .collect::<Vec<_>>()
    );
    let stop_idx = cmds
        .iter()
        .position(|c| c.command_name.eq_ignore_ascii_case("Command_Stop"));
    assert_eq!(
        stop_idx,
        Some(13),
        "Stop stays in authored slot 14: {:?}",
        cmds.iter()
            .map(|c| c.command_name.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn control_bar_override_hides_and_replaces_strip_slots() {
    const FIXTURE_SET: &str = "FixtureOverrideRangerCommandSet";
    const FIXTURE_TEMPLATE: &str = "FixtureOverrideRanger";
    const BUILD: &str = "Command_BuildFakeCommandCenter";
    const MISSION_GUARD: &str = "Command_MissionGuard";
    // Admit the actual authored Ranger slots under a private definition name.
    // The explicit Object override below selects this set; no template-name
    // residual fallback participates in the test.
    let mut logic = GameLogic::new();
    author_command_slots(&logic, "AmericaInfantryRanger", Some(FIXTURE_SET));
    logic.edit_own_command_definitions_for_test(|buttons, _| {
        let mut ini = game_engine::common::ini::INI::new();
        for (name, fields) in [
            (BUILD, "Command = UNIT_BUILD\nObject = FixtureUnit\nEnd\n"),
            (
                MISSION_GUARD,
                "Command = GUARD\nOptions = SCRIPT_ONLY\nEnd\n",
            ),
        ] {
            ini.with_inline_source(fields, |ini| {
                buttons.parse_receiving_definition(ini, name, &Default::default())
            })
            .unwrap();
        }
    });
    // Controlling-player provenance: C++ evaluateContextUI populates only the
    // local player's selection (ControlBar.cpp:1359-1580).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new(FIXTURE_TEMPLATE);
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.definitions.templates.insert(FIXTURE_TEMPLATE.into(), t);
    let id = logic
        .create_object(FIXTURE_TEMPLATE, Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.set_command_set_override(Some(FIXTURE_SET.into()));
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }

    let baseline_frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(baseline_frame.objects.len(), 1);
    assert_eq!(baseline_frame.objects[0].commands.command_set_name, FIXTURE_SET);
    let baseline = baseline_frame.unit_command_buttons();
    assert!(
        baseline.iter().any(|c| c
            .command_name
            .eq_ignore_ascii_case("Command_AmericaRangerCaptureBuilding")),
        "authored private Ranger set must expose capture before leftover remove: {:?}",
        baseline
            .iter()
            .map(|c| c.command_name.as_str())
            .collect::<Vec<_>>()
    );

    logic.set_control_bar_override(FIXTURE_SET, 0, None);
    logic.set_control_bar_override(FIXTURE_SET, 2, Some("Command_Guard"));
    logic.set_control_bar_override(FIXTURE_SET, 4, Some(BUILD));
    logic.set_control_bar_override(FIXTURE_SET, 5, Some(MISSION_GUARD));
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.commands.can_make_producer_id = Some(id.0);
    let quote = PresentationCanMakeCameo {
        template_name: "FixtureUnit".into(),
        can_make: 0,
        build_cost: None,
        available: true,
        help_status: None,
        buildable_hidden: false,
    };
    frame.commands.can_make_cameos = vec![
        quote.clone(),
        PresentationCanMakeCameo {
            available: false,
            ..quote
        },
    ];
    let cmds = frame.unit_command_buttons();
    assert_eq!(
        cmds[4].command_name, BUILD,
        "the button name cannot hide an ordinary command"
    );
    assert!(
        cmds[4].enabled,
        "the first matching quote controls availability"
    );
    assert!(
        cmds[5].command_name.is_empty(),
        "script-only replacements stay hidden"
    );
    frame.commands.can_make_cameos[1].buildable_hidden = true;
    assert!(
        frame.unit_command_buttons()[4].command_name.is_empty(),
        "a later hidden match takes precedence over the first quote"
    );
    assert!(
        cmds.len() >= 14,
        "override strip must keep 14 WND slots: {:?}",
        cmds.iter()
            .map(|c| c.command_name.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        cmds[0].command_name.is_empty(),
        "COMMANDBAR_REMOVE must hide leftover-nulled slot 0: {:?}",
        cmds.iter()
            .map(|c| c.command_name.as_str())
            .collect::<Vec<_>>()
    );
    assert!(
        cmds[2].command_name.eq_ignore_ascii_case("Command_Guard"),
        "COMMANDBAR_ADD must replace leftover slot 2: {:?}",
        cmds.iter()
            .map(|c| c.command_name.as_str())
            .collect::<Vec<_>>()
    );
}

#[test]
fn multi_select_intersects_ok_for_multi_select_slots() {
    let mut logic = GameLogic::new();
    // Controlling-player provenance: C++ updateContextMultiSelect intersects the
    // local player's selected objects (ControlBarMultiSelect.cpp).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    author_retail_command_set(&logic, &mut humvee);
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let rid = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    let hid = logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            glam::Vec3::new(20.0, 0.0, 0.0),
        )
        .expect("humvee");
    if let Some(o) = logic.host_object_mut(rid) {
        o.status.selected = true;
        o.set_command_set_override(Some("AmericaInfantryRangerCommandSet".into()));
    }
    if let Some(o) = logic.host_object_mut(hid) {
        o.status.selected = true;
        o.set_command_set_override(Some("AmericaVehicleHumveeCommandSet".into()));
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![rid, hid];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let names: Vec<_> = cmds
        .iter()
        .map(|c| c.command_name.to_ascii_lowercase())
        .collect();
    assert!(
        !names
            .iter()
            .any(|n| n.contains("capture") || n.contains("construct")),
        "multi-select must drop non-OK_FOR_MULTI_SELECT: {:?}",
        names
    );
    assert!(
        names
            .iter()
            .any(|n| n.contains("stop") || n.contains("guard") || n.contains("attackmove")),
        "multi-select must keep common Guard/Stop/AttackMove: {:?}",
        names
    );
}

#[test]
fn multi_select_availability_uses_each_completed_objects_facts() {
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_retail_remote_c4_with_actions(
        &mut logic,
        "CommandButton Command_Stop\n Command = STOP\n Options = OK_FOR_MULTI_SELECT MUST_BE_STOPPED\nEnd\nCommandSet AmericaInfantryColonelBurtonCommandSet\n 14 = Command_Stop\nEnd\n",
    );
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let first = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let second = logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, glam::Vec3::X)
        .unwrap();
    logic.get_player_mut(0).unwrap().selected_objects = vec![first, second];
    for id in [first, second] {
        logic.host_object_mut(id).unwrap().status.selected = true;
    }

    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let primary = frame
        .objects
        .selected_for_ui(&frame.selected)
        .next()
        .unwrap()
        .id;
    let other = if primary == first { second } else { first };
    frame
        .objects
        .iter_mut()
        .find(|o| o.id == primary)
        .unwrap()
        .motion.moving = true;
    frame
        .objects
        .iter_mut()
        .find(|o| o.id == other)
        .unwrap()
        .motion.moving = false;

    let mut both_moving = frame.clone();
    both_moving
        .objects
        .iter_mut()
        .find(|o| o.id == other)
        .unwrap()
        .motion.moving = true;
    let mut unmanned = frame.clone();
    unmanned
        .objects
        .iter_mut()
        .find(|o| o.id == other)
        .unwrap()
        .disables.unmanned = true;

    let stop = |frame: &PresentationFrame| {
        frame
            .unit_command_buttons()
            .into_iter()
            .find(|c| c.command_name == "Command_Stop")
    };
    assert!(stop(&frame).unwrap().enabled);
    assert!(!stop(&both_moving).unwrap().enabled);
    assert!(stop(&unmanned).is_none());
    assert!(stop(&frame).unwrap().enabled);
}

/// C++ `RailedTransportDockUpdate::isLoadingOrUnloading` and the chosen battle
/// plan live on modules of the selected object, not on its rendered row.
#[test]
fn buttons_follow_the_modules_frozen_with_the_selection() {
    use crate::presentation_frame::command_bar::CommandModules;
    use generals_game_domain::command_options::{CommandAvailability, SpecialPowerCommandOption as Options};
    use generals_sim::command::{BattlePlan, BattlePlanState};

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.edit_own_command_definitions_for_test(|buttons, sets| {
        buttons.new_command_button("Depart".into()).command = "EXECUTE_RAILED_TRANSPORT".into();
        let plan = buttons.new_command_button("PlanOne".into());
        plan.command = "SPECIAL_POWER".into();
        plan.special_power_template = Some("SpecialAbilityChangeBattlePlans".into());
        plan.options_bits = Options::OPTION_ONE.bits();
        let set = sets.new_command_set("ModuleSet".into());
        set.set_button_at_position(0, "Depart".into()).unwrap();
        set.set_button_at_position(1, "PlanOne".into()).unwrap();
    });
    let mut template = ThingTemplate::new("ModuleOwner");
    template.construction.command_set_name = "ModuleSet".into();
    template.add_kind_of(KindOf::Structure).add_kind_of(KindOf::Selectable).set_health(100.0);
    logic.definitions.templates.insert("ModuleOwner".into(), template);
    let id = logic.create_object("ModuleOwner", Team::USA, glam::Vec3::ZERO).unwrap();
    logic.get_player_mut(0).unwrap().selected_objects = vec![id];
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.objects.iter_mut().find(|row| row.id == id).unwrap().special_power.module_states =
        vec![generals_presentation::SpecialPowerModulePresentationState {
            template_name: "SpecialAbilityChangeBattlePlans".into(),
            ready: true,
            ..Default::default()
        }]
        .into();
    assert!(!frame.unit_command_buttons()[0].enabled, "a closed dock cannot send its transport");

    let plans = BattlePlanState { chosen: Some(BattlePlan::Bombardment), bombarding: true };
    frame.commands.modules.insert(
        id,
        CommandModules { dock_open: true, battle_plans: Some(plans), mine_clearing: false },
    );
    let buttons = frame.unit_command_buttons();
    assert!(buttons[0].enabled);
    assert_eq!(buttons[1].availability, CommandAvailability::Active);
}
