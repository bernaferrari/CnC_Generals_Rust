//! Dynamic position and goal occupancy, movement predicates, and save/load goal restoration.
use super::*;

impl PathfindingGrid {
    /// A wide unit can overlap the map even with its center outside it.
    /// Only the exact unset pair has no footprint. Clip the half-open
    /// ranges before visiting cells, including at saturated coordinates.
    #[inline]
    fn footprint_ranges(
        &self,
        cell: (i32, i32),
        radius: i32,
        centered: bool,
    ) -> [std::ops::Range<i32>; 2] {
        if cell == (-1, -1) {
            return [0..0, 0..0];
        }
        let above = radius + i32::from(centered);
        let axis = |coordinate: i32, limit: i32| {
            coordinate.saturating_sub(radius).max(0)..coordinate.saturating_add(above).min(limit)
        };
        [axis(cell.0, self.width), axis(cell.1, self.height)]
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
        let mut changes = FootprintOccupancyChanges::new();
        let [xs, ys] = self.footprint_ranges((cell.x, cell.y), radius, center);
        for x in xs {
            for y in ys.clone() {
                let pos = GridPos::new(x, y);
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
        if old == (-1, -1) {
            return;
        }
        let (radius, center) = Self::radius_and_center(radius, self.grid_size);
        let mut removed = 0;
        let [xs, ys] = self.footprint_ranges(old, radius, center);
        for x in xs {
            for y in ys.clone() {
                let idx = y as usize * self.width as usize + x as usize;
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
        let layer = PathfindLayerEnum::from_u32(object.motion.pathfind_layer as u32);
        PathPositionFootprint {
            unit_id: object.id.0,
            radius: object.geometry_info().bounding_circle_radius(),
            layer: object.motion.pathfind_layer,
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
                    object.motion.navigation.pathfind_goal_layer,
                    goal,
                    true,
                );
            } else {
                self.update_path_goal_cell(PathGoalUpdate {
                    unit_id: object.id.0,
                    radius,
                    old_cell: (-1, -1),
                    old_layer: object.motion.pathfind_layer,
                    new_layer: object.motion.pathfind_layer,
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
    #[cfg(test)]
    pub(in super::super) fn has_blocking_fixed_occupant(&self, pos: GridPos, crusher_level: u8) -> bool {
        self.has_blocking_fixed_occupant_on(pos, crusher_level, self.query_layer_enum())
    }

    pub(in super::super) fn has_blocking_fixed_occupant_on(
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

    /// C++ `AIUpdateInterface::isAircraftThatAdjustsDestination` (HOVER/WINGS).
    pub fn is_aircraft_that_adjusts_destination(obj: &Object) -> bool {
        let has_cur = obj
            .motion.locomotor.cur_locomotor_name
            .as_ref()
            .is_some_and(|name| !name.is_empty());
        if !has_cur {
            return false;
        }
        matches!(
            obj.motion.locomotor.loco_appearance,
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
        if obj.motion.locomotor.locomotor_surfaces == LOCO_SURFACE_AIR {
            return false;
        }
        let has_cur = obj
            .motion.locomotor.cur_locomotor_name
            .as_ref()
            .is_some_and(|name| !name.is_empty());
        // C++ m_curLocomotor == NULL returns false even with no set.
        if !has_cur {
            return false;
        }
        if (obj.motion.locomotor.locomotor_surfaces & LOCO_SURFACE_AIR) != 0 {
            return false;
        }
        if obj.status.disabled_held {
            return false;
        }
        if obj.is_above_terrain() && obj.motion.physics_motion.allow_to_fall {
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
        let [xs, ys] = self.footprint_ranges((cell.x, cell.y), radius, center);
        for x in xs {
            for y in ys.clone() {
                let pos = GridPos::new(x, y);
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
        if old == (-1, -1) {
            return;
        }
        let (radius, center) = Self::radius_and_center(selection_radius, self.grid_size);
        let [xs, ys] = self.footprint_ranges(old, radius.max(1), center);
        let mut removed = 0;
        for x in xs {
            for y in ys.clone() {
                let idx = y as usize * self.width as usize + x as usize;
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
        let [xs, ys] = self.footprint_ranges((cell.x, cell.y), radius, center);
        for x in xs {
            for y in ys.clone() {
                self.stamp_aircraft_goal_cell(GridPos::new(x, y), unit_id);
            }
        }
        (cell.x, cell.y)
    }

    pub fn has_other_aircraft_goal(&self, pos: GridPos) -> bool {
        let id = self.goal_aircraft(pos);
        id != 0 && (self.query_seeker_id == 0 || id != self.query_seeker_id)
    }

    pub(in super::super) fn stamp_aircraft_goal_cell(&mut self, pos: GridPos, unit_id: u32) {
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
    fn aircraft_goal_footprint(&self, obj: &Object) -> Option<[std::ops::Range<i32>; 2]> {
        if !obj.is_alive()
            || obj.is_kind_of(KindOf::Immobile)
            || Self::is_doing_ground_movement(obj)
            || !Self::is_aircraft_that_adjusts_destination(obj)
        {
            return None;
        }
        let (x, y) = obj.motion.navigation.pathfind_goal_cell;
        if x == -1 && y == -1 {
            return None;
        }
        let (radius, center) =
            Self::radius_and_center(obj.geometry_info().bounding_circle_radius(), self.grid_size);
        Some(self.footprint_ranges((x, y), radius, center))
    }

    /// Current grid claims, excluding the seeker's own reservation.
    pub(in super::super) fn aircraft_goal_claims(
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

    /// AIUpdateInterface::loadPostProcess uses the center of every saved
    /// cell. Classic then rounds a wide footprint up again in updateGoal.
    /// Enhanced restores wide units at the corner to preserve their anchor.
    fn saved_goal_position(&self, cell: GridPos, radius: f32) -> Vec3 {
        let corner = self.cell_corner_xz(cell);
        let (_, centered) = Self::radius_and_center(radius, self.grid_size);
        let offset = if !self.courtesy || centered {
            self.grid_size * 0.5
        } else {
            0.0
        };
        Vec3::new(corner.x + offset, 0.0, corner.y + offset)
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
                && object.transit.contained_by.is_none()
                && object.is_alive()
            {
                let (x, y) = object.motion.navigation.pathfind_cur_cell;
                let cell = GridPos::new(x, y);
                // Object::xfer may already have claimed this cell before
                // restoring the saved layer. Replaying that pose on the
                // bridge would block two independent routes with one actor.
                if (x, y) != (-1, -1) && self.ground_position_unit(cell) != object.id.0 {
                    let footprint = self.path_position_footprint(object);
                    self.stamp_path_position_cell(&footprint, cell);
                }
            }
            let position = if moving {
                let (x, y) = object.motion.navigation.pathfind_goal_cell;
                if (x, y) == (-1, -1) {
                    continue;
                }
                self.saved_goal_position(GridPos::new(x, y), radius)
            } else {
                // An idle AI instead registers its current object position.
                object.get_position()
            };
            let (cell, ground_layer) = if object.is_kind_of(KindOf::Immobile) {
                ((-1, -1), None)
            } else if Self::is_doing_ground_movement_full(object) {
                let layer = object.motion.pathfind_layer;
                let target_layer = PathfindLayerEnum::from_u32(layer as u32);
                let (_, center) = Self::radius_and_center(radius, self.grid_size);
                let target_cell = self.cell_for_unit_position(position, center);
                let unchanged = (target_cell.x, target_cell.y) == (-1, -1)
                    && object.motion.navigation.pathfind_goal_layer == layer;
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
                    old_layer: object.motion.navigation.pathfind_goal_layer,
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
                    object.motion.navigation.pathfind_goal_layer,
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
                let layer = object.motion.pathfind_layer;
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
    pub(in super::super) fn stamp_aircraft_goal_from_object(&mut self, obj: &Object) {
        let Some([xs, ys]) = self.aircraft_goal_footprint(obj) else {
            return;
        };
        for i in xs {
            for j in ys.clone() {
                self.stamp_aircraft_goal_cell(GridPos::new(i, j), obj.id.0);
            }
        }
    }
}
