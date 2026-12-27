use super::movement_footprint::MovementFootprint;
use super::*;

/// Direct-mapped per-search cache for `MovementFootprint::cost_ally_block_and_invalid`.
/// Packs `(x: i16, y: i16, layer: u8, cost_step: u8, ally: bool, invalid: bool)` into
/// one `u64` (bit 63 = occupied sentinel; 0 = empty), fitting 256 slots in 2 KiB
/// (down from 3 KiB for 128 unpacked `Option` tuples) with zero heap allocation.
struct FootprintSampleCache {
    slots: [std::cell::Cell<u64>; 256],
}

impl FootprintSampleCache {
    const SENTINEL: u64 = 1u64 << 63;
    const KEY_MASK: u64 = Self::SENTINEL | ((1u64 << 36) - 1);

    #[inline]
    fn new() -> Self {
        Self {
            slots: [const { std::cell::Cell::new(0) }; 256],
        }
    }

    #[inline]
    fn sample(
        &self,
        footprint: Option<&MovementFootprint>,
        grid: &PathfindingGrid,
        c: GridCoord,
        layer: PathfindLayerEnum,
    ) -> Option<(i32, bool, bool)> {
        let fp = footprint?;
        let layer_bits = layer as u8;
        if (c.x as i16 as i32) != c.x || (c.y as i16 as i32) != c.y || layer_bits >= 16 {
            return Some(fp.cost_ally_block_and_invalid(grid, GridPos::new(c.x, c.y), layer));
        }
        let key = Self::SENTINEL
            | u64::from(c.x as u16)
            | (u64::from(c.y as u16) << 16)
            | (u64::from(layer_bits) << 32);
        let slot_idx = ((c.x as usize).wrapping_mul(73_856_093)
            ^ (c.y as usize).wrapping_mul(19_349_663)
            ^ (layer_bits as usize).wrapping_mul(83_492_791))
            & 255;
        let slot = &self.slots[slot_idx];
        let packed = slot.get();
        if (packed & Self::KEY_MASK) == key {
            let cost_step = ((packed >> 36) & 0b11) as i32;
            let ally = (packed & (1u64 << 38)) != 0;
            let invalid = (packed & (1u64 << 39)) != 0;
            return Some((cost_step * (3 * COST_DIAGONAL as i32), ally, invalid));
        }
        let value = fp.cost_ally_block_and_invalid(grid, GridPos::new(c.x, c.y), layer);
        let cost_step = match value.0 {
            0 => 0u64,
            c if c == 3 * COST_DIAGONAL as i32 => 1,
            c if c == 6 * COST_DIAGONAL as i32 => 2,
            _ => return Some(value),
        };
        let encoded =
            key | (cost_step << 36) | (u64::from(value.1) << 38) | (u64::from(value.2) << 39);
        slot.set(encoded);
        Some(value)
    }
}

impl PathfindingSystem {
    pub fn new(world_width: f32, world_height: f32) -> Self {
        Self::new_with_origin(Vec3::ZERO, world_width, world_height)
    }

    pub fn new_with_origin(origin: Vec3, world_width: f32, world_height: f32) -> Self {
        const GRID_SIZE: f32 = 10.0; // 10 units per grid cell

        Self {
            ai_definitions: std::sync::Arc::new(game_engine::common::ini::AIData::default()),
            grid: PathfindingGrid::new_with_origin(origin, world_width, world_height, GRID_SIZE),
            map_ready: false,
            crate_astar: None,
            closest_path_scratch: Default::default(),
            attack_path_scratch: Default::default(),
            bridge_jumps_cache: std::cell::RefCell::new(None),
            path_schedule: Default::default(),
            crowd: Default::default(),
            seeker_player: None,
            seeker_is_infantry: false,
            seeker_wings: false,
            seeker_id: None,
            seeker_team: None,
            seeker_crusher_level: 0,
            seeker_path_diameter: 1,
            seeker_center_in_cell: true,
            ignore_obstacle_id: None,
            adjust_goal: true,
            seeker_is_human: false,
            seeker_is_dozer: false,
            seeker_downhill_only: false,
            seeker_can_path_through_units: false,
        }
    }

    pub(super) fn apply_seeker_human_flag(&mut self, objects: HostObjectRead<'_>) {
        self.seeker_is_human = self
            .seeker_player
            .and_then(|player| objects.controller_is_human(player))
            .unwrap_or(true);
        self.grid.set_query_is_human(self.seeker_is_human);
    }

    /// C++ `findPath(obj, ...)` — seeker flags come from the mover, not nearest-to-start.
    pub(super) fn bind_seeker_from_mover(
        &mut self,
        objects: HostObjectRead<'_>,
        mover: Option<ObjectId>,
    ) {
        if let Some(o) = mover
            .and_then(|id| objects.lookup(&id))
            .filter(|o| o.is_alive())
        {
            self.seeker_player = o.owner_player_id.or(Some(o.team as u32));
            self.seeker_is_infantry = o.is_kind_of(KindOf::Infantry);
            self.seeker_wings = matches!(o.loco_appearance, LocomotorAppearance::Wings);
            self.seeker_id = Some(o.id);
            self.seeker_team = Some(o.team);
            self.seeker_crusher_level = o.crusher_level;
            self.seeker_is_dozer = o.is_kind_of(KindOf::Dozer);
            self.seeker_downhill_only = o.downhill_only;
            self.seeker_can_path_through_units = o.can_path_through_units;
            // C++ checkForMovement reads this from the receiving AI, while
            // Pathfinder::m_ignoreObstacleID independently controls terrain.
            self.grid.query_ignore_unit_id = o.ignored_obstacle_id.map_or(0, |id| id.0);
            let radius = o.geometry_info().bounding_circle_radius();
            self.seeker_path_diameter = PathfindingGrid::path_diameter_for_unit(
                radius,
                self.grid.grid_size(),
                o.is_kind_of(KindOf::Vehicle),
            );
            self.seeker_center_in_cell =
                PathfindingGrid::radius_and_center(radius, self.grid.grid_size()).1;
        } else {
            self.seeker_player = None;
            self.seeker_is_infantry = false;
            self.seeker_wings = false;
            self.seeker_id = None;
            self.seeker_team = None;
            self.seeker_crusher_level = 0;
            self.seeker_path_diameter = 1;
            self.seeker_center_in_cell = true;
            self.seeker_is_dozer = false;
            self.seeker_downhill_only = false;
            self.seeker_can_path_through_units = false;
            self.grid.query_ignore_unit_id = 0;
        }
        // This search's occupancy checks observe each occupant as this seeker does.
        self.grid.bind_query_occupants(objects, self.seeker_id);
    }

    /// C++ getRelationship == ALLIES bits for occupancy crush-through.
    #[cfg(test)]
    pub(crate) fn players_are_pathfind_allies(&self, a: u32, b: u32) -> bool {
        self.grid.ally_mask_for(a) & (1u16 << b.min(15)) != 0
    }

    pub fn set_player_ally_masks(&mut self, masks: [u16; 16]) {
        self.grid.set_player_ally_masks(masks);
    }

    /// C++ `Pathfinder::adjustToLandingDestination`. Off-map unit+dest is scripted OK.
    pub fn adjust_to_landing_destination(
        &self,
        from: Vec3,
        dest: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        self.adjust_to_landing_destination_radius(from, dest, 0.0, ground_source)
    }

    pub fn adjust_to_landing_destination_radius(
        &self,
        from: Vec3,
        dest: Vec3,
        unit_radius: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        if self.leftover_should_force_direct_path_for_off_map_start(from, dest, ground_source) {
            return dest;
        }
        let (cell, radius, centered) = self.landing_seed(dest, unit_radius);
        let layer = self.grid.layer_for_destination(dest, ground_source);
        let Some(adj) = self.grid.adjust_to_landing_destination_for(cell, 400, layer, radius, centered)
        else {
            return dest;
        };
        let (landing_layer, _) = self.grid.path_cell_on_layer(adj, layer);
        self.grid.adjust_coord_to_cell_on_layer(adj, centered, landing_layer, ground_source)
    }

    fn landing_seed(&self, dest: Vec3, unit_radius: f32) -> (GridPos, i32, bool) {
        let (radius, center_in_cell) =
            PathfindingGrid::radius_and_center(unit_radius, self.grid.grid_size());
        let mut adjust = dest;
        if !center_in_cell {
            let half = self.grid.grid_size() * 0.5;
            adjust.x += half;
            adjust.z += half;
        }
        let dest_cell = self.grid.world_to_grid(adjust);
        (dest_cell, radius, center_in_cell)
    }

    /// Check the surface under each snapped approach, including the vertical
    /// clearance of the aircraft already there. The seed may be on another layer.
    pub(crate) fn adjust_landing_where(
        &self,
        owner: ObjectId,
        from: Vec3,
        dest: Vec3,
        unit_radius: f32,
        ground: &PathfindingGround<'_>,
        accepts: impl Fn(Vec3) -> bool,
    ) -> Option<Vec3> {
        if self.leftover_should_force_direct_path_for_off_map_start(from, dest, ground) {
            return Some(dest);
        }
        let (seed, radius, centered) = self.landing_seed(dest, unit_radius);
        let terrain = match ground {
            PathfindingGround::Receiving(geometry) => Some(*geometry),
            _ => None,
        };
        let mut site = None;
        self.grid.landing_spiral(seed, 400, |cell| {
            if !self.grid.is_valid_pos(cell) { return false; }
            let point = self.grid.adjust_coord_to_cell_on_layer(
                cell, centered, PathfindLayerEnum::Ground, ground,
            );
            let support = self.grid.support_below(terrain, point.with_y(from.y), point.y, true);
            let layer = PathfindLayerEnum::from_u32(u32::from(support.layer));
            let point = point.with_y(support.height);
            if self.grid.check_for_landing(cell, layer, radius, centered, Some(owner)) && accepts(point) {
                site = Some(point);
                return true;
            }
            false
        });
        site
    }

    /// C++ `Weapon::computeApproachTarget` aircraft branch + leftover
    /// `Pathfinder::adjustTargetDestination` so two Comanches do not share a hover cell.
    pub fn adjust_target_destination(
        &self,
        seeker: u32,
        objects: HostObjectRead<'_>,
        dest: Vec3,
        target_pos: Vec3,
        unit_radius: f32,
        _surfaces: u32,
        _is_crusher: bool,
        source_radius: f32,
        target_radius: f32,
        attack_range: f32,
        min_range: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let in_range = |goal: Vec3| {
            crate::game_logic::weapon_bootstrap::is_goal_pos_within_attack_range(
                goal,
                target_pos,
                attack_range,
                min_range,
                source_radius,
                target_radius,
            )
        };
        // Query the driving session's event-owned pathfinder reservations.
        let claimed = self.grid.aircraft_goal_claims(objects, seeker);

        let mut out = dest;
        if self.grid.adjust_target_destination(
            &mut out, unit_radius, seeker, &claimed, ground_source, in_range,
        ) {
            return out;
        }
        dest
    }

    /// Resolve the aircraft's footprint. The landing search reads cell
    /// reservations without setting a route seeker (C++ checkDestination(NULL)).
    pub fn adjust_landing_destination_for(
        &self,
        seeker: u32,
        objects: HostObjectRead<'_>,
        from: Vec3,
        dest: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let unit_radius = objects
            .lookup(&ObjectId(seeker))
            .map(|o| o.geometry_info().bounding_circle_radius())
            .unwrap_or(0.0);
        self.adjust_to_landing_destination_radius(from, dest, unit_radius, ground_source)
    }

    pub fn clear_static_blocks(&mut self) {
        self.grid.clear_static_blocks();
        self.crate_astar = None;
        self.crowd.clear();
    }

    /// Mark the active host logic frame for scheduled zone recalculations.
    #[inline]
    pub fn note_logic_frame(&mut self, frame: u64) {
        self.path_schedule.note_logic_frame(frame);
    }

    /// C++ `PathfindZoneManager::markZonesDirty` (AIPathfind.cpp:2245-2256).
    pub(crate) fn mark_zones_dirty(&mut self) {
        self.path_schedule.mark_zones_dirty();
    }

    /// C++ processPathfindQueue head (AIPathfind.cpp:5881-5884): when
    /// `needToCalculateZones`, calculateZones and report that this frame's
    /// queue is skipped.
    pub(crate) fn calculate_zones_if_due(&mut self) -> bool {
        self.path_schedule.calculate_zones_if_due(|| self.grid.rebuild_path_zones())
    }

    /// C++ `AIUpdateInterface::ignoreObstacle` for the next `find_path_ex_*`.
    pub fn set_ignore_obstacle(&mut self, id: Option<ObjectId>) {
        self.ignore_obstacle_id = id;
        self.grid.query_ignore_unit_id = id.map_or(0, |id| id.0);
    }

    pub fn ignore_obstacle(&self) -> Option<ObjectId> {
        self.ignore_obstacle_id
    }

    /// C++ `setAdjustsDestination`. False skips the snap on a non-final hop.
    pub fn set_adjust_goal(&mut self, adjust: bool) {
        self.adjust_goal = adjust;
    }

    pub fn adjusts_goal(&self) -> bool {
        self.adjust_goal
    }

    /// Leftover `ignored_obstacle_cells`: footprint cells of `m_ignoreObstacleID`.
    pub(super) fn ignored_obstacle_cells(&self) -> Option<HashSet<GridCoord>> {
        let id = self.ignore_obstacle_id?.0;
        let cells: HashSet<_> = self
            .grid
            .obstacle_cells_owned(id)
            .map(|pos| GridCoord::new(pos.x, pos.y))
            .collect();
        if cells.is_empty() { None } else { Some(cells) }
    }

    /// C++ `processPathfindQueue` reset of `m_cumulativeCellsAllocated` + extent.
    pub fn begin_pathfind_queue_frame(&mut self) {
        self.path_schedule.begin_frame();
    }

    pub(crate) fn lead_armies(&mut self, modern: bool) {
        self.path_schedule.lead_armies(modern);
    }

    pub fn pathfind_budget_remaining(&self) -> bool {
        self.path_schedule.budget_remaining()
    }

    pub fn pop_pending_path(&mut self) -> Option<QueuedHostPath> {
        self.path_schedule.pop()
    }

    pub(super) fn note_cells_allocated(&mut self, n: usize) {
        self.path_schedule.charge(n);
    }

    #[cfg(test)]
    pub fn set_pathfind_cells_per_frame(&mut self, n: i32) {
        self.path_schedule.set_cell_budget(n);
    }

    #[cfg(test)]
    pub fn cumulative_cells_allocated(&self) -> i32 {
        self.path_schedule.cells_allocated()
    }

    pub(super) fn sync_crate_astar(&mut self) {
        let w = self.grid.width.max(0) as usize;
        let h = self.grid.height.max(0) as usize;
        if w == 0 || h == 0 {
            self.crate_astar = None;
            return;
        }
        let stamp = self.grid.terrain_gen;
        let dims_match = self
            .crate_astar
            .as_ref()
            .is_some_and(|c| c.finder.width() == w && c.finder.height() == h);
        if dims_match && self.crate_astar.as_ref().is_some_and(|c| c.stamp == stamp) {
            return;
        }
        if dims_match {
            let ground_only =
                self.grid.bridge_layers.is_empty() && self.grid.wall_cells.bounds().is_none();
            let mut crate_pf = self.crate_astar.take().expect("dims_match implies Some");
            let synced_in_place =
                ground_only && self.sync_ground_crate_astar_in_place(&mut crate_pf.finder, w, h);
            if !synced_in_place {
                crate_pf.finder.reset();
                self.stamp_fresh_crate_astar(&mut crate_pf.finder, w, h);
            }
            crate_pf.stamp = stamp;
            self.crate_astar = Some(crate_pf);
            return;
        }
        let mut finder = AStarPathfinder::new(w, h);
        self.stamp_fresh_crate_astar(&mut finder, w, h);
        self.crate_astar = Some(HostCrateAStar { finder, stamp });
    }

    fn sync_ground_crate_astar_in_place(
        &self,
        finder: &mut AStarPathfinder,
        w: usize,
        h: usize,
    ) -> bool {
        let ground_connect = &self.grid.ground_connect;
        let occ_obstacle_id = &self.grid.occ_obstacle_id;
        let fence_bits = &self.grid.fence_bits;
        let transparent_bits = &self.grid.transparent_bits;
        let pinched_bits = &self.grid.pinched_bits;
        for y in 0..h {
            let row = y * w;
            let yi = y as i32;
            for x in 0..w {
                let idx = row + x;
                let coord = GridCoord::new(x as i32, yi);
                let connect = ground_connect[idx];
                let old_connect = finder.get_cell_connect_layer(coord);
                if connect == 0 && old_connect.is_some_and(PathfindLayerEnum::is_elevated) {
                    // Elevated cells were cleared directly on `self.grid`; reset cleanly.
                    return false;
                }
                let ty = self.grid.cell_type_at_index(idx);
                let old_ty = finder.get_cell_type(coord);
                if ty == PathfindCellType::Obstacle {
                    let raw_owner = occ_obstacle_id[idx];
                    let owner = if raw_owner == 0 { 1 } else { raw_owner };
                    let is_fence = PathfindingGrid::bit_test(fence_bits, idx);
                    let is_transparent = PathfindingGrid::bit_test(transparent_bits, idx);
                    if old_ty != Some(PathfindCellType::Obstacle)
                        || finder.get_cell_obstacle_id(coord) != Some(owner)
                        || finder.is_obstacle_fence(coord) != is_fence
                        || finder.is_obstacle_transparent(coord) != is_transparent
                    {
                        finder.set_cell_obstacle_id(coord, owner, is_fence, is_transparent);
                    }
                } else if old_ty == Some(PathfindCellType::Obstacle) {
                    if let Some(old_owner) = finder.get_cell_obstacle_id(coord) {
                        finder.clear_cell_obstacle_id(coord, old_owner);
                        if ty != PathfindCellType::Clear {
                            finder.set_cell_type(coord, ty);
                        }
                    } else {
                        finder.set_cell_type(coord, ty);
                    }
                } else if old_ty != Some(ty) {
                    finder.set_cell_type(coord, ty);
                }
                let pinched = PathfindingGrid::bit_test(pinched_bits, idx);
                if finder.is_pinched(coord) != Some(pinched) {
                    finder.set_pinched(coord, pinched);
                }
                if connect != 0 {
                    let desired = PathfindLayerEnum::from_u32(connect as u32);
                    if old_connect != Some(desired) {
                        finder.set_cell_connect_layer(coord, desired);
                    }
                }
            }
        }
        true
    }

    fn stamp_fresh_crate_astar(&self, finder: &mut AStarPathfinder, w: usize, h: usize) {
        let ground_connect = &self.grid.ground_connect;
        let occ_obstacle_id = &self.grid.occ_obstacle_id;
        let fence_bits = &self.grid.fence_bits;
        let transparent_bits = &self.grid.transparent_bits;
        let pinched_bits = &self.grid.pinched_bits;
        for y in 0..h {
            let row = y * w;
            let yi = y as i32;
            for x in 0..w {
                let idx = row + x;
                let ty = self.grid.cell_type_at_index(idx);
                let pinched = PathfindingGrid::bit_test(pinched_bits, idx);
                let connect = ground_connect[idx];
                if ty == PathfindCellType::Clear && !pinched && connect == 0 {
                    continue;
                }
                let coord = GridCoord::new(x as i32, yi);
                if ty == PathfindCellType::Obstacle {
                    let raw_owner = occ_obstacle_id[idx];
                    let owner = if raw_owner == 0 { 1 } else { raw_owner };
                    finder.set_cell_obstacle_id(
                        coord,
                        owner,
                        PathfindingGrid::bit_test(fence_bits, idx),
                        PathfindingGrid::bit_test(transparent_bits, idx),
                    );
                } else if ty != PathfindCellType::Clear {
                    finder.set_cell_type(coord, ty);
                }
                if pinched {
                    finder.set_pinched(coord, true);
                }
                if connect != 0 {
                    finder
                        .set_cell_connect_layer(coord, PathfindLayerEnum::from_u32(connect as u32));
                }
            }
        }
        for layer in &self.grid.bridge_layers {
            if layer.id == LAYER_WALL_ID
                && self.grid.wall_cells.bounds().is_some()
                && !self.grid.wall_classified_as_bridge
            {
                continue;
            }
            let pf_layer = PathfindLayerEnum::from_u32(layer.id as u32);
            for ((x, y), (ty, connect)) in &layer.cells {
                let coord = GridCoord::new(*x, *y);
                finder.set_cell_type_on_layer(coord, pf_layer, *ty);
                if *connect != 0 {
                    finder.set_cell_connect_layer_on_layer(
                        coord,
                        pf_layer,
                        PathfindLayerEnum::from_u32(*connect as u32),
                    );
                }
            }
        }
        if !self.grid.wall_classified_as_bridge {
            for (pos, ty) in self.grid.wall_cells.iter() {
                finder.set_cell_type_on_layer(
                    GridCoord::new(pos.x, pos.y),
                    PathfindLayerEnum::Wall,
                    ty,
                );
            }
        }
    }

    pub(super) fn host_to_crate_coord(&self, pos: GridPos) -> GridCoord {
        GridCoord::new(pos.x, pos.y)
    }

    /// Reconstruct each searched cell on its selected layer. Overlapping
    /// bridge/wall footprints do not identify the layer chosen by the search.
    /// World points for searched cells. Layers stay on the cell pairs —
    /// use `crate_path_to_world_layered` when the host Movement must keep them.
    #[cfg(test)]
    pub(super) fn crate_path_to_world(
        &self,
        cells: &[(GridCoord, PathfindLayerEnum)],
        ground_source: &PathfindingGround<'_>,
    ) -> Vec<Vec3> {
        self.crate_path_to_world_layered(cells, ground_source).0
    }

    /// C++ Path::appendNode(pos, layer): coordinates and PathNode layers together.
    #[cfg(test)]
    pub(super) fn crate_path_to_world_layered(
        &self,
        cells: &[(GridCoord, PathfindLayerEnum)],
        ground_source: &PathfindingGround<'_>,
    ) -> (Vec<Vec3>, Vec<u8>) {
        let center = self.seeker_center_in_cell;
        let mut points = Vec::with_capacity(cells.len());
        let mut layers = Vec::with_capacity(cells.len());
        for (cell, layer) in cells {
            points.push(self.grid.adjust_coord_to_cell_on_layer(
                GridPos::new(cell.x, cell.y),
                center,
                *layer,
                ground_source,
            ));
            layers.push(*layer as u8);
        }
        (points, layers)
    }

    /// Ensure `self.bridge_jumps_cache` matches the current bridge layout.
    /// Returns `false` when there are no bridge layers (skipping `RefCell` access).
    fn refresh_bridge_jumps_cache(&self) -> bool {
        if self.grid.bridge_layers.is_empty() {
            return false;
        }
        let mut fp = 0xcbf2_9ce4_8422_2325u64 ^ (self.grid.bridge_layers.len() as u64);
        for layer in &self.grid.bridge_layers {
            fp = fp.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(layer.id);
            fp = fp.wrapping_mul(0x0000_0100_0000_01b3) ^ (layer.cells.len() as u64);
            fp = fp.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(layer.from_left.x.to_bits());
            fp = fp.wrapping_mul(0x0000_0100_0000_01b3) ^ u64::from(layer.to_right.z.to_bits());
        }
        if self
            .bridge_jumps_cache
            .borrow()
            .as_ref()
            .is_some_and(|(cached_fp, _)| *cached_fp == fp)
        {
            return true;
        }
        let mut out = Vec::with_capacity(self.grid.bridge_layers.len() * 2);
        for layer in &self.grid.bridge_layers {
            let start = self.grid.world_to_grid(Vec3::new(
                (layer.from_left.x + layer.from_right.x) * 0.5,
                0.0,
                (layer.from_left.z + layer.from_right.z) * 0.5,
            ));
            let end = self.grid.world_to_grid(Vec3::new(
                (layer.to_left.x + layer.to_right.x) * 0.5,
                0.0,
                (layer.to_left.z + layer.to_right.z) * 0.5,
            ));
            out.push((
                GridCoord::new(start.x, start.y),
                GridCoord::new(end.x, end.y),
            ));
            let mut extremes: Option<(GridCoord, GridCoord)> = None;
            for (&(x, y), &(_, connect)) in &layer.cells {
                if connect != PathfindLayerEnum::Ground as u8 {
                    continue;
                }
                let c = GridCoord::new(x, y);
                let dist = c.x + c.y;
                match &mut extremes {
                    None => extremes = Some((c, c)),
                    Some((lo, hi)) => {
                        if dist < lo.x + lo.y {
                            *lo = c;
                        }
                        if dist > hi.x + hi.y {
                            *hi = c;
                        }
                    }
                }
            }
            if let Some((lo, hi)) = extremes {
                if lo != hi {
                    out.push((lo, hi));
                }
            }
        }
        *self.bridge_jumps_cache.borrow_mut() = Some((fp, out));
        true
    }

    /// C++ hierarchical bridge start/end cells (AIPathfind.cpp:7595-7623).
    pub(super) fn hierarchical_bridge_jumps(&self) -> Vec<(GridCoord, GridCoord)> {
        if !self.refresh_bridge_jumps_cache() {
            return Vec::new();
        }
        self.bridge_jumps_cache
            .borrow()
            .as_ref()
            .map(|(_, cached)| cached.clone())
            .unwrap_or_default()
    }

    /// Resolve both sides from the receiving world; stale obstacle metadata
    /// cannot grant a dozer passage after capture or removal.
    pub(super) fn dozer_obstacle_is_non_enemy(
        grid: &PathfindingGrid,
        objects: HostObjectRead<'_>,
        seeker_id: Option<ObjectId>,
        seeker_player: Option<u32>,
        seeker_team: Option<Team>,
        cell: GridPos,
    ) -> bool {
        let Some((obstacle_id, _, _)) = grid.obstacle_owner(cell) else {
            return false;
        };
        let Some(seeker) = seeker_id.and_then(|id| objects.lookup(&id)) else {
            return false;
        };
        let Some(obstacle) = objects.lookup(&ObjectId(obstacle_id)) else {
            return false;
        };
        if seeker.is_undetected_defector() || obstacle.is_undetected_defector() {
            return true;
        }
        if let (Some(sp), Some(op)) = (seeker_player, obstacle.owner_player_id) {
            if sp == op || (grid.ally_mask_for(sp) & (1u16 << op.min(15))) != 0 {
                return true;
            }
            return obstacle.team == Team::Neutral;
        }
        match seeker_team {
            Some(team) if team == obstacle.team => true,
            Some(Team::Neutral) => true,
            _ => obstacle.team == Team::Neutral,
        }
    }

    /// Direct clear-line bypass matching `AStarPathfinder`'s clear-line seed
    /// (`astar.rs:990-1036`), avoiding `apply_hierarchical_zone_prune_ex`,
    /// `hier_zone_cache` rebuilds, `ignored_obstacle_cells()` allocation,
    /// `ScratchGuard` locking, and intermediate `Vec<SearchPathNode>` construction.
    ///
    /// On a blocked line, stops at the first obstacle/occupant and leaves all
    /// sampled footprint entries warm in `samples` for the subsequent A* search.
    #[allow(clippy::too_many_arguments)]
    fn try_clear_ground_line_route(
        &self,
        start: GridPos,
        goal: GridPos,
        from_pos: Vec3,
        surfaces: u32,
        is_crusher: bool,
        crusher_level: u8,
        ignore_id: Option<u32>,
        ground_source: &PathfindingGround<'_>,
        footprint: Option<&MovementFootprint>,
        samples: &FootprintSampleCache,
    ) -> Option<PathRoute> {
        let width = self.grid.width;
        let height = self.grid.height;
        if start.x < 0 || start.y < 0 || start.x >= width || start.y >= height {
            return None;
        }
        let start_idx = start.y as usize * width as usize + start.x as usize;
        if self.grid.ground_connect[start_idx] != 0
            || self.grid.cell_type_at_index(start_idx) == PathfindCellType::Cliff
        {
            return None;
        }
        let is_human = self.seeker_is_human;
        let fence_bits = &self.grid.fence_bits;
        let pinched_bits = &self.grid.pinched_bits;
        let occ_obstacle_id = &self.grid.occ_obstacle_id;
        let mut reached_goal = false;
        let mut steps = 0usize;
        generals_sim::pathfinding::visit_cell_line(
            (start.x, start.y),
            (goal.x, goal.y),
            |_, xy| {
                let pos = GridPos::new(xy.0, xy.1);
                if is_human && !self.grid.in_logical_extent(pos) {
                    return false;
                }
                if xy.0 < 0 || xy.1 < 0 || xy.0 >= width || xy.1 >= height {
                    return false;
                }
                let idx = xy.1 as usize * width as usize + xy.0 as usize;
                let ty = self.grid.cell_type_at_index(idx);
                let is_ignored = ty == PathfindCellType::Obstacle
                    && ignore_id.is_some_and(|id| occ_obstacle_id[idx] == id);
                let crusher_fence = is_crusher
                    && ty == PathfindCellType::Obstacle
                    && !is_ignored
                    && PathfindingGrid::bit_test(fence_bits, idx);
                if !(is_ignored
                    || crusher_fence
                    || PathfindingGrid::type_passable_for(ty, surfaces))
                {
                    return false;
                }
                if PathfindingGrid::bit_test(pinched_bits, idx) || ty == PathfindCellType::Cliff {
                    return false;
                }
                if self
                    .grid
                    .hazard_cost(pos, PathfindLayerEnum::Ground, self.seeker_is_infantry)
                    > 0
                {
                    return false;
                }
                let coord = GridCoord::new(xy.0, xy.1);
                if samples
                    .sample(footprint, &self.grid, coord, PathfindLayerEnum::Ground)
                    .is_some_and(|(_, ally, invalid)| ally || invalid)
                {
                    return false;
                }
                steps += 1;
                if pos == goal {
                    reached_goal = true;
                    return false;
                }
                true
            },
        );
        if !reached_goal {
            return None;
        }
        let mut world = Vec::with_capacity(steps + 1);
        let mut layers = Vec::with_capacity(steps + 1);
        let mut flags = Vec::with_capacity(steps + 1);
        let center = self.seeker_center_in_cell;
        let ground_lid = PathfindLayerEnum::Ground as u8;
        let mut first = true;
        generals_sim::pathfinding::visit_cell_line(
            (start.x, start.y),
            (goal.x, goal.y),
            |_, xy| {
                let wp = self.grid.adjust_coord_to_cell_on_layer(
                    GridPos::new(xy.0, xy.1),
                    center,
                    PathfindLayerEnum::Ground,
                    ground_source,
                );
                if first {
                    first = false;
                    if wp.x != from_pos.x || wp.z != from_pos.z {
                        world.push(from_pos);
                        layers.push(ground_lid);
                        flags.push(false);
                    }
                }
                world.push(wp);
                layers.push(ground_lid);
                flags.push(true);
                !(xy.0 == goal.x && xy.1 == goal.y)
            },
        );
        let mut route = self.grid.optimize_path_with_flags(
            &world,
            &layers,
            &flags,
            surfaces,
            is_crusher,
            self.seeker_player,
            crusher_level,
            ground_source,
        );
        route.blocked_by_ally = false;
        Some(route)
    }

    /// Turn the crowd's cells into this unit's own walk, or `None` when
    /// something hostile stands in the way and it must look for itself.
    #[allow(clippy::too_many_arguments)]
    fn crowd_route_to_world(
        &self,
        cells: &[GridPos],
        id: ObjectId,
        from_pos: Vec3,
        surfaces: u32,
        is_crusher: bool,
        crusher_level: u8,
        ground_source: &PathfindingGround<'_>,
        footprint: Option<&MovementFootprint>,
        samples: &FootprintSampleCache,
    ) -> Option<PathRoute> {
        let ground = PathfindLayerEnum::Ground;
        let mut blocked = false;
        for cell in cells.iter().skip(1) {
            if let Some((_, ally, invalid)) =
                samples.sample(footprint, &self.grid, GridCoord::new(cell.x, cell.y), ground)
            {
                if invalid {
                    return None;
                }
                blocked |= ally && !self.seeker_can_path_through_units;
            }
        }
        let mut world = vec![from_pos];
        let mut flags = vec![false];
        for &cell in cells {
            let at = self.grid.adjust_coord_to_cell_on_layer(
                cell, self.seeker_center_in_cell, ground, ground_source,
            );
            if at.x != from_pos.x || at.z != from_pos.z {
                world.push(at);
                flags.push(true);
            }
        }
        let layers = vec![ground as u8; world.len()];
        let mut route = self.grid.optimize_path_with_flags(
            &world, &layers, &flags, surfaces, is_crusher,
            self.seeker_player, crusher_level, ground_source,
        );
        if route.len() > 2 {
            let mut points = route.coords();
            // Neighbouring ids take different lanes, so a squad rounds a
            // corner abreast. Wide vehicles need more room between lanes.
            let gap = if self.seeker_is_infantry { 7.0 } else { 14.0 };
            let lane = (id.0.wrapping_mul(0x9E37_79B1) >> 29) as f32 * gap * 0.6;
            crowd_routes::take_lane(&mut points, lane, |a, b| {
                !self.grid.cuts_hazard(a, b, ground)
                    && self.grid.line_passable_on_layer(
                        self.grid.world_to_grid(a), self.grid.world_to_grid(b),
                        surfaces, is_crusher, false, self.seeker_player,
                        crusher_level, false, ground,
                    )
            });
            for point in &mut points[1..] {
                point.y = self.sample_terrain_height(point.x, point.z, ground_source);
            }
            let layers = vec![ground as u8; points.len()];
            route = PathRoute::from_layered(points, layers);
        }
        route.blocked_by_ally = blocked;
        Some(route)
    }

    /// Searches currently shared by crowds.
    pub fn crowd_routes(&self) -> usize {
        self.crowd.len()
    }

    /// C++ `Pathfinder::findPath` via crate A* after hierarchical zone-block prune.
    /// Falls back to the host grid A* if crate types cannot run (empty grid).
    pub(super) fn find_path_via_crate(
        &mut self,
        start: GridPos,
        goal: GridPos,
        from_pos: Vec3,
        surfaces: u32,
        is_crusher: bool,
        start_layer: PathfindLayerEnum,
        dest_layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
        objects: HostObjectRead<'_>,
        human_override: Option<bool>,
    ) -> Option<PathRoute> {
        self.sync_crate_astar();
        if let Some(is_human) = human_override {
            self.seeker_is_human = is_human;
            self.grid.set_query_is_human(is_human);
        } else {
            self.apply_seeker_human_flag(objects);
        }
        self.grid.query_seeker_id = self.seeker_id.map(|id| id.0).unwrap_or(0);
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);
        let crusher_level = if is_crusher {
            self.seeker_crusher_level.max(1)
        } else {
            0
        };
        let start_seed = self.grid.clamp_pos(start);
        let goal_seed = self.grid.clamp_pos(goal);
        let start_world = self.grid.grid_to_world_on_layer(start_seed, start_layer, ground_source);
        self.grid.query_from = Some(start_world);
        self.grid.query_orig_dest = Some(start_world);
        // The C++ search seeds the actual start even outside the logical
        // extent. Relocating it would skip the restricted neighbor admission.
        let outside_human_start = self.seeker_is_human && !self.grid.in_logical_extent(start_seed);
        let start = if outside_human_start {
            start_seed
        } else {
            self.grid
                .adjust_destination_on_layer(
                    start_seed,
                    surfaces,
                    is_crusher,
                    64,
                    self.seeker_player,
                    crusher_level,
                    start_layer,
                    ground_source,
                )
                .unwrap_or(start_seed)
        };
        if start != start_seed {
            self.grid.query_from = Some(self.grid.grid_to_world_on_layer(start, start_layer, ground_source));
        }
        self.grid.query_orig_dest = Some(self.grid.grid_to_world_on_layer(goal_seed, dest_layer, ground_source));
        let ignore_id = self.ignore_obstacle_id.map(|id| id.0).filter(|id| *id != 0);
        let ignore_covers = |grid: &PathfindingGrid, pos: GridPos| {
            ignore_id.is_some_and(|id| {
                grid.bit_index(pos).is_some_and(|idx| {
                    grid.cell_type_at_index(idx) == PathfindCellType::Obstacle
                        && grid.occ_obstacle_id[idx] == id
                })
            })
        };
        let goal_is_ignored = ignore_covers(&self.grid, goal_seed);
        let mut goal = if !self.adjust_goal
            || goal_is_ignored
            || (outside_human_start && goal_seed == start_seed)
        {
            goal_seed
        } else {
            self.grid
                .adjust_destination_on_layer(
                    goal_seed,
                    surfaces,
                    is_crusher,
                    400,
                    self.seeker_player,
                    crusher_level,
                    dest_layer,
                    ground_source,
                )
                .filter(|c| {
                    !matches!(
                        self.grid.resolved_cell_type(dest_layer, *c),
                        PathfindCellType::Impassable
                            | PathfindCellType::Obstacle
                            | PathfindCellType::BridgeImpassable
                    )
                })
                .unwrap_or(goal_seed)
        };
        self.grid.query_from = None;
        self.grid.query_orig_dest = None;
        let start_obstacle =
            self.grid.resolved_cell_type(start_layer, start) == PathfindCellType::Obstacle;
        // C++ internalFindPath bails before seeding when the goal fails
        // validMovementPosition (AIPathfind.cpp:6561-6568) — a wall click
        // must fail closed, never fall back to closest on the far side.
        if !ignore_covers(&self.grid, goal)
            && matches!(
                self.grid.resolved_cell_type(dest_layer, goal),
                PathfindCellType::Impassable
                    | PathfindCellType::Obstacle
                    | PathfindCellType::BridgeImpassable
            )
            && self.grid.cell_type(goal) == PathfindCellType::Impassable
        {
            return None;
        }
        // C++ ignoreObstacle / tunneling uses terrain zones (AIPathfind.cpp:6544-6550).
        if (surfaces & SURFACE_AIR) == 0 {
            let ignore_or_tunnel =
                start_obstacle || ignore_covers(&self.grid, start) || ignore_covers(&self.grid, goal);
            if !ignore_or_tunnel
                && !self.grid.quick_path_exists_on_layers(
                    start,
                    start_layer,
                    goal,
                    dest_layer,
                    surfaces,
                    is_crusher,
                )
            {
                return None;
            }
        }
        if self
            .grid
            .has_allied_goal_on(goal, self.seeker_player, dest_layer)
        {
            if let Some(adj) = self.grid.adjust_destination_on_layer(
                goal,
                surfaces,
                is_crusher,
                64,
                self.seeker_player,
                crusher_level,
                dest_layer,
                ground_source,
            ) {
                if !self
                    .grid
                    .has_allied_goal_on(adj, self.seeker_player, dest_layer)
                {
                    goal = adj;
                }
            }
        }
        let start_passable =
            self.grid
                .cell_passable_for_layer(start, start_layer, surfaces, is_crusher);
        let goal_passable = self
            .grid
            .cell_passable_for_layer(goal, dest_layer, surfaces, is_crusher);
        if !start_passable || !goal_passable {
            // Still try — crusher fences / air / tunneling / ignoreObstacle may pass.
            if start_layer == PathfindLayerEnum::Ground
                && self.grid.is_static_blocked(start)
                && !self.grid.is_obstacle_fence(start)
                && !start_obstacle
                && !ignore_covers(&self.grid, start)
            {
                return None;
            }
        }
        if start == goal {
            let cell_pos = self.grid.adjust_coord_to_cell_on_layer(
                start,
                self.seeker_center_in_cell,
                start_layer,
                ground_source,
            );
            if from_pos.x == cell_pos.x && from_pos.z == cell_pos.z {
                return Some(PathRoute::from_layered(vec![cell_pos], vec![start_layer as u8]));
            }
            return Some(PathRoute::from_layered(
                vec![from_pos, cell_pos],
                vec![start_layer as u8, start_layer as u8],
            ));
        }
        // Mirror `AStarPathfinder`'s entry passability rejection before building
        // `ignored_obstacle_cells()`, running hierarchical pruning, or zeroing
        // footprint cache state. Elevated ignored obstacles still defer to A*.
        let start_resolved_layer = self.grid.path_cell_on_layer(start, start_layer).0;
        let goal_resolved_layer = self.grid.path_cell_on_layer(goal, dest_layer).0;
        if !goal_passable
            && !ignore_covers(&self.grid, goal)
            && !(ignore_id.is_some() && goal_resolved_layer != PathfindLayerEnum::Ground)
        {
            return None;
        }
        if !start_obstacle
            && !start_passable
            && !ignore_covers(&self.grid, start)
            && !(ignore_id.is_some() && start_resolved_layer != PathfindLayerEnum::Ground)
        {
            return None;
        }
        let start_c = self.host_to_crate_coord(start);
        let goal_c = self.host_to_crate_coord(goal);
        // Seeker policy inputs to the crate A* call (leftover downhill-only etc).
        let downhill_only = self.seeker_downhill_only;
        let seeker_id = self.seeker_id;
        let line_footprint = seeker_id.and_then(|id| {
            let mover = objects.lookup(&id)?;
            let (radius, center_in_cell) = PathfindingGrid::radius_and_center(
                mover.geometry_info().bounding_circle_radius(),
                self.grid.grid_size(),
            );
            Some(MovementFootprint {
                mover: id,
                start,
                radius,
                center_in_cell,
                is_infantry: self.seeker_is_infantry,
            })
        });
        let footprint = line_footprint.as_ref();
        // Line seeds, neighbor costs and ally flags revisit the same cells.
        // Bound the cache to this immutable search. A hash collision only
        // causes a rescan, never a different mover or layer's answer.
        let samples = FootprintSampleCache::new();
        let ground_goal_isolated_from_elevated = start_resolved_layer
            == PathfindLayerEnum::Ground
            && goal_resolved_layer == PathfindLayerEnum::Ground
            && !self.grid.has_elevated_layer_near(goal);
        // Mirror `AStarPathfinder`'s unlayered occupied-goal rejection before
        // running hierarchical zone pruning or allocating `ignore_cells`.
        if ground_goal_isolated_from_elevated
            && !start_obstacle
            && !ignore_covers(&self.grid, goal)
            && samples
                .sample(footprint, &self.grid, goal_c, PathfindLayerEnum::Ground)
                .is_some_and(|(_, _, invalid)| invalid)
        {
            return None;
        }
        let seed_line = !start_obstacle && !downhill_only;
        if seed_line
            && self.crate_astar.is_some()
            && start_resolved_layer == PathfindLayerEnum::Ground
            && goal_resolved_layer == PathfindLayerEnum::Ground
            && let Some(route) = self.try_clear_ground_line_route(
                start,
                goal,
                from_pos,
                surfaces,
                is_crusher,
                crusher_level,
                ignore_id,
                ground_source,
                footprint,
                &samples,
            )
        {
            self.note_cells_allocated(2);
            return Some(route);
        }
        if seed_line
            && start_resolved_layer == PathfindLayerEnum::Ground
            && goal_resolved_layer == PathfindLayerEnum::Ground
            && start_layer == PathfindLayerEnum::Ground
            && dest_layer == PathfindLayerEnum::Ground
            && ignore_id.is_none()
            && !self.seeker_is_dozer
            // Someone stuck needs their own way round whatever is in it.
            && let Some(id) = seeker_id
            && objects.lookup(&id).is_some_and(|unit| !unit.is_blocked_and_stuck)
        {
            let by = crowd_routes::Traveller {
                surfaces,
                crusher: is_crusher,
                foot: self.seeker_is_infantry,
                human: self.seeker_is_human,
            };
            let now = self.path_schedule.logic_frame();
            let (cells, looked) = self.crowd.route(&self.grid, by, id.0, start, goal, now);
            // These cells are far cheaper to visit than a footprint search's.
            self.note_cells_allocated(looked / 4);
            if let Some(cells) = cells
                && let Some(route) = self.crowd_route_to_world(
                    &cells, id, from_pos, surfaces, is_crusher, crusher_level,
                    ground_source, footprint, &samples,
                )
            {
                return Some(route);
            }
        }
        let start_is_obstacle = self.crate_astar.as_ref().is_some_and(|crate_pf| {
            crate_pf.finder.get_cell_type_on_layer(start_c, start_layer)
                == Some(PathfindCellType::Obstacle)
        });
        let is_human = self.seeker_is_human;
        let cell_allowed = |c: GridCoord| {
            if is_human {
                self.grid.in_logical_extent(GridPos::new(c.x, c.y))
            } else {
                true
            }
        };
        let is_dozer = self.seeker_is_dozer;
        let seeker_player = self.seeker_player;
        let seeker_team = self.seeker_team;
        let dozer_ok = |c: GridCoord| {
            is_dozer
                && Self::dozer_obstacle_is_non_enemy(
                    &self.grid,
                    objects,
                    seeker_id,
                    seeker_player,
                    seeker_team,
                    GridPos::new(c.x, c.y),
                )
        };
        let dozer_ok_ref: Option<&dyn Fn(GridCoord) -> bool> = if is_dozer {
            Some(&dozer_ok as &dyn Fn(GridCoord) -> bool)
        } else {
            None
        };
        let seed_line = !start_is_obstacle && !downhill_only;
        let ignore_cells = self.ignored_obstacle_cells();
        // C++ findPath: clearPassableFlags + findHierarchicalPath corridor
        // (AIPathfind.cpp:6375-6381). Fine A* then consults isPassable.
        let has_jumps = self.refresh_bridge_jumps_cache();
        let human_extent = self.seeker_is_human.then(|| {
            (
                self.host_to_crate_coord(self.grid.logical_extent_lo),
                self.host_to_crate_coord(self.grid.logical_extent_hi),
            )
        });
        if let Some(crate_pf) = self.crate_astar.as_mut() {
            if has_jumps {
                let jumps_ref = self.bridge_jumps_cache.borrow();
                let jumps = jumps_ref
                    .as_ref()
                    .map(|(_, cached)| cached.as_slice())
                    .unwrap_or(&[]);
                crate_pf.finder.apply_hierarchical_zone_prune_ex(
                    start_c,
                    goal_c,
                    surfaces,
                    is_crusher,
                    jumps,
                    false,
                    true,
                    human_extent,
                );
            } else {
                crate_pf.finder.apply_hierarchical_zone_prune_ex(
                    start_c,
                    goal_c,
                    surfaces,
                    is_crusher,
                    &[],
                    false,
                    true,
                    human_extent,
                );
            }
        }

        let (exact_path, examined) = {
            let grid = &self.grid;
            let seeker_inf = self.seeker_is_infantry;
            let ignore_cells_for_extra = ignore_cells.as_ref();
            let sample =
                |c: GridCoord, layer: PathfindLayerEnum| samples.sample(footprint, grid, c, layer);
            let extra = |c: GridCoord, layer: PathfindLayerEnum| {
                let pos = GridPos::new(c.x, c.y);
                // C++ validMovementPosition returns immediately when this
                // cell contains the ignored structure (AIPathfind.cpp:4836-38),
                // before object-occupancy checks. The A* extra-cost callback
                // runs before its passability callback, so it must honor the
                // same exact ground-footprint exception instead of rejecting
                // the victim's UNIT_PRESENT/GOAL bits first. Elevated layers
                // have their own occupancy and do not inherit ground ignores.
                if ignore_cells_for_extra.is_some_and(|cells| cells.contains(&c))
                    && grid.path_cell_on_layer(pos, layer).0 == PathfindLayerEnum::Ground
                {
                    return 0;
                }
                // C++ examineNeighboringCells runs checkForMovement over the
                // mover's full footprint (AIPathfind.cpp:4990-5075, 6238-6248):
                // enemyFixed rejects outside tunneling, allyMoving within 10
                // cells of the start and any allyFixedCount each add
                // 3*COST_DIAGONAL, fixed infantry admits infantry, and crushable
                // enemies are free. Rejections carry the already-accumulated
                // ally cost above the sentinel so tunneling can expand them.
                let exposure = grid.hazard_cost(pos, layer, seeker_inf) as u32;
                if let Some((cost, _, invalid)) = sample(c, layer) {
                    let cost = cost as u32 + exposure;
                    return if invalid {
                        OCCUPANCY_REJECT_COST.saturating_add(cost)
                    } else {
                        cost
                    };
                }
                // The seeker object is gone: fall back to the one-cell scan.
                match grid.occupancy_cost_on_layer(pos, seeker_inf, Some(start), layer) {
                    None => OCCUPANCY_REJECT_COST,
                    Some(cost) => (cost * 10.0).round() as u32 + exposure,
                }
            };
            let extra_ref = &extra;
            let line_ok = |c: GridCoord, from_layer: PathfindLayerEnum| {
                grid.hazard_cost(GridPos::new(c.x, c.y), from_layer, seeker_inf) == 0
                    && sample(c, from_layer).is_none_or(|(_, ally, invalid)| !ally && !invalid)
            };
            let blocked_by_ally = |c: GridCoord, layer: PathfindLayerEnum| {
                !self.seeker_can_path_through_units
                    && sample(c, layer).is_some_and(|(_, ally, _)| ally)
            };
            let ground_h = |c: GridCoord| {
                let x = self.grid.origin.x + c.x as f32 * self.grid.grid_size;
                let z = self.grid.origin.z + c.y as f32 * self.grid.grid_size;
                self.sample_terrain_height(x, z, ground_source)
            };
            // C++ internalFindPath always runs on the live pathfind map; no
            // secondary solver exists. Without A* there is no path — returning
            // the legacy grid result would let non-dozers cross obstacle gaps.
            let Some(crate_pf) = self.crate_astar.as_ref() else {
                return None;
            };
            match crate_pf
                .finder
                .find_path_with_start_layer_and_layers_counted(
                    start_c,
                    goal_c,
                    start_layer,
                    dest_layer,
                    surfaces,
                    is_crusher,
                    MAX_PATH_ITERATIONS,
                    false,
                    ignore_cells.as_ref(),
                    Some(extra_ref as &dyn Fn(GridCoord, PathfindLayerEnum) -> u32),
                    downhill_only,
                    Some(&ground_h as &dyn Fn(GridCoord) -> f32),
                    None,
                    Some(&line_ok as &dyn Fn(GridCoord, PathfindLayerEnum) -> bool),
                    seed_line,
                    start_is_obstacle,
                    Some(&cell_allowed as &dyn Fn(GridCoord) -> bool),
                    dozer_ok_ref,
                    Some(&blocked_by_ally),
                ) {
                Ok((path, examined)) => (Some(path), examined),
                Err(examined) => (None, examined),
            }
        };
        self.note_cells_allocated(examined);
        if let Some(cells) = exact_path {
            // C++ prependCells walks goal-to-start, collapses same-cell layer
            // transitions, and pins the non-cliff side of each cliff boundary.
            let mut world = Vec::with_capacity(cells.len() + 1);
            let mut layers = Vec::with_capacity(cells.len() + 1);
            let mut flags: Vec<bool> = Vec::with_capacity(cells.len() + 1);
            let mut previous = None;
            let mut blocked = false;
            for cell in cells.iter().skip(1).rev() {
                if let Some(prev) = previous {
                    let prev: &generals_sim::pathfinding::SearchPathNode = prev;
                    if cell.coord == prev.coord {
                        let layer = if cell.layer == PathfindLayerEnum::Ground { prev.layer } else { cell.layer };
                        *layers.last_mut().expect("transition has a preceding node") = layer as u8;
                        continue;
                    }
                    if cell.is_cliff && !prev.is_cliff {
                        *flags.last_mut().expect("cliff boundary has a preceding node") = false;
                    }
                }
                let can_optimize = !(!cell.is_cliff && previous.is_some_and(|prev| prev.is_cliff));
                world.push(self.grid.adjust_coord_to_cell_on_layer(
                    GridPos::new(cell.coord.x, cell.coord.y),
                    self.seeker_center_in_cell, cell.layer, ground_source,
                ));
                layers.push(cell.layer as u8);
                flags.push(can_optimize);
                blocked |= cell.blocked_by_ally;
                previous = Some(cell);
            }
            if world.last().is_none_or(|first| first.x != from_pos.x || first.z != from_pos.z) {
                world.push(from_pos);
                layers.push(start_layer as u8);
                flags.push(false);
            }
            world.reverse();
            layers.reverse();
            flags.reverse();
            let mut route = self.grid.optimize_path_with_flags(
                &world,
                &layers,
                &flags,
                surfaces,
                is_crusher,
                self.seeker_player,
                crusher_level,
                ground_source,
            );
            route.blocked_by_ally = blocked;
            return Some(route);
        }
        // C++ Pathfinder::findPath (AIPathfind.cpp:6364-6436) returns NULL
        // when internalFindPath fails. Its caller AIUpdateInterface::computePath
        // may then make one separate findClosestPath request
        // (AIUpdate.cpp:1713-1717). Keep that fallback at the caller: doing it
        // here re-enters findClosestPath → findPath → this branch for a
        // structure-sealed target, with no state change to break the cycle.
        None
    }

    /// Queue an actor ID and its transitional route for later resolution.
    /// A replacement order keeps the queue position; a full queue refuses it.
    pub fn queue_path(&mut self, req: PendingHostPath) -> bool {
        self.path_schedule.queue(req)
    }

    /// C++ keeps an existing queued ID in place when the same actor retries.
    pub(crate) fn queue_path_retry(&mut self, req: PendingHostPath) -> bool {
        self.path_schedule.queue_retry(req)
    }

    pub(crate) fn append_to_pending_follow_path(&mut self, unit: ObjectId, goal: Vec3) -> bool {
        self.path_schedule.append_follow_path(unit, goal)
    }

    pub fn take_pending_paths(&mut self) -> Vec<QueuedHostPath> {
        self.path_schedule.drain().collect()
    }

    pub(crate) fn reset_for_new_timeline(&mut self) {
        self.map_ready = false;
        self.path_schedule.clear_requests();
        self.ignore_obstacle_id = None;
        self.grid.clear_dynamic_blocks();
        self.crowd.clear();
    }

    pub fn pending_path_count(&self) -> usize {
        self.path_schedule.request_count()
    }

    pub fn pending_paths(&self) -> impl Iterator<Item = &QueuedHostPath> {
        self.path_schedule.iter()
    }

    /// Deterministic checksum of Pathfinder state (`AIPathfind.cpp:11043-11082`
    /// plus Main's static/dynamic passability bitsets).
    pub(in crate::game_logic) fn write_crc(&self, crc: &mut game_engine::common::crc::WordCrc) {
        crc.write_i32(self.grid.logical_extent_lo.x);
        crc.write_i32(self.grid.logical_extent_lo.y);
        crc.write_i32(self.grid.logical_extent_hi.x);
        crc.write_i32(self.grid.logical_extent_hi.y);

        crc.write_bool(self.map_ready);
        crc.write_u32(self.ignore_obstacle_id.map_or(0, |id| id.0));

        crc.write_u32(self.pending_path_count() as u32);
        for request in self.pending_paths() {
            crc.write_u32(request.unit_id.0);
            crc.write_u32(request.waypoints.len() as u32);
            for waypoint in &request.waypoints {
                crc.write_f32(waypoint.x);
                crc.write_f32(waypoint.y);
                crc.write_f32(waypoint.z);
            }
            crc.write_u32(request.follow_path_appends.len() as u32);
            for waypoint in &request.follow_path_appends {
                crc.write_f32(waypoint.x);
                crc.write_f32(waypoint.y);
                crc.write_f32(waypoint.z);
            }
        }

        crc.write_i32(self.grid.wall_pieces.len() as i32);
        for piece in &self.grid.wall_pieces {
            crc.write_u32(piece.id);
        }
        crc.write_f32(self.grid.wall_height);
        crc.write_i32(self.path_schedule.cells_allocated());

        crc.write_i32(self.grid.width);
        crc.write_i32(self.grid.height);
        for &word in &self.grid.blocked_bits {
            crc.write_u64(word);
        }
        for &word in &self.grid.explicit_dynamic_bits {
            crc.write_u64(word);
        }
        crc.write_bytes(&self.grid.cell_types);
    }

    pub fn stamp_rubble_at_world(&mut self, world: Vec3, radius_cells: i32) {
        let cell = self.grid.world_to_grid(world);
        self.grid.stamp_rubble_footprint(cell, radius_cells);
        // C++ classifyObjectFootprint marks zones dirty; processPathfindQueue
        // recalculates them (rubble keeps its old zone until then).
        self.mark_zones_dirty();
    }

    pub fn is_attack_view_blocked(
        &self,
        from: Vec3,
        to: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.is_attack_view_blocked_for(from, to, None, None, ground_source)
    }

    /// C++ `TheAI->getAiData()->m_attackUsesLineOfSight` (default true).
    pub(in crate::game_logic) fn set_ai_definitions(
        &mut self,
        definitions: std::sync::Arc<game_engine::common::ini::AIData>,
    ) {
        // CPP Pathfinder::reset/newMap admits the effective authored wall height
        // (AIPathfind.cpp:3873,4526), independently of wall-piece geometry.
        self.grid.set_wall_height(definitions.wall_height);
        self.ai_definitions = definitions;
    }

    pub(super) fn attack_uses_line_of_sight(&self) -> bool {
        self.ai_definitions.attack_uses_line_of_sight
    }

    /// C++ `Pathfinder::isAttackViewBlockedByObstacle` leftover gates + static Bresenham.
    pub fn is_attack_view_blocked_for(
        &self,
        from: Vec3,
        to: Vec3,
        attacker: Option<&Object>,
        victim: Option<&Object>,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        if !self.attack_uses_line_of_sight() {
            return false;
        }
        if let Some(atk) = attacker {
            if !atk.is_kind_of(KindOf::AttackNeedsLineOfSight) {
                return false;
            }
        }
        if let Some(v) = victim {
            // C++ isSignificantlyAboveTerrain — do not LOS-check flying victims.
            if v.is_significantly_above_terrain() {
                return false;
            }
        }
        // LOS_TERRAIN: leftover is_attack_view_blocked_by_obstacle
        // (skip Immobile — cannot path around terrain blockage).
        if let Some(atk) = attacker {
            if !atk.is_kind_of(KindOf::Immobile) {
                let has_weapon = atk.weapon.is_some() || atk.secondary_weapon.is_some();
                if has_weapon {
                    // leftover Weapon::is_clear_goal_firing_line_of_sight_terrain
                    // uses GeometryInfo::getMaxHeightAbovePosition as the eye.
                    let eye_from = Self::leftover_firing_los_eye_y(atk, from.y);
                    let eye_to = victim
                        .map(|v| Self::leftover_firing_los_eye_y(v, to.y))
                        .unwrap_or(to.y);
                    if !self.is_clear_line_of_sight_terrain(
                        Vec3::new(from.x, eye_from, from.z),
                        Vec3::new(to.x, eye_to, to.z),
                        ground_source,
                    ) {
                        return true;
                    }
                } else if !self.is_clear_line_of_sight_terrain(from, to, ground_source) {
                    // leftover: no current weapon → terrain.is_clear_line_of_sight
                    return true;
                }
            }
        }
        let mut skip_ids = [0u32; 5];
        let mut skip_len = 0usize;
        if let Some(atk) = attacker {
            skip_ids[skip_len] = atk.id.0;
            skip_len += 1;
            if let Some(c) = atk.contained_by {
                skip_ids[skip_len] = c.0;
                skip_len += 1;
            }
            if let Some(p) = atk.producer_id {
                skip_ids[skip_len] = p.0;
                skip_len += 1;
            }
        }
        if let Some(v) = victim {
            skip_ids[skip_len] = v.id.0;
            skip_len += 1;
            if let Some(p) = v.producer_id {
                skip_ids[skip_len] = p.0;
                skip_len += 1;
            }
        }
        let skip_ids = &skip_ids[..skip_len];
        let skip_count = if attacker.is_some() {
            let layer = self.grid.layer_for_destination(from, ground_source);
            if !matches!(
                layer,
                PathfindLayerEnum::Ground | PathfindLayerEnum::Invalid
            ) {
                3
            } else {
                0
            }
        } else {
            0
        };
        self.grid
            .is_attack_view_blocked_static_ex(from, to, skip_count, skip_ids)
    }

    pub(super) fn sample_terrain_height(
        &self,
        x: f32,
        z: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> f32 {
        ground_source.height_at(Vec3::new(x, 0.0, z))
    }

    /// Leftover `Weapon::is_clear_goal_firing_line_of_sight_terrain` eye:
    /// `GeometryInfo::getMaxHeightAbovePosition` when authored, else selection radius.
    pub(super) fn leftover_firing_los_eye_y(obj: &Object, pos_y: f32) -> f32 {
        let geom = &(*obj.geometry_info());
        let h = if geom.authored {
            geom.max_height_above_position()
        } else {
            obj.selection_radius.max(1.0)
        };
        pos_y + h
    }

    /// C++ `Weapon::isClearGoalFiringLineOfSightTerrain` residual (height samples).
    /// Fail-open when leftover terrain is empty and no cache is installed.
    pub fn is_clear_line_of_sight_terrain(
        &self,
        from: Vec3,
        to: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let dist_xz = (dx * dx + dz * dz).sqrt();
        if dist_xz <= 0.001 {
            return true;
        }
        let from_y = from.y;
        let to_y = to.y;
        let step_len = 10.0_f32;
        let steps = (dist_xz / step_len).ceil().clamp(2.0, 512.0) as u32;
        const CLEARANCE: f32 = 5.0;
        for i in 1..steps {
            let tfrac = i as f32 / steps as f32;
            let x = from.x + dx * tfrac;
            let z = from.z + dz * tfrac;
            let expected_y = from_y + (to_y - from_y) * tfrac;
            if self.sample_terrain_height(x, z, ground_source) > expected_y + CLEARANCE {
                return false;
            }
        }
        true
    }

    /// C++ `Pathfinder::snapClosestGoalPosition` (AIPathfind.cpp:5101-5156).
    pub fn snap_closest_goal_position(
        &self,
        pos: Vec3,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        self.snap_closest_goal_position_with_receiver(
            pos, surfaces, is_crusher, unit_radius, ground_source, None,
        )
    }

    pub(super) fn snap_closest_goal_position_with_receiver(
        &self,
        pos: Vec3,
        surfaces: u32,
        is_crusher: bool,
        unit_radius: f32,
        ground_source: &PathfindingGround<'_>,
        receiver: Option<(&Object, HostObjectRead<'_>)>,
    ) -> Vec3 {
        let (radius, center_in_cell) =
            PathfindingGrid::radius_and_center(unit_radius, self.grid.grid_size());
        let layer = self.grid.layer_for_destination(pos, ground_source);
        let cell = self
            .grid
            .clamp_pos(self.grid.cell_for_unit_position(pos, center_in_cell));
        let crusher_level = if is_crusher {
            self.seeker_crusher_level.max(1)
        } else {
            0
        };
        // Leftover/C++ adjustCoordToCell: first snap LAYER_GROUND, neighborhood on dest layer.
        let snap_ground = |c: GridPos| {
            self.grid
                .adjust_coord_to_cell(c, center_in_cell, ground_source)
        };
        let snap_layer = |c: GridPos| {
            self.grid
                .adjust_coord_to_cell_on_layer(c, center_in_cell, layer, ground_source)
        };
        let dest_ok = |c: GridPos| {
            if let Some((obj, objects)) = receiver {
                self.grid.check_destination_for_object(
                    c, layer, radius, center_in_cell, obj, objects,
                )
            } else {
                self.grid.destination_cell_ok(
                    c,
                    surfaces,
                    is_crusher,
                    self.seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                )
            }
        };
        let mut out = snap_ground(cell);
        if dest_ok(cell) {
            return out;
        }
        for i in (cell.x - 1)..(cell.x + 2) {
            for j in (cell.y - 1)..(cell.y + 2) {
                let c = GridPos::new(i, j);
                if !self.grid.is_valid_pos(c) {
                    continue;
                }
                if dest_ok(c) {
                    return snap_layer(c);
                }
            }
        }
        if radius == 0 {
            for i in (cell.x - 1)..(cell.x + 2) {
                for j in (cell.y - 1)..(cell.y + 2) {
                    let c = GridPos::new(i, j);
                    if !self.grid.is_valid_pos(c) {
                        continue;
                    }
                    let bits = if receiver.is_some() {
                        let (actual_layer, _) = self.grid.path_cell_on_layer(c, layer);
                        self.grid.raw_occupancy_bits(c, actual_layer)
                    } else {
                        self.grid.occupancy_bits(c, layer)
                    };
                    let own = receiver.map_or_else(
                        || self.seeker_id.map(|id| id.0).unwrap_or(0),
                        |(obj, _)| obj.id.0,
                    );
                    if bits.goal_unit == 0 || (own != 0 && bits.goal_unit == own) {
                        return snap_layer(c);
                    }
                }
            }
            for i in (cell.x - 1)..(cell.x + 2) {
                for j in (cell.y - 1)..(cell.y + 2) {
                    let c = GridPos::new(i, j);
                    if !self.grid.is_valid_pos(c) {
                        continue;
                    }
                    let bits = if receiver.is_some() {
                        let (actual_layer, _) = self.grid.path_cell_on_layer(c, layer);
                        self.grid.raw_occupancy_bits(c, actual_layer)
                    } else {
                        self.grid.occupancy_bits(c, layer)
                    };
                    if bits.pos_unit == 0 || bits.pos_moving {
                        return snap_layer(c);
                    }
                }
            }
        }
        let _ = out;
        snap_ground(cell)
    }

    /// Rebuild structure static obstacles from live objects (map load / bulk sync).
    /// Does not clear terrain slope blocks — only ORs structure footprints.
    /// C++ `addObjectToPathfindMap` includes scaffolds (DozerAIUpdate.cpp:1698-1699).
    pub fn apply_structure_static_blocks(
        &mut self,
        objects: HostObjectRead<'_>,
        wall_height: f32,
        ground_source: &PathfindingGround<'_>,
    ) {
        let mut lo = GridPos::new(i32::MAX, i32::MAX);
        let mut hi = GridPos::new(i32::MIN, i32::MIN);
        let mut did = false;
        for obj in objects.registered_values() {
            let rubble = PathfindingGrid::object_is_pathfind_rubble(obj);
            let blast_crater = obj.is_kind_of(KindOf::BlastCrater);
            // C++ classifyObjectFootprint(!insert) returns for BLAST_CRATER.
            if !obj.is_alive() && !rubble && !blast_crater {
                continue;
            }
            // Enhanced: a ruin is open ground.
            if rubble && self.grid.courtesy && obj.is_kind_of(KindOf::Structure) && !obj.is_kind_of(KindOf::Bridge) && !blast_crater {
                continue;
            }
            if rubble && obj.is_kind_of(KindOf::Structure) && !blast_crater {
                if let Some((a, b)) = self
                    .grid
                    .classify_object_footprint(obj, true, ground_source)
                {
                    PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, a);
                    PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, b);
                    did = true;
                }
                continue;
            }
            if !obj.is_alive() && !blast_crater {
                continue;
            }
            if let Some((a, b)) = self
                .grid
                .classify_object_footprint(obj, false, ground_source)
            {
                PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, a);
                PathfindingGrid::expand_stamp_bounds(&mut lo, &mut hi, b);
                did = true;
            }
        }
        self.grid
            .restamp_permanent_blast_craters(&mut lo, &mut hi, &mut did);
        if did {
            self.grid.refresh_pinched_bounds(lo, hi);
        }
        // C++ newMap/classifyMap: calculateZones now, clearing any pending recalculation.
        self.grid.rebuild_path_zones();
        self.path_schedule.clear_zone_deadline();
        self.sync_wall_pieces_from_objects(objects, wall_height);
    }

    /// Player.cpp1653 removes the old scaffold footprint before re-admission.
    pub(crate) fn refresh_completed_structure_footprint(
        &mut self,
        object: &Object,
        ground_source: &PathfindingGround<'_>,
    ) {
        self.unclassify_and_pinch_object(object, ground_source);
        self.classify_and_pinch_object(object, ground_source);
    }

    pub(in crate::game_logic) fn unclassify_and_pinch_object(
        &mut self,
        object: &Object,
        ground_source: &PathfindingGround<'_>,
    ) {
        if let Some((lo, hi)) = self.grid.classify_object_footprint_change(
            object,
            false,
            ground_source,
            false,
        ) {
            self.grid.refresh_pinched_bounds(lo, hi);
            self.mark_zones_dirty();
        }
    }

    /// Incremental leftover classify + pinch for one live structure (dozer place).
    pub fn classify_and_pinch_object(
        &mut self,
        obj: &Object,
        ground_source: &PathfindingGround<'_>,
    ) {
        if let Some((lo, hi)) = self.grid.classify_object_footprint(
            obj,
            PathfindingGrid::object_is_pathfind_rubble(obj),
            ground_source,
        ) {
            self.grid.refresh_pinched_bounds(lo, hi);
            // C++ internal_classifyObjectFootprint: markZonesDirty; existing
            // cells keep their zone until processPathfindQueue recalculates.
            self.mark_zones_dirty();
        }
    }

    /// C++ `Pathfinder::createAWallFromMyFootprint` — trains are mobile vehicles.
    pub fn create_wall_from_object(&mut self, obj: &Object) {
        if self.grid.create_wall_from_object(obj).is_some() {
            self.mark_zones_dirty();
        }
    }

    /// C++ `Pathfinder::removeWallFromMyFootprint`.
    pub fn remove_wall_from_object(&mut self, obj: &Object) {
        if self.grid.remove_wall_from_object(obj).is_some() {
            self.mark_zones_dirty();
        }
    }

    /// C++ `Pathfinder::addWallPiece` from a live host object.
    pub fn add_wall_piece_from_object(&mut self, obj: &Object, wall_height: f32) {
        // CPP wall elevation is the admitted AIData value, including zero;
        // the object's geometry controls its footprint, not this layer height.
        if self.grid.wall_height <= 0.0 {
            self.grid.wall_height = wall_height;
        }
        let piece = Self::live_wall_piece(obj);
        self.grid.add_wall_piece(
            piece.id,
            obj.get_position(),
            piece.orientation,
            piece.major,
            piece.minor,
        );
    }

    fn live_wall_piece(obj: &Object) -> HostWallPiece {
        let geom = obj.geometry_info();
        let major = if geom.authored && geom.major_radius > 0.0 {
            geom.major_radius
        } else {
            obj.selection_radius.max(1.0)
        };
        let minor = if geom.authored {
            if matches!(geom.geom_type, crate::game_logic::HostGeometryType::Sphere) {
                major
            } else {
                geom.minor_radius.max(0.1)
            }
        } else {
            major
        };
        HostWallPiece::new(obj.id.0, obj.get_position(), obj.get_orientation(), major, minor)
    }

    pub fn remove_wall_piece(&mut self, id: ObjectId) {
        self.grid.remove_wall_piece(id.0);
    }

    pub(crate) fn unregister_wall_piece(&mut self, id: ObjectId) {
        self.grid.unregister_wall_piece(id.0);
    }

    pub(crate) fn retire_detached_wall_piece(&mut self, object: &Object) {
        if !object.is_kind_of(KindOf::WalkOnTopOfWall) {
            return;
        }
        // The destructor cannot look up this ID. Ignore all remaining
        // registrations for the retired ID, even in older queued saves.
        self.grid.wall_pieces.retain(|piece| piece.id != object.id.0);
        if Self::participates_in_wall_footprint_removal(object) && self.grid.wall_cells.bounds().is_some() {
            self.reclassify_wall_after_footprint_removal();
        }
    }

    fn participates_in_wall_footprint_removal(object: &Object) -> bool {
        let fence = object.thing().template.fence_width > 0.0
            && !object.is_kind_of(KindOf::DefensiveWall);
        object.is_kind_of(KindOf::WalkOnTopOfWall)
            && !fence
            && !object.is_kind_of(KindOf::Mine)
            && !object.is_kind_of(KindOf::Projectile)
            && !object.is_kind_of(KindOf::BridgeTower)
            && !object.is_kind_of(KindOf::BlastCrater)
    }

    /// C++ AIPathfind.cpp:4126 removes membership before falling damage.
    /// The live object remains addressable until the Player callback returns.
    pub(crate) fn begin_live_wall_footprint_removal(&mut self, wall: &Object) -> bool {
        if self.grid.wall_cells.bounds().is_none() || !Self::participates_in_wall_footprint_removal(wall) {
            return false;
        }
        self.grid.wall_pieces.retain(|piece| piece.id != wall.id.0);
        true
    }

    pub(crate) fn live_wall_footprint_contains(wall: &Object, position: Vec3) -> bool {
        PathfindingGrid::wall_piece_contains(&Self::live_wall_piece(wall), position.x, position.z)
    }

    pub(crate) fn reclassify_wall_after_footprint_removal(&mut self) {
        self.grid.classify_wall_layer();
    }

    pub fn is_point_on_wall(&self, pos: Vec3) -> bool {
        self.grid.is_point_on_wall(pos)
    }

    pub fn set_wall_height(&mut self, h: f32) {
        self.grid.set_wall_height(h);
    }

    pub fn wall_height(&self) -> f32 {
        self.grid.wall_height()
    }

    /// Rebuild wall pieces from live `WALK_ON_TOP_OF_WALL` objects.
    pub fn sync_wall_pieces_from_objects(&mut self, objects: HostObjectRead<'_>, wall_height: f32) {
        if self.grid.wall_cells.bounds().is_some() {
            self.crate_astar = None;
        }
        self.grid.wall_pieces.clear();
        self.grid.wall_cells.clear();
        for obj in objects.registered_values() {
            if obj.is_alive() && obj.is_kind_of(KindOf::WalkOnTopOfWall) {
                self.add_wall_piece_from_object(obj, wall_height);
            }
        }
        if !self.grid.wall_map_initialized {
            self.grid.allocate_and_classify_wall_layer();
            self.grid.wall_map_initialized = true;
        } else {
            self.grid.classify_wall_layer();
        }
        if self.grid.wall_pieces.is_empty() {
            self.grid.terrain_gen = self.grid.terrain_gen.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod system_requests_opt_tests {
    use super::*;

    #[test]
    fn sync_crate_astar_updates_ground_in_place_and_resets_after_direct_bridge_clear() {
        let mut sys = PathfindingSystem::new(160.0, 160.0);
        let obs = GridPos::new(5, 5);
        sys.grid
            .set_cell_obstacle_owned(obs, true, true, 42, None, None);
        sys.sync_crate_astar();

        let coord = GridCoord::new(obs.x, obs.y);
        let probe_zone = GridCoord::new(0, 0);
        {
            let finder = &mut sys.crate_astar.as_mut().expect("synced").finder;
            assert_eq!(
                finder.get_cell_type(coord),
                Some(PathfindCellType::Obstacle)
            );
            assert_eq!(finder.get_cell_obstacle_id(coord), Some(42));
            assert!(finder.is_obstacle_fence(coord));
            assert!(finder.is_obstacle_transparent(coord));
            finder.set_zone_passable(probe_zone, false);
            assert!(!finder.is_zone_passable(probe_zone));
        }

        // Spurious terrain_gen bump with no cell changes syncs in place (no reset).
        sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
        sys.sync_crate_astar();
        assert!(
            !sys.crate_astar
                .as_ref()
                .expect("synced")
                .finder
                .is_zone_passable(probe_zone)
        );

        // Transition Obstacle -> Water clears stale obstacle metadata in place.
        sys.grid.set_cell_type(obs, PathfindCellType::Water);
        sys.sync_crate_astar();
        let finder = &sys.crate_astar.as_ref().expect("synced").finder;
        assert_eq!(finder.get_cell_type(coord), Some(PathfindCellType::Water));
        assert_eq!(finder.get_cell_obstacle_id(coord), None);
        assert!(!finder.is_obstacle_fence(coord));
        assert!(!finder.is_obstacle_transparent(coord));
        assert!(!finder.is_zone_passable(probe_zone));

        // Transition Water -> Clear stays in place.
        sys.grid.set_cell_type(obs, PathfindCellType::Clear);
        sys.sync_crate_astar();
        let finder = &sys.crate_astar.as_ref().expect("synced").finder;
        assert_eq!(finder.get_cell_type(coord), Some(PathfindCellType::Clear));
        assert!(!finder.is_zone_passable(probe_zone));

        // Direct bridge clear on `grid` must trigger a clean reset without stale connect layers.
        let mut deck = HostBridgeLayer {
            id: 2,
            from_left: Vec3::new(30.0, 20.0, 30.0),
            from_right: Vec3::new(50.0, 20.0, 30.0),
            to_left: Vec3::new(30.0, 20.0, 70.0),
            to_right: Vec3::new(50.0, 20.0, 70.0),
            cells: HashMap::new(),
            destroyed: false,
            object_id: 0,
            ground_connect_cells: vec![(3, 3)],
        };
        deck.cells.insert(
            (3, 3),
            (PathfindCellType::Clear, PathfindLayerEnum::Ground as u8),
        );
        sys.grid.bridge_layers.push(deck);
        let connect_idx = sys.grid.bit_index(GridPos::new(3, 3)).expect("valid");
        sys.grid.ground_connect[connect_idx] = 2;
        sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
        sys.sync_crate_astar();
        assert_eq!(
            sys.crate_astar
                .as_ref()
                .expect("synced")
                .finder
                .get_cell_connect_layer(GridCoord::new(3, 3)),
            Some(PathfindLayerEnum::Top)
        );

        sys.grid.bridge_layers.clear();
        sys.grid.ground_connect[connect_idx] = 0;
        sys.grid.terrain_gen = sys.grid.terrain_gen.wrapping_add(1);
        sys.sync_crate_astar();
        let finder = &sys.crate_astar.as_ref().expect("synced").finder;
        assert_eq!(
            finder.get_cell_connect_layer(GridCoord::new(3, 3)),
            Some(PathfindLayerEnum::Invalid)
        );
        assert!(finder.is_zone_passable(probe_zone));
    }

    #[test]
    fn collapse_spill_preserves_the_next_house_and_the_river() {
        let mut grid = PathfindingGrid::new(150., 150., 10.);
        let house = GridPos::new(4, 5);
        let river = GridPos::new(6, 5);
        let road = GridPos::new(5, 5);
        grid.set_cell_obstacle_owned(house, false, false, 48, None, None);
        grid.set_cell_type(river, PathfindCellType::Water);
        grid.stamp_rubble_footprint(road, 2);
        assert_eq!(grid.cell_type(road), PathfindCellType::Rubble);
        assert_eq!(grid.cell_type(river), PathfindCellType::Water);
        assert_eq!(grid.obstacle_owner(house).unwrap().0, 48);
    }

    #[test]
    fn collapse_blocks_ground_routes_until_excavated_without_overwriting_static_terrain() {
        use generals_sim::environment::landscape::{Deposit, Ground};
        let mut sys = PathfindingSystem::new(200., 200.);
        sys.set_pathfind_cells_per_frame(10000);
        let start = Vec3::new(15., 0., 75.);
        let goal = Vec3::new(145., 0., 75.);
        let p = sys.grid.world_to_grid(Vec3::new(75., 0., 75.));
        let spot = glam::Vec2::splat(72.);
        let mut field = Ground::default();
        let mask = sys.grid.export_static_block_mask();
        field.deposit(spot, Deposit::Debris, 8.);
        sys.grid.observe_landscape(&field);
        let gen_before = sys.grid.terrain_gen;
        sys.grid.observe_landscape(&field);
        assert_eq!(gen_before, sys.grid.terrain_gen);
        assert_eq!(mask, sys.grid.export_static_block_mask());
        assert!(sys.grid.solid_contact(start, goal, true).is_some());
        assert!(!sys.grid.cell_passable_for(p, SURFACE_GROUND, true));
        let objects = HostObjectStore::new();
        let route = sys
            .find_path_ex_surfaces(
                start,
                goal,
                objects.read(),
                false,
                SURFACE_GROUND,
                false,
                None,
                &PathfindingGround::Flat(0.),
            )
            .unwrap();
        assert!(route.iter().any(|q| (q.z - 75.).abs() > 9.), "{route:?}");
        sys.sync_crate_astar();
        let coord = GridCoord::new(p.x, p.y);
        assert_eq!(
            sys.crate_astar
                .as_ref()
                .unwrap()
                .finder
                .get_cell_type(coord),
            Some(PathfindCellType::Impassable)
        );
        let mut overpass = sys.grid.clone();
        overpass.stamp_bridge_deck(
            Vec3::new(50., 20., 40.),
            Vec3::new(100., 20., 40.),
            Vec3::new(50., 20., 110.),
            Vec3::new(100., 20., 110.),
            false,
            &PathfindingGround::Flat(0.),
        );
        let deck = PathfindLayerEnum::from_u32(overpass.first_bridge_layer_id().unwrap() as u32);
        assert_eq!(
            overpass.layer_cell_type(deck as u8, p),
            Some(PathfindCellType::Clear)
        );
        assert!(overpass.cell_passable_for_layer(p, deck, SURFACE_GROUND, false));
        field.excavate(spot, 20., 4., |_| {
            Some(generals_sim::material::Material::Concrete)
        });
        sys.grid.observe_landscape(&field);
        assert!(sys.grid.cell_passable_for(p, SURFACE_GROUND, false));
        assert!(sys.grid.solid_contact(start, goal, false).is_none());
        sys.sync_crate_astar();
        assert_eq!(
            sys.crate_astar
                .as_ref()
                .unwrap()
                .finder
                .get_cell_type(coord),
            Some(PathfindCellType::Clear)
        );
    }

    #[test]
    fn hazard_field_bends_a_route_without_blocking_the_goal_or_bridge() {
        use generals_sim::environment::landscape::{Deposit, Ground};
        let mut sys = PathfindingSystem::new(200., 200.);
        sys.set_pathfind_cells_per_frame(10000);
        let objects = HostObjectStore::new();
        let start = Vec3::new(15., 0., 75.);
        let goal = Vec3::new(145., 0., 75.);
        let mut field = Ground::default();
        field.deposit(glam::Vec2::splat(72.), Deposit::Heat, 4.);
        sys.grid.observe_landscape(&field);
        let p = sys.grid.world_to_grid(Vec3::new(75., 0., 75.));
        assert!(sys.grid.hazard_cost(p, PathfindLayerEnum::Ground, false) > 0);
        assert_eq!(
            sys.grid.hazard_cost(p, PathfindLayerEnum::Bridge1, false),
            0
        );
        let mut find = |end| {
            sys.find_path_ex_surfaces(
                start,
                end,
                objects.read(),
                false,
                SURFACE_GROUND,
                false,
                None,
                &PathfindingGround::Flat(0.),
            )
            .unwrap()
        };
        let route = find(goal);
        assert!(route.iter().any(|p| (p.z - 75.).abs() > 9.), "{route:?}");
        let target = Vec3::new(75., 0., 75.);
        assert!(find(target).last().unwrap().distance(target) < 8.);
    }

    #[test]
    fn clear_ground_line_bypass_returns_route_and_charges_two_cells() {
        let mut sys = PathfindingSystem::new(200.0, 200.0);
        let objects = HostObjectStore::new();
        sys.set_pathfind_cells_per_frame(1000);
        let route = sys
            .find_path_ex_surfaces(
                Vec3::new(15.0, 0.0, 15.0),
                Vec3::new(125.0, 0.0, 65.0),
                objects.read(),
                false,
                SURFACE_GROUND,
                false,
                None,
                &PathfindingGround::Flat(0.0),
            )
            .expect("open ground route");
        assert!(route.len() >= 2);
        assert!(!route.blocked_by_ally);
        assert_eq!(sys.cumulative_cells_allocated(), 2);
    }

    #[test]
    fn unlayered_occupied_goal_rejects_early_without_charging_astar() {
        let mut sys = PathfindingSystem::new(200.0, 200.0);
        let mut mover_t = ThingTemplate::new("FastMover");
        mover_t.add_kind_of(KindOf::Vehicle);
        let mut mover = Object::new(mover_t, ObjectId(1), Team::USA);
        mover.set_position(Vec3::new(15.0, 0.0, 15.0));
        mover.owner_player_id = Some(0);
        mover.locomotor_surfaces = SURFACE_GROUND;

        let mut enemy_t = ThingTemplate::new("BlockingEnemy");
        enemy_t.add_kind_of(KindOf::Vehicle);
        let mut enemy = Object::new(enemy_t, ObjectId(2), Team::GLA);
        let goal_pos = Vec3::new(85.0, 0.0, 15.0);
        enemy.set_position(goal_pos);
        enemy.owner_player_id = Some(1);
        enemy.locomotor_surfaces = SURFACE_GROUND;

        let mut objects = HostObjectStore::new();
        objects.admit(mover.id, mover);
        objects.admit(enemy.id, enemy);

        let enemy_fp = sys
            .grid
            .path_position_footprint(objects.read().lookup(&ObjectId(2)).unwrap());
        sys.grid
            .update_path_position_cell(&enemy_fp, (-1, -1), goal_pos);
        sys.grid.update_path_goal_cell(PathGoalUpdate {
            unit_id: 2,
            radius: 0.0,
            old_cell: (-1, -1),
            old_layer: PathfindLayerEnum::Ground as u8,
            new_layer: PathfindLayerEnum::Ground as u8,
            new_on_ground: true,
            goal: goal_pos,
        });

        sys.set_adjust_goal(false);
        let route = sys.find_path_ex_surfaces(
            Vec3::new(15.0, 0.0, 15.0),
            goal_pos,
            objects.read(),
            false,
            SURFACE_GROUND,
            false,
            Some(ObjectId(1)),
            &PathfindingGround::Flat(0.0),
        );
        assert!(route.is_none());
        assert_eq!(sys.cumulative_cells_allocated(), 0);
    }

    #[test]
    fn footprint_sample_cache_roundtrips_encoded_costs_and_flags() {
        let mut sys = PathfindingSystem::new(160.0, 160.0);
        let mut mover_t = ThingTemplate::new("CacheMover");
        mover_t.add_kind_of(KindOf::Vehicle);
        let mover = Object::new(mover_t, ObjectId(1), Team::USA);
        let mut ally_t = ThingTemplate::new("CacheAlly");
        ally_t.add_kind_of(KindOf::Vehicle);
        let ally = Object::new(ally_t, ObjectId(2), Team::USA);
        let mut enemy_t = ThingTemplate::new("CacheEnemy");
        enemy_t.add_kind_of(KindOf::Vehicle);
        let enemy = Object::new(enemy_t, ObjectId(3), Team::GLA);
        let mut objects = HostObjectStore::new();
        objects.admit(mover.id, mover);
        objects.admit(ally.id, ally);
        objects.admit(enemy.id, enemy);

        let ally_pos = Vec3::new(45.0, 0.0, 45.0);
        let ally_fp = sys
            .grid
            .path_position_footprint(objects.read().lookup(&ObjectId(2)).unwrap());
        sys.grid
            .update_path_position_cell(&ally_fp, (-1, -1), ally_pos);
        sys.grid.update_path_goal_cell(PathGoalUpdate {
            unit_id: 2,
            radius: 0.0,
            old_cell: (-1, -1),
            old_layer: PathfindLayerEnum::Ground as u8,
            new_layer: PathfindLayerEnum::Ground as u8,
            new_on_ground: true,
            goal: ally_pos,
        });
        let enemy_pos = Vec3::new(65.0, 0.0, 45.0);
        let enemy_fp = sys
            .grid
            .path_position_footprint(objects.read().lookup(&ObjectId(3)).unwrap());
        sys.grid
            .update_path_position_cell(&enemy_fp, (-1, -1), enemy_pos);
        sys.grid.update_path_goal_cell(PathGoalUpdate {
            unit_id: 3,
            radius: 0.0,
            old_cell: (-1, -1),
            old_layer: PathfindLayerEnum::Ground as u8,
            new_layer: PathfindLayerEnum::Ground as u8,
            new_on_ground: true,
            goal: enemy_pos,
        });
        sys.grid
            .bind_query_occupants(objects.read(), Some(ObjectId(1)));

        let fp = MovementFootprint {
            mover: ObjectId(1),
            start: GridPos::new(1, 1),
            radius: 0,
            center_in_cell: true,
            is_infantry: false,
        };
        let cache = FootprintSampleCache::new();
        let ally_c = GridCoord::new(4, 4);
        assert_eq!(
            cache.sample(Some(&fp), &sys.grid, ally_c, PathfindLayerEnum::Ground),
            Some((3 * COST_DIAGONAL as i32, true, false))
        );
        assert_eq!(
            cache.sample(Some(&fp), &sys.grid, ally_c, PathfindLayerEnum::Ground),
            Some((3 * COST_DIAGONAL as i32, true, false))
        );
        let enemy_c = GridCoord::new(6, 4);
        assert_eq!(
            cache.sample(Some(&fp), &sys.grid, enemy_c, PathfindLayerEnum::Ground),
            Some((0, false, true))
        );
        assert_eq!(
            cache.sample(Some(&fp), &sys.grid, enemy_c, PathfindLayerEnum::Ground),
            Some((0, false, true))
        );
        let clear_c = GridCoord::new(2, 2);
        assert_eq!(
            cache.sample(Some(&fp), &sys.grid, clear_c, PathfindLayerEnum::Ground),
            Some((0, false, false))
        );
        assert_eq!(
            cache.sample(
                Some(&fp),
                &sys.grid,
                GridCoord::new(40_000, 0),
                PathfindLayerEnum::Ground
            ),
            Some((0, false, true))
        );
    }
}
