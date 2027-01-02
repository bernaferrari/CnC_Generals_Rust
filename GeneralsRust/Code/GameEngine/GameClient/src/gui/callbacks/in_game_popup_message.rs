//! The script popup on screen for one client (InGamePopupMessage.cpp).

use crate::gui::ui_effects::UiEffects;
use crate::helpers::PopupMessageData;

/// C++ clears the previous popup before it creates the next one.
pub fn show_popup_message(
    text: &mut crate::game_text::GameText,
    identifier: &str,
    pause: bool,
    pause_music: bool,
    generation: usize,
    effects: &mut UiEffects<'_>,
) {
    let message = text.fetch_owned(identifier);
    effects.with_diplomacy(|owner| owner.update_briefing_text(identifier, false));
    *effects.popup_mut() = Some(PopupMessageData {
        message,
        pause,
        pause_music,
        generation,
    });
}

/// Remove this client's popup and return it, so the caller can resume its world.
pub fn clear_popup_message(effects: &mut UiEffects<'_>) -> Option<PopupMessageData> {
    effects.popup_mut().take()
}
