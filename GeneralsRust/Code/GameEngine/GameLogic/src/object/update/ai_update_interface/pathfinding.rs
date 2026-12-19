//! Pathfinding bridge methods for `AIUpdateInterface`.
//!
//! Ported from C++ `AIUpdate.cpp` (`doPathfind`, `computePath`, `requestPath`,
//! `computeAttackPath`, `computeApproachPath`, `computeSafePath`, and quick paths).

use super::{
    AIUpdateInterface, current_pathfinder, dual_world_registry_unavailable, ignore_obstacle_id_opt,
};
use crate::ai::pathfind_complete::PathRequest;
use crate::common::{Coord3D, INVALID_ID, LOGICFRAMES_PER_SECOND, ObjectID, UnsignedInt};
use crate::helpers::TheGameLogic;
use crate::locomotor::SURFACE_AIR;
use crate::object::registry::OBJECT_REGISTRY;
use crate::path::PATHFIND_CELL_SIZE_F;

impl AIUpdateInterface {
    /// C++ AIUpdateInterface::doPathfind – called by the pathfinder when it
    /// processes the pathfind queue.  Full logic flow ported from AIUpdate.cpp:378.
    pub fn do_pathfind(&mut self) {
        if !self.waiting_for_path {
            return;
        }
        self.waiting_for_path = false;
        // Wave 282: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        if self.is_safe_path {
            self.destroy_path();
            // C++ calls pathfinder->findSafePath() here. Until that bridge is
            // available, preserve the observable contract that a safe-path
            // request resolves to an active movement path instead of completing
            // pathless.
            self.compute_safe_path();
            return;
        }

        if self.is_approach_path && !self.is_doing_ground_movement() {
            self.is_approach_path = false;
        }
        if self.is_approach_path {
            self.compute_approach_path(self.requested_destination);
            self.is_approach_path = true;
            return;
        }

        if self.is_attack_path {
            let victim_id = self.requested_victim_id;
            let victim = (victim_id != INVALID_ID).then_some(victim_id);
            if self.compute_attack_path(victim) {
                self.is_attack_path = true;
                return;
            }
            self.is_attack_path = false;
            if let Some(victim_id) = victim {
                if let Some((pos, id)) = OBJECT_REGISTRY.with_object(victim_id, |victim_guard| {
                    (*victim_guard.get_position(), victim_guard.get_id())
                }) {
                    self.requested_destination = pos;
                    self.ignore_obstacle(id);
                }
            }
        }

        self.compute_path(self.requested_destination);
        self.waiting_for_path = self.queue_for_path_frame > TheGameLogic::get_frame();
        if !self.waiting_for_path {
            self.wake_up_now();
        }
    }

    fn compute_attack_path(&mut self, victim_id: Option<ObjectID>) -> bool {
        // Wave 282: empty dual-world → fail-closed.
        if dual_world_registry_unavailable() {
            return false;
        }

        let now = TheGameLogic::get_frame();
        if (now < 3 || self.path_timestamp > now - 3)
            && self.path.is_some()
            && self.is_blocked_and_stuck
        {
            self.set_ignore_collision_time(LOGICFRAMES_PER_SECOND * 2);
            self.clear_blocked_state();
            return true;
        }

        if OBJECT_REGISTRY
            .with_object(self.owner_object_id, |_| ())
            .is_none()
        {
            return false;
        }
        let land_bound = (self.current_locomotor_set_surfaces() & SURFACE_AIR) == 0;
        let target_pos = victim_id
            .and_then(|id| OBJECT_REGISTRY.with_object(id, |guard| *guard.get_position()))
            .unwrap_or(self.requested_destination);

        match self.attack_in_range_and_visible(victim_id, &target_pos) {
            None => return false,
            Some(true) => {
                self.destroy_path();
                return true;
            }
            Some(false) => {}
        }

        let Some((is_contact_weapon, owner_pos, owner_above_terrain)) = OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                let (weapon, _slot) = owner_guard.get_current_weapon()?;
                Some((
                    weapon.is_contact_weapon(),
                    *owner_guard.get_position(),
                    owner_guard.is_above_terrain(),
                ))
            })
            .flatten()
        else {
            return false;
        };

        if is_contact_weapon {
            return self.compute_contact_weapon_attack_path(owner_pos, target_pos);
        }

        if owner_above_terrain && !land_bound {
            return self.compute_airborne_attack_path(owner_pos, target_pos);
        }

        self.destroy_path();
        if !self.compute_path(target_pos) {
            return false;
        }

        let Some(goal) = self.path.as_ref().and_then(|path| path.last()).copied() else {
            return false;
        };
        let goal_in_range = OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
                    return false;
                };
                weapon.is_goal_pos_within_attack_range(
                    owner_guard.get_id(),
                    &goal,
                    victim_id,
                    Some(&target_pos),
                )
            })
            .unwrap_or(false);
        if !goal_in_range {
            let dx = goal.x - owner_pos.x;
            let dy = goal.y - owner_pos.y;
            if (dx * dx + dy * dy).sqrt() < 3.0 * PATHFIND_CELL_SIZE_F {
                self.destroy_path();
                return self.compute_approach_path(owner_pos);
            }
            self.destroy_path();
            return false;
        }

        self.record_path_attempt(TheGameLogic::get_frame());
        true
    }

    fn attack_in_range_and_visible(
        &self,
        victim_id: Option<ObjectID>,
        target_pos: &Coord3D,
    ) -> Option<bool> {
        let (owner_id, owner_pos, in_range) = OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                let (weapon, _slot) = owner_guard.get_current_weapon()?;
                let in_range = if let Some(vid) = victim_id {
                    weapon.is_within_attack_range(owner_guard.get_id(), Some(vid), None)
                } else {
                    weapon.is_within_attack_range(owner_guard.get_id(), None, Some(target_pos))
                };
                Some((owner_guard.get_id(), *owner_guard.get_position(), in_range))
            })
            .flatten()?;

        if !in_range {
            return Some(false);
        }
        if !self.is_doing_ground_movement() {
            return Some(true);
        }
        let victim_above = victim_id
            .and_then(|vid| {
                OBJECT_REGISTRY.with_object(vid, |vg| vg.is_significantly_above_terrain())
            })
            .unwrap_or(false);
        if victim_above {
            return Some(true);
        }
        Some(!Self::is_attack_view_blocked(
            owner_id, &owner_pos, victim_id, target_pos,
        ))
    }

    fn is_attack_view_blocked(
        owner_id: ObjectID,
        owner_pos: &Coord3D,
        victim_id: Option<ObjectID>,
        target_pos: &Coord3D,
    ) -> bool {
        let Some(pathfinder) = current_pathfinder() else {
            return false;
        };
        let Ok(pf) = pathfinder.read() else {
            return false;
        };
        pf.is_attack_view_blocked_by_obstacle_ids(owner_id, owner_pos, victim_id, target_pos)
    }

    fn compute_contact_weapon_attack_path(
        &mut self,
        owner_pos: Coord3D,
        target_pos: Coord3D,
    ) -> bool {
        self.destroy_path();
        let ok = self.compute_path(target_pos);
        let Some(path) = self.path.as_mut() else {
            return false;
        };
        let Some(last_node) = path.last_mut() else {
            return false;
        };
        let target_dx = target_pos.x - last_node.x;
        let target_dy = target_pos.y - last_node.y;
        if target_dx * target_dx + target_dy * target_dy
            < (PATHFIND_CELL_SIZE_F * 3.0) * (PATHFIND_CELL_SIZE_F * 3.0)
        {
            *last_node = target_pos;
        }
        let owner_dx = owner_pos.x - last_node.x;
        let owner_dy = owner_pos.y - last_node.y;
        if owner_dx * owner_dx + owner_dy * owner_dy < PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F {
            self.destroy_path();
            return false;
        }
        ok
    }

    fn compute_airborne_attack_path(&mut self, owner_pos: Coord3D, target_pos: Coord3D) -> bool {
        if self.path.as_ref().is_some_and(|path| {
            path.len() == 2
                && path.last().is_some_and(|last| {
                    let dx = target_pos.x - last.x;
                    let dy = target_pos.y - last.y;
                    dx * dx + dy * dy < 0.25
                })
        }) {
            return true;
        }
        self.destroy_path();
        let mut start = owner_pos;
        start.z = target_pos.z;
        self.path = Some(vec![start, target_pos]);
        self.record_path_attempt(TheGameLogic::get_frame());
        self.set_locomotor_goal_position_on_path();
        true
    }

    /// C++ AIUpdateInterface::computePath – computes a path to destination,
    /// returns false if no path found.  Lines ~AIUpdate.cpp:440.
    pub fn compute_path(&mut self, destination: Coord3D) -> bool {
        let frame = TheGameLogic::get_frame();
        let surfaces = self.current_locomotor_set_surfaces();
        let quick = self.can_compute_quick_path();
        if let Some(result) = self.prepare_compute_path_at(destination, frame, surfaces, quick) {
            return result;
        }
        let Some(pathfinder) = current_pathfinder() else {
            return self.fail_compute_path_at(frame);
        };
        let Ok(mut pathfinder) = pathfinder.write() else {
            return self.fail_compute_path_at(frame);
        };
        self.compute_prepared_path_with_pathfinder_at(destination, &mut pathfinder, frame, surfaces)
    }

    fn compute_approach_path(&mut self, destination: Coord3D) -> bool {
        self.destroy_path();

        let start = self.final_position;
        if start == Coord3D::ZERO {
            self.record_path_attempt(TheGameLogic::get_frame());
            return false;
        }
        let surfaces = self.current_locomotor_set_surfaces();
        if surfaces == 0 {
            self.record_path_attempt(TheGameLogic::get_frame());
            return false;
        }

        let Some(pathfinder) = current_pathfinder() else {
            self.record_path_attempt(TheGameLogic::get_frame());
            return false;
        };
        let Ok(mut pathfinder) = pathfinder.write() else {
            self.record_path_attempt(TheGameLogic::get_frame());
            return false;
        };
        let request = PathRequest {
            object_id: INVALID_ID,
            from: start,
            to: destination,
            surfaces,
            is_crusher: false,
            unit_radius: 0.0,
            allow_partial: false,
            move_allies: false,
            ignore_obstacle_id: ignore_obstacle_id_opt(self.ignore_obstacle_id),
            is_human: false,
        };
        let path_result = pathfinder.find_closest_path_result(request);
        drop(pathfinder);

        if path_result.success {
            self.path = Some(path_result.waypoints);
            self.queue_for_path_frame = 0;
            self.set_locomotor_goal_position_on_path();
            self.is_blocked = false;
        }

        self.record_path_attempt(TheGameLogic::get_frame());
        path_result.success
    }

    fn compute_safe_path(&mut self) -> bool {
        let start = self.final_position;
        if start == Coord3D::ZERO {
            return false;
        }

        let fallback_repulsor = Coord3D::new(-1000.0, -1000.0, start.z);
        let repulsor1 = self
            .repulsor_position(self.repulsor1)
            .unwrap_or(fallback_repulsor);
        let repulsor2 = self.repulsor_position(self.repulsor2).unwrap_or(repulsor1);
        let repel_from = (repulsor1 + repulsor2) * 0.5;
        let mut away_x = start.x - repel_from.x;
        let mut away_y = start.y - repel_from.y;
        let len_sq = away_x * away_x + away_y * away_y;
        if len_sq <= f32::EPSILON {
            away_x = 1.0;
            away_y = 0.0;
        } else {
            let inv_len = len_sq.sqrt().recip();
            away_x *= inv_len;
            away_y *= inv_len;
        }

        let safe_distance = 64.0;
        let destination = Coord3D::new(
            start.x + away_x * safe_distance,
            start.y + away_y * safe_distance,
            start.z,
        );

        self.path = Some(vec![start, destination]);
        self.path_timestamp = TheGameLogic::get_frame();
        self.clear_blocked_state();
        self.queue_for_path_frame = 0;
        self.set_locomotor_goal_position_on_path();
        true
    }

    fn repulsor_position(&self, id: ObjectID) -> Option<Coord3D> {
        if id == INVALID_ID {
            return None;
        }
        let object = TheGameLogic::find_object_by_id(id)?;
        let guard = object.read().ok()?;
        Some(*guard.get_position())
    }

    /// C++ AIUpdateInterface::destroyPath – destroy the current path, setting it to NULL.
    pub fn destroy_path(&mut self) {
        self.path = None;
        self.waiting_for_path = false;
        self.is_attack_path = false;
        self.set_locomotor_goal_none();
    }

    /// C++ AIUpdateInterface::requestPath – queues a request to pathfind to destination.
    /// Ported from AIUpdate.cpp:461.
    pub fn request_path(&mut self, destination: Coord3D, is_final_goal: bool) {
        self.requested_destination = destination;
        self.is_final_goal = is_final_goal;
        self.is_attack_path = false;
        self.requested_victim_id = INVALID_ID;
        self.is_approach_path = false;
        self.is_safe_path = false;

        if self.can_compute_quick_path() {
            self.compute_quick_path(destination);
            return;
        }

        self.waiting_for_path = true;

        if self.queue_repath_delay(LOGICFRAMES_PER_SECOND)
            && self.path.is_some()
            && self.is_blocked_and_stuck
        {
            self.set_ignore_collision_time(LOGICFRAMES_PER_SECOND * 2);
            self.clear_blocked_state();
        }
    }

    /// C++ AIUpdateInterface::requestAttackPath.
    pub fn request_attack_path(&mut self, victim_id: ObjectID, victim_pos: Coord3D) {
        self.requested_destination = victim_pos;
        self.requested_victim_id = victim_id;
        self.is_attack_path = true;
        self.is_approach_path = false;
        self.is_safe_path = false;
        self.waiting_for_path = true;

        if self.queue_repath_delay(LOGICFRAMES_PER_SECOND * 2) {
            self.set_locomotor_goal_none();
        }
    }

    /// C++ AIUpdateInterface::requestApproachPath.
    pub fn request_approach_path(&mut self, destination: Coord3D) {
        self.requested_destination = destination;
        self.is_final_goal = true;
        self.is_attack_path = false;
        self.requested_victim_id = INVALID_ID;
        self.is_approach_path = true;
        self.is_safe_path = false;
        self.waiting_for_path = true;

        self.queue_repath_delay(LOGICFRAMES_PER_SECOND * 2);
    }

    /// C++ AIUpdateInterface::requestSafePath.
    pub fn request_safe_path(&mut self, repulsor: ObjectID) {
        if repulsor != self.repulsor1 {
            self.repulsor2 = self.repulsor1;
        }
        self.repulsor1 = repulsor;
        self.is_final_goal = false;
        self.is_attack_path = false;
        self.requested_victim_id = INVALID_ID;
        self.is_approach_path = false;
        self.is_safe_path = true;
        self.waiting_for_path = true;

        self.queue_repath_delay(LOGICFRAMES_PER_SECOND * 2);
    }

    /// C++ AIUpdateInterface::isPathAvailable – checks if a path exists
    /// between current position and destination.
    pub fn is_path_available(&self, destination: Coord3D) -> bool {
        if let Some(path) = self.path.as_ref() {
            if let Some(close_node) = path.last() {
                let dx = destination.x - close_node.x;
                let dy = destination.y - close_node.y;
                let dz = destination.z - close_node.z;
                if dx * dx + dy * dy + dz * dz < 0.25 {
                    return true;
                }
            }
        }
        if self.final_position == Coord3D::ZERO || destination == Coord3D::ZERO {
            return false;
        }

        let surfaces = self.current_locomotor_set_surfaces();
        if surfaces == 0 {
            return false;
        }

        let Some(pathfinder) = current_pathfinder() else {
            return false;
        };
        let Ok(mut pathfinder) = pathfinder.write() else {
            return false;
        };
        pathfinder
            .find_path(&self.final_position, &destination, surfaces, false)
            .is_some()
    }

    /// C++ AIUpdateInterface::canComputeQuickPath – airborne units can skip
    /// queued pathfinding and build a direct path immediately.
    pub fn can_compute_quick_path(&self) -> bool {
        let set_surfaces = self.current_locomotor_set_surfaces();
        set_surfaces != 0 && (set_surfaces & SURFACE_AIR) != 0 && !self.is_doing_ground_movement()
    }

    pub(super) fn current_locomotor_set_surfaces(&self) -> u32 {
        let data = self.get_module_data();
        let Some(entries) = data.locomotor_sets().get(&self.cur_locomotor_set) else {
            return self.cur_locomotor_surfaces;
        };

        let surfaces = entries
            .iter()
            .filter_map(|entry| self.locomotor_template(entry.as_str()))
            .fold(0, |surfaces, template| surfaces | template.surfaces);

        if surfaces != 0 {
            surfaces
        } else {
            self.cur_locomotor_surfaces
        }
    }

    /// C++ AIUpdateInterface::computeQuickPath – build a direct two-node path
    /// for airborne/non-ground movement.
    pub fn compute_quick_path(&mut self, destination: Coord3D) -> bool {
        self.compute_quick_path_at(destination, TheGameLogic::get_frame())
    }

    fn path_timestamp_is_recent(&self, now: UnsignedInt) -> bool {
        self.path_timestamp > now.wrapping_sub(3)
    }

    fn queue_repath_delay(&mut self, delay_frames: UnsignedInt) -> bool {
        let now = TheGameLogic::get_frame();
        if self.path_timestamp_is_recent(now) {
            self.set_queue_for_path_time(delay_frames);
            return true;
        }
        self.set_queue_for_path_time(0);
        false
    }

    fn clear_blocked_state(&mut self) {
        self.blocked_frames = 0;
        self.is_blocked = false;
        self.is_blocked_and_stuck = false;
    }

    fn record_path_attempt(&mut self, frame: UnsignedInt) {
        self.path_timestamp = frame;
        self.blocked_frames = 0;
        self.is_blocked_and_stuck = false;
    }
}
