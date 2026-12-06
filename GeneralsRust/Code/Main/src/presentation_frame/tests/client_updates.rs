use super::*;

#[test]
fn apply_to_ui_state_overwrites_live_identity_after_mutation() {
    // Production path: live update_ui_state may run first; apply_to_ui_state must
    // replace selection health + minimap dots with snapshot-owned values.
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("HudIdentity");
    logic.admit_object_ini_sources([("fixture-objects.ini".into(), "Object HudIdUnit\nEnd\n".into())]).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");
    let mut t = ThingTemplate::new("HudIdUnit");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.templates.insert("HudIdUnit".into(), t);
    let id = logic
        .create_object("HudIdUnit", Team::USA, glam::Vec3::new(10.0, 0.0, 20.0))
        .expect("unit");
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    // Live world mutates after snapshot (would poison a re-read).
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.set_position_with_partition_owner(
            glam::Vec3::new(999.0, 0.0, 999.0),
            0,
            &mut Default::default(),
            fixture_partition,
        );
        o.health.current = 3.0;
    }

    // Simulate production: live walk first, then presentation overlay.
    let mut ui = logic.update_ui_state(0);
    snap.apply_to_ui_state(&mut ui);

    assert!(
        ui.selected_units.contains(&id),
        "selection ids from snapshot"
    );
    let info = ui
        .selected_unit_infos
        .iter()
        .find(|u| u.object_id == id)
        .expect("selected_unit_infos from snapshot");
    assert!(
        (info.health_current - 100.0).abs() < 0.01,
        "health must be snapshot 100, not live 3: {}",
        info.health_current
    );
    assert!(
        !ui.minimap_unit_dots.is_empty(),
        "minimap dots filled from presentation objects"
    );
    assert_eq!(
        ui.minimap_unit_dots.len(),
        snap.objects
            .iter()
            .filter(|o| !o.destroyed && !o.sold)
            .count()
    );
    assert!(
        ui.selection_panel.has_positive_health(),
        "last_ui_state selection panel must carry snapshot health"
    );
    assert!(
        (ui.selection_panel.health_current - 100.0).abs() < 0.01,
        "selection panel HP from presentation: {}",
        ui.selection_panel.health_current
    );

    let mut hud = crate::ui::GameHUD::new();
    hud.set_show_selection_health(false);
    snap.apply_to_game_hud_with_selection(&mut hud, ui.selected_unit_infos.clone());
    assert_eq!(hud.selected_unit_ids(), &[id]);
    assert_eq!(hud.selection_panel().health_current, 0.0);
    assert_eq!(ui.selection_panel.health_current, 100.0);
    assert_eq!(snap.control_bar_selection_panel().health_current, 100.0);
}

#[test]
fn apply_to_ui_state_copies_scripted_camera_fade() {
    let mut logic = GameLogic::new();
    let mut snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    snap.camera_fade = crate::presentation_frame::PresentationCameraFade {
        fade: 4,
        intensity: 0.5,
        diffuse: 0xff80_8080,
    };
    let mut ui = crate::ui::GameUIState::default();
    snap.apply_to_ui_state(&mut ui);
    assert_eq!(ui.camera_fade, Some((4, 0.5, 0xff80_8080)));
}

#[test]
fn path_and_beacon_presentation_residual() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("PathUnit");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.templates.insert("PathUnit".into(), t);
    let idle = logic
        .create_object("PathUnit", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("idle");
    let moving = logic
        .create_object("PathUnit", Team::USA, glam::Vec3::new(10.0, 0.0, 0.0))
        .expect("moving");
    if let Some(o) = logic.host_object_mut(moving) {
        o.movement.set_path_coords(vec![
            glam::Vec3::new(10.0, 0.0, 0.0),
            glam::Vec3::new(50.0, 0.0, 0.0),
        ]);
        o.movement.path_cursor = o.movement.path.cursor_at_ordinal(0);
        o.status.moving = true;
    }
    let active = logic.object_ids_with_active_path();
    assert!(active.contains(&moving));
    assert!(!active.contains(&idle));
    assert_eq!(active.len(), 1);

    logic.note_beacon_placed(glam::Vec3::new(12.0, 0.0, 34.0));
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.new_beacons.len(), 1);
    assert!((frame.new_beacons[0].x - 12.0).abs() < 0.01);

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.new_beacons.len(), 1);
}

#[test]
fn unit_command_cancel_upgrade_when_researching_residual() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::host_upgrades::UPGRADE_AMERICA_FLASHBANG;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};

    let mut logic = crate::game_logic::GameLogic::new();
    let mut player = Player::new(0, Team::USA, "USA", true);
    player.resources.supplies = 5000;
    logic.add_player(player);
    let mut bar = ThingTemplate::new("AmericaBarracks");
    bar.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .set_health(1000.0);
    logic.templates.insert("AmericaBarracks".into(), bar);
    let bid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.building_data = Some(crate::game_logic::BuildingData::new(
            crate::game_logic::buildings::BuildingType::Barracks,
        ));
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![bid];
    }
    logic.queue_command(GameCommand {
        command_type: CommandType::QueueUpgrade {
            upgrade_name: UPGRADE_AMERICA_FLASHBANG.to_string(),
        },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![bid],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    logic.process_commands();

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let names: Vec<_> = cmds.iter().map(|c| c.command_name.as_str()).collect();
    assert!(
        !names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_CancelUnit")),
        "should not expose CancelUnit while upgrade head: {:?}",
        names
    );
    if let Some(btn) = cmds
        .iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("flashbang"))
    {
        assert!(
            !btn.enabled,
            "FlashBang upgrade command restricted while researching"
        );
    }
    assert!(
        !names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_Patrol")
                || n.eq_ignore_ascii_case("Command_Cheer")),
        "must not invent Patrol/Cheer: {:?}",
        names
    );
}

#[test]
fn structure_exposes_command_sell_residual() {
    use crate::game_logic::{
        KindOf, Player, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    // Controlling-player provenance: C++ evaluateContextUI populates only the
    // local player's selection (ControlBar.cpp:1359-1580); a playerless world
    // has no C++ analog.
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    author_retail_command_set(&logic, &mut tb);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::Barracks));
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    assert!(
        cmds.iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_Sell") && c.enabled),
        "completed structure should expose Sell: {:?}",
        cmds.iter().map(|c| &c.command_name).collect::<Vec<_>>()
    );
    // Under construction: CancelConstruction, not Sell.
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = true;
        o.construction_percent = 0.4;
    }
    let frame2 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds2 = frame2.unit_command_buttons();
    assert!(
        cmds2.iter().any(|c| c
            .command_name
            .eq_ignore_ascii_case("Command_CancelConstruction")),
        "under-construction should expose CancelConstruction"
    );
    assert!(
        !cmds2
            .iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_Sell") && c.enabled),
        "under-construction must not enable Sell"
    );
}

#[test]
fn disabled_structure_keeps_sell_stop_rally() {
    use crate::game_logic::{
        KindOf, Player, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    // Controlling-player provenance: C++ evaluateContextUI runs on the local
    // player's selected object (Object::getControllingPlayer); a playerless
    // fixture never resolves local ownership.
    logic.add_player(Player::new(0, crate::game_logic::Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    author_retail_command_set(&logic, &mut tb);
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object_for_player("AmericaBarracks", 0, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::Barracks));
        o.status.selected = true;
        o.status.disabled_emp = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    assert!(
        cmds.iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_Sell") && c.enabled),
        "EMP structure must keep Sell: {:?}",
        cmds
    );
    assert!(
        cmds.iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_SetRallyPoint") && c.enabled),
        "EMP producer must keep Rally: {:?}",
        cmds
    );
    assert!(
        cmds.iter()
            .any(|c| { c.command_name.to_ascii_lowercase().contains("upgrade") && !c.enabled })
            || cmds.iter().all(|c| {
                let n = c.command_name.to_ascii_lowercase();
                n.contains("sell")
                    || n.contains("rally")
                    || n.contains("stop")
                    || n.contains("evacuate")
                    || n.contains("exit")
                    || n.contains("switchweapon")
                    || n.contains("beacon")
                    || !c.enabled
            }),
        "non-exception commands must be Restricted: {:?}",
        cmds
    );
}

#[test]
fn emp_plus_underpowered_does_not_reenable_specials() {
    // C++ ControlBarCommand.cpp:1051-1058 — IGNORES_UNDERPOWERED only when
    // DISABLED_UNDERPOWERED is the sole flag.
    use crate::game_logic::{
        KindOf, Player, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaPowerPlant");
    author_retail_command_set(&logic, &mut tb);
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaPowerPlant".into(), tb);
    let id = logic
        .create_object("AmericaPowerPlant", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::PowerPlant));
        o.status.selected = true;
        o.status.disabled_emp = true;
        o.status.disabled_underpowered = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    assert!(
        cmds.iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_Sell") && c.enabled),
        "multi-flag disabled structure still shows Sell: {:?}",
        cmds
    );
    if let Some(over) = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ToggleOvercharge")
    }) {
        assert!(
            !over.enabled,
            "IGNORES_UNDERPOWERED must not re-enable on EMP+brownout: {:?}",
            cmds
        );
    }
}

#[test]
fn empty_chinook_combat_drop_restricted() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    // The command strip is the local player's UI (C++ ControlBar populates
    // the local player's selection). Register the controller slot so the
    // Chinook resolves as local-owned, like every other controlled fixture.
    logic.add_player(crate::game_logic::Player::new(
        0,
        crate::game_logic::Team::USA,
        "USA",
        true,
    ));
    let mut t = ThingTemplate::new("AmericaVehicleChinook");
    author_retail_command_set(&logic, &mut t);
    t.add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic.templates.insert("AmericaVehicleChinook".into(), t);
    let id = logic
        .create_object("AmericaVehicleChinook", Team::USA, glam::Vec3::ZERO)
        .expect("c");
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let drop = cmds
        .iter()
        .find(|c| c.command_name.eq_ignore_ascii_case("Command_CombatDrop"));
    assert!(
        drop.is_some_and(|c| !c.enabled),
        "empty Chinook CombatDrop Restricted: {:?}",
        cmds
    );
}

#[test]
fn generals_power_hidden_without_required_science() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tb = ThingTemplate::new("AmericaCommandCenter");
    tb.set_health(2000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaCommandCenter".into(), tb);
    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .expect("cc");
    if let Some(o) = logic.host_object_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::CommandCenter));
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
        p.unlocked_sciences.clear();
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    assert!(
        !cmds
            .iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_LeafletDrop")),
        "Leaflet hidden without science: {:?}",
        cmds
    );
    assert!(
        !cmds.iter().any(|c| c
            .command_name
            .eq_ignore_ascii_case("Command_SpectreGunship")),
        "Spectre hidden without science: {:?}",
        cmds
    );
}

#[test]
fn human_hides_ai_only_construct_cameo() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
        host_production_buildable_command_residual::BSTATUS_ONLY_BY_AI,
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tb = ThingTemplate::new("AmericaWarFactory");
    tb.set_health(2000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaWarFactory".into(), tb);
    let mut hidden = ThingTemplate::new("AmericaTankCrusader");
    hidden.buildable_status = BSTATUS_ONLY_BY_AI;
    hidden.add_kind_of(KindOf::Vehicle);
    logic.templates.insert("AmericaTankCrusader".into(), hidden);
    let id = logic
        .create_object("AmericaWarFactory", Team::USA, glam::Vec3::ZERO)
        .expect("wf");
    if let Some(o) = logic.host_object_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::WarFactory));
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        !frame
            .unit_command_buttons()
            .iter()
            .any(|c| c.command_name.to_ascii_lowercase().contains("crusader")),
        "ONLY_BY_AI Crusader must be hidden: {:?}",
        frame.unit_command_buttons()
    );
}

fn presentation_feeds_unit_command_panel_buttons() {
    use crate::game_logic::{
        KindOf, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    let mut tu = ThingTemplate::new("AmericaInfantryRanger");
    tu.set_health(120.0);
    tu.add_kind_of(KindOf::Infantry);
    tu.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaInfantryRanger".into(), tu);
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let ranger = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("r");
    let barracks = logic
        .create_object(
            "AmericaBarracks",
            Team::USA,
            glam::Vec3::new(30.0, 0.0, 0.0),
        )
        .expect("b");
    if let Some(o) = logic.host_object_mut(ranger) {
        o.status.selected = true;
        // Minimal weapon residual so has_weapon freezes true.
        o.weapon = Some(crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..crate::game_logic::Weapon::default()
        });
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![ranger];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut panel = crate::ui::UnitCommandPanel::new();
    frame.apply_to_unit_command_panel(&mut panel);
    let names: Vec<_> = panel
        .commands()
        .iter()
        .map(|c| c.command_name.as_str())
        .collect();
    assert!(
        names.iter().any(|n| n.eq_ignore_ascii_case("Command_Stop")),
        "mobile selection should expose Stop: {:?}",
        names
    );
    assert!(
        names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_AttackMove")),
        "armed mobile should expose AttackMove: {:?}",
        names
    );

    if let Some(o) = logic.host_object_mut(barracks) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.status.selected = true;
        o.building_data = Some(BuildingData::new(BuildingType::Barracks));
    }
    if let Some(o) = logic.host_object_mut(ranger) {
        o.status.selected = false;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![barracks];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut panel = crate::ui::UnitCommandPanel::new();
    frame.apply_to_unit_command_panel(&mut panel);
    let names: Vec<_> = panel
        .commands()
        .iter()
        .map(|c| c.command_name.as_str())
        .collect();
    assert!(
        names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_SetRallyPoint")),
        "producer should expose SetRallyPoint: {:?}",
        names
    );
}

#[test]
fn unit_command_exposes_deploy_for_sentry_residual() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("AmericaVehicleSentryDrone");
    author_retail_command_set(&logic, &mut t);
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleSentryDrone".into(), t);
    let id = logic
        .create_object("AmericaVehicleSentryDrone", Team::USA, glam::Vec3::ZERO)
        .expect("sentry");
    logic.select_objects(0, vec![id]);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let names: Vec<_> = frame
        .unit_command_buttons()
        .into_iter()
        .map(|b| b.command_name)
        .collect();
    assert!(
        names.iter().any(|n| n.eq_ignore_ascii_case("Command_Stop")),
        "sentry CommandSet should expose Stop: {:?}",
        names
    );
    assert!(
        !names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_Deploy")),
        "sentry must not invent Deploy: {:?}",
        names
    );
}

#[test]
fn presentation_applies_unit_commands_to_game_hud_residual() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut t);
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert("AmericaInfantryRanger".into(), t);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    logic.select_objects(0, vec![id]);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut hud = crate::ui::GameHUD::new();
    frame.apply_to_game_hud(&mut hud);
    assert!(
        frame
            .unit_command_buttons()
            .iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_Stop")),
        "ranger selection must expose Stop for HUD apply residual"
    );
}

#[test]
fn presentation_feeds_victory_and_construction() {
    use crate::game_logic::{
        KindOf, Player, Resources, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType, ProductionItem},
        victory::PlayerOutcome,
    };
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "VHuman", true));
    logic.add_player(Player::new(1, Team::China, "VAI", false));
    let mut tb = ThingTemplate::new("VBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("VBarracks".into(), tb);
    let mut tc = ThingTemplate::new("VConstruct");
    tc.set_health(500.0);
    tc.add_kind_of(KindOf::Structure);
    logic.templates.insert("VConstruct".into(), tc);
    let barracks = logic
        .create_object("VBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    let constructing = logic
        .create_object("VConstruct", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("c");
    if let Some(o) = logic.host_object_mut(barracks) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        let mut bd = BuildingData::new(BuildingType::Barracks);
        bd.production_queue.push(ProductionItem {
            runtime_entry_identity: 0,
            template_name: "Ranger".into(),
            progress: 0.25,
            total_time: 20.0,
            construction_frames: 0,
            cost: Resources {
                supplies: 100,
                power: 0,
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: crate::game_logic::buildings::ProductionKind::Unit,
        });
        o.building_data = Some(bd);
    }
    if let Some(o) = logic.host_object_mut(constructing) {
        o.status.under_construction = true;
        o.construction_percent = 0.4;
        o.building_data = Some(BuildingData::new(BuildingType::PowerPlant));
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.power_produced = 80;
        p.power_consumed = 30;
    }
    // Apply the published victory event to the UI.
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.match_over = true;
    frame.victory_label = Some("Winner(0)".into());
    frame.events.push(PresentationEvent::Victory {
        winner_player: Some(0),
    });

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert!(ui.match_over);
    assert_eq!(ui.player_outcome, Some(PlayerOutcome::Won));
    assert_eq!(ui.power_generated, 80);
    assert_eq!(ui.power_used, 30);
    assert!(
        ui.build_queue.iter().any(|b| {
            b.template_name == "Ranger" && (b.percent_complete - (0.25 / 20.0)).abs() < 0.01
        }),
        "expected production queue residual: {:?}",
        ui.build_queue
    );
    assert!(
        ui.build_queue
            .iter()
            .any(|b| b.template_name == "VConstruct" && (b.percent_complete - 0.4).abs() < 0.01),
        "expected under-construction residual: {:?}",
        ui.build_queue
    );

    let mut screen = crate::ui::VictoryScreen::new();
    frame.apply_to_victory_screen(&mut screen);
    use crate::ui::Renderable;
    assert!(screen.is_visible());
}

#[test]
fn presentation_feeds_control_bar_radar_and_queues() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "RadarP", true));
    let mut t = ThingTemplate::new("RadarVan");
    t.set_health(200.0);
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Selectable);
    logic.templates.insert("RadarVan".into(), t);
    let id = logic
        .create_object("RadarVan", Team::USA, glam::Vec3::new(2.0, 0.0, 2.0))
        .expect("unit");
    if let Some(p) = logic.get_player_mut(0) {
        p.is_alive = true;
        p.selected_objects = vec![id];
        p.radar_count = 3;
        p.radar_disabled = false;
        p.queued_upgrades
            .insert("Upgrade_AmericaAdvancedTraining".into());
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.special_power_ready = true;
        o.special_power_cooldown_remaining = 0.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.local_radar_count, 3);
    assert!(
        frame
            .local_queued_upgrades
            .iter()
            .any(|u| u.contains("AdvancedTraining"))
    );

    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                frame.apply_to_control_bar(&mut bar, manager, effects);
                assert_eq!(bar.presentation_radar_count(), 3);
                assert!(!bar.presentation_radar_disabled());
                assert!(
                    bar.presentation_queued_upgrades()
                        .iter()
                        .any(|u| u.contains("AdvancedTraining"))
                );
                // No SpecialPowerShortcutCommandSet is authored for this
                // player, so a ready selection does not invent shortcut
                // buttons (ControlBar.cpp:3256 populateSpecialPowerShortcut).
                assert!(bar.get_special_power_shortcuts().is_empty());
            });
        });
    }
}

#[test]
fn presentation_feeds_control_bar_sciences() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "SciP", true));
    let mut t = ThingTemplate::new("SciUnit");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.templates.insert("SciUnit".into(), t);
    let id = logic
        .create_object("SciUnit", Team::USA, glam::Vec3::new(1.0, 0.0, 1.0))
        .expect("unit");
    if let Some(p) = logic.get_player_mut(0) {
        p.is_alive = true;
        p.selected_objects = vec![id];
        p.unlocked_sciences.insert("SCIENCE_RedGuards".into());
        p.unlocked_sciences.insert("SCIENCE_PaladinTank".into());
    }
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        frame
            .local_unlocked_sciences
            .iter()
            .any(|s| s == "SCIENCE_RedGuards")
    );
    assert!(frame.local_has_science("SCIENCE_PaladinTank"));

    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                frame.apply_to_control_bar(&mut bar, manager, effects);
                let sci = bar.get_science_state();
                assert!(
                    sci.unlocked_sciences
                        .iter()
                        .any(|s| s == "SCIENCE_RedGuards")
                );
                // Purchase rows come only from the local PlayerTemplate's
                // PurchaseScienceCommandSetRank1/3/8 (ControlBar.cpp:143
                // populatePurchaseScience); none is authored here, so no
                // button is invented from the unlocked list. The authored path
                // is covered by tests/player_template_world_owner.rs.
                assert!(
                    sci.rank1_buttons.iter().all(|b| b.command_name.is_empty()),
                    "no purchase button without an authored command set: {:?}",
                    sci.rank1_buttons
                );
            });
        });
    }
}

#[test]
fn presentation_feeds_control_bar_upgrade_cameos() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    // C++ setPortraitByObject reads authored UpgradeCameo1..5 from the thing
    // template (ControlBar.cpp:2615-2647) — cameo slots are template-authored.
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("UpgUnit");
    t.upgrade_cameo_names = [
        "UpgradeAdvancedTraining".into(),
        "UpgradeCaptureBuilding".into(),
        String::new(),
        String::new(),
        String::new(),
    ];
    t.set_health(150.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.templates.insert("UpgUnit".into(), t);
    let id = logic
        .create_object("UpgUnit", Team::USA, glam::Vec3::new(3.0, 0.0, 4.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.applied_upgrades.insert("UpgradeAdvancedTraining".into());
        o.applied_upgrades.insert("UpgradeCaptureBuilding".into());
        o.special_power_ready = true;
        o.special_power_cooldown_remaining = 0.0;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let panel = frame.control_bar_selection_panel();
    assert!(
        panel
            .applied_upgrades
            .iter()
            .any(|u| u == "UpgradeAdvancedTraining")
    );
    assert!(panel.special_power_ready);

    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                let mut upgrades = game_engine::common::system::upgrade::UpgradeCenter::new();
                upgrades.new_upgrade("UpgradeAdvancedTraining".into());
                upgrades.new_upgrade("UpgradeCaptureBuilding".into());
                bar.set_receiving_upgrade_definitions(&upgrades, None);
                frame.apply_to_control_bar(&mut bar, manager, effects);
                let portrait = bar.get_portrait_state();
                assert_eq!(portrait.upgrade_cameos.len(), 5);
                assert!(
                    portrait
                        .upgrade_cameos
                        .iter()
                        .any(|c| c.upgrade_name == "UpgradeAdvancedTraining" && c.is_completed)
                );
                assert!(portrait.special_power_ready);
            });
        });
    }
}

#[test]
fn presentation_feeds_control_bar_garrison_inventory() {
    use crate::game_logic::{
        Player, Team,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    // C++ ControlBar.cpp:1716-1778 — non-local selection is CB_CONTEXT_NONE
    // except beacons / neutral garrison peek; the local player owns this bunker.
    // The bunker is garrisonable because it authors a GarrisonContain module
    // (ControlBar.cpp:1850-1865 reads getContain()->isGarrisonable()).
    crate::fixture_content::admit_fixture_content_with_actions(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("GarrisonBunker")
                .kind_of("STRUCTURE SELECTABLE")
                .health(800.0)
                .module("Behavior = GarrisonContain FixtureGarrison\n ContainMax = 5\nEnd"),
            crate::fixture_content::FixtureObject::new("GarrisonRanger")
                .kind_of("INFANTRY SELECTABLE")
                .health(100.0),
        ],
        &[],
        // CommandButton.ini rows the StructureInventory context resolves
        // (ControlBar.cpp populateStructureInventory findCommandButton).
        "CommandButton Command_StructureExit\n Command = EXIT_CONTAINER\nEnd\nCommandButton Command_Evacuate\n Command = EVACUATE\nEnd\nCommandButton Command_Stop\n Command = STOP\nEnd\n",
    );
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let bunker = logic
        .create_object("GarrisonBunker", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("bunker");
    let ranger = logic
        .create_object("GarrisonRanger", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(bunker) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.status.selected = true;
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.garrisoned_units.push(ranger);
        o.building_data = Some(bd);
    }
    logic.host_object_mut(ranger).unwrap().drawable_hidden = true;
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![bunker];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let panel = frame.control_bar_selection_panel();
    assert_eq!(panel.max_garrison, 5);
    assert_eq!(panel.garrisoned_count, 1);
    assert!(!panel.under_construction);

    #[cfg(feature = "game_client")]
    {
        assert_eq!(frame.inventory_occupants.len(), 1);
        assert!(frame.inventory_occupants.contains_key(&ranger.0));
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                // As the engine does each frame (control_bar_viewport.rs): the bar
                // resolves CommandButtons from the driving world's admitted catalog.
                bar.set_receiving_upgrade_definitions(
                    &logic.upgrade_definitions,
                    logic
                        .receiving_module_content
                        .as_ref()
                        .map(|content| content.action_definitions_shared()),
                );
                frame.apply_to_control_bar(&mut bar, manager, effects);
                let guard = bar.get_context();
                let names: Vec<_> = guard
                    .available_commands
                    .iter()
                    .map(|b| b.command_name.as_str())
                    .collect();
                assert!(
                    names
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case("Command_StructureExit")),
                    "expected StructureExit, got {:?}",
                    names
                );
                assert!(
                    names
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case("Command_Evacuate")),
                    "expected Evacuate, got {:?}",
                    names
                );
                assert_eq!(guard.last_recorded_inventory_count, 1);
            });
        });
    }
}

#[test]
fn presentation_feeds_control_bar_veterancy_and_production() {
    use crate::game_logic::{
        Experience, KindOf, Player, Team, ThingTemplate, VeterancyLevel,
        buildings::{BuildingData, BuildingType, ProductionItem},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    // C++ ControlBar.cpp production/portrait channels run on the local
    // player's selection (ControlBar.cpp:1359-1580).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("VetBarracks");
    tb.set_health(1200.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.templates.insert("VetBarracks".into(), tb);
    let id = logic
        .create_object("VetBarracks", Team::USA, glam::Vec3::new(1.0, 0.0, 2.0))
        .expect("building");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.status.selected = true;
        o.experience = Experience {
            current: 500.0,
            level: VeterancyLevel::Elite,
        };
        let mut bd = BuildingData::new(BuildingType::Barracks);
        bd.production_queue.push(ProductionItem {
            runtime_entry_identity: 0,
            template_name: "Ranger".into(),
            progress: 0.55,
            total_time: 10.0,
            construction_frames: 0,
            cost: crate::game_logic::Resources {
                supplies: 200,
                power: 0,
            },
            quantity_total: 1,
            quantity_produced: 0,
            kind: crate::game_logic::buildings::ProductionKind::Unit,
        });
        o.building_data = Some(bd);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let panel = frame.control_bar_selection_panel();
    assert!(panel.visible);
    assert_eq!(panel.veterancy_overlay.as_deref(), Some("SSChevron2L"));
    assert_eq!(panel.production_template.as_deref(), Some("Ranger"));
    // production_progress is progress_ratio (progress/total_time).
    assert!((panel.production_progress.unwrap_or(0.0) - (0.55 / 10.0)).abs() < 0.01);
    assert_eq!(panel.production_queue.len(), 1);

    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                frame.apply_to_control_bar(&mut bar, manager, effects);
                let portrait = bar.get_portrait_state();
                assert_eq!(portrait.veterancy_overlay.as_deref(), Some("SSChevron2L"));
                assert_eq!(portrait.production_template.as_deref(), Some("Ranger"));
                assert!((portrait.production_progress.unwrap_or(0.0) - (0.55 / 10.0)).abs() < 0.01);
                assert_eq!(bar.get_build_queue_data().len(), 1);
                assert_eq!(bar.get_build_queue_data()[0].upgrade_name, "Ranger");
            });
        });
    }
}

#[cfg(feature = "game_client")]
#[test]
fn queued_toxin_tractor_uses_the_produced_objects_button_image() {
    use crate::fixture_content::{FixtureObject, admit_fixture_content_with_actions};
    use crate::game_logic::{
        Player, Team,
        buildings::{BuildingData, BuildingType, ProductionItem, ProductionKind},
    };
    use game_client::display::image::{Image, get_mapped_image_collection};
    use game_client::gui::{
        WindowStatus, control_bar::ControlBar, game_window::WindowEventEffects,
        window_manager::WindowManagerOwner,
    };

    let mut logic = GameLogic::new();
    admit_fixture_content_with_actions(
        &mut logic,
        &[
            FixtureObject::new("FixtureArmsDealer")
                .kind_of("STRUCTURE SELECTABLE")
                .health(1000.0)
                .field("CommandSet = FixtureArmsDealerCommandSet"),
            FixtureObject::new("GLAVehicleToxinTruck")
                .kind_of("VEHICLE SELECTABLE")
                .health(240.0)
                .field("ButtonImage = SUToxinTractor"),
        ],
        &[],
        "CommandButton Command_ConstructGLAVehicleToxinTruck\n Command = UNIT_BUILD\n Object = GLAVehicleToxinTruck\n ButtonImage = FixtureCommandArt\nEnd\n\
         CommandSet FixtureArmsDealerCommandSet\n 1 = Command_ConstructGLAVehicleToxinTruck\nEnd\n",
    );
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    let id = logic
        .create_object("FixtureArmsDealer", Team::GLA, glam::Vec3::ZERO)
        .unwrap();
    let dealer = logic.host_object_mut(id).unwrap();
    dealer.status.under_construction = false;
    dealer.construction_percent = 1.0;
    dealer.status.selected = true;
    let mut building = BuildingData::new(BuildingType::WarFactory);
    building.production_queue.push(ProductionItem {
        runtime_entry_identity: 0,
        template_name: "GLAVehicleToxinTruck".into(),
        progress: 5.0,
        total_time: 10.0,
        construction_frames: 0,
        cost: Default::default(),
        quantity_total: 1,
        quantity_produced: 0,
        kind: ProductionKind::Unit,
    });
    dealer.building_data = Some(building);
    logic.get_player_mut(0).unwrap().selected_objects = vec![id];
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(
        frame.control_bar_selection_panel().production_queue.len(),
        1
    );

    let images = get_mapped_image_collection();
    images.write().add_image(Image::with_name("SUToxinTractor"));
    let owner = WindowManagerOwner::new();
    WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            let parent = manager.create_window(None, 0, 0, 120, 80, effects).unwrap();
            parent
                .borrow_mut()
                .set_name("ControlBar.wnd:ProductionQueueWindow");
            let button = manager
                .create_window(Some(&parent), 0, 0, 40, 40, effects)
                .unwrap();
            button.borrow_mut().set_name("ControlBar.wnd:ButtonQueue01");
            let mut bar = ControlBar::new();
            frame.apply_to_control_bar(&mut bar, manager, effects);
            assert!(!parent.borrow().is_hidden());
            let button = button.borrow();
            assert!(button.get_status().contains(WindowStatus::ENABLED));
            assert_eq!(
                button
                    .get_enabled_draw_data(0)
                    .and_then(|data| data.image)
                    .as_ref()
                    .map(|image| image.name.as_str()),
                Some("SUToxinTractor"),
                "the queue uses the produced object's ButtonImage"
            );
        });
    });
    images.write().remove_image("SUToxinTractor");
}

#[test]
fn presentation_feeds_control_bar_selection_panel_health() {
    // Residual: ControlBar/WND selection panel health from PresentationFrame
    // (not stale/zero). Headless path — no WND window load required.
    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("CbSelPanel");
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        &[
            crate::fixture_content::FixtureObject::new("CbPanelUnit").kind_of("INFANTRY SELECTABLE").health(77.0).walker(),
        ],
    );
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");
    let id = logic
        .create_object("CbPanelUnit", Team::USA, glam::Vec3::new(4.0, 0.0, 5.0))
        .expect("unit");
    // The host tick re-stamps player selection from the authoritative engine
    // selection channel, so seed the selection AFTER update() — C++ selection
    // is TheInGameUI state the ControlBar reads each frame (ControlBar.cpp:1359+).
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let panel = snap.control_bar_selection_panel();
    assert!(panel.visible, "selection panel visible with selection");
    assert_eq!(panel.primary_name, "CbPanelUnit");
    assert!(
        (panel.health_current - 77.0).abs() < 0.01,
        "panel health from presentation: {}",
        panel.health_current
    );
    assert!((panel.health_maximum - 77.0).abs() < 0.01);
    assert_eq!(panel.selected_count, 1);
    assert_eq!(panel.primary_object_id, Some(id));

    // GameHUD selection panel (production host display state).
    let mut hud = crate::ui::GameHUD::new();
    snap.apply_to_game_hud(&mut hud);
    assert!(
        hud.selection_panel().has_positive_health(),
        "GameHUD selection panel must show presentation health"
    );
    assert!(
        (hud.selection_panel().health_current - 77.0).abs() < 0.01,
        "HUD panel HP {}",
        hud.selection_panel().health_current
    );

    // last_ui_state path used by engine consumers.
    let mut ui = crate::ui::GameUIState::default();
    snap.apply_to_ui_state(&mut ui);
    assert!(
        (ui.selection_panel.health_current - 77.0).abs() < 0.01,
        "last_ui_state selection panel health"
    );

    // GameClient ControlBar portrait/health strip (no OBJECT_REGISTRY).
    #[cfg(feature = "game_client")]
    {
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                // Poison live world after snapshot so a re-read would be wrong.
                if let Some(o) = logic.host_object_mut(id) {
                    o.health.current = 1.0;
                }
                snap.apply_to_control_bar(&mut bar, manager, effects);
                let (hp, max) = bar
                    .selection_panel_health()
                    .expect("ControlBar selection panel health from presentation");
                assert!(
                    (hp - 77.0).abs() < 0.01,
                    "ControlBar must keep snapshot HP 77, not live 1: {hp}"
                );
                assert!((max - 77.0).abs() < 0.01);
                assert_eq!(bar.get_portrait_state().portrait_image, "CbPanelUnit");
                assert!(bar.get_portrait_state().is_visible);
                assert_eq!(bar.get_portrait_state().selected_count, 1);
            });
        });
    }
}

/// Residual (hq-gq7n): after combat kill, PresentationFrame exposes particle
/// systems from the host registry (observe path for client / HUD).
#[test]
fn presentation_frame_observes_combat_kill_particle_systems() {
    use crate::game_logic::{CombatParticleKind, Weapon};

    // FxTank is authored startup content (GameEngine.cpp:428-458); its gun is
    // an authored WeaponSet PRIMARY (WeaponSet.cpp), never a bare instance field.
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_fixture_objects(
        &mut logic,
        // A C++ Object leaves the world only through an authored DieModule
        // (Object::onDie -> InstantDeathBehavior.cpp:150 destroyObject).
        &[crate::fixture_content::FixtureObject::new("FxTank")
            .kind_of("VEHICLE SELECTABLE")
            .health(50.0)
            .instant_death()],
    );

    let attacker = logic
        .create_object("FxTank", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("attacker");
    let victim = logic
        .create_object("FxTank", Team::GLA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("victim");

    {
        let (a, attack_events) = logic
            .host_object_and_attack_events_mut(attacker)
            .expect("attacker");
        // Wave 562: weapon must be bound before attack_target — can_attack()
        // requires weapon.is_some(); ordering weapon-after-order was a no-op.
        crate::fixture_content::arm_with_stats(
            a,
            Weapon {
                damage: 9999.0,
                range: 100.0,
                reload_time: 0.0,
                last_fire_time: 0.0,
                // Instant-hit residual (0 speed) so one update() can kill.
                projectile_speed: 0.0,
                pre_attack_delay: 0.0,
                ..Weapon::default()
            },
        );
        a.attack_target(
            victim,
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let v = logic.host_object_mut(victim).expect("victim");
        v.health.current = 5.0;
        v.health.maximum = 5.0;
    }

    // Wave 562: weapon before attack_target; instant-hit; vehicle SlowDeath
    // defers remove (~1s / 30 frames). Advance until destroy list purges.
    {
        let a = logic.host_object(attacker).expect("attacker pre");
        assert!(a.weapon.is_some(), "weapon bound before attack_target");
        assert!(a.can_attack(), "can_attack requires weapon");
        assert_eq!(a.target, Some(victim), "attack_target must set target");
    }
    for _ in 0..48 {
        logic.update();
        if logic.host_object(victim).is_none() {
            break;
        }
    }
    // SlowDeath residual may leave 0.01 HP until destroy frame; force purge once done.
    if let Some(v) = logic.host_object(victim) {
        if v.health.current <= 0.01 {
            logic.process_destroy_list();
        }
    }
    for _ in 0..8 {
        if logic.host_object(victim).is_none() {
            break;
        }
        logic.update();
        logic.process_destroy_list();
    }

    assert!(
        logic.host_object(victim).is_none()
            || logic
                .host_object(victim)
                .is_some_and(|v| v.status.destroyed || v.health.current <= 0.01),
        "victim should be lethal after combat (destroyed or SlowDeath residual)"
    );

    assert!(
        logic.combat_particles().active_count() > 0,
        "host particle registry must hold systems after kill"
    );

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        snap.has_active_particles(),
        "PresentationFrame must expose active particle systems after combat kill"
    );
    assert!(
        snap.active_particle_systems()
            .any(|p| p.kind == CombatParticleKind::DeathExplosion
                && p.template_name == "MediumExplosion"),
        "death explosion particle must be on presentation frame: {:?}",
        snap.particle_systems
            .iter()
            .map(|p| (&p.template_name, p.kind))
            .collect::<Vec<_>>()
    );
    assert!(
        snap.events
            .iter()
            .any(|e| matches!(e, PresentationEvent::ParticleSystemSpawned { .. })),
        "presentation events should include ParticleSystemSpawned"
    );
    assert!(
        snap.events.iter().any(|e| matches!(
            e,
            PresentationEvent::ObjectDestroyed { id, .. } if *id == victim
        )),
        "presentation events should include ObjectDestroyed for victim"
    );
}

/// Residual: presentation freezes InGameUI floating text + MoneyPickUp Anim2D.
#[test]
fn presentation_frame_freezes_floating_text_and_world_anim() {
    use crate::game_logic::host_money_crate::{HostMoneyCrateRegistry, MONEY_PICKUP_ANIM_TEMPLATE};
    use crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText;
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // Actual private Anim2D parser admission. The CPU fixture owns the image
    // metadata name that resolves this frame; no global collection is installed.
    let image_names = ["FixtureMoneyPickUpFrame"];
    let definitions = crate::game_logic::presentation_definitions::PresentationDefinitions::from_ordered_sources(
        &[], &[],
        &[("fixture-money-animation.ini", "Animation MoneyPickUp\nNumberImages = 1\nImage = FixtureMoneyPickUpFrame\nAnimationMode = LOOP\nAnimationDelay = 1\nEnd\n".to_string())],
        &|name| image_names.contains(&name),
    ).expect("parsed receiving MoneyPickUp template");
    assert_eq!(
        definitions
            .animation_templates()
            .find(MONEY_PICKUP_ANIM_TEMPLATE)
            .expect("resolved receiving template")
            .get_num_frames(),
        1
    );
    logic
        .admit_presentation_definitions(definitions)
        .expect("inert definition admission");
    let cfg = golden_skirmish_config("FloatPres");
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");

    // Empty residual when host has no cash events.
    let empty = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!empty.has_floating_texts());
    assert!(!empty.has_world_anims());

    let frame = logic.get_frame();
    let oil_ft = HostAutoDepositFloatingText::new(
        ObjectId(11),
        Vec3::new(1.0, 0.0, 2.0),
        100,
        (200, 200, 200),
        frame,
        false,
    );
    logic.push_residual_auto_deposit_floating_text_for_presentation(oil_ft);

    let anim = HostMoneyCrateRegistry::money_pickup_anim(
        ObjectId(21),
        ObjectId(22),
        Vec3::new(5.0, 0.0, 6.0),
        frame,
    );
    let money_ft = HostMoneyCrateRegistry::money_floating_text(
        ObjectId(21),
        ObjectId(22),
        Vec3::new(5.0, 0.0, 6.0),
        125,
        frame,
    );
    logic.push_residual_money_pickup_presentation(anim, money_ft);

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        snap.has_floating_texts(),
        "presentation must freeze host floating texts"
    );
    assert!(
        snap.has_world_anims(),
        "presentation must freeze MoneyPickUp world anim"
    );
    assert_eq!(snap.floating_texts.len(), 2);
    assert_eq!(snap.world_anims.len(), 1);
    assert_eq!(snap.world_anims[0].template, MONEY_PICKUP_ANIM_TEMPLATE);
    assert!(
        snap.floating_texts
            .iter()
            .any(|t| t.kind == PresentationFloatingTextKind::AutoDeposit && t.amount == 100)
    );
    assert!(
        snap.floating_texts
            .iter()
            .any(|t| t.kind == PresentationFloatingTextKind::MoneyCrate
                && t.amount == 125
                && t.color_rgba == (0, 255, 0, 255))
    );
    assert_eq!(snap.active_floating_texts_at(frame).len(), 2);
    assert_eq!(
        snap.active_floating_texts_at(frame + PRESENTATION_FLOATING_TEXT_TIMEOUT_FRAMES)
            .len(),
        2,
        "C++ keeps cash through the vanish window after timeout"
    );
    assert!(
        snap.active_floating_texts_at(frame + PRESENTATION_FLOATING_TEXT_TIMEOUT_FRAMES + 10)
            .is_empty(),
        "vanish window ends once fade alpha hits 0"
    );

    // Snapshot stays frozen after host clears residual registries.
    let frozen_count = snap.floating_texts.len();
    let frozen_anims = snap.world_anims.len();
    logic.clear_residual_floating_text_for_presentation();
    assert_eq!(snap.floating_texts.len(), frozen_count);
    assert_eq!(snap.world_anims.len(), frozen_anims);
    let after = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!after.has_floating_texts());
    assert!(!after.has_world_anims());

    let cash = snap
        .floating_texts()
        .iter()
        .find(|text| text.kind == PresentationFloatingTextKind::MoneyCrate)
        .expect("published money crate caption");
    assert_eq!(cash.text_key, "GUI:AddCash");
    assert_eq!(
        cash.timeout_frame,
        frame + PRESENTATION_FLOATING_TEXT_TIMEOUT_FRAMES
    );
    assert_eq!(cash.vanish_alpha_at(frame), 1.0);
    assert_eq!(cash.vanish_alpha_at(frame + 15), 0.5);
    assert_eq!(cash.color_with_vanish_alpha_at(frame + 20), (0, 255, 0, 254));
    assert_eq!(cash.lift_y_at(frame + 3), 3.0);
    let anim = &snap.world_anims()[0];
    assert_eq!(anim.z_rise_per_second, 15.0);
    assert_eq!(anim.fade_alpha_at(frame), 1.0);
    assert_eq!(anim.fade_alpha_at(frame + 119), 1.0 / 30.0);
    assert_eq!(anim.fade_alpha_at(frame + 120), 0.0);
    assert_eq!(snap.floating_texts().len(), 2);
    assert_eq!(snap.world_anims().len(), 1);
}

/// Residual: presentation freezes assist laser Line3D segments for SegLine pack.
#[test]
fn presentation_frame_freezes_laser_line3d_segments() {
    use crate::game_logic::host_base_defense::{
        PATRIOT_LASER_SEGMENTS, make_patriot_assist_lasers,
    };

    let mut logic = GameLogic::new();
    let cfg = golden_skirmish_config("LaserPres");
    logic.admit_object_ini_sources(std::iter::empty()).expect("fixture Object content admitted before NewGame");
    crate::skirmish_config::lobby_definition_tests::start_slot_skirmish(&mut logic, &cfg).expect("config");

    // Empty lasers when host has none.
    let empty = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!empty.has_active_lasers());
    assert_eq!(empty.laser_segment_count(), 0);

    // Inject residual assist lasers via public host slice mutation path:
    // push through make + internal list via active endpoint track simulation.
    let beams = make_patriot_assist_lasers(
        ObjectId(1),
        ObjectId(2),
        ObjectId(3),
        (0.0, 0.0, 5.0),
        (30.0, 0.0, 5.0),
        (60.0, 0.0, 5.0),
        logic.get_frame(),
    );
    logic.push_residual_patriot_assist_lasers_for_presentation(beams);

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        snap.has_active_lasers(),
        "presentation must freeze active assist lasers"
    );
    assert_eq!(snap.laser_beams.len(), 2);
    assert_eq!(
        snap.laser_segment_count(),
        PATRIOT_LASER_SEGMENTS as usize * 2
    );
    assert_eq!(
        snap.laser_beams[0].segments.len(),
        PATRIOT_LASER_SEGMENTS as usize
    );
    assert_eq!(
        snap.laser_beams[0].template_name,
        crate::game_logic::host_base_defense::PATRIOT_BINARY_DATA_STREAM
    );
    // Snapshot stays frozen after host clears lasers.
    let frozen_count = snap.laser_segment_count();
    logic.clear_residual_patriot_assist_lasers_for_presentation();
    assert_eq!(snap.laser_segment_count(), frozen_count);
    let after = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(!after.has_active_lasers());
}

#[test]
fn projectile_render_input_from_tank_shell() {
    let mut p = PresentationProjectile {
        id: ObjectId(7),
        position: Vec3::new(1.0, 2.0, 3.0),
        velocity: Vec3::new(10.0, 0.0, 0.0),
        target_position: Vec3::new(20.0, 2.0, 3.0),
        shooter_id: ObjectId(1),
        target_id: None,
        damage: 5.0,
        lifetime: 0.1,
        max_lifetime: 2.0,
        is_homing: false,
        projectile_object_name: "GenericTankShell".into(),
        model_key: String::new(),
        model_hidden: false,

        exhaust_name: String::new(),
    };
    let input = ProjectileRenderInput::from_presentation(&p).expect("mesh key");
    assert_eq!(input.model_key.to_ascii_lowercase(), "pmgntankshell");
    let m = input.world_matrix();
    let t = m.w_axis.truncate();
    assert!((t - p.position).length() < 1e-3);

    p.model_hidden = true;
    assert!(ProjectileRenderInput::from_presentation(&p).is_none());
}

#[test]
fn hitscan_projectile_has_no_mesh_input() {
    let p = PresentationProjectile {
        id: ObjectId(8),
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        target_position: Vec3::X,
        shooter_id: ObjectId(1),
        target_id: None,
        damage: 1.0,
        lifetime: 0.0,
        max_lifetime: 1.0,
        is_homing: false,
        projectile_object_name: String::new(),
        model_key: String::new(),
        model_hidden: false,

        exhaust_name: String::new(),
    };
    assert!(ProjectileRenderInput::from_presentation(&p).is_none());
}

#[test]
fn weapon_laser_presentation_freezes_laser_name() {
    let l = crate::game_logic::host_weapon_laser::ResidualWeaponLaser::new(
        "PointDefenseLaserBeam",
        ObjectId(1),
        Some(ObjectId(2)),
        (0.0, 5.0, 0.0),
        (20.0, 5.0, 10.0),
        0,
    );
    let beam = PresentationLaserBeam::from_weapon_laser(&l, 0, 0.0, false);
    assert_eq!(beam.kind, PresentationLaserKind::WeaponLaser);
    assert_eq!(beam.template_name, "PointDefenseLaserBeam");
    assert!(beam.laser_bone_name.is_empty() || beam.laser_bone_name == "LASER");
    assert!(!beam.segments.is_empty());

    let l2 = crate::game_logic::host_weapon_laser::ResidualWeaponLaser::with_bone(
        "PointDefenseLaserBeam",
        "LASER",
        ObjectId(1),
        Some(ObjectId(2)),
        (0.0, 5.0, 0.0),
        (20.0, 5.0, 10.0),
        0,
    );
    let beam2 = PresentationLaserBeam::from_weapon_laser(&l2, 1, 0.0, false);
    assert_eq!(beam2.laser_bone_name, "LASER");
}

/// C++ isPowerCurrentlyInUse inverts remote detonate when charge count is 0.
#[test]
fn burton_detonate_button_gray_without_remote_charges() {
    use crate::game_logic::Team;
    use crate::presentation_frame::PresentationFrame;

    let mut logic = crate::game_logic::GameLogic::new();
    // CommandButton.ini / SpecialPower.ini / CommandSet.ini rows, admitted with the
    // world's startup content (GameEngine.cpp:428-458).
    crate::fixture_content::admit_retail_remote_c4_with_actions(
        &mut logic,
        "SpecialPower SpecialAbilityColonelBurtonRemoteCharges\n Enum = SPECIAL_REMOTE_CHARGES\n ReloadTime = 0\n PublicTimer = No\nEnd\nCommandButton Command_ColonelBurtonDetonateCharges\n Command = SPECIAL_POWER\n SpecialPower = SpecialAbilityColonelBurtonRemoteCharges\n Options = NEED_SPECIAL_POWER_SCIENCE OK_FOR_MULTI_SELECT\nEnd\nCommandButton Command_Stop\n Command = STOP\nEnd\nCommandSet AmericaInfantryColonelBurtonCommandSet\n 6 = Command_ColonelBurtonDetonateCharges\n 14 = Command_Stop\nEnd\n",
    );
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "USA", true));
    let burton_id = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("burton");
    if let Some(o) = logic.host_object_mut(burton_id) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![burton_id];
    }
    // A remote-charge-named stray with only a generic producer bond is not a
    // live special object — SpecialAbilityUpdate.cpp:546-558 counts the real
    // planted charges (mine_data bond), not producer attribution.
    let impostor = logic
        .create_object("RemoteC4Charge", Team::USA, glam::Vec3::new(8.0, 0.0, 0.0))
        .unwrap();
    logic.host_object_mut(impostor).unwrap().producer_id = Some(burton_id);

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    // Retail authored slot 6 (CommandSet.ini AmericaInfantryColonelBurtonCommandSet):
    // Command_ColonelBurtonDetonateCharges. C++ grays it via
    // SpecialAbilityUpdate::isPowerCurrentlyInUse inverting SPECIAL_REMOTE_CHARGES
    // at zero special objects (SpecialAbilityUpdate.cpp:546-558).
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| !c.enabled),
        "a producer-attributed stray must not enable ColonelBurtonDetonateCharges: {:?}",
        cmds.iter()
            .map(|c| (c.command_name.as_str(), c.enabled))
            .collect::<Vec<_>>()
    );

    // Clear the stray's generic producer so the positive check below is an
    // independent regression on the real placement bond alone.
    logic.host_object_mut(impostor).unwrap().producer_id = None;
    let charge = logic
        .place_remote_demo_charge(
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 0.0),
            Some(burton_id),
            None,
        )
        .expect("charge");
    logic.host_object_mut(charge).unwrap().producer_id = None;
    // Rebuild the frame for local player 0.
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| c.enabled),
        "planted remote charge must enable detonate"
    );

    assert_eq!(
        logic
            .detonate_remote_demo_charges(&[burton_id])
            .unwrap(),
        1
    );
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| !c.enabled),
        "detonating the only charge must re-gray the button"
    );

    // C++ updateContextMultiSelect: the button enables when any selected
    // planter still owns a live charge.
    let burton2_id = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(4.0, 0.0, 0.0),
        )
        .expect("second burton");
    logic.host_object_mut(burton2_id).unwrap().status.selected = true;
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![burton_id, burton2_id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| !c.enabled),
        "multi-select without a live charge stays gray"
    );

    let charge2 = logic
        .place_remote_demo_charge(
            Team::USA,
            glam::Vec3::new(9.0, 0.0, 0.0),
            Some(burton2_id),
            None,
        )
        .expect("second charge");
    logic.host_object_mut(charge2).unwrap().producer_id = None;
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let detonate = cmds.iter().find(|c| {
        c.command_name
            .eq_ignore_ascii_case("Command_ColonelBurtonDetonateCharges")
    });
    assert!(
        detonate.is_some_and(|c| c.enabled),
        "any selected planter with a live charge enables detonate"
    );
}

#[test]
fn complete_events_do_not_invent_unit_ready_upgrade_building_sfx() {
    let mut snap = PresentationFrame::try_build_from_logic(&mut GameLogic::new(), 0).unwrap();
    snap.events.push(PresentationEvent::ConstructionComplete {
        id: ObjectId(1),
        template: "AmericaBarracks".into(),
    });
    snap.events.push(PresentationEvent::UpgradeComplete {
        name: "Upgrade_AmericaRangerCaptureBuilding".into(),
        player_id: 0,
        team: Team::USA,
        units_affected: 1,
    });
    snap.events.push(PresentationEvent::ProductionComplete {
        producer: ObjectId(1),
        template: "AmericaInfantryRanger".into(),
        spawned: ObjectId(2),
    });
    let names: Vec<String> = snap
        .collect_audio_events()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert!(
        names
            .iter()
            .all(|n| n != "BuildingComplete" && n != "UnitReady" && n != "UpgradeComplete"),
        "invented complete SFX: {names:?}"
    );
}
#[test]
fn heal_and_attack_writes_never_invent_heal_or_fire_sfx() {
    // C++ plays no SFX per heal/damage HP write and none on an attack order:
    // the only retail heal sound is CrateHeal via HealCrateCollide
    // (HealCrateCollide.cpp:36-38, MiscAudio::m_crateHeal, dispatched by the
    // crate pickup path), and per-shot audio is the weapon's authored
    // FireSound via FiringTracker::shotFired (FiringTracker.cpp:144-155).
    // Per-frame "UnitHeal" mapping used to queue x26k dead ERR(no-info)
    // tokens in the windowed drive.
    let mut snap = PresentationFrame::try_build_from_logic(&mut GameLogic::new(), 0).unwrap();
    snap.events.push(PresentationEvent::HealApplied {
        target: ObjectId(1),
        health: 50.0,
    });
    snap.events.push(PresentationEvent::HealApplied {
        target: ObjectId(1),
        health: 55.0,
    });
    snap.events.push(PresentationEvent::DamageApplied {
        target: ObjectId(2),
        amount: 5.0,
        source: Some(ObjectId(1)),
        destroyed: false,
    });
    snap.events.push(PresentationEvent::AttackTargeted {
        attacker: ObjectId(1),
        target: Some(ObjectId(2)),
    });
    let names: Vec<String> = snap
        .collect_audio_events()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert!(
        names.iter().all(|n| n != "UnitHeal" && n != "WeaponFire"),
        "invented heal/fire SFX: {names:?}"
    );
}

#[test]
fn capture_building_button_uses_ready_and_in_use() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    ranger.capture_power = crate::game_logic::CapturePowerKind::Ranger;
    logic
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let id = logic
        .create_object("AmericaInfantryRanger", Team::USA, glam::Vec3::ZERO)
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }

    let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let cmds = frame.unit_command_buttons();
    let capture = cmds
        .iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("capture"))
        .expect("capture button");
    assert_eq!(
        capture.enabled,
        frame
            .objects
            .iter()
            .find(|o| o.id == id)
            .unwrap()
            .capture_power_ready,
        "button must follow capture_power_ready"
    );

    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_using_ability(true);
    }
    let busy = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let busy_btn = busy
        .unit_command_buttons()
        .into_iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("capture"))
        .expect("capture button while using ability");
    assert!(!busy_btn.enabled, "in-use capture must be gray");
}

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
    logic.templates.insert("AmericaInfantryRanger".into(), t);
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
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::Barracks));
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
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .templates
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
        o.occupants.push(rid);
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
fn special_power_buttons_disabled_on_cooldown_or_in_use() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut puc = ThingTemplate::new("AmericaParticleCannonUplink");
    author_retail_command_set(&logic, &mut puc);
    puc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(4000.0);
    logic
        .templates
        .insert("AmericaParticleCannonUplink".into(), puc);
    let id = logic
        .create_object("AmericaParticleCannonUplink", Team::USA, glam::Vec3::ZERO)
        .expect("puc");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.status.selected = true;
        o.special_power_ready = false;
        o.special_power_cooldown_remaining = 45.0;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cold = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let fire = cold
        .iter()
        .find(|c| {
            c.command_name
                .to_ascii_lowercase()
                .contains("particleuplink")
        })
        .expect("PUC fire button");
    assert!(!fire.enabled, "cooldown PUC must be gray: {:?}", cold);

    if let Some(o) = logic.host_object_mut(id) {
        o.special_power_ready = true;
        o.special_power_cooldown_remaining = 0.0;
        o.set_status_using_ability(true);
    }
    let busy = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let busy_fire = busy
        .iter()
        .find(|c| {
            c.command_name
                .to_ascii_lowercase()
                .contains("particleuplink")
        })
        .expect("PUC fire while in use");
    assert!(!busy_fire.enabled, "in-use PUC must be gray");

    if let Some(o) = logic.host_object_mut(id) {
        o.set_status_using_ability(false);
    }
    let ready = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let ready_fire = ready
        .iter()
        .find(|c| {
            c.command_name
                .to_ascii_lowercase()
                .contains("particleuplink")
        })
        .expect("PUC fire when ready");
    assert!(ready_fire.enabled, "ready PUC must be clickable");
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
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut ranger);
    ranger
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .templates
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
        o.occupants.push(rid);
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
    logic.templates.insert("AmericaInfantryRanger".into(), t);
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
fn leftover_control_bar_override_hides_and_replaces_strip_slots() {
    const FIXTURE_SET: &str = "FixtureOverrideRangerCommandSet";
    const FIXTURE_TEMPLATE: &str = "FixtureOverrideRanger";
    // Admit the actual authored Ranger slots under a private definition name.
    // The explicit Object override below selects this set; no template-name
    // residual fallback participates in the test.
    let mut logic = GameLogic::new();
    logic.edit_own_command_definitions_for_test(|_, manager| {
        let set = manager.new_command_set(FIXTURE_SET.into());
        for (slot, command) in [
            (0, "Command_AmericaRangerCaptureBuilding"),
            (1, "Command_AmericaRangerSwitchToMachineGun"),
            (3, "Command_AmericaRangerSwitchToFlagBangGrenades"),
            (10, "Command_AttackMove"),
            (12, "Command_Guard"),
            (13, "Command_Stop"),
        ] {
            set.set_button_at_position(slot, command.into())
                .expect("authored Ranger slot");
        }
        assert!(manager.find_command_set_resolved(FIXTURE_SET).is_some());
    });
    // Controlling-player provenance: C++ evaluateContextUI populates only the
    // local player's selection (ControlBar.cpp:1359-1580).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new(FIXTURE_TEMPLATE);
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic.templates.insert(FIXTURE_TEMPLATE.into(), t);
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
    assert_eq!(baseline_frame.objects[0].command_set_name, FIXTURE_SET);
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
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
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
        .templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    author_retail_command_set(&logic, &mut humvee);
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(240.0);
    logic
        .templates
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
        .control_bar_selection_panel()
        .primary_object_id
        .unwrap();
    let other = if primary == first { second } else { first };
    frame
        .objects
        .iter_mut()
        .find(|o| o.id == primary)
        .unwrap()
        .moving = true;
    frame
        .objects
        .iter_mut()
        .find(|o| o.id == other)
        .unwrap()
        .moving = false;

    let mut both_moving = frame.clone();
    both_moving
        .objects
        .iter_mut()
        .find(|o| o.id == other)
        .unwrap()
        .moving = true;
    let mut unmanned = frame.clone();
    unmanned
        .objects
        .iter_mut()
        .find(|o| o.id == other)
        .unwrap()
        .disabled_unmanned = true;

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

#[test]
fn command_availability_hides_script_unsellable() {
    let mut logic = GameLogic::new();
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.set_script_unsellable(true);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    assert!(
        !cmds
            .iter()
            .any(|c| c.command_name.eq_ignore_ascii_case("Command_Sell")),
        "SCRIPT_UNSELLABLE must hide Sell in the completed frame: {:?}",
        cmds
    );
}

#[test]
fn leftover_wnd_stamps_single_use_subdued_and_unsellable() {
    let mut logic = GameLogic::new();
    // C++ setPortraitByObject / WND stamping runs on the local player's
    // selected object (ControlBar.cpp:2567+); a playerless world has no analog.
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some((o, health_events)) = logic.host_object_and_health_events_mut(id) {
        o.status.selected = true;
        o.mark_single_use_command_used();
        o.set_disabled_subdued(
            true,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_script_unsellable(true);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let ro = frame.objects.iter().find(|o| o.id == id).expect("ro");
    assert!(ro.single_use_command_used);
    assert!(ro.disabled_subdued);
    assert!(ro.script_unsellable);

    let owner = game_client::gui::window_manager::WindowManagerOwner::new();
    game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.with_manager(|manager| {
            let mut bar = game_client::gui::control_bar::ControlBar::new();
            frame.apply_to_control_bar(&mut bar, manager, effects);
            let residual = bar.presentation_availability();
            assert!(
                residual.single_use_used,
                "leftover WND must stamp SINGLE_USE"
            );
            assert!(residual.disabled_subdued, "leftover WND must stamp SUBDUED");
            assert!(
                residual.script_unsellable,
                "leftover WND must stamp SCRIPT_UNSELLABLE"
            );
        });
    });
}

#[test]
fn leftover_strip_single_use_restricts_whole_strip() {
    let mut logic = GameLogic::new();
    // C++ hasSingleUseCommandBeenUsed restriction runs on the local player's
    // selection (ControlBarCommand.cpp:1033-1036).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    author_retail_command_set(&logic, &mut tb);
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.mark_single_use_command_used();
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let named: Vec<_> = cmds.iter().filter(|c| !c.command_name.is_empty()).collect();
    assert!(
        !named.is_empty(),
        "single-use barracks must still show named cameos: {:?}",
        cmds
    );
    assert!(
        named.iter().all(|c| !c.enabled),
        "nuke-truck SINGLE_USE greys the whole leftover strip: {:?}",
        named
    );
}

#[test]
fn leftover_strip_subdued_restricts_sell_and_evacuate() {
    let mut logic = GameLogic::new();
    // C++ DISABLED_SUBDUED sell/evacuate restrictions run on the local player's
    // selection (ControlBarCommand.cpp:1164-1165, 1368-1369).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut barracks = ThingTemplate::new("AmericaBarracks");
    author_retail_command_set(&logic, &mut barracks);
    barracks
        .set_health(1000.0)
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), barracks);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some((o, health_events)) = logic.host_object_and_health_events_mut(id) {
        o.status.selected = true;
        o.set_disabled_subdued(
            true,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let sell = cmds
        .iter()
        .find(|c| c.command_name.eq_ignore_ascii_case("Command_Sell"));
    assert!(
        sell.is_some_and(|c| !c.enabled),
        "SUBDUED must grey Sell: {:?}",
        cmds
    );

    let mut humvee = ThingTemplate::new("AmericaVehicleHumvee");
    author_retail_command_set(&logic, &mut humvee);
    humvee
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Transport)
        .set_health(200.0);
    logic
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let tid = logic
        .create_object(
            "AmericaVehicleHumvee",
            Team::USA,
            glam::Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("t");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = false;
    }
    if let Some((o, health_events)) = logic.host_object_and_health_events_mut(tid) {
        o.status.selected = true;
        o.set_disabled_subdued(
            true,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.occupants = vec![ObjectId(9001), ObjectId(9002)];
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![tid];
    }
    let evac_cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let evac = evac_cmds
        .iter()
        .find(|c| c.command_name.to_ascii_lowercase().contains("evacuate"));
    assert!(
        evac.is_some_and(|c| !c.enabled),
        "SUBDUED must grey Evacuate: {:?}",
        evac_cmds
    );
}

#[test]
fn ocl_timer_selection_hides_command_set_strip() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("AmericaSupplyDropZone");
    t.set_health(1000.0)
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaSupplyDropZone".into(), t);
    let id = logic
        .create_object("AmericaSupplyDropZone", Team::USA, glam::Vec3::ZERO)
        .expect("zone");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.status.selected = true;
        o.set_command_set_override(Some("AmericaInfantryRangerCommandSet".into()));
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    if let Some(ro) = frame.objects.iter_mut().find(|o| o.id == id) {
        ro.ocl_timer_seconds = 45;
    }
    let cmds = frame.unit_command_buttons();
    let names: Vec<_> = cmds.iter().map(|c| c.command_name.as_str()).collect();
    assert!(
        names.iter().any(|n| n.eq_ignore_ascii_case("Command_Sell")),
        "OCL timer must expose Sell, got {:?}",
        names
    );
    assert!(
        !names.iter().any(|n| {
            n.contains("Ranger")
                || n.contains("AttackMove")
                || n.eq_ignore_ascii_case("Command_Stop")
        }),
        "OCL timer must hide CommandSet strip, got {:?}",
        names
    );
}

#[test]
fn under_construction_keeps_cancel_when_script_disabled() {
    // C++ populateUnderConstruction is its own context — SCRIPT_DISABLED
    // must not wipe CancelConstruction the way CommandSet does.
    use crate::game_logic::{
        KindOf, Player, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    // Controlling-player provenance: C++ populateUnderConstruction runs on a
    // locally-owned building (Object::getControllingPlayer); a playerless
    // fixture is not that world.
    logic.add_player(Player::new(0, crate::game_logic::Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0)
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object_for_player("AmericaBarracks", 0, glam::Vec3::ZERO)
        .expect("b");
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.building_data = Some(BuildingData::new(BuildingType::Barracks));
        o.status.selected = true;
        o.status.under_construction = true;
        o.construction_percent = 0.4;
        o.set_script_disabled_with_partition_owner(true, fixture_partition);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    assert!(
        cmds.iter().any(|c| {
            c.command_name
                .eq_ignore_ascii_case("Command_CancelConstruction")
                && c.enabled
        }),
        "UC Cancel must survive SCRIPT_DISABLED: {:?}",
        cmds
    );
}

#[test]
fn empty_transport_exit_slot_starts_disabled() {
    // C++ doTransportInventoryUI winEnable(FALSE) until an occupant binds.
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
        .templates
        .insert("AmericaVehicleHumvee".into(), humvee);
    let hid = logic
        .create_object("AmericaVehicleHumvee", Team::USA, glam::Vec3::ZERO)
        .expect("humvee");
    if let Some(o) = logic.host_object_mut(hid) {
        o.status.selected = true;
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![hid];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let exits: Vec<_> = cmds
        .iter()
        .filter(|c| {
            let n = c.command_name.to_ascii_lowercase();
            (n.contains("exit") || n.contains("transport"))
                && !n.contains("evacuate")
                && !n.contains("beacon")
        })
        .collect();
    assert!(
        !exits.is_empty()
            && exits
                .iter()
                .all(|c| !c.enabled && c.exit_object_id.is_none()),
        "empty EXIT_CONTAINER must stay disabled: {:?}",
        cmds
    );
}

#[test]
fn empty_command_set_garrison_builds_structure_inventory() {
    use crate::game_logic::{
        KindOf, Player, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = GameLogic::new();
    // C++ ControlBar.cpp:1850-1865 — StructureInventory context runs on the
    // local player's selected garrisonable structure.
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("CivilianEmptyCommandSetBunker");
    tb.set_health(800.0)
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic
        .templates
        .insert("CivilianEmptyCommandSetBunker".into(), tb);
    let mut tu = ThingTemplate::new("InventoryRanger");
    tu.set_health(100.0)
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable);
    logic.templates.insert("InventoryRanger".into(), tu);
    let bunker = logic
        .create_object("CivilianEmptyCommandSetBunker", Team::USA, glam::Vec3::ZERO)
        .expect("bunker");
    let ranger = logic
        .create_object("InventoryRanger", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(bunker) {
        o.status.under_construction = false;
        o.construction_percent = 1.0;
        o.status.selected = true;
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.garrisoned_units.push(ranger);
        o.building_data = Some(bd);
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![bunker];
    }
    let cmds = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap().unit_command_buttons();
    let names: Vec<_> = cmds.iter().map(|c| c.command_name.as_str()).collect();
    assert_eq!(
        cmds.len(),
        14,
        "inventory rebuilds 14 WND slots: {:?}",
        names
    );
    assert!(
        names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_StructureExit")),
        "empty-CommandSet garrison must rebuild StructureExit: {:?}",
        names
    );
    assert!(
        names.iter().any(|n| n.eq_ignore_ascii_case("Command_Stop")),
        "inventory must include Stop: {:?}",
        names
    );
    assert!(
        names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Command_Evacuate")),
        "inventory must include Evacuate: {:?}",
        names
    );
    assert_eq!(
        names.get(10).copied().unwrap_or(""),
        "Command_Stop",
        "Stop is slot 10: {:?}",
        names
    );
    assert_eq!(
        names.get(11).copied().unwrap_or(""),
        "Command_Evacuate",
        "Evacuate is slot 11: {:?}",
        names
    );
}
