//! Observable ownership for ControlBar residual peels (multi-select, resizer,
//! under-construction, OCL timer).
//!
//! Each C++ ControlBar* residual kept UI state on the bar instance; Rust latches
//! are per-client so two peels never share process atomics or TLS.

use game_client_rust::gui::control_bar::{
    ControlBar, ControlBarResizerLatch, OclTimerLatch, ResidualControlBarResizerAction,
    ResidualOclTimerAction, ResidualUnderConstructionAction, UnderConstructionLatch,
    
    
    
    
    
    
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
