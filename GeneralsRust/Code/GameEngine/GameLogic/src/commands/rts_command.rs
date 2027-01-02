//! RTS Command System (minimal stub; `RtsCommand::get_command_type` used by `command_queue.rs`).

use super::command::Command;
use crate::common::{AsciiString, Coord3D, Int, ObjectID, Real, UnsignedInt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RtsCommandCategory {
    Movement,
    Combat,
    Construction,
    Production,
    SpecialPower,
    Formation,
    Selection,
    Interface,
    Economy,
    Diplomacy,
}

#[derive(Debug, Clone)]
pub(crate) struct RtsCommandContext {
    pub(crate) current_frame: UnsignedInt,
    pub(crate) player_id: Int,
    pub(crate) selected_objects: Vec<ObjectID>,
    pub(crate) cursor_mode: CursorMode,
    pub(crate) modifier_keys: ModifierKeys,
    pub(crate) waypoint_mode: bool,
    pub(crate) rally_point: Option<Coord3D>,
    pub(crate) formation_settings: FormationSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorMode {
    Normal,
    ForceAttack,
    ForceMove,
    PlaceBeacon,
    Waypoint,
    PathBuild,
    SpecialPower,
    Repair,
    Guard,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ModifierKeys {
    pub(crate) ctrl: bool,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
}

impl ModifierKeys {
}

#[derive(Debug, Clone)]
pub(crate) struct FormationSettings {
    pub(crate) formation_id: Option<UnsignedInt>,
    pub(crate) spacing: Real,
    pub(crate) orientation: Real,
    pub(crate) maintain_formation: bool,
}

impl Default for FormationSettings {
    fn default() -> Self {
        Self { formation_id: None, spacing: 50.0, orientation: 0.0, maintain_formation: false }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResourceCost {
    pub(crate) supplies: Int,
    pub(crate) power: Int,
    pub(crate) command_points: Int,
}

#[derive(Debug, Clone)]
pub(crate) struct RtsCommand {
    pub(crate) base_command: Command,
    pub(crate) category: RtsCommandCategory,
    pub(crate) context: RtsCommandContext,
    pub(crate) is_queued: bool,
    pub(crate) replaces_existing: bool,
    pub(crate) resource_cost: Option<ResourceCost>,
    pub(crate) prerequisites: Vec<AsciiString>,
    pub(crate) estimated_duration: Option<UnsignedInt>,
}

impl RtsCommand {
}

