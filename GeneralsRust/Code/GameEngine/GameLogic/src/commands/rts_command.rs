//! RTS Command System (minimal stub; `RtsCommand::get_command_type` used by `command_queue.rs`).

use super::command::Command;
use crate::common::{AsciiString, Coord3D, Int, ObjectID, Real, UnsignedInt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RtsCommandCategory {
}

#[derive(Debug, Clone)]
pub(crate) struct RtsCommandContext {
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorMode {
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ModifierKeys {
}

#[derive(Debug, Clone)]
pub(crate) struct FormationSettings {
}

impl Default for FormationSettings {
    fn default() -> Self {
        Self {    }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResourceCost {
}

#[derive(Debug, Clone)]
pub(crate) struct RtsCommand {
}
