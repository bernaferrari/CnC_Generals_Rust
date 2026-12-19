//! `ShroudManager` visibility updates, spatial/footprint queries, and host object cache.

use super::*;
use log::{debug, trace};

impl ShroudManager {
    /// Count the driving map's footprint cells for C++ object-shroud mixing.
    /// Off-map cells have no COIs (PartitionManager.cpp:1619-1622). An
    /// uninitialized map likewise contributes no cells; never consult another
    /// world's partition or clone mutable grid state to answer this query.
    pub fn count_footprint_cells(
        &self,
        player_id: u32,
        cells: &[(i32, i32)],
    ) -> PartitionCellShroudCounts {
        let mut counts = PartitionCellShroudCounts::default();
        let Some(grid) = self.shroud_grid.as_ref() else {
            return counts;
        };
        let player = player_id as usize;
        if player >= MAX_PLAYER_COUNT {
            return counts;
        }
        for &(x, y) in cells {
            if let Some(cell) = grid.get_cell(x as usize, y as usize) {
                cell.shroud_levels[player].count(&mut counts);
            }
        }
        counts
    }

    /// Count one footprint for several viewers, resolving each cell once.
    pub fn count_footprint_cells_for_players(
        &self,
        cells: &[(i32, i32)],
        players: PlayerMask,
    ) -> [PartitionCellShroudCounts; MAX_PLAYER_COUNT] {
        let mut counts = [PartitionCellShroudCounts::default(); MAX_PLAYER_COUNT];
        let Some(grid) = self.shroud_grid.as_ref() else { return counts };
        let players = players & ((1 << MAX_PLAYER_COUNT) - 1);
        if players == 0 {
            return counts;
        }

        if let &[(x, y)] = cells {
            if let Some(cell) = grid.get_cell(x as usize, y as usize) {
                let mut pending = players;
                while pending != 0 {
                    let viewer = pending.trailing_zeros() as usize;
                    pending &= pending - 1;
                    cell.shroud_levels[viewer].count(&mut counts[viewer]);
                }
            }
            return counts;
        }

        for chunk in cells.chunks(15) {
            let mut packed = 0;
            let mut total = 0;
            for &(x, y) in chunk {
                if let Some(cell) = grid.get_cell(x as usize, y as usize) {
                    packed += cell.packed_shroud_counts;
                    total += 1;
                }
            }
            let mut pending = players;
            while pending != 0 {
                let viewer = pending.trailing_zeros() as usize;
                pending &= pending - 1;
                let lane = (packed >> (viewer * 8)) as u8;
                let count = &mut counts[viewer];
                count.total += total;
                count.shrouded += usize::from(lane & 0x0f);
                count.fogged += usize::from(lane >> 4);
            }
        }
        counts
    }

    /// Compact per-cell shroud state for one player (row-major `y * width + x`).
    ///
    /// Values are [`ShroudState`] discriminants: `0=Hidden`, `1=Explored`, `2=Visible`.
    /// Returns `None` when the grid is not initialized or `player_id` is invalid.
    ///
    /// Fail-closed vs full SAGE dirty-rect streaming — full grid copy for presentation.
    pub fn snapshot_grid_for_player(&self, player_id: u32) -> Option<Vec<u8>> {
        let player_id = player_id as usize;
        if player_id >= MAX_PLAYER_COUNT {
            return None;
        }
        let grid = self.shroud_grid.as_ref()?;
        Some(
            grid.cells
                .iter()
                .map(|cell| cell.shroud_levels[player_id].get_shroud_status() as u8)
                .collect(),
        )
    }

    /// Freeze compact row-major cell statuses for the driving presentation.
    /// Shares unchanged bytes across presents and keeps older frames immutable.
    pub fn presentation_grid_cells(
        &mut self,
        player_id: u32,
        fully_visible: bool,
    ) -> Option<Arc<[u8]>> {
        let grid = self.shroud_grid.as_mut()?;
        if fully_visible {
            return Some(grid.presentation_clear_cells.get_or_insert_with(|| {
                vec![ShroudState::Visible as u8; grid.cells.len()].into()
            }).clone());
        }
        let player_id = player_id as usize;
        if player_id >= MAX_PLAYER_COUNT {
            return None;
        }
        if let Some((viewer, cells)) = &grid.presentation_cells {
            if *viewer == player_id {
                return Some(cells.clone());
            }
        }
        let cells: Arc<[_]> = grid.cells.iter()
            .map(|cell| cell.get_shroud_status(player_id) as u8)
            .collect();
        grid.presentation_cells = Some((player_id, cells.clone()));
        Some(cells)
    }

    /// Update visibility information for all players
    ///
    /// This method is called every game frame from GameLogic's post-update phase.
    /// It updates which objects are visible to each player based on:
    /// - Vision range of player-controlled units
    /// - Line-of-sight checks
    /// - Object positions and existence
    ///
    /// # Performance Note
    ///
    /// For optimization, visibility is cached and updated less frequently than
    /// every frame. The default interval is 2 frames, giving 15 Hz updates at 30 FPS logic.
    /// Full vision recalculation occurs every 10 frames as required.
    ///
    /// # Arguments
    ///
    /// * `frame` - Current logic frame number
    /// * `world` - Read-side view of the driving world's objects and terrain
    pub fn update(&mut self, frame: u32, world: &dyn ShroudWorldQueries) -> Result<(), String> {
        // Check if we need a full vision recalculation (every 10 frames)
        let needs_vision_recalc =
            frame.saturating_sub(self.last_vision_recalc_frame) >= self.vision_recalc_interval;

        // Only update at configured interval (or force update on vision recalc)
        if self.has_updated_once
            && !needs_vision_recalc
            && frame.saturating_sub(self.last_update_frame) < self.update_interval
        {
            return Ok(());
        }

        trace!(
            "ShroudManager::update(frame={}): Full visibility recalculation (vision_recalc={})",
            frame, needs_vision_recalc
        );

        self.last_update_frame = frame;
        self.has_updated_once = true;

        // NOTE: No need to "downgrade" cells with counter-based system.
        // The counter system automatically transitions cells from CLEAR -> FOGGED
        // when lookers are removed in the next vision recalculation.

        // Clear current visibility state (explored objects persist)
        for player in 0..MAX_PLAYER_COUNT {
            self.dense_visibility.clear_player_visibility(player);
            if !self.player_visible_objects[player].is_empty() {
                self.player_visible_objects[player].clear();
            }
        }

        // Acquire the object scope at the original ObjectManager read-lock
        // position; a refusal ends the update after the sets were cleared.
        let object_scope = world.acquire_object_scope()?;
        let object_scope = &*object_scope;

        // Process pending temporary shroud reveals (expire old ones)
        self.process_pending_undo_shroud_reveals(frame);

        // For each player, determine which objects are visible.
        // C++ parity: terrain shroud lookers are owned by the per-object
        // look/unlook cycle (`Object::handleShroud`, Object.cpp:4779-4784,
        // driven by PartitionData cell changes); this pass only refreshes
        // object visibility + explored sets.
        for player_id in 0..MAX_PLAYER_COUNT {
            if let Err(e) = self.update_visibility_for_player(player_id as u32, object_scope) {
                debug!(
                    "Failed to update visibility for player {}: {}",
                    player_id, e
                );
                // Continue with other players on error
            }
        }

        if needs_vision_recalc {
            self.last_vision_recalc_frame = frame;
        }

        Ok(())
    }

    /// Update visibility for a specific player
    ///
    /// For a given player, this method:
    /// 1. Gets all units owned by the player
    /// 2. For each unit, determines what it can see
    /// 3. Aggregates visible objects into a per-player cache
    ///
    /// # Faithful to C++
    ///
    /// Mirrors C++ Vision::update_shroud_for_player() behavior:
    /// - Identifies player-controlled units via team ownership
    /// - Checks each unit's shroud-clearing range (pure radius, no line-of-sight)
    /// - Aggregates visible objects per player
    /// - Updates shroud state for rendering
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `world` - Read-side view of the driving world's objects and terrain
    fn update_visibility_for_player(
        &mut self,
        player_id: u32,
        world: &dyn ShroudWorldQueries,
    ) -> Result<(), String> {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return Err(format!("Invalid player ID: {}", player_id));
        }

        trace!(
            "ShroudManager::update_visibility_for_player(player_id={})",
            player_id
        );

        // Get all objects owned by this player (their units and structures)
        let mut viewer_ids = world.objects_owned_by_player(player_id);

        // Add any "spied" viewers: units belonging to other players whose vision is shared to us.
        // This mirrors C++ SpyVision behavior (enemy units act as lookers for the spying player).
        let all_object_ids = world.all_object_ids();
        for obj_id in &all_object_ids {
            if world.is_vision_spied_by_player(*obj_id, player_id) {
                viewer_ids.push(*obj_id);
            }
        }

        viewer_ids.sort_unstable();
        viewer_ids.dedup();

        if viewer_ids.is_empty() {
            // Player has no units, can't see anything
            trace!("Player {} has no units, clearing visibility", player_id);
            let idx = player_id as usize;
            self.dense_visibility.clear_player_visibility(idx);
            if !self.player_visible_objects[idx].is_empty() {
                self.player_visible_objects[idx].clear();
            }
            return Ok(());
        }

        // For each unit owned by the player, check what it can see
        let player_idx = player_id as usize;
        for viewer_id in viewer_ids {
            let Some(sight) = world.object_sight(viewer_id) else {
                continue;
            };
            let viewer_pos = sight.position;
            let viewer_shroud_range = sight.shroud_clearing_range;
            for target_id in &all_object_ids {
                if *target_id == viewer_id {
                    if !self.dense_visibility.mark_visible(player_idx, *target_id) {
                        self.player_visible_objects[player_idx].insert(*target_id);
                    }
                    continue;
                }
                let Some(target_sight) = world.object_sight(*target_id) else {
                    continue;
                };
                let target_pos = target_sight.position;
                let dx = viewer_pos.x - target_pos.x;
                let dy = viewer_pos.y - target_pos.y;
                let distance = (dx * dx + dy * dy).sqrt();
                // C++ Object::look() (Object.cpp:4909-5005) reveals a pure
                // radius circle with no line-of-sight gate; object status
                // derives only from cell shroud (PartitionManager.cpp:1604-1614).
                if distance <= viewer_shroud_range {
                    if !self.dense_visibility.mark_visible(player_idx, *target_id) {
                        self.player_visible_objects[player_idx].insert(*target_id);
                    }
                }
            }
        }

        trace!(
            "Player {} can see {} objects",
            player_id,
            self.dense_visibility.visible_counts[player_idx]
                + self.player_visible_objects[player_idx].len()
        );

        Ok(())
    }

    /// Check if a player can see a specific object
    ///
    /// This is the primary query method used by rendering and AI systems
    /// to determine whether an object should be visible to a player.
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `object_id` - Which object
    ///
    /// # Returns
    ///
    /// `true` if the object is visible to this player, `false` otherwise
    pub fn can_see_object(&self, player_id: u32, object_id: ObjectID) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false; // Invalid player
        }
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.is_visible(idx, object_id)
        } else {
            self.player_visible_objects[idx].contains(&object_id)
        }
    }

    /// Get all visible objects for a player
    ///
    /// Returns a snapshot of currently visible objects. This is used for:
    /// - Rendering visible units
    /// - AI target selection
    /// - UI information display
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    ///
    /// # Returns
    ///
    /// Vector of object IDs visible to this player
    pub fn get_visible_objects(&self, player_id: u32) -> Vec<ObjectID> {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return Vec::new();
        }
        let expected =
            self.dense_visibility.visible_counts[idx] + self.player_visible_objects[idx].len();
        let mut out = Vec::with_capacity(expected);
        if self.dense_visibility.visible_counts[idx] > 0 {
            let stamp = self.dense_visibility.player_vis_gen[idx];
            let bit = 1u16 << idx;
            for (id, slot) in self.dense_visibility.slots.iter().enumerate() {
                if slot.vis_gen[idx] == stamp && (slot.visible_mask & bit) != 0 {
                    out.push(id as ObjectID);
                }
            }
        }
        out.extend(self.player_visible_objects[idx].iter().copied());
        out
    }

    /// O(1) "is any object currently visible" probe.
    ///
    /// Same semantics as `!get_visible_objects(player_id).is_empty()` without
    /// materializing the snapshot Vec — hot presentation paths call this per
    /// object per frame and must not allocate.
    pub fn has_any_visible_object(&self, player_id: u32) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false;
        }
        self.dense_visibility.visible_counts[idx] > 0
            || !self.player_visible_objects[idx].is_empty()
    }

    /// Update explored territory from current visibility
    ///
    /// Adds all currently visible objects to the explored set
    #[cfg(test)]
    pub(super) fn update_explored_territory(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }

        let stamp = self.dense_visibility.player_vis_gen[player_id];
        let bit = 1u16 << player_id;
        for slot in &mut self.dense_visibility.slots {
            if slot.vis_gen[player_id] == stamp
                && (slot.visible_mask & bit) != 0
                && (slot.explored_mask & bit) == 0
            {
                slot.explored_mask |= bit;
                self.dense_visibility.explored_counts[player_id] += 1;
            }
        }
        // Mark all overflow visible objects as explored
        let overflow_visible: Vec<ObjectID> =
            self.player_visible_objects[player_id].iter().copied().collect();
        for obj_id in overflow_visible {
            if !self.dense_visibility.mark_explored(player_id, obj_id) {
                self.player_explored_objects[player_id].insert(obj_id);
            }
        }
    }

    /// Check if an object has been explored by a player (even if not currently visible)
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `object_id` - Which object
    ///
    /// # Returns
    ///
    /// `true` if the object has ever been seen by this player
    pub fn has_explored_object(&self, player_id: u32, object_id: ObjectID) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false;
        }
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.is_explored(idx, object_id)
        } else {
            self.player_explored_objects[idx].contains(&object_id)
        }
    }

    /// Check if a world position is currently visible to a player
    ///
    /// Uses grid-based shroud for fast spatial queries
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `position` - World position to check
    ///
    /// # Returns
    ///
    /// `true` if the position is currently visible
    pub fn is_position_visible(&self, player_id: u32, position: &Coord3D) -> bool {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return false;
        }

        if let Some(ref grid) = self.shroud_grid {
            grid.is_position_visible(player_id as usize, position)
        } else {
            false
        }
    }

    /// Check if a world position has been explored by a player
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `position` - World position to check
    ///
    /// # Returns
    ///
    /// `true` if the position has been explored (visible or previously seen)
    pub fn is_position_explored(&self, player_id: u32, position: &Coord3D) -> bool {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return false;
        }

        if let Some(ref grid) = self.shroud_grid {
            grid.is_position_explored(player_id as usize, position)
        } else {
            false
        }
    }

    /// Get shroud state for a world position
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    /// * `position` - World position to check
    ///
    /// # Returns
    ///
    /// ShroudState (Hidden, Explored, or Visible)
    pub fn get_shroud_state(&self, player_id: u32, position: &Coord3D) -> ShroudState {
        if player_id >= MAX_PLAYER_COUNT as u32 {
            return ShroudState::Hidden;
        }

        if let Some(ref grid) = self.shroud_grid {
            if let Some((x, y)) = grid.world_to_grid(position) {
                return grid.get_cell_state(player_id as usize, x, y);
            }
        }

        ShroudState::Hidden
    }

    /// C++ PartitionManager::getPropShroudStatusForPlayer: four cells around
    /// position-halfCell, sampled from this session's actual admitted grid.
    pub fn prop_shroud_status(
        &self,
        player: u32,
        position: &Coord3D,
    ) -> Option<crate::object::ObjectShroudStatus> {
        use crate::object::ObjectShroudStatus;
        let grid = self.shroud_grid.as_ref()?;
        let half = grid.cell_size * 0.5;
        let (x, y) = grid.world_to_signed_cell(&Coord3D {
            x: position.x - half,
            y: position.y - half,
            z: position.z,
        });
        let cell = |x: i32, y: i32| {
            if player as usize >= MAX_PLAYER_COUNT
                || x < 0
                || y < 0
                || x as usize >= grid.width
                || y as usize >= grid.height
            {
                ShroudState::Hidden
            } else {
                grid.get_cell_state(player as usize, x as usize, y as usize)
            }
        };
        let status = cell(x, y);
        if status != cell(x + 1, y) || status != cell(x + 1, y + 1) || status != cell(x, y + 1) {
            return Some(ObjectShroudStatus::PartialClear);
        }
        Some(match status {
            ShroudState::Hidden => ObjectShroudStatus::Shrouded,
            ShroudState::Explored => ObjectShroudStatus::Fogged,
            ShroudState::Visible => ObjectShroudStatus::Clear,
        })
    }

    /// Get all explored objects for a player
    ///
    /// # Arguments
    ///
    /// * `player_id` - Which player (0-7)
    ///
    /// # Returns
    ///
    /// Vector of object IDs that have been explored by this player
    pub fn get_explored_objects(&self, player_id: u32) -> Vec<ObjectID> {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return Vec::new();
        }
        let expected =
            self.dense_visibility.explored_counts[idx] + self.player_explored_objects[idx].len();
        let mut out = Vec::with_capacity(expected);
        if self.dense_visibility.explored_counts[idx] > 0 {
            let bit = 1u16 << idx;
            for (id, slot) in self.dense_visibility.slots.iter().enumerate() {
                if (slot.explored_mask & bit) != 0 {
                    out.push(id as ObjectID);
                }
            }
        }
        out.extend(self.player_explored_objects[idx].iter().copied());
        out
    }

    /// O(1) "has any object ever been explored" probe.
    ///
    /// Same semantics as `!get_explored_objects(player_id).is_empty()` without
    /// materializing the snapshot Vec — hot presentation paths call this per
    /// object per frame and must not allocate.
    pub fn has_any_explored_object(&self, player_id: u32) -> bool {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return false;
        }
        self.dense_visibility.explored_counts[idx] > 0
            || !self.player_explored_objects[idx].is_empty()
    }

    /// Host residual: Main GameLogic objects are not in ObjectManager on the default
    /// authority path. Register object membership so FOW object filters and
    /// presentation snapshots see host units without Arc registry dual-world.
    #[inline]
    pub fn mark_host_object_seen(&mut self, player_id: u32, object_id: ObjectID) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if !self.dense_visibility.mark_visible(idx, object_id) {
            self.player_visible_objects[idx].insert(object_id);
        }
        if !self.dense_visibility.mark_explored(idx, object_id) {
            self.player_explored_objects[idx].insert(object_id);
        }
    }

    /// Fogged ghost: explored but not currently visible.
    #[inline]
    pub fn mark_host_object_explored(&mut self, player_id: u32, object_id: ObjectID) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if !self.dense_visibility.mark_explored(idx, object_id) {
            self.player_explored_objects[idx].insert(object_id);
        }
    }

    #[inline]
    pub fn set_host_object_shroud_status(
        &mut self,
        player_id: u32,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        if !self.dense_visibility.set_shroud_status(idx, object_id, status) {
            self.host_object_shroud[idx].insert(object_id, status);
        }
    }

    /// Combined host-vision update: sets shroud status and updates visible/explored
    /// membership in a single slot touch.
    #[inline]
    pub fn set_host_object_vision_status(
        &mut self,
        player_id: u32,
        object_id: ObjectID,
        status: ObjectShroudStatus,
    ) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        let mark_visible = matches!(
            status,
            ObjectShroudStatus::Clear | ObjectShroudStatus::PartialClear
        );
        let mark_explored = mark_visible || status == ObjectShroudStatus::Fogged;
        if !self.dense_visibility.set_vision_status(
            idx,
            object_id,
            status,
            mark_visible,
            mark_explored,
        ) {
            self.host_object_shroud[idx].insert(object_id, status);
            if mark_visible {
                self.player_visible_objects[idx].insert(object_id);
            }
            if mark_explored {
                self.player_explored_objects[idx].insert(object_id);
            }
        }
    }

    #[inline]
    pub fn get_host_object_shroud_status(
        &self,
        player_id: u32,
        object_id: ObjectID,
    ) -> Option<ObjectShroudStatus> {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return None;
        }
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.get_shroud_status(idx, object_id)
        } else {
            self.host_object_shroud[idx].get(&object_id).copied()
        }
    }

    #[inline]
    pub fn host_object_ever_seen_mask(&self, object_id: ObjectID) -> PlayerMask {
        if (object_id as usize) < DENSE_OBJECT_VISIBILITY_LIMIT {
            self.dense_visibility.ever_seen_mask(object_id)
        } else {
            self.host_object_ever_seen.get(&object_id).copied().unwrap_or(0)
        }
    }

    #[inline]
    pub fn set_host_object_ever_seen_mask(&mut self, object_id: ObjectID, seen: PlayerMask) {
        let seen = seen & ((1 << MAX_PLAYER_COUNT) - 1);
        if self.dense_visibility.set_ever_seen_mask(object_id, seen) {
            return;
        }
        if seen == 0 {
            self.host_object_ever_seen.remove(&object_id);
        } else {
            self.host_object_ever_seen.insert(object_id, seen);
        }
    }

    pub fn host_object_ever_seen(&self, player_id: u32, object_id: ObjectID) -> bool {
        (player_id as usize) < MAX_PLAYER_COUNT
            && self.host_object_ever_seen_mask(object_id) & (1 << player_id) != 0
    }

    pub fn set_host_object_ever_seen(&mut self, player_id: u32, object_id: ObjectID, seen: bool) {
        if player_id as usize >= MAX_PLAYER_COUNT {
            return;
        }
        let bit = 1 << player_id;
        let previous = self.host_object_ever_seen_mask(object_id);
        let next = if seen { previous | bit } else { previous & !bit };
        if previous != next {
            self.set_host_object_ever_seen_mask(object_id, next);
        }
    }

    /// A newly admitted host object has a fresh PartitionData lifetime even
    /// when its numeric ID was used by a retired object. Terrain shroud and
    /// parentless ghost snapshots are owned separately and must not be cleared.
    pub fn forget_host_object(&mut self, object_id: ObjectID) {
        self.grid_epoch = self.grid_epoch.wrapping_add(1);
        if self.dense_visibility.forget(object_id) {
            return;
        }
        for player in 0..MAX_PLAYER_COUNT {
            self.player_visible_objects[player].remove(&object_id);
            self.player_explored_objects[player].remove(&object_id);
            self.host_object_shroud[player].remove(&object_id);
        }
        self.host_object_ever_seen.remove(&object_id);
    }

    /// Host residual: clear per-player object membership before a full host vision pass.
    /// Does not touch terrain looker counters / shroud grid cells.
    #[inline]
    pub fn clear_host_object_visibility(&mut self, player_id: u32) {
        let idx = player_id as usize;
        if idx >= MAX_PLAYER_COUNT {
            return;
        }
        self.dense_visibility.clear_player_visibility(idx);
        if !self.player_visible_objects[idx].is_empty() {
            self.player_visible_objects[idx].clear();
        }
        if !self.host_object_shroud[idx].is_empty() {
            self.host_object_shroud[idx].clear();
        }
        // Explored / ever-seen persist across frames (C++ explored territory).
    }
}
