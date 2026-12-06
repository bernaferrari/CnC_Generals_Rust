//! GeneralsExpPoints.cpp callback port.

use crate::gui::control_bar::publish_host_cancel_structure_placement;
use crate::gui::{
    GameWindow, WindowMessage, WindowMsgData, WindowMsgHandled, write_input_focus_response,
};
use crate::helpers::TheControlBar;
use game_engine::common::name_key_generator::NameKeyGenerator;

const KEY_ESC: usize = 0x1B;
const GGM_LEFT_DRAG: u32 = 16384;
const GBM_SELECTED: u32 = GGM_LEFT_DRAG + 8;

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
thread_local! {
    static TEST_GENEXP_RESIDUAL: std::cell::Cell<GeneralsExpResidualState> =
        std::cell::Cell::new(GeneralsExpResidualState { action: 0, visible: false });
}

fn with_genexp_residual_mut<R>(
    owner: Option<&crate::gui::window_manager::WindowManagerOwner>,
    f: impl FnOnce(&mut GeneralsExpResidualState) -> R,
) -> R {
    let mut f = Some(f);
    if let Some(owner) = owner {
        return owner.with_generals_exp_residual_mut(|state| f.take().expect("genexp")(state));
    }
    #[cfg(test)]
    {
        return TEST_GENEXP_RESIDUAL.with(|slot| {
            let mut state = slot.get();
            let out = f.take().expect("genexp")(&mut state);
            slot.set(state);
            out
        });
    }
    #[cfg(not(test))]
    {
        f.take().expect("genexp")(&mut GeneralsExpResidualState::default())
    }
}

fn residual_genexp_action_store(state: &mut GeneralsExpResidualState, action: ResidualGeneralsExpAction) {
    state.action = action as u8;
}

/// Residual: last GeneralsExp residual action.
pub fn residual_generals_exp_last_action(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> ResidualGeneralsExpAction {
    with_genexp_residual_mut(Some(owner), |state| match state.action {
        1 => ResidualGeneralsExpAction::Bind,
        2 => ResidualGeneralsExpAction::Exit,
        3 => ResidualGeneralsExpAction::ScienceClick,
        4 => ResidualGeneralsExpAction::Esc,
        _ => ResidualGeneralsExpAction::None,
    })
}

/// Residual: GeneralsExp / purchase-science visibility latch.
pub fn residual_generals_exp_is_visible(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> bool {
    with_genexp_residual_mut(Some(owner), |state| state.visible)
}

/// Residual: bind GeneralsExpPoints control IDs (no layout load).
pub fn simulate_generals_exp_bind_controls(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> bool {
    let _ = NameKeyGenerator::name_to_key("GeneralsExpPoints.wnd:ButtonExit");
    with_genexp_residual_mut(Some(owner), |state| {
        residual_genexp_action_store(state, ResidualGeneralsExpAction::Bind);
    });
    true
}

/// Residual: show purchase-science residual without ControlBar layout create.
pub fn simulate_generals_exp_show(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> bool {
    let _ = simulate_generals_exp_bind_controls(owner);
    with_genexp_residual_mut(Some(owner), |state| {
        state.visible = true;
    });
    residual_generals_exp_is_visible(owner)
}

/// Residual: fire ButtonExit without hide_purchase_science side effects.
pub fn simulate_generals_exp_exit_button_gadget_selected(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> bool {
    let _ = simulate_generals_exp_bind_controls(owner);
    with_genexp_residual_mut(Some(owner), |state| {
        state.visible = false;
        residual_genexp_action_store(state, ResidualGeneralsExpAction::Exit);
    });
    !residual_generals_exp_is_visible(owner)
}

/// Residual: ESC hide residual (same exit path).
pub fn simulate_generals_exp_esc(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> bool {
    with_genexp_residual_mut(Some(owner), |state| {
        state.visible = false;
        residual_genexp_action_store(state, ResidualGeneralsExpAction::Esc);
    });
    !residual_generals_exp_is_visible(owner)
}

/// Residual: context-sensitive science button click without purchase apply.
pub fn simulate_generals_exp_science_button_gadget_selected(
    owner: &crate::gui::window_manager::WindowManagerOwner,
    control_id: u32,
) -> bool {
    let _ = control_id;
    let _ = simulate_generals_exp_bind_controls(owner);
    with_genexp_residual_mut(Some(owner), |state| {
        residual_genexp_action_store(state, ResidualGeneralsExpAction::ScienceClick);
    });
    true
}

/// Residual: show + Exit composite.
pub fn simulate_generals_exp_prepare_exit(
    owner: &crate::gui::window_manager::WindowManagerOwner,
) -> bool {
    if !simulate_generals_exp_show(owner) {
        return false;
    }
    simulate_generals_exp_exit_button_gadget_selected(owner)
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

    #[test]
    fn generals_exp_residuals_are_independent_per_owner() {
        crate::test_support::ensure_ambient_host();
        let owner = crate::gui::window_manager::WindowManagerOwner::new();
        let peer = crate::gui::window_manager::WindowManagerOwner::new();

        assert!(simulate_generals_exp_prepare_exit(&owner));
        assert_eq!(
            residual_generals_exp_last_action(&owner),
            ResidualGeneralsExpAction::Exit
        );
        assert!(!residual_generals_exp_is_visible(&owner));
        assert_eq!(
            residual_generals_exp_last_action(&peer),
            ResidualGeneralsExpAction::None
        );
        assert!(!residual_generals_exp_is_visible(&peer));

        assert!(simulate_generals_exp_science_button_gadget_selected(&peer, 0));
        assert_eq!(
            residual_generals_exp_last_action(&peer),
            ResidualGeneralsExpAction::ScienceClick
        );
        assert_eq!(
            residual_generals_exp_last_action(&owner),
            ResidualGeneralsExpAction::Exit
        );
    }
}
