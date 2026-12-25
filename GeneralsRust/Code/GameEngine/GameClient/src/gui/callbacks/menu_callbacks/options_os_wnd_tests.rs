use super::*;

fn with_fixture(operation: impl FnOnce(&mut WindowEventEffects<'_>)) {
    // Mirror WindowEventEffects::with_standalone loans so Accept/apply paths
    // that touch ui/menu_world/script_display do not panic mid-drive.
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
    let mut messages = Vec::new();
    let mut ui = crate::core::subsystems::InGameUISubsystem::default();
    let mut ime = crate::gui::ime_manager::ImeManager::new();
    let mut main_menu = crate::gui::shell::main_menu::MainMenu::new();
    let mut menu_host = crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
    let mut script_display = crate::core::script_action_handler::ScriptDisplayReceiver::default();
    let mut effects = WindowEventEffects::new(&mut messages);
    effects.window_manager_owner = Some(&owner);
    effects.menus =
        Some(menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted));
    effects.ui = Some(&mut ui);
    effects.ime = Some(&mut ime);
    effects.main_menu = Some(&mut main_menu);
    effects.menu_host = Some(&mut menu_host);
    effects.menu_world = Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default());
    effects.script_display = Some(&mut script_display);
    operation(&mut effects);
}

fn install_named_button(name: &str, x: i32, y: i32, effects: &mut WindowEventEffects<'_>) {
    effects.with_manager(|manager, effects| {
        let button = manager
            .create_window(None, x, y, 80, 24, effects)
            .expect(name);
        button.borrow_mut().set_name(name);
        button.borrow_mut().hide(false, manager);
    });
}

