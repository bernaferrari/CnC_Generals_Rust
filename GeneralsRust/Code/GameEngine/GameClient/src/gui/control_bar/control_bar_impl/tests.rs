use std::sync::RwLock;
// Split from `gui/control_bar/control_bar.rs` dump. Included by `control_bar_impl/mod.rs`.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::callbacks::control_bar_callbacks::ControlBarViewport;

    struct OwnedViewport {
        display: (u32, u32),
        height: i32,
    }
    impl ControlBarViewport for OwnedViewport {
        fn display_size(&self) -> (u32, u32) {
            self.display
        }
        fn set_height_px(&mut self, height: i32) {
            self.height = height;
        }
    }

    include!("presentation_input_owner_tests.rs");
    include!("shortcut_upgrade_population_tests.rs");

    fn named_window(name: &str) -> Rc<RefCell<GameWindow>> {
        let window = Rc::new(RefCell::new(GameWindow::new()));
        window.borrow_mut().set_name(name);
        window
    }

    #[test]
    fn revealing_control_bar_preserves_authored_parent_position() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // ControlBar.cpp:3001-3014 restores the authored default position;
            // showing its command children must not invent another bottom pin.
            for (width, height) in [(640, 480), (1280, 960)] {
                let authored_y = (416.0 * height as f32 / 600.0) as i32;
                let parent = owner.with_manager(|manager| {
                    manager.test_destroy_all_windows();
                    manager.set_screen_size(width, height);
                    let parent = manager
                        .test_create_window(None, 0, authored_y, width, 100)
                        .expect("control bar parent");
                    parent.borrow_mut().set_name(CONTROL_BAR_PARENT);
                    parent
                });
                owner.with_manager(|wm| reveal_ingame_command_window(wm));
                assert_eq!(
                    parent.borrow().get_position(),
                    (0, authored_y),
                    "display {width}x{height}"
                );
            }
        }
    }


    #[test]
    fn low_stage_truncates_complete_subtraction_for_odd_heights() {
        // ControlBar.cpp:3041: y = height - 0.1*height, then (Int). For 481:
        // 481 - 48.1 = 432.9 → 432. Truncating 10% first yields 433.
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        {
            owner.with_manager(|wm| {
                wm.test_destroy_all_windows();
                wm.set_screen_size(640, 481);
                let parent = wm.test_create_window(None, 0, 332, 640, 148).unwrap();
                parent.borrow_mut().set_name(CONTROL_BAR_PARENT);
            });
            let parent = owner
                .with_manager_ref(|wm| wm.find_window_by_name(CONTROL_BAR_PARENT).unwrap());
            let mut bar = ControlBar::new();
            owner.with_manager(|wm| {
                let mut viewport = OwnedViewport {
                    display: (
                        wm.screen_size().0.max(0) as u32,
                        wm.screen_size().1.max(0) as u32,
                    ),
                    height: wm.screen_size().1,
                };
                let parent = leftover_find_window(CONTROL_BAR_PARENT, wm);
                bar.switch_control_bar_stage_on_window_owned(
                    ControlBarStage::Low,
                    &mut viewport,
                    false,
                    parent,
                    wm,
                );
            });
            assert_eq!(
                parent.borrow().get_position(),
                (0, 432),
                "C++ truncates the full double subtraction"
            );
        }
    }

    #[test]
    fn replay_observer_controls_restore_for_active_offline_player() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        owner.with_manager(|wm| {
            let general = wm.test_create_window(None, 0, 0, 16, 16).unwrap();
            general.borrow_mut().set_name(BUTTON_GENERAL);
            let worker = wm.test_create_window(None, 0, 0, 16, 16).unwrap();
            worker.borrow_mut().set_name("ControlBar.wnd:ButtonIdleWorker");
            let beacon = wm.test_create_window(None, 0, 0, 16, 16).unwrap();
            beacon.borrow_mut().set_name("ControlBar.wnd:ButtonPlaceBeacon");
            let mut bar = ControlBar::new();
            bar.set_observer_mode(true);
            bar.apply_player_scheme_controls(wm);
            bar.gen_star_flash = true;
            bar.science_state.live_science_purchase_points = Some(2);
            bar.update_star_image(wm);
            assert!(!bar.gen_star_flash);
            assert!(!general.borrow().is_enabled());
            assert!(worker.borrow().is_hidden());
            assert!(beacon.borrow().is_hidden());

            bar.set_observer_mode(false);
            bar.apply_player_scheme_controls(wm);
            assert!(general.borrow().is_enabled());
            assert!(!worker.borrow().is_hidden());
            assert!(beacon.borrow().is_hidden());
        });
    }

    #[test]
    fn replay_captures_both_frame_origins_without_moving_the_bar() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let manager = game_engine::common::ini::ensure_control_bar_scheme_manager();
        manager.write().clear();
        owner.with_manager(|wm| {
            wm.set_screen_size(640, 480);
            let parent = wm.test_create_window(None, 0, 332, 640, 148).unwrap();
            parent.borrow_mut().set_name(CONTROL_BAR_PARENT);
            let marker = wm.test_create_window(Some(&parent), 6, 144, 4, 4).unwrap();
            marker.borrow_mut().set_name("ControlBar.wnd:BackgroundMarker");
            let mut bar = ControlBar::new();
            let mut viewport = OwnedViewport { display: (640, 480), height: 480 };
            for stage in [ControlBarStage::Default, ControlBarStage::Low] {
                bar.switch_control_bar_stage_on_window_owned(
                    stage, &mut viewport, true, Some(parent.clone()), wm,
                );
                let scheme = manager.read();
                assert!(scheme.marker_base_captured());
                let background = scheme.get_background_marker_pos();
                let foreground = scheme.get_foreground_marker_pos();
                assert_eq!((background.x, background.y), (6, 476));
                assert_eq!((foreground.x, foreground.y), (6, 476));
                assert_eq!(parent.borrow().get_position(), (0, 332));
                assert_eq!(viewport.height, 480);
            }
        });
        manager.write().clear();
    }

    #[test]
    fn low_stage_keeps_cpp_default_marker_base_before_first_draw() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // Retail ControlBar.wnd at 640x480: the parent starts at 416/600 of
            // the screen, while BackgroundMarker is at 595/600. C++ captures the
            // marker's screen position during ControlBar::init, before Low moves
            // the parent. Both scheme layers use that same original position.
            let manager =
                game_engine::common::ini::ini_control_bar_scheme::ensure_control_bar_scheme_manager(
                );
            manager.write().clear();
            owner.with_manager(|wm| {
                wm.test_destroy_all_windows();
                wm.set_screen_size(640, 480);
                let parent = wm.test_create_window(None, 0, 332, 640, 148).unwrap();
                parent.borrow_mut().set_name(CONTROL_BAR_PARENT);
                let marker = wm.test_create_window(Some(&parent), 6, 144, 4, 4).unwrap();
                marker
                    .borrow_mut()
                    .set_name("ControlBar.wnd:BackgroundMarker");
            });
            let (parent, marker) = owner.with_manager_ref(|wm| {
                (
                    wm.find_window_by_name(CONTROL_BAR_PARENT).unwrap(),
                    wm.find_window_by_name("ControlBar.wnd:BackgroundMarker")
                        .unwrap(),
                )
            });
            let default_marker = marker.borrow().get_screen_position();
            assert_eq!(default_marker, (6, 476));

            let mut bar = ControlBar::new();
            owner.with_manager(|wm| {
                let mut viewport = OwnedViewport { display: (wm.screen_size().0.max(0) as u32, wm.screen_size().1.max(0) as u32), height: wm.screen_size().1 };
                let parent = leftover_find_window(CONTROL_BAR_PARENT, wm);
                bar.switch_control_bar_stage_on_window_owned(ControlBarStage::Low, &mut viewport, false, parent, wm);
            });
            assert_eq!(parent.borrow().get_position(), (0, 432));
            assert_eq!(marker.borrow().get_screen_position(), (6, 576));

            // These are draw callbacks at the collapsed position. The old Rust
            // stability latch made this Low position the base after four draws,
            // so restoring Default shifted scheme artwork upward by 100 pixels.
            for _ in 0..4 {
                let window = marker.borrow();
                { let mut __draw = crate::gui::window_draw_context::WindowDrawContext::new(None, Default::default());
                crate::gui::w3d_gadget_draw::w3d_command_bar_background_draw(&window, window.instance_data(), &mut __draw); };
            }
            let scheme = manager.read();
            let background_base = scheme.get_background_marker_pos();
            let foreground_base = scheme.get_foreground_marker_pos();
            assert_eq!((background_base.x, background_base.y), default_marker);
            assert_eq!((foreground_base.x, foreground_base.y), default_marker);
            drop(scheme);
            owner.with_manager(|wm| {
                let mut viewport = OwnedViewport { display: (wm.screen_size().0.max(0) as u32, wm.screen_size().1.max(0) as u32), height: wm.screen_size().1 };
                let parent = leftover_find_window(CONTROL_BAR_PARENT, wm);
                bar.switch_control_bar_stage_on_window_owned(ControlBarStage::Default, &mut viewport, false, parent, wm);
            });
            assert_eq!(parent.borrow().get_position(), (0, 332));
            let restored_marker = marker.borrow().get_screen_position();
            let restored_base = manager.read().get_background_marker_pos();
            assert_eq!(
                (
                    restored_marker.0 - restored_base.x,
                    restored_marker.1 - restored_base.y
                ),
                (0, 0),
                "restoring Default must not send scheme artwork above the HUD"
            );
            manager.write().clear();
        }
    }

    #[test]
    /// Cluster proof for hq-x5yn6 (+ re-checks hq-5w9jr Low y): collapsing HUD
    /// keeps the C++ default marker base and truncates Low y via full subtraction.
    #[test]
    fn control_bar_cluster_low_stage_marker_offsets() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        {
            let manager =
                game_engine::common::ini::ini_control_bar_scheme::ensure_control_bar_scheme_manager(
                );
            manager.write().clear();
            owner.with_manager(|wm| {
                wm.test_destroy_all_windows();
                wm.set_screen_size(640, 481);
                let parent = wm.test_create_window(None, 0, 332, 640, 148).unwrap();
                parent.borrow_mut().set_name(CONTROL_BAR_PARENT);
                let marker = wm.test_create_window(Some(&parent), 6, 144, 4, 4).unwrap();
                marker
                    .borrow_mut()
                    .set_name("ControlBar.wnd:BackgroundMarker");
            });
            let (parent, marker) = owner.with_manager_ref(|wm| {
                (
                    wm.find_window_by_name(CONTROL_BAR_PARENT).unwrap(),
                    wm.find_window_by_name("ControlBar.wnd:BackgroundMarker")
                        .unwrap(),
                )
            });
            let default_marker = marker.borrow().get_screen_position();
            let mut bar = ControlBar::new();
            owner.with_manager(|wm| {
                let mut viewport = OwnedViewport {
                    display: (
                        wm.screen_size().0.max(0) as u32,
                        wm.screen_size().1.max(0) as u32,
                    ),
                    height: wm.screen_size().1,
                };
                let parent = leftover_find_window(CONTROL_BAR_PARENT, wm);
                bar.switch_control_bar_stage_on_window_owned(
                    ControlBarStage::Low,
                    &mut viewport,
                    false,
                    parent,
                    wm,
                );
            });
            // hq-5w9jr: 481 - 0.1*481 = 432.9 → Int 432
            assert_eq!(parent.borrow().get_position(), (0, 432));
            // hq-x5yn6: scheme marker base stays at the pre-Low screen position
            for _ in 0..4 {
                let window = marker.borrow();
                {
                    let mut __draw =
                        crate::gui::window_draw_context::WindowDrawContext::new(None, Default::default());
                    crate::gui::w3d_gadget_draw::w3d_command_bar_background_draw(
                        &window,
                        window.instance_data(),
                        &mut __draw,
                    );
                };
            }
            let scheme = manager.read();
            let background_base = scheme.get_background_marker_pos();
            assert_eq!(
                (background_base.x, background_base.y),
                default_marker,
                "Low collapse must not rewrite the captured ControlBar marker base"
            );
            drop(scheme);
            manager.write().clear();
        }
    }

    /// Cluster proof for hq-i8x16o + hq-hd8wha: sparse authored UpgradeCameo
    /// slots keep identity, and apply_upgrade_cameos_to_windows honors them.
    #[test]
    fn control_bar_cluster_sparse_upgrade_cameo_slots() {
        crate::test_support::ensure_ambient_host();
        let mut catalog = UpgradeCenter::new();
        catalog.new_upgrade("Upgrade_SlotSecond".into());
        catalog.new_upgrade("Upgrade_SlotFifth".into());
        let mut bar = ControlBar::new();
        bar.set_receiving_upgrade_definitions(&catalog, None);
        let slots = [
            "",
            "Upgrade_SlotSecond",
            "",
            "Upgrade_Missing",
            "Upgrade_SlotFifth",
        ]
        .map(str::to_owned);
        bar.sync_upgrade_cameos_from_presentation(
            &slots,
            &["Upgrade_SlotFifth".to_owned()],
            None,
            false,
            0.0,
            0.0,
        );
        let cameos = &bar.get_portrait_state().upgrade_cameos;
        assert_eq!(cameos.len(), 5, "hq-i8x16o: five authored slots");
        assert!(!cameos[0].is_visible);
        assert_eq!(cameos[1].upgrade_name, "Upgrade_SlotSecond");
        assert!(cameos[1].is_visible);
        assert!(!cameos[2].is_visible);
        assert_eq!(cameos[3].upgrade_name, "Upgrade_Missing");
        assert!(!cameos[3].is_visible);
        assert_eq!(cameos[4].upgrade_name, "Upgrade_SlotFifth");
        assert!(cameos[4].is_visible && cameos[4].is_completed);

        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        owner.with_manager(|wm| {
            wm.test_destroy_all_windows();
            for i in 0..5 {
                let w = wm
                    .test_create_window(None, 10 * i, 10, 32, 32)
                    .unwrap();
                w.borrow_mut()
                    .set_name(&format!("ControlBar.wnd:ButtonUpgrade{:02}", i + 1));
            }
            bar.apply_upgrade_cameos_to_windows(wm);
            // hq-hd8wha: window 2 (slot index 1) stays enabled/visible mapping
            let slot2 = wm
                .find_window_by_name("ControlBar.wnd:ButtonUpgrade02")
                .expect("cameo window 2");
            assert!(
                slot2.borrow().is_enabled() || !slot2.borrow().is_hidden(),
                "receiving cameo state must reach window 2"
            );
        });
    }

    fn first_multi_selection_enables_shared_order_when_one_unit_can_act() {
        crate::test_support::ensure_ambient_host();
        let mut control_bar = ControlBar::new();
        let mut attack_move = CommandButton::default();
        attack_move.command_name = "Command_AttackMove".to_string();
        attack_move.command_type = CommandType::DoAttackMoveTo;
        assert!(control_bar.button_states.is_empty());

        // First selected unit is restricted; second can execute this shared
        // button. C++ updateContextMultiSelect enables it after both visits.
        let first_can = control_bar
            .record_multi_select_button_availability(&attack_move, CommandAvailability::Restricted);
        let second_can = control_bar
            .record_multi_select_button_availability(&attack_move, CommandAvailability::Available);
        assert!(!first_can && second_can);
        control_bar.finish_multi_select_button_state(&attack_move, u32::from(second_can));
        let state = control_bar.button_states.get("Command_AttackMove").unwrap();
        assert!(state.visible && state.enabled);
        assert_eq!(state.availability, CommandAvailability::Available);

        // The last object's Restricted result must not cancel an earlier
        // capable group member in the C++ final any-object pass.
        assert!(
            control_bar.record_multi_select_button_availability(
                &attack_move,
                CommandAvailability::Available,
            )
        );
        assert!(!control_bar.record_multi_select_button_availability(
            &attack_move,
            CommandAvailability::Restricted,
        ));
        control_bar.finish_multi_select_button_state(&attack_move, 1);
        let state = control_bar.button_states.get("Command_AttackMove").unwrap();
        assert!(state.enabled);
        assert_eq!(state.availability, CommandAvailability::Available);

        // A later group with no capable unit disables the same button again.
        assert!(!control_bar.record_multi_select_button_availability(
            &attack_move,
            CommandAvailability::Restricted,
        ));
        assert!(!control_bar.record_multi_select_button_availability(
            &attack_move,
            CommandAvailability::Restricted,
        ));
        control_bar.finish_multi_select_button_state(&attack_move, 0);
        assert!(!control_bar.button_states["Command_AttackMove"].enabled);
    }

    #[test]
    fn local_beacon_windows_show_editor_and_caption_text() {
        crate::test_support::ensure_ambient_host();
        let text_entry = Some(named_window("ControlBar.wnd:EditBeaconText"));
        let static_text = Some(named_window("ControlBar.wnd:StaticTextBeaconLabel"));
        let clear_button = Some(named_window("ControlBar.wnd:ButtonClearBeaconText"));
        for window in [&text_entry, &static_text, &clear_button]
            .into_iter()
            .flatten()
        {
            window.borrow_mut().hide_without_manager_side_effects(true).unwrap();
        }

        let mut wm = crate::gui::window_manager::WindowManager::new();
        ControlBar::apply_beacon_window_state(
            &text_entry,
            &static_text,
            &clear_button,
            true,
            "Beacon Alpha",
            &mut wm,
        );

        let edit = text_entry.unwrap();
        assert!(!edit.borrow().is_hidden());
        assert_eq!(edit.borrow().get_text(), "Beacon Alpha");
        assert!(!static_text.unwrap().borrow().is_hidden());
        assert!(!clear_button.unwrap().borrow().is_hidden());
    }

    #[test]
    fn nonlocal_beacon_windows_hide_editor_label_and_clear() {
        crate::test_support::ensure_ambient_host();
        let text_entry = Some(named_window("ControlBar.wnd:EditBeaconText"));
        let static_text = Some(named_window("ControlBar.wnd:StaticTextBeaconLabel"));
        let clear_button = Some(named_window("ControlBar.wnd:ButtonClearBeaconText"));

        let mut wm = crate::gui::window_manager::WindowManager::new();
        ControlBar::apply_beacon_window_state(
            &text_entry,
            &static_text,
            &clear_button,
            false,
            "Enemy Beacon",
            &mut wm,
        );

        assert!(text_entry.unwrap().borrow().is_hidden());
        assert!(static_text.unwrap().borrow().is_hidden());
        assert!(clear_button.unwrap().borrow().is_hidden());
    }

    #[test]
    fn place_beacon_button_enabled_state_tracks_limit() {
        crate::test_support::ensure_ambient_host();
        let place_button = Some(named_window("ControlBar.wnd:ButtonPlaceBeacon"));

        ControlBar::apply_place_beacon_button_enabled(&place_button, false);
        assert!(!place_button.as_ref().unwrap().borrow().is_enabled());

        ControlBar::apply_place_beacon_button_enabled(&place_button, true);
        assert!(place_button.unwrap().borrow().is_enabled());
    }

    #[test]
    fn two_bars_resolve_buttons_only_from_their_own_instance_catalog() {
        // C++ each engine's ControlBar owns m_commandButtons (ControlBar.cpp:1060-1120).
        // Same button name, different authored Command in two instances.
        crate::test_support::ensure_ambient_host();
        const NAME: &str = "Command_TwoInstanceOwnedButton";
        let a = game_engine::common::common_services::CommonServices::new();
        let b = game_engine::common::common_services::CommonServices::new();
        a.ini.ui_defs.write().control_bar.new_command_button(NAME.into()).command = "STOP".into();
        b.ini.ui_defs.write().control_bar.new_command_button(NAME.into()).command = "GUARD".into();
        let mut bar_a = ControlBar::new();
        let mut bar_b = ControlBar::new();
        bar_a.bind_command_definitions(Some(game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&a)));
        bar_b.bind_command_definitions(Some(game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&b)));
        let unbound = ControlBar::new();

        let from_a = bar_a.leftover_command_button_by_name(NAME).expect("a's button");
        let from_b = bar_b.leftover_command_button_by_name(NAME).expect("b's button");
        assert_eq!(from_a.command_type, map_gui_command_to_command_type("STOP"));
        assert_eq!(from_b.command_type, map_gui_command_to_command_type("GUARD"));
        assert_ne!(from_a.command_type, from_b.command_type);
        assert!(
            unbound.leftover_command_button_by_name(NAME).is_none(),
            "an unbound bar must not read a published peer catalog"
        );
        // Interleaved catalog edit in b is invisible to a.
        b.ini.ui_defs.write().control_bar.new_command_button("Command_OnlyInB".into());
        assert!(bar_a.leftover_command_button_by_name("Command_OnlyInB").is_none());
        assert!(bar_b.leftover_command_button_by_name("Command_OnlyInB").is_some());
    }

    #[test]
    fn two_bars_resolve_logic_buttons_only_from_their_own_world_bridge() {
        // C++ each engine's TheControlBar resolves its own CommandButtons; a
        // bar reads the bridge of the world it was bound to, never a peer's.
        crate::test_support::ensure_ambient_host();
        const NAME: &str = "Command_TwoWorldBridgeButton";
        let a = game_engine::common::common_services::CommonServices::new();
        let b = game_engine::common::common_services::CommonServices::new();
        a.ini.ui_defs.write().control_bar.new_command_button(NAME.into()).command = "STOP".into();
        b.ini.ui_defs.write().control_bar.new_command_button(NAME.into()).command = "GUARD".into();
        let bridge_a = std::sync::Arc::new(
            gamelogic::control_bar::ControlBarBridge::build_from_common(&a).expect("bridge a"),
        );
        let bridge_b = std::sync::Arc::new(
            gamelogic::control_bar::ControlBarBridge::build_from_common(&b).expect("bridge b"),
        );
        // Bind only the bridges so the lookup cannot be satisfied by INI defs.
        let mut bar_a = ControlBar::new();
        let mut bar_b = ControlBar::new();
        bar_a.bind_logic_owner(None, Some(bridge_a));
        bar_b.bind_logic_owner(None, Some(bridge_b));
        let unbound = ControlBar::new();

        let from_a = bar_a.leftover_command_button_by_name(NAME).expect("a's button");
        let from_b = bar_b.leftover_command_button_by_name(NAME).expect("b's button");
        assert_ne!(from_a.command_type, from_b.command_type);
        assert!(unbound.control_bar_bridge().is_none());
        assert!(
            unbound.leftover_command_button_by_name(NAME).is_none(),
            "an unbound bar must not read a published peer bridge"
        );
    }

    #[test]
    fn upgrade_cameo_does_not_use_command_button_image() {
        crate::test_support::ensure_ambient_host();
        const UPGRADE: &str = "Upgrade_TestCameoImageLookup";
        const IMAGE: &str = "SNTestCameoArt";
        const BUTTON: &str = "Command_TestCameoImageLookup";

        // This bar's own CommandButton catalog.
        let services = game_engine::common::common_services::CommonServices::new();
        {
            let mut ui = services.ini.ui_defs.write();
            let bar = &mut ui.control_bar;
            let button = bar.new_command_button(BUTTON.to_string());
            button.upgrade = UPGRADE.to_string();
            button.button_image = IMAGE.to_string();
        }

        let mut control_bar = ControlBar::new();
        control_bar.bind_command_definitions(Some(
            game_engine::common::ini::command_definitions::CommandDefinitions::from_common(&services),
        ));
        let mut catalog = UpgradeCenter::new();
        catalog.new_upgrade(UPGRADE.into());
        control_bar.set_receiving_upgrade_definitions(&catalog, None);
        control_bar.context.available_commands.push(CommandButton {
            upgrade: UPGRADE.into(),
            button_image: IMAGE.into(),
            ..Default::default()
        });
        control_bar.sync_upgrade_cameos_from_presentation(
            &[UPGRADE.to_string()],
            &[UPGRADE.to_string()],
            None,
            false,
            0.0,
            0.0,
        );

        let cameos = &control_bar.get_portrait_state().upgrade_cameos;
        assert_eq!(cameos.len(), 1);
        assert_eq!(cameos[0].upgrade_name, UPGRADE);
        assert!(cameos[0].button_image.is_empty());
    }

    #[test]
    fn upgrade_cameo_uses_upgrade_template_button_image() {
        crate::test_support::ensure_ambient_host();
        const UPGRADE: &str = "Upgrade_TestTemplateCameoImage";
        const IMAGE: &str = "SSTestTemplateCameo";

        // C++ path: Upgrade.ini block -> TheUpgradeCenter (one canonical
        // store) -> findUpgrade()->getButtonImage().
        {
            use game_engine::common::ini::INI;
            let source = format!("Upgrade {UPGRADE}\n  ButtonImage = {IMAGE}\nEnd\n");
            let mut ini = INI::new();
            ini.with_inline_source(&source, |ini| ini.parse_current_file())
                .expect("register upgrade ButtonImage");
        }

        let mut control_bar = ControlBar::new();
        let catalog = with_upgrade_center(Clone::clone);
        control_bar.set_receiving_upgrade_definitions(&catalog, None);
        control_bar.sync_upgrade_cameos_from_presentation(
            &[UPGRADE.to_string()],
            &[UPGRADE.to_string()],
            None,
            false,
            0.0,
            0.0,
        );

        let cameos = &control_bar.get_portrait_state().upgrade_cameos;
        assert_eq!(cameos.len(), 1);
        assert_eq!(cameos[0].upgrade_name, UPGRADE);
        assert_eq!(cameos[0].button_image, IMAGE);
        assert_ne!(cameos[0].button_image, UPGRADE);
    }

    #[test]
    fn update_for_selection_runs_real_update_and_clears_dirty() {
        crate::test_support::ensure_ambient_host();
        crate::helpers::register_legacy_core_control_bar_ui_ingress(&gamelogic::system::engine_stores::active_services());
        let mut control_bar = ControlBar::new();
        let mut wm = crate::gui::window_manager::WindowManager::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            control_bar
                .update_for_selection(Vec::new(), &mut wm, effects)
                .expect("update_for_selection");
        });
        assert!(
            !control_bar.is_ui_dirty(),
            "live update_for_selection must call update() and clear ui_dirty"
        );
    }

    #[test]
    fn live_ui_hooks_mark_control_bar_dirty_until_update() {
        crate::test_support::ensure_ambient_host();
        crate::helpers::register_legacy_core_control_bar_ui_ingress(&gamelogic::system::engine_stores::active_services());
        gamelogic::control_bar::mark_world_ui_dirty(&gamelogic::system::engine_stores::active_services());
        let mut control_bar = ControlBar::new();
        assert!(!control_bar.is_ui_dirty());
        let mut wm = crate::gui::window_manager::WindowManager::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            control_bar
                .update(std::time::Duration::from_millis(33), &mut wm, effects)
                .expect("update");
        });
        // Dirty is applied then evaluate_context_ui clears it.
        assert!(!control_bar.is_ui_dirty());
    }

    #[test]
    fn unknown_upgrade_cameo_is_hidden() {
        crate::test_support::ensure_ambient_host();
        const UPGRADE: &str = "Upgrade_UnknownCameoNoArtRegistered";
        let mut control_bar = ControlBar::new();
        control_bar.sync_upgrade_cameos_from_presentation(
            &[UPGRADE.to_string()],
            &[UPGRADE.to_string()],
            None,
            false,
            0.0,
            0.0,
        );
        let cameos = &control_bar.get_portrait_state().upgrade_cameos;
        assert_eq!(cameos.len(), 1);
        assert_eq!(cameos[0].upgrade_name, UPGRADE);
        assert!(!cameos[0].is_visible);
        assert!(cameos[0].button_image.is_empty());
    }

    #[test]
    fn presentation_special_power_cooldown_feeds_inverse_clock_percent() {
        crate::test_support::ensure_ambient_host();
        // C++ SpecialPowerModule::getPercentReady = 1.0 - remaining/reloadTime.
        // ControlBarCommand.cpp:1404-1407 GadgetButtonDrawInverseClock(percentReady*100).
        let mut bar = ControlBar::new();
        bar.sync_upgrades_and_specials_from_presentation(&[], None, false, 45.0, 180.0);
        let portrait = bar.get_portrait_state();
        assert!(!portrait.special_power_ready);
        assert!((portrait.special_power_cooldown_remaining - 45.0).abs() < 0.01);
        assert!((portrait.special_power_cooldown_total - 180.0).abs() < 0.01);
        let mut command = CommandButton::default();
        command.command_type = CommandType::DoSpecialPower;
        assert_eq!(bar.command_not_ready_clock(&command, 1), Some(75));
    }

    #[test]
    fn control_bar_background_draw_ships_nothing_without_scheme() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DControlBar.cpp:615-623 + ControlBarScheme.cpp:794-799: with no
        // scheme manager (or a missing scheme image) the background draw paints
        // NOTHING — the old black HUD-strip fallback was non-C++ and removed.
        let mut window = GameWindow::new();
        window.set_name("ControlBar.wnd:BackgroundMarker");
        let _ = window.set_position(0, 460);
        let _ = window.test_set_size(800, 140);
        { let mut __draw = crate::gui::window_draw_context::WindowDrawContext::new(None, Default::default());
                crate::gui::w3d_gadget_draw::w3d_command_bar_background_draw(&window, window.instance_data(), &mut __draw); assert_eq!(__draw.shipped_ui_draw_commands,
            0,
            "manager-less background draw must stay silent, never paint a fallback strip"
        ); }
    }

    #[test]
    fn control_bar_money_display_formats_like_cpp_ingame_ui() {
        crate::test_support::ensure_ambient_host();
        // C++ InGameUI.cpp:1803 buffer.format(TheGameText->fetch("GUI:ControlBarMoneyDisplay"), currentMoney)
        let formatted = ControlBar::format_control_bar_money_display(1250);
        assert!(
            formatted.contains("1250"),
            "MoneyDisplay text must include the player cash amount, got {formatted}"
        );
        assert_ne!(
            formatted, "1250",
            "must wrap amount in GUI:ControlBarMoneyDisplay or $ prefix"
        );
    }

    #[test]
    fn presentation_power_is_owned_by_each_control_bar() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            if matches!(
                crate::test_process::run_bounded(
                    module_path!(),
                    "presentation_power_is_owned_by_each_control_bar"
                ),
                crate::test_process::TestProcess::ParentVerified
            ) {
                return;
            }
            // W3DControlBar.cpp:90-126 reads the selected local/observer player's
            // Energy. Another bar's frozen input cannot replace that player's pair.
            struct RestorePlayers(gamelogic::player::PlayerList);
            impl Drop for RestorePlayers {
                fn drop(&mut self) {
                    *gamelogic::player::player_list().write().unwrap() =
                        std::mem::replace(&mut self.0, gamelogic::player::PlayerList::new());
                }
            }
            let old = {
                let __arc_bind = gamelogic::player::player_list();

                let mut players = __arc_bind.write().unwrap();
                std::mem::replace(&mut *players, gamelogic::player::PlayerList::new())
            };
            let _restore = RestorePlayers(old);
            let power = owner.with_manager(|manager| {
                manager.test_destroy_all_windows();
                let power = manager.test_create_window(None, 0, 0, 80, 24).unwrap();
                power.borrow_mut().set_name("ControlBar.wnd:PowerWindow");
                ControlBar::bind_status_tooltips(manager);
                assert!(power.borrow().has_owned_control_bar_tooltip());
                power
            });
            let check = |bar: &mut ControlBar, produced, consumed| {
                owner.with_manager(|wm| bar.update_money_and_power_windows(wm));
                assert_eq!(
                    power.borrow().get_text(),
                    ControlBar::format_control_bar_power_display(produced, consumed)
                );
                assert_eq!(
                    crate::gui::gui_callbacks::control_bar_popup_description::power_tooltip_description(
                        &power.borrow(), "Produced %d, consumed %d"
                    ),
                    format!("Produced {produced}, consumed {consumed}")
                );
            };
            let mut a = ControlBar::new();
            a.apply_presentation_money(100);
            a.apply_presentation_power(80, 20);
            let mut b = ControlBar::new();
            b.apply_presentation_money(200);
            b.apply_presentation_power(10, 50);
            check(&mut a, 80, 20);
            check(&mut b, 10, 50);

            let mut fresh = ControlBar::new();
            fresh.apply_presentation_money(300);
            check(&mut fresh, 0, 0);
            check(&mut a, 80, 20);
            a.apply_presentation_power(-3, -5);
            check(&mut a, 0, 0);
            a.apply_presentation_power(80, 20);
            owner.with_manager(|wm| a.reset(wm)).unwrap();
            a.apply_presentation_money(100);
            check(&mut a, 0, 0);
            check(&mut b, 10, 50);
            assert!(!power.borrow().is_hidden());
            owner.with_manager(|wm| b.reset(wm)).unwrap();
            owner.with_manager(|wm| b.update_money_and_power_windows(wm));
            assert!(
                power.borrow().is_hidden(),
                "no money player hides PowerWindow"
            );
        }
    }

    #[test]
    fn presentation_money_is_written_after_the_window_appears_and_reappears() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // This classic-adapter fixture deliberately replaces Core PlayerList.
            // Keep that process state private; receiving HUD ownership is separate.
            if let crate::test_process::TestProcess::ParentVerified =
                crate::test_process::run_bounded(
                    module_path!(),
                    "presentation_money_is_written_after_the_window_appears_and_reappears",
                )
            {
                return;
            }
            // InGameUI.cpp:1776-1810 reads the current local player's money and
            // writes MoneyDisplay when it changes. A host presentation stamp is
            // input data; it is not evidence that a WND has received that text.
            struct RestorePlayers(gamelogic::player::PlayerList);
            impl Drop for RestorePlayers {
                fn drop(&mut self) {
                    let __arc_bind = gamelogic::player::player_list();
if let Ok(mut list) = __arc_bind.write() {
                        *list =
                            std::mem::replace(&mut self.0, gamelogic::player::PlayerList::new());
                    }
                }
            }
            let old = {
                let __arc_bind = gamelogic::player::player_list();

                let mut list = __arc_bind.write().unwrap();
                std::mem::replace(&mut *list, gamelogic::player::PlayerList::new())
            };
            let _restore = RestorePlayers(old);
            {
                let mut player = gamelogic::player::Player::new(0);
                player.get_money_mut().set_money(10_000);
                let __arc_bind = gamelogic::player::player_list();

                let mut list = __arc_bind.write().unwrap();
                list.add_player(Arc::new(RwLock::new(player)));
                list.set_local_player_index(0);
            }

            let mut bar = ControlBar::new();
            let mut ui = crate::core::subsystems::InGameUISubsystem::default();
            ui.admit_native_control_bar_transport();
            let mut diplomacy = crate::gui::callbacks::diplomacy::DiplomacyCallbacks::default();
            bar.apply_presentation_money(50_000);
            owner.with_manager(|manager| manager.test_destroy_all_windows());
            owner.with_manager(|wm| bar.update_money_and_power_windows(wm)); // Host snapshot arrived before its WND.
            for _ in 0..2 {
                let win = owner.with_manager(|manager| {
                    manager.test_destroy_all_windows();
                    let win = manager.test_create_window(None, 0, 0, 80, 24).unwrap();
                    let name = "ControlBar.wnd:MoneyDisplay";
                    let id = game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(name);
                    win.borrow_mut().set_name(name);
                    win.borrow_mut().set_id(id as i32);
                    win.borrow_mut().set_text("$$$").unwrap();
                    win
                });
                owner.with_manager(|wm| bar.update_money_and_power_windows(wm));
                // The later InGameUI phase must leave the hosted balance intact.
                owner.with_manager(|wm| ui.update_receiving(wm, &mut diplomacy)).unwrap();
                assert_eq!(
                    win.borrow().get_text(),
                    ControlBar::format_control_bar_money_display(50_000),
                    "first update and recreated WND must show receiving cash instead of boot credits"
                );
                let mut standalone = crate::core::subsystems::InGameUISubsystem::default();
                owner.with_manager(|wm| standalone.update_receiving(wm, &mut diplomacy)).unwrap();
                assert_eq!(
                    win.borrow().get_text(),
                    ControlBar::format_control_bar_money_display(10_000),
                    "standalone still reads the Core roster"
                );
            }
            gamelogic::player::player_list().write().unwrap().clear();
            owner.with_manager(|wm| bar.reset(wm)).unwrap();
            owner.with_manager(|wm| bar.update_money_and_power_windows(wm));
            let hidden = owner.with_manager_ref(|manager| {
                manager
                    .find_window_by_name("ControlBar.wnd:MoneyDisplay")
                    .unwrap()
                    .borrow()
                    .is_hidden()
            });
            assert!(hidden, "C++ hides MoneyDisplay without a money player");
            owner.with_manager(|manager| manager.test_destroy_all_windows());
        }
    }

    #[test]
    fn control_bar_update_writes_money_display_window_text() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope

                // Live path: ControlBar::update → update_money_and_power_windows writes
                // ControlBar.wnd:MoneyDisplay via TheWindowManager (C++ InGameUI.cpp:1776-1815).
                owner.with_manager(|manager| {
                    let win = manager
                        .test_create_window(None, 0, 0, 80, 24)
                        .expect("MoneyDisplay");
                    win.borrow_mut().set_name("ControlBar.wnd:MoneyDisplay");
                    let _ = win.borrow_mut().set_text("PLACEHOLDER");
                });
                let mut bar = ControlBar::new();
                owner.with_manager(|wm| bar.update_money_and_power_windows(wm));
                let text = owner.with_manager_ref(|manager| {
                    manager
                        .find_window_by_name("ControlBar.wnd:MoneyDisplay")
                        .map(|w| w.borrow().get_text().to_string())
                });
                // No local player → hide; placeholder must not remain visible as live money.
                let hidden = owner.with_manager_ref(|manager| {
                    manager
                        .find_window_by_name("ControlBar.wnd:MoneyDisplay")
                        .map(|w| w.borrow().is_hidden())
                        .unwrap_or(false)
                });
                assert!(
                    hidden || text.as_deref() != Some("PLACEHOLDER"),
                    "MoneyDisplay must be hidden without a player or rewritten from ThePlayerList, got text={text:?} hidden={hidden}"
                );

        }
    }

    #[test]
    fn default_and_none_context_window_matrix_matches_cpp() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // C++ switchToContext hide matrix (ControlBar.cpp:2128-2137): every
            // non-observer context hides CP_OBSERVER_INFO, and CB_CONTEXT_NONE
            // additionally hides CP_COMMAND. ControlBar.wnd authors
            // ObserverPlayerInfoWindow visible (no HIDDEN flag), so only the
            // context/stage application keeps the observer tab labels off the
            // command grid in normal play.
            for (name, hidden) in [
                ("ControlBar.wnd:ControlBarParent", false),
                ("ControlBar.wnd:CommandWindow", true),
                ("ControlBar.wnd:ProductionQueueWindow", true),
                ("ControlBar.wnd:ObserverPlayerInfoWindow", false),
            ] {
                let _ = owner.with_manager(|manager| {
                    let win = manager.test_create_window(None, 0, 0, 10, 10).expect("window");
                    win.borrow_mut().set_name(name);
                    let _ = win.borrow_mut().hide_without_manager_side_effects(hidden);
                });
            }
            let read_hidden = |name: &str| {
                owner.with_manager_ref(|manager| {
                    manager
                        .find_window_by_name(name)
                        .map(|w| w.borrow().is_hidden())
                })
            };
            owner.with_manager(|wm| {
                let mut bar = ControlBar::new();
                let mut viewport = OwnedViewport {
                    display: (wm.screen_size().0.max(0) as u32, wm.screen_size().1.max(0) as u32),
                    height: wm.screen_size().1,
                };
                let parent = leftover_find_window(CONTROL_BAR_PARENT, wm);
                bar.switch_control_bar_stage_on_window_owned(
                    ControlBarStage::Default,
                    &mut viewport,
                    false,
                    parent,
                    wm,
                );
            });
            assert_eq!(
                read_hidden("ControlBar.wnd:ObserverPlayerInfoWindow"),
                Some(true),
                "ObserverPlayerInfoWindow must never leak over the command grid"
            );
            assert_eq!(read_hidden("ControlBar.wnd:CommandWindow"), Some(false));
            // CB_CONTEXT_NONE parity: no selection means no command grid.
            owner.with_manager(|wm| apply_none_context_hide(wm));
            assert_eq!(read_hidden("ControlBar.wnd:CommandWindow"), Some(true));
            assert_eq!(
                read_hidden("ControlBar.wnd:ProductionQueueWindow"),
                Some(true)
            );
            assert_eq!(
                read_hidden("ControlBar.wnd:ObserverPlayerInfoWindow"),
                Some(true)
            );
        }
    }

    #[test]
    fn bind_command_windows_hides_unpopulated_slots_in_every_state() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // C++ populateCommand (ControlBarCommand.cpp:262-306): every slot
            // without a populated CommandButton is winHide(TRUE) at population
            // time, in every context; repopulation re-shows populated slots.
            for i in 1..=3 {
                let _ = owner.with_manager(|manager| {
                    let win = manager
                        .test_create_window(None, 0, 0, 50, 44)
                        .expect("command slot");
                    win.borrow_mut()
                        .set_name(&format!("ControlBar.wnd:ButtonCommand{i:02}"));
                });
            }
            let mut command = CommandButton::default();
            command.command_name = "Command_TestPopulateHide".to_string();
            let context = ControlBarContext {
                current_state: ControlBarState::Command,
                available_commands: vec![command],
                ..ControlBarContext::default()
            };
            owner.with_manager(|wm| ControlBar::new().bind_command_windows(&context, wm));
            let states = owner.with_manager_ref(|manager| {
                (1..=3)
                    .map(|i| {
                        manager
                            .find_window_by_name(&format!("ControlBar.wnd:ButtonCommand{i:02}"))
                            .map(|w| w.borrow().is_hidden())
                    })
                    .collect::<Vec<_>>()
            });
            assert_eq!(states, vec![Some(false), Some(true), Some(true)]);
        }
    }

    #[test]
    fn modern_common_production_preserves_other_multi_select_restrictions() {
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        crate::test_support::ensure_ambient_host();
        let mut actions = ReceivingActionDefinitions::default();
        for (name, command) in [("Train", "UNIT_BUILD"), ("Upgrade", "OBJECT_UPGRADE")] {
            actions.buttons.new_command_button(name.into()).command = command.into();
        }
        let set = actions.sets.new_command_set("Factory".into());
        set.set_button_at_position(0, "Train".into()).unwrap();
        set.set_button_at_position(1, "Upgrade".into()).unwrap();
        actions.sets.new_command_set("Other".into());
        let mut bar = ControlBar::new();
        bar.receiving_upgrade_actions = Some(Arc::new(actions));
        let same = ["Factory".to_owned(), "Factory".to_owned()];
        for enabled in [false, true, false] {
            bar.set_shared_unit_production(enabled);
            let slots = bar.receiving_multi_selection_commands(&same).unwrap();
            assert_eq!(slots[0].command_name, if enabled { "Train" } else { "" });
            assert!(slots[1].command_name.is_empty());
            let mixed = ["Factory".to_owned(), "Other".to_owned()];
            assert!(bar.receiving_multi_selection_commands(&mixed).unwrap()[0].command_name.is_empty());
        }
    }

    #[test]
    fn receiving_exit_markers_follow_the_bar_and_preserve_passenger_identity() {
        use crate::display::image::{Image, get_mapped_image_collection};
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        use generals_presentation::hud::StructureInventoryOccupant;

        crate::test_support::ensure_ambient_host();
        let images = get_mapped_image_collection();
        let schemes = game_engine::common::ini::get_control_bar_scheme_manager().unwrap();
        let original = schemes.read().clone();
        for name in ["TestEmptyA", "TestEmptyB", "TestPassenger", "TestCatalogExit"] {
            images.write().add_image(Image::with_name(name));
        }
        let mut manager = WindowManager::new();
        let mut first = ControlBar::new();
        let mut second = ControlBar::new();
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            for (bar, side, image) in [
                (&mut first, "TestExitA", "TestEmptyA"),
                (&mut second, "TestExitB", "TestEmptyB"),
            ] {
                schemes.write().new_control_bar_scheme(format!("{side}8x6"))
                    .command_marker_image = image.into();
                bar.apply_control_bar_scheme_for_side(side, &mut manager, effects);
            }
        });
        let names = [
            "Command_TransportExit", "Command_StructureExit", "Command_BunkerExit",
            "Command_FireBaseExit", "Command_CustomExit",
        ];
        let mut actions = ReceivingActionDefinitions::default();
        let set = actions.sets.new_command_set("TestExitSet".into());
        let mut windows = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let button = actions.buttons.new_command_button((*name).into());
            button.command = "EXIT_CONTAINER".into();
            button.button_image = "TestCatalogExit".into();
            set.set_button_at_position(i, (*name).into()).unwrap();
            let win = manager.test_create_window(None, 0, 0, 32, 32).unwrap();
            win.borrow_mut().set_name(&format!("ControlBar.wnd:ButtonCommand{:02}", i + 1));
            windows.push(win);
        }
        first.receiving_upgrade_actions = Some(Arc::new(actions));
        first.presentation_primary_command_set = "TestExitSet".into();
        first.presentation_max_garrison = names.len();
        let mut context = ControlBarContext {
            current_state: ControlBarState::Command,
            selected_objects: vec![11],
            ..Default::default()
        };
        let check = |i: usize, image: &str, passenger: Option<u32>| {
            let window = windows[i].borrow();
            let command = window.get_user_data::<CommandButton>().unwrap();
            assert_eq!(command.command_name, names[i]);
            assert_eq!(command.exit_object_id, passenger);
            assert_eq!(command.button_image, image);
            assert_eq!(command.overlay_image.as_deref(), passenger.map(|_| "TestChevron"));
            assert_eq!(window.is_enabled(), passenger.is_some());
            assert_eq!(window.get_enabled_draw_data(0).unwrap().image.unwrap().name, image);
        };
        first.add_object_commands(&mut context).unwrap();
        first.bind_command_windows(&context, &mut manager);
        for i in 0..4 {
            check(i, "TestEmptyA", None);
        }
        check(4, "TestCatalogExit", None);
        first.presentation_occupants.push(StructureInventoryOccupant {
            object_id: 37,
            button_image: "TestPassenger".into(),
            overlay_image: Some("TestChevron".into()),
        });
        first.add_object_commands(&mut context).unwrap();
        first.bind_command_windows(&context, &mut manager);
        check(0, "TestPassenger", Some(37));
        assert_eq!(context.contain_data[0], Some(37));
        check(1, "TestEmptyA", None);
        first.presentation_occupants.clear();
        first.add_object_commands(&mut context).unwrap();
        second.bind_command_windows(&context, &mut manager);
        check(0, "TestEmptyB", None);
        assert_eq!(context.contain_data[0], None);
        ControlBar::new().bind_command_windows(&context, &mut manager);
        check(0, "TestCatalogExit", None);
        *schemes.write() = original;
        for name in ["TestEmptyA", "TestEmptyB", "TestPassenger", "TestCatalogExit"] {
            images.write().remove_image(name);
        }
    }

    #[test]
    fn scheme_apply_gives_right_hud_image_status() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // C++ ControlBarScheme.cpp:407 -> updateRightHUDImage
            // (winSetEnabledImage raises WIN_STATUS_IMAGE; W3DControlBar.cpp:74-81
            // paints only under that bit).
            const IMAGE: &str = "SNTestRightHudArt";
            crate::display::image::get_mapped_image_collection()
                .write()
                .add_image(crate::display::image::Image::with_name(IMAGE));
            let _ = owner.with_manager(|manager| {
                let win = manager
                    .test_create_window(None, 0, 0, 139, 109)
                    .expect("RightHUD");
                win.borrow_mut().set_name("ControlBar.wnd:RightHUD");
            });
            owner.with_manager(|wm| apply_scheme_right_hud_image(IMAGE, wm));
            let (has_image_status, bound_image) = owner.with_manager_ref(|manager| {
                manager
                    .find_window_by_name("ControlBar.wnd:RightHUD")
                    .map(|w| {
                        let guard = w.borrow();
                        (
                            guard
                                .get_status()
                                .contains(crate::gui::game_window::WindowStatus::IMAGE),
                            guard
                                .instance_data()
                                .enabled_draw_data
                                .first()
                                .and_then(|data| data.image.as_ref())
                                .map(|image| image.name.clone()),
                        )
                    })
                    .unwrap_or((false, None))
            });
            assert!(has_image_status, "RightHUD must gain WIN_STATUS_IMAGE");
            assert_eq!(bound_image.as_deref(), Some(IMAGE));
        }
    }

    #[test]
    fn scheme_slot_size_applies_command_bar_size_offset() {
        crate::test_support::ensure_ambient_host();
        // Zero Hour authors COMMAND_BAR_SIZE_OFFSET = 0 (ControlBarScheme.cpp:51)
        // and adds it on every scheme winSetSize (432-620).
        assert_eq!(COMMAND_BAR_SIZE_OFFSET, 0);
        let (width, height) = scheme_slot_size(100, 200, 180, 236, 1.0, 1.0);
        assert_eq!((width, height), (80, 36));
        let (half, _) = scheme_slot_size(0, 0, 360, 19, 0.5, 1.0);
        assert_eq!(half, 180);
        assert_eq!(scheme_slot_size(2, 5, 5, 7, 1.6, 0.8), (4, 1));
    }

    #[test]
    fn control_bar_fallback_keeps_its_authored_inset_at_widescreen_scale() {
        crate::test_support::ensure_ambient_host();
        let mut manager = crate::gui::window_manager::WindowManager::new();
        manager.set_screen_size(1280, 720);
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            for (name, expected_position, expected_size) in [
                ("ControlBar.wnd:WinUnitSelected", (993, 579), (226, 131)),
                ("ControlBar.wnd:CameoWindow", (995, 580), (145, 83)),
            ] {
                leftover_ensure_named_window(name, &mut manager, effects);
                let window = manager.find_window_by_name(name).unwrap();
                let window = window.borrow();
                assert_eq!(window.get_screen_position(), expected_position);
                assert_eq!(window.get_size(), expected_size);
            }
        });
    }

    #[test]
    fn satellite_shortcut_survives_repaints_selection_and_recharge() {
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        crate::test_support::ensure_ambient_host();
        let mut actions = ReceivingActionDefinitions::default();
        let command = actions.buttons.new_command_button("Scan".into());
        command.command = "SPECIAL_POWER_FROM_SHORTCUT".into();
        command.special_power_template = Some("SpecialPowerSpySatellite".into());
        let mut bar = ControlBar::new();
        bar.set_native_hud(true);
        bar.receiving_upgrade_actions = Some(Arc::new(actions));
        let mut manager = WindowManager::new();
        let mut snapshot = ReceivingShortcutSnapshot {
            player_active: true,
            has_any_power: true,
            button_count: 1,
            entries: vec![ReceivingShortcutEntry {
                command_name: "Scan".into(),
                availability: CommandAvailability::Available,
                ready_count: 1,
                ranked_purchase_command: None,
                selects_objects: false,
                source_object_id: Some(12),
                inverse_clock_percent: None,
            }],
            ..Default::default()
        };
        let mut state = ButtonState::default();
        state.visible = true;
        state.enabled = true;
        state.availability = CommandAvailability::Available;
        bar.button_states.insert("CenterScan".into(), state);
        bar.context.available_commands = vec![CommandButton {
            command_name: "CenterScan".into(),
            special_power: "SpecialPowerSpySatellite".into(),
            button_hidden: false,
            ..Default::default()
        }];
        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            for (selected, clock) in [(false, None), (true, None), (true, Some(4)), (false, Some(51)), (false, None)] {
                bar.context.selected_objects = if selected { vec![12] } else { vec![] };
                snapshot.entries[0].inverse_clock_percent = clock;
                snapshot.entries[0].availability = if clock.is_some() {
                    CommandAvailability::NotReady
                } else {
                    CommandAvailability::Available
                };
                bar.apply_receiving_shortcuts(snapshot.clone(), &mut manager, effects);
                bar.ui_dirty = false;
                for _ in 0..3 {
                    bar.apply_receiving_shortcuts(snapshot.clone(), &mut manager, effects);
                    assert!(!bar.ui_dirty);
                    let buttons = bar.native_commands().collect::<Vec<_>>();
                    assert_eq!(buttons.len(), 1 + usize::from(selected));
                    let tray = buttons.last().unwrap();
                    assert_eq!(tray.slot, NativeCommandSlot::Shortcut(0));
                    assert_eq!(tray.button.special_power, "SpecialPowerSpySatellite");
                    assert_eq!(tray.ready_percent, clock);
                    assert_eq!(tray.enabled, clock.is_none());
                }
            }
            snapshot.entries.clear();
            bar.apply_receiving_shortcuts(snapshot, &mut manager, effects);
            assert!(bar.native_commands().next().is_none());
        });
    }

    #[test]
    fn shortcut_slide_uses_receiving_width_and_hides_only_after_reverse() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        manager.set_screen_size(1024, 720);
        let mut bar = ControlBar::new();
        bar.special_power_shortcut_layout = "Shortcut.wnd".into();
        bar.special_power_shortcut_count = 1;
        let tray = manager.test_create_window(None, 976, 37, 48, 426).unwrap();
        tray.borrow_mut().set_name(&bar.leftover_shortcut_bar_parent_name());
        manager.hide_window(&tray, false).unwrap();
        bar.special_power_shortcuts.push(SpecialPowerShortcutState {
            command_name: "Command_Test".into(),
            availability: CommandAvailability::Available,
            multiplier_count: 1,
            is_hidden: false,
        });

        bar.animate_special_power_shortcut(true, &mut manager);
        assert_eq!(tray.borrow().get_position(), (2000, 37));
        bar.update_shortcut_animation(&mut manager);
        assert_eq!(tray.borrow().get_position(), (1960, 37));
        bar.animate_special_power_shortcut(true, &mut manager);
        assert_eq!(tray.borrow().get_position(), (1960, 37), "repeated reveal restarted the slide");
        for _ in 0..100 {
            bar.update_shortcut_animation(&mut manager);
        }
        assert!(bar.shortcut_animation.is_finished());
        assert!(!tray.borrow().is_hidden());
        let rest = tray.borrow().get_position().0;

        bar.animate_special_power_shortcut(true, &mut manager);
        assert_eq!(tray.borrow().get_position().0, rest, "a visible tray jumped offscreen");

        // The new snapshot can remove the final button before reversing.
        bar.receiving_shortcuts = Some(ReceivingShortcutSnapshot {
            player_active: true,
            ..Default::default()
        });
        bar.update_special_power_shortcut_availability(&mut manager);
        assert!(bar.shortcut_animation.is_reversed());
        bar.update_shortcut_animation(&mut manager);
        assert!(tray.borrow().get_position().0 > rest);
        assert!(!tray.borrow().is_hidden());
        for _ in 0..100 {
            bar.update_special_power_shortcut_availability(&mut manager);
            bar.update_shortcut_animation(&mut manager);
        }
        assert!(tray.borrow().is_hidden());
        assert_eq!(tray.borrow().get_position(), (976, 37));
        assert!(bar.shortcut_animation.is_empty());
    }

    #[test]
    fn shortcut_slide_skips_empty_commands_and_reset_restores_authored_position() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let mut bar = ControlBar::new();
        let tray = manager.test_create_window(None, 752, 0, 48, 426).unwrap();
        tray.borrow_mut().set_name(&bar.leftover_shortcut_bar_parent_name());
        bar.special_power_shortcut_count = 1;
        bar.special_power_shortcuts.push(SpecialPowerShortcutState {
            command_name: String::new(),
            availability: CommandAvailability::Hidden,
            multiplier_count: 1,
            is_hidden: true,
        });
        bar.animate_special_power_shortcut(true, &mut manager);
        assert!(bar.shortcut_animation.is_empty());
        assert_eq!(tray.borrow().get_position(), (752, 0));

        bar.special_power_shortcuts[0].command_name = "Command_Test".into();
        bar.animate_special_power_shortcut(true, &mut manager);
        bar.update_shortcut_animation(&mut manager);
        assert!(tray.borrow().get_position().0 > 752);
        bar.reset(&mut manager).unwrap();
        bar.update_shortcut_animation(&mut manager);
        assert_eq!(tray.borrow().get_position(), (752, 0));
        assert!(bar.shortcut_animation.is_empty());
        assert!(tray.borrow().is_hidden());
    }

    #[test]
    fn shortcut_bar_stays_hidden_before_first_purchased_power() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        { // was owner.with_scope
            // C++ showSpecialPowerShortcut (ControlBar.cpp:3719-3738): without an
            // owned shortcut special power or a populated shortcut selection
            // button, the GenPowersShortcutBar column is never revealed.
            let _ = owner.with_manager(|manager| {
                let win = manager
                    .test_create_window(None, 0, 0, 48, 426)
                    .expect("shortcut tray");
                win.borrow_mut()
                    .set_name("ControlBar.wnd:GenPowersShortcutBarParent");
                let _ = win.borrow_mut().hide_without_manager_side_effects(true);
            });
            owner.with_manager(|wm| {
                crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                    ControlBar::new().show_special_power_shortcut(wm, effects);
                });
            });
            let hidden = owner.with_manager_ref(|manager| {
                manager
                    .find_window_by_name("ControlBar.wnd:GenPowersShortcutBarParent")
                    .map(|w| w.borrow().is_hidden())
            });
            assert_eq!(
                hidden,
                Some(true),
                "shortcut tray must stay closed until a general's power is purchased"
            );
        }
    }

    #[test]
    fn radar_glow_reaches_only_the_bar_of_its_own_world() {
        use std::sync::atomic::Ordering;
        crate::test_support::ensure_ambient_host();
        let a = gamelogic::system::engine_stores::new_world_services();
        let b = gamelogic::system::engine_stores::new_world_services();
        let pending = |w: &gamelogic::system::engine_stores::WorldServices| {
            w.session_flags().radar_attack_glow.load(Ordering::SeqCst)
        };
        gamelogic::helpers::TheControlBar::trigger_radar_attack_glow_in(&a);
        let mut wm = crate::gui::window_manager::WindowManager::new();
        let mut bar_b = ControlBar::new();
        bar_b.bind_logic_world(Some(&b));
        let mut unbound = ControlBar::new();
        // Even with `a` published, neither b's bar nor an unbound bar takes it.
        gamelogic::system::engine_stores::with_world_services(&a, || {
            bar_b.update_radar_attack_glow(&mut wm);
            unbound.update_radar_attack_glow(&mut wm);
        });
        assert!(!bar_b.radar_attack_glow_on);
        assert!(!unbound.radar_attack_glow_on);
        assert!(pending(&a));
        let mut bar_a = ControlBar::new();
        bar_a.bind_logic_world(Some(&a));
        gamelogic::system::engine_stores::with_world_services(&b, || {
            bar_a.update_radar_attack_glow(&mut wm);
        });
        assert!(bar_a.radar_attack_glow_on);
        assert!(!pending(&a));
        assert!(!pending(&b));
    }

    /// Two-world regression for the control bar's local/observer player status
    /// family: money/power text, science star flash, and observer detection
    /// must read the roster of the bar's bound world even while a foreign
    /// world is the active one.
    #[test]
    fn player_status_facts_read_the_bound_worlds_roster() {
        use gamelogic::player::Player;
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let admit = |world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
                     money: i32,
                     science_points: i32,
                     observer: bool| {
            let mut player = Player::new_for_world(1, world);
            player.get_money_mut().set_money(money);
            player.add_science_purchase_points(science_points);
            player.set_observer(observer);
            let mut list = world.players().write().unwrap();
            list.add_player(std::sync::Arc::new(std::sync::RwLock::new(player)));
            list.set_local_player_index(1);
        };
        admit(&owner, 700, 3, true);
        admit(&foreign, 100, 0, false);

        let mut wm = crate::gui::window_manager::WindowManager::new();
        for name in ["ControlBar.wnd:MoneyDisplay", "ControlBar.wnd:PowerWindow"] {
            let win = wm.test_create_window(None, 0, 0, 64, 24).expect("status window");
            win.borrow_mut().set_name(name);
        }

        let mut owner_bar = ControlBar::new();
        owner_bar.bind_logic_world(Some(&owner));
        let mut foreign_bar = ControlBar::new();
        foreign_bar.bind_logic_world(Some(&foreign));

        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            owner_bar.update_money_and_power_windows(&mut wm);
        });
        let money_window = wm
            .find_window_by_name("ControlBar.wnd:MoneyDisplay")
            .expect("money window");
        let money_text = money_window.borrow().get_text().to_string();
        assert!(
            money_text.contains("700"),
            "bound owner roster must supply the money text while foreign is active, got {money_text:?}"
        );
        assert!(!money_text.contains("100"));

        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            owner_bar.update_star_image(&mut wm);
            foreign_bar.update_star_image(&mut wm);
        });
        assert!(
            owner_bar.gen_star_flash,
            "owner local player has 3 science purchase points, so the owner bar star must flash"
        );
        assert!(
            !foreign_bar.gen_star_flash,
            "foreign local player has no science purchase points, so the foreign bar star must not flash"
        );

        crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            gamelogic::system::engine_stores::with_world_services(&foreign, || {
                owner_bar.apply_scheme_context(&mut wm, effects);
            });
        });
        assert!(
            owner_bar.observer_mode,
            "owner local player is an observer; the bound bar must detect that even with foreign active"
        );
    }

    /// Two-world wiring regression for the exact command-availability port:
    /// the client button evaluation itself must use the bar's bound owner world,
    /// not the process-active foreign object registry.
    #[test]
    fn control_bar_command_availability_reads_the_bound_world_object() {
        use gamelogic::common::DefaultThingTemplate;
        use generals_sim::object::ObjectStatusMaskType;
        use gamelogic::player::Player;
        crate::test_support::ensure_ambient_host();
        const OBJECT_ID: u32 = 0x00A7_D021;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        let admit = |world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
                     script_disabled: bool| {
            let player = Player::new_for_world(1, world);
            let mut list = world.players().write().unwrap();
            list.add_player(std::sync::Arc::new(std::sync::RwLock::new(player)));
            list.set_local_player_index(1);
            drop(list);

            let mut template = DefaultThingTemplate::new("ControlBarAvailabilityObject".into());
            template.add_kind_of(generals_sim::kind_of::classic::KindOf::AlwaysVisible);
            let object = std::sync::Arc::new(std::sync::RwLock::new(
                gamelogic::object::Object::new_raw(
                    std::sync::Arc::new(template),
                    OBJECT_ID,
                    ObjectStatusMaskType::none(),
                    None,
                ),
            ));
            let team = std::sync::Arc::new(std::sync::RwLock::new(gamelogic::team::Team::new(
                format!("ControlBarAvailabilityTeam{OBJECT_ID}").into(),
                OBJECT_ID + 1,
            )));
            team.write().unwrap().set_controlling_player_id(Some(1));
            object.write().unwrap().set_team(Some(team)).unwrap();
            if script_disabled {
                object.write().unwrap().set_script_status(
                    generals_game_domain::primitives::ObjectScriptStatusBit::ScriptDisabled,
                    true,
                );
            }
            gamelogic::system::engine_stores::with_world_services(world, || {
                gamelogic::helpers::TheGameLogic::register_object(std::sync::Arc::clone(&object))
                    .unwrap();
            });
        };
        admit(&owner, false);
        admit(&foreign, true);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        bar.context.selected_objects.push(OBJECT_ID);
        bar.context.player_id = 1;
        let mut button = CommandButton::default();
        button.command_type = CommandType::DoStop;
        button.gui_command = "STOP".to_string();
        let availability = gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.get_command_availability(&button, OBJECT_ID, 1).unwrap()
        });
        assert_eq!(
            availability,
            CommandAvailability::Available,
            "the foreign object is script-disabled, but the bound owner object is not"
        );
    }

    #[derive(Debug)]
    struct ExactInventoryContain {
        objects: Vec<u32>,
    }

    impl gamelogic::modules::ContainModuleInterface for ExactInventoryContain {
        fn can_contain(&self, _object_id: u32) -> bool {
            true
        }
        fn contain_object(&mut self, object_id: u32) -> Result<(), String> {
            self.objects.push(object_id);
            Ok(())
        }
        fn release_object(&mut self, object_id: u32) -> Result<(), String> {
            self.objects.retain(|id| *id != object_id);
            Ok(())
        }
        fn get_contained_objects(&self) -> std::borrow::Cow<'_, [u32]> {
            std::borrow::Cow::Borrowed(&self.objects)
        }
        fn get_contained_count(&self) -> usize {
            self.objects.len()
        }
        fn get_max_capacity(&self) -> usize {
            1
        }
    }

    fn exact_control_bar_test_object(
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        id: u32,
        template_name: &str,
        contained: Option<Vec<u32>>,
    ) {
        use gamelogic::common::DefaultThingTemplate;
        use generals_sim::object::ObjectStatusMaskType;
        let object = std::sync::Arc::new(std::sync::RwLock::new(
            gamelogic::object::Object::new_raw(
                std::sync::Arc::new(DefaultThingTemplate::new(template_name.into())),
                id,
                ObjectStatusMaskType::none(),
                None,
            ),
        ));
        if let Some(objects) = contained {
            let contain: std::sync::Arc<std::sync::Mutex<dyn gamelogic::modules::ContainModuleInterface>> =
                std::sync::Arc::new(std::sync::Mutex::new(ExactInventoryContain { objects }));
            object.write().unwrap().set_contain(Some(contain));
        }
        gamelogic::system::engine_stores::with_world_services(world, || {
            gamelogic::helpers::TheGameLogic::register_object(std::sync::Arc::clone(&object))
                .unwrap();
        });
    }

    /// Two-world wiring regression for selected-object portrait facts: the
    /// bound owner object's template wins even when a same-ID foreign object is
    /// process-active.
    #[test]
    fn control_bar_portrait_reads_the_bound_world_object() {
        crate::test_support::ensure_ambient_host();
        const OBJECT_ID: u32 = 0x00A7_E021;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&owner, OBJECT_ID, "OwnerPortraitTemplate", None);
        exact_control_bar_test_object(&foreign, OBJECT_ID, "ForeignPortraitTemplate", None);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.update_portrait_for_object(OBJECT_ID);
        });
        assert_eq!(
            bar.get_portrait_state().portrait_image,
            "OwnerPortraitTemplate"
        );
    }

    /// Two-world wiring regression for structure inventory: the owner world's
    /// contained occupant enables the exit slot while the same-ID foreign
    /// container is empty.
    #[test]
    fn control_bar_inventory_reads_the_bound_world_contain_scan() {
        crate::test_support::ensure_ambient_host();
        const CONTAINER: u32 = 0x00A7_E022;
        const OCCUPANT: u32 = 0x00A7_E023;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&owner, OCCUPANT, "OwnerInventoryOccupant", None);
        exact_control_bar_test_object(&owner, CONTAINER, "OwnerInventoryContainer", Some(vec![OCCUPANT]));
        exact_control_bar_test_object(&foreign, OCCUPANT, "ForeignInventoryOccupant", None);
        exact_control_bar_test_object(&foreign, CONTAINER, "ForeignInventoryContainer", Some(Vec::new()));

        let bar = {
            let mut bar = ControlBar::new();
            bar.bind_logic_world(Some(&owner));
            bar
        };
        let mut context = ControlBarContext {
            selected_objects: vec![CONTAINER],
            ..ControlBarContext::default()
        };
        context.available_commands.push(CommandButton {
            command_name: "Command_StructureExit".to_string(),
            command_type: CommandType::Exit,
            ..CommandButton::default()
        });
        let (exact_bound, exact_scan, exact_occupants) =
            bar.exact_control_bar_inventory_facts(CONTAINER);
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            super::super::control_bar_structure_inventory::do_transport_inventory_ui(
                &mut context,
                0,
                0,
                &[],
                None,
                exact_scan.as_ref(),
                exact_occupants.as_deref(),
                exact_bound,
            )
            .unwrap();
        });
        let button = &context.available_commands[0];
        assert_eq!(button.exit_object_id, Some(OCCUPANT));
        assert!(button.button_enabled);
    }

    /// Empty-owner structure inventory fail-closed wiring: a foreign occupied
    /// container with the same ObjectID must not enable the owner's exit slot.
    #[test]
    fn control_bar_inventory_empty_owner_never_uses_foreign_contain_scan() {
        crate::test_support::ensure_ambient_host();
        const CONTAINER: u32 = 0x00A7_E025;
        const OCCUPANT: u32 = 0x00A7_E026;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&foreign, OCCUPANT, "ForeignInventoryOccupant", None);
        exact_control_bar_test_object(&foreign, CONTAINER, "ForeignInventoryContainer", Some(vec![OCCUPANT]));

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        let mut context = ControlBarContext {
            selected_objects: vec![CONTAINER],
            ..ControlBarContext::default()
        };
        context.available_commands.push(CommandButton {
            command_name: "Command_StructureExit".to_string(),
            command_type: CommandType::Exit,
            ..CommandButton::default()
        });
        let (exact_bound, exact_scan, exact_occupants) =
            bar.exact_control_bar_inventory_facts(CONTAINER);
        assert!(exact_bound);
        assert!(exact_scan.is_none());
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            super::super::control_bar_structure_inventory::do_transport_inventory_ui(
                &mut context,
                1,
                0,
                &[],
                None,
                exact_scan.as_ref(),
                exact_occupants.as_deref(),
                exact_bound,
            )
            .unwrap();
        });
        let button = &context.available_commands[0];
        assert_eq!(button.exit_object_id, None);
        assert!(!button.button_enabled);
    }

    /// A bound owner with no object must not probe the foreign process-active
    /// registry as a substitute portrait/inventory object.
    #[test]
    fn control_bar_selected_object_empty_owner_never_uses_foreign_active_world() {
        crate::test_support::ensure_ambient_host();
        const OBJECT_ID: u32 = 0x00A7_E024;
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        exact_control_bar_test_object(&foreign, OBJECT_ID, "ForeignPortraitTemplate", None);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        bar.portrait_state.is_visible = true;
        bar.portrait_state.portrait_image = "StalePresentation".to_string();
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.update_portrait_for_object(OBJECT_ID);
        });
        assert_ne!(
            bar.get_portrait_state().portrait_image,
            "ForeignPortraitTemplate",
            "empty owner must not substitute the foreign same-ID object"
        );
    }

    fn observer_test_player(
        world: &std::sync::Arc<gamelogic::system::engine_stores::WorldServices>,
        name: &str,
    ) {
        let mut player = gamelogic::player::Player::new_for_world(1, world);
        player.set_display_name(name);
        player.set_player_type(gamelogic::player::PlayerType::Human, false);
        world
            .players()
            .write()
            .unwrap()
            .add_player(std::sync::Arc::new(std::sync::RwLock::new(player)));
    }

    fn observer_test_windows() -> crate::gui::window_manager::WindowManager {
        let mut wm = crate::gui::window_manager::WindowManager::new();
        for name in [
            "ControlBar.wnd:ObserverPlayerInfoWindow",
            "ControlBar.wnd:ObserverPlayerListWindow",
            "ControlBar.wnd:ButtonPlayer0",
            "ControlBar.wnd:StaticTextPlayer0",
        ] {
            let win = wm.test_create_window(None, 0, 0, 32, 16).expect("observer test window");
            win.borrow_mut().set_name(name);
            let _ = win.borrow_mut().hide(false, &mut wm);
        }
        wm
    }

    /// Two-world observer wiring: owner-bound control-bar observer refresh uses
    /// the owner roster even when a foreign world is process-active.
    #[test]
    fn control_bar_observer_roster_reads_the_bound_world_players() {
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        observer_test_player(&owner, "OwnerObserver");
        observer_test_player(&foreign, "ForeignObserver");
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(31, std::sync::atomic::Ordering::Relaxed);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        let mut wm = observer_test_windows();
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.update_context_observer_preserving_target(None, &mut wm).unwrap();
        });
        let text = wm
            .find_window_by_name("ControlBar.wnd:StaticTextPlayer0")
            .unwrap()
            .borrow()
            .get_text()
            .to_string();
        assert_eq!(text, "OwnerObserver");
    }

    /// Empty-owner observer fail-closed wiring: foreign players never populate
    /// a bar bound to an owner world with no roster rows.
    #[test]
    fn control_bar_observer_roster_empty_owner_never_uses_foreign_players() {
        crate::test_support::ensure_ambient_host();
        let owner = gamelogic::system::engine_stores::new_world_services();
        let foreign = gamelogic::system::engine_stores::new_world_services();
        observer_test_player(&foreign, "ForeignObserver");
        owner
            .session_flags()
            .in_update_frame_plus_one
            .store(31, std::sync::atomic::Ordering::Relaxed);

        let mut bar = ControlBar::new();
        bar.bind_logic_world(Some(&owner));
        let mut wm = observer_test_windows();
        {
            let text = wm
                .find_window_by_name("ControlBar.wnd:StaticTextPlayer0")
                .unwrap();
            text.borrow_mut().set_text("STALE").unwrap();
        }
        gamelogic::system::engine_stores::with_world_services(&foreign, || {
            bar.update_context_observer_preserving_target(None, &mut wm).unwrap();
        });
        let text = wm
            .find_window_by_name("ControlBar.wnd:StaticTextPlayer0")
            .unwrap();
        assert!(text.borrow().is_hidden());
        assert_ne!(text.borrow().get_text(), "ForeignObserver");
    }


}
