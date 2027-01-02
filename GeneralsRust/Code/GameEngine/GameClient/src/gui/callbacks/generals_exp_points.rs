//! GeneralsExpPoints.cpp callback port.

use crate::gui::control_bar::publish_host_cancel_structure_placement;
use crate::gui::{
    GameWindow, WindowMessage, WindowMsgData, WindowMsgHandled, write_input_focus_response,
};
use crate::helpers::TheControlBar;
use game_engine::common::name_key_generator::NameKeyGenerator;

const KEY_ESC: usize = 0x1B;

pub fn generals_exp_points_input(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    _data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match msg {
        WindowMessage::MouseEntering => {
            if !publish_host_cancel_structure_placement(
                effects.input_provenance(),
                effects.ui_mut(),
            ) {
                effects.ui_mut().place_build_available(None, None);
            }
        }
        WindowMessage::Char if data1 == KEY_ESC => {
            TheControlBar::hide_purchase_science(effects.ui_mut());
        }
        _ => {}
    }

    WindowMsgHandled::Handled
}

pub fn generals_exp_points_system(
    _window: &GameWindow,
    msg: WindowMessage,
    data1: WindowMsgData,
    data2: WindowMsgData,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> WindowMsgHandled {
    match msg {
        WindowMessage::InputFocus => write_input_focus_response(data1, data2, false),
        WindowMessage::GadgetSelected => {
            let control_id = data1 as u32;
            let button_exit_id = NameKeyGenerator::name_to_key("GeneralsExpPoints.wnd:ButtonExit");

            if control_id == button_exit_id {
                TheControlBar::hide_purchase_science(effects.ui_mut());
            } else {
                // The registered owner-aware callback queues this click on its receiving ControlBar.
            }

            WindowMsgHandled::Handled
        }
        _ => WindowMsgHandled::Ignored,
    }
}

/// Residual: last GeneralsExpPoints action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualGeneralsExpAction {
    None = 0,
    Bind = 1,
    Exit = 2,
    ScienceClick = 3,
    Esc = 4,
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct GeneralsExpResidualState {
    action: u8,
    visible: bool,
}

#[cfg(test)]
mod tests {
    use crate::test_support::with_receiving_ui;

    use super::*;
use crate::gui::game_window::WindowEventEffects;

    #[test]
    fn mouse_entering_keeps_legacy_placement_cancel_when_bridge_is_disabled() {
        crate::test_support::ensure_ambient_host();
        with_receiving_ui(|ui| {
        let mut transport_ui = crate::core::subsystems::InGameUISubsystem::default();
        let _guard = crate::gui::control_bar::acquire_host_control_bar_bridge_test_guard();
        ui.place_build_available(Some("TestStructure".to_string()), Some(77));
        assert_eq!(
            ui.get_pending_place_template().as_deref(),
            Some("TestStructure")
        );

        let mut window = GameWindow::new();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.ui = Some(ui);
        assert_eq!(
            generals_exp_points_input(&mut window, WindowMessage::MouseEntering, 0, 0, &mut effects),
            WindowMsgHandled::Handled
        );
        assert!(
            effects.ui.as_ref().unwrap().get_pending_place_template().is_none(),
            "standalone GameClient must retain C++ placement cancellation"
        );
        assert_eq!(effects.ui.as_ref().unwrap().get_pending_place_source_object_id(), 0);
        assert!(
            crate::gui::control_bar::take_host_control_bar_requests(&mut transport_ui).is_empty()
        );
        });
    }

    #[test]
    fn mouse_entering_publishes_host_placement_cancel_when_bridge_is_enabled() {
        crate::test_support::ensure_ambient_host();
        let mut transport_ui = crate::core::subsystems::InGameUISubsystem::default();
        let _guard = crate::gui::control_bar::acquire_host_control_bar_bridge_test_guard();
        transport_ui.admit_native_control_bar_transport();

        let mut window = GameWindow::new();
        let mut messages = Vec::new();
        let mut effects = WindowEventEffects::new(&mut messages);
        effects.ui = Some(&mut transport_ui);
        assert_eq!(
            generals_exp_points_input(&mut window, WindowMessage::MouseEntering, 0, 0, &mut effects),
            WindowMsgHandled::Handled
        );
        effects.ui = None;
        assert!(matches!(
            crate::gui::control_bar::take_host_control_bar_requests(&mut transport_ui).as_slice(),
            [crate::gui::control_bar::HostControlBarRequest::CancelStructurePlacement]
        ));
    }
}

#[cfg(test)]
mod residual_owner_tests {
    use super::*;

}
