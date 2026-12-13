// Exercises the actual populated shortcut path. Core Player/template/CommandSet
// metadata remains an explicit prerequisite; only the completed-upgrade reader
// is receiving-owned in this bounded migration.
#[test]
fn actual_shortcut_population_observes_each_receiving_upgrade_operation() {
    crate::test_support::ensure_ambient_host();
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    { // was owner.with_scope
        use game_engine::common::thing::receiving_module_content::{
            UpgradeTooltipObservation, UpgradeTooltipSource,
        };
        use gamelogic::player::PlayerArcExt;
        use std::sync::RwLock;
        const TEST: &str = "actual_shortcut_population_observes_each_receiving_upgrade_operation";
        const UPGRADE: &str = "Upgrade_ActualReceivingShortcut";
        const BUTTON: &str = "Command_ActualReceivingShortcut";
        const SET: &str = "ActualReceivingShortcutSet";
        if matches!(
            crate::test_process::run_bounded(module_path!(), TEST),
            crate::test_process::TestProcess::ParentVerified
        ) {
            return;
        }
        // The retained legacy metadata must really resolve this upgrade; otherwise
        // the original optional-template branch would skip NEED_UPGRADE entirely.
        let upgrade = gamelogic::upgrade::center::with_upgrade_center_mut(|center| {
            center.new_upgrade(UPGRADE.into())
        });
        {
            // The thread's test world catalog: its bridge is rebuilt below.
            let services = game_engine::common::common_services::common_services();
            let mut definitions = services.ini.control_bar.write();
            let button = definitions.new_command_button(BUTTON.to_owned());
            button.command = "STOP".to_owned();
            button.upgrade = UPGRADE.to_owned();
            button.options_bits = CommandOption::NeedUpgrade as u32;
        }
        game_engine::common::common_services::common_services()
            .ini
            .command_set
            .write()
            .new_command_set(SET.to_owned())
            .set_button_at_position(0, BUTTON.to_owned())
            .unwrap();
        gamelogic::control_bar::refresh_control_bar_bridge_for_world(&gamelogic::system::engine_stores::active_services(), None).unwrap();
        {
            let bridge = gamelogic::control_bar::control_bar_bridge_in(&gamelogic::system::engine_stores::active_services()).unwrap();
            let button = bridge.find_command_button_by_name(BUTTON).unwrap();
            assert!(button.get_upgrade_template().is_some());
            assert_ne!(
                button.get_options_bits() & CommandOption::NeedUpgrade as u32,
                0
            );
        }
        let mut template = gamelogic::player::PlayerTemplate::new("ShortcutMetadata".to_owned());
        template.special_power_shortcut_command_set = SET.to_owned();
        let mut local = gamelogic::player::Player::new(7);
        local.init(Arc::new(template));
        let local = Arc::new(RwLock::new(local));
        {
            let player_list = logic_player_list();
            let mut players = player_list.write().unwrap();
            *players = gamelogic::player::PlayerList::new();
            players.add_player(Arc::clone(&local));
            players.set_local_player_index(7);
        }
        assert!(!local.has_upgrade_complete(&upgrade));
        // Install the existing shortcut row inventory and actual named windows.
        // No WND asset/device is required to call the real population algorithm.
        fn bar(
            layout: &str,
            owner: &crate::gui::window_manager::WindowManagerOwner,
        ) -> ControlBar {
            let mut bar = ControlBar::new();
            // This test's instance catalog (the one the fixture wrote above).
            // This test's instance catalog and the bridge rebuilt from it above.
            bar.bind_logic_owner(
                Some(game_engine::common::ini::command_definitions::CommandDefinitions::from_common(
                    &game_engine::common::common_services::common_services(),
                )),
                gamelogic::control_bar::control_bar_bridge_in(&gamelogic::system::engine_stores::active_services()),
            );
            bar.special_power_shortcut_layout = layout.to_owned();
            bar.special_power_shortcut_count = 1;
            bar.special_power_shortcuts.push(SpecialPowerShortcutState {
                command_name: String::new(),
                availability: CommandAvailability::Hidden,
                multiplier_count: 1,
                is_hidden: true,
            });
            for name in [
                bar.leftover_shortcut_button_name(0),
                bar.leftover_shortcut_parent_name(0),
            ] {
                owner.with_manager(|manager| {
                    let window = manager.test_create_window(None, 0, 0, 32, 32).unwrap();
                    window.borrow_mut().set_name(&name);
                    window.borrow_mut().hide_without_manager_side_effects(true).unwrap();
                });
            }
            bar
        }
        fn assert_row(
            bar: &ControlBar,
            visible: bool,
            owner: &crate::gui::window_manager::WindowManagerOwner,
        ) {
            let row = &bar.special_power_shortcuts[0];
            assert_eq!(row.is_hidden, !visible);
            assert_eq!(row.command_name, if visible { BUTTON } else { "" });
            for name in [
                bar.leftover_shortcut_button_name(0),
                bar.leftover_shortcut_parent_name(0),
            ] {
                let window = owner
                    .with_manager(|wm| leftover_find_window(&name, wm))
                    .expect("real installed shortcut window");
                assert_eq!(window.borrow().is_hidden(), !visible, "{name}");
            }
        }
        let observation =
            |completed: bool, present: bool, object_completed: bool| UpgradeTooltipObservation {
                command: None,
                template: present.then(|| Arc::clone(&upgrade)),
                completed,
                object_completed,
                object_affected: Some(false),
            };
        let completed = |command: &str, name: &str| {
            assert!(command.is_empty());
            assert_eq!(name, UPGRADE);
            observation(true, true, false)
        };
        let peer_incomplete = |_: &str, _: &str| observation(false, true, true);
        let missing = |_: &str, _: &str| observation(true, false, true);
        let mut owner_bar = bar("ReceivingOwner.wnd", &owner);
        let mut peer = bar("ReceivingPeer.wnd", &owner);
        let forbidden = |_: &str, _: &str| -> UpgradeTooltipObservation {
            panic!("ending shortcut reveal must stop before definition observation");
        };
        owner.with_manager(|wm| {
            crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
                owner_bar.show_special_power_shortcut_receiving(
                    UpgradeTooltipSource::Receiving(&forbidden),
                    true,
                    wm,
                    effects,
                );
            });
        });
        assert_row(&owner_bar, false, &owner);
        assert_row(&peer, false, &owner);
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
                &completed,
            ), wm).unwrap();
        });
        assert_row(&owner_bar, true, &owner); // Core is incomplete: no Core fallback can supply this row.
        owner.with_manager(|wm| {
            peer.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
            &peer_incomplete,
        ), wm).unwrap();
        });
        assert_row(&peer, false, &owner); // Object completion is intentionally irrelevant to this Player gate.
        assert_row(&owner_bar, true, &owner); // Another bar cannot rewrite this installed row/window.
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
                &missing,
            ), wm).unwrap();
        });
        assert_row(&owner_bar, false, &owner); // An old populated row is removed at this operation.
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
                &completed,
            ), wm).unwrap();
        });
        assert_row(&owner_bar, true, &owner);
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Standalone, wm).unwrap();
        });
        assert_row(&owner_bar, false, &owner);
        local.add_upgrade(&upgrade, generals_game_domain::primitives::UpgradeStatus::Complete, None);
        assert!(local.has_upgrade_complete(&upgrade));
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Standalone, wm).unwrap();
        });
        assert_row(&owner_bar, true, &owner); // Explicit standalone still uses its real Core Player.
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
                &missing,
            ), wm).unwrap();
        });
        assert_row(&owner_bar, false, &owner); // Receiving Missing must reject even this completed Core sentinel.
        owner.with_manager(|wm| {
            peer.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
            &peer_incomplete,
        ), wm).unwrap();
        });
        assert_row(&peer, false, &owner);
        owner.with_manager(|wm| {
            owner_bar.populate_special_power_shortcut_with_upgrade_source(UpgradeTooltipSource::Receiving(
                &completed,
            ), wm).unwrap();
        });
        assert_row(&owner_bar, true, &owner);
    }
}

#[test]
fn receiving_shortcut_retains_inverse_clock_across_repaints_and_clears_reused_slot() {
    use crate::gui::gadgets::button::{ClockMode, PushButton};
    use crate::gui::game_window::{WindowStatus, WindowWidget};
    use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;

    crate::test_support::ensure_ambient_host();
    let mut actions = ReceivingActionDefinitions::default();
    let command = actions.buttons.new_command_button("Scan".into());
    command.command = "SPECIAL_POWER_FROM_SHORTCUT".into();
    let mut bar = ControlBar::new();
    bar.receiving_upgrade_actions = Some(Arc::new(actions));
    bar.special_power_shortcut_layout = "Owned.wnd".into();
    bar.special_power_shortcuts.push(SpecialPowerShortcutState {
        command_name: String::new(),
        availability: CommandAvailability::Hidden,
        multiplier_count: 1,
        is_hidden: true,
    });
    let mut frame = ReceivingShortcutSnapshot {
        player_active: true,
        entries: vec![ReceivingShortcutEntry {
            command_name: "Scan".into(),
            availability: CommandAvailability::NotReady,
            ready_count: 1,
            ranked_purchase_command: None,
            selects_objects: false,
            source_object_id: Some(12),
            inverse_clock_percent: Some(50),
        }],
        ..Default::default()
    };
    let mut manager = crate::gui::window_manager::WindowManager::new();
    let window = manager.test_create_window(None, 0, 0, 32, 32).unwrap();
    let id = window.borrow().get_id() as u32;
    window.borrow_mut().set_name(&bar.leftover_shortcut_button_name(0));
    window.borrow_mut().set_widget(WindowWidget::PushButton(PushButton::new(id, 0, 0, 32, 32)));
    let take_clock = || {
        let win = window.borrow();
        let Some(WindowWidget::PushButton(button)) = win.widget() else { panic!("shortcut") };
        button.consume_clock_request()
    };
    for _ in 0..2 {
        bar.populate_receiving_shortcuts(&frame, &mut manager);
        assert!(window.borrow().get_status().contains(WindowStatus::NOT_READY));
        assert!(!window.borrow().is_enabled());
        // Four repaints per client update at 120 Hz.
        for _ in 0..4 {
            assert_eq!(take_clock(), Some((ClockMode::Inverse, 50, bar.build_up_clock_color)));
        }
    }
    // Skip a repaint, then change which object owns the shortcut.
    bar.populate_receiving_shortcuts(&frame, &mut manager);
    frame.entries[0].source_object_id = Some(31);
    frame.entries[0].availability = CommandAvailability::Available;
    frame.entries[0].inverse_clock_percent = None;
    bar.populate_receiving_shortcuts(&frame, &mut manager);
    assert!(window.borrow().is_enabled());
    assert!(!window.borrow().get_status().contains(WindowStatus::NOT_READY));
    assert_eq!(take_clock(), None);

    frame.entries[0].availability = CommandAvailability::NotReady;
    frame.entries[0].inverse_clock_percent = Some(10);
    bar.populate_receiving_shortcuts(&frame, &mut manager);
    frame.entries.clear();
    bar.populate_receiving_shortcuts(&frame, &mut manager);
    assert!(window.borrow().is_hidden());
    assert_eq!(take_clock(), None);
}
