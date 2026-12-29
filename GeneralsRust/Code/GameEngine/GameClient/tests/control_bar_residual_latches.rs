//! Observable ownership for ControlBar residual peels (multi-select, resizer,
//! under-construction, OCL timer).
//!
//! Each C++ ControlBar* residual kept UI state on the bar instance; Rust latches
//! are per-client so two peels never share process atomics or TLS.

use game_client_rust::gui::control_bar::{
    ControlBar, ControlBarResizerLatch, OclTimerLatch, ResidualControlBarResizerAction,
    ResidualOclTimerAction, ResidualUnderConstructionAction, UnderConstructionLatch,
    residual_control_bar_resizer_base_resolution, residual_control_bar_resizer_last_action,
    residual_control_bar_resizer_window_count, residual_ocl_timer_last_action,
    residual_ocl_timer_seconds, residual_under_construction_cancel_visible,
    residual_under_construction_last_action, residual_under_construction_percent,
    simulate_control_bar_resizer_prepare_default, simulate_ocl_timer_prepare_display,
    simulate_under_construction_complete, simulate_under_construction_prepare_cycle,
};

#[test]
fn multi_selection_uses_each_bars_own_catalog_and_override() {
    use game_engine::common::system::upgrade::UpgradeCenter;
    use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
    use generals_game_domain::command_options::SpecialPowerCommandOption as Options;
    use generals_sim::command::ControlBarOverrides;

    let mut actions = ReceivingActionDefinitions::default();
    for (name, operation) in [("Advance", "ATTACK_MOVE"), ("Hold", "STOP")] {
        let button = actions.buttons.new_command_button(name.into());
        button.command = operation.into();
        button.options_bits = Options::OK_FOR_MULTI_SELECT.bits();
    }
    for name in ["Infantry", "Vehicle"] {
        let set = actions.sets.new_command_set(name.into());
        set.set_button_at_position(13, "Hold".into()).unwrap();
    }
    let actions = std::sync::Arc::new(actions);
    let mut a = ControlBar::new();
    let mut b = ControlBar::new();
    let mut overrides = ControlBarOverrides::default();
    overrides.set_button("Vehicle", 0, Some("Advance"));
    overrides.set_button("Vehicle", 13, None);
    a.apply_presentation_command_overrides(&overrides);
    for bar in [&mut a, &mut b] {
        bar.set_receiving_upgrade_definitions(&UpgradeCenter::new(), Some(actions.clone()));
        bar.sync_multi_select_command_sets_from_presentation(&[
            "Infantry".into(),
            "Vehicle".into(),
        ]);
    }
    let first = &a.get_context().available_commands;
    let second = &b.get_context().available_commands;
    assert_eq!(first[0].command_name, "Advance");
    assert!(first[13].button_hidden);
    assert!(second[0].button_hidden);
    assert_eq!(second[13].command_name, "Hold");
}

#[test]
fn control_bar_resizer_latch_is_instance_owned() {
    let mut a = ControlBarResizerLatch::default();
    let b = ControlBarResizerLatch::default();
    assert!(simulate_control_bar_resizer_prepare_default(&mut a));
    assert_eq!(residual_control_bar_resizer_window_count(&a), 1);
    assert_eq!(residual_control_bar_resizer_base_resolution(&a), (800, 600));
    assert_eq!(
        residual_control_bar_resizer_last_action(&a),
        ResidualControlBarResizerAction::Prepare
    );
    assert_eq!(residual_control_bar_resizer_window_count(&b), 0);
    assert_eq!(
        residual_control_bar_resizer_last_action(&b),
        ResidualControlBarResizerAction::None
    );
}

#[test]
fn under_construction_latch_is_instance_owned() {
    let mut a = UnderConstructionLatch::default();
    let b = UnderConstructionLatch::default();
    assert!(simulate_under_construction_prepare_cycle(
        &mut a,
        "Strategy Center",
        40,
        55
    ));
    assert_eq!(residual_under_construction_percent(&a), 55);
    assert!(residual_under_construction_cancel_visible(&a));
    assert_eq!(residual_under_construction_percent(&b), -1);
    assert!(simulate_under_construction_complete(&mut a));
    assert_eq!(
        residual_under_construction_last_action(&a),
        ResidualUnderConstructionAction::Complete
    );
    assert!(!residual_under_construction_cancel_visible(&a));
    assert_eq!(
        residual_under_construction_last_action(&b),
        ResidualUnderConstructionAction::None
    );
}

#[test]
fn ocl_timer_latch_is_instance_owned() {
    let mut a = OclTimerLatch::default();
    let b = OclTimerLatch::default();
    let prepared = simulate_ocl_timer_prepare_display(&mut a, 450, 900);
    assert!(prepared.is_some());
    assert_eq!(residual_ocl_timer_seconds(&a), 15);
    assert_eq!(
        residual_ocl_timer_last_action(&a),
        ResidualOclTimerAction::Prepare
    );
    assert_eq!(residual_ocl_timer_seconds(&b), 0);
    assert_eq!(
        residual_ocl_timer_last_action(&b),
        ResidualOclTimerAction::None
    );
}
