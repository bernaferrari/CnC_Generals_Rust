//! Per-Unit AI Command Queue (minimal stub; 0 external callers).

use crate::ai::AiCommandType;
use crate::common::{CommandSourceType, Coord3D, ObjectID};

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
    pub fn attack_object(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::AttackObject, cmd_source); c.target_object = Some(target); c }
    pub fn guard_position(pos: Coord3D, guard_mode: i32, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::GuardPosition, cmd_source); c.pos = pos; c.int_value = guard_mode; c }
    pub fn guard_object(target: ObjectID, guard_mode: i32, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::GuardObject, cmd_source); c.target_object = Some(target); c.int_value = guard_mode; c }
    pub fn enter(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::Enter, cmd_source); c.target_object = Some(target); c }
    pub fn repair(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::Repair, cmd_source); c.target_object = Some(target); c }
    pub fn stop(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::Idle, cmd_source) }
    pub fn evacuate(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::Evacuate, cmd_source) }
    pub fn hunt(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::Hunt, cmd_source) }
    pub fn special_power(cmd_source: CommandSourceType) -> Self { Self::new(AiCommandType::DoSpecialPower, cmd_source) }
    pub fn resume_construction(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::ResumeConstruction, cmd_source); c.target_object = Some(target); c }
    pub fn dock(target: ObjectID, cmd_source: CommandSourceType) -> Self { let mut c = Self::new(AiCommandType::Dock, cmd_source); c.target_object = Some(target); c }
}

