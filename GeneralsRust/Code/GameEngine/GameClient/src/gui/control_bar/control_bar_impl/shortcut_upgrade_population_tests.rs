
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
