//! RTS Command System (minimal stub; `RtsCommand::get_command_type` used by `command_queue.rs`).

use super::command::{Command, CommandType, CommandValidation};
use crate::common::{AsciiString, Coord3D, Int, ObjectID, Real, UnsignedInt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RtsCommandCategory {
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
pub struct RtsCommandContext {
    pub current_frame: UnsignedInt,
    pub player_id: Int,
    pub selected_objects: Vec<ObjectID>,
    pub cursor_mode: CursorMode,
    pub modifier_keys: ModifierKeys,
    pub waypoint_mode: bool,
    pub rally_point: Option<Coord3D>,
    pub formation_settings: FormationSettings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorMode {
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
pub struct ModifierKeys {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl ModifierKeys {
    pub fn new() -> Self { Self::default() }
    pub fn has_any(&self) -> bool { self.ctrl || self.shift || self.alt }
}

#[derive(Debug, Clone)]
pub struct FormationSettings {
    pub formation_id: Option<UnsignedInt>,
    pub spacing: Real,
    pub orientation: Real,
    pub maintain_formation: bool,
}

impl Default for FormationSettings {
    fn default() -> Self {
        Self { formation_id: None, spacing: 50.0, orientation: 0.0, maintain_formation: false }
    }
}

#[derive(Debug, Clone)]
pub struct ResourceCost {
    pub supplies: Int,
    pub power: Int,
    pub command_points: Int,
}

#[derive(Debug, Clone)]
pub struct RtsCommand {
    pub base_command: Command,
    pub category: RtsCommandCategory,
    pub context: RtsCommandContext,
    pub is_queued: bool,
    pub replaces_existing: bool,
    pub resource_cost: Option<ResourceCost>,
    pub prerequisites: Vec<AsciiString>,
    pub estimated_duration: Option<UnsignedInt>,
}

impl RtsCommand {
    pub fn new(base_command: Command, category: RtsCommandCategory, context: RtsCommandContext) -> Self {
        Self {
            base_command,
            category,
            context,
            is_queued: false,
            replaces_existing: false,
            resource_cost: None,
            prerequisites: Vec::new(),
            estimated_duration: None,
        }
    }
    pub fn get_command_type(&self) -> CommandType { self.base_command.get_type() }
}

#[derive(Debug, Clone)]
pub struct PlayerResources {
    pub supplies: Int,
    pub power_available: Int,
    pub power_used: Int,
    pub command_points_available: Int,
    pub command_points_used: Int,
}

