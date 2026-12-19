//! Turret controls, planning waypoints, state transitions, and accessors for
//! `AIUpdateInterface`.

use super::{
    AI_FAST_AS_POSSIBLE, AIUpdateInterface, AIUpdateModuleData, LocoGoalType, MAX_WAYPOINTS,
};
use crate::common::{
    Coord3D, INVALID_ID, LocomotorSetType, ObjectID, Real, UnsignedInt, WhichTurretType,
};
use crate::helpers::TheGameLogic;
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::thing::module::ModuleDataGuard;
use parking_lot::MappedRwLockReadGuard;

fn turret_index(tur: WhichTurretType) -> Option<usize> {
    match tur {
        WhichTurretType::Main => Some(0),
        WhichTurretType::Alt => Some(1),
        _ => None,
    }
}

impl AIUpdateInterface {
    // -----------------------------------------------------------------------
    // Turret control
    // -----------------------------------------------------------------------

    /// C++ AIUpdateInterface::setTurretTargetObject
    pub fn set_turret_target_object(&mut self, tur: WhichTurretType, target_id: ObjectID) {
        let Some(idx) = turret_index(tur) else {
            return;
        };
        if let Some(turret) = self.turret_ai[idx].as_mut() {
            let target = (target_id != INVALID_ID).then_some(target_id);
            turret.set_current_target(target);
        }
    }

    /// C++ AIUpdateInterface::setTurretTargetPosition
    pub fn set_turret_target_position(&mut self, tur: WhichTurretType, pos: Coord3D) {
        let Some(idx) = turret_index(tur) else {
            return;
        };
        if let Some(turret) = self.turret_ai[idx].as_mut() {
            turret.set_target_position(Some(pos));
        }
    }

    /// C++ AIUpdateInterface::setTurretEnabled
    pub fn set_turret_enabled(&mut self, tur: WhichTurretType, enabled: bool) {
        let Some(idx) = turret_index(tur) else {
            return;
        };
        if let Some(turret) = self.turret_ai[idx].as_mut() {
            turret.set_turret_enabled(enabled);
        }
    }

    /// C++ AIUpdateInterface::recenterTurret
    pub fn recenter_turret(&mut self, tur: WhichTurretType) {
        let Some(idx) = turret_index(tur) else {
            return;
        };
        if let Some(turret) = self.turret_ai[idx].as_mut() {
            turret.recenter_turret();
        }
    }

    /// C++ AIUpdateInterface::isTurretInNaturalPosition
    pub fn is_turret_in_natural_position(&self, tur: WhichTurretType) -> bool {
        let Some(turret) = turret_index(tur).and_then(|idx| self.turret_ai[idx].as_ref()) else {
            return false;
        };
        (turret.get_turret_angle() - turret.get_natural_angle()).abs() < 0.01
    }

    /// C++ AIUpdateInterface::getTurretRotAndPitch – returns (angle, pitch) or
    /// None if the turret doesn't exist.
    pub fn get_turret_rot_and_pitch(&self, tur: WhichTurretType) -> Option<(Real, Real)> {
        let turret = turret_index(tur).and_then(|idx| self.turret_ai[idx].as_ref())?;
        Some((turret.get_turret_angle(), turret.get_turret_pitch()))
    }

    // -----------------------------------------------------------------------
    // Waypoint management
    // -----------------------------------------------------------------------

    /// C++ AIUpdateInterface::queueWaypoint – add waypoint to end of move list.
    /// Returns true if success, false if queue was full.
    /// Ported from AIUpdate.cpp:1139.
    pub fn queue_waypoint(&mut self, pos: Coord3D) -> bool {
        if self.waypoint_count < MAX_WAYPOINTS {
            self.waypoint_queue[self.waypoint_count] = pos;
            self.waypoint_count += 1;
            return true;
        }
        false
    }

    /// C++ AIUpdateInterface::executeWaypointQueue – start moving along queued waypoints.
    /// Ported from AIUpdate.cpp:1153.
    pub fn execute_waypoint_queue(&mut self) -> bool {
        if self.is_ai_dead {
            return false;
        }
        if self.waypoint_count > 0 {
            self.waypoint_index = 0;
            self.executing_waypoint_queue = true;
            return true;
        }
        false
    }

    /// C++ AIUpdateInterface::clearWaypointQueue – reset the waypoint queue to empty.
    pub fn clear_waypoint_queue(&mut self) {
        self.waypoint_count = 0;
        self.executing_waypoint_queue = false;
    }

    // -----------------------------------------------------------------------
    // State management
    // -----------------------------------------------------------------------

    /// C++ AIUpdateInterface::friend_notifyStateMachineChanged
    pub fn friend_notify_state_machine_changed(&mut self) {
        self.wake_up_now();
    }

    /// C++ AIUpdateInterface::friend_startingMove
    pub fn friend_starting_move(&mut self) {
        self.is_moving = true;
        self.movement_complete = false;
        self.is_blocked = false;
        self.is_blocked_and_stuck = false;
        self.blocked_frames = 0;
        self.cur_max_blocked_speed = AI_FAST_AS_POSSIBLE;
        if let Some(loco) = self.cur_locomotor.as_mut() {
            loco.start_move();
        }
    }

    /// C++ AIUpdateInterface::friend_endingMove
    pub fn friend_ending_move(&mut self) {
        self.is_moving = false;
        self.movement_complete = true;
    }

    /// C++ AIUpdateInterface::markAsDead – marks AI as dead and wakes up.
    /// Ported from AIUpdate.cpp:1176.
    pub fn mark_as_dead(&mut self) {
        self.is_ai_dead = true;
        self.wake_up_now();
    }

    /// C++ AIUpdateInterface::setQueueForPathTime – sets the frame at which
    /// we should re-queue for a pathfind.  Must NOT be set directly.
    /// Ported from AIUpdate.cpp:936.
    pub fn set_queue_for_path_time(&mut self, frames: UnsignedInt) {
        self.set_queue_for_path_time_at(TheGameLogic::get_frame(), frames);
    }

    /// C++ AIUpdate.cpp:936–952 unsigned absolute queue expiry. Zero clears
    /// the queue marker; nonzero delays wrap with the driving logic frame.
    pub(super) fn set_queue_for_path_time_at(&mut self, frame: UnsignedInt, frames: UnsignedInt) {
        self.queue_for_path_frame = if frames == 0 {
            0
        } else {
            frame.wrapping_add(frames)
        };
    }

    /// C++ AIUpdateInterface::wakeUpNow – wake the AI update immediately.
    /// Ported from AIUpdate.cpp:956.
    pub fn wake_up_now(&mut self) {
        if self.is_in_update || self.owner_object_id == INVALID_ID {
            return;
        }
        let now = TheGameLogic::get_frame();
        if let Some(object) = OBJECT_REGISTRY.get_object(self.owner_object_id) {
            if let Ok(guard) = object.read() {
                guard.reschedule_ai_update(now.saturating_add(1));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Accessors
    // -----------------------------------------------------------------------

    pub fn is_ai_dead(&self) -> bool {
        self.is_ai_dead
    }

    pub fn is_moving(&self) -> bool {
        self.is_moving
    }

    pub fn is_waiting_for_path(&self) -> bool {
        self.waiting_for_path || self.queue_for_path_frame > TheGameLogic::get_frame()
    }

    pub fn is_blocked(&self) -> bool {
        self.is_blocked
    }

    pub fn is_blocked_and_stuck(&self) -> bool {
        self.is_blocked_and_stuck
    }

    pub fn get_desired_speed(&self) -> Real {
        self.desired_speed
    }

    pub fn set_desired_speed(&mut self, speed: Real) {
        self.desired_speed = speed;
    }

    pub fn get_path(&self) -> &Option<Vec<Coord3D>> {
        &self.path
    }

    pub fn get_cur_locomotor_set(&self) -> LocomotorSetType {
        self.cur_locomotor_set
    }

    pub fn get_locomotor_goal_type(&self) -> LocoGoalType {
        self.locomotor_goal_type
    }

    pub fn get_blocked_frames(&self) -> UnsignedInt {
        self.blocked_frames
    }

    pub fn get_queue_for_path_frame(&self) -> UnsignedInt {
        self.queue_for_path_frame
    }

    pub fn get_path_timestamp(&self) -> UnsignedInt {
        self.path_timestamp
    }

    pub fn get_current_victim_id(&self) -> ObjectID {
        self.current_victim_id
    }

    pub fn set_current_victim(&mut self, victim_id: ObjectID) {
        self.current_victim_id = victim_id;
    }

    pub fn get_ignore_obstacle_id(&self) -> ObjectID {
        self.ignore_obstacle_id
    }

    pub fn ignore_obstacle(&mut self, id: ObjectID) {
        self.ignore_obstacle_id = id;
    }

    pub fn set_ignore_collision_time(&mut self, frames: UnsignedInt) {
        self.ignore_collisions_until = if frames != 0 {
            TheGameLogic::get_frame().saturating_add(frames)
        } else {
            0
        };
    }

    pub fn can_path_through_units(&self) -> bool {
        self.can_path_through_units
    }

    pub fn set_can_path_through_units(&mut self, can_path: bool) {
        self.can_path_through_units = can_path;
        if can_path {
            self.is_blocked_and_stuck = false;
        }
    }

    pub fn is_recruitable(&self) -> bool {
        self.is_recruitable
    }

    pub fn set_is_recruitable(&mut self, val: bool) {
        self.is_recruitable = val;
    }

    pub fn get_final_position(&self) -> Coord3D {
        self.final_position
    }

    pub fn set_final_position(&mut self, pos: Coord3D) {
        self.final_position = pos;
        self.do_final_position = false;
    }

    pub fn get_module_data(&self) -> MappedRwLockReadGuard<'_, AIUpdateModuleData> {
        ModuleDataGuard::map(self.module_data.read(), |data| {
            data.ai_update_data().expect("invalid AIUpdate module data")
        })
    }

    pub fn are_turrets_linked(&self) -> bool {
        self.get_module_data().turrets_linked()
    }

    pub fn can_auto_acquire(&self) -> bool {
        self.get_module_data().auto_acquire_enemies_when_idle() != 0
    }

    pub fn notify_crate(&mut self, id: ObjectID) {
        self.crate_created = id;
    }

    pub fn get_crate_id(&self) -> ObjectID {
        self.crate_created
    }
}
