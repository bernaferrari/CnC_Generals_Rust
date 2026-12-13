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

/// C++ RecorderClass::initControls — `winHide(getMode() != PLAYBACK)`.
pub fn apply_replay_control_visibility(
    hide: bool,
    receiving_manager: &mut crate::gui::window_manager::WindowManager,
) {
    apply_replay_control_visibility_owned(receiving_manager, hide);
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

/// Standalone Core adapter reads its legacy mode only at this boundary.
pub fn show_replay_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    let replay = TheGameLogic::is_in_replay_game();
    (|manager: &mut crate::gui::window_manager::WindowManager| {
        show_replay_controls_owned(manager, replay)
    })(receiving_manager);
}

pub fn hide_replay_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    (|manager: &mut crate::gui::window_manager::WindowManager| {
        hide_replay_controls_owned(manager, false)
    })(receiving_manager);
}

pub fn toggle_replay_controls(receiving_manager: &mut crate::gui::window_manager::WindowManager) {
    let replay = TheGameLogic::is_in_replay_game();
    (|manager: &mut crate::gui::window_manager::WindowManager| {
        toggle_replay_controls_owned(manager, replay)
    })(receiving_manager);
}

pub fn replay_control_input(
    _window: &GameWindow,
    _msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
) -> WindowMsgHandled {
    // ReplayControls.cpp: the authored input callback has no mutable state.
    WindowMsgHandled::Ignored
}

pub fn replay_control_system(
    _window: &GameWindow,
    msg: WindowMessage,
    _data1: WindowMsgData,
    _data2: WindowMsgData,
) -> WindowMsgHandled {
    match msg {
        WindowMessage::GadgetSelected => WindowMsgHandled::Handled,
        _ => WindowMsgHandled::Ignored,
    }
}

#[cfg(test)]
mod owned_tests {
    use super::*;
    use crate::gui::window_manager::WindowManager;

    #[test]
    fn replay_visibility_uses_receiving_manager_and_explicit_mode() {
        crate::test_support::ensure_ambient_host();
        let mut owner = WindowManager::new();
        let mut peer = WindowManager::new();
        let id = NameKeyGenerator::name_to_key(PARENT_REPLAY_CONTROL) as i32;
        let parent = owner
            .test_create_window_with_id(None, 0, 0, 100, 40, id)
            .unwrap();
        let peer_parent = peer.test_create_window_with_id(None, 0, 0, 100, 40, id).unwrap();
        let _ = parent.borrow_mut().hide_without_manager_side_effects(true);
        let _ = peer_parent.borrow_mut().hide_without_manager_side_effects(true);
        show_replay_controls_owned(&mut owner, true);
        assert!(!parent.borrow().is_hidden());
        assert!(peer_parent.borrow().is_hidden());
        toggle_replay_controls_owned(&mut owner, true);
        assert!(parent.borrow().is_hidden());
        toggle_replay_controls_owned(&mut owner, true);
        assert!(!parent.borrow().is_hidden());
        hide_replay_controls_owned(&mut owner, true);
        assert!(parent.borrow().is_hidden());
        show_replay_controls_owned(&mut owner, false);
        assert!(parent.borrow().is_hidden());
        toggle_replay_controls_owned(&mut owner, false);
        assert!(parent.borrow().is_hidden());
        show_replay_controls_owned(&mut peer, true);
        assert!(!peer_parent.borrow().is_hidden());
        assert!(parent.borrow().is_hidden());
        hide_replay_controls_owned(&mut peer, false);
        assert!(peer_parent.borrow().is_hidden());
    }

    #[test]
    fn replay_visibility_preserves_the_authored_parent_across_name_key_changes() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let current_id = NameKeyGenerator::name_to_key(PARENT_REPLAY_CONTROL) as i32;
        let other = manager
            .test_create_window_with_id(None, 0, 0, 100, 40, current_id)
            .unwrap();
        other.borrow_mut().set_name("ControlBar.wnd:ParentControlBar");
        hide_replay_controls_owned(&mut manager, false);
        assert!(!other.borrow().is_hidden());

        let replay = manager
            .test_create_window_with_id(None, 0, 0, 100, 40, current_id + 1)
            .unwrap();
        replay.borrow_mut().set_name(PARENT_REPLAY_CONTROL);
        apply_replay_control_visibility_owned(&mut manager, true);
        assert!(replay.borrow().is_hidden());
        assert!(!other.borrow().is_hidden());
        show_replay_controls_owned(&mut manager, true);
        assert!(!replay.borrow().is_hidden());
        toggle_replay_controls_owned(&mut manager, true);
        assert!(replay.borrow().is_hidden());
        assert!(!other.borrow().is_hidden());
    }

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
    #[test]
    fn authored_replay_callbacks_are_stateless_on_receiving_windows() {
        crate::test_support::ensure_ambient_host();
        let mut manager = WindowManager::new();
        let window = manager
            .test_create_window_with_id(None, 0, 0, 100, 40, 91)
            .unwrap();
        let mut window = window.borrow_mut();
        assert_eq!(
            replay_control_input(&mut window, WindowMessage::GadgetSelected, 0, 0),
            WindowMsgHandled::Ignored
        );
        assert_eq!(
            replay_control_system(&mut window, WindowMessage::GadgetSelected, 0, 0),
            WindowMsgHandled::Handled
        );
        assert_eq!(
            replay_control_system(&mut window, WindowMessage::Destroy, 0, 0),
            WindowMsgHandled::Ignored
        );
        assert_eq!(
            replay_control_input(&mut window, WindowMessage::Destroy, 0, 0),
            WindowMsgHandled::Ignored
        );
    }
}
