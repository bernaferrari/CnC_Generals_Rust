//! Single-cell, landing, target, and object-footprint destination validation and spirals.
use super::*;

impl PathfindingGrid {
    /// C++ `checkDestination` single-cell residual used by adjustDestination.
    pub(in super::super) fn destination_cell_ok(
        &self,
        pos: GridPos,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        if !self.is_valid_pos(pos) {
            return false;
        }
        // C++ checkForAdjust isHuman: reject cells outside m_logicalExtent.
        if self.query_is_human && !self.in_logical_extent(pos) {
            return false;
        }
        if self.query_check_for_aircraft {
            return !self.has_other_aircraft_goal(pos);
        }
        if !self.cell_passable_for_layer(pos, layer, surfaces, is_crusher) {
            return false;
        }
        if self.resolved_cell_type(layer, pos) == PathfindCellType::Cliff {
            return false;
        }
        if self.has_allied_goal_on(pos, seeker_player, layer) {
            return false;
        }
        if self.has_blocking_fixed_occupant_on(pos, crusher_level, layer) {
            return false;
        }
        if !self.diameter_allows(is_crusher, pos) {
            return false;
        }
        // Leftover `check_for_adjust_ex` zone path-exists gate (AIPathfind.cpp:5198-5208).
        if (surfaces & SURFACE_AIR) == 0 {
            if let Some(from) = self.query_from {
                let dest = self.grid_to_world_on_layer(pos, layer, ground_source);
                let orig = self.query_orig_dest.unwrap_or(dest);
                let path_exists = self.quick_path_exists_with_ground(
                    from, orig, surfaces, ground_source,
                );
                let adjusted_path_exists = self.quick_path_exists_with_ground(
                    from, dest, surfaces, ground_source,
                );
                let mut ok = adjusted_path_exists;
                if !path_exists
                    && self.quick_path_exists_with_ground(
                        orig, dest, surfaces, ground_source,
                    )
                {
                    ok = true;
                }
                if !ok {
                    return false;
                }
            }
        }
        true
    }

    pub(in super::super) fn check_for_landing(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
        owner: Option<ObjectId>,
    ) -> bool {
        if !self.is_valid_pos(cell) {
            return false;
        }
        match self.resolved_cell_type(layer, cell) {
            PathfindCellType::Cliff | PathfindCellType::Water | PathfindCellType::Impassable => {
                return false;
            }
            _ => {}
        }
        // Classic checkDestination(NULL) rejects every ground goal. Enhanced
        // revalidates a live reservation, including one restored from a save.
        // Only the actual owner can reuse it, independent of route ignores.
        let mut num_above = radius;
        if center_in_cell {
            num_above += 1;
        }
        for i in (cell.x - radius)..(cell.x + num_above) {
            for j in (cell.y - radius)..(cell.y + num_above) {
                let p = GridPos::new(i, j);
                if !self.is_valid_pos(p) {
                    return false;
                }
                match self.resolved_cell_type(layer, p) {
                    PathfindCellType::Obstacle
                    | PathfindCellType::Impassable
                    | PathfindCellType::BridgeImpassable => {
                        return false;
                    }
                    _ => {}
                }
                if let Some((_, goal)) = self.occupancy_unit_ids(p, layer)
                    && goal != 0 && Some(ObjectId(goal)) != owner
                {
                    return false;
                }
            }
        }
        true
    }

    /// C++ `Pathfinder::adjustToLandingDestination` spiral.
    pub fn adjust_to_landing_destination(
        &self,
        dest: GridPos,
        max_cells: i32,
        layer: PathfindLayerEnum,
    ) -> Option<GridPos> {
        self.adjust_to_landing_destination_for(dest, max_cells, layer, 0, true)
    }

    pub fn adjust_to_landing_destination_for(
        &self,
        dest: GridPos,
        max_cells: i32,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
    ) -> Option<GridPos> {
        destination_spiral(dest, max_cells).find(|&cell| {
            self.check_for_landing(cell, layer, radius, center_in_cell, None)
        })
    }

    /// C++ `Pathfinder::adjustTargetDestination` (AIPathfind.cpp:5428-5487).
    pub fn adjust_target_destination(
        &self,
        dest: &mut Vec3,
        unit_radius: f32,
        claimed: &HashSet<GridPos>,
        ground_source: &PathfindingGround<'_>,
        in_range: impl Fn(Vec3) -> bool,
    ) -> bool {
        let (seed, radius, centered) = self.aircraft_destination_seed(*dest, unit_radius);
        if !self.is_valid_pos(seed) {
            return false;
        }
        // checkForTarget checks only aircraft goal claims, then attack
        // range. Leave the original point untouched on failure.
        let above = radius + i32::from(centered);
        destination_spiral(seed, DESTINATION_BUDGET).any(|cell| {
            if !self.is_valid_pos(cell) {
                return false;
            }
            for x in cell.x - radius..cell.x + above {
                for y in cell.y - radius..cell.y + above {
                    let point = GridPos::new(x, y);
                    if !self.is_valid_pos(point) || claimed.contains(&point) {
                        return false;
                    }
                }
            }
            let point = self.adjust_coord_to_ground_cell(cell, centered, ground_source);
            if !in_range(point) {
                return false;
            }
            *dest = point;
            true
        })
    }

    /// C++ checkDestination for the receiving object. Unlike
    /// adjustDestination, this examines the requested footprint once and does
    /// not apply surface, logical-extent or path-diameter checks to each cell.
    /// World-backed views use the receiving object's directional relationship.
    pub(in super::super) fn check_destination_for_object(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
        mover: &Object,
        objects: HostObjectRead<'_>,
    ) -> bool {
        let above = radius + i32::from(center_in_cell);
        // C++ initializes all three values to INVALID_ID/false unless the
        // object actually has an AIUpdateInterface (AIPathfind.cpp:4907-4913).
        let has_ai = mover.has_ai_update_interface();
        let seeker = if has_ai { mover.id.0 } else { 0 };
        let ignored = if has_ai { mover.motion.blocking.ignored_obstacle_id.map_or(0, |id| id.0) } else { 0 };
        let checks_aircraft = has_ai && Self::is_aircraft_that_adjusts_destination(mover);
        let xs = cell.x - radius..cell.x + above;
        let ys = cell.y - radius..cell.y + above;
        if xs.is_empty() || ys.is_empty() {
            return true;
        }
        // Fast row-major ground path (99.9% of calls): validate bounding rect once
        // and index flat `cell_types` / `occ_goal_unit` / `occ_pos_unit` slices.
        if layer == PathfindLayerEnum::Ground && !checks_aircraft {
            if !self.is_valid_pos(GridPos::new(xs.start, ys.start))
                || !self.is_valid_pos(GridPos::new(xs.end - 1, ys.end - 1))
            {
                return false;
            }
            let width = self.width as usize;
            for y in ys {
                let row = y as usize * width;
                for x in xs.clone() {
                    let idx = row + x as usize;
                    let cell_type = self.cell_type_at_index(idx);
                    if cell_type == PathfindCellType::Obstacle {
                        let ignored_obstacle = ignored != 0
                            && self
                                .obstacle_owner(GridPos::new(x, y))
                                .is_some_and(|(id, _, _)| id == ignored);
                        if ignored_obstacle {
                            continue;
                        }
                        return false;
                    }
                    if matches!(
                        cell_type,
                        PathfindCellType::Impassable | PathfindCellType::BridgeImpassable
                    ) {
                        return false;
                    }
                    let goal_id = self.occ_goal_unit[idx];
                    if goal_id == 0 || goal_id == seeker || goal_id == ignored {
                        continue;
                    }
                    let Some(goal) = objects.lookup(&ObjectId(goal_id)) else {
                        continue;
                    };
                    let Some(relationship) = objects.relationship(mover, goal) else {
                        return false;
                    };
                    let allied =
                        relationship == game_engine::common::game_common::Relationship::Allies;
                    if allied
                        || (self.occ_pos_unit[idx] == goal_id
                            && !mover.can_crush_or_squish(goal, false))
                    {
                        return false;
                    }
                }
            }
            return true;
        }
        for x in xs {
            for y in ys.clone() {
                let pos = GridPos::new(x, y);
                if !self.is_valid_pos(pos) {
                    return false;
                }
                let (actual_layer, cell_type) = self.path_cell_on_layer(pos, layer);
                if checks_aircraft {
                    let aircraft_goal = if actual_layer == PathfindLayerEnum::Ground {
                        self.goal_aircraft(pos)
                    } else {
                        0
                    };
                    if aircraft_goal != 0 && aircraft_goal != seeker {
                        return false;
                    }
                    continue;
                }
                if cell_type == PathfindCellType::Obstacle {
                    let ignored_obstacle = actual_layer == PathfindLayerEnum::Ground
                        && ignored != 0
                        && self
                            .obstacle_owner(pos)
                            .is_some_and(|(id, _, _)| id == ignored);
                    if ignored_obstacle {
                        continue;
                    }
                    return false;
                }
                if matches!(
                    cell_type,
                    PathfindCellType::Impassable | PathfindCellType::BridgeImpassable
                ) {
                    return false;
                }
                let (pos_unit, goal_id) = self
                    .occupancy_unit_ids(pos, actual_layer)
                    .unwrap_or((0, 0));
                if goal_id == 0 || goal_id == seeker || goal_id == ignored {
                    continue;
                }
                let Some(goal) = objects.lookup(&ObjectId(goal_id)) else {
                    continue;
                };
                let Some(relationship) = objects.relationship(mover, goal) else {
                    // Only the receiver's world can resolve this relationship.
                    return false;
                };
                let allied = relationship == game_engine::common::game_common::Relationship::Allies;
                if allied || (pos_unit == goal_id && !mover.can_crush_or_squish(goal, false)) {
                    return false;
                }
            }
        }
        true
    }

    pub(in super::super) fn check_destination_for(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let mut num_above = radius;
        if center_in_cell {
            num_above += 1;
        }
        for i in (cell.x - radius)..(cell.x + num_above) {
            for j in (cell.y - radius)..(cell.y + num_above) {
                let p = GridPos::new(i, j);
                if !self.destination_cell_ok(
                    p,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                ) {
                    return false;
                }
                match self.resolved_cell_type(layer, p) {
                    PathfindCellType::Obstacle
                    | PathfindCellType::Impassable
                    | PathfindCellType::BridgeImpassable => {
                        return false;
                    }
                    _ => {}
                }
            }
        }
        true
    }
}
