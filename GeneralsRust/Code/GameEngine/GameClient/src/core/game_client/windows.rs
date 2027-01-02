//! Menus and dialogs the host asks about or closes.
use super::*;
use crate::gui::ui_effects::UiEffects;

/// C++ `GameLogic::closeWindows`.
pub fn close_receiving_game_windows(
    bar: &mut crate::gui::control_bar::ControlBar,
    effects: &mut UiEffects<'_>,
) {
    crate::gui::callbacks::diplomacy::hide_diplomacy(effects);
    effects.with_diplomacy(|owner| owner.update_briefing_text("", true));
    bar.hide_purchase_science();
    crate::gui::callbacks::quit_menu::hide_quit_menu(effects);
}

impl GameClient {
    /// The popup's generation and text, while one is shown.
    pub fn native_popup_message(&self) -> Option<(usize, &str)> {
        let popup = self.shell.menu_manager.popup_message()?;
        Some((popup.generation, popup.message.as_str()))
    }

    pub fn quit_menu_visible(&self) -> bool {
        self.shell.menu_manager.quit_menu_visible()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reset_keeps_a_popup_that_still_holds_the_game_paused() {
        crate::test_support::ensure_ambient_host();
        let mut client = GameClient::new().unwrap();
        let mut text = crate::game_text::GameText::default();
        client.with_ui_effects(None, |effects| {
            crate::gui::callbacks::in_game_popup_message::show_popup_message(
                &mut text, "Paused", true, false, 1, effects,
            );
        });
        assert!(client.reset().is_err());
        assert!(client.native_popup_message().is_some());
    }
}
