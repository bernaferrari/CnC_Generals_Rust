use super::*;
use crate::gui::callbacks::menu_callbacks::MenuManager;
use crate::gui::window_manager::WindowLayout;

#[test]
fn native_facts_are_required_and_never_fall_back_to_a_core_roster() {
    crate::test_support::ensure_ambient_host();
    let mut owner = MenuManager::new();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.menus = Some(owner.receiving_menus(ClientInputAuthority::NativeHosted));
    assert!(chat_world(&mut effects).is_err());
    assert!(should_block_chat(&effects).is_err());
    effects.with_ingame_ui(|owner| assert!(matches!(owner.chat.ui.phase, ChatLayoutPhase::Absent)));
}
