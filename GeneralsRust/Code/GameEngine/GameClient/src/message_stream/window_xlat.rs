//! Mouse-lock rule for window input.

use crate::gui::game_window::WindowMessage;

fn is_legacy_left_window_message(msg: WindowMessage) -> bool {
    matches!(msg, WindowMessage::LeftDown | WindowMessage::LeftUp)
}

/// C++ `WindowTranslator::translateGameMessage` (WindowXlat.cpp:147-167):
/// while `TheTacticalView->isMouseLocked()`, keep the stream message (skip
/// `winProcessMouseEvent`) unless `TheInGameUI->isScrolling()` and the event
/// is LMB down/up so ControlBar clicks still land during keyboard/RMB scroll.
pub fn should_skip_os_window_manager_while_mouse_locked(
    msg: WindowMessage,
    scrolling: bool,
) -> bool {
    if scrolling {
        !is_legacy_left_window_message(msg)
    } else {
        true
    }
}
