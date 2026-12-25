use super::*;
use crate::gui::callbacks::menu_callbacks::MenuManager;

#[test]
fn native_missing_facts_does_not_discover_an_unrelated_core_world() {
    crate::test_support::ensure_ambient_host();
    let mut menus = MenuManager::new();
    let mut messages = Vec::new();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.menus = Some(menus.receiving_menus(ClientInputAuthority::NativeHosted));
    assert!(world(&mut effects).is_err());
}

