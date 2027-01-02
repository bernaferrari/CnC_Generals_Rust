//! Screen transitions of the fallback menus.

use crate::ui::{Screen, UIManager};

/// Walk the fallback menus from the main menu into a match and back out of pause.
pub(super) fn menu_navigation_works() -> bool {
    let mut ui_mgr = UIManager::new(1024, 768);
    // Drive the host menu at its original 1024x768 layout. A transition
    // injected directly at Skirmish would miss broken button hit testing.
    use crate::ui::{KeyCode, MouseButton, UIEvent};
    ui_mgr.resize(1024, 768);
    ui_mgr.transition_to_screen(Screen::MainMenu);
    let _ = ui_mgr.pop_event(); // screen-entry sound
    ui_mgr.handle_mouse_click(512, 304, MouseButton::Left); // New Game
    let click = matches!(ui_mgr.pop_event(), Some(UIEvent::PlayGuiClick));
    let skirmish = ui_mgr.handle_mouse_click(512, 404, MouseButton::Left);
    let processed = ui_mgr.update(1.0 / 30.0).is_ok();
    let at_skirmish = click
        && skirmish
        && processed
        && ui_mgr.current_screen() == Some(Screen::Skirmish)
        && Screen::Skirmish.is_shell_owned_pregame();
    ui_mgr.transition_to_screen(Screen::Loading);
    let at_loading = ui_mgr.current_screen() == Some(Screen::Loading)
        && !Screen::Loading.is_shell_owned_pregame();
    ui_mgr.transition_to_screen(Screen::GameHUD);
    let at_ingame = ui_mgr.current_screen() == Some(Screen::GameHUD)
        && !Screen::GameHUD.is_shell_owned_pregame();
    let paused = ui_mgr.handle_key_press(KeyCode::Escape)
        && ui_mgr.current_screen() == Some(Screen::PauseMenu);
    let resumed = ui_mgr.handle_key_press(KeyCode::Escape)
        && ui_mgr.current_screen() == Some(Screen::GameHUD);
    at_skirmish
        && paused
        && resumed
        && at_loading
        && at_ingame
        && Screen::MainMenu.is_shell_owned_pregame()
        && Screen::startup_entry_screen(true) == Screen::MainMenu
}
