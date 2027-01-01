// ---------------------------------------------------------------------------
// Gadget system dispatch functions
// PARITY_NOTE: Each mirrors the C++ GadgetXxx::System() / GadgetXxx::Input()
// pattern — verify widget type, allow built-in widget dispatch to process.
// Returning Ignored allows GameWindow::handle_widget_system/input to run.
// ---------------------------------------------------------------------------

#[cfg(test)]
fn legacy_main_menu_message(msg: WindowMessage) -> u32 {
    use crate::gui::game_window::{GBM_MOUSE_ENTERING, GBM_MOUSE_LEAVING, GBM_SELECTED};

    match msg {
        WindowMessage::None => 0,
        WindowMessage::Create => 1,
        WindowMessage::Destroy => 2,
        WindowMessage::Activate => 3,
        WindowMessage::Enable => 4,
        WindowMessage::LeftDown => 5,
        WindowMessage::LeftUp => 6,
        WindowMessage::LeftDoubleClick => 7,
        WindowMessage::LeftDrag => 8,
        WindowMessage::MiddleDown => 9,
        WindowMessage::MiddleUp => 10,
        WindowMessage::MiddleDoubleClick => 11,
        WindowMessage::MiddleDrag => 12,
        WindowMessage::RightDown => 13,
        WindowMessage::RightUp => 14,
        WindowMessage::RightDoubleClick => 15,
        WindowMessage::RightDrag => 16,
        WindowMessage::MouseEntering => 17,
        WindowMessage::MouseLeaving => 18,
        WindowMessage::WheelUp => 19,
        WindowMessage::WheelDown => 20,
        WindowMessage::Char => 21,
        WindowMessage::ScriptCreate => 22,
        WindowMessage::InputFocus => 23,
        WindowMessage::MousePos => 24,
        WindowMessage::ImeChar => 25,
        WindowMessage::ImeString => 26,
        WindowMessage::GadgetSelected => GBM_SELECTED,
        WindowMessage::GadgetMouseEntering => GBM_MOUSE_ENTERING,
        WindowMessage::GadgetMouseLeaving => GBM_MOUSE_LEAVING,
        WindowMessage::GadgetEditDone => 0x0080,
        WindowMessage::GadgetValueChanged => 0x0081,
        WindowMessage::GadgetRightClick => 0x0082,
        WindowMessage::User(value) => value,
    }
}

// ---------------------------------------------------------------------------
// Gadget input dispatch functions
// PARITY_NOTE: Each mirrors the C++ GadgetXxx::Input() pattern. Returns
// Ignored so GameWindow::handle_widget_input converts the message to an
// InputEvent and dispatches to the widget's handle_input method.
// ---------------------------------------------------------------------------

