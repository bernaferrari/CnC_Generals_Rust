use super::*;

#[test]
fn science_vec_restricted_until_host_or_crate_owns() {
    crate::test_support::ensure_ambient_host();
    // C++ ControlBarCommand.cpp:1219-1261
    let required_ids = [42];
    let required_names = vec!["SCIENCE_StealthFighter".to_string()];
    assert!(!command_button_science_vec_owned(
        |_| false,
        &[],
        &required_ids,
        &required_names
    ));
    assert!(command_button_science_vec_owned(
        |st| st == 42,
        &[],
        &required_ids,
        &required_names
    ));
    assert!(command_button_science_vec_owned(
        |_| false,
        &["SCIENCE_StealthFighter".to_string()],
        &required_ids,
        &required_names
    ));
}

#[test]
fn progress_bar_experience_uses_live_host_skill() {
    crate::test_support::ensure_ambient_host();
    // C++ ControlBar::updateContextPurchaseScience from live local skill.
    let mut bar = ControlBar::new();
    bar.sync_rank_progress_from_presentation(50, 1150, 2, 3);
    assert_eq!(bar.science_state.live_rank_progress_percent, Some(50));
    assert!((bar.science_state.experience_progress - 0.5).abs() < 0.001);
    assert_eq!(bar.science_state.available_points, 3);
    assert_eq!(bar.science_state.rank_level, 2);
    assert_eq!(bar.science_state.live_skill_points, Some(1150));
}

#[test]
fn promotions_come_from_the_receiving_players_ranks() {
    crate::test_support::ensure_ambient_host();
    let mut bar = ControlBar::new();
    bar.apply_receiving_purchase_sciences([
        vec![ScienceButtonState {
            command_name: "First".into(),
            science_type: SCIENCE_INVALID,
            is_hidden: false,
            is_enabled: true,
            is_purchased: false,
        }],
        vec![],
        vec![],
    ]);
    bar.sync_rank_progress_from_presentation(52, 10, 3, 2);
    bar.toggle_purchase_science(false);
    let science = bar.get_science_state();
    assert!(science.is_visible);
    assert_eq!(science.rank1_buttons[0].command_name, "First");
    assert_eq!(science.available_points, 2);
}
