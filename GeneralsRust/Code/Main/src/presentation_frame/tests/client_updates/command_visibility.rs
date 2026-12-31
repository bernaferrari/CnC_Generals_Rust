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
    logic.definitions.templates.insert("HudIdUnit".into(), t);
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
        o.active_body_ledger.health.current = 3.0;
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
            .filter(|o| !o.destroyed && !o.construction.sold)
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
    hud.set_show_selection_health(true);
    snap.apply_to_game_hud_with_selection(&mut hud, ui.selected_unit_infos.clone());
    assert!(std::ptr::eq(
        hud.selected_unit_infos(),
        ui.selected_unit_infos.as_ref()
    ));
    assert!(std::sync::Arc::ptr_eq(
        &ui.selection_panel.unit_infos,
        &ui.selected_unit_infos
    ));
    assert!(std::sync::Arc::ptr_eq(
        &hud.selection_panel().unit_infos,
        &ui.selected_unit_infos
    ));
    hud.set_show_selection_health(false);
    snap.apply_to_game_hud_with_selection(&mut hud, ui.selected_unit_infos.clone());
    assert_eq!(hud.selected_unit_ids(), &[id]);
    assert_eq!(hud.selection_panel().health_current, 0.0);
    assert_eq!(hud.selected_unit_infos()[0].health_current, 0.0);
    assert!(!std::sync::Arc::ptr_eq(
        &hud.selection_panel().unit_infos,
        &ui.selected_unit_infos
    ));
    assert_eq!(ui.selected_unit_infos[0].health_current, 100.0);
    assert_eq!(ui.selection_panel.health_current, 100.0);
    assert_eq!(snap.control_bar_selection_panel().health_current, 100.0);
}

#[test]
fn camera_fade_is_frozen_from_the_receiving_interpreter() {
    use generals_sim::scripting::frame::{ScriptFade, TFade};
    let mut logic = GameLogic::new();
    logic.script_interpreter().unwrap().frame_mut().fade =
        ScriptFade::start(TFade::Multiply, 0.5, 1.0, 10, 0, 10);
    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    logic.script_interpreter().unwrap().frame_mut().fade = ScriptFade::default();
    let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(snap.camera.fade.fade, 4);
    assert_eq!(snap.camera.fade.intensity, 0.5);
    assert_eq!(snap.camera.fade.diffuse, 0xff7f_7f7f);
    assert_eq!(next.camera.fade.fade, 0);
}

#[test]
fn minimap_uses_fixed_map_bounds_while_visibility_and_queue_change() {
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("Producer");
    template.set_health(100.0);
    logic
        .definitions
        .templates
        .insert(template.name.clone(), template);
    logic
        .create_object("Producer", Team::USA, Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut visible = frame.objects[0].clone();
    visible.position = Vec3::ZERO;
    visible.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::Clear;
    let mut hidden = visible.clone();
    hidden.id = ObjectId(700);
    hidden.position = Vec3::new(20.0, 0.0, 0.0);
    hidden.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::Fogged;
    hidden.construction.under_construction = true;
    hidden.construction.construction_percent = 0.25;
    hidden.production.queue = (0..20)
        .map(|i| PresentationProductionItem {
            runtime_entry_identity: 0,
            template_name: format!("Tank{i}"),
            progress: 1.0,
            total_time: 2.0,
            cost_supplies: 100,
            is_upgrade: false,
            progress_ratio: 0.5,
        })
        .collect();
    let mut sold = visible.clone();
    sold.id = ObjectId(701);
    sold.position.x = 100.0;
    sold.construction.sold = true;
    frame.objects.clear();
    frame.objects.extend([visible, sold, hidden]);
    frame.world_env.world_min = [-10.0, 0.0, -30.0];
    frame.world_env.world_max = [50.0, 0.0, 10.0];
    frame.messages.beacons = vec![Vec3::new(5.0, 0.0, 0.0)];

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.minimap_unit_dots.len(), 1);
    let dot = ui.minimap_unit_dots[0].position;
    assert_eq!((dot.x, dot.y), (10.0 / 60.0, 0.75));
    let rows = frame.hud_minimap_units();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].1, rows[0].2), (dot.x, dot.y));
    assert_eq!(ui.minimap_beacons[0].position.x, 0.25);
    assert_eq!(ui.minimap_beacons[0].position.y, 0.75);
    let beacon = ui.minimap_beacons[0].position;
    assert_eq!(ui.build_queue.len(), 16);
    assert_eq!(ui.build_queue[0].time_remaining, 22.5);
    assert_eq!(ui.build_queue[15].template_name, "Tank14");

    frame.objects.clear();
    frame.apply_to_ui_state(&mut ui);
    assert!(ui.build_queue.is_empty() && ui.minimap_unit_dots.is_empty());
    assert_eq!(ui.minimap_beacons[0].position, beacon);
}

#[test]
fn path_and_beacon_presentation() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut t = ThingTemplate::new("PathUnit");
    t.set_health(100.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("PathUnit".into(), t);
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
    assert_eq!(frame.messages.new_beacons.len(), 1);
    assert!((frame.messages.new_beacons[0].x - 12.0).abs() < 0.01);

    let mut ui = crate::ui::GameUIState::default();
    frame.apply_to_ui_state(&mut ui);
    assert_eq!(ui.new_beacons.len(), 1);
}

#[test]
fn unit_command_cancel_upgrade_when_researching() {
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
    logic.definitions.templates.insert("AmericaBarracks".into(), bar);
    let bid = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("barracks");
    if let Some(o) = logic.host_object_mut(bid) {
        o.work.building_data = Some(Box::new(crate::game_logic::BuildingData::new(
            crate::game_logic::buildings::BuildingType::Barracks,
        )));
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
fn structure_exposes_command_sell() {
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
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object("AmericaBarracks", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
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
        o.work.construction.percent = 0.4;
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
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object_for_player("AmericaBarracks", 0, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
        o.status.selected = true;
        o.status.disabled.emp = true;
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
    logic.definitions.templates.insert("AmericaPowerPlant".into(), tb);
    let id = logic
        .create_object("AmericaPowerPlant", Team::USA, glam::Vec3::ZERO)
        .expect("b");
    if let Some(o) = logic.host_object_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::PowerPlant)));
        o.status.selected = true;
        o.status.disabled.emp = true;
        o.status.disabled.underpowered = true;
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
    logic.definitions.templates.insert("AmericaVehicleChinook".into(), t);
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
    logic.definitions.templates.insert("AmericaCommandCenter".into(), tb);
    let id = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .expect("cc");
    if let Some(o) = logic.host_object_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::CommandCenter)));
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
    logic.definitions.templates.insert("AmericaWarFactory".into(), tb);
    let mut hidden = ThingTemplate::new("AmericaTankCrusader");
    hidden.construction.buildable_status = BSTATUS_ONLY_BY_AI;
    hidden.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), hidden);
    let id = logic
        .create_object("AmericaWarFactory", Team::USA, glam::Vec3::ZERO)
        .expect("wf");
    if let Some(o) = logic.host_object_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::WarFactory)));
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

#[test]
fn presentation_feeds_unit_command_panel_buttons() {
    use crate::game_logic::{
        KindOf, Player, Team, ThingTemplate,
        buildings::{BuildingData, BuildingType},
    };
    let mut logic = crate::game_logic::GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tu = ThingTemplate::new("AmericaInfantryRanger");
    author_retail_command_set(&logic, &mut tu);
    tu.set_health(120.0);
    tu.add_kind_of(KindOf::Infantry);
    tu.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), tu);
    let mut tb = ThingTemplate::new("AmericaBarracks");
    author_retail_command_set(&logic, &mut tb);
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure);
    tb.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
    let ranger = logic
        .create_object_for_player(
            "AmericaInfantryRanger",
            0,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("r");
    let barracks = logic
        .create_object_for_player(
            "AmericaBarracks",
            0,
            glam::Vec3::new(30.0, 0.0, 0.0),
        )
        .expect("b");
    if let Some(o) = logic.host_object_mut(ranger) {
        // Minimal weapon residual so has_weapon freezes true.
        o.armament.weapon = Some(crate::game_logic::Weapon {
            damage: 10.0,
            range: 100.0,
            ..crate::game_logic::Weapon::default()
        });
    }
    logic.select_objects(0, vec![ranger]);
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
        o.work.construction.percent = 1.0;
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
    }
    logic.select_objects(0, vec![barracks]);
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
fn unit_command_exposes_deploy_for_sentry() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut t = ThingTemplate::new("AmericaVehicleSentryDrone");
    author_retail_command_set(&logic, &mut t);
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic
        .definitions.templates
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
fn presentation_applies_unit_commands_to_game_hud() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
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
