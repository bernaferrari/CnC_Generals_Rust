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
    pub fn with_ctrl(mut self, pressed: bool) -> Self { self.ctrl = pressed; self }
    pub fn with_shift(mut self, pressed: bool) -> Self { self.shift = pressed; self }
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
    pub fn get_category(&self) -> RtsCommandCategory { self.category }
    pub fn get_affected_objects(&self) -> Vec<ObjectID> { Vec::new() }
    pub fn set_resource_cost(&mut self, cost: ResourceCost) { self.resource_cost = Some(cost); }
    pub fn set_estimated_duration(&mut self, frames: UnsignedInt) { self.estimated_duration = Some(frames); }
}

pub struct RtsCommandFactory {
    default_context: RtsCommandContext,
}

impl RtsCommandFactory {
    pub fn new() -> Self {
        Self {
            default_context: RtsCommandContext {
                current_frame: 0,
                player_id: 0,
                selected_objects: Vec::new(),
                cursor_mode: CursorMode::Normal,
                modifier_keys: ModifierKeys::new(),
                waypoint_mode: false,
                rally_point: None,
                formation_settings: FormationSettings::default(),
            },
        }
    }
    pub fn update_context(&mut self, context: RtsCommandContext) { self.default_context = context; }
    pub fn create_move_command(&self, _position: Coord3D, _objects: Option<Vec<ObjectID>>) -> RtsCommand {
        RtsCommand::new(Command::new(CommandType::DoMoveTo), RtsCommandCategory::Movement, self.default_context.clone())
    }
    pub fn create_attack_command(&self, _target: ObjectID, _attackers: Option<Vec<ObjectID>>) -> RtsCommand {
        RtsCommand::new(Command::new(CommandType::DoAttackObject), RtsCommandCategory::Combat, self.default_context.clone())
    }
    pub fn create_build_command(&self, _builder: ObjectID, _building_type: AsciiString, _position: Coord3D) -> RtsCommand {
        RtsCommand::new(Command::new(CommandType::DozerConstruct), RtsCommandCategory::Construction, self.default_context.clone())
    }
    pub fn create_stop_command(&self, _objects: Option<Vec<ObjectID>>) -> RtsCommand {
        RtsCommand::new(Command::new(CommandType::DoStop), RtsCommandCategory::Movement, self.default_context.clone())
    }
}

impl Default for RtsCommandFactory {
    fn default() -> Self { Self::new() }
}

#[derive(Debug, Clone)]
pub struct PlayerResources {
    pub supplies: Int,
    pub power_available: Int,
    pub power_used: Int,
    pub command_points_available: Int,
    pub command_points_used: Int,
}

#[derive(Debug, Clone)]
pub struct ObjectCapabilities {
    pub can_move: bool,
    pub can_attack: bool,
    pub can_build: bool,
    pub can_produce: bool,
    pub can_repair: bool,
    pub is_alive: bool,
    pub is_controllable: bool,
}

#[derive(Default)]
pub struct RtsCommandValidator;

impl RtsCommandValidator {
    pub fn new() -> Self { Self }
    pub fn validate_rts_command(&self, _command: &RtsCommand) -> CommandValidation { CommandValidation::Valid }
    pub fn update_object_owner(&mut self, _object_id: ObjectID, _owner: Int) {}
    pub fn update_player_resources(&mut self, _player_id: Int, _resources: PlayerResources) {}
    pub fn update_object_capabilities(&mut self, _object_id: ObjectID, _capabilities: ObjectCapabilities) {}
}
