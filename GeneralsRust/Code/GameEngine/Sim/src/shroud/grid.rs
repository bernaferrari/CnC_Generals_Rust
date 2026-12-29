//! Counter-based partition cells, sight terrain tiles, and shroud grid math.

use super::{
    MAX_PLAYER_COUNT, MAX_SHROUD_GRID_CELLS, PartitionCellShroudCounts, PlayerMask, cells,
    is_player_in_mask,
};
use game_engine::common::discrete_circle::DiscreteCircle;
use glam::Vec3 as Coord3D;
use std::sync::Arc;

/// Shroud visibility state for grid cells
/// Matches C++ CellShroudStatus enum from PartitionManager.h
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ShroudState {
    /// Never seen - completely black (CELLSHROUD_SHROUDED)
    #[default]
    Hidden = 0,
    /// Explored but not currently visible - darkened/fogged (CELLSHROUD_FOGGED)
    Explored = 1,
    /// Currently visible - bright/clear (CELLSHROUD_CLEAR)
    Visible = 2,
}

/// Per-player shroud level information for a cell
/// Matches C++ PartitionCell::ShroudLevel from PartitionManager.cpp
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CellShroudLevel {
    /// Current shroud state counter
    /// - Negative values (-N): N units are looking at this cell (CLEAR)
    /// - 0: No active lookers, but explored (FOGGED)
    /// - 1: Never explored (SHROUDED)
    ///
    /// Matches C++ m_currentShroud
    pub(super) current_shroud: i32,

    /// Active shroud level (passive shroud generators)
    /// Used for special abilities that create fog (e.g., stealth generators)
    /// Matches C++ m_activeShroudLevel
    pub(super) active_shroud_level: i32,
}

impl Default for CellShroudLevel {
    fn default() -> Self {
        Self {
            current_shroud: 1, // Start as SHROUDED
            active_shroud_level: 0,
        }
    }
}

impl CellShroudLevel {
    pub(super) fn count(&self, counts: &mut PartitionCellShroudCounts) {
        counts.total += 1;
        counts.shrouded += usize::from(self.current_shroud == 1);
        counts.fogged += usize::from(self.current_shroud == 0);
    }

    /// Get the shroud status for this cell
    /// Matches C++ PartitionCell::getShroudStatusForPlayer()
    pub(super) fn get_shroud_status(&self) -> ShroudState {
        if self.current_shroud == 1 {
            ShroudState::Hidden // CELLSHROUD_SHROUDED
        } else if self.current_shroud == 0 {
            ShroudState::Explored // CELLSHROUD_FOGGED (explored but not visible)
        } else {
            ShroudState::Visible // CELLSHROUD_CLEAR (actively being looked at)
        }
    }

    /// Add a looker to this cell
    /// Matches C++ PartitionCell::addLooker() from lines 1272-1300
    pub(super) fn add_looker(&mut self) -> (ShroudState, ShroudState) {
        let old_status = self.get_shroud_status();

        // The decreasing algorithm: A 1 will go straight to -1, otherwise just decrement
        self.current_shroud = std::cmp::min(self.current_shroud - 1, -1);

        let new_status = self.get_shroud_status();
        (old_status, new_status)
    }

    /// Remove a looker from this cell
    /// Matches C++ PartitionCell::removeLooker() from lines 1303-1336
    pub(super) fn remove_looker(&mut self) -> (ShroudState, ShroudState) {
        let old_status = self.get_shroud_status();

        // The increasing algorithm: -1 goes to min(1, activeLevel), otherwise increment
        if self.current_shroud == -1 {
            self.current_shroud = std::cmp::min(self.active_shroud_level, 1);
        } else {
            // In debug mode, C++ asserts current_shroud < 0
            // We'll just clamp to prevent errors in release mode
            self.current_shroud = std::cmp::min(self.current_shroud + 1, 1);
        }

        let new_status = self.get_shroud_status();
        (old_status, new_status)
    }

    /// Add active shrouder to this cell (passive fog generation)
    /// Matches C++ PartitionCell::addShrouder() from lines 1339-1363
    pub(super) fn add_shrouder(&mut self) -> (ShroudState, ShroudState) {
        let old_status = self.get_shroud_status();

        // Increasing active shroud: increment activeLevel, set CS to 1 if at zero
        self.active_shroud_level += 1;
        if self.current_shroud == 0 {
            self.current_shroud = 1;
        }

        let new_status = self.get_shroud_status();
        (old_status, new_status)
    }

    /// Remove active shrouder from this cell
    /// Matches C++ PartitionCell::removeShrouder() from lines 1366-1372
    pub(super) fn remove_shrouder(&mut self) {
        // Decreasing active shroud: just decrement activeLevel
        // This never results in a client change
        self.active_shroud_level = std::cmp::max(self.active_shroud_level - 1, 0);
    }
}

/// Partition cell with counter-based shroud tracking
/// Matches C++ PartitionCell from PartitionManager.cpp
#[derive(Debug, Clone)]
pub(super) struct PartitionCell {
    /// Shroud levels for each player (indexed by player ID)
    pub(super) shroud_levels: [CellShroudLevel; MAX_PLAYER_COUNT],

    // One byte per player. The low nibble counts shrouded cells and the
    // high nibble counts fogged cells, allowing up to 15 cells per sum.
    pub(super) packed_shroud_counts: u128,

    /// Threat value per player (for AI targeting)
    /// Matches C++ m_threatValue[MAX_PLAYER_COUNT]
    pub(super) threat_values: [u32; MAX_PLAYER_COUNT],

    /// Cash value per player (for AI resource tracking)
    /// Matches C++ m_cashValue[MAX_PLAYER_COUNT]
    pub(super) cash_values: [u32; MAX_PLAYER_COUNT],
}

impl Default for PartitionCell {
    fn default() -> Self {
        Self {
            shroud_levels: [CellShroudLevel::default(); MAX_PLAYER_COUNT],
            packed_shroud_counts: u128::from_le_bytes([1; MAX_PLAYER_COUNT]),
            threat_values: [0; MAX_PLAYER_COUNT],
            cash_values: [0; MAX_PLAYER_COUNT],
        }
    }
}

impl PartitionCell {
    pub(super) fn packed_shroud_count(status: ShroudState) -> u8 {
        match status {
            ShroudState::Hidden => 0x01,
            ShroudState::Explored => 0x10,
            ShroudState::Visible => 0,
        }
    }

    fn update_packed_shroud_count(
        &mut self,
        player_id: usize,
        old_status: ShroudState,
        new_status: ShroudState,
    ) -> bool {
        if old_status == new_status {
            return false;
        }
        let shift = player_id * 8;
        let count = u128::from(Self::packed_shroud_count(new_status));
        self.packed_shroud_counts =
            (self.packed_shroud_counts & !(0xffu128 << shift)) | (count << shift);
        true
    }

    /// Get shroud status for a specific player
    pub(super) fn get_shroud_status(&self, player_id: usize) -> ShroudState {
        if player_id >= MAX_PLAYER_COUNT {
            return ShroudState::Hidden;
        }
        self.shroud_levels[player_id].get_shroud_status()
    }

    /// Add looker for a player
    pub(super) fn add_looker(&mut self, player_id: usize) -> bool {
        if player_id >= MAX_PLAYER_COUNT {
            return false;
        }
        let (old_status, new_status) = self.shroud_levels[player_id].add_looker();
        self.update_packed_shroud_count(player_id, old_status, new_status)
    }

    /// Remove looker for a player
    pub(super) fn remove_looker(&mut self, player_id: usize) -> bool {
        if player_id >= MAX_PLAYER_COUNT {
            return false;
        }
        let (old_status, new_status) = self.shroud_levels[player_id].remove_looker();
        self.update_packed_shroud_count(player_id, old_status, new_status)
    }

    /// Add shrouder for a player
    pub(super) fn add_shrouder(&mut self, player_id: usize) -> bool {
        if player_id >= MAX_PLAYER_COUNT {
            return false;
        }
        let (old_status, new_status) = self.shroud_levels[player_id].add_shrouder();
        self.update_packed_shroud_count(player_id, old_status, new_status)
    }

    /// Remove shrouder for a player
    pub(super) fn remove_shrouder(&mut self, player_id: usize) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.shroud_levels[player_id].remove_shrouder();
    }

    /// Get threat value for player
    pub(super) fn get_threat_value(&self, player_id: usize) -> u32 {
        if player_id >= MAX_PLAYER_COUNT {
            return 0;
        }
        self.threat_values[player_id]
    }

    /// Add threat value for player
    pub(super) fn add_threat_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.threat_values[player_id] = self.threat_values[player_id].wrapping_add(value);
    }

    /// Remove threat value for player
    pub(super) fn remove_threat_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.threat_values[player_id] = self.threat_values[player_id].wrapping_sub(value);
    }

    /// Get cash value for player
    pub(super) fn get_cash_value(&self, player_id: usize) -> u32 {
        if player_id >= MAX_PLAYER_COUNT {
            return 0;
        }
        self.cash_values[player_id]
    }

    /// Add cash value for player
    pub(super) fn add_cash_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.cash_values[player_id] = self.cash_values[player_id].wrapping_add(value);
    }

    /// Remove cash value for player
    pub(super) fn remove_cash_value(&mut self, player_id: usize, value: u32) {
        if player_id >= MAX_PLAYER_COUNT {
            return;
        }
        self.cash_values[player_id] = self.cash_values[player_id].wrapping_sub(value);
    }
}

/// A tile whose highest point is below the observer cannot hide a crest.
/// Flat areas and high viewpoints can stamp entire scanlines at once.
#[derive(Debug)]
pub(super) struct SightTerrain {
    pub(super) samples: Vec<(f32, bool)>,
    pub(super) blocking_heights: Vec<f32>,
    tiles_wide: usize,
}

impl SightTerrain {
    const TILE: usize = 8;

    pub(super) fn blocks(prev: (f32, bool), next: (f32, bool), size: f32) -> bool {
        let rise = next.0 - prev.0;
        rise > size * 0.55 || ((prev.1 || next.1) && rise > 1.)
    }

    pub(super) fn new(samples: Vec<(f32, bool)>, w: usize, h: usize) -> Self {
        let tiles_wide = w.div_ceil(Self::TILE);
        let mut heights = vec![f32::NEG_INFINITY; tiles_wide * h.div_ceil(Self::TILE)];
        for (y, row) in samples.chunks_exact(w).enumerate() {
            for (x, chunk) in row.chunks(Self::TILE).enumerate() {
                let peak = &mut heights[y / Self::TILE * tiles_wide + x];
                for &(height, _) in chunk {
                    *peak = peak.max(height);
                }
            }
        }
        Self { samples, blocking_heights: heights, tiles_wide }
    }

    pub(super) fn unobstructed(&self, x: usize, y: usize, radius: usize, eye: f32) -> bool {
        let left = x.saturating_sub(radius) / Self::TILE;
        let right = ((x + radius) / Self::TILE).min(self.tiles_wide - 1);
        let top = y.saturating_sub(radius) / Self::TILE;
        let bottom = ((y + radius) / Self::TILE).min(self.blocking_heights.len() / self.tiles_wide - 1);
        (top..=bottom).all(|row| {
            self.blocking_heights[row * self.tiles_wide + left..=row * self.tiles_wide + right]
                .iter().all(|&height| height <= eye)
        })
    }
}

/// Status changes since the last host visibility pass. Repeated looks that
/// leave the cell visible never enter the journal. A bulk edit or a long
/// gap between readers falls back to a full refresh with bounded storage.
#[derive(Debug, Clone, Default)]
pub(super) struct VisibilityChanges {
    pub(super) base: u64,
    pub(super) cells: Vec<(usize, u32)>,
}

impl VisibilityChanges {
    pub(super) fn record(&mut self, cell: usize, player: usize) {
        if self.base == 0 { return; }
        if self.cells.len() >= 4096 {
            self.base = 0;
        } else {
            self.cells.push((cell, 1 << player));
        }
    }
}

/// Grid-based shroud tracking for spatial queries
/// Matches C++ PartitionManager grid structure
#[derive(Debug, Clone)]
pub(super) struct ShroudGrid {
    /// Admitted map lower corner on the C++ XY ground plane; runtime metadata,
    /// reconstructed from the map before restoring the serialized cell array.
    pub(super) world_origin_xy: [f32; 2],
    /// Grid dimensions (cells)
    pub(super) width: usize,
    pub(super) height: usize,
    /// Cell size in world units
    pub(super) cell_size: f32,
    /// Grid of partition cells
    pub(super) sight_terrain: Option<Arc<SightTerrain>>,
    pub(super) cells: cells::Cells,
    // Tokens are created when a radar first reads a player's statuses and
    // dropped when those statuses change. Clones can then diverge independently.
    pub(super) radar_sources: [Option<Arc<()>>; MAX_PLAYER_COUNT],
    // Only the current viewer needs a frozen grid. Older frames can retain
    // their immutable bytes while the next snapshot reflects new counters.
    pub(super) presentation_cells: Option<(usize, Arc<[u8]>)>,
    pub(super) presentation_clear_cells: Option<Arc<[u8]>>,
    /// Monotonic counter bumped whenever any cell's shroud status changes.
    pub(super) cell_status_revision: u64,
    pub(super) visibility_changes: VisibilityChanges,
}

/// An allocated grid that can be installed after a boundary switch commits.
/// Preparing it does not mutate a session or consume its pending reveal queues.
pub struct PreparedShroudGrid(pub(super) ShroudGrid);

impl ShroudGrid {
    pub(super) fn dimensions_for_extent(
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<(usize, usize, f32, usize), String> {
        if world_origin_xy.iter().any(|value| !value.is_finite())
            || !map_width.is_finite()
            || !map_height.is_finite()
            || !cell_size.is_finite()
        {
            return Err("shroud grid geometry must be finite".into());
        }
        // Original PartitionManager::init clamps finite cell size and extents.
        let cell_size = cell_size.max(1.0);
        let map_width = map_width.max(1.0);
        let map_height = map_height.max(1.0);
        if !(world_origin_xy[0] + map_width).is_finite()
            || !(world_origin_xy[1] + map_height).is_finite()
        {
            return Err("shroud grid extent overflows".into());
        }
        let inverse = (1.0_f64 / f64::from(cell_size)) as f32;
        // C++ PartitionManager.cpp:2586-2587 REAL_TO_INT_CEIL: an integral
        // quotient gains a cell (BaseType.h:204-226, NEAR/PC24 setFPMode).
        let width_f = game_engine::base_type::fast_float_ceil(map_width * inverse);
        let height_f = game_engine::base_type::fast_float_ceil(map_height * inverse);
        if !width_f.is_finite()
            || !height_f.is_finite()
            || width_f < 1.0
            || height_f < 1.0
            || width_f >= i32::MAX as f32
            || height_f >= i32::MAX as f32
        {
            return Err("shroud grid dimensions are not representable".into());
        }
        let width = width_f as usize;
        let height = height_f as usize;
        let total_cells = width
            .checked_mul(height)
            .filter(|count| *count <= MAX_SHROUD_GRID_CELLS)
            .ok_or_else(|| "shroud grid exceeds supported cell allocation".to_string())?;
        Ok((width, height, cell_size, total_cells))
    }

    pub(super) fn new(
        world_origin_xy: [f32; 2],
        map_width: f32,
        map_height: f32,
        cell_size: f32,
    ) -> Result<Self, String> {
        let (width, height, cell_size, total_cells) =
            Self::dimensions_for_extent(world_origin_xy, map_width, map_height, cell_size)?;
        let mut cells = Vec::new();
        cells
            .try_reserve_exact(total_cells)
            .map_err(|_| "cannot allocate shroud grid cells".to_string())?;
        cells.resize(total_cells, PartitionCell::default());
        Ok(Self {
            world_origin_xy,
            width,
            height,
            cell_size,
            cells: cells::Cells::new(cells),
            sight_terrain: None,
            radar_sources: Default::default(),
            presentation_cells: None,
            presentation_clear_cells: None,
            cell_status_revision: 1,
            visibility_changes: Default::default(),
        })
    }

    pub(super) fn invalidate_cell_status_views(&mut self, player_id: usize, changed: bool) {
        if changed {
            self.cell_status_revision = self.cell_status_revision.wrapping_add(1);
            self.radar_sources[player_id] = None;
            if self.presentation_cells.as_ref().is_some_and(|(viewer, _)| *viewer == player_id) {
                self.presentation_cells = None;
            }
        }
    }

    /// Convert world position to grid coordinates
    pub(super) fn world_to_grid(&self, pos: &Coord3D) -> Option<(usize, usize)> {
        let (x, y) = self.world_to_signed_cell(pos);

        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            Some((x as usize, y as usize))
        } else {
            None
        }
    }

    /// C++ PartitionManager.h:1506 subtracts the map extent before flooring.
    /// Keep signed off-map centers so circle spans can clip at the boundary.
    pub(super) fn world_to_signed_cell(&self, pos: &Coord3D) -> (i32, i32) {
        let inverse = (1.0_f64 / f64::from(self.cell_size)) as f32;
        (
            game_engine::base_type::real_to_int_floor((pos.x - self.world_origin_xy[0]) * inverse),
            game_engine::base_type::real_to_int_floor((pos.y - self.world_origin_xy[1]) * inverse),
        )
    }

    /// Convert world distance to cell distance
    pub(super) fn world_to_cell_dist(&self, world_dist: f32) -> i32 {
        // C++ PartitionManager.h:1515 REAL_TO_INT_CEIL.
        game_engine::base_type::real_to_int_ceil(
            world_dist * (1.0_f64 / f64::from(self.cell_size)) as f32,
        )
        .max(1)
    }

    /// Get cell at grid coordinates
    pub(super) fn get_cell(&self, x: usize, y: usize) -> Option<&PartitionCell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        self.cells.get(y * self.width + x)
    }

    #[cfg(test)]
    pub(super) fn get_cell_mut(&mut self, x: usize, y: usize) -> Option<&mut PartitionCell> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let index = y * self.width + x;
        Some(self.cells.edit(index))
    }

    /// Get state for a grid cell and player
    pub(super) fn get_cell_state(&self, player_id: usize, x: usize, y: usize) -> ShroudState {
        self.get_cell(x, y)
            .map(|cell| cell.get_shroud_status(player_id))
            .unwrap_or(ShroudState::Hidden)
    }

    /// Check if a position is visible to a player
    pub(super) fn is_position_visible(&self, player_id: usize, pos: &Coord3D) -> bool {
        if let Some((x, y)) = self.world_to_grid(pos) {
            self.get_cell_state(player_id, x, y) == ShroudState::Visible
        } else {
            false
        }
    }

    /// Check if a position has been explored by a player
    pub(super) fn is_position_explored(&self, player_id: usize, pos: &Coord3D) -> bool {
        if let Some((x, y)) = self.world_to_grid(pos) {
            let state = self.get_cell_state(player_id, x, y);
            state == ShroudState::Explored || state == ShroudState::Visible
        } else {
            false
        }
    }

    // Full-map operations invalidate every cached view once, even if no
    // visible status changed. Circular operations record individual transitions.
    fn update_map(&mut self, player: usize, update: impl Fn(&mut PartitionCell, usize)) {
        if player >= MAX_PLAYER_COUNT {
            return;
        }
        for cell in self.cells.iter_mut() {
            update(cell, player);
        }
        self.visibility_changes.base = 0;
        self.invalidate_cell_status_views(player, true);
    }

    pub(super) fn reveal_map_for_player(&mut self, player: usize) {
        self.update_map(player, |cell, player| {
            cell.add_looker(player);
            cell.remove_looker(player);
        });
    }

    pub(super) fn reveal_map_for_player_permanently(&mut self, player: usize) {
        self.update_map(player, |cell, player| {
            cell.add_looker(player);
        });
    }

    pub(super) fn undo_reveal_map_for_player_permanently(&mut self, player: usize) {
        self.update_map(player, |cell, player| {
            cell.remove_looker(player);
        });
    }

    pub(super) fn shroud_map_for_player(&mut self, player: usize) {
        self.update_map(player, |cell, player| {
            cell.add_shrouder(player);
            cell.remove_shrouder(player);
        });
    }

    fn circle(&self, center: &Coord3D, radius: f32) -> CellCircle {
        let (x, y) = self.world_to_signed_cell(center);
        CellCircle {
            x,
            y,
            radius: self.world_to_cell_dist(radius),
            width: self.width,
            height: self.height,
        }
    }

    pub(super) fn stamp_visibility(
        &mut self,
        center: &Coord3D,
        radius: f32,
        mask: PlayerMask,
        update: impl Fn(&mut PartitionCell, usize) -> bool,
    ) {
        self.circle(center, radius)
            .for_each_span(mask, |player, row, left, right| {
                let start = row * self.width + left;
                let line = self.cells.span(start, row * self.width + right);
                let mut changed = false;
                for (i, cell) in line.iter_mut().enumerate() {
                    if update(cell, player) {
                        self.visibility_changes.record(start + i, player);
                        changed = true;
                    }
                }
                self.invalidate_cell_status_views(player, changed);
            });
    }

    pub(super) fn stamp_influence(
        &mut self,
        center: &Coord3D,
        radius: f32,
        base: u32,
        mask: PlayerMask,
        update: impl Fn(&mut PartitionCell, usize, u32),
    ) {
        if base == 0 || mask & ((1 << MAX_PLAYER_COUNT) - 1) == 0 {
            return;
        }
        let circle = self.circle(center, radius);
        // PartitionManager::doThreatAffect and doValueAffect give the
        // outermost cells a nonzero weight by adding one to the radius.
        let falloff = (circle.radius + 1) as f32;
        circle.for_each_span(mask, |player, row, left, right| {
            let offset = row * self.width;
            let dy = row as f32 - circle.y as f32;
            let line = self.cells.span(offset + left, offset + right);
            for (i, cell) in line.iter_mut().enumerate() {
                let dx = (left + i) as f32 - circle.x as f32;
                let distance = (dx * dx + dy * dy).sqrt();
                let weight = (1.0 - distance / falloff).clamp(0.0, 1.0);
                let amount = (base as f32 * weight) as u32;
                if amount > 0 {
                    update(cell, player, amount);
                }
            }
        });
    }
}

/// A signed center can lie outside the map. Clip only the inclusive spans,
/// preserving player order and the discrete circle's scanline order.
struct CellCircle {
    x: i32,
    y: i32,
    radius: i32,
    width: usize,
    height: usize,
}

impl CellCircle {
    fn for_each_span(&self, mask: PlayerMask, mut visit: impl FnMut(usize, usize, usize, usize)) {
        for player in 0..MAX_PLAYER_COUNT {
            if !is_player_in_mask(player as u32, mask) {
                continue;
            }
            DiscreteCircle::draw_circle_at(self.x, self.y, self.radius, |left, right, row| {
                let left = left.max(0);
                let right = right.min(self.width as i32 - 1);
                if row >= 0 && row < self.height as i32 && left <= right {
                    visit(player, row as usize, left as usize, right as usize);
                }
            });
        }
    }
}
