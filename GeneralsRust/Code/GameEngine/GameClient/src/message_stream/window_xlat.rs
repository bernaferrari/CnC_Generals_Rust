//! Mouse-lock rule for window input.

/// C++ `WindowTranslator::translateGameMessage` (WindowXlat.cpp:147-167):
/// while `TheTacticalView->isMouseLocked()`, keep the stream message (skip
/// `winProcessMouseEvent`) unless `TheInGameUI->isScrolling()` and the event
/// is LMB down/up so ControlBar clicks still land during keyboard/RMB scroll.
pub fn should_skip_os_window_manager_while_mouse_locked(
    left_button: bool,
    scrolling: bool,
) -> bool {
    if scrolling {
        !left_button
    } else {
        true
    }
}
