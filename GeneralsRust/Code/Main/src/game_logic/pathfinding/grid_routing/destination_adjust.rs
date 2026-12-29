//! Destination adjustment spirals, zone reachability adjustment, and group cost adjustment.
use super::*;

impl PathfindingGrid {
    /// C++ `Pathfinder::adjustDestination` spiral (AIPathfind.cpp:5331-5407).
    pub fn adjust_destination(
        &self,
        dest: GridPos,
        surfaces: u32,
        is_crusher: bool,
        max_cells: i32,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<GridPos> {
        self.adjust_destination_ex(
            dest,
            surfaces,
            is_crusher,
            max_cells,
            None,
            if is_crusher { 1 } else { 0 },
            ground_source,
        )
    }

    pub fn adjust_destination_ex(
        &self,
        dest: GridPos,
        surfaces: u32,
        is_crusher: bool,
        max_cells: i32,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<GridPos> {
        self.adjust_destination_on_layer(
            dest,
            surfaces,
            is_crusher,
            max_cells,
            seeker_player,
            crusher_level,
            PathfindLayerEnum::Ground,
            ground_source,
        )
    }

    /// C++ `adjustDestination` spiral on `layer` (`getCell(layer, i, j)`).
    pub fn adjust_destination_on_layer(
        &self,
        dest: GridPos,
        surfaces: u32,
        is_crusher: bool,
        max_cells: i32,
        seeker_player: Option<u32>,
        crusher_level: u8,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<GridPos> {
        destination_spiral(self.clamp_pos(dest), max_cells).find(|&cell| {
            self.destination_cell_ok(
                cell,
                surfaces,
                is_crusher,
                seeker_player,
                crusher_level,
                layer,
                ground_source,
            )
        })
    }

    fn possible_zone(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
    ) -> Option<u16> {
        if !self.is_valid_pos(cell)
            || matches!(
                self.resolved_cell_type(layer, cell),
                PathfindCellType::Impassable
                    | PathfindCellType::Obstacle
                    | PathfindCellType::BridgeImpassable
            )
        {
            return None;
        }
        Some(self.get_effective_zone(surfaces, is_crusher, self.path_zone_on_layer(cell, layer)))
    }

    /// C++ `Pathfinder::checkForPossible` (AIPathfind.cpp:5489-5504).
    pub fn check_for_possible(
        &self,
        is_crusher: bool,
        from_zone: u16,
        center: bool,
        surfaces: u32,
        cell: GridPos,
        layer: PathfindLayerEnum,
        dest: &mut Vec3,
        starting_in_obstacle: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let Some(mut zone) = self.possible_zone(cell, layer, surfaces, is_crusher) else {
            return false;
        };
        if starting_in_obstacle {
            zone = self.terrain_zone_equiv(zone);
        }
        if from_zone != zone {
            return false;
        }
        *dest = self.adjust_coord_to_cell_on_layer(cell, center, layer, ground_source);
        true
    }

    /// Pathfinder::checkForAdjust (AIPathfind.cpp:5177-5226). Flying MoveTo
    /// and factory rallies use the same spiral and the entire unit footprint.
    pub(in crate::game_logic) fn adjust_destination_for_object(
        &self,
        mover: &Object,
        objects: HostObjectRead<'_>,
        dest: Vec3,
        ground: &PathfindingGround<'_>,
    ) -> Option<Vec3> {
        self.adjust_destination_where(mover, objects, dest, ground, |_| true)
    }

    // A final parked pose can have stricter clearance than a transit cell.
    // Reject such cells inside the same spiral, before reserving any goal.
    pub(in crate::game_logic) fn adjust_destination_where(
        &self,
        mover: &Object,
        objects: HostObjectRead<'_>,
        dest: Vec3,
        ground: &PathfindingGround<'_>,
        accepts: impl Fn(Vec3) -> bool,
    ) -> Option<Vec3> {
        let (radius, centered) = Self::radius_and_center(
            mover.geometry_info().bounding_circle_radius(),
            self.grid_size,
        );
        let layer = self.layer_for_destination(dest, ground);
        let human = mover
            .owner_player_id
            .and_then(|id| objects.controller_is_human(id))
            .unwrap_or(true);
        let aircraft = mover.is_kind_of(crate::game_logic::KindOf::Aircraft);
        let surfaces = if mover.motion.locomotor.locomotor_surfaces == 0 {
            SURFACE_GROUND
        } else {
            mover.motion.locomotor.locomotor_surfaces
        };
        let reachable = |from, to| self.quick_path_exists_with_ground(from, to, surfaces, ground);
        let origin = mover.get_position();
        let requested_reachable = aircraft || reachable(origin, dest);
        let candidate = |cell| {
            if !self.is_valid_pos(cell) || (human && !self.in_logical_extent(cell)) {
                return None;
            }
            let (actual_layer, cell_type) = self.path_cell_on_layer(cell, layer);
            if cell_type == PathfindCellType::Cliff
                || !self.check_destination_for_object(cell, layer, radius, centered, mover, objects)
            {
                return None;
            }
            let adjusted = self.adjust_coord_to_cell_on_layer(cell, centered, actual_layer, ground);
            if !accepts(adjusted) {
                return None;
            }
            // When the requested point itself is inaccessible, keep candidates
            // reachable from that point as well (a factory can start in an obstacle).
            (aircraft
                || reachable(origin, adjusted)
                || (!requested_reachable && reachable(dest, adjusted)))
            .then_some(adjusted)
        };
        let seed = self.clamp_pos(self.cell_for_unit_position(dest, centered));
        destination_spiral(seed, DESTINATION_BUDGET).find_map(candidate)
    }

    /// Resolve the C++ checkDestination receiver from the object for this call.
    pub fn adjust_to_possible_destination_for_object(
        &self,
        obj: &Object,
        objects: HostObjectRead<'_>,
        start: Vec3,
        dest: &mut Vec3,
        surfaces: u32,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        // The receiver and relationship owner must belong to the same world.
        // IDs alone are not unique across independent sessions.
        if !objects
            .lookup(&obj.id)
            .is_some_and(|live| std::ptr::eq(live, obj))
            || objects.relationship(obj, obj).is_none()
        {
            return false;
        }
        let source_layer = PathfindLayerEnum::from_u32(obj.motion.pathfind_layer as u32);
        let is_crusher = obj.motion.collision.crusher_level > 0;
        let (radius, center_in_cell) =
            Self::radius_and_center(obj.geometry_info().bounding_circle_radius(), self.grid_size);
        // C++: if (!center) adjustDest += PATHFIND_CELL_SIZE_F/2 before worldToCell.
        let mut adjust_dest = *dest;
        if !center_in_cell {
            let half = self.grid_size * 0.5;
            adjust_dest.x += half;
            adjust_dest.z += half;
        }
        // worldToCell floors before checking the pathfinding extent.
        let goal_cell = self.cell_for_unit_position(adjust_dest, true);
        if !self.is_valid_pos(goal_cell) {
            return false;
        }
        let destination_layer = self.layer_for_destination(*dest, ground_source);
        // getClippedCell resolves the object's own layer and clips its position.
        let start_cell = self.clamp_pos(self.world_to_grid(start));
        let start_zone = self.path_zone_on_layer(start_cell, source_layer);
        let starting_in_obstacle =
            self.resolved_cell_type(source_layer, start_cell) == PathfindCellType::Obstacle;
        let terrain_zones = starting_in_obstacle.then(|| self.terrain_path_zone_equivalences());
        let terrain_zone = |zone: u16| {
            terrain_zones
                .as_ref()
                .and_then(|zones| zones.get(zone as usize))
                .copied()
                .unwrap_or(zone)
        };
        let mut source_zone = self.get_effective_zone(surfaces, is_crusher, start_zone);
        if starting_in_obstacle {
            source_zone = self.get_effective_zone(surfaces, is_crusher, terrain_zone(source_zone));
        }
        let goal_zone = self.get_effective_zone(
            surfaces,
            is_crusher,
            self.path_zone_on_layer(goal_cell, destination_layer),
        );
        let fits = |cell| {
            self.check_destination_for_object(
                cell,
                destination_layer,
                radius,
                center_in_cell,
                obj,
                objects,
            )
        };
        // A valid seed keeps the precise requested coordinates, even in zone zero.
        if source_zone == goal_zone && fits(goal_cell) {
            return true;
        }
        destination_spiral(goal_cell, DESTINATION_BUDGET)
            .skip(1)
            .any(|cell| {
                let Some(zone) = self.possible_zone(cell, destination_layer, surfaces, is_crusher)
                else {
                    return false;
                };
                if source_zone != terrain_zone(zone) {
                    return false;
                }
                // checkForPossible writes before checkDestination. The last
                // rejected point remains observable when no footprint fits.
                *dest = self.adjust_coord_to_cell_on_layer(
                    cell,
                    center_in_cell,
                    destination_layer,
                    ground_source,
                );
                fits(cell)
            })
    }

    /// C++ `checkForAdjust` groupDest tighten + `checkPathCost` gate, then
    /// spiral. Falls back to simple `adjustDestination` when the group
    /// cost check rejects every candidate (AIPathfind.cpp:5210-5403).
    pub fn adjust_destination_for_group(
        &self,
        dest: GridPos,
        group_dest: GridPos,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<GridPos> {
        let seed = self.clamp_pos(dest);
        let allowed = |cell| {
            self.destination_cell_ok(
                cell,
                surfaces,
                is_crusher,
                seeker_player,
                crusher_level,
                layer,
                ground_source,
            )
        };
        let group = self.grid_to_world(group_dest, ground_source);
        let mut first_allowed = None;
        let reachable = destination_spiral(seed, DESTINATION_BUDGET).find(|&cell| {
            if !allowed(cell) {
                return false;
            }
            // The ungrouped fallback would search the same cells in the
            // same order. Retain its first match instead of walking twice.
            first_allowed.get_or_insert(cell);
            let mut adjusted = self.grid_to_world(cell, ground_source);
            self.tighten_path(
                &mut adjusted,
                group,
                surfaces,
                is_crusher,
                seeker_player,
                crusher_level,
                layer,
                ground_source,
            );
            let cost = self.check_path_cost(surfaces, is_crusher, group, adjusted);
            let distance = (group.x - adjusted.x).abs() + (group.z - adjusted.z).abs();
            !(cost > 0.0 && 1.4 * distance < cost)
        });
        reachable.or(first_allowed)
    }
}
