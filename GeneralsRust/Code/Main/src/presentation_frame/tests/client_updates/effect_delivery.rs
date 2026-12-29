use super::*;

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
    logic.definitions.templates.insert("VBarracks".into(), tb);
    let mut tc = ThingTemplate::new("VConstruct");
    tc.set_health(500.0);
    tc.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("VConstruct".into(), tc);
    let barracks = logic
        .create_object("VBarracks", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("b");
    let constructing = logic
        .create_object("VConstruct", Team::USA, glam::Vec3::new(20.0, 0.0, 0.0))
        .expect("c");
    if let Some(o) = logic.host_object_mut(barracks) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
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
        o.work.building_data = Some(Box::new(bd));
    }
    if let Some(o) = logic.host_object_mut(constructing) {
        o.status.under_construction = true;
        o.work.construction.percent = 0.4;
        o.work.building_data = Some(Box::new(BuildingData::new(BuildingType::PowerPlant)));
    }
    if let Some(p) = logic.get_player_mut(0) {
        p.power_produced = 80;
        p.power_consumed = 30;
    }
    // Apply the published victory event to the UI.
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    frame.match_info.match_over = true;
    frame.match_info.victory_label = Some("Winner(0)".into());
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
    logic.definitions.templates.insert("RadarVan".into(), t);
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
        o.abilities.powers.special_power_ready = true;
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(frame.local.radar_count, 3);
    assert!(
        frame
            .local.queued_upgrades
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
    logic.definitions.templates.insert("SciUnit".into(), t);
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
            .local.unlocked_sciences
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
    t.construction.upgrade_cameo_names = [
        "UpgradeAdvancedTraining".into(),
        "UpgradeCaptureBuilding".into(),
        String::new(),
        String::new(),
        String::new(),
    ].into();
    t.set_health(150.0);
    t.add_kind_of(KindOf::Infantry);
    t.add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert("UpgUnit".into(), t);
    let id = logic
        .create_object("UpgUnit", Team::USA, glam::Vec3::new(3.0, 0.0, 4.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.selected = true;
        o.armament.upgrades.applied_upgrades.insert("UpgradeAdvancedTraining".into());
        o.armament.upgrades.applied_upgrades.insert("UpgradeCaptureBuilding".into());
        o.abilities.powers.special_power_ready = true;
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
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
        o.work.construction.percent = 1.0;
        o.status.selected = true;
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.garrisoned_units.push(ranger);
        o.work.building_data = Some(Box::new(bd));
    }
    logic.host_object_mut(ranger).unwrap().display.appearance.drawable_hidden = true;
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
        assert_eq!(frame.commands.inventory_occupants.len(), 1);
        assert!(frame.commands.inventory_occupants.contains_key(&ranger.0));
        let owner = game_client::gui::window_manager::WindowManagerOwner::new();
        game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            owner.with_manager(|manager| {
                let mut bar = game_client::gui::control_bar::ControlBar::new();
                // As the engine does each frame (control_bar_viewport.rs): the bar
                // resolves CommandButtons from the driving world's admitted catalog.
                bar.set_receiving_upgrade_definitions(
                    &logic.definitions.map_definitions.upgrade_definitions,
                    logic
                        .definitions.object_content.receiving_module_content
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
    logic.definitions.templates.insert("VetBarracks".into(), tb);
    let id = logic
        .create_object("VetBarracks", Team::USA, glam::Vec3::new(1.0, 0.0, 2.0))
        .expect("building");
    if let Some(o) = logic.host_object_mut(id) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
        o.status.selected = true;
        o.veterancy.experience = Experience {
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
        o.work.building_data = Some(Box::new(bd));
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
    dealer.work.construction.percent = 1.0;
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
    dealer.work.building_data = Some(Box::new(building));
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
                    o.active_body_ledger.health.current = 1.0;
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

/// Residual: after combat kill, PresentationFrame exposes particle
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
        // Weapon must be bound before attack_target — can_attack()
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
        v.active_body_ledger.health.current = 5.0;
        v.active_body_ledger.health.maximum = 5.0;
    }

    // Weapon before attack_target; instant-hit; vehicle SlowDeath
    // defers remove (~1s / 30 frames). Advance until destroy list purges.
    {
        let a = logic.host_object(attacker).expect("attacker pre");
        assert!(a.armament.weapon.is_some(), "weapon bound before attack_target");
        assert!(a.can_attack(), "can_attack requires weapon");
        assert_eq!(a.targeting.target, Some(victim), "attack_target must set target");
    }
    for _ in 0..48 {
        logic.update();
        if logic.host_object(victim).is_none() {
            break;
        }
    }
    // SlowDeath residual may leave 0.01 HP until destroy frame; force purge once done.
    if let Some(v) = logic.host_object(victim) {
        if v.active_body_ledger.health.current <= 0.01 {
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
                .is_some_and(|v| v.status.destroyed || v.active_body_ledger.health.current <= 0.01),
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
        snap.effects.particle_systems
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
    logic.push_auto_deposit_floating_text_for_presentation(oil_ft);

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
    logic.push_money_pickup_presentation(anim, money_ft);

    let snap = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert!(
        snap.has_floating_texts(),
        "presentation must freeze host floating texts"
    );
    assert!(
        snap.has_world_anims(),
        "presentation must freeze MoneyPickUp world anim"
    );
    assert_eq!(snap.effects.floating_texts.len(), 2);
    assert_eq!(snap.effects.world_anims.len(), 1);
    assert_eq!(snap.effects.world_anims[0].template, MONEY_PICKUP_ANIM_TEMPLATE);
    assert!(
        snap.effects.floating_texts
            .iter()
            .any(|t| t.kind == PresentationFloatingTextKind::AutoDeposit && t.amount == 100)
    );
    assert!(
        snap.effects.floating_texts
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
    let frozen_count = snap.effects.floating_texts.len();
    let frozen_anims = snap.effects.world_anims.len();
    logic.clear_floating_text_for_presentation();
    assert_eq!(snap.effects.floating_texts.len(), frozen_count);
    assert_eq!(snap.effects.world_anims.len(), frozen_anims);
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
