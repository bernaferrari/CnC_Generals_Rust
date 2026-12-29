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
        let origin = self.clamp_pos(dest);
        if self.destination_cell_ok(
            origin,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        ) {
            return Some(origin);
        }
        let mut i = origin.x;
        let mut j = origin.y;
        let mut delta = 1;
        let mut limit = max_cells.max(1);
        while limit > 0 {
            for _ in 0..delta {
                i += 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.destination_cell_ok(
                    c,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            for _ in 0..delta {
                j += 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.destination_cell_ok(
                    c,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            delta += 1;
            for _ in 0..delta {
                i -= 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.destination_cell_ok(
                    c,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            for _ in 0..delta {
                j -= 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.destination_cell_ok(
                    c,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            delta += 1;
        }
        None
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
        if !self.is_valid_pos(cell) {
            return false;
        }
        if matches!(
            self.resolved_cell_type(layer, cell),
            PathfindCellType::Impassable
                | PathfindCellType::Obstacle
                | PathfindCellType::BridgeImpassable
        ) {
            return false;
        }
        let z = self.path_zone_on_layer(cell, layer);
        let mut z2 = self.get_effective_zone(surfaces, is_crusher, z);
        // Leftover `get_effective_terrain_zone` when starting in an obstacle.
        if starting_in_obstacle {
            z2 = self.terrain_zone_equiv(z2);
        }
        if from_zone != z2 {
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
        let (radius, centered) =
            Self::radius_and_center(mover.geometry_info().bounding_circle_radius(), self.grid_size);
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
            (aircraft || reachable(origin, adjusted)
                || (!requested_reachable && reachable(dest, adjusted)))
                .then_some(adjusted)
        };
        // AIPathfind.cpp:5331–5407 visits the origin followed by each
        // +X, +Y, -X, -Y turn. It completes the last spiral before stopping.
        let mut cell = self.clamp_pos(self.cell_for_unit_position(dest, centered));
        if let Some(goal) = candidate(cell) {
            return Some(goal);
        }
        const MAX_CELLS_TO_TRY: i32 = 400;
        let mut remaining = MAX_CELLS_TO_TRY;
        let mut side = 1;
        while remaining > 0 {
            for (dx, dy, length) in
                [(1, 0, side), (0, 1, side), (-1, 0, side + 1), (0, -1, side + 1)]
            {
                for _ in 0..length {
                    cell.x += dx;
                    cell.y += dy;
                    if let Some(goal) = candidate(cell) {
                        return Some(goal);
                    }
                }
                remaining -= length;
            }
            side += 2;
        }
        None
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
        if !objects.lookup(&obj.id).is_some_and(|live| std::ptr::eq(live, obj))
            || objects.relationship(obj, obj).is_none()
        {
            return false;
        }
        let receiver = PossibleDestinationReceiver {
            source_layer: PathfindLayerEnum::from_u32(obj.motion.pathfind_layer as u32),
            mover: obj,
            objects,
        };
        self.adjust_to_possible_destination_with_receiver(
            start,
            dest,
            surfaces,
            obj.motion.collision.crusher_level > 0,
            obj.geometry_info().bounding_circle_radius(),
            receiver,
            ground_source,
        )
    }

    fn adjust_to_possible_destination_with_receiver(
        &self,
        start: Vec3,
        dest: &mut Vec3,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        receiver: PossibleDestinationReceiver<'_>,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let (radius, center_in_cell) = Self::radius_and_center(unit_radius, self.grid_size);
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
        let start_zone = self.path_zone_on_layer(start_cell, receiver.source_layer);
        let starting_in_obstacle = self.resolved_cell_type(receiver.source_layer, start_cell)
            == PathfindCellType::Obstacle;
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
        // C++ compares effective zones directly, including zone zero.
        let same_zone = source_zone == goal_zone;
        if same_zone
            && self.possible_destination_footprint_ok(
                goal_cell,
                destination_layer,
                radius,
                center_in_cell,
                receiver,
            )
        {
            // C++ returns true without rewriting dest when seed is already valid.
            return true;
        }

        const MAX_CELLS_TO_TRY: i32 = 400;
        let mut limit = MAX_CELLS_TO_TRY;
        let mut i = goal_cell.x;
        let mut j = goal_cell.y;
        let mut delta = 1;
        while limit > 0 {
            for _ in 0..delta {
                i += 1;
                limit -= 1;
                if self.try_zone_adjust(
                    GridPos::new(i, j),
                    source_zone,
                    terrain_zones.as_deref(),
                    surfaces,
                    is_crusher,
                    receiver,
                    dest,
                    radius,
                    center_in_cell,
                    destination_layer,
                    ground_source,
                ) {
                    return true;
                }
            }
            for _ in 0..delta {
                j += 1;
                limit -= 1;
                if self.try_zone_adjust(
                    GridPos::new(i, j),
                    source_zone,
                    terrain_zones.as_deref(),
                    surfaces,
                    is_crusher,
                    receiver,
                    dest,
                    radius,
                    center_in_cell,
                    destination_layer,
                    ground_source,
                ) {
                    return true;
                }
            }
            delta += 1;
            for _ in 0..delta {
                i -= 1;
                limit -= 1;
                if self.try_zone_adjust(
                    GridPos::new(i, j),
                    source_zone,
                    terrain_zones.as_deref(),
                    surfaces,
                    is_crusher,
                    receiver,
                    dest,
                    radius,
                    center_in_cell,
                    destination_layer,
                    ground_source,
                ) {
                    return true;
                }
            }
            for _ in 0..delta {
                j -= 1;
                limit -= 1;
                if self.try_zone_adjust(
                    GridPos::new(i, j),
                    source_zone,
                    terrain_zones.as_deref(),
                    surfaces,
                    is_crusher,
                    receiver,
                    dest,
                    radius,
                    center_in_cell,
                    destination_layer,
                    ground_source,
                ) {
                    return true;
                }
            }
            delta += 1;
        }
        false
    }

    /// C++ checkDestination checks every cell covered by the unit. Terrain
    /// surface compatibility is checked by the caller's zone test, not here.
    fn possible_destination_footprint_ok(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
        receiver: PossibleDestinationReceiver<'_>,
    ) -> bool {
        self.check_destination_for_object(
            cell, layer, radius, center_in_cell, receiver.mover, receiver.objects,
        )
    }

    /// C++ checkForPossible + checkDestination for adjustToPossibleDestination spiral.
    pub(in super::super) fn try_zone_adjust(
        &self,
        cell: GridPos,
        source_zone: u16,
        terrain_zones: Option<&[u16]>,
        surfaces: u32,
        is_crusher: bool,
        receiver: PossibleDestinationReceiver<'_>,
        dest: &mut Vec3,
        radius: i32,
        center_in_cell: bool,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        if !self.is_valid_pos(cell) {
            return false;
        }
        let mut candidate_zone =
            self.get_effective_zone(surfaces, is_crusher, self.path_zone_on_layer(cell, layer));
        if let Some(zones) = terrain_zones {
            candidate_zone = zones
                .get(candidate_zone as usize)
                .copied()
                .unwrap_or(candidate_zone);
        }
        if source_zone != candidate_zone {
            return false;
        }
        // C++ checkForPossible rejects an impassable candidate center before
        // checkDestination examines the complete footprint.
        if matches!(
            self.resolved_cell_type(layer, cell),
            PathfindCellType::Obstacle
                | PathfindCellType::Impassable
                | PathfindCellType::BridgeImpassable
        ) {
            return false;
        }
        // checkForPossible writes the candidate before checkDestination;
        // even a rejected candidate remains observable if the search fails.
        *dest = self.adjust_coord_to_cell_on_layer(cell, center_in_cell, layer, ground_source);
        if !self.possible_destination_footprint_ok(cell, layer, radius, center_in_cell, receiver) {
            return false;
        }
        true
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
        if let Some(adj) = self.adjust_destination_on_layer_group(
            dest,
            Some(group_dest),
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        ) {
            return Some(adj);
        }
        self.adjust_destination_on_layer(
            dest,
            surfaces,
            is_crusher,
            400,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        )
    }

    pub(in super::super) fn check_for_adjust_group(
        &self,
        cell: GridPos,
        group_dest: Option<GridPos>,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        if !self.destination_cell_ok(
            cell,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        ) {
            return false;
        }
        let Some(gd) = group_dest else {
            return true;
        };
        let mut adjust_dest = self.grid_to_world(cell, ground_source);
        let group_w = self.grid_to_world(gd, ground_source);
        self.tighten_path(
            &mut adjust_dest,
            group_w,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        );
        let cost = self.check_path_cost(surfaces, is_crusher, group_w, adjust_dest);
        let dx = (group_w.x - adjust_dest.x).abs();
        let dy = (group_w.z - adjust_dest.z).abs();
        if cost > 0.0 && 1.4 * (dx + dy) < cost {
            return false;
        }
        true
    }

    pub(in super::super) fn adjust_destination_on_layer_group(
        &self,
        dest: GridPos,
        group_dest: Option<GridPos>,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<GridPos> {
        let origin = self.clamp_pos(dest);
        if self.check_for_adjust_group(
            origin,
            group_dest,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            layer,
            ground_source,
        ) {
            return Some(origin);
        }
        let mut i = origin.x;
        let mut j = origin.y;
        let mut delta = 1;
        let mut limit = 400i32;
        while limit > 0 {
            for _ in 0..delta {
                i += 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.check_for_adjust_group(
                    c,
                    group_dest,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            for _ in 0..delta {
                j += 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.check_for_adjust_group(
                    c,
                    group_dest,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            delta += 1;
            for _ in 0..delta {
                i -= 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.check_for_adjust_group(
                    c,
                    group_dest,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            for _ in 0..delta {
                j -= 1;
                limit -= 1;
                let c = GridPos::new(i, j);
                if self.check_for_adjust_group(
                    c,
                    group_dest,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return Some(c);
                }
            }
            delta += 1;
        }
        None
    }
}
