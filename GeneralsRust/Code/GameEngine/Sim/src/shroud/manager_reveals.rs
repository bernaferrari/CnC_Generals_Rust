//! `ShroudManager` reveal/cover stamping, radar paint, undo queues, and script operations.

use super::*;

impl ShroudManager {
    /// Read the map once per grid. Terrain is immutable for the lifetime
    /// of a stamp so a delayed unlook traverses exactly the cells it added.
    pub fn needs_sight_terrain(&self) -> bool {
        self.shroud_grid
            .as_ref()
            .is_some_and(|g| g.sight_terrain.is_none())
    }

    pub fn sample_sight_terrain(&mut self, sample: impl Fn(f32, f32) -> (f32, bool)) {
        let Some(grid) = self.shroud_grid.as_mut() else {
            return;
        };
        grid.sight_terrain.get_or_insert_with(|| {
            let mut data = Vec::with_capacity(grid.width * grid.height);
            for y in 0..grid.height {
                for x in 0..grid.width {
                    data.push(sample(
                        grid.world_origin_xy[0] + (x as f32 + 0.5) * grid.cell_size,
                        grid.world_origin_xy[1] + (y as f32 + 0.5) * grid.cell_size,
                    ));
                }
            }
            Arc::new(SightTerrain::new(data, grid.width, grid.height))
        });
    }

    /// Two positions in the same partition cell cast identical rounded rays
    /// unless the observer's altitude changes. Keep the current receipt in
    /// that case, without stacking a second looker and a delayed removal.
    pub fn same_sight_origin(&self, a: &Coord3D, b: &Coord3D) -> bool {
        let Some(grid) = &self.shroud_grid else { return false };
        let (x, y) = grid.world_to_signed_cell(a);
        if (x, y) != grid.world_to_signed_cell(b) {
            return false;
        }
        if a.z == b.z || x < 0 || y < 0 || x as usize >= grid.width || y as usize >= grid.height {
            return true;
        }
        grid.sight_terrain.as_ref().is_none_or(|terrain| {
            let ground = terrain.samples[y as usize * grid.width + x as usize].0;
            a.z.max(ground) == b.z.max(ground)
        })
    }

    pub fn object_look(&mut self, center: &Coord3D, radius: f32, mask: PlayerMask) {
        self.stamp_object_sight(center, radius, mask, true);
    }

    fn stamp_object_sight(&mut self, center: &Coord3D, radius: f32, mask: PlayerMask, add: bool) {
        let Some(grid) = self.shroud_grid.as_mut() else {
            return;
        };
        let (x, y) = grid.world_to_signed_cell(center);
        let Some(data) = grid
            .sight_terrain
            .as_ref()
            .filter(|_| x >= 0 && y >= 0 && x < grid.width as i32 && y < grid.height as i32)
        else {
            if add {
                self.do_shroud_reveal(center, radius, mask)
            } else {
                self.undo_shroud_reveal(center, radius, mask)
            }
            return;
        };
        let (w, h) = (grid.width, grid.height);
        let mut changed = [false; MAX_PLAYER_COUNT];
        let cell_size = grid.cell_size;
        let range = grid.world_to_cell_dist(radius);
        let terrain = data;
        let data = &terrain.samples;
        let origin = data[y as usize * w + x as usize];
        const EYE_HEIGHT: f32 = 4.;
        let eye = center.z.max(origin.0) + EYE_HEIGHT;
        let clear = terrain.unobstructed(x as usize, y as usize, range as usize, eye);
        DiscreteCircle::draw_circle_at(x, y, range, |left, right, row| {
            let left = left.max(0);
            let right = right.min(w as i32 - 1);
            if row < 0 || row >= h as i32 || left > right {
                return;
            }
            let offset = row as usize * w;
            if clear {
                let line = grid.cells.span(offset + left as usize, offset + right as usize);
                let mut players = mask;
                while players != 0 {
                    let p = players.trailing_zeros() as usize;
                    players &= players - 1;
                    if p < MAX_PLAYER_COUNT {
                        for (i, cell) in line.iter_mut().enumerate() {
                            let transition = if add { cell.add_looker(p) } else { cell.remove_looker(p) };
                            if transition {
                                grid.visibility_changes.record(offset + left as usize + i, p);
                                changed[p] = true;
                            }
                        }
                    }
                }
                return;
            }
            'columns: for col in left..=right {
                let dx = col - x;
                let dy = row - y;
                let steps = dx.abs().max(dy.abs());
                // Trace the rounded grid line with integer increments. Ties
                // round away from the origin in every octant. No divisions
                // or terrain queries inside the walk.
                let end = offset + col as usize;
                let rise = (data[end].0 + EYE_HEIGHT - eye).max(0.);
                let mut prev = origin;
                let (mut u, mut v) = (x, y);
                let (mut ex, mut ey) = (steps / 2, steps / 2);
                for i in 1..=steps {
                    ex += dx.abs();
                    ey += dy.abs();
                    if ex >= steps {
                        u += dx.signum();
                        ex -= steps;
                    }
                    if ey >= steps {
                        v += dy.signum();
                        ey -= steps;
                    }
                    let next = data[v as usize * w + u as usize];
                    // A continuous ramp is visible up its slope, but its
                    // crest can hide the far valley even without a cliff tag.
                    // Keep downhill sight open from the lip of a plateau.
                    if next.0 > eye
                        && (SightTerrain::blocks(prev, next, cell_size)
                            || (next.0 - eye) * steps as f32 > rise * i as f32)
                    {
                        continue 'columns;
                    }
                    prev = next;
                }
                let cell = grid.cells.edit(end);
                let mut players = mask;
                while players != 0 {
                    let p = players.trailing_zeros() as usize;
                    players &= players - 1;
                    if p < MAX_PLAYER_COUNT {
                        let transition = if add { cell.add_looker(p) } else { cell.remove_looker(p) };
                        if transition {
                            grid.visibility_changes.record(end, p);
                            changed[p] = true;
                        }
                    }
                }
            }
        });
        for (p, dirty) in changed.into_iter().enumerate() {
            grid.invalidate_cell_status_views(p, dirty);
        }
    }

    pub fn queue_object_unlook(
        &mut self,
        center: &Coord3D,
        radius: f32,
        mask: PlayerMask,
        duration: u32,
        frame: u32,
    ) {
        self.pending_undo_shroud_reveals.push_back(SightingInfo {
            where_pos: *center,
            how_far: radius,
            for_whom: mask,
            expiration_frame: frame.wrapping_add(duration),
            object_look: true,
        });
    }

    /// Reveal the entire map for a player (addLooker then removeLooker; not permanent).
    pub fn reveal_map_for_player(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.reveal_map_for_player(player_id as usize);
        } else {
            self.pending_full_reveal_players.insert(player_id);
        }
        Ok(())
    }

    /// Reveal the entire map for a player permanently (disables shroud generation).
    pub fn reveal_map_for_player_permanently(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.reveal_map_for_player_permanently(player_id as usize);
        } else {
            self.pending_permanent_reveal_players.insert(player_id);
        }
        Ok(())
    }

    /// Undo a permanent map reveal for a player.
    pub fn undo_reveal_map_for_player_permanently(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        self.pending_permanent_reveal_players.remove(&player_id);
        self.pending_full_reveal_players.remove(&player_id);
        self.process_entire_pending_undo_shroud_reveal_queue();
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.undo_reveal_map_for_player_permanently(player_id as usize);
        }
        Ok(())
    }

    /// Shroud the entire map for a player (reset fog/shroud).
    pub fn shroud_map_for_player(&mut self, player_id: u32) -> Result<(), String> {
        if (player_id as usize) >= MAX_PLAYER_COUNT {
            return Err(format!("Invalid player index {player_id}"));
        }
        self.pending_permanent_reveal_players.remove(&player_id);
        self.pending_full_reveal_players.remove(&player_id);
        self.process_entire_pending_undo_shroud_reveal_queue();
        if let Some(grid) = self.shroud_grid.as_mut() {
            grid.shroud_map_for_player(player_id as usize);
        }
        Ok(())
    }

    /// Refresh the local player's shroud into `radar` at `frame`, including
    /// while its save/load owner is borrowed. `local_index` is the driving
    /// instance's local player (C++ `ThePlayerList->getLocalPlayer`); pass
    /// `PLAYER_INDEX_INVALID` when there is none and `None` when radar is
    /// unavailable — both skip the paint, never the frame bookkeeping.
    /// Matches C++ PartitionManager::refreshShroudForLocalPlayer intent.
    pub fn refresh_shroud_for_local_player_into(
        &mut self,
        frame: u32,
        local_index: PlayerIndex,
        radar: Option<&mut RadarSystem>,
    ) {
        if local_index != PLAYER_INDEX_INVALID
            && let Some(grid) = self.shroud_grid.as_ref()
            && let Some(radar) = radar
        {
            let player_id = local_index as u32;
            radar.clear_shroud();
            for y in 0..grid.height {
                for x in 0..grid.width {
                    let status = match grid.get_cell_state(player_id as usize, x, y) {
                        ShroudState::Visible => CellShroudStatus::Clear,
                        ShroudState::Explored => CellShroudStatus::Fogged,
                        ShroudState::Hidden => CellShroudStatus::Shrouded,
                    };
                    radar.set_shroud_level_from_partition_cell(
                        x as i32,
                        y as i32,
                        status,
                        grid.cell_size,
                        grid.cell_size,
                        grid.world_origin_xy,
                    );
                }
            }
        }

        self.last_update_frame = frame;
        self.last_vision_recalc_frame = frame;
        self.has_updated_once = true;
    }

    /// Paint the driving match radar using its clock, never an active radar slot.
    pub fn refresh_radar_shroud_for_player_into(
        &mut self,
        player_id: u32,
        frame: u32,
        radar: &mut game_engine::common::system::radar::RadarSystem,
    ) {
        let player_id = player_id as usize;
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        if let Some(grid) = self.shroud_grid.as_mut() {
            let source_revision = grid.radar_sources[player_id].get_or_insert_with(|| Arc::new(()));
            radar.paint_shroud_from_partition_cells(
                grid.width as u32,
                grid.height as u32,
                grid.cell_size,
                grid.world_origin_xy,
                Some(source_revision),
                |index| match grid.cells[index].shroud_levels[player_id].get_shroud_status() {
                    ShroudState::Visible => CellShroudStatus::Clear,
                    ShroudState::Explored => CellShroudStatus::Fogged,
                    ShroudState::Hidden => CellShroudStatus::Shrouded,
                },
            );
        }
        self.last_update_frame = frame;
        self.last_vision_recalc_frame = frame;
        self.has_updated_once = true;
    }

    /// Reveal a circular area for specified players
    /// Matches C++ PartitionManager::doShroudReveal() from lines 3969-3990
    ///
    /// # Arguments
    ///
    /// * `center` - World position of reveal center
    /// * `radius` - Radius in world units
    /// * `player_mask` - Bitmask of players who can see (bit 0 = player 0, bit 1 = player 1, etc.)
    pub fn do_shroud_reveal(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        // Apply reveal to all players in the mask
        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_shroud_reveal(center, radius, player_id);
            }
        }
    }

    /// Apply shroud cover (active shroud) to a circular area for specified players.
    /// Matches C++ PartitionManager::doShroudCover() from lines 4041-4061
    pub fn do_shroud_cover(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_shroud_cover(center, radius, player_id);
            }
        }
    }

    /// Undo reveal of a circular area for specified players
    /// Matches C++ PartitionManager::undoShroudReveal() from lines 4036-4055
    ///
    /// # Arguments
    ///
    /// * `center` - World position of reveal center
    /// * `radius` - Radius in world units
    /// * `player_mask` - Bitmask of players who can no longer see
    pub fn undo_shroud_reveal(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        // Remove reveal from all players in the mask
        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_shroud_reveal(center, radius, player_id);
            }
        }
    }

    /// Remove shroud cover (active shroud) from a circular area for specified players.
    /// Matches C++ PartitionManager::undoShroudCover() from lines 4065-4085
    pub fn undo_shroud_cover(&mut self, center: &Coord3D, radius: f32, player_mask: PlayerMask) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_shroud_cover(center, radius, player_id);
            }
        }
    }

    /// Apply threat influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::doThreatAffect().
    pub fn do_threat_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        threat_value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_threat_affect(center, radius, threat_value, player_id);
            }
        }
    }

    /// Remove threat influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::undoThreatAffect().
    pub fn undo_threat_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        threat_value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_threat_affect(center, radius, threat_value, player_id);
            }
        }
    }

    /// Apply cash/value influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::doValueAffect().
    pub fn do_value_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.do_value_affect(center, radius, value, player_id);
            }
        }
    }

    /// Remove cash/value influence with radial falloff for all players in the mask.
    /// Matches C++ PartitionManager::undoValueAffect().
    pub fn undo_value_affect(
        &mut self,
        center: &Coord3D,
        radius: f32,
        value: u32,
        player_mask: PlayerMask,
    ) {
        let grid = match self.shroud_grid.as_mut() {
            Some(g) => g,
            None => return,
        };

        for player_id in 0..MAX_PLAYER_COUNT {
            if is_player_in_mask(player_id as u32, player_mask) {
                grid.undo_value_affect(center, radius, value, player_id);
            }
        }
    }

    /// Queue an undo for a shroud reveal that will automatically revert after a duration
    /// Matches C++ PartitionManager::queueUndoShroudReveal() from lines 4058-4070
    ///
    /// # Arguments
    ///
    /// * `center` - World position of reveal center
    /// * `radius` - Radius in world units
    /// * `player_mask` - Bitmask of players who can see
    /// * `duration_frames` - How many frames until the reveal expires
    /// * `current_frame` - Current game frame number
    ///
    /// # Example
    ///
    /// ```ignore
    /// // Queue undo for a reveal that lasts 600 frames (20 seconds at 30 FPS)
    /// manager.queue_undo_shroud_reveal(&position, 500.0, 0xFF, 600, current_frame);
    /// ```
    pub fn queue_undo_shroud_reveal(
        &mut self,
        center: &Coord3D,
        radius: f32,
        player_mask: PlayerMask,
        duration_frames: u32,
        current_frame: u32,
    ) {
        let sighting = SightingInfo {
            object_look: false,
            where_pos: *center,
            how_far: radius,
            for_whom: player_mask,
            expiration_frame: current_frame + duration_frames,
        };

        self.pending_undo_shroud_reveals.push_back(sighting);
    }

    /// Process pending undo shroud reveals
    /// Matches C++ PartitionManager::processPendingUndoShroudRevealQueue() from lines 3993-4012
    ///
    /// This should be called every frame from the update loop
    ///
    /// # Arguments
    ///
    /// * `current_frame` - Current game frame number
    pub fn process_pending_undo_shroud_reveals(&mut self, current_frame: u32) {
        self.process_pending_undo_shroud_reveals_internal(true, current_frame);
    }

    /// Process the entire pending undo shroud reveal queue.
    /// Matches C++ PartitionManager::processEntirePendingUndoShroudRevealQueue().
    pub fn process_entire_pending_undo_shroud_reveal_queue(&mut self) {
        self.process_pending_undo_shroud_reveals_internal(false, u32::MAX);
    }

    fn process_pending_undo_shroud_reveals_internal(
        &mut self,
        consider_timestamp: bool,
        current_frame: u32,
    ) {
        let compare_time = if consider_timestamp {
            current_frame
        } else {
            u32::MAX
        };

        while let Some(front) = self.pending_undo_shroud_reveals.front() {
            if front.expiration_frame >= compare_time {
                break;
            }
            let Some(sighting) = self.pending_undo_shroud_reveals.pop_front() else {
                break;
            };
            if sighting.object_look {
                self.stamp_object_sight(
                    &sighting.where_pos,
                    sighting.how_far,
                    sighting.for_whom,
                    false,
                );
            } else {
                self.undo_shroud_reveal(&sighting.where_pos, sighting.how_far, sighting.for_whom);
            }
        }
    }

    /// Reset all pending undo shroud reveals
    /// Matches C++ PartitionManager::resetPendingUndoShroudRevealQueue() from lines 4025-4033
    pub fn reset_pending_undo_shroud_reveals(&mut self) {
        self.pending_undo_shroud_reveals.clear();
    }

    /// Apply one authored global visibility change for an already resolved player.
    pub fn apply_whole_map_visibility(
        &mut self,
        operation: crate::scripting::world::ScriptMapVisibilityOperation,
        player_id: u32,
    ) {
        use crate::scripting::world::ScriptMapVisibilityOperation as Op;
        let _ = match operation {
            Op::Reveal => self.reveal_map_for_player(player_id),
            Op::RevealPermanently => self.reveal_map_for_player_permanently(player_id),
            Op::UndoPermanentReveal => self.undo_reveal_map_for_player_permanently(player_id),
            Op::Shroud => self.shroud_map_for_player(player_id),
        };
    }

    /// C++ ScriptActions.cpp:2986–3030 applies and undoes a temporary look or
    /// cover in the same frame.
    pub fn apply_temporary_waypoint_visibility(
        &mut self,
        operation: crate::scripting::map_reveals::WaypointVisibility,
        position: &Coord3D,
        radius: f32,
        mask: u32,
    ) {
        use crate::scripting::map_reveals::WaypointVisibility;
        if mask == 0 {
            return;
        }
        match operation {
            WaypointVisibility::Reveal => {
                self.do_shroud_reveal(position, radius, mask);
                self.undo_shroud_reveal(position, radius, mask);
            }
            WaypointVisibility::Shroud => {
                self.do_shroud_cover(position, radius, mask);
                self.undo_shroud_cover(position, radius, mask);
            }
        }
    }
}
