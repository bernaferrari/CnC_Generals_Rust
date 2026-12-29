//! Retained cell owners, movement costs and footprint occupancy.
use super::*;

impl PathfindingGrid {
    /// Whether the resolved C++ PathfindCell already owns an info record.
    /// Occupancy, aircraft goals and obstacle cells retain their info between
    /// searches; a free cell receives the next query's coordinates instead.
    pub(in crate::game_logic::pathfinding) fn has_retained_cell_info(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
    ) -> bool {
        let (resolved_layer, cell_type) = self.path_cell_on_layer(pos, layer);
        if self
            .occupancy_unit_ids(pos, resolved_layer)
            .is_some_and(|(position, goal)| position != 0 || goal != 0)
        {
            return true;
        }
        cell_type == PathfindCellType::Obstacle
            || (resolved_layer == PathfindLayerEnum::Ground && self.goal_aircraft(pos) != 0)
    }

    /// C++ getCell occupancy resolves missing or impassable layer cells to ground.
    pub(in crate::game_logic::pathfinding) fn occupancy_bits(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
    ) -> OccBits {
        self.raw_occupancy_bits(pos, layer)
            .ignoring_unit(self.query_ignore_unit_id)
    }

    /// Cell observations without the current search's ignore filter.
    #[inline]
    pub(in crate::game_logic::pathfinding) fn raw_occupancy_bits(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
    ) -> OccBits {
        self.raw_occupancy_bits_with(pos, layer, |id| {
            self.occupant_slots
                .get(&id)
                .and_then(|slots| slots.observed)
        })
    }

    /// Cell observations with occupant facts from an explicit source.
    #[inline]
    pub(in crate::game_logic::pathfinding) fn raw_occupancy_bits_with(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        facts: impl Fn(u32) -> Option<OccupantFacts>,
    ) -> OccBits {
        let Some((position, goal)) = self.occupancy_unit_ids(pos, layer) else {
            return OccBits::default();
        };
        OccBits::from_cell(goal, position, facts)
    }

    /// Stored position and goal IDs on the C++ `getCell` resolved layer.
    /// Consumers that only use these identities avoid resolving either owner's facts.
    #[inline]
    pub(in crate::game_logic::pathfinding) fn occupancy_unit_ids(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<(u32, u32)> {
        if layer.is_elevated()
            && self
                .layer_cell_type(layer as u8, pos)
                .is_some_and(|ty| ty != PathfindCellType::Impassable)
        {
            let occ = self.layer_occ.get(&(layer as u8))?;
            let key = (pos.x, pos.y);
            return Some((
                occ.occ_pos_unit.get(&key).copied().unwrap_or(0),
                occ.occ_goal_unit.get(&key).copied().unwrap_or(0),
            ));
        }
        let index = self.bit_index(pos)?;
        Some((self.occ_pos_unit[index], self.occ_goal_unit[index]))
    }

    #[inline]
    pub(in crate::game_logic::pathfinding) fn position_occupant_facts(
        &self,
        position: u32,
        mover: u32,
    ) -> Option<OccupantFacts> {
        if position == 0 || position == mover || position == self.query_ignore_unit_id {
            return None;
        }
        self.occupant_slots
            .get(&position)
            .and_then(|slots| slots.observed)
    }

    /// Replace the transient membership for a single group order. An empty
    /// slice ends the order without discarding storage for the next group.
    pub(crate) fn set_departing(&mut self, units: &[ObjectId]) {
        self.departing.clear();
        if self.courtesy {
            self.departing.extend(units.iter().copied());
        }
    }

    /// Resolve one stored occupant as `mover` observes it in the receiving
    /// world (C++ `findObjectByID`, `obj->getRelationship(unit)` and
    /// `canCrushOrSquish`, AIPathfind.cpp:4943-4953, 5009-5063). `None` when the
    /// occupant no longer exists, which C++ skips (`if (unit)`).
    pub(in crate::game_logic::pathfinding) fn resolve_occupant(
        objects: HostObjectRead<'_>,
        mover: Option<&Object>,
        id: u32,
        player_ally_masks: &[u16; 16],
        courtesy: Option<&game_engine::common::fast_hash::FxHashSet<ObjectId>>,
    ) -> Option<OccupantFacts> {
        let unit = objects.lookup(&ObjectId(id))?;
        if courtesy.is_some_and(|departing| {
            mover.is_some_and(|mover| {
                mover.owner_player_id.is_some()
                    && mover.owner_player_id == unit.owner_player_id
                    && !unit.is_kind_of(KindOf::Immobile)
                    && !unit.is_kind_of(KindOf::Structure)
                    && (unit.is_kind_of(KindOf::Infantry)
                        || unit.status.moving
                        || !matches!(
                            unit.ai_state(),
                            crate::game_logic::AIState::Idle
                                | crate::game_logic::AIState::Attacking
                        )
                        || departing.contains(&ObjectId(id)))
            })
        }) {
            return None;
        }
        // Order matters: whether the seeker considers the unit an ally.
        let allied = mover.is_some_and(|mover| match objects.relationship(mover, unit) {
            Some(relationship) => {
                relationship == game_engine::common::game_common::Relationship::Allies
            }
            None => Self::player_mask_allied(mover, unit, player_ally_masks),
        });
        Some(OccupantFacts {
            allied,
            has_ai: unit.has_ai_update_interface(),
            infantry: unit.is_kind_of(KindOf::Infantry),
            can_crush: mover.is_some_and(|mover| mover.can_crush_or_squish(unit, allied)),
            crushable_level: unit.motion.collision.crushable_level,
        })
    }

    /// Resolve every stored occupant as the query seeker observes it, from the
    /// receiving world's live objects, for this search's occupancy checks.
    pub fn bind_query_occupants(&mut self, objects: HostObjectRead<'_>, seeker: Option<ObjectId>) {
        // Without a live seeker, C++ checks run with `obj == NULL`.
        let mover = seeker
            .filter(|id| id.0 != 0)
            .and_then(|id| objects.lookup(&id));
        self.query_occupants_seeker = mover.map_or(0, |mover| mover.id.0);
        self.query_seeker_infantry = mover.is_some_and(|mover| mover.is_kind_of(KindOf::Infantry));
        // Release historical peak capacity after large drops in occupancy.
        let peak_limit = self.occupant_slots.len().saturating_mul(4).max(64);
        if self.occupant_slots.capacity() > peak_limit {
            self.occupant_slots.shrink_to_fit();
        }
        // Ground and elevated claims already share one entry per ID.
        // Rebinding changes only what the current seeker observes.
        for (&id, slots) in &mut self.occupant_slots {
            slots.observed = Self::resolve_occupant(
                objects,
                mover,
                id,
                &self.player_ally_masks,
                self.courtesy.then_some(&self.departing),
            );
        }
    }

    /// Relationship for an object view without its world's player/team tables
    /// (standalone grid fixtures): owner-player ALLIES via the admitted masks.
    fn player_mask_allied(mover: &Object, unit: &Object, player_ally_masks: &[u16; 16]) -> bool {
        let owner = |object: &Object| object.owner_player_id.unwrap_or(object.team as u32);
        let (seeker, other) = (owner(mover), owner(unit));
        seeker == other || player_ally_masks[seeker.min(15) as usize] & (1u16 << other.min(15)) != 0
    }

    pub(in crate::game_logic::pathfinding) fn occupancy_cost(
        &self,
        pos: GridPos,
        seeker_is_infantry: bool,
        start: Option<GridPos>,
    ) -> Option<f32> {
        self.occupancy_cost_on_layer(pos, seeker_is_infantry, start, self.query_layer_enum())
    }

    /// One cell of C++ `checkForMovement` with `considerTransient == false`
    /// (AIPathfind.cpp:4971-5075) as consumed by `examineNeighboringCells`
    /// (AIPathfind.cpp:6241-6291): `None` is `enemyFixed`; otherwise the extra
    /// cost of `allyMoving` near the start plus `allyFixedCount > 0`.
    pub(in crate::game_logic::pathfinding) fn occupancy_cost_on_layer(
        &self,
        pos: GridPos,
        seeker_is_infantry: bool,
        start: Option<GridPos>,
        layer: PathfindLayerEnum,
    ) -> Option<f32> {
        const ALLY_COST: f32 = 3.0 * std::f32::consts::SQRT_2;
        // `if (!obj) return true;` and NO_UNITS / own position: nothing to check.
        if self.query_occupants_seeker == 0 {
            return Some(0.0);
        }
        let Some((position, goal)) = self.occupancy_unit_ids(pos, layer) else {
            return Some(0.0);
        };
        let Some(occupant) = self.position_occupant_facts(position, self.query_occupants_seeker)
        else {
            return Some(0.0);
        };
        if position != goal {
            // Moving units are only checked when considering transients; an
            // allied one still marks allyMoving.
            let near = start.is_some_and(|s| (pos.x - s.x).abs() < 10 && (pos.y - s.y).abs() < 10);
            return Some(if occupant.allied && near {
                ALLY_COST
            } else {
                0.0
            });
        }
        // UNIT_PRESENT_FIXED.
        if seeker_is_infantry && occupant.infantry {
            return Some(0.0); // INFANTRY_MOVES_THROUGH_INFANTRY
        }
        if occupant.allied {
            return Some(ALLY_COST);
        }
        occupant.can_crush.then_some(0.0)
    }

    /// C++ `checkForMovement` occupancy used by `patchPath`
    /// (AIPathfind.cpp:10419-10442): any `allyFixedCount` or `enemyFixed` stops
    /// the patch.
    pub(in crate::game_logic::pathfinding) fn patch_cell_occupied(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        consider_transient: bool,
        seeker_is_infantry: bool,
        radius: i32,
        center_in_cell: bool,
    ) -> bool {
        let above = if center_in_cell { radius + 1 } else { radius };
        for x in (cell.x - radius)..(cell.x + above) {
            for y in (cell.y - radius)..(cell.y + above) {
                let p = GridPos::new(x, y);
                if !self.is_valid_pos(p) {
                    return true;
                }
                if self.patch_occupant_blocks(p, layer, consider_transient, seeker_is_infantry) {
                    return true;
                }
            }
        }
        false
    }

    /// One cell of C++ `checkForMovement` for `patchPath`: a checked occupant
    /// (fixed, or moving when transients count) that the seeker considers an
    /// ally, or cannot crush, blocks (AIPathfind.cpp:5007-5066).
    pub(in crate::game_logic::pathfinding) fn patch_occupant_blocks(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        consider_transient: bool,
        seeker_is_infantry: bool,
    ) -> bool {
        if self.query_occupants_seeker == 0 {
            return false;
        }
        let Some((position, goal)) = self.occupancy_unit_ids(pos, layer) else {
            return false;
        };
        if position != goal && !consider_transient {
            return false;
        }
        self.position_occupant_facts(position, self.query_occupants_seeker)
            .is_some_and(|occupant| {
                !(seeker_is_infantry && occupant.infantry)
                    && (occupant.allied || !occupant.can_crush)
            })
    }

    /// C++ `PathfindCell::getConnectLayer` hop target (same XY, other layer).
    pub(in crate::game_logic::pathfinding) fn connect_layer_of(
        &self,
        pos: GridPos,
        current: PathfindLayerEnum,
    ) -> Option<PathfindLayerEnum> {
        if matches!(
            current,
            PathfindLayerEnum::Ground | PathfindLayerEnum::Invalid
        ) {
            let cl = self.ground_connect_layer(pos);
            if cl != 0 {
                return Some(PathfindLayerEnum::from_u32(cl as u32));
            }
            return None;
        }
        if current as u8 == LAYER_WALL_ID
            && self.wall_cells.bounds().is_some()
            && !self.wall_classified_as_bridge
        {
            return None;
        }
        self.bridge_layers
            .iter()
            .find(|layer| layer.id == current as u8)
            .and_then(|layer| layer.cells.get(&(pos.x, pos.y)))
            .and_then(|(_, connect)| {
                if *connect != 0 && *connect != current as u8 {
                    Some(PathfindLayerEnum::from_u32(*connect as u32))
                } else {
                    None
                }
            })
    }

    /// C++ `examineNeighboringCells` attackDistance occupancy (AIPathfind.cpp:6228-6310).
    /// `None` = enemyFixed skip. Extra is added to the ortho/diag step.
    pub(in crate::game_logic::pathfinding) fn attack_step_occupancy(
        &self,
        pos: GridPos,
        start: GridPos,
        seeker_is_infantry: bool,
        is_vehicle: bool,
        layer: PathfindLayerEnum,
    ) -> Option<i32> {
        const COST_ORTHO: i32 = 10;
        let movement = self.occupancy_cost_on_layer(pos, seeker_is_infantry, Some(start), layer)?;
        let mut extra = (movement * 10.0).round() as i32;
        // checkForMovement sets allyGoal from the cell flags alone, before the
        // own/ignored-unit checks (AIPathfind.cpp:4996-4998): UNIT_GOAL or
        // UNIT_GOAL_OTHER_MOVING, whatever the goal owner's relationship.
        let raw = self.raw_occupancy_bits(pos, layer);
        if raw.goal_unit != 0 && raw.goal_unit != raw.pos_unit {
            extra += if is_vehicle {
                3 * COST_ORTHO
            } else {
                COST_ORTHO
            };
        }
        Some(extra)
    }

    /// C++ `Pathfinder::updatePos` / `updateGoal` cell stamp. Return the
    /// previous owner only when a ground or layered slot actually changes.
    pub(in crate::game_logic::pathfinding) fn replace_occupancy_slot(
        &mut self,
        pos: GridPos,
        goal: bool,
        unit_id: u32,
        layer: PathfindLayerEnum,
    ) -> Option<u32> {
        let previous = if (layer as u8) > PathfindLayerEnum::Ground as u8
            && self.layer_cell_type(layer as u8, pos).is_some()
        {
            let occ = self.layer_occ.entry(layer as u8).or_default();
            let key = (pos.x, pos.y);
            if goal {
                // C++ stores one goal unit per cell: a newer owner replaces it.
                occ.occ_goal_unit.insert(key, unit_id).unwrap_or(0)
            } else {
                let previous = occ.occ_pos_unit.get(&key).copied().unwrap_or(0);
                let goal_id = occ.occ_goal_unit.get(&key).copied().unwrap_or(0);
                if previous != 0 && previous == goal_id {
                    return None;
                }
                occ.occ_pos_unit.insert(key, unit_id);
                previous
            }
        } else {
            let idx = self.bit_index(pos)?;
            let slot = if goal {
                &mut self.occ_goal_unit[idx]
            } else {
                let previous = self.occ_pos_unit[idx];
                if previous != 0 && previous == self.occ_goal_unit[idx] {
                    return None;
                }
                &mut self.occ_pos_unit[idx]
            };
            std::mem::replace(slot, unit_id)
        };
        (previous != unit_id).then_some(previous)
    }

    #[cfg(test)]
    pub(in crate::game_logic::pathfinding) fn mark_occupancy(
        &mut self,
        pos: GridPos,
        goal: bool,
        unit_id: u32,
        layer: PathfindLayerEnum,
    ) {
        let mut changes = FootprintOccupancyChanges::new();
        changes.record(self.replace_occupancy_slot(pos, goal, unit_id, layer));
        self.count_footprint_occupancy(changes, goal, unit_id);
    }

    pub(in crate::game_logic::pathfinding) fn count_footprint_occupancy(
        &mut self,
        mut changes: FootprintOccupancyChanges,
        goal: bool,
        unit_id: u32,
    ) {
        if unit_id != 0 && changes.added != 0 {
            *self
                .occupant_slots
                .entry(unit_id)
                .or_default()
                .count_mut(goal) += changes.added;
        }
        let displaced = &mut changes.displaced[..changes.displaced_count];
        displaced.sort_unstable();
        for same_owner in displaced.chunk_by(|a, b| a == b) {
            self.remove_occupant_slots(same_owner[0], goal, same_owner.len());
        }
    }

    pub(in crate::game_logic::pathfinding) fn remove_occupant_slots(
        &mut self,
        unit_id: u32,
        goal: bool,
        count: usize,
    ) {
        if unit_id == 0 || count == 0 {
            return;
        }
        let mut entry = match self.occupant_slots.entry(unit_id) {
            std::collections::hash_map::Entry::Occupied(entry) => entry,
            std::collections::hash_map::Entry::Vacant(_) => unreachable!("missing cell owner"),
        };
        let slots = entry.get_mut().count_mut(goal);
        assert!(*slots >= count, "removed more slots than the owner claimed");
        *slots -= count;
        if entry.get().is_empty() {
            entry.remove();
        }
    }

    /// Bulk grid replacement and layer removal copy/drop raw cell storage.
    pub(in crate::game_logic::pathfinding) fn rebuild_occupant_slots(&mut self) {
        self.occupant_slots.clear();
        let positions = self.occ_pos_unit.iter().chain(
            self.layer_occ
                .values()
                .flat_map(|layer| layer.occ_pos_unit.values()),
        );
        for &id in positions.filter(|&&id| id != 0) {
            self.occupant_slots.entry(id).or_default().positions += 1;
        }
        let goals = self.occ_goal_unit.iter().chain(
            self.layer_occ
                .values()
                .flat_map(|layer| layer.occ_goal_unit.values()),
        );
        for &id in goals.filter(|&&id| id != 0) {
            self.occupant_slots.entry(id).or_default().goals += 1;
        }
    }
}
