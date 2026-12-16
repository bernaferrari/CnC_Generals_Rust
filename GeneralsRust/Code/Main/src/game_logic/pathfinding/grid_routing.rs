use game_engine::base_type::real_to_int_floor;
use super::*;

impl PathfindingGrid {
    /// Clamp a grid position into the playable rectangle.
    pub fn clamp_pos(&self, pos: GridPos) -> GridPos {
        GridPos::new(
            pos.x.clamp(0, self.width.saturating_sub(1).max(0)),
            pos.y.clamp(0, self.height.saturating_sub(1).max(0)),
        )
    }

    /// Nearest non-blocked cell around `pos` (spiral search). Returns None if none found.
    pub fn nearest_open(&self, pos: GridPos, max_radius: i32) -> Option<GridPos> {
        let origin = self.clamp_pos(pos);
        if self.is_valid_pos(origin) && !self.is_blocked(origin) {
            return Some(origin);
        }
        for r in 1..=max_radius {
            for dx in -r..=r {
                for dy in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let candidate = GridPos::new(origin.x + dx, origin.y + dy);
                    if self.is_valid_pos(candidate) && !self.is_blocked(candidate) {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    /// Apply the original `Pathfinder::updatePos` transition. The AI owner
    /// retains the returned cell; a layer change removes its old layer first.
    pub fn update_path_position_cell(
        &mut self,
        footprint: &PathPositionFootprint,
        old_cell: (i32, i32),
        position: Vec3,
    ) -> (i32, i32) {
        let (_, center) = Self::radius_and_center(footprint.radius, self.grid_size);
        let cell = self.cell_for_unit_position(position, center);
        if old_cell == (cell.x, cell.y) {
            return old_cell;
        }
        self.clear_path_position_square(
            footprint.unit_id,
            footprint.radius,
            old_cell,
            footprint.layer,
        );
        self.stamp_path_position_cell(footprint, cell);
        (cell.x, cell.y)
    }

    fn stamp_path_position_cell(&mut self, footprint: &PathPositionFootprint, cell: GridPos) {
        let (radius, center) = Self::radius_and_center(footprint.radius, self.grid_size);
        let layer = PathfindLayerEnum::from_u32(footprint.layer as u32);
        let above = radius + i32::from(center);
        let mut changes = FootprintOccupancyChanges::new();
        for x in (cell.x - radius)..(cell.x + above) {
            for y in (cell.y - radius)..(cell.y + above) {
                let pos = GridPos::new(x, y);
                if !self.is_valid_pos(pos) {
                    continue;
                }
                if layer != PathfindLayerEnum::Ground {
                    changes.record(self.replace_occupancy_slot(pos, false, footprint.unit_id, layer));
                }
                if footprint.on_ground || layer == PathfindLayerEnum::Ground {
                    changes.record(self.replace_occupancy_slot(
                        pos, false, footprint.unit_id, PathfindLayerEnum::Ground,
                    ));
                }
            }
        }
        self.count_footprint_occupancy(changes, false, footprint.unit_id);
    }

    /// C++ `removePos`: remove only this actor's previous position cells,
    /// including ground cells at a bridge end. The actor clears its own cell.
    pub fn clear_path_position_square(
        &mut self,
        unit_id: u32,
        radius: f32,
        old: (i32, i32),
        layer: u8,
    ) {
        if old.0 < 0 || old.1 < 0 {
            return;
        }
        let (radius, center) = Self::radius_and_center(radius, self.grid_size);
        let above = radius + i32::from(center);
        let mut removed = 0;
        for x in (old.0 - radius)..(old.0 + above) {
            for y in (old.1 - radius)..(old.1 + above) {
                let Some(idx) = self.bit_index(GridPos::new(x, y)) else {
                    continue;
                };
                if self.occ_pos_unit[idx] == unit_id {
                    self.occ_pos_unit[idx] = 0;
                    removed += 1;
                }
                if layer != PathfindLayerEnum::Ground as u8 {
                    if let Some(occ) = self.layer_occ.get_mut(&layer) {
                        let key = (x, y);
                        if occ.occ_pos_unit.get(&key).copied() == Some(unit_id) {
                            occ.occ_pos_unit.remove(&key);
                            removed += 1;
                        }
                    }
                }
            }
        }
        self.remove_occupant_slots(unit_id, false, removed);
    }

    /// Read the current actor geometry and bridge intersection for a position event.
    pub fn path_position_footprint(&self, object: &Object) -> PathPositionFootprint {
        let layer = PathfindLayerEnum::from_u32(object.pathfind_layer as u32);
        PathPositionFootprint {
            unit_id: object.id.0,
            radius: object.geometry_info().bounding_circle_radius(),
            layer: object.pathfind_layer,
            on_ground: layer == PathfindLayerEnum::Ground
                || self.object_interacts_with_bridge_end(
                    object.get_position(),
                    object.geometry_info().minor_radius,
                    layer,
                ),
        }
    }

    /// Refresh the derived facts used by an occupancy query.
    pub fn update_dynamic_obstacles(
        &mut self,
        objects: HostObjectRead<'_>,
        ground_source: &PathfindingGround<'_>,
    ) {
        self.update_dynamic_obstacles_ignoring(objects, None, ground_source);
    }

    /// Fixture-only: raw-grid tests have no GameLogic driving them, so deliver
    /// the original events explicitly for each admitted object (re-delivery
    /// restamps the same cells): `Object::setPosition` -> `Pathfinder::updatePos`
    /// (AIPathfind.cpp:9921) and the AI goal registration -- `updateGoal` /
    /// `updateAircraftGoal` (AIPathfind.cpp:9730/9810) at the commanded
    /// destination, or at the current position for an idle unit (AIUpdate
    /// idle registration). Immobile objects take neither (AIPathfind.cpp:9923).
    #[cfg(test)]
    pub(crate) fn update_dynamic_obstacles_after_creation_events(
        &mut self,
        objects: HostObjectRead<'_>,
        ground_source: &PathfindingGround<'_>,
    ) {
        for object in objects.registered_values() {
            if object.is_kind_of(KindOf::Immobile) {
                continue;
            }
            let id = object.id.0;
            let aircraft = Self::is_aircraft_that_adjusts_destination(object)
                && !Self::is_doing_ground_movement(object);
            let already_registered = self.occ_goal_aircraft.contains(&id)
                || self.occ_goal_unit.contains(&id)
                || self.occ_pos_unit.contains(&id)
                || self.layer_occ.values().any(|occ| {
                    occ.occ_goal_unit.values().any(|&v| v == id)
                        || occ.occ_pos_unit.values().any(|&v| v == id)
                });
            if already_registered {
                continue;
            }
            let footprint = self.path_position_footprint(object);
            if !aircraft {
                self.update_path_position_cell(&footprint, (-1, -1), object.get_position());
            }
            let goal = object.movement.target_position.or_else(|| {
                (object.movement.velocity.length_squared() == 0.0).then(|| object.get_position())
            });
            let Some(goal) = goal else {
                continue;
            };
            let radius = object.geometry_info().bounding_circle_radius();
            if aircraft {
                self.update_aircraft_goal_cell(
                    object.id.0,
                    radius,
                    (-1, -1),
                    object.pathfind_goal_layer,
                    goal,
                    true,
                );
            } else {
                self.update_path_goal_cell(PathGoalUpdate {
                    unit_id: object.id.0,
                    radius,
                    old_cell: (-1, -1),
                    old_layer: object.pathfind_layer,
                    new_layer: object.pathfind_layer,
                    new_on_ground: footprint.on_ground,
                    goal,
                });
            }
        }
        self.update_dynamic_obstacles(objects, ground_source);
    }

    /// Select the ignored unit for this query. Position owners are updated by
    /// their session's movement and lifecycle events, never by a roster scan.
    pub fn update_dynamic_obstacles_ignoring(
        &mut self,
        objects: HostObjectRead<'_>,
        ignore: Option<ObjectId>,
        _ground_source: &PathfindingGround<'_>,
    ) {
        self.query_ignore_unit_id = ignore.map_or(0, |id| id.0);
        self.bind_query_occupants(objects, Some(ObjectId(self.query_seeker_id)));
    }

    pub fn occupancy_extra_cost(&self, pos: GridPos, seeker_is_infantry: bool) -> u32 {
        match self.occupancy_cost(pos, seeker_is_infantry, None) {
            None => OCCUPANCY_REJECT_COST,
            Some(c) => (c * 10.0) as u32, // crate A* uses integer COST_DIAGONAL=14
        }
    }

    pub fn has_allied_goal(&self, pos: GridPos, seeker_player: Option<u32>) -> bool {
        self.has_allied_goal_on(pos, seeker_player, self.query_layer_enum())
    }

    pub fn has_allied_goal_on(
        &self,
        pos: GridPos,
        seeker_player: Option<u32>,
        layer: PathfindLayerEnum,
    ) -> bool {
        let bits = self.occupancy_bits(pos, layer);
        if bits.goal_unit == 0 {
            return false;
        }
        // C++ checkDestination with obj == NULL refuses any goal owner.
        if seeker_player.is_none() {
            return true;
        }
        // C++ checkDestination: own UNIT_GOAL is skipped (goalUnitID==objID).
        if self.query_seeker_id != 0 && bits.goal_unit == self.query_seeker_id {
            return false;
        }
        // Refuse goals the seeker considers ALLIES (AIPathfind.cpp:4946-4948).
        bits.goal == OCC_ALLY
    }

    /// C++ `checkDestination` occupancy (AIPathfind.cpp:4946-4953).
    pub(super) fn has_blocking_fixed_occupant(&self, pos: GridPos, crusher_level: u8) -> bool {
        self.has_blocking_fixed_occupant_on(pos, crusher_level, self.query_layer_enum())
    }

    pub(super) fn has_blocking_fixed_occupant_on(
        &self,
        pos: GridPos,
        crusher_level: u8,
        layer: PathfindLayerEnum,
    ) -> bool {
        let bits = self.occupancy_bits(pos, layer);
        if bits.fixed == 0 {
            return false;
        }
        crusher_level == 0 || crusher_level <= bits.crushable
    }

    /// C++ `checkDestination` single-cell residual used by adjustDestination.
    pub(super) fn destination_cell_ok(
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

    /// C++ `AIUpdateInterface::isAircraftThatAdjustsDestination` (HOVER/WINGS).
    pub fn is_aircraft_that_adjusts_destination(obj: &Object) -> bool {
        let has_cur = obj
            .cur_locomotor_name
            .as_ref()
            .is_some_and(|name| !name.is_empty());
        if !has_cur {
            return false;
        }
        matches!(
            obj.loco_appearance,
            LocomotorAppearance::Hover | LocomotorAppearance::Wings
        )
    }

    /// C++ `AIUpdateInterface::isDoingGroundMovement` (AIUpdate.cpp:2339-2380).
    /// Occupancy and path-goal stamping both use the full predicate: no current
    /// locomotor, HELD, and airborne allow-to-fall objects are not ground movers.
    pub fn is_doing_ground_movement(obj: &Object) -> bool {
        Self::is_doing_ground_movement_full(obj)
    }

    /// Full C++ `AIUpdateInterface::isDoingGroundMovement` (AIUpdate.cpp:2339-2380).
    pub fn is_doing_ground_movement_full(obj: &Object) -> bool {
        use crate::game_logic::object::LOCO_SURFACE_AIR;
        if obj.status.disabled_unmanned
            && crate::game_logic::GameLogic::object_is_produced_at_helipad(obj)
        {
            return true;
        }
        if obj.locomotor_surfaces == LOCO_SURFACE_AIR {
            return false;
        }
        let has_cur = obj
            .cur_locomotor_name
            .as_ref()
            .is_some_and(|name| !name.is_empty());
        // C++ m_curLocomotor == NULL returns false even with no set.
        if !has_cur {
            return false;
        }
        if (obj.locomotor_surfaces & LOCO_SURFACE_AIR) != 0 {
            return false;
        }
        if obj.status.disabled_held {
            return false;
        }
        if obj.is_above_terrain() && obj.physics_motion.allow_to_fall {
            return false;
        }
        true
    }

    /// Last UNIT_GOAL writer on the ground layer. 0 = none.
    pub fn ground_goal_unit(&self, pos: GridPos) -> u32 {
        self.bit_index(pos)
            .and_then(|idx| self.occ_goal_unit.get(idx).copied())
            .unwrap_or(0)
    }

    /// C++ `Pathfinder::updateGoal` for `LAYER_GROUND`. The same cell returns
    /// without a stamp (AIPathfind.cpp:9755). A change `removeGoal`s that id
    /// then `setGoalUnit`s the radius square.
    pub fn update_ground_goal_cell(
        &mut self,
        unit_id: u32,
        selection_radius: f32,
        immobile: bool,
        old: (i32, i32),
        pos: Vec3,
    ) -> (i32, i32) {
        if immobile {
            return old;
        }
        self.update_path_goal_cell(PathGoalUpdate {
            unit_id,
            radius: selection_radius,
            old_cell: old,
            old_layer: PathfindLayerEnum::Ground as u8,
            new_layer: PathfindLayerEnum::Ground as u8,
            new_on_ground: true,
            goal: pos,
        })
    }

    /// Apply an explicitly owned C++ updateGoal transition.
    pub fn update_path_goal_cell(&mut self, update: PathGoalUpdate) -> (i32, i32) {
        let (radius, center) = Self::radius_and_center(update.radius, self.grid_size);
        let above = radius + i32::from(center);
        let cell = self.cell_for_unit_position(update.goal, center);
        if update.old_cell == (cell.x, cell.y) && update.old_layer == update.new_layer {
            return update.old_cell;
        }
        self.clear_path_goal_square(
            update.unit_id,
            update.radius,
            update.old_cell,
            update.old_layer,
        );
        let layer = PathfindLayerEnum::from_u32(update.new_layer as u32);
        let mut changes = FootprintOccupancyChanges::new();
        for x in (cell.x - radius)..(cell.x + above) {
            for y in (cell.y - radius)..(cell.y + above) {
                let pos = GridPos::new(x, y);
                if !self.is_valid_pos(pos) {
                    continue;
                }
                if update.new_on_ground {
                    changes.record(self.replace_occupancy_slot(
                        pos, true, update.unit_id, PathfindLayerEnum::Ground,
                    ));
                }
                if layer != PathfindLayerEnum::Ground
                    && self.layer_cell_type(update.new_layer, pos).is_some()
                {
                    changes.record(self.replace_occupancy_slot(pos, true, update.unit_id, layer));
                }
            }
        }
        self.count_footprint_occupancy(changes, true, update.unit_id);
        (cell.x, cell.y)
    }

    /// C++ removeGoal on ground and the actor's recorded destination layer.
    pub fn clear_ground_goal_square(
        &mut self,
        unit_id: u32,
        selection_radius: f32,
        old: (i32, i32),
    ) {
        self.clear_path_goal_square(
            unit_id,
            selection_radius,
            old,
            PathfindLayerEnum::Ground as u8,
        );
    }

    pub fn clear_path_goal_square(
        &mut self,
        unit_id: u32,
        selection_radius: f32,
        old: (i32, i32),
        layer: u8,
    ) {
        // C++ removeGoal clears the saved actor cell, but only visits the
        // previous footprint when both coordinates were nonnegative.
        if old.0 < 0 || old.1 < 0 {
            return;
        }
        let (radius, center) = Self::radius_and_center(selection_radius, self.grid_size);
        let clear_radius = radius.max(1);
        let clear_above = clear_radius + i32::from(center);
        let mut removed = 0;
        for x in (old.0 - clear_radius)..(old.0 + clear_above) {
            for y in (old.1 - clear_radius)..(old.1 + clear_above) {
                let pos = GridPos::new(x, y);
                let Some(idx) = self.bit_index(pos) else {
                    continue;
                };
                if self.occ_goal_unit[idx] == unit_id {
                    self.occ_goal_unit[idx] = 0;
                    removed += 1;
                }
                if self.occ_goal_aircraft[idx] == unit_id {
                    self.occ_goal_aircraft[idx] = 0;
                }
                if layer != PathfindLayerEnum::Ground as u8 {
                    if let Some(occupancy) = self.layer_occ.get_mut(&layer) {
                        let key = (x, y);
                        if occupancy.occ_goal_unit.get(&key).copied() == Some(unit_id) {
                            occupancy.occ_goal_unit.remove(&key);
                            removed += 1;
                        }
                    }
                }
            }
        }
        self.remove_occupant_slots(unit_id, true, removed);
    }

    pub fn goal_aircraft(&self, pos: GridPos) -> u32 {
        self.bit_index(pos)
            .and_then(|idx| self.occ_goal_aircraft.get(idx).copied())
            .unwrap_or(0)
    }

    /// C++ `Pathfinder::updateAircraftGoal`: replace the actor's old claim.
    /// The caller stores the returned cell on the owning actor.
    pub fn update_aircraft_goal_cell(
        &mut self,
        unit_id: u32,
        selection_radius: f32,
        old: (i32, i32),
        old_layer: u8,
        goal: Vec3,
        adjusts_destination: bool,
    ) -> (i32, i32) {
        self.clear_path_goal_square(unit_id, selection_radius, old, old_layer);
        if !adjusts_destination {
            return (-1, -1);
        }
        let (radius, center) = Self::radius_and_center(selection_radius, self.grid_size);
        let cell = self.cell_for_unit_position(goal, center);
        let above = radius + i32::from(center);
        for x in (cell.x - radius)..(cell.x + above) {
            for y in (cell.y - radius)..(cell.y + above) {
                self.stamp_aircraft_goal_cell(GridPos::new(x, y), unit_id);
            }
        }
        (cell.x, cell.y)
    }

    pub fn has_other_aircraft_goal(&self, pos: GridPos) -> bool {
        let id = self.goal_aircraft(pos);
        id != 0 && (self.query_seeker_id == 0 || id != self.query_seeker_id)
    }

    pub(super) fn stamp_aircraft_goal_cell(&mut self, pos: GridPos, unit_id: u32) {
        let Some(idx) = self.bit_index(pos) else {
            return;
        };
        if let Some(slot) = self.occ_goal_aircraft.get_mut(idx) {
            *slot = unit_id;
        }
    }

    /// Project C++ `updateAircraftGoal` from this match's registered cell.
    /// Ground movers (including unmanned helipad aircraft) reserve ground goals.
    /// The footprint is derived on demand; it is never published into Core AI.
    #[cfg(test)]
    fn aircraft_goal_footprint(&self, obj: &Object) -> Option<(GridPos, i32, i32)> {
        if !obj.is_alive()
            || obj.is_kind_of(KindOf::Immobile)
            || Self::is_doing_ground_movement(obj)
            || !Self::is_aircraft_that_adjusts_destination(obj)
        {
            return None;
        }
        let (x, y) = obj.pathfind_goal_cell;
        if x == -1 && y == -1 {
            return None;
        }
        let (radius, center) =
            Self::radius_and_center(obj.geometry_info().bounding_circle_radius(), self.grid_size);
        let cell = GridPos::new(x, y);
        Some((cell, radius, radius + i32::from(center)))
    }

    /// Current grid claims, excluding the seeker's own reservation.
    pub(super) fn aircraft_goal_claims(
        &self,
        _objects: HostObjectRead<'_>,
        seeker: u32,
    ) -> HashSet<GridPos> {
        self.occ_goal_aircraft
            .iter()
            .enumerate()
            .filter_map(|(index, &owner)| {
                (owner != 0 && owner != seeker)
                    .then(|| GridPos::new(index as i32 % self.width, index as i32 / self.width))
            })
            .collect()
    }

    /// Reconstruct transient pathfinder cells after the receiving objects load.
    pub(crate) fn restore_path_goals(
        &mut self,
        objects: HostObjectRead<'_>,
        map_ready: bool,
    ) -> Vec<RestoredPathGoal> {
        self.occ_goal_aircraft.fill(0);
        // Timeline reset cleared the old grid. Keep the new saved-pose claims
        // admitted before AI loadPostProcess (AIPathfind.cpp:4542–4565).
        let mut actor_cells = Vec::new();
        // GameLogic::xfer reads the saved object list in order; XferLoad queues
        // each AI module's post-process as it is read. Object admission prepends
        // the restored list, so its reverse is the original callback order.
        for object in objects.registered_values().rev() {
            if !object.has_ai_update_interface() {
                continue;
            }
            let radius = object.geometry_info().bounding_circle_radius();
            let moving = object.host_ai_is_moving();
            // Object::xfer sets the pose before the active locomotor is known.
            // Multi-set movers can only recover their ground footprint now.
            // Do this even when a moving actor has no destination cell.
            if moving && map_ready && !object.is_kind_of(KindOf::Immobile)
                && Self::is_doing_ground_movement_full(object)
                && object.ai_state() != crate::game_logic::AIState::Garrisoned
                && object.contained_by.is_none()
                && object.is_alive()
            {
                let (x, y) = object.pathfind_cur_cell;
                let cell = GridPos::new(x, y);
                // Object::xfer may already have claimed this cell before
                // restoring the saved layer. Replaying that pose on the
                // bridge would block two independent routes with one actor.
                if self.is_valid_pos(cell) && self.ground_position_unit(cell) != object.id.0 {
                    let footprint = self.path_position_footprint(object);
                    self.stamp_path_position_cell(&footprint, cell);
                }
            }
            let position = if moving {
                let (x, y) = object.pathfind_goal_cell;
                if x < 0 || y < 0 {
                    continue;
                }
                // C++ rebuilds a position at the saved cell's center, then
                // updateAircraftGoal applies this object's centering rule.
                let corner = self.cell_corner_xz(GridPos::new(x, y));
                let half = self.grid_size * 0.5;
                Vec3::new(corner.x + half, 0.0, corner.y + half)
            } else {
                // An idle AI instead registers its current object position.
                object.get_position()
            };
            let (cell, ground_layer) = if object.is_kind_of(KindOf::Immobile) {
                ((-1, -1), None)
            } else if Self::is_doing_ground_movement_full(object) {
                let layer = object.pathfind_layer;
                let target_layer = PathfindLayerEnum::from_u32(layer as u32);
                let (_, center) = Self::radius_and_center(radius, self.grid_size);
                let target_cell = self.cell_for_unit_position(position, center);
                let unchanged = (target_cell.x, target_cell.y) == (-1, -1)
                    && object.pathfind_goal_layer == layer;
                let on_ground = target_layer == PathfindLayerEnum::Ground
                    || self.object_interacts_with_bridge_end(
                        object.get_position(),
                        object.geometry_info().minor_radius,
                        target_layer,
                    );
                let cell = self.update_path_goal_cell(PathGoalUpdate {
                    unit_id: object.id.0,
                    radius,
                    old_cell: (-1, -1),
                    old_layer: object.pathfind_goal_layer,
                    new_layer: layer,
                    new_on_ground: on_ground,
                    goal: position,
                });
                let ground = (!unchanged).then_some(RestoredGroundGoal { layer, on_ground });
                (cell, ground)
            } else {
                let cell = self.update_aircraft_goal_cell(
                    object.id.0,
                    radius,
                    (-1, -1),
                    object.pathfind_goal_layer,
                    position,
                    Self::is_aircraft_that_adjusts_destination(object),
                );
                (cell, None)
            };
            let position_cell = if moving {
                None
            } else if map_ready
                && !object.is_kind_of(KindOf::Immobile)
                && Self::is_doing_ground_movement_full(object)
            {
                let layer = object.pathfind_layer;
                let layer_enum = PathfindLayerEnum::from_u32(layer as u32);
                let on_ground = layer_enum == PathfindLayerEnum::Ground
                    || self.object_interacts_with_bridge_end(
                        object.get_position(),
                        object.geometry_info().minor_radius,
                        layer_enum,
                    );
                let footprint = PathPositionFootprint {
                    unit_id: object.id.0,
                    radius,
                    layer,
                    on_ground,
                };
                Some(self.update_path_position_cell(&footprint, (-1, -1), object.get_position()))
            } else {
                Some((-1, -1))
            };
            actor_cells.push(RestoredPathGoal {
                object_id: object.id,
                cell,
                ground_layer,
                position_cell,
            });
        }
        actor_cells
    }

    /// C++ `Pathfinder::updateAircraftGoal`, on the driving grid only.
    #[cfg(test)]
    pub(super) fn stamp_aircraft_goal_from_object(&mut self, obj: &Object) {
        let Some((cell, radius, num_above)) = self.aircraft_goal_footprint(obj) else {
            return;
        };
        for i in (cell.x - radius)..(cell.x + num_above) {
            for j in (cell.y - radius)..(cell.y + num_above) {
                self.stamp_aircraft_goal_cell(GridPos::new(i, j), obj.id.0);
            }
        }
    }

    pub(super) fn check_for_landing(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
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
        // C++ checkDestination(NULL, cell, layer, iRadius, center): footprint
        // refuses CELL_OBSTACLE / IS_IMPASSABLE / any UNIT_GOAL / off-map.
        // `obj == NULL` leaves checkForAircraft false, so aircraft goal claims
        // never block a landing cell (AIPathfind.cpp:4905-4913).
        self.check_destination_null(cell, layer, radius, center_in_cell)
    }

    pub(super) fn check_destination_null(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
    ) -> bool {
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
                // The NULL receiver never resolves an actor or ignores a goal.
                if self.raw_occupancy_bits_with(p, layer, |_| None).goal_unit != 0 {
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
        self.landing_spiral(dest, max_cells, |cell| {
            self.check_for_landing(cell, layer, radius, center_in_cell)
        })
    }

    pub(super) fn landing_spiral(
        &self,
        dest: GridPos,
        max_cells: i32,
        mut accepts: impl FnMut(GridPos) -> bool,
    ) -> Option<GridPos> {
        if accepts(dest) {
            return Some(dest);
        }
        let mut i = dest.x;
        let mut j = dest.y;
        let mut delta = 1;
        let mut limit = max_cells.max(1);
        while limit > 0 {
            for _ in 0..delta {
                i = i.saturating_add(1);
                limit -= 1;
                let c = GridPos::new(i, j);
                if accepts(c) {
                    return Some(c);
                }
            }
            for _ in 0..delta {
                j = j.saturating_add(1);
                limit -= 1;
                let c = GridPos::new(i, j);
                if accepts(c) {
                    return Some(c);
                }
            }
            delta += 1;
            for _ in 0..delta {
                i = i.saturating_sub(1);
                limit -= 1;
                let c = GridPos::new(i, j);
                if accepts(c) {
                    return Some(c);
                }
            }
            for _ in 0..delta {
                j = j.saturating_sub(1);
                limit -= 1;
                let c = GridPos::new(i, j);
                if accepts(c) {
                    return Some(c);
                }
            }
            delta += 1;
        }
        None
    }

    /// C++ `Pathfinder::checkForTarget` (AIPathfind.cpp:5409-5421).
    /// Aircraft `checkDestination` only refuses another unit's goalAircraft.
    pub fn check_for_target(
        &self,
        cell_x: i32,
        cell_y: i32,
        radius: i32,
        center_in_cell: bool,
        _seeker_id: u32,
        claimed: &HashSet<GridPos>,
        ground_source: &PathfindingGround<'_>,
        in_range: impl Fn(Vec3) -> bool,
        dest: &mut Vec3,
    ) -> bool {
        let cell = GridPos::new(cell_x, cell_y);
        if !self.is_valid_pos(cell) {
            return false;
        }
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
                if claimed.contains(&p) {
                    return false;
                }
            }
        }
        let adjust = self.adjust_coord_to_ground_cell(cell, center_in_cell, ground_source);
        if !in_range(adjust) {
            return false;
        }
        *dest = adjust;
        true
    }

    /// C++ `Pathfinder::adjustTargetDestination` (AIPathfind.cpp:5428-5487).
    pub fn adjust_target_destination(
        &self,
        dest: &mut Vec3,
        unit_radius: f32,
        seeker_id: u32,
        claimed: &HashSet<GridPos>,
        ground_source: &PathfindingGround<'_>,
        in_range: impl Fn(Vec3) -> bool,
    ) -> bool {
        let (radius, center_in_cell) = Self::radius_and_center(unit_radius, self.grid_size);
        let mut adjust_dest = *dest;
        if !center_in_cell {
            let half = self.grid_size * 0.5;
            adjust_dest.x += half;
            adjust_dest.z += half;
        }
        let cell = self.world_to_grid(adjust_dest);
        if !self.is_valid_pos(cell) {
            return false;
        }
        if self.check_for_target(
            cell.x,
            cell.y,
            radius,
            center_in_cell,
            seeker_id,
            claimed,
            ground_source,
            &in_range,
            dest,
        ) {
            return true;
        }
        const MAX_CELLS_TO_TRY: i32 = 400;
        let mut limit = MAX_CELLS_TO_TRY;
        let mut i = cell.x;
        let mut j = cell.y;
        let mut delta = 1;
        while limit > 0 {
            for _ in 0..delta {
                i += 1;
                limit -= 1;
                if self.check_for_target(
                    i,
                    j,
                    radius,
                    center_in_cell,
                    seeker_id,
                    claimed,
                    ground_source,
                    &in_range,
                    dest,
                ) {
                    return true;
                }
            }
            for _ in 0..delta {
                j += 1;
                limit -= 1;
                if self.check_for_target(
                    i,
                    j,
                    radius,
                    center_in_cell,
                    seeker_id,
                    claimed,
                    ground_source,
                    &in_range,
                    dest,
                ) {
                    return true;
                }
            }
            delta += 1;
            for _ in 0..delta {
                i -= 1;
                limit -= 1;
                if self.check_for_target(
                    i,
                    j,
                    radius,
                    center_in_cell,
                    seeker_id,
                    claimed,
                    ground_source,
                    &in_range,
                    dest,
                ) {
                    return true;
                }
            }
            for _ in 0..delta {
                j -= 1;
                limit -= 1;
                if self.check_for_target(
                    i,
                    j,
                    radius,
                    center_in_cell,
                    seeker_id,
                    claimed,
                    ground_source,
                    &in_range,
                    dest,
                ) {
                    return true;
                }
            }
            delta += 1;
        }
        false
    }

    /// C++ linePassableCallback occupancy (AIPathfind.cpp:9553-9575): the
    /// cell's `checkForMovement` with `considerTransient == false` bails on
    /// `allyFixedCount` or `enemyFixed`.
    pub(super) fn occupancy_blocks_line(&self, pos: GridPos) -> bool {
        self.occupancy_blocks_line_on(pos, self.query_layer_enum())
    }

    pub(super) fn occupancy_blocks_line_on(&self, pos: GridPos, layer: PathfindLayerEnum) -> bool {
        self.patch_occupant_blocks(pos, layer, false, self.query_seeker_infantry)
    }

    pub(super) fn line_cell_ok_on(
        &self,
        cell: GridPos,
        surfaces: u32,
        is_crusher: bool,
        allow_pinched: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        unpinched_cliff_passable: bool,
        layer: PathfindLayerEnum,
    ) -> bool {
        if !self.is_valid_pos(cell) {
            return false;
        }
        if !allow_pinched && self.is_pinched(cell) {
            return false;
        }
        if self.occupancy_blocks_line_on(cell, layer) {
            return false;
        }
        if !self.diameter_allows(is_crusher, cell) {
            return false;
        }
        if unpinched_cliff_passable
            && self.resolved_cell_type(layer, cell) == PathfindCellType::Cliff
            && !self.is_pinched(cell)
        {
            return true;
        }
        self.cell_passable_for_layer(cell, layer, surfaces, is_crusher)
    }

    /// C++ `isLinePassable` on the **anchor node's layer** (AIPathfind.cpp:501-502).
    pub(super) fn line_passable_on_layer(
        &self,
        from: GridPos,
        to: GridPos,
        surfaces: u32,
        is_crusher: bool,
        allow_pinched: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        unpinched_cliff_passable: bool,
        layer: PathfindLayerEnum,
    ) -> bool {
        if from == to {
            return true;
        }
        // C++ iterateCellsAlongLine returns success immediately on a null cell.
        if !self.is_valid_pos(from) {
            return true;
        }
        let clear = |cell| self.line_cell_ok_on(
            cell, surfaces, is_crusher, allow_pinched, seeker_player,
            crusher_level, unpinched_cliff_passable, layer,
        );
        if !clear(from) {
            return false;
        }
        let mut passable = true;
        generals_sim::pathfinding::visit_cell_line(
            (from.x, from.y), (to.x, to.y),
            |_, next| {
                let cell = GridPos::new(next.0, next.1);
                if !self.is_valid_pos(cell) {
                    return false;
                }
                passable = clear(cell);
                passable
            },
        );
        passable
    }

    /// C++ `validLocomotorSurfacesForCellType` + fence crusher exception.
    pub fn cell_passable_for(&self, pos: GridPos, surfaces: u32, is_crusher: bool) -> bool {
        self.cell_passable_for_layer(pos, PathfindLayerEnum::Ground, surfaces, is_crusher)
    }

    /// Owned obstacle cells are open while `ignore_obstacle` is that object.
    pub fn cell_passable_for_ignoring(
        &self,
        pos: GridPos,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
    ) -> bool {
        if self.cell_passable_for(pos, surfaces, is_crusher) {
            return true;
        }
        let Some(id) = ignore_obstacle.filter(|id| *id != 0) else {
            return false;
        };
        self.cell_type(pos) == PathfindCellType::Obstacle
            && self
                .obstacle_owner(pos)
                .is_some_and(|(owner, _, _)| owner == id)
    }

    /// C++ `Pathfinder::getRadiusAndCenter` (AIPathfind.cpp:9670-9696). MAX_RADIUS=2.
    pub fn radius_and_center(unit_radius: f32, grid_size: f32) -> (i32, bool) {
        let cell = grid_size.max(1.0);
        let mut diameter = 2.0 * unit_radius;
        if diameter > cell && diameter < 2.0 * cell {
            diameter = 2.0 * cell;
        }
        let mut radius = real_to_int_floor(diameter / cell + 0.3);
        let mut center_in_cell = false;
        if radius == 0 {
            radius = 1;
        }
        if (radius & 1) != 0 {
            center_in_cell = true;
        }
        radius /= 2;
        if radius > MAX_PATHFIND_RADIUS {
            radius = MAX_PATHFIND_RADIUS;
            center_in_cell = true;
        }
        (radius, center_in_cell)
    }

    /// C++ getRadiusAndCenter + worldToCell (AIPathfind.cpp:9748-9753).
    pub fn cell_for_unit_position(&self, pos: Vec3, center_in_cell: bool) -> GridPos {
        if center_in_cell {
            GridPos {
                x: real_to_int_floor((pos.x - self.origin.x) / self.grid_size),
                y: real_to_int_floor((pos.z - self.origin.z) / self.grid_size),
            }
        } else {
            GridPos {
                x: real_to_int_floor(0.5 + (pos.x - self.origin.x) / self.grid_size),
                y: real_to_int_floor(0.5 + (pos.z - self.origin.z) / self.grid_size),
            }
        }
    }

    /// C++ checkDestination for the receiving object. Unlike
    /// adjustDestination, this examines the requested footprint once and does
    /// not apply surface, logical-extent or path-diameter checks to each cell.
    /// World-backed views use the receiving object's directional relationship.
    pub(super) fn check_destination_for_object(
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
        let ignored = if has_ai { mover.ignored_obstacle_id.map_or(0, |id| id.0) } else { 0 };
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

    pub(super) fn check_destination_for(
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

    /// Vehicle path width in cells. Infantry stay single-cell.
    pub fn path_diameter_for_unit(unit_radius: f32, grid_size: f32, is_vehicle: bool) -> i32 {
        if !is_vehicle {
            return 1;
        }
        let (radius, _) = Self::radius_and_center(unit_radius, grid_size);
        (2 * radius.max(1)).min(4)
    }

    pub fn set_query_footprint(&mut self, path_diameter: i32, is_crusher: bool) {
        self.query_path_diameter = path_diameter.max(1);
        self.query_is_crusher = is_crusher;
    }

    pub fn query_seeker_id(&self) -> u32 {
        self.query_seeker_id
    }

    pub fn set_query_seeker_id(&mut self, id: u32) {
        self.query_seeker_id = id;
    }

    /// C++ `Pathfinder::clearCellForDiameter` (AIPathfind.cpp:6700-6759).
    pub fn clear_cell_for_diameter(&self, crusher: bool, cell: GridPos, path_diameter: i32) -> i32 {
        clear_cell_for_diameter_impl(
            self.width,
            self.height,
            &self.cell_types,
            &self.fence_bits,
            &self.occ_pos_unit,
            &self.occ_goal_unit,
            &|id| {
                self.query_occupants.get(&id).copied().flatten()
                    .map(|facts| facts.crushable_level)
            },
            crusher,
            cell,
            path_diameter,
        )
    }

    pub(super) fn diameter_allows(&self, crusher: bool, cell: GridPos) -> bool {
        let d = self.query_path_diameter;
        d < 2 || self.clear_cell_for_diameter(crusher, cell, d) == d
    }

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

    /// C++ `PathfindZoneManager::getEffectiveTerrainZone` residual.
    pub(super) fn terrain_zone_equiv(&self, zone: u16) -> u16 {
        self.terrain_path_zone_equivalences()
            .get(zone as usize)
            .copied()
            .unwrap_or(zone)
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
        let surfaces = if mover.locomotor_surfaces == 0 {
            SURFACE_GROUND
        } else {
            mover.locomotor_surfaces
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
            source_layer: PathfindLayerEnum::from_u32(obj.pathfind_layer as u32),
            mover: obj,
            objects,
        };
        self.adjust_to_possible_destination_with_receiver(
            start,
            dest,
            surfaces,
            obj.crusher_level > 0,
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
    pub(super) fn try_zone_adjust(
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

    /// C++ `Pathfinder::tightenPath` (AIPathfind.cpp:8414-8421).
    /// Walk Bresenham from `from` toward `to`; advance `from` to the last
    /// cell that still passes `destination_cell_ok`.
    pub fn tighten_path(
        &self,
        from: &mut Vec3,
        to: Vec3,
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) {
        let start = *from;
        let start_cell = self.world_to_grid(start);
        let goal_cell = self.world_to_grid(to);
        let mut found = false;
        let mut dest_pos = start;
        let mut x0 = start_cell.x;
        let mut y0 = start_cell.y;
        let x1 = goal_cell.x;
        let y1 = goal_cell.y;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            let cell = GridPos::new(x0, y0);
            if self.layer_for_destination(self.grid_to_world(cell, ground_source), ground_source)
                != layer
            {
                break;
            }
            if self.destination_cell_ok(
                cell,
                surfaces,
                is_crusher,
                seeker_player,
                crusher_level,
                layer,
                ground_source,
            ) {
                found = true;
                dest_pos = self.grid_to_world(cell, ground_source);
            } else {
                break;
            }
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
        if found {
            *from = dest_pos;
        }
    }

    /// C++ `Pathfinder::checkPathCost` (AIPathfind.cpp:8338+).
    /// Limited A*; returns `0x7fff0000` when no path.
    pub fn check_path_cost(&self, surfaces: u32, is_crusher: bool, from: Vec3, to: Vec3) -> f32 {
        const MAX_COST: f32 = 0x7fff_0000u32 as f32;
        const MAX_CELL_COUNT: i32 = 500;
        const COST_ORTHO: i32 = 10;
        const COST_DIAG: i32 = 14;
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        if !self.is_valid_pos(start) || !self.is_valid_pos(goal) {
            return MAX_COST;
        }
        if !self.cell_passable_for(start, surfaces, is_crusher)
            && !(self.is_obstacle_fence(start) && is_crusher)
        {
            return MAX_COST;
        }
        if start == goal {
            return 0.0;
        }
        // C++ AIPathfind.cpp:1654-1676 costToGoal: 10*max(dx,dy) + 5*min(dx,dy).
        let heuristic = |c: GridPos| -> i32 {
            let dx = (goal.x - c.x).abs();
            let dy = (goal.y - c.y).abs();
            let dmin = dx.min(dy);
            let dmax = dx.max(dy);
            COST_ORTHO * dmax + (COST_ORTHO * dmin) / 2
        };
        let deltas: [(i32, i32); 8] = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, 1),
            (-1, -1),
            (1, -1),
        ];
        // C++ AIPathfind.cpp costSoFar: cost accumulates along the path, so the
        // direction a cell was entered with affects later turn penalties. State is
        // keyed by (x, y, incoming direction index); NO_DIR marks the start cell,
        // which has no parent and therefore never pays a turn penalty.
        const NO_DIR: i32 = 8;
        let mut open: BinaryHeap<std::cmp::Reverse<(i32, i32, i32, i32, i32)>> = BinaryHeap::new();
        let mut g_score: HashMap<(i32, i32, i32), i32> = HashMap::new();
        let mut closed: HashSet<(i32, i32, i32)> = HashSet::new();
        let h0 = heuristic(start);
        open.push(std::cmp::Reverse((h0, 0, start.x, start.y, NO_DIR)));
        g_score.insert((start.x, start.y, NO_DIR), 0);
        let mut cell_count = 0i32;
        while let Some(std::cmp::Reverse((_f, g, cx, cy, in_dir))) = open.pop() {
            if closed.contains(&(cx, cy, in_dir)) {
                continue;
            }
            closed.insert((cx, cy, in_dir));
            if cx == goal.x && cy == goal.y {
                return g as f32;
            }
            if cell_count > MAX_CELL_COUNT {
                continue;
            }
            let parent = GridPos::new(cx, cy);
            if let Some(link) = self.change_layer_xy(parent) {
                if !closed.contains(&(link.x, link.y, in_dir)) {
                    let key = (link.x, link.y, in_dir);
                    if !g_score.get(&key).is_some_and(|&og| g >= og) {
                        g_score.insert(key, g);
                        let f = g + heuristic(link);
                        open.push(std::cmp::Reverse((f, g, link.x, link.y, in_dir)));
                    }
                }
            }
            let mut neighbor_flags = [false; 8];
            for (i, (dx, dy)) in deltas.iter().enumerate() {
                let nx = cx + dx;
                let ny = cy + dy;
                let nc = GridPos::new(nx, ny);
                if !self.is_valid_pos(nc) {
                    continue;
                }
                if Self::skip_diagonal_if_squeezed(i, &neighbor_flags) {
                    continue;
                }
                if !self.cell_passable_for(nc, surfaces, is_crusher)
                    && !(self.is_obstacle_fence(nc) && is_crusher)
                {
                    continue;
                }
                neighbor_flags[i] = true;
                // C++ allocateInfo returns true for an already-allocated cell,
                // and checkPathCost increments cellCount before the open/closed
                // cost comparison. Every valid neighbor therefore consumes the
                // 500-cell budget, including already-visited and non-improving
                // states (AIPathfind.cpp:8573-8589, 1261-1268).
                cell_count += 1;
                // C++ costSoFar: diagonal moves cost more; pinched cells add
                // 1*COST_DIAGONAL; direction changes add 4/8/16 by turn angle.
                let mut step = if i >= 4 { COST_DIAG } else { COST_ORTHO };
                if self.is_pinched(nc) {
                    step += COST_DIAG;
                }
                if in_dir != NO_DIR {
                    let (pdx, pdy) = deltas[in_dir as usize];
                    if pdx != *dx || pdy != *dy {
                        let dot = pdx * dx + pdy * dy;
                        step += if dot > 0 {
                            4 // 45 degree turn
                        } else if dot == 0 {
                            8 // 90 degree turn
                        } else {
                            16 // 135 degree turn
                        };
                    }
                }
                let ng = g + step;
                let key = (nx, ny, i as i32);
                if closed.contains(&key) || g_score.get(&key).is_some_and(|&og| ng >= og) {
                    continue;
                }
                g_score.insert(key, ng);
                let f = ng + heuristic(nc);
                open.push(std::cmp::Reverse((f, ng, nx, ny, i as i32)));
            }
        }
        MAX_COST
    }

    #[inline]
    pub(super) fn skip_diagonal_if_squeezed(i: usize, neighbor_flags: &[bool; 8]) -> bool {
        const FIRST_DIAGONAL: usize = 4;
        const ADJACENT: [usize; 5] = [0, 1, 2, 3, 0];
        i >= FIRST_DIAGONAL && !neighbor_flags[ADJACENT[i - 4]] && !neighbor_flags[ADJACENT[i - 3]]
    }

    /// C++ `checkChangeLayers`: same-XY connect-layer hop (2D residual).
    pub(super) fn change_layer_xy(&self, cell: GridPos) -> Option<GridPos> {
        let connect = self.ground_connect_layer(cell);
        if connect == 0 {
            return None;
        }
        Some(cell)
    }

    pub(super) fn human_extent_allows(&self, pos: GridPos, is_human: bool) -> bool {
        if !self.is_valid_pos(pos) {
            return false;
        }
        if !is_human {
            return true;
        }
        self.in_logical_extent(pos)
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

    pub(super) fn check_for_adjust_group(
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

    pub(super) fn adjust_destination_on_layer_group(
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

    pub(super) fn line_cell_ok(
        &self,
        cell: GridPos,
        surfaces: u32,
        is_crusher: bool,
        allow_pinched: bool,
        unpinched_cliff_passable: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
    ) -> bool {
        if !self.is_valid_pos(cell) {
            return false;
        }
        // C++ validMovementPosition returns before occupancy when the cell's
        // obstacle is the ignored structure (AIPathfind.cpp:4836-4838). The
        // structure also stamps a fixed occupant; that bit must not veto the
        // dozer who is allowed to leave the footprint.
        if let Some(ignore_id) = ignore_obstacle {
            if ignore_id != 0
                && self.cell_type(cell) == PathfindCellType::Obstacle
                && self.obstacle_owner(cell).map(|(id, _, _)| id) == Some(ignore_id)
            {
                return true;
            }
        }
        let occupied_by_ignored =
            ignore_obstacle.is_some_and(|id| id != 0 && self.ground_position_unit(cell) == id);
        if !allow_pinched && self.is_pinched(cell) && !occupied_by_ignored {
            return false;
        }
        if receiver.is_some_and(|receiver| receiver.blocked_by_occupant(
            self, cell, ignore_obstacle,
            PathfindLayerEnum::from_u32(receiver.mover.pathfind_layer as u32),
        ))
        {
            return false;
        }
        if unpinched_cliff_passable
            && self.cell_type(cell) == PathfindCellType::Cliff
            && !self.is_pinched(cell)
        {
            return true;
        }
        if self.cell_passable_for(cell, surfaces, is_crusher) {
            return true;
        }
        false
    }

    pub(super) fn line_passable_for_receiver(
        &self,
        from: GridPos,
        to: GridPos,
        surfaces: u32,
        is_crusher: bool,
        allow_pinched: bool,
        unpinched_cliff_passable: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
    ) -> bool {
        if from == to {
            return true;
        }
        let mut x0 = from.x;
        let mut y0 = from.y;
        let x1 = to.x;
        let y1 = to.y;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            let cell = GridPos::new(x0, y0);
            if !self.line_cell_ok(
                cell,
                surfaces,
                is_crusher,
                allow_pinched,
                unpinched_cliff_passable,
                ignore_obstacle,
                receiver,
            ) {
                return false;
            }
            if x0 == x1 && y0 == y1 {
                return true;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub(super) fn line_passable_for_receiver_on_layer(
        &self,
        from: GridPos,
        to: GridPos,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
        receiver: Option<LineReceiver<'_>>,
        layer: PathfindLayerEnum,
    ) -> bool {
        if from == to { return true; }
        let (mut x, mut y) = (from.x, from.y);
        let dx = (to.x - x).abs();
        let dy = -(to.y - y).abs();
        let sx = if x < to.x { 1 } else { -1 };
        let sy = if y < to.y { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            let cell = GridPos::new(x, y);
            let terrain_clear = if layer == PathfindLayerEnum::Ground {
                self.line_cell_ok(cell, surfaces, is_crusher, true, false, ignore_obstacle, None)
            } else {
                self.is_valid_pos(cell) && self.cell_passable_for_layer(cell, layer, surfaces, is_crusher)
            };
            if !terrain_clear
                || receiver.is_some_and(|r| r.blocked_by_occupant(self, cell, ignore_obstacle, layer))
            {
                return false;
            }
            if x == to.x && y == to.y { return true; }
            let e2 = 2 * err;
            if e2 >= dy { err += dy; x += sx; }
            if e2 <= dx { err += dx; y += sy; }
        }
    }
    /// Leftover `Pathfinder::isLinePassable` (allowPinched=true variant)
    /// (occupancy.rs:265-273): is_crusher=false, no object occupancy.
    /// `allow_pinched` mirrors C++ isLinePassable's allowPinched flag
    /// (AIUpdate.cpp:1692 passes false; the leftover direct-path probe
    /// passed true, which let a straight line cross pinched cells).
    pub(super) fn leftover_is_line_passable_for_surfaces(
        &self,
        from: GridPos,
        to: GridPos,
        surfaces: u32,
        allow_pinched: bool,
    ) -> bool {
        if from == to {
            return true;
        }
        let mut x0 = from.x;
        let mut y0 = from.y;
        let x1 = to.x;
        let y1 = to.y;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            let cell = GridPos::new(x0, y0);
            if !self.is_valid_pos(cell) {
                return false;
            }
            if self.is_pinched(cell) && !allow_pinched {
                return false;
            }
            if !self.cell_passable_for(cell, surfaces, false) {
                return false;
            }
            if x0 == x1 && y0 == y1 {
                return true;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    /// C++ `Path::optimize` / `optimizeGroundPath` LOS-shortcut + jig removal.
    pub fn optimize_ground_path(
        &self,
        waypoints: &[Vec3],
        surfaces: u32,
        is_crusher: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec<Vec3> {
        self.optimize_ground_path_ex(
            waypoints,
            surfaces,
            is_crusher,
            None,
            if is_crusher { 1 } else { 0 },
            ground_source,
        )
    }

    pub fn optimize_ground_path_ex(
        &self,
        waypoints: &[Vec3],
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec<Vec3> {
        self.optimize_ground_path_ex_layered(
            waypoints,
            &[],
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            ground_source,
        )
        .coords()
    }


    pub(super) fn optimize_path_ex_layered(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        self.optimize_layered_impl(
            waypoints,
            path_layers,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            ground_source,
            None,
            false,
        )
    }

    /// C++ `Path::optimizeGroundPath`, retaining searched PathNode layers.
    pub fn optimize_ground_path_ex_layered(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        self.optimize_layered_impl(
            waypoints,
            path_layers,
            surfaces,
            is_crusher,
            seeker_player,
            crusher_level,
            ground_source,
            None,
            true,
        )
    }

    pub(super) fn optimize_path_with_flags(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        can_optimize: &[bool],
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
    ) -> PathRoute {
        self.optimize_layered_impl(
            waypoints, path_layers, surfaces, is_crusher, seeker_player,
            crusher_level, ground_source, Some(can_optimize), false,
        )
    }

    fn optimize_layered_impl(
        &self,
        waypoints: &[Vec3],
        path_layers: &[u8],
        surfaces: u32,
        is_crusher: bool,
        seeker_player: Option<u32>,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
        can_optimize: Option<&[bool]>,
        ground_path: bool,
    ) -> PathRoute {
        let len = waypoints.len();
        let points = waypoints.iter().enumerate().map(|(i, &position)| {
            let layer = if path_layers.len() == len {
                path_layers[i]
            } else {
                self.layer_for_destination(position, ground_source) as u8
            };
            (position, layer, can_optimize.is_some_and(|flags| flags[i]))
        });
        PathRoute::optimize_grid_route(
            points,
            ground_path.then_some(self.grid_size),
            can_optimize.is_some(),
            |anchor, far, layer, layers_uniform| {
                let a = self.world_to_grid(waypoints[anchor]);
                let b = self.world_to_grid(waypoints[far]);
                self.line_passable_on_layer(
                    a,
                    b,
                    surfaces,
                    is_crusher,
                    false,
                    seeker_player,
                    crusher_level,
                    true,
                    layer,
                ) || (layers_uniform
                    && !self.span_crosses_solid_obstacle(waypoints, anchor, far)
                    && self.collinear_cells_force_passable(waypoints, anchor, far))
            },
        )
    }


    /// C++ `Path::optimize` H/V/diag force-passable (AIPathfind.cpp:511-551).
    /// A* already walked these cells; pinched occupancy on a straight jog
    /// must not keep every cell center.
    pub(super) fn collinear_cells_force_passable(
        &self,
        waypoints: &[Vec3],
        from: usize,
        to: usize,
    ) -> bool {
        if to <= from {
            return true;
        }
        let cell = self.grid_size;
        let eps = cell * 0.15;
        let bx = waypoints[to].x - waypoints[from].x;
        let bz = waypoints[to].z - waypoints[from].z;
        if (bx.abs() - cell).abs() < eps && (bz.abs() - cell).abs() < eps {
            return true;
        }
        let horiz = bx.abs() < eps;
        let vert = bz.abs() < eps;
        let diag_pos = (bx - bz).abs() < eps;
        let diag_neg = (bx + bz).abs() < eps;
        if !horiz && !vert && !diag_pos && !diag_neg {
            return false;
        }
        for i in from..to {
            let dx = waypoints[i + 1].x - waypoints[i].x;
            let dz = waypoints[i + 1].z - waypoints[i].z;
            if horiz && dx.abs() >= eps {
                return false;
            }
            if vert && dz.abs() >= eps {
                return false;
            }
            if diag_pos && (dx - dz).abs() >= eps {
                return false;
            }
            if diag_neg && (dx + dz).abs() >= eps {
                return false;
            }
        }
        true
    }

    /// C++ `groundPathPassableCallback` / `clearCellForDiameter`
    /// (AIPathfind.cpp:9602-9613, 6721-6733): the optimize LOS walk refuses
    /// any solid CELL_OBSTACLE cell in the span. Crusher fences stay exempt.
    pub(super) fn span_crosses_solid_obstacle(
        &self,
        waypoints: &[Vec3],
        from: usize,
        to: usize,
    ) -> bool {
        let a = self.world_to_grid(waypoints[from]);
        let b = self.world_to_grid(waypoints[to]);
        let (mut x0, mut y0) = (a.x, a.y);
        let (x1, y1) = (b.x, b.y);
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            let cell = GridPos::new(x0, y0);
            if self.cell_type(cell) == PathfindCellType::Obstacle && !self.is_obstacle_fence(cell) {
                return true;
            }
            if x0 == x1 && y0 == y1 {
                return false;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }
}
