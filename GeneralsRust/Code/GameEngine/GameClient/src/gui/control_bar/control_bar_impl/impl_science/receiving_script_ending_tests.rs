use super::*;

#[test]
fn a_finished_match_can_close_the_promotion_screen_but_not_open_it() {
    crate::test_support::ensure_ambient_host();
    let mut bar = ControlBar::new();
    bar.toggle_purchase_science(true);
    assert!(!bar.get_science_state().is_visible);
    bar.toggle_purchase_science(false);
    assert!(bar.get_science_state().is_visible);
    bar.toggle_purchase_science(true);
    assert!(!bar.get_science_state().is_visible);
}
