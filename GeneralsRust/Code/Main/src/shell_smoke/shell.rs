//! Shell screen ownership + ControlBar.wnd residual honesty.

#![allow(unused_imports)]

use super::imports::*;

pub(super) struct ShellUiResiduals {
    pub screen_skirmish_ok: bool,
    pub control_bar_layout_ok: bool,
    pub control_bar_path_resolved: bool,
    pub control_bar_wnd_validated: bool,
    pub control_bar_window_loaded: bool,
    pub control_bar_window_count: usize,
    pub layout_report: String,
}

pub(super) fn evaluate_shell_ui(logic: &GameLogic) -> ShellUiResiduals {
    // Shell → InGame residual: production StartGame transitions Skirmish→Loading→GameHUD
    // and ensure_gameplay_layouts (ControlBar.wnd) on InGame enter.
    #[cfg(not(feature = "game_client"))]
    let _ = logic;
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
    // Attempt headless WindowManager load when game_client is enabled (ShowControlBar
    // residual). AssetsUnavailable remains honest when WindowZH is not checked out.
    // This is **not** windowed W3D retail — only layout script → window tree.
    #[cfg(feature = "game_client")]
    let layout_honesty = {
        let mut client = game_client::core::GameClient::new_with_input_authority(
            game_client::core::game_client::ClientInputAuthority::NativeHosted,
        )
        .expect("construct receiving shell smoke client");
        // Bind the same loose + BIG layout source as the host. Without this
        // binding WindowManager can only open extracted .wnd files.
        let files = logic
            .world_services
            .common()
            .application
            .file_system
            .clone();
        client.window_manager_owner().with_manager(|manager| {
            manager.bind_layout_source(move |path| {
                super::retail::read_asset(&files, path)?
                    .map(|bytes| String::from_utf8(bytes).map_err(|error| error.to_string()))
                    .transpose()
            });
        });
        client.with_window_event_effects(None, |effects| {
            crate::gameplay_layout::control_bar_layout_honesty_with_owner(true, effects)
        })
    };
    #[cfg(not(feature = "game_client"))]
    let layout_honesty = control_bar_layout_honesty(false);
    let layout_status = layout_honesty.status.clone();
    let layout_report = format_control_bar_honesty(&layout_honesty);
    let control_bar_path_resolved = layout_honesty.path_resolved;
    let control_bar_wnd_validated = layout_honesty.wnd_validated;
    let control_bar_window_loaded = layout_honesty.window_loaded;
    let control_bar_window_count = layout_honesty.window_count;
    let control_bar_layout_ok = match &layout_status {
        GameplayLayoutStatus::Ready { path, loaded } => {
            // Ready after structural validate. Prefer WindowManager load when assets
            // present (`loaded=true`); validated-only (`loaded=false`) is still ok.
            path.contains("ControlBar")
                && control_bar_wnd_validated
                && (*loaded == control_bar_window_loaded)
                && (!*loaded || control_bar_window_count > 0)
        }
        // Honest residual when WindowZH assets are not checked out.
        GameplayLayoutStatus::AssetsUnavailable { searched } => {
            !searched.is_empty() && layout_honesty.assets_unavailable && !control_bar_window_loaded
        }
        GameplayLayoutStatus::LoadFailed { .. } => false,
    };
    ui_mgr.transition_to_screen(Screen::GameHUD);
    let at_ingame = ui_mgr.current_screen() == Some(Screen::GameHUD)
        && !Screen::GameHUD.is_shell_owned_pregame();
    let paused = ui_mgr.handle_key_press(KeyCode::Escape)
        && ui_mgr.current_screen() == Some(Screen::PauseMenu);
    ui_mgr.handle_key_release(KeyCode::Escape);
    let resumed = ui_mgr.handle_key_press(KeyCode::Escape)
        && ui_mgr.current_screen() == Some(Screen::GameHUD);
    ui_mgr.handle_key_release(KeyCode::Escape);
    let screen_skirmish_ok = at_skirmish
        && paused
        && resumed
        && at_loading
        && at_ingame
        && Screen::MainMenu.is_shell_owned_pregame()
        && Screen::startup_entry_screen(true) == Screen::MainMenu;

    ShellUiResiduals {
        screen_skirmish_ok,
        control_bar_layout_ok,
        control_bar_path_resolved,
        control_bar_wnd_validated,
        control_bar_window_loaded,
        control_bar_window_count,
        layout_report,
    }
}
