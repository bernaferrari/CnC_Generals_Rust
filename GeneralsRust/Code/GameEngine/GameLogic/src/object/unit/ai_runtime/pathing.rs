//! Path requests, waypoint/direct path installation, and blocked state for `UnitAiState`.

use super::super::ai_core::UnitAiState;
use super::super::registry::get_unit_arc;
use super::super::types::WAYPOINT_PATH_LIMIT;
use crate::ai::pathfind::PathfindLayerEnum as AiPathLayer;
use crate::ai::pathfind_complete::{PathRequest, PathfindingSystem};
use crate::ai::the_ai;
use crate::common::{
    Coord2D, Coord3D, INVALID_ID, LOGICFRAMES_PER_SECOND, ObjectID, PathfindLayerEnum, Real,
    UnsignedInt,
};
use crate::helpers::{TheGameLogic, TheTerrainLogic};
use crate::locomotor::SURFACE_AIR;
use crate::waypoint::Waypoint;
use generals_sim::pathfinding::PathfindLayerEnum as ClassicPathLayer;
use std::collections::HashSet;

impl UnitAiState {
    /// C++ `AIUpdateInterface::isPathAvailable` (AIUpdate.cpp:2063-2072):
    /// `TheAI->pathfinder()->clientSafeQuickDoesPathExist(m_locomotorSet, myPos, dest)`.
    pub(in crate::object::unit) fn is_path_available_from(
        &self,
        from: &Coord3D,
        destination: &Coord3D,
    ) -> bool {
        let Some(pathfinder) = crate::ai::active_pathfinder_handle() else {
            return false;
        };
        let Ok(pf_guard) = pathfinder.read() else {
            return false;
        };
        let ignore = if self.data.ignore_obstacle_id == INVALID_ID {
            None
        } else {
            Some(self.data.ignore_obstacle_id)
        };
        pf_guard.client_safe_quick_does_path_exist_with_ignore(
            &self.data.locomotor_set,
            from,
            destination,
            ignore,
        )
    }

    pub(in crate::object::unit) fn set_movement_target(
        &mut self,
        target: &Coord3D,
    ) -> Result<(), String> {
        if let Some(path) = self.data.pending_safe_path.take() {
            return self.set_path_from_coords(&path);
        }
        let unit =
            get_unit_arc(self.unit_id).ok_or_else(|| "unit no longer available".to_string())?;
        let mut guard = unit.write().map_err(|_| "unit lock poisoned".to_string())?;
        guard
            .give_move_order(*target, Vec::new(), false, false)
            .map_err(|err| err.to_string())
    }

    pub(in crate::object::unit) fn get_path_destination(&self) -> Option<Coord3D> {
        self.data
            .current_path_snapshot
            .as_ref()?
            .get_last_node_position()
            .copied()
    }

    pub(in crate::object::unit) fn get_path_last_node(&self) -> Option<Coord3D> {
        self.data
            .current_path_snapshot
            .as_ref()?
            .get_last_node_position()
            .copied()
    }

    pub(super) fn get_path(&self) -> Option<()> {
        self.get_path_destination().map(|_| ())
    }

    pub(in crate::object::unit) fn installed_path_last_layer(&self) -> Option<u8> {
        self.data.installed_path_last_layer()
    }

    pub(super) fn get_retry_path(&self) -> bool {
        self.data.get_retry_path()
    }

    pub(in crate::object::unit) fn set_queue_for_path_time(&mut self, frames: UnsignedInt) {
        self.data.queue_for_path_frame = if frames == 0 {
            0
        } else {
            TheGameLogic::get_frame().saturating_add(frames)
        };
    }

    pub(in crate::object::unit) fn set_path_extra_distance(
        &mut self,
        distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.data.path_extra_distance = distance;
        Ok(())
    }

    pub(in crate::object::unit) fn is_blocked_and_stuck(&self) -> bool {
        const BLOCKED_RECOMPUTE_THRESHOLD: u32 = 60;
        if self.owner.is_some() {
            return self.data.blocked_and_stuck;
        }
        if self.data.blocked_and_stuck {
            return true;
        }
        let Some(unit) = get_unit_arc(self.unit_id) else {
            return false;
        };
        let Ok(guard) = unit.read() else {
            return false;
        };
        guard
            .path_following_state
            .as_ref()
            .is_some_and(|state| state.frames_blocked > BLOCKED_RECOMPUTE_THRESHOLD)
    }

    pub(in crate::object::unit) fn get_num_frames_blocked(&self) -> u32 {
        let mut frames = self.data.blocked_frames;
        if self.owner.is_some() {
            return frames;
        }
        let Some(unit) = get_unit_arc(self.unit_id) else {
            return frames;
        };
        let Ok(guard) = unit.read() else {
            return frames;
        };
        if let Some(state) = guard.path_following_state.as_ref() {
            frames = frames.max(state.frames_blocked);
        }
        frames
    }

    pub(in crate::object::unit) fn destroy_path(&mut self) {
        self.data.current_path_snapshot = None;
        self.data.waiting_for_path = false;
        self.data.is_attack_path = false;
        self.set_locomotor_goal_none();
    }

    pub(in crate::object::unit) fn clear_move_out_of_way(&mut self) {
        self.data.clear_move_out_of_way()
    }

    pub(in crate::object::unit) fn request_path(
        &mut self,
        destination: &Coord3D,
        is_final_goal: bool,
    ) -> Result<(), String> {
        self.data.requested_destination = *destination;
        self.data.is_final_goal = is_final_goal;
        self.data.is_attack_path = false;
        self.data.requested_victim_id = INVALID_ID;
        self.data.is_approach_path = false;
        self.data.is_safe_path = false;
        if !self.has_valid_locomotor_surfaces() {
            return Err("Attempting to path immobile unit".to_string());
        }
        if self.can_compute_quick_path() {
            self.compute_quick_path(destination);
            return Ok(());
        }
        self.data.waiting_for_path = true;
        let now = TheGameLogic::get_frame();
        if self.data.path_timestamp > now.wrapping_sub(3) {
            self.set_queue_for_path_time(LOGICFRAMES_PER_SECOND);
            if self.data.blocked_and_stuck {
                self.set_ignore_collision_time(LOGICFRAMES_PER_SECOND * 2);
                self.data.blocked_frames = 0;
                self.data.is_blocked = false;
                self.data.blocked_and_stuck = false;
            }
            return Ok(());
        }
        self.set_queue_for_path_time(0);
        let _ = self.queue_path_request_now(*destination);
        self.data.path_timestamp = now;
        Ok(())
    }

    pub(in crate::object::unit) fn can_compute_quick_path(&self) -> bool {
        let Some(owner) = self.native_owner() else {
            return false;
        };
        let Ok(owner) = owner.read() else {
            return false;
        };
        let Some(surfaces) = self
            .data
            .locomotor_set
            .get_default_locomotor()
            .map(|loco| loco.get_legal_surfaces())
        else {
            return false;
        };
        if (surfaces & SURFACE_AIR) == 0 {
            return false;
        }
        !self.is_doing_ground_movement_for_owner(&owner)
    }

    pub(in crate::object::unit) fn set_path_from_waypoint(
        &mut self,
        waypoint: &Waypoint,
        group_offset: &Coord2D,
    ) -> Result<(), String> {
        let owner = self
            .native_owner()
            .ok_or_else(|| "unit owner no longer available".to_string())?;
        let start_pos = *owner
            .read()
            .map_err(|_| "unit owner lock poisoned".to_string())?
            .get_position();

        let terrain_owner_handle = crate::terrain::get_terrain_logic();
        let terrain = terrain_owner_handle
            .read()
            .map_err(|_| "terrain lock poisoned".to_string())?;

        self.destroy_path();

        // Build a chain following link 0 to match the classic path order.
        let mut visited = HashSet::new();
        let mut waypoints = Vec::new();
        let mut path_coords = vec![start_pos];
        let mut current = waypoint.clone();
        for _ in 0..=WAYPOINT_PATH_LIMIT {
            if !visited.insert(current.id) {
                break;
            }
            let next_id = current.get_link(0);
            let mut adjusted = current.clone();
            adjusted.position.x += group_offset.x;
            adjusted.position.y += group_offset.y;
            adjusted.position.z =
                terrain.get_ground_height(adjusted.position.x, adjusted.position.y, None);
            if next_id.is_none() {
                adjusted.position = the_ai()
                    .read()
                    .ok()
                    .and_then(|ai| ai.pathfinder())
                    .and_then(|pathfinder| {
                        pathfinder
                            .read()
                            .ok()
                            .map(|pf| pf.snap_position(&adjusted.position))
                    })
                    .unwrap_or(adjusted.position);
            }
            path_coords.push(adjusted.position);
            waypoints.push(adjusted);

            let Some(next_id) = next_id else {
                break;
            };
            let Some(next) = terrain.waypoints().by_id(next_id) else {
                break;
            };
            current = Waypoint::from_terrain(next);
        }

        let Some(last) = waypoints.last().map(|waypoint| waypoint.position) else {
            return Ok(());
        };

        self.data.requested_destination = last;
        self.data.planning_waypoint_count = 0;
        self.data.planning_waypoint_index = 0;
        self.data.executing_waypoint_queue = false;
        self.data.blocked_frames = 0;
        self.data.blocked_and_stuck = false;
        self.data.waiting_for_path = false;
        self.data.queue_for_path_frame = 0;
        self.data.path_timestamp = TheGameLogic::get_frame();
        self.set_current_path_snapshot_from_coords(&path_coords);

        Ok(())
    }

    pub(in crate::object::unit) fn is_waiting_for_path(&self) -> bool {
        self.data.is_waiting_for_path()
    }

    pub(in crate::object::unit) fn append_goal_position_to_path(
        &mut self,
        goal: &Coord3D,
    ) -> Result<(), String> {
        if self.data.current_path_snapshot.is_some() {
            self.append_current_path_snapshot_goal(goal);
        }
        Ok(())
    }

    pub(super) fn record_safe_path_request(&mut self, repulsor_id: ObjectID) {
        self.data.is_final_goal = false;
        self.data.is_attack_path = false;
        self.data.requested_victim_id = INVALID_ID;
        self.data.is_approach_path = false;
        self.data.is_safe_path = true;
        self.data.waiting_for_path = true;
        if repulsor_id != self.data.repulsor1 {
            self.data.repulsor2 = self.data.repulsor1;
        }
        self.data.repulsor1 = repulsor_id;
    }

    pub(in crate::object::unit) fn request_safe_path(
        &mut self,
        repulsor_id: ObjectID,
    ) -> Result<bool, String> {
        self.record_safe_path_request(repulsor_id);
        let now = TheGameLogic::get_frame();
        if self.data.path_timestamp > now.wrapping_sub(3) {
            self.set_queue_for_path_time(LOGICFRAMES_PER_SECOND * 2);
            return Ok(false);
        }
        self.set_queue_for_path_time(0);
        self.data.path_timestamp = now;
        Ok(true)
    }

    pub(in crate::object::unit) fn append_current_path_snapshot_goal(&mut self, goal: &Coord3D) {
        match self.data.current_path_snapshot.as_mut() {
            Some(path) => {
                path.append_node(goal, AiPathLayer::Ground);
            }
            None => self.set_current_path_snapshot_from_coords(&[*goal]),
        }
    }

    pub(in crate::object::unit) fn compute_quick_path(&mut self, destination: &Coord3D) -> bool {
        if !self.can_compute_quick_path() {
            return false;
        }
        if let Some(last) = self
            .data
            .current_path_snapshot
            .as_ref()
            .and_then(|path| path.get_last_node_position())
        {
            let dx = destination.x - last.x;
            let dy = destination.y - last.y;
            let dz = destination.z - self.data.requested_destination.z;
            if dx * dx + dy * dy + dz * dz < 0.25 {
                return true;
            }
        }
        self.install_direct_path_from_current_position(destination)
    }

    pub(in crate::object::unit) fn has_valid_locomotor_surfaces(&self) -> bool {
        self.data.has_valid_locomotor_surfaces()
    }

    pub(in crate::object::unit) fn queue_path_request_now(
        &self,
        destination: Coord3D,
    ) -> Result<(), String> {
        let request = self.build_classic_path_request(destination, false)?;

        let ai_store = the_ai();
        if let Ok(ai) = ai_store.read()
            && let Some(pathfinder) = ai.pathfinder()
        {
            pathfinder
                .write()
                .map_err(|_| "pathfinder lock poisoned".to_string())?
                .queue_for_path_request(request)
                .map_err(|err| err.to_string())?;
        }

        Ok(())
    }

    pub(in crate::object::unit) fn set_current_path_snapshot_from_coords(
        &mut self,
        path: &[Coord3D],
    ) {
        self.data.set_current_path_snapshot(path, &[], None)
    }

    pub(in crate::object::unit) fn set_ignore_collision_time(
        &mut self,
        duration_frames: UnsignedInt,
    ) {
        self.data.ignore_collisions_until =
            TheGameLogic::get_frame().saturating_add(duration_frames);
    }

    pub(in crate::object::unit) fn set_path_from_coords(
        &mut self,
        path: &[Coord3D],
    ) -> Result<(), String> {
        self.set_path_from_coords_with_layers(path, &[])
    }

    pub(in crate::object::unit) fn set_path_from_coords_with_layers(
        &mut self,
        path: &[Coord3D],
        layers: &[ClassicPathLayer],
    ) -> Result<(), String> {
        let last = self.install_path_snapshot(path, layers, None)?;
        if self.data.is_final_goal && self.is_doing_ground_movement() {
            let layer = Self::goal_layer_for_installed_path(&last, path, layers);
            self.update_goal_position(&last, layer)?;
        }
        Ok(())
    }

    fn install_path_snapshot(
        &mut self,
        path: &[Coord3D],
        layers: &[ClassicPathLayer],
        frame: Option<u32>,
    ) -> Result<Coord3D, String> {
        let last = *path
            .last()
            .ok_or("set_path_from_coords missing path points")?;
        let exact_destination = self
            .data
            .current_locomotor_is_ultra_accurate()
            .then_some(self.data.requested_destination);
        self.data.blocked_frames = 0;
        self.data.blocked_and_stuck = false;
        self.data.queue_for_path_frame = 0;
        self.data.path_timestamp = frame.unwrap_or_else(TheGameLogic::get_frame);
        self.data.movement_complete = false;
        self.data.locomotor_goal_type = 1;
        self.data.locomotor_goal_data = Coord3D::ZERO;
        if let Some(loco) = self.data.locomotor_set.get_active_mut() {
            loco.clear_path();
        }
        self.data
            .set_current_path_snapshot(path, layers, exact_destination);
        Ok(exact_destination.unwrap_or(last))
    }

    pub(in crate::object::unit) fn set_path_from_coords_with_pathfinder(
        &mut self,
        path: &[Coord3D],
        pathfinder: &mut PathfindingSystem,
    ) -> Result<(), String> {
        self.set_path_from_coords_with_pathfinder_at(path, &[], pathfinder, None)
    }

    pub(in crate::object::unit) fn set_path_from_coords_with_pathfinder_at(
        &mut self,
        path: &[Coord3D],
        layers: &[ClassicPathLayer],
        pathfinder: &mut PathfindingSystem,
        frame: Option<u32>,
    ) -> Result<(), String> {
        let last = self.install_path_snapshot(path, layers, frame)?;
        if frame.is_none() && self.data.is_final_goal && self.is_doing_ground_movement() {
            let layer = Self::goal_layer_for_installed_path(&last, path, layers);
            self.update_goal_position_with_pathfinder(&last, layer, pathfinder)?;
        }
        Ok(())
    }

    fn goal_layer_for_installed_path(
        last: &Coord3D,
        path: &[Coord3D],
        layers: &[ClassicPathLayer],
    ) -> PathfindLayerEnum {
        // C++ doPathfind reserves the exact layer returned on the last node.
        // Coordinate-only callers still resolve the destination against terrain.
        layers
            .last()
            .filter(|_| layers.len() == path.len())
            .map(|layer| PathfindLayerEnum::from_u32(*layer as u32))
            .unwrap_or_else(|| {
                TheTerrainLogic::get()
                    .map(|terrain| terrain.get_layer_for_destination(last))
                    .unwrap_or(PathfindLayerEnum::Ground)
            })
    }

    pub(in crate::object::unit) fn install_direct_path_from_current_position(
        &mut self,
        destination: &Coord3D,
    ) -> bool {
        self.install_direct_path_at(destination, TheGameLogic::get_frame())
    }

    pub(in crate::object::unit) fn install_direct_path_at(
        &mut self,
        destination: &Coord3D,
        frame: UnsignedInt,
    ) -> bool {
        let Some(owner) = self.native_owner() else {
            return false;
        };
        let Ok(owner) = owner.read() else {
            return false;
        };
        let points =
            generals_sim::pathfinding::quick_path_points(*owner.get_position(), *destination);
        drop(owner);
        self.data.blocked_frames = 0;
        self.data.blocked_and_stuck = false;
        self.data.waiting_for_path = false;
        self.data.queue_for_path_frame = 0;
        self.data.path_timestamp = frame;
        self.data.movement_complete = false;
        self.data.requested_destination = *destination;
        self.data.locomotor_goal_type = 1;
        self.data.locomotor_goal_data = Coord3D::ZERO;
        self.set_current_path_snapshot_from_coords(&points);
        true
    }

    pub(in crate::object::unit) fn build_classic_path_request(
        &self,
        destination: Coord3D,
        allow_partial: bool,
    ) -> Result<PathRequest, String> {
        let owner = self
            .native_owner()
            .ok_or_else(|| "unit owner no longer available".to_string())?;
        let object = owner
            .read()
            .map_err(|_| "unit base object lock poisoned".to_string())?;
        let surfaces = self
            .data
            .locomotor_set
            .get_active()
            .map(|loco| loco.get_legal_surfaces())
            .unwrap_or(crate::locomotor::SURFACE_GROUND);
        Ok(PathRequest {
            object_id: object.get_id(),
            from: *object.get_position(),
            to: destination,
            surfaces,
            is_crusher: object.get_crusher_level() > 0,
            unit_radius: object.get_geometry_info().get_major_radius(),
            allow_partial,
            move_allies: self.data.can_path_through_units,
            ignore_obstacle_id: (self.data.ignore_obstacle_id != INVALID_ID)
                .then_some(self.data.ignore_obstacle_id),
            is_human: false,
        })
    }
}
