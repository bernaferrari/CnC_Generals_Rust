//! Pause menu state and the exit and surrender commands (QuitMenu.cpp).

use crate::gui::get_lan_setup;
use crate::gui::ui_effects::UiEffects;
use crate::message_stream::{GameMessage, GameMessageType};
use generals_game_domain::primitives::{GAME_INTERNET, GAME_LAN};

#[derive(Default)]
pub struct QuitMenuState {
    visible: bool,
}

impl QuitMenuState {
    pub(crate) fn is_visible(&self) -> bool {
        self.visible
    }
}

fn set_visible(visible: bool, effects: &mut UiEffects<'_>) {
    effects.with_quit_menu(|state| state.visible = visible);
    if effects.has_ui() {
        effects.ui_mut().set_quit_menu_visible(visible);
    }
}

pub fn hide_quit_menu(effects: &mut UiEffects<'_>) {
    set_visible(false, effects);
}

/// C++ `ToggleQuitMenu()`. Returns false when a script is ending the game,
/// because C++ discards the command then.
pub fn toggle_quit_menu(game_ending: bool, effects: &mut UiEffects<'_>) -> bool {
    if game_ending {
        return false;
    }
    let visible = !effects.with_quit_menu(|state| state.visible);
    if visible {
        let ui = effects.ui_mut();
        ui.set_mouse_cursor(crate::gui::MouseCursor::Arrow);
        ui.promotion_screen_request =
            Some(crate::gui::control_bar::PromotionScreenRequest::Hide);
        super::diplomacy::hide_diplomacy(effects);
    }
    set_visible(visible, effects);
    true
}

/// C++ `exitQuitMenu()`.
pub fn confirm_exit(effects: &mut UiEffects<'_>) {
    if !effects.with_quit_menu(|state| state.visible) {
        return;
    }
    hide_quit_menu(effects);
    let sandbox = || {
        let setup = get_lan_setup(effects.ui_owner);
        let setup = setup.lock().unwrap_or_else(|error| error.into_inner());
        setup.game_info().is_sandbox()
    };
    let surrenders = match effects.menu_world.map(|world| world.game_mode) {
        Some(GAME_LAN) => !sandbox(),
        Some(GAME_INTERNET) => true,
        _ => false,
    };
    if surrenders {
        push_self_destruct(effects);
    }
    effects
        .emitted_messages
        .push(GameMessage::new(GameMessageType::ClearGameData));
    effects.ui_mut().set_client_quiet(true);
}

/// C++ `surrenderQuitMenu()`.
pub fn confirm_surrender(effects: &mut UiEffects<'_>) {
    if !effects.with_quit_menu(|state| state.visible) {
        return;
    }
    hide_quit_menu(effects);
    push_self_destruct(effects);
    effects.ui_mut().set_client_quiet(true);
}

fn push_self_destruct(effects: &mut UiEffects<'_>) {
    let player = effects.ui.as_ref().map_or(0, |ui| ui.local_player_id()) as u32;
    effects
        .emitted_messages
        .push(GameMessage::new(GameMessageType::SelfDestruct(player)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_surrenders_a_network_match_before_clearing_it() {
        crate::test_support::ensure_ambient_host();
        for (mode, surrenders) in [(GAME_INTERNET, true), (0, false)] {
            UiEffects::with_standalone(|effects| {
                effects.menu_world.as_mut().unwrap().game_mode = mode;
                confirm_exit(effects);
                assert!(effects.emitted_messages.is_empty(), "hidden menu must do nothing");
                assert!(!toggle_quit_menu(true, effects));
                assert!(toggle_quit_menu(false, effects));
                assert!(effects.ui().is_quit_menu_visible());
                confirm_exit(effects);
                assert!(!effects.ui().is_quit_menu_visible());
                let sent: Vec<_> = effects.emitted_messages.iter().map(|m| m.get_type()).collect();
                assert_eq!(sent.len(), 1 + usize::from(surrenders));
                assert_eq!(matches!(sent[0], GameMessageType::SelfDestruct(_)), surrenders);
                assert!(matches!(sent.last(), Some(GameMessageType::ClearGameData)));
            });
        }
    }
}
