//! `ShroudManager` lifecycle, grid initialization, CRC, and save/load snapshot logic.

use super::*;
use log::debug;

impl ShroudManager {
    /// Validate a snapshot against a candidate extent without allocating cells.
    pub fn validate_snapshot_for_extent(
        &self,
        snapshot: &ShroudSnapshot,
        origin: [f32; 2],
        width: f32,
        height: f32,
        cell_size: f32,
    ) -> Result<(), String> {
        // An empty manager checks all payload limits without comparing its grid.
        ShroudManager::new().validate_snapshot_geometry(snapshot)?;
        if let Some(grid) = &snapshot.grid {
            let (expected_width, expected_height, expected_cell_size, _) =
                ShroudGrid::dimensions_for_extent(origin, width, height, cell_size)?;
            if grid.width as usize != expected_width
                || grid.height as usize != expected_height
                || grid.cell_size != expected_cell_size
            {
                return Err("shroud snapshot geometry differs from receiving map grid".into());
            }
        }
        Ok(())
    }

    pub fn mark_host_vision_ready(&mut self) {
        self.host_vision_ready = true;
    }

    pub fn host_vision_ready(&self) -> bool {
        self.host_vision_ready
    }

    /// Returns true if the shroud grid has been initialized.
    pub fn has_shroud_grid(&self) -> bool {
        self.shroud_grid.is_some()
    }

    /// C++ `PartitionManager::crc` / `PartitionCell::crc` (`PartitionManager.cpp:4541, 1473`).
    /// Walks every initialized partition cell in row-major order and writes
    /// `m_shroudLevel[MAX_PLAYER_COUNT]` (packed `i16` pairs, one transfer),
    /// `m_cellX`, and `m_cellY`.
    pub fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        let Some(grid) = &self.shroud_grid else {
            return;
        };
        grid.cells.write_crc(grid.width, crc);
    }

    /// Grid dimensions when initialized: `(width_cells, height_cells, cell_size_world)`.
    ///
    /// Used by presentation FOW grid snapshots for terrain / minimap overlay sizing.
    pub fn grid_dimensions(&self) -> Option<(usize, usize, f32)> {
        self.shroud_grid
            .as_ref()
            .map(|g| (g.width, g.height, g.cell_size))
    }

    /// Ground-plane origin owned by the admitted map, not serialized counters.
    pub fn grid_world_origin(&self) -> Option<[f32; 2]> {
        self.shroud_grid.as_ref().map(|grid| grid.world_origin_xy)
    }

    /// Capture the exact persistent shroud payload used by save/load.
    ///
    /// This is intentionally separate from `snapshot_grid_for_player`, which
    /// exposes only a derived presentation status and cannot round-trip the
    /// C++ counter state for overlapping lookers or active shroud generators.
    pub fn snapshot_state(&self) -> ShroudSnapshot {
        let grid = self.shroud_grid.as_ref().map(|grid| ShroudGridSnapshot {
            width: grid.width as u32,
            height: grid.height as u32,
            cell_size: grid.cell_size,
            cells: grid
                .cells
                .iter()
                .map(|cell| ShroudCellSnapshot {
                    current_shroud: std::array::from_fn(|player_id| {
                        cell.shroud_levels[player_id].current_shroud
                    }),
                    active_shroud_level: std::array::from_fn(|player_id| {
                        cell.shroud_levels[player_id].active_shroud_level
                    }),
                })
                .collect(),
        });

        let mut pending_full_reveal_players: Vec<_> =
            self.pending_full_reveal_players.iter().copied().collect();
        pending_full_reveal_players.sort_unstable();
        let mut pending_permanent_reveal_players: Vec<_> = self
            .pending_permanent_reveal_players
            .iter()
            .copied()
            .collect();
        pending_permanent_reveal_players.sort_unstable();

        ShroudSnapshot {
            grid,
            pending_undo_shroud_reveals: self
                .pending_undo_shroud_reveals
                .iter()
                .map(|sighting| ShroudPendingUndoRevealSnapshot {
                    where_pos: sighting.where_pos.to_array(),
                    how_far: sighting.how_far,
                    for_whom: sighting.for_whom,
                    object_look: sighting.object_look,
                    expiration_frame: sighting.expiration_frame,
                })
                .collect(),
            // The GameLogic partition mirror queue is owned by the driving
            // world, not this manager; the world save path captures and
            // restores it alongside this snapshot.
            partition_grid_pending_undo_reveals: Vec::new(),
            pending_full_reveal_players,
            pending_permanent_reveal_players,
        }
    }

    /// Install an exact persistent shroud payload after a map has been staged.
    ///
    /// The derived object visibility sets and update cadence are cleared, then
    /// the radar is refreshed from the restored cell counters.  A malformed
    /// grid is rejected before replacing any current state so a staged load
    /// can roll back without a partially installed singleton.
    pub fn replace_state(
        &mut self,
        snapshot: &ShroudSnapshot,
        frame: u32,
        local_index: PlayerIndex,
        radar: Option<&mut RadarSystem>,
    ) -> Result<(), String> {
        self.replace_state_owned(snapshot, frame)?;
        self.refresh_shroud_for_local_player_into(frame, local_index, radar);
        Ok(())
    }

    /// Validate saved grid shape against this receiving map before any world
    /// mutation. The wire omits origin; an admitted map supplies that origin.
    pub fn validate_snapshot_geometry(&self, snapshot: &ShroudSnapshot) -> Result<(), String> {
        if let Some(grid) = &snapshot.grid {
            let width = usize::try_from(grid.width)
                .map_err(|_| "shroud snapshot width is not representable".to_string())?;
            let height = usize::try_from(grid.height)
                .map_err(|_| "shroud snapshot height is not representable".to_string())?;
            if width == 0 || height == 0 {
                return Err("shroud snapshot grid dimensions must be non-zero".to_string());
            }
            if !grid.cell_size.is_finite() || grid.cell_size <= 0.0 {
                return Err("shroud snapshot cell size is invalid".to_string());
            }
            let expected_cells = width
                .checked_mul(height)
                .ok_or_else(|| "shroud snapshot grid dimensions overflow".to_string())?;
            if expected_cells > MAX_SHROUD_GRID_CELLS {
                return Err("shroud snapshot exceeds supported cell allocation".into());
            }
            if let Some(receiving) = self.shroud_grid.as_ref()
                && (width != receiving.width
                    || height != receiving.height
                    || grid.cell_size != receiving.cell_size)
            {
                return Err("shroud snapshot geometry differs from receiving map grid".into());
            }
            if grid.cells.len() != expected_cells {
                return Err(format!(
                    "shroud snapshot has {} cells, expected {expected_cells}",
                    grid.cells.len()
                ));
            }
        }
        Ok(())
    }

    /// Restore the supplied owner only; callers paint their radar explicitly.
    pub fn replace_state_owned(
        &mut self,
        snapshot: &ShroudSnapshot,
        frame: u32,
    ) -> Result<(), String> {
        self.validate_snapshot_geometry(snapshot)?;
        let restored_grid = if let Some(grid) = &snapshot.grid {
            let width = grid.width as usize;
            let height = grid.height as usize;
            let cells = grid
                .cells
                .iter()
                .map(|snapshot_cell| {
                    let shroud_levels = std::array::from_fn(|player_id| CellShroudLevel {
                        current_shroud: snapshot_cell.current_shroud[player_id],
                        active_shroud_level: snapshot_cell.active_shroud_level[player_id],
                    });
                    let packed_shroud_counts = u128::from_le_bytes(shroud_levels.map(|level| {
                        PartitionCell::packed_shroud_count(level.get_shroud_status())
                    }));
                    PartitionCell {
                        shroud_levels,
                        packed_shroud_counts,
                        // C++ PartitionCell::xfer does not persist threat/cash
                        // values. Those are rebuilt by the active simulation.
                        threat_values: [0; MAX_PLAYER_COUNT],
                        cash_values: [0; MAX_PLAYER_COUNT],
                    }
                })
                .collect();
            Some(ShroudGrid {
                // C++ xfers into a grid initialized from the staged map. The
                // original wire format carries counters, not another extent.
                world_origin_xy: self.grid_world_origin().unwrap_or_default(),
                width,
                height,
                cell_size: grid.cell_size,
                cells: cells::Cells::restored(cells),
                sight_terrain: self.shroud_grid.as_ref()
                    .filter(|g| g.width == width && g.height == height && g.cell_size == grid.cell_size)
                    .and_then(|g| g.sight_terrain.clone()),
                radar_sources: Default::default(),
                presentation_cells: None,
                presentation_clear_cells: None,
                cell_status_revision: 1,
                visibility_changes: Default::default(),
            })
        } else {
            None
        };

        let mut pending_undo_shroud_reveals =
            VecDeque::with_capacity(snapshot.pending_undo_shroud_reveals.len());
        for sighting in &snapshot.pending_undo_shroud_reveals {
            if sighting
                .where_pos
                .iter()
                .any(|component| !component.is_finite())
                || !sighting.how_far.is_finite()
                || sighting.how_far < 0.0
            {
                return Err("shroud snapshot contains an invalid pending reveal".to_string());
            }
            pending_undo_shroud_reveals.push_back(SightingInfo {
                object_look: sighting.object_look,
                where_pos: Coord3D::from_array(sighting.where_pos),
                how_far: sighting.how_far,
                for_whom: sighting.for_whom,
                expiration_frame: sighting.expiration_frame,
            });
        }

        let pending_full_reveal_players =
            Self::validated_pending_player_set(&snapshot.pending_full_reveal_players)?;
        let pending_permanent_reveal_players =
            Self::validated_pending_player_set(&snapshot.pending_permanent_reveal_players)?;

        self.shroud_grid = restored_grid;
        self.grid_epoch = self.grid_epoch.wrapping_add(1);
        self.pending_undo_shroud_reveals = pending_undo_shroud_reveals;
        self.pending_full_reveal_players = pending_full_reveal_players;
        self.pending_permanent_reveal_players = pending_permanent_reveal_players;
        self.dense_visibility.clear_visible_and_explored();
        for visible in &mut self.player_visible_objects {
            visible.clear();
        }
        for explored in &mut self.player_explored_objects {
            explored.clear();
        }
        self.force_update();
        self.last_update_frame = frame;
        self.last_vision_recalc_frame = frame;
        self.has_updated_once = true;
        Ok(())
    }

    fn validated_pending_player_set(players: &[u32]) -> Result<HashSet<u32>, String> {
        let mut result = HashSet::with_capacity(players.len());
        for &player_id in players {
            if (player_id as usize) >= MAX_PLAYER_COUNT {
                return Err(format!(
                    "shroud snapshot contains invalid pending player {player_id}"
                ));
            }
            if !result.insert(player_id) {
                return Err(format!(
                    "shroud snapshot contains duplicate pending player {player_id}"
                ));
            }
        }
        Ok(result)
    }

    /// Create a new ShroudManager
    pub fn new() -> Self {
        // Pre-allocate visible object sets for all players
        let player_visible_objects = vec![FxHashSet::default(); MAX_PLAYER_COUNT];
        let player_explored_objects = vec![FxHashSet::default(); MAX_PLAYER_COUNT];
        let host_object_shroud = vec![FxHashMap::default(); MAX_PLAYER_COUNT];
        let host_object_ever_seen = FxHashMap::default();

        ShroudManager {
            dense_visibility: DenseObjectVisibility::new(),
            player_visible_objects,
            player_explored_objects,
            host_object_shroud,
            host_object_ever_seen,
            shroud_grid: None,
            grid_epoch: 1,
            last_update_frame: 0,
            has_updated_once: false,
            host_vision_ready: false,
            last_vision_recalc_frame: 0,
            update_interval: DEFAULT_UPDATE_INTERVAL,
            vision_recalc_interval: VISION_RECALC_INTERVAL,
            pending_undo_shroud_reveals: VecDeque::new(),
            pending_full_reveal_players: HashSet::new(),
            pending_permanent_reveal_players: HashSet::new(),
        }
    }

    /// Initialize shroud grid with map dimensions
    ///
    /// Should be called after map is loaded with actual map dimensions
    pub fn init_shroud_grid(&mut self, map_width: f32, map_height: f32) {
        self.init_shroud_grid_at_origin([0.0, 0.0], map_width, map_height);
    }

    /// Initialize from this map's admitted C++ XY extent (Rust XZ).
    pub fn init_shroud_grid_at_origin(
        &mut self,
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
    ) {
        self.init_shroud_grid_at_origin_with_cell_size(
            world_origin_xy,
            map_width,
            map_height,
            SHROUD_GRID_CELL_SIZE,
        )
        .expect("valid compatibility shroud grid geometry");
    }

    /// Admit one map's actual geometry without publishing another grid owner.
    /// Validation/allocation finish before replacing cells or draining reveals.
    pub fn init_shroud_grid_at_origin_with_cell_size(
        &mut self,
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<(), String> {
        let replacement =
            Self::prepare_shroud_grid(world_origin_xy, map_width, map_height, cell_size)?;
        self.install_prepared_shroud_grid(replacement);
        Ok(())
    }

    /// Allocate and validate the replacement before mutating a live owner.
    pub fn prepare_shroud_grid(
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<PreparedShroudGrid, String> {
        ShroudGrid::new(world_origin_xy, map_width, map_height, cell_size).map(PreparedShroudGrid)
    }

    /// Install the prepared grid at the original partition reset point.
    pub fn install_prepared_shroud_grid(&mut self, replacement: PreparedShroudGrid) {
        self.shroud_grid = Some(replacement.0);
        self.grid_epoch = self.grid_epoch.wrapping_add(1);

        if let Some(grid) = self.shroud_grid.as_mut() {
            for player_id in self.pending_full_reveal_players.drain() {
                if (player_id as usize) < MAX_PLAYER_COUNT {
                    grid.reveal_map_for_player(player_id as usize);
                }
            }
            for player_id in self.pending_permanent_reveal_players.drain() {
                if (player_id as usize) < MAX_PLAYER_COUNT {
                    grid.reveal_map_for_player_permanently(player_id as usize);
                }
            }
        }

        if let Some(grid) = &self.shroud_grid {
            debug!(
                "Initialized shroud grid: {}x{} cells, origin {:?}, cell {}",
                grid.width, grid.height, grid.world_origin_xy, grid.cell_size
            );
        }
    }

    /// Set the visibility update interval
    ///
    /// Controls how frequently visibility is recalculated. Lower values mean
    /// more frequent updates but higher CPU cost. Default is 2 frames.
    ///
    /// # Arguments
    ///
    /// * `interval` - Frames between visibility updates (minimum 1)
    pub fn set_update_interval(&mut self, interval: u32) {
        self.update_interval = interval.max(1);
    }

    /// Get current visibility update interval
    pub fn get_update_interval(&self) -> u32 {
        self.update_interval
    }

    /// Get frame when visibility was last updated
    pub fn get_last_update_frame(&self) -> u32 {
        self.last_update_frame
    }

    /// Force immediate visibility update on next frame
    ///
    /// Used when major events occur that require fresh visibility data
    /// (e.g., units destroyed, new units created, vision upgrades applied)
    pub fn force_update(&mut self) {
        // Reset so next update() call will immediately recalculate
        self.last_update_frame = 0;
        self.last_vision_recalc_frame = 0;
        self.has_updated_once = false;
        self.host_vision_ready = false;
    }

    /// Clear all visibility information
    ///
    /// Resets shroud to completely obscured state. Useful for:
    /// - Scenario resets
    /// - Multiplayer match initialization
    /// - Debugging
    pub fn clear_all(&mut self) {
        self.dense_visibility.clear_all();
        for visible_set in &mut self.player_visible_objects {
            visible_set.clear();
        }
        for explored_set in &mut self.player_explored_objects {
            explored_set.clear();
        }
        for status in &mut self.host_object_shroud {
            status.clear();
        }
        self.host_object_ever_seen.clear();
        self.pending_undo_shroud_reveals.clear();
        self.last_update_frame = 0;
        self.last_vision_recalc_frame = 0;
        self.has_updated_once = false;
        self.host_vision_ready = false;
        // Drop terrain grid so permanent reveal lookers cannot leak across tests
        // / scenario resets. Callers re-init via init_shroud_grid.
        self.shroud_grid = None;
        self.grid_epoch = self.grid_epoch.wrapping_add(1);
    }

    /// Full new-game reset. C++ tears per-world shroud down with the world:
    /// `TheGameLogic::clearGameData` resets ThePartitionManager (PartitionData
    /// `m_shroudedness` / `m_everSeenByPlayer` die with the partition data)
    /// and ThePlayerList, destroying each Player's Shroud and its
    /// SightingInfo records. No object-shroud entry may outlive its GameLogic
    /// world — stale entries from a previous world would fog unrelated
    /// objects in the next world (Object IDs are recycled from 1).
    /// `clear_all` covers the per-player object sets and the terrain grid.
    /// The pre-grid reveal queues are session-level queued player intents
    /// (reveal map for player N at next grid init); a same-session world
    /// reset must retain them so queued full reveals still apply.
    pub fn reset_for_new_game(&mut self) {
        self.clear_all();
    }

    /// Monotonic `(grid_epoch, cell_status_revision)` pair identifying the
    /// current shroud grid cell states. Any grid replacement, reset, forget, or
    /// cell visibility transition changes this stamp.
    #[inline]
    pub fn vision_cache_stamp(&self) -> (u64, u64) {
        (
            self.grid_epoch,
            self.shroud_grid
                .as_ref()
                .map_or(0, |grid| grid.cell_status_revision),
        )
    }

    /// Visit changed cell coordinates and viewer masks exactly once per
    /// host pass. False means the caller must rebuild all cached targets.
    pub fn drain_visibility_changes(
        &mut self,
        previous: (u64, u64),
        mut visit: impl FnMut(i32, i32, u32),
    ) -> bool {
        let Some(grid) = self.shroud_grid.as_mut() else { return false };
        let journal = &mut grid.visibility_changes;
        let local = previous.0 == self.grid_epoch && journal.base != 0 && journal.base == previous.1;
        if local {
            for &(cell, mask) in &journal.cells {
                visit((cell % grid.width) as i32, (cell / grid.width) as i32, mask);
            }
        }
        journal.cells.clear();
        journal.base = grid.cell_status_revision;
        local
    }

    /// Set vision recalculation interval
    ///
    /// Controls how frequently full vision recalculation occurs.
    /// Default is 10 frames as required.
    ///
    /// # Arguments
    ///
    /// * `interval` - Frames between vision recalculations (minimum 1)
    pub fn set_vision_recalc_interval(&mut self, interval: u32) {
        self.vision_recalc_interval = interval.max(1);
    }

    /// Get current vision recalculation interval
    pub fn get_vision_recalc_interval(&self) -> u32 {
        self.vision_recalc_interval
    }
}

impl Default for ShroudManager {
    fn default() -> Self {
        Self::new()
    }
}
