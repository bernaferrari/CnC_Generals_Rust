use generals_game_domain::math::PortableMath as _;
use super::partition_coi::{HostPartitionFootprint, cells_touched_for_footprint};

#[path = "partition_radius_query.rs"]
mod radius_query;

use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
use std::collections::{HashMap, HashSet};
// Read a circular sample as at most two contiguous runs, so bulk
// queries can keep SIMD loops and avoid allocating a temporary vector.
// Small bins always retain registration order regardless of phase.
#[inline]
pub(super) fn crowd_slices<T>(rows: &[T], seed: usize, budget: usize) -> [&[T]; 2] {
    if rows.len() <= budget { return [rows, &[]]; }
    let start = seed % rows.len();
    let first = budget.min(rows.len() - start);
    [&rows[start..start + first], &rows[..budget - first]]
}

mod partition_contacts;
mod partition_containment;
mod partition_continuation;
mod partition_dirty;
mod partition_ghosts;
mod partition_scalars;
pub(in crate::game_logic) use partition_contacts::{ContactBatch, ContactPatches, TrafficClass};
pub(crate) use partition_continuation::PartitionContinuation;
use partition_dirty::{PartitionObject, PartitionWork, PendingCells};

/// C++ PartitionManager PartitionCellSize (world units).
pub const PARTITION_CELL_SIZE_RESIDUAL: f32 = 40.0;

/// Last value/threat stamp for a live host object (C++ SightingInfo residual).
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HostPartitionAffectStamp {
    pub x: f32,
    pub z: f32,
    pub range: f32,
    pub value: u32,
    pub threat: u32,
    pub mask: u32,
}

/// Bounding rectangle of a module's cells; `None` when it has none.
fn cell_bounds(cells: &[(i32, i32)]) -> Option<[i32; 4]> {
    let (&(x, z), rest) = cells.split_first()?;
    Some(rest.iter().fold([x, z, x, z], |[ax, az, bx, bz], &(x, z)| {
        [ax.min(x), az.min(z), bx.max(x), bz.max(z)]
    }))
}

/// Compact broadphase occupant written at registration: identity plus the
/// contact circle `ContactBounds::of` computes (`|major| + |minor|` for box,
/// `|major|` otherwise). Sixteen bytes, read inline from the cell's own vec.
#[derive(Debug, Clone, Copy)]
pub(super) struct CellOccupant {
    pub(super) id: u32,
    pub(super) x: f32,
    pub(super) z: f32,
    pub(super) contact_radius: f32,
}

impl CellOccupant {
    #[inline(always)]
    pub(super) fn of(id: u32, x: f32, z: f32, fp: HostPartitionFootprint) -> Self {
        let contact_radius = if fp.is_box {
            fp.major_radius.abs() + fp.minor_radius.abs()
        } else {
            fp.major_radius.abs()
        };
        Self { id, x, z, contact_radius }
    }
}

/// Minimal partition manager mirroring WW3D map reveal + collide broadphase residual.
#[derive(Debug, Default)]
pub struct PartitionManager {
    /// Receiving terrain extent, independent of the padded partition grid.
    map_extent: Option<(glam::Vec3, glam::Vec3)>,
    /// Immutable receiving map geometry; mapless programmatic values retain the
    /// retail fixture grid until a real map is admitted.
    grid: Option<PartitionGrid>,
    /// Derived from the receiving logical terrain when this grid is admitted.
    terrain_high: Vec<f32>,
    revealed_players: FxHashSet<u32>,
    /// Dense cell storage for the admitted grid (`cz * w + cx`), zero hashing
    /// on insert, remove, neighbor walk, radius query, and sweep. An empty vec
    /// is exactly an unoccupied cell; `occupied_dense_cells` tracks non-empty.
    dense_cells: Vec<Vec<CellOccupant>>,
    /// Invalidates per-pass classifications when new peers enter a cell.
    cell_admissions: Vec<u32>,
    /// Occupied cell count within `dense_cells`, maintained on 0↔1 transitions
    /// so `cell_count` stays exact and O(1).
    occupied_dense_cells: usize,
    /// Cell key (cx, cz) → occupants, only for pre-map or out-of-grid
    /// coordinates (negative or beyond the admitted dimensions).
    overflow_cells: FxHashMap<(i32, i32), Vec<CellOccupant>>,
    /// Objects sitting in the dirty queue with `update_cells == true`; their
    /// stored occupant pose can lag their live pose arbitrarily, so broadphase
    /// pre-rejection must fall through to the exact object read for them.
    pending_cell_updates: PendingCells,
    // Recycle the outgoing COI buffer on the next moving actor.
    footprint_scratch: Vec<(i32, i32)>,
    /// Object id → every overlapping cell (C++ COI list).
    object_cells: FxHashMap<u32, PartitionObject>,
    /// Every module of `object_cells` that covers at least one cell, with its
    /// `cell_bounds`, in ascending ID order. Updated wherever a module's cells
    /// change, so wide queries read the live membership without hashing or
    /// sorting. Derived from `object_cells`; never saved.
    bounds_by_id: Vec<(u32, [i32; 4])>,
    /// Detached modules retain the ghost's footprint without live cell membership.
    ghost_cells: FxHashMap<u64, PartitionObject>,
    ghost_scene: generals_sim::w3d_ghost::W3DGhostObjectManager,
    dirty: Vec<PartitionWork>,
    namespace: std::sync::Arc<()>,
    /// Same receiving WorldServices grid; this handle adds no scalar storage.
    scalar_owner: Option<partition_scalars::ScalarOwner>,
}

#[derive(Clone, Copy, Debug)]
struct PartitionGrid {
    origin: [f32; 2],
    dimensions: [usize; 2],
    cell_size: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PartitionFootprintStamp {
    coordinates: [u32; 5],
    is_small: bool,
    is_box: bool,
}

impl PartitionFootprintStamp {
    fn new(x: f32, z: f32, footprint: HostPartitionFootprint) -> Self {
        Self {
            coordinates: [x, z, footprint.major_radius, footprint.minor_radius, footprint.angle]
                .map(f32::to_bits),
            is_small: footprint.is_small,
            is_box: footprint.is_box,
        }
    }
}

impl PartitionManager {
    pub fn new() -> Self {
        Self {
            map_extent: None,
            grid: None,
            terrain_high: Vec::new(),
            revealed_players: FxHashSet::default(),
            dense_cells: Vec::new(),
            cell_admissions: Vec::new(),
            occupied_dense_cells: 0,
            overflow_cells: FxHashMap::default(),
            pending_cell_updates: PendingCells::default(),
            footprint_scratch: Vec::new(),
            object_cells: FxHashMap::default(),
            bounds_by_id: Vec::new(),
            ghost_cells: FxHashMap::default(),
            ghost_scene: Default::default(),
            dirty: Vec::new(),
            namespace: std::sync::Arc::new(()),
            scalar_owner: None,
        }
    }

    pub(crate) fn set_map_extent(&mut self, min: glam::Vec3, max: glam::Vec3) {
        self.map_extent = Some((min, max));
    }

    /// Deterministic read-only checksum of this world's partition registrations
    /// and reveal latches. Shroud cells themselves live on `ShroudManager`.
    pub(in crate::game_logic) fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        let mut revealed: Vec<u32> = self.revealed_players.iter().copied().collect();
        revealed.sort_unstable();
        crc.write_u32(revealed.len() as u32);
        for player_id in revealed {
            crc.write_u32(player_id);
        }

        let mut registered: Vec<(u32, &[(i32, i32)])> = self
            .object_cells
            .iter()
            .map(|(&id, entry)| (id, entry.cells.as_slice()))
            .collect();
        registered.sort_unstable_by_key(|&(id, _)| id);
        crc.write_u32(registered.len() as u32);
        for (id, cells) in registered {
            crc.write_u32(id);
            crc.write_u32(cells.len() as u32);
            for &(cx, cz) in cells {
                crc.write_i32(cx);
                crc.write_i32(cz);
            }
        }
    }

    pub(in crate::game_logic) fn refresh_object_map_status(
        &self,
        object: &mut crate::game_logic::Object,
    ) {
        if let Some((min, max)) = self.map_extent {
            let position = object.get_position();
            object.status.off_map = !(min.x < position.x
                && position.x < max.x
                && min.z < position.z
                && position.z < max.z);
        }
    }

    /// Both collision and shroud sample the grid admitted by this map. There
    /// is no config poll or independent cell-size selection in a query.
    pub(crate) fn configure_grid_from_shroud(
        &mut self,
        shroud: &generals_sim::shroud::ShroudManager,
    ) {
        self.clear_registered_objects();
        self.revealed_players.clear();
        self.terrain_high.clear();
        self.grid = shroud
            .grid_dimensions()
            .zip(shroud.grid_world_origin())
            .map(|((width, height, cell_size), origin)| PartitionGrid {
                origin,
                dimensions: [width, height],
                cell_size,
            });
        self.dense_cells = match self.grid {
            Some(grid) => vec![Vec::new(); grid.dimensions[0] * grid.dimensions[1]],
            None => Vec::new(),
        };
        self.cell_admissions = vec![0; self.dense_cells.len()];
        self.occupied_dense_cells = 0;
    }

    pub(in crate::game_logic) fn rebuild_terrain_high(
        &mut self,
        terrain: &generals_sim::terrain::TerrainHeightMap,
    ) {
        self.terrain_high.clear();
        let Some(grid) = self.grid else { return };
        if !terrain.has_height_map() {
            return;
        }
        self.terrain_high.reserve(grid.dimensions[0] * grid.dimensions[1]);
        let steps = (grid.cell_size / 10.0).ceil();
        let step = grid.cell_size / steps;
        for y in 0..grid.dimensions[1] {
            for x in 0..grid.dimensions[0] {
                let xbase = grid.origin[0] + x as f32 * grid.cell_size;
                let ybase = grid.origin[1] + y as f32 * grid.cell_size;
                let mut high = f32::NEG_INFINITY;
                let mut yy = 0.0;
                while yy <= grid.cell_size {
                    let mut xx = 0.0;
                    while xx <= grid.cell_size {
                        high = high.max(terrain.get_ground_height(xbase + xx, ybase + yy, None));
                        xx += step;
                    }
                    yy += step;
                }
                self.terrain_high.push(high);
            }
        }
    }

    pub(in crate::game_logic) fn terrain_high_along_line(
        &self,
        start: glam::Vec3,
        end: glam::Vec3,
    ) -> Option<f32> {
        let grid = self.grid?;
        if self.terrain_high.len() != grid.dimensions[0] * grid.dimensions[1] {
            return None;
        }
        let (mut x, mut y) = self.receiving_cell_coords(start.x, start.z);
        let (end_x, end_y) = self.receiving_cell_coords(end.x, end.z);
        let dx = (i64::from(end_x) - i64::from(x)).abs();
        let dy = (i64::from(end_y) - i64::from(y)).abs();
        let sx = if end_x >= x { 1 } else { -1 };
        let sy = if end_y >= y { 1 } else { -1 };
        let (den, add, mut x1, mut y1, mut x2, mut y2) =
            (dx.max(dy), dx.min(dy), sx, sy, sx, sy);
        if dx >= dy { x1 = 0; y2 = 0; } else { x2 = 0; y1 = 0; }
        let mut num = den / 2;
        let mut highest: Option<f32> = None;
        for pixel in 0..=den {
            if x >= 0 && y >= 0 && (x as usize) < grid.dimensions[0] && (y as usize) < grid.dimensions[1] {
                let h = self.terrain_high[y as usize * grid.dimensions[0] + x as usize];
                highest = Some(highest.map_or(h, |old| old.max(h)));
            }
            if pixel == den { break; }
            num += add;
            if num >= den {
                num -= den;
                x += x1;
                y += y1;
            }
            x += x2;
            y += y2;
        }
        highest
    }

    /// Dense slot for in-grid coordinates; pre-map or out-of-grid
    /// coordinates live in the overflow map instead.
    #[inline(always)]
    fn dense_slot(&self, cx: i32, cz: i32) -> Option<usize> {
        let grid = self.grid?;
        let [w, h] = grid.dimensions;
        if cx >= 0 && cz >= 0 && (cx as usize) < w && (cz as usize) < h {
            Some(cz as usize * w + cx as usize)
        } else {
            None
        }
    }

    /// Occupants of one cell, `None` exactly where the legacy sparse map had
    /// no entry (an empty dense vec is an unoccupied cell).
    #[inline(always)]
    pub(super) fn cell_slice(&self, cx: i32, cz: i32) -> Option<&[CellOccupant]> {
        if let Some(slot) = self.dense_slot(cx, cz) {
            let list = &self.dense_cells[slot];
            return (!list.is_empty()).then_some(list.as_slice());
        }
        self.overflow_cells.get(&(cx, cz)).map(Vec::as_slice)
    }

    /// Mutable occupant vec for one cell, materializing overflow entries.
    #[inline(always)]
    fn cell_vec_mut(&mut self, cx: i32, cz: i32) -> &mut Vec<CellOccupant> {
        match self.dense_slot(cx, cz) {
            Some(slot) => &mut self.dense_cells[slot],
            None => self.overflow_cells.entry((cx, cz)).or_default(),
        }
    }

    #[inline(always)]
    pub(super) fn admission_stamp(&self, x: i32, z: i32) -> Option<(usize, u32)> {
        let slot = self.dense_slot(x, z)?;
        Some((slot, self.cell_admissions[slot]))
    }

    #[inline(always)]
    fn push_cell_occupant(&mut self, key: (i32, i32), occupant: CellOccupant) {
        if let Some(slot) = self.dense_slot(key.0, key.1) {
            self.cell_admissions[slot] = self.cell_admissions[slot].wrapping_add(1);
            let list = &mut self.dense_cells[slot];
            if list.is_empty() {
                self.occupied_dense_cells += 1;
            }
            list.push(occupant);
        } else {
            self.overflow_cells.entry(key).or_default().push(occupant);
        }
    }

    /// Drop every membership of `id` in `key`, mirroring the legacy sparse
    /// removal of emptied overflow cells and the dense occupancy count.
    fn remove_cell_occupant(&mut self, key: (i32, i32), id: u32) {
        if let Some(slot) = self.dense_slot(key.0, key.1) {
            let list = &mut self.dense_cells[slot];
            let occupied = !list.is_empty();
            list.retain(|occupant| occupant.id != id);
            if occupied && list.is_empty() {
                self.occupied_dense_cells -= 1;
            }
        } else if let Some(list) = self.overflow_cells.get_mut(&key) {
            list.retain(|occupant| occupant.id != id);
            if list.is_empty() {
                self.overflow_cells.remove(&key);
            }
        }
    }

    /// Exact occupied-cell count the legacy sparse map reported: a cell
    /// exists exactly while at least one occupant is registered in it.
    #[inline(always)]
    pub(super) fn occupied_cell_count(&self) -> usize {
        self.occupied_dense_cells + self.overflow_cells.len()
    }

    /// Objects queued with `update_cells` can have arbitrarily stale occupant
    /// poses; broadphase pre-rejection falls through to exact reads for them.
    #[inline(always)]
    pub(in crate::game_logic) fn is_pending_cell_update(&self, id: u32) -> bool {
        self.pending_cell_updates.contains(id)
    }

    /// Reject a disjoint contact using only the compact cell row. The extra
    /// 0.02 covers sub-threshold position drift beyond the exact test's 0.01.
    /// For stale rows, use the latest notified pose or defer to the live object.
    #[inline]
    pub(super) fn may_reach_occupant(
        &self,
        center: glam::Vec3,
        radius: f32,
        occupant: &CellOccupant,
    ) -> bool {
        !Self::disjoint(center, radius, occupant)
            || self.pending_cell_updates.may_reach(occupant.id, center, radius)
    }

    /// Filter a whole cell before touching the object store or per-mover
    /// deduplication table. Sweep and COI use opposite traversal orders.
    /// Rows already contain the circle inline, so avoid transposing them
    /// into temporary vectors on every short sweep.
    #[inline(always)]
    fn reachable_rows<'a>(
        &'a self,
        rows: &'a [CellOccupant],
        center: glam::Vec3,
        radius: f32,
    ) -> impl DoubleEndedIterator<Item = &'a CellOccupant> {
        rows.iter().filter(move |row| self.may_reach_occupant(center, radius, row))
    }

    #[inline]
    fn disjoint(center: glam::Vec3, radius: f32, row: &CellOccupant) -> bool {
        let dx = center.x - row.x;
        let dz = center.z - row.z;
        let reach = radius + row.contact_radius + 0.01 + 0.02;
        dx * dx + dz * dz > reach * reach
    }

    // Four compact circles at a time, without a second spatial index. Keep
    // the scalar expression's operation order and NaN fallthrough. Pending
    // motion can bring a rejected row back into reach before the COI pass.
    #[inline]
    pub(super) fn visit_reachable<'a, const REVERSE: bool>(
        &'a self, rows: &'a [CellOccupant], center: glam::Vec3, radius: f32,
        visit: &mut impl FnMut(&'a CellOccupant),
    ) {
        use glam::Vec4;
        let (groups, tail) = rows.as_chunks::<4>();
        let pending = !self.pending_cell_updates.is_empty();
        if REVERSE {
            for row in self.reachable_rows(tail, center, radius).rev() {
                visit(row);
            }
        }
        for i in 0..groups.len() {
            let group @ [a, b, c, d] = &groups[if REVERSE { groups.len() - 1 - i } else { i }];
            let dx = Vec4::splat(center.x) - Vec4::new(a.x, b.x, c.x, d.x);
            let dz = Vec4::splat(center.z) - Vec4::new(a.z, b.z, c.z, d.z);
            let reach = Vec4::splat(radius)
                + Vec4::new(a.contact_radius, b.contact_radius, c.contact_radius, d.contact_radius)
                + Vec4::splat(0.01) + Vec4::splat(0.02);
            let mut live = !(dx * dx + dz * dz).cmpgt(reach * reach).bitmask() & 0xf;
            if pending {
                let mut check = !live & 0xf;
                while check != 0 {
                    let lane = check.trailing_zeros() as usize;
                    check &= check - 1;
                    if self.pending_cell_updates.may_reach(group[lane].id, center, radius) {
                        live |= 1 << lane;
                    }
                }
            }
            while live != 0 {
                let lane = if REVERSE { 31 - live.leading_zeros() } else { live.trailing_zeros() };
                visit(&group[lane as usize]);
                live ^= 1 << lane;
            }
        }
        if !REVERSE {
            for row in self.reachable_rows(tail, center, radius) {
                visit(row);
            }
        }
    }

    /// Iterate every occupied cell (dense row-major, then overflow) exactly
    /// for consumers whose result is order-independent after their own sort.
    pub(super) fn for_each_occupied_cell<'a>(&'a self, mut visit: impl FnMut((i32, i32), &'a [CellOccupant])) {
        if let Some(grid) = self.grid {
            let w = grid.dimensions[0];
            for (slot, list) in self.dense_cells.iter().enumerate() {
                if list.is_empty() {
                    continue;
                }
                visit(((slot % w) as i32, (slot / w) as i32), list);
            }
        }
        for (&key, list) in &self.overflow_cells {
            visit(key, list);
        }
    }

    /// Sorted `(cell, ids)` rows exactly as the continuation capture exposes
    /// them; shared by save/load and parity assertions.
    #[cfg(test)]
    pub(super) fn captured_cell_id_rows(&self) -> Vec<((i32, i32), Vec<u32>)> {
        let mut rows: Vec<((i32, i32), Vec<u32>)> = Vec::new();
        self.for_each_occupied_cell(|cell, occupants| {
            rows.push((cell, occupants.iter().map(|occupant| occupant.id).collect()));
        });
        rows.sort_by_key(|row| row.0);
        rows
    }

    /// Rebuild dense/overflow membership from a continuation capture. Occupant
    /// poses are unknown at this point; infinite contact radii conservatively
    /// disable broadphase pre-rejection until the next live re-registration.
    pub(super) fn rebucket_captured_cells(&mut self, cells: Vec<((i32, i32), Vec<u32>)>) {
        for list in self.dense_cells.iter_mut() {
            list.clear();
        }
        self.overflow_cells.clear();
        self.occupied_dense_cells = 0;
        for (key, ids) in cells {
            for id in ids {
                self.push_cell_occupant(key, CellOccupant {
                    id,
                    x: 0.0,
                    z: 0.0,
                    contact_radius: f32::INFINITY,
                });
            }
        }
    }

    fn receiving_cell_coords(&self, x: f32, z: f32) -> (i32, i32) {
        match self.grid {
            Some(grid) => (
                game_engine::base_type::real_to_int_floor(
                    (x - grid.origin[0]) * ((1.0_f64 / f64::from(grid.cell_size)) as f32),
                ),
                game_engine::base_type::real_to_int_floor(
                    (z - grid.origin[1]) * ((1.0_f64 / f64::from(grid.cell_size)) as f32),
                ),
            ),
            None => Self::cell_coords(x, z),
        }
    }

    fn footprint_cells(&self, x: f32, z: f32, fp: HostPartitionFootprint, buffer: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
        match self.grid {
            Some(grid) => super::partition_coi::stamp_grid_into(
                grid.origin, grid.dimensions, grid.cell_size, x, z, fp, buffer,
            )
                .expect("receiving Object partition footprint must be valid and within the admitted sample budget"),
            None => cells_touched_for_footprint(x,z,fp),
        }
    }

    /// Use live PartitionData COIs only for the same geometry as the shroud grid.
    pub(in crate::game_logic) fn matching_shroud_grid(
        &self,
        origin: [f32; 2],
        dimensions: [usize; 2],
        cell_size: f32,
    ) -> Option<&Self> {
        self.grid
            .filter(|grid| {
                grid.dimensions == dimensions
                    && grid.origin.map(f32::to_bits) == origin.map(f32::to_bits)
                    && grid.cell_size.to_bits() == cell_size.to_bits()
            })
            .map(|_| self)
    }

    /// The attached COI list can be on an older transform until the dirty
    /// phase runs. Exact inputs guarantee the same footprint for this query.
    pub(in crate::game_logic) fn stamped_footprint_cells(
        &self,
        id: u32,
        x: f32,
        z: f32,
        footprint: HostPartitionFootprint,
    ) -> Option<&[(i32, i32)]> {
        let module = self.object_cells.get(&id)?;
        (module.footprint_stamp == Some(PartitionFootprintStamp::new(x, z, footprint)))
            .then_some(module.cells.as_slice())
    }

    /// C++ PartitionManager::revealMapForPlayer (non-permanent).
    /// Shroud crate / RevealMapForPlayer script: addLooker+removeLooker → FOGGED.
    pub fn reveal_map_for_player(
        &mut self,
        shroud: &mut generals_sim::shroud::ShroudManager,
        player_id: u32,
    ) {
        crate::fow_rendering::reveal_entire_map_explored_for_player(shroud, player_id);
    }

    /// C++ PartitionManager::revealMapForPlayerPermanently — observer/defeat only.
    pub fn reveal_map_for_player_permanently(
        &mut self,
        shroud: &mut generals_sim::shroud::ShroudManager,
        player_id: u32,
    ) {
        if self.revealed_players.insert(player_id) {
            crate::fow_rendering::reveal_entire_map_for_player(shroud, player_id);
        }
    }

    pub fn has_revealed_map(&self, player_id: u32) -> bool {
        self.revealed_players.contains(&player_id)
    }

    /// World XZ → cell indices before a grid is admitted: C++ `worldToCell`
    /// at the residual cell size (REAL_TO_INT_FLOOR of w * m_cellSizeInv).
    pub fn cell_coords(x: f32, z: f32) -> (i32, i32) {
        super::partition_coi::world_to_cell(x, z)
    }

    /// C++ `registerObject` residual — stamp the object's authored geometry COI
    /// (`doSmallFill` / `doCircleFill` / `doRectFill`), not a selection-radius AABB.
    pub fn register_object_at(&mut self, id: u32, x: f32, z: f32) {
        self.register_object_geometry(id, x, z, HostPartitionFootprint::small_circle(0.0));
    }

    /// Stamp every partition cell overlapping a circle of `radius`.
    /// Small radii use `doSmallFill`; larger ones use `doCircleFill`.
    pub fn register_object_footprint(&mut self, id: u32, x: f32, z: f32, radius: f32) {
        let r = radius.max(0.0);
        let fp = if r
            <= self
                .grid
                .map_or(PARTITION_CELL_SIZE_RESIDUAL, |grid| grid.cell_size)
                * 0.5
        {
            HostPartitionFootprint::small_circle(r)
        } else {
            HostPartitionFootprint {
                major_radius: r,
                minor_radius: r,
                angle: 0.0,
                is_small: false,
                is_box: false,
            }
        };
        self.register_object_geometry(id, x, z, fp);
    }

    pub(super) fn many_dirty(&self) -> bool {
        self.dirty.len() >= 32
    }

    /// In a large movement pass the same bucket may be rewritten hundreds
    /// of times. Stable deletion of all movers followed by appending them
    /// in dirty order produces the same final membership as rotating each
    /// mover to the back, with one compaction per affected bucket.
    pub(super) fn refresh_moving_cells(
        &mut self,
        mut pose: impl FnMut(u32) -> (f32, f32, HostPartitionFootprint),
    ) {
        let mut touched = FxHashSet::<(i32, i32)>::default();
        let mut moved = Vec::new();
        for dirty in self.dirty_objects().filter(|d| d.update_cells) {
            let id = dirty.object_id;
            let module = &self.object_cells[&id];
            touched.extend(module.cells.iter().copied());
            moved.push(id);
        }
        for key in touched {
            if let Some(slot) = self.dense_slot(key.0, key.1) {
                let list = &mut self.dense_cells[slot];
                let occupied = !list.is_empty();
                list.retain(|row| !self.pending_cell_updates.contains(row.id));
                if occupied && list.is_empty() { self.occupied_dense_cells -= 1; }
            } else if let Some(list) = self.overflow_cells.get_mut(&key) {
                list.retain(|row| !self.pending_cell_updates.contains(row.id));
                if list.is_empty() { self.overflow_cells.remove(&key); }
            }
        }
        // The dirty queue pops from the end. Module identity and the dirty
        // bits must survive until the ordinary scalar maintenance callbacks.
        let mut reindex = false;
        for id in moved.into_iter().rev() {
            let (x, z, fp) = pose(id);
            let scratch = std::mem::take(&mut self.footprint_scratch);
            let keys = self.footprint_cells(x, z, fp, scratch);
            let occupant = CellOccupant::of(id, x, z, fp);
            for &key in &keys { self.push_cell_occupant(key, occupant); }
            let bounds = cell_bounds(&keys);
            let module = self.object_cells.get_mut(&id).expect("attached moving object");
            self.footprint_scratch = std::mem::replace(&mut module.cells, keys);
            module.footprint_stamp = Some(PartitionFootprintStamp::new(x, z, fp));
            if module.cell_bounds != bounds {
                // Avoid N ordered vector insertions on initial placement.
                reindex |= module.cell_bounds.is_some() != bounds.is_some();
                module.cell_bounds = bounds;
                if !reindex { self.index_module_bounds(id, bounds); }
            }
        }
        if reindex { self.reindex_module_bounds(); }
    }

    /// C++ `PartitionData::updateCellsTouched` — stamp every overlapping cell.
    pub fn register_object_geometry(
        &mut self,
        id: u32,
        x: f32,
        z: f32,
        fp: HostPartitionFootprint,
    ) {
        let stamp = PartitionFootprintStamp::new(x, z, fp);
        // A collision-only refresh or vertical move may reuse exact coverage.
        // Still rotate memberships below, as callback order is observable.
        let keys = if self.object_cells.get(&id).is_some_and(|m| m.footprint_stamp == Some(stamp)) {
            None
        } else {
            let buffer = std::mem::take(&mut self.footprint_scratch);
            Some(self.footprint_cells(x, z, fp, buffer))
        };
        // Re-stamping appends the actor to each cell. Preserve that order
        // without deleting and rebuilding identical coverage or its index.
        if let Some(module) = self.object_cells.get_mut(&id)
            && keys.as_ref().is_none_or(|cells| module.cells == *cells)
        {
            // Move the key list out so the occupant tables can mutate without
            // aliasing the module borrow; nothing observes the emptied module
            // before it is restored below.
            if let Some(cells) = keys {
                self.footprint_scratch = cells;
            }
            let rotated = std::mem::take(&mut module.cells);
            module.footprint_stamp = Some(stamp);
            // Same-cell coverage still re-stamps the pose: an object walking
            // inside one 40x40 cell must not keep its entry-point occupant
            // coordinates or broadphase pre-rejection goes stale.
            let occupant = CellOccupant::of(id, x, z, fp);
            for key in &rotated {
                let list = self.cell_vec_mut(key.0, key.1);
                if let Some(at) = list.iter().position(|entry| entry.id == id) {
                    list[at] = occupant;
                    if at + 1 < list.len() {
                        list[at..].rotate_left(1);
                    }
                }
            }
            self.object_cells.get_mut(&id).expect("registration module").cells = rotated;
            return;
        }
        let keys = keys.expect("changed coverage requires new cells");
        // Replace the bounds in place once the new footprint is known.
        if let Some(module) = self.object_cells.get_mut(&id) {
            let old = std::mem::take(&mut module.cells);
            self.remove_live_cell_membership(id, &old);
            self.footprint_scratch = old;
        }
        let occupant = CellOccupant::of(id, x, z, fp);
        for key in &keys {
            self.push_cell_occupant(*key, occupant);
        }
        let bounds = cell_bounds(&keys);
        let module = self.object_cells.entry(id).or_default();
        module.cell_bounds = bounds;
        module.cells = keys;
        module.footprint_stamp = Some(stamp);
        self.index_module_bounds(id, bounds);
    }

    /// Keep `bounds_by_id` in step with a module whose cells just changed.
    fn index_module_bounds(&mut self, id: u32, bounds: Option<[i32; 4]>) {
        match (self.bounds_by_id.binary_search_by_key(&id, |row| row.0), bounds) {
            (Ok(at), Some(bounds)) => self.bounds_by_id[at].1 = bounds,
            (Ok(at), None) => {
                self.bounds_by_id.remove(at);
            }
            (Err(at), Some(bounds)) => self.bounds_by_id.insert(at, (id, bounds)),
            (Err(_), None) => {}
        }
    }

    /// Rebuild `bounds_by_id` after `object_cells` was replaced wholesale.
    pub(super) fn reindex_module_bounds(&mut self) {
        self.bounds_by_id = self
            .object_cells
            .iter()
            .filter_map(|(&id, module)| Some((id, module.cell_bounds?)))
            .collect();
        self.bounds_by_id.sort_unstable_by_key(|row| row.0);
    }

    /// C++ unRegisterObject completes the live membership change even when
    /// the fog scene retains the old PartitionData.
    pub fn unregister_object(&mut self, id: u32) -> bool {
        let Some(module) = self.object_cells.remove(&id) else {
            return false;
        };
        self.index_module_bounds(id, None);
        self.remove_live_cell_membership(id, &module.cells);
        let queued = module.pending_index;
        let retained = self.release_object_ghost(id, module);
        if let Some(at) = queued {
            self.detach_dirty_partition(id, at, retained);
        }
        true
    }

    fn remove_live_cell_membership(&mut self, id: u32, cells: &[(i32, i32)]) {
        for key in cells {
            self.remove_cell_occupant(*key, id);
        }
    }

    /// Candidate neighbor object ids for collide (center cell + 8 neighbors).
    /// Point queries stay 9-cell; object collide must use [`Self::neighbor_object_ids_of`].
    pub fn neighbor_object_ids(&self, x: f32, z: f32) -> Vec<u32> {
        let (cx, cz) = self.receiving_cell_coords(x, z);
        let mut out = Vec::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(list) = self.cell_slice(cx + dx, cz + dz) {
                    out.extend(list.iter().map(|occupant| occupant.id));
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// C++ `PartitionData::addPossibleCollisions` — every other module in
    /// **every** COI cell of `id`, not the 9-cell ring around its center.
    pub fn neighbor_object_ids_of(&self, id: u32) -> Vec<u32> {
        let Some(keys) = self.object_cells.get(&id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for key in &keys.cells {
            if let Some(list) = self.cell_slice(key.0, key.1) {
                out.extend(list.iter().map(|occupant| occupant.id));
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Broadphase IDs from C++ FASTER_GCO radius buckets over stored COIs.
    /// Current callers retain the explicit sorted-ID set policy and must apply
    /// their actual Object distance/geometry/relation filters themselves.
    /// This does not implement source COI visitation or SimpleObjectIterator order.
    pub fn ids_in_radius(&self, x: f32, z: f32, radius: f32) -> Vec<u32> {
        if self.object_cells.is_empty() {
            return Vec::new();
        }
        let query = self.radius_cell_query(x, z, radius.max(0.0));
        let mut out = Vec::new();
        self.visit_occupied_radius_candidates(&query, |cell, objects| {
            if query.accepts(cell) {
                out.extend(objects.iter().map(|occupant| occupant.id));
            }
        });
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Repeated short-range combat queries. Use direct cell lookups even
    /// at the map border, where an exact radius iterator may scan the world.
    /// Limit pending *work entries* before testing bounds, so a long queue
    /// of distant movers does not cost one full traversal per hit.
    pub(super) fn combat_neighbors(
        &self, center: glam::Vec3, radius: f32, seed: usize, out: &mut Vec<u32>,
    ) {
        let (cx, cz) = self.receiving_cell_coords(center.x, center.z);
        let [x0,z0,x1,z1] = self.cell_box_for_xz(center - radius, center + radius);
        for z in z0.max(cz.saturating_sub(8))..=z1.min(cz.saturating_add(8)) {
            for x in x0.max(cx.saturating_sub(8))..=x1.min(cx.saturating_add(8)) {
                let Some(rows) = self.cell_slice(x, z) else { continue };
                for part in crowd_slices(rows, seed, 24) {
                    out.extend(part.iter().map(|row| row.id));
                }
            }
        }
        for part in crowd_slices(&self.dirty, seed, 64) {
            for work in part {
                if let PartitionWork::Object(row) = work
                    && row.update_cells && self.pending_cell_updates.may_reach(row.object_id, center, radius)
                {
                    out.push(row.object_id);
                }
            }
        }
    }

    /// Include incoming movers before the next partition update. A stale
    /// footprint or a sparse ID has an unknown bound and always passes.
    pub(in crate::game_logic) fn incoming_in_radius(
        &self,
        center: glam::Vec3,
        radius: f32,
    ) -> impl Iterator<Item = u32> + '_ {
        self.dirty_objects()
            .filter(move |row| {
                row.update_cells
                    && self
                        .pending_cell_updates
                        .may_reach(row.object_id, center, radius)
            })
            .map(|row| row.object_id)
    }

    /// Existential queries need neither sorted IDs nor deduplication.
    pub(in crate::game_logic) fn any_in_radius_buckets(
        &self,
        x: f32,
        z: f32,
        radius: f32,
        mut matches: impl FnMut(u32) -> bool,
    ) -> bool {
        let query = self.radius_cell_query(x, z, radius.max(0.));
        let mut found = false;
        self.visit_occupied_radius_candidates(&query, |cell, members| {
            if !found && query.accepts(cell) {
                found = members.iter().any(|item| matches(item.id));
            }
        });
        found
    }

    fn radius_cell_query(&self, x: f32, z: f32, radius: f32) -> radius_query::RadiusCellQuery {
        let (cx, cz) = self.receiving_cell_coords(x, z);
        radius_query::RadiusCellQuery::new(
            [cx, cz],
            self.grid
                .map_or(PARTITION_CELL_SIZE_RESIDUAL, |grid| grid.cell_size),
            self.grid.map(|grid| grid.dimensions),
            radius,
        )
    }

    fn visit_occupied_radius_candidates<'a>(
        &'a self,
        query: &radius_query::RadiusCellQuery,
        mut visit: impl FnMut([i32; 2], &'a [CellOccupant]),
    ) {
        if let Some(([min_x, min_z], [max_x, max_z])) =
            query.local_lookup_bounds(self.occupied_cell_count())
        {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    if let Some(objects) = self.cell_slice(x, z) {
                        visit([x, z], objects);
                    }
                }
            }
        } else {
            // Every consumer sorts by a tie-free traversal key or sorts and
            // dedups ids, so dense row-major then overflow order is exact.
            self.for_each_occupied_cell(|(x, z), objects| visit([x, z], objects));
        }
    }

    fn occupied_cells_in_radius_order(
        &self,
        query: &radius_query::RadiusCellQuery,
    ) -> Vec<((i32, i64, i64), &[CellOccupant])> {
        let mut cells = Vec::new();
        self.visit_occupied_radius_candidates(query, |cell, occupants| {
            if let Some(key) = query.traversal_key(cell) {
                cells.push((key, occupants));
            }
        });
        cells.sort_unstable_by_key(|(key, _)| *key);
        cells
    }

    /// C++ getClosestObjects -> SimpleObjectIterator(ITER_FASTEST).
    /// Distance and object filters run while the iterator is built, before any
    /// caller callback. Preserve first-COI dedup even when a filter rejects it.
    /// Cells own chronological insertion vectors; reverse them for CPP prepend
    /// order. SimpleObjectIterator::insert prepends again, so reverse the final
    /// accepted vector. No parallel index, persistent cursor or ambient flags.
    pub(in crate::game_logic) fn ids_in_radius_iterator_order(
        &self,
        x: f32,
        z: f32,
        radius: f32,
        mut accept: impl FnMut(u32) -> bool,
    ) -> Vec<u32> {
        let mut result = Vec::new();
        self.visit_radius_coi_order(x, z, radius, |id| {
            if accept(id) {
                result.push(id);
            }
        });
        result.reverse();
        result
    }

    /// Legacy box coverage samples at half-cell intervals and can omit
    /// the cell containing a nose or tail. Include the adjacent cells
    /// for precise flight queries without changing authored membership.
    pub(in crate::game_logic) fn sweep_cell_margin(&self) -> f32 {
        self.grid.map_or(PARTITION_CELL_SIZE_RESIDUAL, |grid| grid.cell_size)
    }

    /// Sweeps reduce to a minimum time of impact, independent of visit order.
    /// Bound sparse diagonal queries by occupied cells, even far off the map.
    pub(in crate::game_logic) fn visit_sweep_candidates(
        &self, lo: glam::Vec3, hi: glam::Vec3, visit: impl FnMut(u32),
    ) {
        self.visit_sweep::<false>(lo, hi, visit);
    }

    /// Each object registered in a cell that overlaps the box, once and in
    /// ascending ID order. Long look-ahead boxes can span thousands of fine
    /// cells, and a body covering many of them would otherwise be visited
    /// once per cell. Use cell lists for local queries and the sorted
    /// bounds for broad or crowded ones. The candidate set is the same as
    /// `visit_sweep_candidates`, read from the live membership, so a module
    /// that moved earlier in the tick is found where it is registered now.
    #[inline]
    pub(in crate::game_logic) fn object_cell_bounds(&self, id: u32) -> Option<[i32; 4]> {
        self.object_cells.get(&id).and_then(|module| module.cell_bounds)
    }

    #[inline]
    pub(in crate::game_logic) fn cell_box_for_xz(&self, lo: glam::Vec3, hi: glam::Vec3) -> [i32; 4] {
        let (x0, z0) = self.receiving_cell_coords(lo.x, lo.z);
        let (x1, z1) = self.receiving_cell_coords(hi.x, hi.z);
        [x0, z0, x1, z1]
    }

    #[inline]
    pub(in crate::game_logic) fn object_touches_cell_box(
        &self,
        id: u32,
        [x0, z0, x1, z1]: [i32; 4],
    ) -> bool {
        self.object_cells.get(&id).is_some_and(|module| {
            module
                .cells
                .iter()
                .any(|&(x, z)| (x0..=x1).contains(&x) && (z0..=z1).contains(&z))
        })
    }

    pub(in crate::game_logic) fn visit_distinct_sweep_candidates(
        &self, lo: glam::Vec3, hi: glam::Vec3, visit: impl FnMut(u32),
    ) {
        self.visit_sweep::<true>(lo, hi, visit);
    }

    fn visit_sweep<const DISTINCT: bool>(
        &self, lo: glam::Vec3, hi: glam::Vec3, mut visit: impl FnMut(u32),
    ) {
        let (x0, z0) = self.receiving_cell_coords(lo.x, lo.z);
        let (x1, z1) = self.receiving_cell_coords(hi.x, hi.z);
        let area = (i64::from(x1) - i64::from(x0) + 1)
            .saturating_mul(i64::from(z1) - i64::from(z0) + 1);
        // A hash probe can cost several sequential bounds checks. Keep
        // small boxes local, but avoid rechecking a large body in every
        // fine cell. Sorting duplicates also costs more in dense cells.
        let occupied = self.occupied_cell_count();
        let cell_limit = if DISTINCT { occupied / 4 } else { occupied };
        let local_limit = (self.bounds_by_id.len() / 8).min(cell_limit);
        if area <= local_limit as i64 {
            if !DISTINCT {
                return self.for_each_in_xz_aabb(lo.x, hi.x, lo.z, hi.z, visit);
            }
            // Copy whole occupied cell runs. Normal sweeps stay on the stack,
            // while packed cells spill without dropping or reordering contacts.
            let mut local = [0u32; 64];
            let mut used = 0;
            let mut spill = Vec::new();
            for z in z0..=z1 {
                for x in x0..=x1 {
                    let Some(cell) = self.cell_slice(x, z) else { continue };
                    if spill.is_empty() && used + cell.len() <= local.len() {
                        for (slot, occupant) in local[used..used + cell.len()].iter_mut().zip(cell) {
                            *slot = occupant.id;
                        }
                        used += cell.len();
                    } else {
                        if spill.is_empty() {
                            spill.reserve(used + cell.len());
                            spill.extend_from_slice(&local[..used]);
                        }
                        spill.extend(cell.iter().map(|occupant| occupant.id));
                    }
                }
            }
            let ids = if spill.is_empty() { &mut local[..used] } else { &mut spill[..] };
            ids.sort_unstable();
            let mut previous = None;
            for &id in ids.iter() {
                if previous != Some(id) {
                    visit(id);
                    previous = Some(id);
                }
            }
            return;
        }
        // `bounds_by_id` holds exactly the modules with cells, already in
        // ascending ID order, so each one is visited once without sorting.
        let inside = |&(x, z): &(i32, i32)| (x0..=x1).contains(&x) && (z0..=z1).contains(&z);
        for &(id, [ax, az, bx, bz]) in &self.bounds_by_id {
            let hit = if ax > x1 || bx < x0 || az > z1 || bz < z0 {
                false
            } else if ax >= x0 && bx <= x1 && az >= z0 && bz <= z1 {
                true
            } else {
                self.object_cells.get(&id).is_some_and(|module| module.cells.iter().any(inside))
            };
            if hit {
                visit(id);
            }
        }
    }

    /// Visits every object registered in any partition cell overlapped by the
    /// XZ capsule of half-width `radius` around the segment `from -> to`.
    /// Objects spanning multiple cells may be visited more than once, exactly
    /// like `visit_sweep_candidates`; swept narrowphase reductions are
    /// idempotent and order-independent by construction.
    ///
    /// Stepping follows the segment's major cell axis, so long diagonal
    /// sweeps touch O(length) cells instead of the swept bounding box's
    /// O(length^2). Every span is padded conservatively, so the capsule's
    /// cells are a strict superset of what the same capsule's bounding-box
    /// query would visit.
    #[cfg(test)]
    pub(in crate::game_logic) fn visit_swept_segment_candidates(
        &self,
        from: glam::Vec3,
        to: glam::Vec3,
        radius: f32,
        mut visit: impl FnMut(&CellOccupant),
    ) {
        self.for_each_swept_segment_cell(from, to, radius, |cx, cz| {
            if let Some(occupants) = self.cell_slice(cx, cz) {
                for occupant in occupants {
                    visit(occupant);
                }
            }
        });
    }

    /// Cell-level capsule walk behind `visit_swept_segment_candidates`;
    /// columns may repeat across the degenerate path boundary by design.
    pub(super) fn for_each_swept_segment_cell(
        &self,
        from: glam::Vec3,
        to: glam::Vec3,
        radius: f32,
        mut visit: impl FnMut(i32, i32),
    ) {
        let radius = radius.max(0.0);
        let min_x = from.x.min(to.x) - radius;
        let max_x = from.x.max(to.x) + radius;
        let min_z = from.z.min(to.z) - radius;
        let max_z = from.z.max(to.z) + radius;
        let (cx0, cz0) = self.receiving_cell_coords(min_x, min_z);
        let (cx1, cz1) = self.receiving_cell_coords(max_x, max_z);
        let area = (i64::from(cx1) - i64::from(cx0) + 1)
            .saturating_mul(i64::from(cz1) - i64::from(cz0) + 1);
        let dxz = (to.x - from.x, to.z - from.z);
        // Short segments and tiny swaths stay on the exact rectangle walk.
        if area <= 9 || dxz.0 * dxz.0 + dxz.1 * dxz.1 < 1e-6 {
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    visit(cx, cz);
                }
            }
            return;
        }

        let cell_size = self
            .grid
            .map_or(PARTITION_CELL_SIZE_RESIDUAL, |grid| grid.cell_size);
        let origin = self.grid.map_or([0.0, 0.0], |grid| grid.origin);
        // Continuous cell-space endpoints and radius.
        let ax = (from.x - origin[0]) / cell_size;
        let az = (from.z - origin[1]) / cell_size;
        let bx = (to.x - origin[0]) / cell_size;
        let bz = (to.z - origin[1]) / cell_size;
        let r = radius / cell_size;
        let (dmaj, dmin) = (bx - ax, bz - az);
        // Major axis is the one with more cell-space travel.
        let x_major = dmaj.abs() >= dmin.abs();
        let (a_maj, a_min, b_maj, b_min) = if x_major {
            (ax, az, bx, bz)
        } else {
            (az, ax, bz, bx)
        };
        let span_maj = b_maj - a_maj;
        let slope = (b_min - a_min) / span_maj;
        // Stepped columns cover the endpoint caps as well; interpolation is
        // clamped to the segment so cap discs are reached through endpoints.
        // The capsule lies strictly inside the world AABB, so columns outside
        // the AABB cell range cannot overlap it; clamping sheds the endpoint
        // halo cells without dropping a single overlapped cell.
        let (col_lo, col_hi, minor_lo, minor_hi) = if x_major {
            (cx0, cx1, cz0, cz1)
        } else {
            (cz0, cz1, cx0, cx1)
        };
        let first = ((a_maj.min(b_maj) - r).floor() as i32)
            .saturating_sub(1)
            .max(col_lo);
        let last = ((a_maj.max(b_maj) + r).ceil() as i32 + 1).min(col_hi);
        // Conservative minor padding: a capsule point in this column sits
        // within r (per axis) of a centerline point whose major coordinate is
        // within r + 1 of the column, and the centerline minor shears by at
        // most |slope| per major unit. Grazing cells stay included.
        let pad = r + slope.abs() * (r + 1.0) + 1.0;
        for column in first..=last {
            let t0 = ((column as f32) - a_maj) / span_maj;
            let t1 = ((column as f32) + 1.0 - a_maj) / span_maj;
            let center = |t: f32| a_min + (b_min - a_min) * t.clamp(0.0, 1.0);
            let c0 = center(t0);
            let c1 = center(t1);
            let lo = c0.min(c1) - pad;
            let hi = c0.max(c1) + pad;
            let zlo = (lo.floor() as i32).max(minor_lo);
            let zhi = (hi.ceil() as i32).min(minor_hi);
            for minor in zlo..=zhi {
                if x_major {
                    visit(column, minor);
                } else {
                    visit(minor, column);
                }
            }
        }
    }

    /// Zero-allocation broadphase visitor for all objects in partition cells
    /// overlapping `[min_x..=max_x] x [min_z..=max_z]`. Objects spanning
    /// multiple cells may be visited more than once; callers selecting the
    /// earliest impact parameter along a segment are naturally idempotent.
    pub(in crate::game_logic) fn for_each_in_xz_aabb(
        &self,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
        mut visit: impl FnMut(u32),
    ) {
        let (cmin_x, cmin_z) = self.receiving_cell_coords(min_x, min_z);
        let (cmax_x, cmax_z) = self.receiving_cell_coords(max_x, max_z);
        for cz in cmin_z..=cmax_z {
            for cx in cmin_x..=cmax_x {
                if let Some(occupants) = self.cell_slice(cx, cz) {
                    for occupant in occupants {
                        visit(occupant.id);
                    }
                }
            }
        }
    }

    /// Visits the first COI encounter of each object before the original
    /// iterator prepends its accepted objects.
    pub(in crate::game_logic) fn visit_radius_coi_order(
        &self,
        x: f32,
        z: f32,
        radius: f32,
        mut visit: impl FnMut(u32),
    ) {
        let query = self.radius_cell_query(x, z, radius);
        let cells = self.occupied_cells_in_radius_order(&query);
        let mut seen = HashSet::new();
        for (_, occupants) in cells {
            for occupant in occupants.iter().rev() {
                if seen.insert(occupant.id) {
                    visit(occupant.id);
                }
            }
        }
    }

    /// CPP getClosestObject scans the closest occupied radius first, visits
    /// the whole radius, and keeps the first strictly closest allowed object.
    pub(in crate::game_logic) fn closest_in_radius(
        &self,
        x: f32,
        z: f32,
        radius: f32,
        mut distance_if_allowed: impl FnMut(u32) -> Option<f32>,
    ) -> Option<u32> {
        let query = self.radius_cell_query(x, z, radius);
        let cells = self.occupied_cells_in_radius_order(&query);
        let mut seen = HashSet::new();
        let mut closest = None;
        let mut best_distance = radius * radius;
        let mut found_radius = None;
        for ((ring, _, _), occupants) in cells {
            if found_radius.is_some_and(|found| ring > found) {
                break;
            }
            for occupant in occupants.iter().rev() {
                let id = occupant.id;
                if !seen.insert(id) {
                    continue;
                }
                if let Some(distance) = distance_if_allowed(id) {
                    if distance < best_distance {
                        best_distance = distance;
                        closest = Some(id);
                        found_radius = Some(ring);
                    }
                }
            }
        }
        closest
    }

    pub fn registered_count(&self) -> usize {
        self.object_cells.len()
    }

    pub fn is_registered(&self, id: u32) -> bool {
        self.object_cells.contains_key(&id)
    }

    pub fn cell_count(&self) -> usize {
        self.occupied_cell_count()
    }

    /// Drop collide registration without clearing FOW reveal.
    pub fn clear_registered_objects(&mut self) {
        for list in self.dense_cells.iter_mut() {
            list.clear();
        }
        self.overflow_cells.clear();
        self.occupied_dense_cells = 0;
        self.pending_cell_updates.clear();
        self.object_cells.clear();
        self.bounds_by_id.clear();
        self.dirty.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shroud_reuses_only_live_cells_stamped_for_the_exact_grid_and_pose() {
        let origin = [20.0, -30.0];
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        shroud
            .init_shroud_grid_at_origin_with_cell_size(origin, 150.0, 180.0, 30.0)
            .unwrap();
        let (width, height, cell_size) = shroud.grid_dimensions().unwrap();
        let dimensions = [width, height];
        let mut partition = PartitionManager::new();
        partition.configure_grid_from_shroud(&shroud);

        let footprint = HostPartitionFootprint {
            major_radius: 40.0,
            minor_radius: 12.0,
            angle: 0.7,
            is_small: false,
            is_box: true,
        };
        let [x, z] = [48.0, 22.0];
        partition.register_object_geometry(7, x, z, footprint);
        let owner = partition.matching_shroud_grid(origin, dimensions, cell_size).unwrap();
        let cells = owner.stamped_footprint_cells(7, x, z, footprint).unwrap();
        let expected = super::super::partition_coi::cells_touched_for_footprint_on_grid(
            origin, dimensions, cell_size, x, z, footprint,
        )
        .unwrap();
        assert!(expected.len() > 1);
        assert_eq!(cells, expected);
        assert!(std::ptr::eq(cells, partition.object_cells[&7].cells.as_slice()));
        assert!(owner.stamped_footprint_cells(7, x + 0.001, z, footprint).is_none());
        assert!(owner.stamped_footprint_cells(7, x, z, HostPartitionFootprint {
            angle: 0.75,
            ..footprint
        }).is_none());
        assert!(partition.matching_shroud_grid([origin[0] + 1.0, origin[1]], dimensions, cell_size).is_none());

        partition.register_object_geometry(8, x, z, footprint);
        partition.register_object_geometry(7, x, z, footprint);
        for key in &expected {
            let ids: Vec<u32> = partition
                .cell_slice(key.0, key.1)
                .expect("registered cell")
                .iter()
                .map(|occupant| occupant.id)
                .collect();
            assert_eq!(ids, &[8, 7]);
        }
        assert!(partition.unregister_object(7));
        assert!(partition.stamped_footprint_cells(7, x, z, footprint).is_none());
    }

    #[test]
    fn partition_cell_register_and_neighbors() {
        let mut pm = PartitionManager::new();
        assert_eq!(PARTITION_CELL_SIZE_RESIDUAL, 40.0);
        pm.register_object_at(1, 10.0, 10.0);
        pm.register_object_at(2, 15.0, 12.0); // same cell
        pm.register_object_at(3, 100.0, 100.0); // far cell
        assert_eq!(pm.registered_count(), 3);
        let n = pm.neighbor_object_ids(10.0, 10.0);
        assert!(n.contains(&1) && n.contains(&2));
        assert!(!n.contains(&3));
        pm.unregister_object(1);
        assert_eq!(pm.registered_count(), 2);
        // Move object 2 into far cell.
        pm.register_object_at(2, 100.0, 100.0);
        let n2 = pm.neighbor_object_ids(100.0, 100.0);
        assert!(n2.contains(&2) && n2.contains(&3));
        // Radius query includes far cell when radius is large enough.
        let wide = pm.ids_in_radius(10.0, 10.0, 200.0);
        assert!(wide.contains(&2) && wide.contains(&3));
        let tight = pm.ids_in_radius(10.0, 10.0, 5.0);
        assert!(!tight.contains(&3));
    }

    #[test]
    fn distinct_sweep_candidates_follow_live_membership_in_id_order() {
        let mut pm = PartitionManager::new();
        let tilted = HostPartitionFootprint {
            major_radius: 90.0,
            minor_radius: 10.0,
            angle: 0.7,
            is_small: false,
            is_box: true,
        };
        let check = |pm: &PartitionManager| {
            for (lo, hi) in [
                ((0.0, 0.0), (0.0, 0.0)),
                ((-500.0, -500.0), (500.0, 500.0)),
                ((-60.0, -20.0), (300.0, 10.0)),
                ((30.0, 40.0), (220.0, 400.0)),
                ((-200.0, 50.0), (-10.0, 90.0)),
            ] {
                let lo = glam::Vec3::new(lo.0, 0.0, lo.1);
                let hi = glam::Vec3::new(hi.0, 0.0, hi.1);
                // Both visitors share the broad query. Compare them against
                // actual cell membership, including gaps in rotated boxes.
                let (x0, z0) = pm.receiving_cell_coords(lo.x, lo.z);
                let (x1, z1) = pm.receiving_cell_coords(hi.x, hi.z);
                let mut expected = Vec::new();
                pm.for_each_occupied_cell(|(x, z), occupants| {
                    if (x0..=x1).contains(&x) && (z0..=z1).contains(&z) {
                        expected.extend(occupants.iter().map(|occupant| occupant.id));
                    }
                });
                expected.sort_unstable();
                expected.dedup();
                let mut every = Vec::new();
                pm.visit_sweep_candidates(lo, hi, |id| every.push(id));
                every.sort_unstable();
                every.dedup();
                assert_eq!(every, expected, "box {lo} .. {hi}");
                let mut distinct = Vec::new();
                pm.visit_distinct_sweep_candidates(lo, hi, |id| distinct.push(id));
                assert_eq!(distinct, every, "box {lo} .. {hi}");
            }
        };
        for id in (1..40).rev() {
            let at = id as f32 * 13.0 - 200.0;
            if id % 5 == 0 {
                pm.register_object_geometry(id, at, -at * 0.5, tilted);
            } else {
                pm.register_object_footprint(id, at, at * 0.3, (id % 4) as f32 * 9.0);
            }
        }
        check(&pm);
        // Force a local sweep to exceed inline capacity, including duplicates.
        for id in (40..125).rev() {
            pm.register_object_footprint(id, 0., 0., 8.);
        }
        check(&pm);
        for id in (2..40).step_by(3) {
            pm.register_object_at(id, -(id as f32) * 7.0, 120.0);
        }
        pm.unregister_object(7);
        pm.unregister_object(20);
        check(&pm);
        pm.clear_registered_objects();
        check(&pm);
        pm.register_object_geometry(3, 10.0, 10.0, tilted);
        check(&pm);
    }

    #[test]
    fn large_box_coi_shares_cells_beyond_nine_cell_ring() {
        let mut pm = PartitionManager::new();
        let building = HostPartitionFootprint {
            major_radius: 80.0,
            minor_radius: 80.0,
            angle: 0.0,
            is_small: false,
            is_box: true,
        };
        pm.register_object_geometry(1, 0.0, 0.0, building);
        pm.register_object_geometry(2, 80.0, 0.0, HostPartitionFootprint::small_circle(5.0));
        // Centers are two 40wu cells apart — 9-cell from the tank center misses
        // a selection-radius stamp of the building, but COI cells overlap.
        let n = pm.neighbor_object_ids_of(2);
        assert!(
            n.contains(&1),
            "hull-sharing pair must be a collide candidate"
        );
        let near = pm.ids_in_radius(80.0, 0.0, 15.0);
        assert!(
            near.contains(&1),
            "iterate must see a structure whose hull is in range"
        );
    }

    #[test]
    fn reveal_map_for_player_is_not_permanent() {
        let mut pm = PartitionManager::new();
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        pm.reveal_map_for_player(&mut shroud, 0);
        assert!(
            !pm.has_revealed_map(0),
            "crate/script reveal must not latch permanent lookers"
        );
        pm.reveal_map_for_player_permanently(&mut shroud, 1);
        assert!(pm.has_revealed_map(1));
    }
    #[test]
    fn cpp_fastest_iterator_preserves_cell_prepend_and_reinsert_order() {
        let mut partition = PartitionManager::new();
        partition.register_object_at(90, 10., 10.);
        partition.register_object_at(2, 10., 10.);
        partition.register_object_at(70, 10., 10.);
        assert_eq!(
            partition.ids_in_radius_iterator_order(10., 10., 0., |_| true),
            vec![90, 2, 70]
        );
        // updateCellsTouched removes every COI and then prepends new coverage,
        // including when the actor remains in the same cell.
        partition.register_object_at(2, 11., 11.);
        assert_eq!(
            partition.ids_in_radius_iterator_order(10., 10., 0., |_| true),
            vec![90, 70, 2]
        );
        assert_eq!(partition.ids_in_radius(10., 10., 0.), vec![2, 70, 90]);
    }

    #[test]
    fn local_radius_queries_match_the_full_occupied_cell_scan() {
        for (origin, size, bounded) in [([0., 0.], 40., false), ([100.25, -60.5], 45.6, true)] {
            let mut partition = PartitionManager::new();
            if bounded {
                let mut shroud = generals_sim::shroud::ShroudManager::new();
                shroud
                    .init_shroud_grid_at_origin_with_cell_size(origin, size * 28., size * 28., size)
                    .unwrap();
                partition.configure_grid_from_shroud(&shroud);
            }
            let location = |x: f32, z: f32| (origin[0] + size * x, origin[1] + size * z);
            for row in 0..24 {
                for column in 0..24 {
                    let (x, z) = location(column as f32 + 0.25, row as f32 + 0.25);
                    partition.register_object_at(1 + row * 24 + column, x, z);
                }
            }
            let (x, z) = location(8.25, 8.25);
            partition.register_object_footprint(800, x, z, size * 1.4);
            partition.register_object_at(801, x, z);
            assert!(
                partition
                    .radius_cell_query(x, z, 0.)
                    .local_lookup_bounds(partition.cell_count())
                    .is_some()
            );

            for (cx, cz) in [(8.25, 8.25), (0.25, 0.25), (-0.75, 1.25), (28.25, 28.25)] {
                let (x, z) = location(cx, cz);
                for radius in [
                    0.,
                    size / 7.,
                    size,
                    size * 2.,
                    size * 20.,
                    1_000_000.,
                    -0.25,
                    f32::NAN,
                ] {
                    let query = partition.radius_cell_query(x, z, radius);
                    let query_sorted = partition.radius_cell_query(x, z, radius.max(0.0));
                    let mut ids: Vec<u32> = Vec::new();
                    partition.for_each_occupied_cell(|cell, occupants| {
                        if query_sorted.accepts([cell.0, cell.1]) {
                            ids.extend(occupants.iter().map(|occupant| occupant.id));
                        }
                    });
                    ids.sort_unstable();
                    ids.dedup();
                    assert_eq!(partition.ids_in_radius(x, z, radius), ids);

                    let mut buckets: Vec<((i32, i64, i64), Vec<u32>)> = Vec::new();
                    partition.for_each_occupied_cell(|(x, z), occupants| {
                        if let Some(key) = query.traversal_key([x, z]) {
                            buckets.push((key, occupants.iter().map(|occupant| occupant.id).collect()));
                        }
                    });
                    buckets.sort_unstable_by_key(|(key, _)| *key);
                    let mut seen = HashSet::new();
                    let mut encounters = Vec::new();
                    for ((ring, _, _), occupants) in buckets {
                        encounters.extend(
                            occupants
                                .iter()
                                .rev()
                                .copied()
                                .filter(|&id| seen.insert(id))
                                .map(|id| (ring, id)),
                        );
                    }
                    let mut visited = Vec::new();
                    partition.visit_radius_coi_order(x, z, radius, |id| visited.push(id));
                    assert_eq!(
                        visited,
                        encounters.iter().map(|&(_, id)| id).collect::<Vec<_>>()
                    );
                    assert_eq!(
                        partition.ids_in_radius_iterator_order(x, z, radius, |id| id % 3 != 0),
                        visited
                            .iter()
                            .rev()
                            .copied()
                            .filter(|id| id % 3 != 0)
                            .collect::<Vec<_>>(),
                    );

                    let distance = |id: u32| (id % 5 != 0).then_some((id % 3) as f32);
                    let mut expected_probes = Vec::new();
                    let mut best = radius * radius;
                    let mut chosen = None;
                    let mut found_bucket = None;
                    for (ring, id) in encounters {
                        if found_bucket.is_some_and(|found| ring > found) {
                            break;
                        }
                        expected_probes.push(id);
                        if let Some(d) = distance(id).filter(|&d| d < best) {
                            best = d;
                            chosen = Some(id);
                            found_bucket = Some(ring);
                        }
                    }
                    let mut probes = Vec::new();
                    let closest = partition.closest_in_radius(x, z, radius, |id| {
                        probes.push(id);
                        distance(id)
                    });
                    assert_eq!(probes, expected_probes);
                    assert_eq!(closest, chosen);
                }
            }
        }
    }

    #[test]
    fn cpp_fastest_iterator_reverses_bucket_then_y_x_and_filters_once() {
        let mut partition = PartitionManager::new();
        partition.register_object_at(8, -30., -30.);
        partition.register_object_at(7, 10., 10.);
        partition.register_object_at(6, 50., 50.);
        // All adjacent cells belong to radius bucket zero. Source offsets
        // visit y then x; SimpleObjectIterator prepend reverses accepted rows.
        assert_eq!(
            partition.ids_in_radius_iterator_order(10., 10., 0., |_| true),
            vec![6, 7, 8]
        );
        partition.register_object_footprint(4, 10., 10., 50.);
        let mut calls = std::collections::HashMap::new();
        let accepted = partition.ids_in_radius_iterator_order(10., 10., 80., |id| {
            *calls.entry(id).or_insert(0) += 1;
            id != 4
        });
        assert_eq!(calls[&4], 1);
        assert!(!accepted.contains(&4));
        assert_eq!(accepted, vec![6, 7, 8]);
    }

    /// Exact minimum XZ distance between a segment and an axis-aligned cell
    /// rectangle; zero when they overlap. Test reference oracle only.
    fn xz_segment_cell_distance(ax: f32, az: f32, bx: f32, bz: f32, cell: [f32; 4]) -> f32 {
        // Sample the exact segment-to-aabb distance by clamping segment
        // points: exact for convex shapes — compute min over segment of the
        // point-to-rect distance using the slab parametric form.
        let mut best = f32::INFINITY;
        // The closest pair between a segment and a convex rect lies either
        // with the segment endpoint closest to the rect or at a rect corner
        // projected onto the segment. Checking endpoints-in-rect, rect
        // corners-on-segment, and edge-edge crossings covers convex-convex
        // exactly; a cheap dense sampling is exact enough as a test oracle
        // because implementation padding exceeds one full cell everywhere.
        let point_rect = |px: f32, pz: f32| {
            let dx = (cell[0] - px).max(0.0).max(px - cell[2]);
            let dz = (cell[1] - pz).max(0.0).max(pz - cell[3]);
            (dx * dx + dz * dz).sqrt()
        };
        best = best.min(point_rect(ax, az)).min(point_rect(bx, bz));
        let seg_point = |t: f32| (ax + (bx - ax) * t, az + (bz - az) * t);
        for &(cx, cz) in &[(cell[0], cell[1]), (cell[2], cell[1]), (cell[0], cell[3]), (cell[2], cell[3])] {
            let dx = bx - ax;
            let dz = bz - az;
            let len2 = dx * dx + dz * dz;
            let t = if len2 > 0.0 {
                (((cx - ax) * dx + (cz - az) * dz) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (px, pz) = seg_point(t);
            let d = ((px - cx) * (px - cx) + (pz - cz) * (pz - cz)).sqrt();
            best = best.min(d);
        }
        // Edge-edge intersections mean zero distance.
        let crosses = |x1: f32, z1: f32, x2: f32, z2: f32, x3: f32, z3: f32, x4: f32, z4: f32| {
            let d = (x2 - x1) * (z4 - z3) - (z2 - z1) * (x4 - x3);
            if d.abs() < 1e-12 {
                return false;
            }
            let t = ((x3 - x1) * (z4 - z3) - (z3 - z1) * (x4 - x3)) / d;
            let u = ((x3 - x1) * (z2 - z1) - (z3 - z1) * (x2 - x1)) / d;
            (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
        };
        let edges = [
            (cell[0], cell[1], cell[2], cell[1]),
            (cell[2], cell[1], cell[2], cell[3]),
            (cell[2], cell[3], cell[0], cell[3]),
            (cell[0], cell[3], cell[0], cell[1]),
        ];
        for &(x3, z3, x4, z4) in &edges {
            if crosses(ax, az, bx, bz, x3, z3, x4, z4) {
                return 0.0;
            }
        }
        // Segment fully inside rect (both endpoints) → zero.
        let inside = |px: f32, pz: f32| {
            px >= cell[0] && px <= cell[2] && pz >= cell[1] && pz <= cell[3]
        };
        if inside(ax, az) || inside(bx, bz) {
            return 0.0;
        }
        best
    }

    #[test]
    fn swept_segment_candidates_cover_capsule_cells_with_linear_cost() {
        let origin = [0.0f32, 0.0f32];
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        shroud
            .init_shroud_grid_at_origin_with_cell_size(origin, 80.0, 80.0, 10.0)
            .unwrap();
        let mut pm = PartitionManager::new();
        pm.configure_grid_from_shroud(&shroud);
        // Deterministic pseudo-random population of circles and boxes.
        let mut state = 0x12345678u32;
        let mut rng = move || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / 16777216.0
        };
        for id in 1..=120u32 {
            let x = rng() * 780.0 + 10.0;
            let z = rng() * 780.0 + 10.0;
            let fp = if id % 3 == 0 {
                HostPartitionFootprint {
                    major_radius: 6.0 + rng() * 10.0,
                    minor_radius: 2.0 + rng() * 4.0,
                    angle: rng() * 3.0,
                    is_small: false,
                    is_box: true,
                }
            } else {
                HostPartitionFootprint {
                    major_radius: 3.0 + rng() * 5.0,
                    minor_radius: 3.0,
                    angle: 0.0,
                    is_small: false,
                    is_box: false,
                }
            };
            pm.register_object_geometry(id, x, z, fp);
        }
        let cell_size = 10.0f32;
        // 500+ deterministic segments across angles, lengths, and coordinates.
        let mut checked = 0usize;
        let mut long_diag_savings = Vec::new();
        for case in 0..540usize {
            let t = case as f32;
            let fx = (t * 37.0) % 700.0 + 40.0;
            let fz = (t * 53.0) % 700.0 + 40.0;
            let angle = (t * 0.71) % 6.28;
            let length = 30.0 + (t * 17.0) % 350.0;
            let mut tx = fx + angle.p_cos() * length;
            let mut tz = fz + angle.p_sin() * length;
            if case % 5 == 4 {
                // negative / out-of-grid endpoints
                tx -= 850.0;
            }
            if case % 7 == 6 {
                tz -= 880.0;
            }
            let from = glam::Vec3::new(fx, 0.0, fz);
            let to = glam::Vec3::new(tx, 0.0, tz);
            let radius = 8.0 + (t * 3.0) % 24.0;
            let mut visited = std::collections::HashSet::new();
            let mut visited_cells = std::collections::HashSet::new();
            pm.visit_swept_segment_candidates(from, to, radius, |row| {
                visited.insert(row.id);
            });
            pm.for_each_swept_segment_cell(from, to, radius, |cx, cz| {
                visited_cells.insert((cx, cz));
            });
            // Reference: every object in any cell overlapping the capsule,
            // computed with the exact segment-cell oracle.
            let mut reference = std::collections::HashSet::new();
            let minx = fx.min(tx) - radius - cell_size;
            let maxx = fx.max(tx) + radius + cell_size;
            let minz = fz.min(tz) - radius - cell_size;
            let maxz = fz.max(tz) + radius + cell_size;
            let (ccx0, ccz0) = pm.receiving_cell_coords(minx, minz);
            let (ccx1, ccz1) = pm.receiving_cell_coords(maxx, maxz);
            for cz in ccz0..=ccz1 {
                for cx in ccx0..=ccx1 {
                    let rect = [
                        origin[0] + cx as f32 * cell_size,
                        origin[1] + cz as f32 * cell_size,
                        origin[0] + (cx + 1) as f32 * cell_size,
                        origin[1] + (cz + 1) as f32 * cell_size,
                    ];
                    if xz_segment_cell_distance(fx, fz, tx, tz, rect) <= radius {
                        if let Some(occupants) = pm.cell_slice(cx, cz) {
                            for occupant in occupants {
                                reference.insert(occupant.id);
                            }
                        }
                    }
                }
            }
            let missing: Vec<u32> = reference.difference(&visited).copied().collect();
            assert!(
                missing.is_empty(),
                "case {case}: capsule objects missed by traversal: {missing:?}"
            );
            checked += 1;
            // Cost check on long diagonal sweeps: traversal must visit
            // strictly fewer cells than the axis-aligned box walk.
            if length > 200.0 && (angle.p_cos().abs() - angle.p_sin().abs()).abs() < 0.3 {
                let lo = glam::Vec3::new(fx.min(tx) - radius, 0.0, fz.min(tz) - radius);
                let hi = glam::Vec3::new(fx.max(tx) + radius, 0.0, fz.max(tz) + radius);
                let (bx0, bz0) = pm.receiving_cell_coords(lo.x, lo.z);
                let (bx1, bz1) = pm.receiving_cell_coords(hi.x, hi.z);
                let box_area = (bx1 - bx0 + 1) as i64 * (bz1 - bz0 + 1) as i64;
                long_diag_savings.push((box_area, visited_cells.len() as i64));
            }
        }
        assert!(checked >= 500);
        assert!(!long_diag_savings.is_empty());
        for (box_area, capsule_cells) in long_diag_savings {
            assert!(
                capsule_cells < box_area,
                "long diagonal capsule {capsule_cells} not below box {box_area}"
            );
        }
    }

    #[test]
    fn dense_and_overflow_cells_stay_consistent_across_moves_and_removals() {
        let origin = [0.0f32, 0.0f32];
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        shroud
            .init_shroud_grid_at_origin_with_cell_size(origin, 100.0, 100.0, 10.0)
            .unwrap();
        let mut pm = PartitionManager::new();
        pm.configure_grid_from_shroud(&shroud);
        let fp = HostPartitionFootprint::small_circle(2.0);
        // In-grid registrations land in dense storage; footprint fill clips
        // out-of-grid coverage away entirely, exactly like the sparse map.
        pm.register_object_geometry(1, 50.0, 50.0, fp);
        pm.register_object_geometry(2, 55.0, 55.0, fp);
        pm.register_object_geometry(3, -41.3, -42.7, fp);
        let count = pm.occupied_cell_count();
        assert_eq!(count, pm.cell_count());
        let rows = pm.captured_cell_id_rows();
        assert_eq!(rows.len(), count);
        assert!(
            pm.overflow_cells.is_empty(),
            "grid-clipped coverage never reaches overflow: {:?}",
            pm.overflow_cells.keys().collect::<Vec<_>>()
        );
        assert!(pm.object_cells[&3].cells.is_empty(), "off-map object keeps no COI cells");
        // COI neighbor order identical for dense membership: newest first.
        let order = pm.neighbor_ids_in_coi_order(1);
        assert_eq!(order.first(), Some(&2));
        // Moves inside the grid stay dense and counts remain exact.
        pm.register_object_geometry(2, 95.0, 95.0, fp);
        assert!(pm.cell_slice(9, 9).is_some());
        let before = pm.occupied_cell_count();
        pm.unregister_object(2);
        assert_eq!(pm.occupied_cell_count(), before - 1);
        // Radius query reads dense membership.
        let wide = pm.ids_in_radius(50.0, 50.0, 30.0);
        assert!(wide.contains(&1));
        // Pre-map registrations use overflow exclusively; installing the grid
        // clears them through configure, so the modes never mix.
        let mut premap = PartitionManager::new();
        premap.register_object_geometry(9, -41.3, -42.7, fp);
        premap.register_object_geometry(10, 13.0, 17.0, fp);
        assert!(!premap.overflow_cells.is_empty());
        assert!(premap.dense_cells.is_empty());
        assert_eq!(premap.occupied_cell_count(), premap.overflow_cells.len());
        let rows = premap.captured_cell_id_rows();
        assert_eq!(rows.len(), premap.overflow_cells.len());
        // Re-bucketing a capture restores identical membership rows.
        let mut restored = PartitionManager::new();
        restored.rebucket_captured_cells(rows.clone());
        assert_eq!(restored.captured_cell_id_rows(), rows);
    }

    #[test]
    fn same_cell_reregistration_refreshes_occupant_pose() {
        let origin = [0.0f32, 0.0f32];
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        shroud
            .init_shroud_grid_at_origin_with_cell_size(origin, 100.0, 100.0, 10.0)
            .unwrap();
        let mut pm = PartitionManager::new();
        pm.configure_grid_from_shroud(&shroud);
        let fp = HostPartitionFootprint::small_circle(1.0);
        // Both units live in cell (0, 0); 3.0 apart with combined radius
        // 2.0 means the exact contact check fails: not touching.
        pm.register_object_geometry(1, 5.0, 5.0, fp);
        pm.register_object_geometry(2, 8.0, 5.0, fp);
        // Move unit 1 inside the SAME cell right next to unit 2. Coverage is
        // unchanged, so this exercises the rotation branch that previously
        // kept the entry-point pose.
        pm.register_object_geometry(1, 6.5, 5.0, fp);
        let occupants = pm.cell_slice(0, 0).expect("dense cell");
        let moved = occupants.iter().find(|o| o.id == 1).expect("unit 1 occupant");
        assert_eq!(moved.x, 6.5, "occupant x must refresh on same-cell moves");
        assert_eq!(moved.z, 5.0, "occupant z must refresh on same-cell moves");
        assert_eq!(moved.contact_radius, 1.0);
        // The shock broadphase pre-rejection circle test must pass for this
        // real contact (distance 1.5 < reach 1.0 + 1.0 + 0.01 + 0.02); with
        // the stale entry pose at x = 5.0 it would have falsely rejected.
        let other = occupants.iter().find(|o| o.id == 2).expect("unit 2 occupant");
        assert!(pm.may_reach_occupant(glam::Vec3::new(6.5, 0., 5.), 1., other));
    }

    #[test]
    fn packed_sweep_is_identical_to_scalar_including_dirty_rows_and_tails() {
        let mut pm = PartitionManager::new();
        let rows: Vec<_> = (0..33).map(|id| CellOccupant::of(
            id, ((id * 773) % 17) as f32, ((id * 29) % 11) as f32,
            HostPartitionFootprint::small_circle((id % 5) as f32),
        )).collect();
        for dirty in [false, true] {
            if dirty {
                for id in (0..33).step_by(3) { pm.pending_cell_updates.insert(id); }
            }
            for count in 0..=rows.len() {
                for radius in [0., 0.97, 3., 8., f32::INFINITY, f32::NAN] {
                    let center = glam::Vec3::new(4., 1., 3.);
                    let expected = pm.reachable_rows(&rows[..count], center, radius).map(|r| r.id);
                    let mut actual = Vec::new();
                    pm.visit_reachable::<false>(&rows[..count], center, radius, &mut |r| actual.push(r.id));
                    assert!(expected.eq(actual.iter().copied()));
                    let mut reverse = Vec::new();
                    pm.visit_reachable::<true>(&rows[..count], center, radius, &mut |r| reverse.push(r.id));
                    assert!(actual.into_iter().rev().eq(reverse));
                }
            }
        }
    }

    #[test]
    fn reachable_cell_rows_preserve_sweep_and_contact_order() {
        let mut pm = PartitionManager::new();
        let birth = std::sync::Arc::new(());
        pm.attach_receiving_identity_for_test(7, &birth);
        pm.pending_cell_updates.insert(7);
        let rows = [4, 5, 6, 7, 8].map(|id| CellOccupant::of(
            id, if id % 2 == 0 { 0. } else { 20. }, 0., HostPartitionFootprint::small_circle(1.),
        ));
        let ids = || pm.reachable_rows(&rows, glam::Vec3::ZERO, 0.5).map(|r| r.id);
        assert!(ids().eq([4, 6, 7, 8]));
        assert!(ids().rev().eq([8, 7, 6, 4]));
    }

    #[test]
    fn stale_or_near_contact_always_reaches_the_exact_test() {
        let mut pm = PartitionManager::new();
        let birth = std::sync::Arc::new(());
        let row = CellOccupant::of(7, 10., 0., HostPartitionFootprint::small_circle(1.));
        assert!(!pm.may_reach_occupant(glam::Vec3::ZERO, 1., &row));
        assert!(pm.may_reach_occupant(glam::Vec3::new(7.976, 0., 0.), 1., &row));
        pm.attach_receiving_identity_for_test(7, &birth);
        assert!(pm.may_reach_occupant(glam::Vec3::ZERO, 1., &row));
    }

    #[test]
    fn pending_cell_update_flag_tracks_dirty_queue_lifecycle() {
        let mut pm = PartitionManager::new();
        let birth = std::sync::Arc::new(());
        // attach via the internal identity path used by dirty tests
        pm.attach_receiving_identity_for_test(7, &birth);
        assert!(pm.is_pending_cell_update(7), "attach dirties with cells=true");
        let dirty = pm.take_next_receiving_dirty().expect("queued");
        assert_eq!(dirty.object_id, 7);
        assert!(!pm.is_pending_cell_update(7), "pop clears the pending flag");
        pm.mark_receiving_object_dirty(7, &birth, false);
        assert!(!pm.is_pending_cell_update(7), "collision-only dirty is exact");
        pm.mark_receiving_object_dirty(7, &birth, true);
        assert!(pm.is_pending_cell_update(7), "upgrade arms the pending flag");
        pm.mark_receiving_object_dirty(7, &birth, false);
        assert!(pm.is_pending_cell_update(7), "flag is not disarmed by later collision-only dirties");
        assert!(pm.unregister_object(7));
        assert!(!pm.is_pending_cell_update(7), "detach clears the pending flag");
    }
}
