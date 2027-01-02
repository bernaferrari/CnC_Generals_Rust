//! Control bar layout debug output.

use crate::gui::{GameWindow, WindowError, WindowManager, WindowResult};
use game_engine::common::name_key_generator::NameKeyGenerator;
use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::rc::Rc;

fn print_info_recursive(window: &Rc<RefCell<GameWindow>>, file: &mut File) -> WindowResult<()> {
    let window_borrow = window.borrow();
    let (size_x, size_y) = window_borrow.get_size();
    let (pos_x, pos_y) = window_borrow.get_position();
    let name = &window_borrow.instance_data().decorated_name;

    writeln!(file, "ControlBarResizer {}", name).map_err(|_| WindowError::GeneralFailure)?;
    writeln!(file, "  AltPosition = X:{} Y:{}", pos_x, pos_y)
        .map_err(|_| WindowError::GeneralFailure)?;
    writeln!(file, "  AltSize = X:{} Y:{}", size_x, size_y)
        .map_err(|_| WindowError::GeneralFailure)?;
    writeln!(file, "END\n").map_err(|_| WindowError::GeneralFailure)?;

    for child in window_borrow.children() {
        print_info_recursive(child, file)?;
    }

    Ok(())
}

/// Residual: last ControlBar print-positions action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ResidualControlBarPrintPositionsAction {
    None = 0,
    FormatLine = 1,
    ParentKey = 2,
    ScriptName = 3,
    Prepare = 4,
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct ControlBarPrintPositionsResidualState {
    action: u8,
    line_len: usize,
}

/// Retail ControlBar parent window name residual.
pub const CONTROL_BAR_PRINT_PARENT_NAME: &str = "ControlBar.wnd:ControlBarParent";

/// Retail hidden control-bar script residual.
pub const CONTROL_BAR_PRINT_HIDDEN_SCRIPT: &str = "controlBarHidden.wnd";

/// Retail dump file residual.
pub const CONTROL_BAR_PRINT_OUTPUT_FILE: &str = "ControlBarEasier.txt";

#[cfg(test)]
mod residual_owner_tests {
    use super::*;

}
