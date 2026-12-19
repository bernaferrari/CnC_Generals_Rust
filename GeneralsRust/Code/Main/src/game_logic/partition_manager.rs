use super::partition_coi::{HostPartitionFootprint, cells_touched_for_footprint};

#[path = "partition_radius_query.rs"]
mod radius_query;

use game_engine::common::fast_hash::{FxHashMap, FxHashSet};
use std::collections::{HashMap, HashSet};
mod partition_contacts;
mod partition_containment;
mod partition_continuation;
mod partition_dirty;
mod partition_ghosts;
mod partition_scalars;
pub(in crate::game_logic) use partition_contacts::PartitionContact;
pub(crate) use partition_continuation::PartitionContinuation;
use partition_dirty::{PartitionObject, PartitionWork};

/// C++ PartitionManager PartitionCellSize residual (world units).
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
    /// Cell key (cx, cz) → object ids currently registered for collide residual.
    cells: FxHashMap<(i32, i32), Vec<u32>>,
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
            cells: FxHashMap::default(),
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

    fn footprint_cells(&self, x: f32, z: f32, fp: HostPartitionFootprint) -> Vec<(i32, i32)> {
        match self.grid {
            Some(grid) => super::partition_coi::cells_touched_for_footprint_on_grid(grid.origin,grid.dimensions,grid.cell_size,x,z,fp)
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
            Some(self.footprint_cells(x, z, fp))
        };
        // Re-stamping appends the actor to each cell. Preserve that order
        // without deleting and rebuilding identical coverage or its index.
        if let Some(module) = self.object_cells.get_mut(&id)
            && keys.as_ref().is_none_or(|cells| module.cells == *cells)
        {
            for key in &module.cells {
                let list = self.cells.get_mut(key).expect("registered partition cell");
                if list.last() != Some(&id)
                    && let Some(at) = list.iter().position(|&actor| actor == id)
                {
                    list[at..].rotate_left(1);
                }
            }
            module.footprint_stamp = Some(stamp);
            return;
        }
        let keys = keys.expect("changed coverage requires new cells");
        // Replace the bounds in place once the new footprint is known.
        if let Some(module) = self.object_cells.get_mut(&id) {
            let old = std::mem::take(&mut module.cells);
            self.remove_live_cell_membership(id, &old);
        }
        for key in &keys {
            self.cells.entry(*key).or_default().push(id);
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
        let retained = self.release_object_ghost(id, module);
        self.detach_dirty_partition(id, retained);
        true
    }

    fn remove_live_cell_membership(&mut self, id: u32, cells: &[(i32, i32)]) {
        for key in cells {
            if let Some(list) = self.cells.get_mut(key) {
                list.retain(|&i| i != id);
                if list.is_empty() {
                    self.cells.remove(key);
                }
            }
        }
    }

    /// Candidate neighbor object ids for collide (center cell + 8 neighbors).
    /// Point queries stay 9-cell; object collide must use [`Self::neighbor_object_ids_of`].
    pub fn neighbor_object_ids(&self, x: f32, z: f32) -> Vec<u32> {
        let (cx, cz) = self.receiving_cell_coords(x, z);
        let mut out = Vec::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(list) = self.cells.get(&(cx + dx, cz + dz)) {
                    out.extend(list.iter().copied());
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
            if let Some(list) = self.cells.get(key) {
                out.extend(list.iter().copied());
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
                out.extend(objects.iter().copied());
            }
        });
        out.sort_unstable();
        out.dedup();
        out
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
        mut visit: impl FnMut([i32; 2], &'a [u32]),
    ) {
        if let Some(([min_x, min_z], [max_x, max_z])) = query.local_lookup_bounds(self.cells.len())
        {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    if let Some(objects) = self.cells.get(&(x, z)) {
                        visit([x, z], objects);
                    }
                }
            }
        } else {
            for (&(x, z), objects) in &self.cells {
                visit([x, z], objects);
            }
        }
    }

    fn occupied_cells_in_radius_order(
        &self,
        query: &radius_query::RadiusCellQuery,
    ) -> Vec<((i32, i64, i64), &[u32])> {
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
        let cell_limit = if DISTINCT { self.cells.len() / 4 } else { self.cells.len() };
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
                    let Some(cell) = self.cells.get(&(x, z)) else { continue };
                    if spill.is_empty() && used + cell.len() <= local.len() {
                        local[used..used + cell.len()].copy_from_slice(cell);
                        used += cell.len();
                    } else {
                        if spill.is_empty() {
                            spill.reserve(used + cell.len());
                            spill.extend_from_slice(&local[..used]);
                        }
                        spill.extend_from_slice(cell);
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
                if let Some(occupants) = self.cells.get(&(cx, cz)) {
                    for &id in occupants {
                        visit(id);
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
            for id in occupants.iter().rev().copied() {
                if seen.insert(id) {
                    visit(id);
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
            for id in occupants.iter().rev().copied() {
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
        self.cells.len()
    }

    /// Drop collide registration without clearing FOW reveal residual.
    pub fn clear_registered_objects(&mut self) {
        self.cells.clear();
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
            assert_eq!(partition.cells[key].as_slice(), &[8, 7]);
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
                for (&(x, z), ids) in &pm.cells {
                    if (x0..=x1).contains(&x) && (z0..=z1).contains(&z) {
                        expected.extend_from_slice(ids);
                    }
                }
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
                    let mut ids: Vec<_> = partition
                        .cells
                        .iter()
                        .filter(|(cell, _)| query_sorted.accepts([cell.0, cell.1]))
                        .flat_map(|(_, occupants)| occupants.iter().copied())
                        .collect();
                    ids.sort_unstable();
                    ids.dedup();
                    assert_eq!(partition.ids_in_radius(x, z, radius), ids);

                    let mut buckets: Vec<_> = partition
                        .cells
                        .iter()
                        .filter_map(|(&(x, z), occupants)| {
                            Some((query.traversal_key([x, z])?, occupants))
                        })
                        .collect();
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
}
