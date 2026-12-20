//! AI Manager (minimal stub; 0 external callers).

use super::command_processor::AIManager;
use super::unit_command_queue::UnitCommandQueue;
use crate::ai::{AiCommandType, GuardMode};
use crate::common::{CommandSourceType, Coord3D, ObjectID};

#[derive(Default)]
pub struct UnitCommandQueueManager {
    _unused: std::collections::HashMap<ObjectID, UnitCommandQueue>,
}

impl UnitCommandQueueManager {
    pub fn new() -> Self { Self::default() }
    pub fn get_or_create_queue(&mut self, object_id: ObjectID) -> &mut UnitCommandQueue {
        self._unused.entry(object_id).or_default()
    }
    pub fn get_queue(&self, object_id: ObjectID) -> Option<&UnitCommandQueue> { self._unused.get(&object_id) }
    pub fn get_queue_mut(&mut self, object_id: ObjectID) -> Option<&mut UnitCommandQueue> { self._unused.get_mut(&object_id) }
    pub fn remove_queue(&mut self, object_id: ObjectID) { self._unused.remove(&object_id); }
    pub fn clear_all(&mut self) { self._unused.clear(); }
}

#[derive(Default)]
pub struct AIManagerImpl;

impl AIManagerImpl {
    pub fn new() -> Self { Self }
    pub fn with_context(_cmd_source: CommandSourceType, _current_frame: u32) -> Self { Self }
    pub fn clear_unit_command_queue(&mut self, _object_id: ObjectID) {}
    pub fn clear_all_unit_command_queues(&mut self) {}
}

impl AIManager for AIManagerImpl {
    fn issue_move_order(&mut self, _objects: &[ObjectID], _destination: Coord3D) -> bool { false }
    fn issue_waypoint_order(&mut self, _objects: &[ObjectID], _destination: Coord3D) -> bool { false }
    fn issue_attack_move_order(&mut self, _objects: &[ObjectID], _destination: Coord3D) -> bool { false }
    fn issue_attack_order(&mut self, _attackers: &[ObjectID], _target: ObjectID) -> bool { false }
    fn issue_build_order(&mut self, _builder: ObjectID, _template: &str, _position: Coord3D) -> bool { false }
    fn issue_stop_order(&mut self, _objects: &[ObjectID]) -> bool { false }
    fn issue_targeted_order(&mut self, _objects: &[ObjectID], _target: ObjectID, _ai_command: AiCommandType) -> bool { false }
    fn issue_guard_position_order(&mut self, _objects: &[ObjectID], _position: Coord3D, _guard_mode: GuardMode) -> bool { false }
    fn issue_guard_object_order(&mut self, _objects: &[ObjectID], _target: ObjectID, _guard_mode: GuardMode) -> bool { false }
    fn queue_waypoint_for_object(&mut self, _object_id: ObjectID, _pos: Coord3D) {}
    fn execute_waypoint_queue_for_object(&mut self, _object_id: ObjectID) {}
}
