use super::*;

#[test]
fn presentation_event_dedup_resets_when_world_epoch_changes() {
    let mut hud = GameHUD::new();
    hud.prepare_presentation_world(1);
    assert!(hud.begin_presentation_event_apply(0));
    assert!(!hud.begin_presentation_event_apply(0));

    hud.prepare_presentation_world(2);
    assert!(hud.begin_presentation_event_apply(0));
    assert!(!hud.begin_presentation_event_apply(0));
}
use crate::ui::UIEvent;

#[test]
fn test_resource_state() {
    let resources = ResourceState::default();
    assert_eq!(resources.credits, 10000);
    assert!(resources.power > 0);
}

#[test]
fn test_minimap_coordinates() {
    let minimap = MiniMap::new(100, 100, 167, 152);

    // Test click within minimap bounds
    let world_coords = minimap.world_coords_from_click(150, 150);
    assert!(world_coords.is_some());

    // Test click outside minimap bounds
    let world_coords = minimap.world_coords_from_click(50, 50);
    assert!(world_coords.is_none());
}

#[test]
fn test_construction_queue() {
    let mut panel = ConstructionPanel::new(0, 0);
    assert!(panel.building_queue.is_empty());

    panel.add_to_queue("Barracks", "Barracks", 600, 10.0);
    assert_eq!(panel.building_queue.len(), 1);
    assert_eq!(panel.building_queue[0].item_name, "Barracks");
}

#[test]
fn test_resource_display() {
    let mut display = ResourceDisplay::new(0, 0);
    display.update_resources(5000, 30, 60);

    assert_eq!(display.resources.credits, 5000);
    assert_eq!(display.get_power_percentage(), 0.5);
    assert!(!display.is_power_low());

    display.update_resources(5000, 15, 60);
    assert!(display.is_power_low());
}

#[test]
fn game_hud_does_not_invent_game_started_or_power_low_overlay() {
    // Scan only the production slice: this test's own assertion literals
    // live in the same file and would self-match a whole-file include_str
    // (same reason construction_panel_does_not_invent_faction_cameos
    // splits at #[cfg(test)]).

    let mut hud = GameHUD::new();
    hud.initialize().expect("initialize");
    assert!(
        hud.messages.is_empty(),
        "initialize must not queue an overlay toast"
    );
    hud.update_resources(5000, 0, 1);
    assert!(
        hud.messages.is_empty(),
        "update_resources must not queue a power-low overlay toast"
    );
}

#[test]
fn construction_panel_does_not_invent_faction_cameos() {
    // Scan only the production slice: this test's own assertion literals
    // live in the same file and would self-match a whole-file include_str.

    let mut china = ConstructionPanel::new(0, 0);
    china.show_for_building("ChinaBarracks");
    let china_names: Vec<_> = china
        .construction_buttons
        .iter()
        .map(|b| b.item_name.as_str())
        .collect();
    assert!(
        !china_names.iter().any(|n| n.contains("Ranger")),
        "China barracks must not invent USA Ranger: {:?}",
        china_names
    );
    let mut gla = ConstructionPanel::new(0, 0);
    gla.show_for_building("GLABarracks");
    let gla_names: Vec<_> = gla
        .construction_buttons
        .iter()
        .map(|b| b.item_name.as_str())
        .collect();
    assert!(
        !gla_names
            .iter()
            .any(|n| n.contains("Ranger") || n.contains("Redguard")),
        "GLA barracks must not invent USA/China infantry: {:?}",
        gla_names
    );
    let mut cc = ConstructionPanel::new(0, 0);
    cc.show_for_building("AmericaCommandCenter");
    let cc_names: Vec<_> = cc
        .construction_buttons
        .iter()
        .map(|b| b.item_name.as_str())
        .collect();
    assert!(
        !cc_names
            .iter()
            .any(|n| *n == "AmericaBarracks" || *n == "AmericaPowerPlant"),
        "CC must not invent dozer structure lists: {:?}",
        cc_names
    );
}

#[test]
fn construction_click_emits_queue_unit_production_event() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.visible = true;
    hud.construction_panel.current_tab = ConstructionTab::Infantry;
    hud.construction_panel.construction_buttons.clear();
    hud.construction_panel
        .construction_buttons
        .push(ConstructionButton {
            item_name: "AmericaInfantryRanger".into(),
            display_name: "Ranger".into(),
            position: (10, 10),
            size: (64, 64),
            cost: 150,
            enabled: true,
            hovered: false,
            build_key: Some(KeyCode::R),
        });
    let ev = hud
        .handle_mouse_click(20, 20, MouseButton::Left)
        .expect("click event");
    match ev {
        UIEvent::QueueUnitProduction {
            template_name,
            quantity,
        } => {
            assert_eq!(template_name, "AmericaInfantryRanger");
            assert_eq!(quantity, 1);
        }
        other => panic!("expected QueueUnitProduction, got {other:?}"),
    }
}

#[test]
fn right_click_cancels_structure_placement() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.arm_structure_placement_with_facts(
        "AmericaBarracks".into(),
        0.0,
        (30.0, 30.0),
    );
    let ev = hud
        .handle_mouse_click(100, 100, MouseButton::Right)
        .expect("cancel event");
    assert!(matches!(ev, UIEvent::CancelStructurePlacement));
    assert!(
        hud.construction_panel
            .pending_structure_placement()
            .is_none()
    );
}

#[test]
fn escape_cancels_structure_placement() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.arm_structure_placement_with_facts(
        "AmericaPowerPlant".into(),
        0.0,
        (30.0, 30.0),
    );
    assert!(hud.handle_key_press(KeyCode::Escape));
    let pending = hud.drain_pending_ui_events();
    assert!(matches!(
        pending.as_slice(),
        [UIEvent::CancelStructurePlacement]
    ));
    assert!(
        hud.construction_panel
            .pending_structure_placement()
            .is_none()
    );
}

#[test]
fn structure_cameo_begins_placement() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.visible = true;
    hud.construction_panel.current_tab = ConstructionTab::Buildings;
    hud.construction_panel.construction_buttons.clear();
    hud.construction_panel
        .construction_buttons
        .push(ConstructionButton {
            item_name: "AmericaBarracks".into(),
            display_name: "Barracks".into(),
            position: (10, 10),
            size: (64, 64),
            cost: 600,
            enabled: true,
            hovered: false,
            build_key: Some(KeyCode::B),
        });
    let ev = hud
        .handle_mouse_click(20, 20, MouseButton::Left)
        .expect("placement event");
    match ev {
        UIEvent::BeginStructurePlacement { template_name } => {
            assert_eq!(template_name, "AmericaBarracks");
        }
        other => panic!("expected BeginStructurePlacement, got {other:?}"),
    }
    assert_eq!(
        hud.construction_panel.pending_structure_placement(),
        Some("AmericaBarracks")
    );
}

#[test]
fn minimap_click_places_pending_structure() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.pending_structure_placement = Some("AmericaPowerPlant".into());
    // Click the center of the authored minimap rect (bottom-left LeftHUD
    // 167x152 at the 800x600 creation res — ControlBar.wnd (7,443)-(174,595)).
    let mx = hud.minimap.position.0 + hud.minimap.size.0 as i32 / 2;
    let my = hud.minimap.position.1 + hud.minimap.size.1 as i32 / 2;
    let ev = hud
        .handle_mouse_click(mx, my, MouseButton::Left)
        .expect("place event");
    match ev {
        UIEvent::PlaceStructureAt {
            template_name,
            location,
        } => {
            assert_eq!(template_name, "AmericaPowerPlant");
            assert!(location.x.is_finite() && location.z.is_finite());
        }
        other => panic!("expected PlaceStructureAt, got {other:?}"),
    }
    assert!(
        hud.construction_panel
            .pending_structure_placement()
            .is_none()
    );
}

#[test]
fn construction_hotkey_queues_pending_ui_event() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.visible = true;
    hud.construction_panel.current_tab = ConstructionTab::Vehicles;
    hud.construction_panel.construction_buttons.clear();
    hud.construction_panel
        .construction_buttons
        .push(ConstructionButton {
            item_name: "AmericaTankCrusader".into(),
            display_name: "Crusader".into(),
            position: (0, 0),
            size: (32, 32),
            cost: 900,
            enabled: true,
            hovered: false,
            build_key: Some(KeyCode::C),
        });
    assert!(hud.handle_key_press(KeyCode::C));
    let pending = hud.drain_pending_ui_events();
    assert_eq!(pending.len(), 1);
    assert!(matches!(
        &pending[0],
        UIEvent::QueueUnitProduction {
            template_name,
            quantity
        } if template_name == "AmericaTankCrusader" && *quantity == 1
    ));
}

#[test]
fn presentation_hotkeys_come_from_command_button_text_label() {
    // C++ ControlBar.cpp:2472-2476 + HotKey.cpp:182-201 searchHotKey(TextLabel).
    let services = game_engine::common::common_services::CommonServices::new();
    services
        .ini
        .ui_defs
        .write()
        .control_bar
        .new_command_button("Command_HqD1a8xZap".to_string())
        .text_label = "&Q".to_string();
    let defs = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&services);

    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.apply_presentation_unit_commands_with(Some(&defs), &[
        crate::ui::UnitCommandButton {
            command_name: "Command_HqD1a8xZap".into(),
            enabled: true,
            ..Default::default()
        },
        crate::ui::UnitCommandButton {
            command_name: "Command_Scatter".into(),
            enabled: true,
            ..Default::default()
        },
    ]);

    assert!(
        !hud.handle_key_press(KeyCode::Q),
        "letters must not fire on key-down (C++ HotKey.cpp RAW_KEY_UP)"
    );
    assert!(hud.drain_pending_ui_events().is_empty());
    assert!(
        hud.handle_letter_hotkey(KeyCode::Q),
        "TextLabel &Q must bind Q"
    );
    let pending = hud.drain_pending_ui_events();
    assert!(matches!(
        pending.first(),
        Some(UIEvent::IssueCommand { command_name }) if command_name == "Command_HqD1a8xZap"
    ));
    assert_eq!(
        hud.drain_gui_sounds(),
        ["GUIClick"],
        "HotKey.cpp plays GUIClick for its engine on an enabled hit"
    );

    // Without a CommandButton TextLabel `&` marker, fail-closed (no invented X).
}

#[test]
fn letter_hotkey_hidden_bar_and_disabled_match_cpp_execute_hot_key() {
    let services = game_engine::common::common_services::CommonServices::new();
    services
        .ini
        .ui_defs
        .write()
        .control_bar
        .new_command_button("Command_HqD1a8xZap".to_string())
        .text_label = "&Q".to_string();
    let defs = game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&services);

    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.apply_presentation_unit_commands_with(Some(&defs), &[crate::ui::UnitCommandButton {
        command_name: "Command_HqD1a8xZap".into(),
        enabled: true,
        ..Default::default()
    }]);
    hud.toggle_visibility();
    assert!(
        !hud.hud_visible() && !hud.handle_letter_hotkey(KeyCode::Q),
        "F9-hidden control bar must not fire letters (HotKey.cpp:150-151)"
    );
    assert!(hud.drain_pending_ui_events().is_empty());
    assert!(hud.drain_gui_sounds().is_empty(), "hidden bar plays nothing");

    hud.toggle_visibility();
    hud.apply_presentation_unit_commands_with(Some(&defs), &[crate::ui::UnitCommandButton {
        command_name: "Command_HqD1a8xZap".into(),
        enabled: false,
        ..Default::default()
    }]);
    assert!(
        !hud.handle_letter_hotkey(KeyCode::Q),
        "disabled visible button must not consume (HotKey.cpp:166-171)"
    );
    assert!(hud.drain_pending_ui_events().is_empty());
    assert_eq!(hud.drain_gui_sounds(), ["GUIClickDisabled"]);
}

#[test]
fn ampersand_hotkey_parse_matches_cpp_search_hot_key() {
    assert_eq!(hotkey_char_from_ampersand("S&top"), Some('t'));
    assert_eq!(hotkey_char_from_ampersand("&Guard"), Some('G'));
    assert_eq!(hotkey_char_from_ampersand("Stop"), None);
    assert_eq!(keycode_from_hotkey_char('q'), Some(KeyCode::Q));
    assert_eq!(keycode_from_hotkey_char('5'), Some(KeyCode::Key5));
}

#[test]
fn lmb_queue_slot_cancels_that_production_id_not_template_tail() {
    // C++ ControlBarCommandProcessing.cpp:448-479 LMB slot productionID.
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.visible = true;
    hud.construction_panel
        .add_to_queue("Ranger", "Ranger", 225, 5.0);
    hud.construction_panel
        .add_to_queue("Ranger", "Ranger", 225, 5.0);
    hud.construction_panel
        .add_to_queue("MissileDefender", "Missile Defender", 300, 5.0);
    assert_eq!(hud.construction_panel.building_queue.len(), 3);
    assert_eq!(hud.construction_panel.building_queue[1].production_id, 1);

    let slot1 = hud.construction_panel.building_queue[1].position;
    let ev = hud
        .handle_mouse_click(slot1.0 + 8, slot1.1 + 8, MouseButton::Left)
        .expect("queue cancel");
    match ev {
        UIEvent::CancelUnitProduction {
            template_name,
            production_id,
            queue_index,
        } => {
            assert_eq!(template_name, "Ranger");
            assert_eq!(production_id, 1);
            assert_eq!(queue_index, 1);
        }
        other => panic!("expected CancelUnitProduction, got {other:?}"),
    }
    // Cancellation is deferred to the authoritative command phase. The HUD
    // emits the exact slot identity but leaves presentation-owned rows in
    // place until the next authoritative queue sync.
    assert_eq!(hud.construction_panel.building_queue.len(), 3);
    assert_eq!(hud.construction_panel.building_queue[1].item_name, "Ranger");
}

#[test]
fn apply_presentation_unit_commands_keeps_holes_portraits_and_clocks() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.apply_presentation_unit_commands(&[
        crate::ui::UnitCommandButton {
            command_name: "Command_Move".into(),
            enabled: true,
            ..Default::default()
        },
        crate::ui::UnitCommandButton::default(),
        crate::ui::UnitCommandButton {
            command_name: "Command_StructureExit".into(),
            enabled: true,
            exit_object_id: Some(7),
            button_image: "Ranger.tga".into(),
            overlay_image: Some("SSChevron1L".into()),
            availability: crate::ui::UnitCommandAvailability::NotReady,
            ..Default::default()
        },
    ]);
    assert_eq!(hud.command_buttons.len(), 3);
    assert_eq!(hud.command_buttons[0].command, "Command_Move");
    assert!(hud.command_buttons[1].command.is_empty());
    assert!(!hud.command_buttons[1].enabled);
    assert_eq!(
        hud.command_buttons[2].position.0 - hud.command_buttons[0].position.0,
        2 * (48 + 4)
    );
    assert_eq!(hud.command_buttons[2].button_image, "Ranger.tga");
    assert_eq!(hud.command_buttons[2].exit_object_id, Some(7));
    assert!(hud.command_buttons[2].not_ready);
    assert!(!hud.command_buttons[2].active);
}

#[test]
fn apply_presentation_unit_commands_diff_preserves_hover_when_unchanged() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    let move_cmd = crate::ui::UnitCommandButton {
        command_name: "Command_Move".into(),
        enabled: true,
        ..Default::default()
    };
    hud.apply_presentation_unit_commands(&[move_cmd.clone()]);
    assert_eq!(hud.command_buttons.len(), 1);
    hud.handle_mouse_move(
        hud.command_buttons[0].position.0 + 2,
        hud.command_buttons[0].position.1 + 2,
    );
    assert!(hud.command_buttons[0].hovered);
    // The last presentation freeze is re-applied every render frame; an
    // unchanged list must keep per-button hover state (no clear+rebuild).
    hud.apply_presentation_unit_commands(&[move_cmd.clone()]);
    assert!(
        hud.command_buttons[0].hovered,
        "re-applying an unchanged command list must not reset hover"
    );
    // A changed list rebuilds and resets hover on the fresh buttons.
    hud.apply_presentation_unit_commands(&[crate::ui::UnitCommandButton {
        command_name: "Command_Move".into(),
        enabled: false,
        ..Default::default()
    }]);
    assert_eq!(hud.command_buttons.len(), 1);
    assert!(!hud.command_buttons[0].hovered);
    assert!(!hud.command_buttons[0].enabled);
}

#[test]
fn lmb_upgrade_queue_slot_emits_cancel_upgrade_production() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.construction_panel.visible = true;
    hud.sync_production_queue_from_presentation(&[
        crate::presentation_frame::PresentationProductionItem {
            runtime_entry_identity: 0,
            template_name: "Upgrade_AmericaFlashBangGrenade".into(),
            progress: 0.4 * 10.0,
            progress_ratio: 0.4,
            cost_supplies: 400,
            total_time: 10.0,
            is_upgrade: true,
        },
    ]);
    let slot = hud.construction_panel.building_queue[0].position;
    let ev = hud
        .handle_mouse_click(slot.0 + 8, slot.1 + 8, MouseButton::Left)
        .expect("upgrade cancel");
    match ev {
        UIEvent::CancelUpgradeProduction {
            upgrade_name,
            production_id,
            queue_index,
        } => {
            assert_eq!(upgrade_name, "Upgrade_AmericaFlashBangGrenade");
            assert_eq!(production_id, 0);
            assert_eq!(queue_index, 0);
        }
        other => panic!("expected CancelUpgradeProduction, got {other:?}"),
    }
}

#[test]
fn radar_labels_without_a_catalog_keep_the_key() {
    use generals_presentation::events::TextArg;
    let mut unbound = GameHUD::new();
    unbound.add_radar_label(
        "GUI:BeaconPlaced",
        &[TextArg::Literal("Ana".into())],
        None,
        RadarPingKind::Generic,
    );
    assert_eq!(unbound.messages.last().map(|m| m.text.as_str()), Some("GUI:BeaconPlaced"));
}

#[cfg(feature = "game_client")]
#[test]
fn radar_labels_are_formatted_from_the_owning_client_catalog() {
    use generals_presentation::events::TextArg;
    let path = std::env::temp_dir().join(format!("hud_radar_labels_{}.str", std::process::id()));
    std::fs::write(
        &path,
        "GUI:BeaconPlaced\n\"%s has placed a beacon.\"\nEND\n\
         DOZER:ConstructionComplete\n\"%s complete.\"\nEND\n\
         INI:MissingDisplayName\n\"Missing (%s)\"\nEND\n\
         OBJECT:Barracks\n\"Barracks\"\nEND\n",
    )
    .expect("write str");
    let mut catalog = game_client::game_text::GameText::default();
    catalog.load_map_strings(&path).expect("load str");
    let _ = std::fs::remove_file(&path);
    let mut hud = GameHUD::new();
    hud.admit_game_text(std::sync::Arc::new(std::sync::RwLock::new(catalog)));
    let mut last = |label: &str, args: &[TextArg]| {
        hud.add_radar_label(label, args, None, RadarPingKind::Generic);
        hud.messages.last().map(|m| m.text.clone()).unwrap_or_default()
    };
    assert_eq!(
        last("GUI:BeaconPlaced", &[TextArg::Literal("Ana".into())]),
        "Ana has placed a beacon."
    );
    assert_eq!(
        last("DOZER:ConstructionComplete", &[TextArg::Label("OBJECT:Barracks".into())]),
        "Barracks complete."
    );
    assert_eq!(
        last(
            "DOZER:ConstructionComplete",
            &[TextArg::Format(
                "INI:MissingDisplayName".into(),
                vec![TextArg::Literal("AmericaBarracks".into())],
            )],
        ),
        "Missing (AmericaBarracks) complete."
    );
    assert_eq!(last("GUI:TooManyBeacons", &[]), "MISSING: 'GUI:TooManyBeacons'");
    assert_eq!(last("plain text", &[]), "plain text");
}

#[test]
fn game_hud_does_not_locally_tick_production_queue() {
    let mut hud = GameHUD::new();
    hud.initialize().expect("init");
    hud.sync_production_queue_from_presentation(&[
        crate::presentation_frame::PresentationProductionItem {
            runtime_entry_identity: 0,
            template_name: "Ranger".into(),
            progress: 0.9 * 5.0,
            progress_ratio: 0.9,
            cost_supplies: 225,
            total_time: 5.0,
            is_upgrade: false,
        },
    ]);
    assert_eq!(hud.construction_panel.building_queue.len(), 1);
    let remaining_before = hud.construction_panel.building_queue[0].remaining_time;
    hud.update(10.0).expect("update");
    assert_eq!(hud.construction_panel.building_queue.len(), 1);
    assert_eq!(
        hud.construction_panel.building_queue[0].remaining_time,
        remaining_before
    );
    assert!(
        !hud.messages
            .iter()
            .any(|m| m.text.contains("construction complete")),
        "HUD must not invent queue-complete toast"
    );
    assert!(
        hud.construction_panel.update_queue(10.0).is_empty(),
        "update_queue must not pop presentation-owned items"
    );
}

#[test]
fn construction_panel_show_does_not_build_tabbed_cameo_grid() {
    let mut panel = ConstructionPanel::new(0, 0);
    panel.show_for_building("AmericaBarracks");
    assert!(
        panel.construction_buttons.is_empty() && panel.command_set_cameos.is_empty(),
        "producer selection must not invent a second cameo grid beside CommandSet"
    );
    assert!(panel.visible);
}
