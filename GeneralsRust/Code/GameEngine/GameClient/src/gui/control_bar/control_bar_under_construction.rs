//! Control-bar under-construction helpers.
//!
//! Ported from `ControlBarUnderConstruction.cpp`.

use super::ControlBarContext;
use super::control_bar::ControlBar;

/// Populate command buttons for an under-construction selection.
///
/// C++ shows the cancel construction command and updates descriptive UI text.
/// This Rust pass provides command parity; text/portrait updates remain in window code.
pub(super) fn populate_under_construction_commands(
    context: &mut ControlBarContext,
    definitions: Option<&game_engine::common::ini::command_definitions::CommandDefinitions>,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(common_bar) = definitions.map(|definitions| definitions.buttons()) else {
        return Ok(());
    };

    if let Some(button) = common_bar.find_command_button_resolved("Command_CancelConstruction") {
        ControlBar::push_command_if_missing(context, ControlBar::command_from_definition(button));
    }

    Ok(())
}

/// Residual: last under-construction action requested by residual peels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ResidualUnderConstructionAction {
    #[default]
    None = 0,
    Populate = 1,
    UpdatePercent = 2,
    Complete = 3,
    CancelCommand = 4,
}

/// Per-ControlBar under-construction presentation latch (was process atomics).
///
/// C++ ControlBarUnderConstruction keeps percent/cancel UI on the bar; Rust
/// owns it per client so multiple instances never share process statics.
#[derive(Debug, Clone)]
pub struct UnderConstructionLatch {
    pub last_action: ResidualUnderConstructionAction,
    pub percent: i32,
    pub completed: bool,
    pub cancel_visible: bool,
}

impl Default for UnderConstructionLatch {
    fn default() -> Self {
        Self {
            last_action: ResidualUnderConstructionAction::None,
            percent: -1,
            completed: false,
            cancel_visible: false,
        }
    }
}

/// Retail cancel construction command name residual.
pub const UNDER_CONSTRUCTION_CANCEL_COMMAND_NAME: &str = "Command_CancelConstruction";
