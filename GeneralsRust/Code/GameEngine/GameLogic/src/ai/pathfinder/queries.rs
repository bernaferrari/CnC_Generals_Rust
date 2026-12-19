//! Read-only pathfinder queries: zone connectivity, LOS, cell inspection, and snapping.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp`.

use std::collections::HashSet;

use generals_sim::pathfinding::{GridCoord, PathfindCellType, PathfindLayerEnum};

use super::Pathfinder;
use crate::ai::{pathfind_complete, the_ai};
use crate::common::{Coord3D, ICoord2D, INVALID_ID, ObjectID};
use crate::locomotor::{Locomotor, LocomotorSet};
use crate::object::Object;

impl Pathfinder {
    /// C++ `Pathfinder::updateLayer` bridge interaction demotion.
    pub fn update_layer_for_object(
        &self,
        desired_layer: PathfindLayerEnum,
        interacts_with_bridge_layer: bool,
    ) -> PathfindLayerEnum {
        self.inner
            .update_layer_for_object(desired_layer, interacts_with_bridge_layer)
    }

    /// C++ `Pathfinder::findBrokenBridge` (AIPathfind.cpp).
    ///
    /// Compute effective terrain zones at from/to; if equal, no bridge is the
    /// blocker. Else scan destroyed pathfind layers whose `connectsZones` links
    /// zone1↔zone2 and return that layer's bridge object id.
    pub fn find_broken_bridge(
        &self,
        _locomotor_set: &LocomotorSet,
        from: &Coord3D,
        to: &Coord3D,
    ) -> Option<ObjectID> {
        // C++: zone compare via zone manager (not clientSafeQuickDoesPathExist —
        // that rejects cliffs/obstacles and is a different gate).
        // C++ m_layers[i].isDestroyed() && connectsZones(zone1, zone2).
        self.inner.find_broken_bridge_layer(from, to)
    }

    /// C++ `Pathfinder::clientSafeQuickDoesPathExist` — zone connectivity only.
    pub fn client_safe_quick_does_path_exist(
        &self,
        locomotor_set: &LocomotorSet,
        from: &Coord3D,
        to: &Coord3D,
    ) -> bool {
        let surfaces = locomotor_set.get_valid_surfaces();
        self.inner
            .client_safe_quick_does_path_exist(surfaces, from, to)
    }

    /// Zone-based quick path that ignores one obstacle for destination validity.
    ///
    /// C++ `clientSafeQuickDoesPathExist` has no ignore variant; this keeps the
    /// host helper but uses the same zone connectivity core (not A*).
    pub fn client_safe_quick_does_path_exist_with_ignore(
        &self,
        locomotor_set: &LocomotorSet,
        from: &Coord3D,
        to: &Coord3D,
        ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        let surfaces = locomotor_set.get_valid_surfaces();
        if !self
            .inner
            .valid_movement_position(surfaces, false, to, ignore_obstacle_id)
        {
            return false;
        }
        if self.inner.get_cell_type(to) == Some(PathfindCellType::Cliff) {
            return false;
        }
        // Zone connectivity only — independent of the ignored unit.
        self.inner.zones_connected_for_surfaces(surfaces, from, to)
    }

    /// C++ `Pathfinder::clientSafeQuickDoesPathExistForUI` — terrain zones only.
    pub fn client_safe_quick_does_path_exist_for_ui(
        &self,
        locomotor_set: &LocomotorSet,
        from: &Coord3D,
        to: &Coord3D,
    ) -> bool {
        let surfaces = locomotor_set.get_valid_surfaces();
        self.inner
            .client_safe_quick_does_path_exist_for_ui(surfaces, from, to)
    }

    /// C++ `Pathfinder::slowDoesPathExist` — full A* with optional ignore obstacle.
    pub fn slow_does_path_exist(
        &mut self,
        obj: &Object,
        from: &Coord3D,
        to: &Coord3D,
        ignore_object: Option<ObjectID>,
    ) -> bool {
        let Some(ai) = obj.get_ai_update_interface() else {
            return false;
        };
        let Ok(ai_guard) = ai.lock() else {
            return false;
        };
        let Some(loco_set) = ai_guard.get_locomotor_set_clone() else {
            return false;
        };
        let surfaces = loco_set.get_valid_surfaces();
        let is_crusher = obj.get_crusher_level() > 0;
        self.inner.slow_does_path_exist_ex(
            from,
            to,
            surfaces,
            is_crusher,
            ignore_object,
            obj.get_id(),
        )
    }

    pub fn is_line_passable_for_surfaces(
        &self,
        from: &Coord3D,
        to: &Coord3D,
        surfaces: u32,
        ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        self.inner
            .is_line_passable_for_surfaces(from, to, surfaces, ignore_obstacle_id)
    }

    pub(crate) fn is_line_passable_on_layer_with_cells(
        &self,
        from: &Coord3D,
        to: &Coord3D,
        surfaces: u32,
        layer: PathfindLayerEnum,
        cells: Option<&HashSet<GridCoord>>,
    ) -> bool {
        self.inner
            .is_line_passable_on_layer_with_cells(from, to, surfaces, layer, cells)
    }

    /// C++ path-following passability using the layer recorded on the active path node.
    pub fn is_line_passable_for_surfaces_on_layer(
        &self,
        from: &Coord3D,
        to: &Coord3D,
        surfaces: u32,
        layer: PathfindLayerEnum,
        ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        self.inner.is_line_passable_for_surfaces_on_layer(
            from,
            to,
            surfaces,
            layer,
            ignore_obstacle_id,
        )
    }

    /// C++ `Pathfinder::segmentIntersectsTallBuilding`.
    pub fn segment_intersects_tall_building(
        &self,
        from: &Coord3D,
        to: &mut Coord3D,
        ignore_building: ObjectID,
        insert1: &mut Coord3D,
        insert2: &mut Coord3D,
        insert3: &mut Coord3D,
    ) -> bool {
        self.inner.segment_intersects_tall_building(
            from,
            to,
            ignore_building,
            insert1,
            insert2,
            insert3,
        )
    }

    /// C++ `Pathfinder::circleClipsTallBuilding`.
    pub fn circle_clips_tall_building(
        &self,
        from: &Coord3D,
        to: &Coord3D,
        circle_radius: f32,
        ignore_building: ObjectID,
        adjust_to: &mut Coord3D,
    ) -> bool {
        self.inner
            .circle_clips_tall_building(from, to, circle_radius, ignore_building, adjust_to)
    }

    /// C++ `getSlaverID` — SlavedUpdate / MobMemberSlavedUpdate slaver.
    pub(in crate::ai) fn object_slaver_id(obj: &Object) -> ObjectID {
        obj.with_slaved_update_interface(|s| s.slaver_id())
            .flatten()
            .unwrap_or(INVALID_ID)
    }

    /// C++ `Pathfinder::isViewBlockedByObstacle`.
    pub fn is_view_blocked_by_obstacle(&self, obj: &Object, obj_other: &Object) -> bool {
        if obj_other.is_significantly_above_terrain() {
            return false; // no LOS check to flying objects
        }
        self.is_attack_view_blocked_by_obstacle(
            obj,
            obj.get_position(),
            Some(obj_other),
            obj_other.get_position(),
        )
    }

    /// C++ `Pathfinder::isAttackViewBlockedByObstacle` (AIPathfind.cpp:9360-9430).
    pub fn is_attack_view_blocked_by_obstacle(
        &self,
        attacker: &Object,
        attacker_pos: &Coord3D,
        victim: Option<&Object>,
        victim_pos: &Coord3D,
    ) -> bool {
        let attack_uses_los = the_ai()
            .read()
            .ok()
            .map(|ai| ai.get_ai_data().attack_uses_line_of_sight)
            .unwrap_or(false);
        self.is_attack_view_blocked_with_observations(
            attacker,
            attacker_pos,
            victim,
            victim_pos,
            attack_uses_los,
            &mut || {
                let weapon = attacker
                    .get_current_weapon()
                    .expect("attack LOS terrain query requires current weapon")
                    .0;
                Ok(match victim {
                    Some(victim) => weapon.is_clear_goal_firing_line_of_sight_terrain(
                        attacker.get_id(),
                        attacker_pos,
                        victim.get_id(),
                    ),
                    None => weapon.is_clear_goal_firing_line_of_sight_terrain_pos(
                        attacker.get_id(),
                        attacker_pos,
                        victim_pos,
                    ),
                })
            },
        )
        .expect("standalone attack LOS observations are infallible")
    }

    /// ID-first LOS obstacle check; delegates to classic PathfindingSystem.
    pub fn is_attack_view_blocked_by_obstacle_ids(
        &self,
        attacker_id: ObjectID,
        attacker_pos: &Coord3D,
        victim_id: Option<ObjectID>,
        victim_pos: &Coord3D,
    ) -> bool {
        self.inner.is_attack_view_blocked_by_obstacle(
            attacker_id,
            attacker_pos,
            victim_id,
            victim_pos,
        )
    }

    /// C++ `Pathfinder::validMovementTerrain`.
    pub(crate) fn valid_movement_terrain_for_locomotor(
        &self,
        layer: PathfindLayerEnum,
        locomotor: &Locomotor,
        position: &Coord3D,
    ) -> bool {
        self.inner
            .valid_movement_terrain(layer, locomotor.get_legal_surfaces(), position)
    }

    pub fn valid_movement_terrain(
        &self,
        layer: PathfindLayerEnum,
        locomotor_set: &LocomotorSet,
        pos: &Coord3D,
    ) -> bool {
        let surfaces = locomotor_set.get_valid_surfaces();
        self.inner.valid_movement_terrain(layer, surfaces, pos)
    }

    pub fn valid_movement_position(
        &self,
        locomotor_set: &LocomotorSet,
        is_crusher: bool,
        pos: &Coord3D,
        ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        let surfaces = locomotor_set.get_valid_surfaces();
        self.inner
            .valid_movement_position(surfaces, is_crusher, pos, ignore_obstacle_id)
    }

    pub fn valid_movement_position_for_surfaces(
        &self,
        surfaces: u32,
        is_crusher: bool,
        pos: &Coord3D,
        ignore_obstacle_id: Option<ObjectID>,
    ) -> bool {
        self.inner
            .valid_movement_position(surfaces, is_crusher, pos, ignore_obstacle_id)
    }

    /// C++ `Pathfinder::snapClosestGoalPosition` with the driving AI's state.
    pub(crate) fn snap_closest_goal_position_with_observations(
        &self,
        obj: &Object,
        locomotor_set: &LocomotorSet,
        pos: &mut Coord3D,
        ignore_obstacle_id: Option<ObjectID>,
        aircraft_goal_only: Option<bool>,
        observations: Option<&pathfind_complete::PathfindObservations<'_>>,
    ) {
        self.inner.snap_closest_goal_position_with_owner(
            locomotor_set.get_valid_surfaces(),
            obj.get_crusher_level() > 0,
            pos,
            obj.get_geometry_info()
                .get_bounding_circle_radius()
                .max(0.0),
            obj.get_id(),
            ignore_obstacle_id,
            aircraft_goal_only,
            Some(obj),
            observations,
        );
    }

    /// C++ `Pathfinder::snapPosition(Object*, Coord3D*)`.
    pub fn snap_position_for_object(&self, obj: &Object, pos: &mut Coord3D) {
        let unit_radius = obj
            .get_geometry_info()
            .get_bounding_circle_radius()
            .max(0.0);
        *pos = self.inner.snap_position_for_radius(pos, unit_radius);
    }

    pub fn snap_position(&self, pos: &Coord3D) -> Coord3D {
        self.inner.snap_position(pos)
    }

    pub fn snap_position_for_radius(&self, pos: &Coord3D, unit_radius: f32) -> Coord3D {
        self.inner.snap_position_for_radius(pos, unit_radius)
    }

    /// C++ `Pathfinder::goalPosition`.
    pub fn goal_position_for_unit(
        &self,
        unit_id: ObjectID,
        unit_radius: f32,
        out: &mut Coord3D,
    ) -> bool {
        self.inner.goal_position(unit_id, unit_radius, out)
    }

    pub(crate) fn goal_position_for_cell_with_observations(
        &self,
        cell: ICoord2D,
        unit_radius: f32,
        out: &mut Coord3D,
        observations: &pathfind_complete::PathfindObservations<'_>,
    ) -> bool {
        self.inner.goal_position_for_cell_with_observations(
            cell,
            unit_radius,
            out,
            Some(observations),
        )
    }

    /// C++ `Pathfinder::getCell(LAYER_GROUND, pos)->getType()` via world position.
    /// Ground A* grid; cell index uses `GridCoord::from_world` (floor).
    pub fn get_cell_type_at(&self, pos: &Coord3D) -> Option<PathfindCellType> {
        self.inner.get_cell_type(pos)
    }

    /// C++ `Pathfinder::getCell(layer, REAL_TO_INT(x/SIZE), REAL_TO_INT(y/SIZE))`.
    ///
    /// Truncate-toward-zero cell indices. Non-Ground looks up BridgeLayer;
    /// missing cell → `None` (diesOnBadLand treats as `CELL_IMPASSABLE`).
    pub fn get_cell_type_at_layer(
        &self,
        pos: &Coord3D,
        layer: PathfindLayerEnum,
    ) -> Option<PathfindCellType> {
        self.inner.get_cell_type_at_layer(pos, layer)
    }

    /// C++ `AIStates.cpp:1810-1814`: `getCell(layer, cellX, cellY)->getType() == CELL_CLIFF && !getPinched()`.
    pub fn is_unpinched_cliff_at_layer(&self, pos: &Coord3D, layer: PathfindLayerEnum) -> bool {
        self.inner.is_unpinched_cliff_at_layer(pos, layer)
    }

    /// `getCell(layer, REAL_TO_INT(x/SIZE), REAL_TO_INT(y/SIZE))->getType() == CELL_CLEAR`
    /// (the check used by FPF_CLEAR_CELLS_ONLY and BuildAssistant clear-path).
    pub fn is_cell_clear_at(&self, pos: &Coord3D, layer: crate::common::PathfindLayerEnum) -> bool {
        self.inner
            .get_cell_type_at_layer(pos, PathfindLayerEnum::from_u32(layer as u32))
            == Some(PathfindCellType::Clear)
    }

    /// C++ `Pathfinder::getCell(layer, cellX, cellY)->getType()`.
    pub fn get_cell_type_at_cell(
        &self,
        layer: PathfindLayerEnum,
        cell_x: i32,
        cell_y: i32,
    ) -> Option<PathfindCellType> {
        self.inner.get_cell_type_at_cell(layer, cell_x, cell_y)
    }

    pub fn is_line_clear_between(&self, from: &Coord3D, to: &Coord3D) -> bool {
        self.inner.is_line_clear_between(from, to)
    }
}
