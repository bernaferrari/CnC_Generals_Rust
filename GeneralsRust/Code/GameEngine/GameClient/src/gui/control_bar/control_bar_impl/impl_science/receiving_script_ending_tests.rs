use super::*;
#[test]
fn receiving_science_toggle_preserves_hide_and_rejects_only_ending_show() {
    crate::test_support::ensure_ambient_host();
    let mut wm = crate::gui::window_manager::WindowManager::new();
    let mut owner = ControlBar::new();
    let mut peer = ControlBar::new();
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.toggle_purchase_science_receiving(true, &mut wm, effects);
    });
    assert!(!owner.get_science_state().is_visible);
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        peer.toggle_purchase_science_receiving(false, &mut wm, effects);
    });
    assert!(peer.get_science_state().is_visible);
    // Source toggle still hides a visible screen during end-game: only
    // showPurchaseScience has the isGameEnding guard.
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        peer.toggle_purchase_science_receiving(true, &mut wm, effects);
    });
    assert!(!peer.get_science_state().is_visible);
    crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        owner.toggle_purchase_science_receiving(false, &mut wm, effects);
    });
    assert!(owner.get_science_state().is_visible);
    assert!(!peer.get_science_state().is_visible);
    owner.hide_purchase_science(&mut wm);
}
