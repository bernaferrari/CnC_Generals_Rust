//! ReplayControls.cpp callback bridge.
use crate::gui::{GameWindow, WindowMessage, WindowMsgData, WindowMsgHandled};
use game_engine::common::name_key_generator::NameKeyGenerator;
use gamelogic::helpers::TheGameLogic;

const PARENT_REPLAY_CONTROL: &str = "ReplayControl.wnd:ParentReplayControl";

/// The control outlives a world reset. Its original numeric name key can
/// belong to a different window in the newly admitted world's namespace.
fn replay_parent(
    manager: &crate::gui::window_manager::WindowManager,
) -> Option<std::rc::Rc<std::cell::RefCell<GameWindow>>> {
    manager.find_window_by_name(PARENT_REPLAY_CONTROL).or_else(|| {
        // Directly created, undecorated windows only have a numeric identity.
        let id = NameKeyGenerator::name_to_key(PARENT_REPLAY_CONTROL) as i32;
        manager
            .get_window_by_id(id)
            .filter(|window| window.borrow().get_name().is_empty())
    })
}

/// C++ InGameUI::createReplayControl — load ReplayControl.wnd if missing.
pub fn create_replay_control(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> bool {
    if replay_parent(receiving_manager).is_some() {
        return true;
    }
    match receiving_manager.create_windows_from_script("ReplayControl.wnd", effects) {
        Ok(_) => true,
        Err(error) => {
            log::debug!("ReplayControl.wnd unavailable: {error:?}");
            false
        }
    }
}

/// Recorder.cpp1552: lookup/hide only; InGameUI initialization creates the window.
pub fn apply_replay_control_visibility_owned(
    manager: &mut crate::gui::window_manager::WindowManager,
    hide: bool,
) {
    if let Some(window) = replay_parent(manager) {
        let _ = window.borrow_mut().hide(hide, manager);
        log::debug!("ReplayControl.wnd hidden={}", window.borrow().is_hidden());
    } else if !hide {
        log::debug!("ReplayControl.wnd parent missing during playback");
    }
}

/// Borrowed native replay controls; missing authored windows remain absent.
pub fn show_replay_controls_owned(
    manager: &mut crate::gui::window_manager::WindowManager,
    in_replay: bool,
) {
    apply_replay_control_visibility_owned(manager, !in_replay);
}

pub fn hide_replay_controls_owned(
    manager: &mut crate::gui::window_manager::WindowManager,
    _in_replay: bool,
) {
    apply_replay_control_visibility_owned(manager, true);
}

pub fn toggle_replay_controls_owned(
    manager: &mut crate::gui::window_manager::WindowManager,
    in_replay: bool,
) {
    if let Some(window) = replay_parent(manager) {
        let show = in_replay && window.borrow().is_hidden();
        let _ = window.borrow_mut().hide(!show, manager);
    }
}

/// Prefer a bound `ClientUiCallbackPort`, falling back to `TheGameLogic` when `None`.
pub fn show_replay_controls_with_port(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    let replay = session_port
        .map(|port| port.is_in_replay_game())
        .unwrap_or_else(TheGameLogic::is_in_replay_game);
    show_replay_controls_owned(receiving_manager, replay);
}

/// Prefer a bound `ClientUiCallbackPort`, falling back to `TheGameLogic` when `None`.
pub fn toggle_replay_controls_with_port(
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
    session_port: Option<&dyn generals_presentation::client_ports::ClientUiCallbackPort>,
) {
    let replay = session_port
        .map(|port| port.is_in_replay_game())
        .unwrap_or_else(TheGameLogic::is_in_replay_game);
    toggle_replay_controls_owned(receiving_manager, replay);
}

/// Standalone Core adapter reads its legacy mode only at this boundary.
pub fn show_replay_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    show_replay_controls_with_port(receiving_manager, None);
}

pub fn hide_replay_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    (|manager: &mut crate::gui::window_manager::WindowManager| {
        hide_replay_controls_owned(manager, false)
    })(receiving_manager);
}

pub fn toggle_replay_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    toggle_replay_controls_with_port(receiving_manager, None);
}

#[cfg(test)]
mod owned_tests {
    use super::*;
    use crate::gui::window_manager::WindowManager;

    #[test]
    fn missing_replay_control_is_not_created_by_visibility_callbacks() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let id = NameKeyGenerator::name_to_key(PARENT_REPLAY_CONTROL) as i32;
        show_replay_controls_owned(&mut manager, true);
        hide_replay_controls_owned(&mut manager, false);
        toggle_replay_controls_owned(&mut manager, true);
        assert!(manager.get_window_by_id(id).is_none());
    }
}
