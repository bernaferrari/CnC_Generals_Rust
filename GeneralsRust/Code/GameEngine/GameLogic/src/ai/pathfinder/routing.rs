//! Path queuing, search, construction, patching, and destination adjustment.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp`.

use super::Pathfinder;
use crate::ai::dual_world_registry_unavailable;
use crate::ai::pathfind_complete::{
    self, PathRequest as ClassicPathRequest, PathResult as ClassicPathResult,
};
use crate::common::{Coord3D, INVALID_ID, KindOf, ObjectID};
use crate::locomotor::LocomotorSet;
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;

fn build_adjustment_owner<'a>(
    object: &'a Object,
    locomotors: &LocomotorSet,
    destination: &Coord3D,
    ignored_obstacle: ObjectID,
    aircraft_goal_only: bool,
    is_human: bool,
) -> (
    u32,
    bool,
    f32,
    Option<ObjectID>,
    pathfind_complete::AdjustmentOwner<'a>,
) {
    let surfaces = locomotors.get_valid_surfaces();
    let is_crusher = object.get_crusher_level() > 0;
    let unit_radius = object
        .get_geometry_info()
        .get_bounding_circle_radius()
        .max(0.0);
    let from = *object.get_position();
    let ignored = Some(ignored_obstacle).filter(|id| *id != INVALID_ID);
    let owner = pathfind_complete::AdjustmentOwner {
        source: object,
        request: ClassicPathRequest {
            object_id: object.get_id(),
            from,
            to: *destination,
            surfaces,
            is_crusher,
            unit_radius,
            allow_partial: false,
            move_allies: false,
            ignore_obstacle_id: ignored,
            is_human,
        },
        aircraft_goal_only,
    };
    (surfaces, is_crusher, unit_radius, ignored, owner)
}

impl Pathfinder {
    /// C++ `Pathfinder::patchPath`.
    pub fn patch_path(
        &mut self,
        from: &Coord3D,
        original_waypoints: &[Coord3D],
        original_layers: &[generals_sim::pathfinding::PathfindLayerEnum],
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        blocked: bool,
        obj_id: ObjectID,
    ) -> ClassicPathResult {
        self.inner.patch_path(
            from,
            original_waypoints,
            original_layers,
            surfaces,
            is_crusher,
            unit_radius,
            blocked,
            obj_id,
        )
    }

    /// C++ `Pathfinder::getMoveAwayFromPath`.
    pub fn get_move_away_from_path(
        &mut self,
        from: &Coord3D,
        path_to_avoid: &[Coord3D],
        path_to_avoid2: Option<&[Coord3D]>,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        other_radius: f32,
    ) -> Option<Coord3D> {
        self.inner.get_move_away_from_path(
            from,
            path_to_avoid,
            path_to_avoid2,
            surfaces,
            is_crusher,
            unit_radius,
            other_radius,
        )
    }

    /// Full C++ `getMoveAwayFromPath` path result (waypoints + cost).
    pub fn get_move_away_from_path_result(
        &mut self,
        from: &Coord3D,
        path_to_avoid: &[Coord3D],
        path_to_avoid2: Option<&[Coord3D]>,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        other_radius: f32,
        obj_id: ObjectID,
        is_human: bool,
    ) -> ClassicPathResult {
        self.inner.get_move_away_from_path_result(
            from,
            path_to_avoid,
            path_to_avoid2,
            surfaces,
            is_crusher,
            unit_radius,
            other_radius,
            obj_id,
            is_human,
        )
    }

    /// C++ `Pathfinder::moveAllies`.
    pub fn move_allies(
        &mut self,
        obj_id: ObjectID,
        path_waypoints: &[Coord3D],
        path_layers: &[generals_sim::pathfinding::PathfindLayerEnum],
        blocked_by_ally: bool,
        unit_radius: f32,
    ) -> bool {
        self.inner.move_allies(
            obj_id,
            path_waypoints,
            path_layers,
            blocked_by_ally,
            unit_radius,
        )
    }

    /// Queue a pathfinding request (matches C++ Pathfinder::queueForPath).
    pub fn queue_for_path_request(&mut self, request: ClassicPathRequest) -> Result<(), String> {
        self.inner.queue_path_request(request)
    }

    #[cfg(test)]
    pub(crate) fn pending_path_request_count(&self) -> usize {
        self.inner.pending_path_request_count()
    }

    /// C++ `Pathfinder::queueForPath(ObjectID)`.
    pub fn queue_for_path(&mut self, object_id: ObjectID) -> bool {
        self.inner.queue_for_path(object_id)
    }

    pub fn find_path(
        &mut self,
        from: &Coord3D,
        to: &Coord3D,
        acceptable_surfaces: u32,
        is_crusher: bool,
    ) -> Option<Vec<Coord3D>> {
        let request = ClassicPathRequest {
            object_id: 0,
            from: *from,
            to: *to,
            surfaces: acceptable_surfaces,
            is_crusher,
            unit_radius: 0.0,
            allow_partial: false,
            move_allies: false,
            ignore_obstacle_id: None,
            is_human: false,
        };
        let result = self.inner.find_path(request);
        if result.success {
            Some(result.waypoints)
        } else {
            None
        }
    }

    pub fn find_path_for_locomotor(
        &mut self,
        obj: ObjectID,
        locomotor_set: &LocomotorSet,
        from: &Coord3D,
        to: &Coord3D,
    ) -> Option<Vec<Coord3D>> {
        // Wave 263: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        locomotor_set.get_default_locomotor()?;
        let surfaces = locomotor_set.get_valid_surfaces();
        let mut is_crusher = false;
        let mut unit_radius = 0.0;
        let mut move_allies = false;
        let mut ignore_obstacle_id = None;

        let _ = OBJECT_REGISTRY.with_object(obj, |obj_guard| {
            if obj_guard.get_crusher_level() > 0 {
                is_crusher = true;
            }
            unit_radius = obj_guard.get_geometry_info().get_major_radius();
            if let Some(ai) = obj_guard.get_ai_update_interface()
                && let Ok(ai_guard) = ai.lock()
            {
                move_allies = ai_guard.get_can_path_through_units();
                let ignored = ai_guard.get_ignored_obstacle_id();
                if ignored != INVALID_ID {
                    ignore_obstacle_id = Some(ignored);
                }
            }
        });

        let request = ClassicPathRequest {
            object_id: obj,
            from: *from,
            to: *to,
            surfaces,
            is_crusher,
            unit_radius,
            allow_partial: false,
            move_allies,
            ignore_obstacle_id,
            is_human: false,
        };
        let result = self.inner.find_path(request);
        if result.success {
            Some(result.waypoints)
        } else {
            None
        }
    }

    pub fn find_path_result(&mut self, request: ClassicPathRequest) -> ClassicPathResult {
        self.inner.find_path(request)
    }

    pub fn find_closest_path_result(&mut self, request: ClassicPathRequest) -> ClassicPathResult {
        self.inner.find_closest_path(request)
    }

    /// C++ `Pathfinder::buildGroundPath`.
    pub fn build_ground_path(
        &mut self,
        from: &Coord3D,
        grid_path: &[generals_sim::pathfinding::GridCoord],
        is_crusher: bool,
        center: bool,
        path_diameter: i32,
    ) -> ClassicPathResult {
        self.inner
            .build_ground_path(from, grid_path, is_crusher, center, path_diameter)
    }

    /// C++ `Pathfinder::buildHierachicalPath`.
    pub fn build_hierarchical_path(
        &mut self,
        from: &Coord3D,
        grid_path: &[generals_sim::pathfinding::GridCoord],
    ) -> ClassicPathResult {
        self.inner.build_hierarchical_path(from, grid_path)
    }

    /// C++ `Pathfinder::getAircraftPath`.
    pub fn get_aircraft_path(
        &self,
        from: &Coord3D,
        to: &Coord3D,
        check_clips: bool,
        avoid_object: ObjectID,
    ) -> ClassicPathResult {
        self.inner
            .get_aircraft_path(from, to, check_clips, avoid_object)
    }

    /// C++ `Pathfinder::checkForPossible`.
    pub fn check_for_possible(
        &self,
        is_crusher: bool,
        from_zone: u16,
        center: bool,
        surfaces: u32,
        cell_x: i32,
        cell_y: i32,
        layer: generals_sim::pathfinding::PathfindLayerEnum,
        dest: &mut Coord3D,
        starting_in_obstacle: bool,
        terrain_height: impl FnOnce(f32, f32, crate::common::PathfindLayerEnum) -> f32,
    ) -> bool {
        self.inner.check_for_possible(
            is_crusher,
            from_zone,
            center,
            surfaces,
            cell_x,
            cell_y,
            layer,
            dest,
            starting_in_obstacle,
            terrain_height,
        )
    }

    /// C++ `Pathfinder::findAttackPath` with simple range circle.
    pub fn find_attack_path_range(
        &mut self,
        from: &Coord3D,
        victim_pos: &Coord3D,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        attack_range: f32,
        obj_id: ObjectID,
        check_los: bool,
    ) -> ClassicPathResult {
        self.inner.find_attack_path_range(
            from,
            victim_pos,
            surfaces,
            is_crusher,
            unit_radius,
            attack_range,
            obj_id,
            check_los,
        )
    }

    pub fn find_safe_path_result(
        &mut self,
        request: ClassicPathRequest,
        repulsor_pos1: &Coord3D,
        repulsor_pos2: &Coord3D,
        repulsor_radius: f32,
    ) -> ClassicPathResult {
        self.inner
            .find_safe_path(request, repulsor_pos1, repulsor_pos2, repulsor_radius)
    }

    /// C++ `Pathfinder::adjustDestination` with the driving AI's policy.
    pub(crate) fn adjust_destination_with_observations(
        &self,
        obj: &Object,
        locomotor_set: &LocomotorSet,
        dest: &mut Coord3D,
        ignore_obstacle_id: ObjectID,
        aircraft_goal_only: bool,
        is_human: bool,
        observations: Option<&pathfind_complete::PathfindObservations<'_>>,
    ) -> bool {
        if obj.is_kind_of(KindOf::Projectile) {
            return true;
        }
        let (surfaces, is_crusher, unit_radius, ignored, owner) = build_adjustment_owner(
            obj,
            locomotor_set,
            dest,
            ignore_obstacle_id,
            aircraft_goal_only,
            is_human,
        );
        self.inner.adjust_destination_from_with_observations(
            Some(&owner.request.from),
            surfaces,
            is_crusher,
            dest,
            unit_radius,
            ignored,
            observations,
            Some(&owner),
        )
    }

    /// C++ `Pathfinder::adjustTargetDestination` — spiral fire-position snap.
    ///
    /// `in_range(goal)` should match weapon `isGoalPosWithinAttackRange`.
    pub fn adjust_target_destination(
        &self,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        dest: &mut Coord3D,
        in_range: impl Fn(&Coord3D) -> bool,
    ) -> bool {
        self.adjust_target_destination_for(surfaces, is_crusher, unit_radius, None, dest, in_range)
    }

    /// C++ `adjustTargetDestination` with seeker id so own goalAircraft is kept.
    pub fn adjust_target_destination_for(
        &self,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        ignore_id: Option<ObjectID>,
        dest: &mut Coord3D,
        in_range: impl Fn(&Coord3D) -> bool,
    ) -> bool {
        self.inner.adjust_target_destination(
            dest,
            unit_radius,
            surfaces,
            is_crusher,
            ignore_id,
            in_range,
        )
    }

    /// C++ `Pathfinder::adjustToLandingDestination`.
    pub fn adjust_to_landing_destination(&self, obj: &Object, dest: &mut Coord3D) -> bool {
        let from = *obj.get_position();
        let unit_radius = obj
            .get_geometry_info()
            .get_bounding_circle_radius()
            .max(0.0);
        self.inner
            .adjust_to_landing_destination_for(&from, dest, unit_radius, obj.get_id())
    }

    pub(crate) fn adjust_exit_destination_with_observations(
        &self,
        object: &Object,
        locomotors: &LocomotorSet,
        ignored_obstacle: ObjectID,
        aircraft_goal_only: bool,
        destination: &mut Coord3D,
        observations: &pathfind_complete::PathfindObservations<'_>,
    ) -> bool {
        self.adjust_possible_destination_for_object(
            object,
            locomotors,
            ignored_obstacle,
            aircraft_goal_only,
            destination,
            Some(observations),
        )
    }

    pub(crate) fn adjust_possible_destination_for_object(
        &self,
        object: &Object,
        locomotors: &LocomotorSet,
        ignored_obstacle: ObjectID,
        aircraft_goal_only: bool,
        destination: &mut Coord3D,
        observations: Option<&pathfind_complete::PathfindObservations<'_>>,
    ) -> bool {
        let (surfaces, is_crusher, unit_radius, _ignored, owner) = build_adjustment_owner(
            object,
            locomotors,
            destination,
            ignored_obstacle,
            aircraft_goal_only,
            false,
        );
        self.inner.adjust_to_possible_destination_with_observations(
            object.get_position(),
            destination,
            surfaces,
            is_crusher,
            unit_radius,
            observations,
            &owner,
        )
    }

    /// C++ `Pathfinder::findGroundPath` used by `AIGroup::friend_computeGroundPath`.
    pub fn find_group_ground_path(
        &mut self,
        from: &Coord3D,
        to: &Coord3D,
        diameter_cells: i32,
    ) -> Option<Vec<Coord3D>> {
        let cell = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        let radius = diameter_cells.max(1) as f32 * cell * 0.5;
        let result = self.inner.find_ground_path(
            *from,
            *to,
            pathfind_complete::SURFACE_GROUND,
            false,
            radius,
            false,
            false,
            None,
        );
        if result.success && result.waypoints.len() >= 2 {
            Some(result.waypoints)
        } else {
            None
        }
    }

    /// C++ `Pathfinder::moveAlliesAwayFromDestination`.
    pub fn move_allies_away_from_destination(
        &self,
        obj: &Object,
        destination: &Coord3D,
    ) -> Vec<ObjectID> {
        let from = *obj.get_position();
        self.move_allies_away_from_destination_for(obj.get_id(), &from, destination)
    }

    /// Host-facing `moveAlliesAwayFromDestination` (id + from/dest).
    /// Same leftover occupancy walk as the Object wrapper.
    pub fn move_allies_away_from_destination_for(
        &self,
        obj_id: ObjectID,
        from: &Coord3D,
        destination: &Coord3D,
    ) -> Vec<ObjectID> {
        self.inner
            .move_allies_away_from_destination(obj_id, from, destination)
    }

    /// C++ `Pathfinder::tightenPath`.
    pub fn tighten_path(
        &self,
        obj: &Object,
        locomotor_set: &LocomotorSet,
        from: &mut Coord3D,
        to: &Coord3D,
    ) {
        let surfaces = locomotor_set.get_valid_surfaces();
        let is_crusher = obj.get_crusher_level() > 0;
        let unit_radius = obj
            .get_geometry_info()
            .get_bounding_circle_radius()
            .max(0.0);
        self.inner
            .tighten_path(from, to, surfaces, is_crusher, unit_radius, None);
    }

    /// C++ `Pathfinder::pathDestination`.
    pub fn path_destination(
        &self,
        dest: &mut Coord3D,
        group_dest: &Coord3D,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        is_human: bool,
    ) -> bool {
        self.inner.path_destination(
            dest,
            group_dest,
            surfaces,
            is_crusher,
            unit_radius,
            is_human,
        )
    }
}
