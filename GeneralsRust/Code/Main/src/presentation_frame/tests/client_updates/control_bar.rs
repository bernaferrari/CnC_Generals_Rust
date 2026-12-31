use super::*;

#[test]
fn command_availability_hides_script_unsellable() {
    let mut logic = GameLogic::new();
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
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
fn wnd_stamps_single_use_subdued_and_unsellable() {
    let mut logic = GameLogic::new();
    // C++ setPortraitByObject / WND stamping runs on the local player's
    // selected object (ControlBar.cpp:2567+); a playerless world has no analog.
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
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
    assert!(ro.commands.single_use_command_used);
    assert!(ro.disables.subdued);
    assert!(ro.construction.script_unsellable);

    #[cfg(feature = "game_client")]
    {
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
}

#[test]
fn strip_single_use_restricts_whole_strip() {
    let mut logic = GameLogic::new();
    // C++ hasSingleUseCommandBeenUsed restriction runs on the local player's
    // selection (ControlBarCommand.cpp:1033-1036).
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let mut tb = ThingTemplate::new("AmericaBarracks");
    author_retail_command_set(&logic, &mut tb);
    tb.set_health(1000.0);
    tb.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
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
fn strip_subdued_restricts_sell_and_evacuate() {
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
    logic.definitions.templates.insert("AmericaBarracks".into(), barracks);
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
        .definitions.templates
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
        o.transit.occupants = vec![ObjectId(9001), ObjectId(9002)];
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
    logic.definitions.templates.insert("AmericaSupplyDropZone".into(), t);
    let id = logic
        .create_object("AmericaSupplyDropZone", Team::USA, glam::Vec3::ZERO)
        .expect("zone");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.status.selected = true;
        o.set_command_set_override(Some("AmericaInfantryRangerCommandSet".into()));
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.selected_objects = vec![id];
    }
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    if let Some(ro) = frame.objects.iter_mut().find(|o| o.id == id) {
        ro.indicators.ocl_timer_seconds = 45;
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
    logic.definitions.templates.insert("AmericaBarracks".into(), tb);
    let id = logic
        .create_object_for_player("AmericaBarracks", 0, glam::Vec3::ZERO)
        .expect("b");
    if let Some((o, fixture_partition)) = logic.host_object_and_partition_mut(id) {
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::Barracks)));
        o.status.selected = true;
        o.status.under_construction = true;
        o.work.construction.percent = 0.4;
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
        .definitions.templates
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
        .definitions.templates
        .insert("CivilianEmptyCommandSetBunker".into(), tb);
    let mut tu = ThingTemplate::new("InventoryRanger");
    tu.set_health(100.0)
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("InventoryRanger".into(), tu);
    let bunker = logic
        .create_object("CivilianEmptyCommandSetBunker", Team::USA, glam::Vec3::ZERO)
        .expect("bunker");
    let ranger = logic
        .create_object("InventoryRanger", Team::USA, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("ranger");
    if let Some(o) = logic.host_object_mut(bunker) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.status.selected = true;
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.garrisoned_units.push(ranger);
        o.work.building_data = Some(Box::new(bd));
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
