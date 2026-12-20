//! Per-Unit AI Command Queue (minimal stub; 0 external callers).

use crate::ai::AiCommandType;
use crate::common::{CommandSourceType, Coord3D, ObjectID};

pub const MAX_UNIT_COMMAND_QUEUE_SIZE: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitCommandState {
    Pending,
    Active,
    Completed,
    Failed,
}

#[derive(Debug, Clone)]
pub struct UnitCommand {
    pub cmd: AiCommandType,
    pub cmd_source: CommandSourceType,
    pub pos: Coord3D,
    pub target_object: Option<ObjectID>,
    pub other_object: Option<ObjectID>,
    pub int_value: i32,
    pub is_queued: bool,
    pub state: UnitCommandState,
    pub issued_frame: u32,
}

impl UnitCommand {
    pub fn new(cmd: AiCommandType, cmd_source: CommandSourceType) -> Self {
        Self {
            cmd,
            cmd_source,
            pos: Coord3D::new(0.0, 0.0, 0.0),
            target_object: None,
            other_object: None,
            int_value: 0,
            is_queued: false,
            state: UnitCommandState::Pending,
            issued_frame: 0,
        }
    }
    pub fn move_to_position(pos: Coord3D, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::MoveToPosition, cmd_source); c.pos = pos; c }
    pub fn attack_object(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::AttackObject, cmd_source); c.target_object = Some(target); c }
    pub fn attack_move_to_position(pos: Coord3D, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::AttackMoveToPosition, cmd_source); c.pos = pos; c }
    pub fn guard_position(pos: Coord3D, guard_mode: i32, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::GuardPosition, cmd_source); c.pos = pos; c.int_value = guard_mode; c }
    pub fn guard_object(target: ObjectID, guard_mode: i32, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::GuardObject, cmd_source); c.target_object = Some(target); c.int_value = guard_mode; c }
    pub fn enter(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::Enter, cmd_source); c.target_object = Some(target); c }
    pub fn repair(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::Repair, cmd_source); c.target_object = Some(target); c }
    pub fn stop(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::Idle, cmd_source) }
    pub fn evacuate(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::Evacuate, cmd_source) }
    pub fn hunt(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::Hunt, cmd_source) }
    pub fn special_power(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::DoSpecialPower, cmd_source) }
    pub fn get_repaired(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::GetRepaired, cmd_source); c.target_object = Some(target); c }
    pub fn resume_construction(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::ResumeConstruction, cmd_source); c.target_object = Some(target); c }
    pub fn dock(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::Dock, cmd_source); c.target_object = Some(target); c }
    pub fn get_healed(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::GetHealed, cmd_source); c.target_object = Some(target); c }
}

#[derive(Default)]
pub struct UnitCommandQueue;

impl UnitCommandQueue {
    pub fn new() -> Self { Self }
    pub fn issue_command(&mut self, _command: UnitCommand, _current_frame: u32) -> bool { false }
    pub fn process_next_command(&mut self) -> Option<&UnitCommand> { None }
    pub fn get_active_command(&self) -> Option<&UnitCommand> { None }
    pub fn complete_current_command(&mut self) {}
    pub fn clear_commands(&mut self) {}
    pub fn has_pending_commands(&self) -> bool { false }
    pub fn has_active_command(&self) -> bool { false }
    pub fn is_empty(&self) -> bool { true }
    pub fn len(&self) -> usize { 0 }
    pub fn get_pending_command_type(&self) -> Option<AiCommandType> { None }
    pub fn get_stats(&self) -> UnitCommandQueueStats { UnitCommandQueueStats::default() }
}

#[derive(Debug, Clone, Default)]
pub struct UnitCommandQueueStats {
    pub total_count: usize,
    pub pending_count: usize,
    pub active_count: usize,
    pub completed_count: usize,
    pub failed_count: usize,
}
