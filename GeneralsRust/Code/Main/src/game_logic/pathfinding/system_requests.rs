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

mod endpoints;
mod obstacles;
mod visibility;

use endpoints::{Admission, Endpoints, RouteRequest};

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
            self.seeker_wings = matches!(o.motion.locomotor.loco_appearance, LocomotorAppearance::Wings);
            self.seeker_id = Some(o.id);
            self.seeker_team = Some(o.team);
            self.seeker_crusher_level = o.motion.collision.crusher_level;
            self.seeker_is_dozer = o.is_kind_of(KindOf::Dozer);
            self.seeker_downhill_only = o.motion.locomotor.downhill_only;
            self.seeker_can_path_through_units = o.motion.collision.can_path_through_units;
            // C++ checkForMovement reads this from the receiving AI, while
            // Pathfinder::m_ignoreObstacleID independently controls terrain.
            self.grid.query_ignore_unit_id = o.motion.blocking.ignored_obstacle_id.map_or(0, |id| id.0);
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
        mover: &Object,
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
            let lane = (mover.id.0.wrapping_mul(0x9E37_79B1) >> 29) as f32 * gap * 0.6;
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
            let mut lane_route = PathRoute::from_points_with_layer(points, |_| ground as u8);
            // Lane offsets change positions, but walkers can still round generated
            // bends. Keep the end pinned in case another player waypoint follows.
            if self.grid.courtesy
                && self.seeker_is_infantry
                && !crate::game_logic::elbow_room::reserved_leg(mover)
            {
                let bends = route.iter_from_raw(Some(0)).take(route.len() - 1);
                for (i, (_, node)) in bends.enumerate() {
                    lane_route.set_node_can_optimize(i, node.can_optimize);
                }
            }
            route = lane_route;
        }
        route.blocked_by_ally = blocked;
        Some(route)
    }

    /// Searches currently shared by crowds.
    pub fn crowd_routes(&self) -> usize {
        self.crowd.len()
    }

    /// C++ `Pathfinder::findPath` via crate A* after hierarchical zone-block prune.
    /// Tries a clear line and shared routes first, then the layered search.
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
        let request = RouteRequest {
            from_pos, surfaces, is_crusher, crusher_level, start_layer, dest_layer,
        };
        let Endpoints { start, goal, start_obstacle, ignore_id, ignored_goal, both_ground } =
            match self.admit_route(request, start, goal, ground_source)? {
                Admission::Arrived(route) => return Some(route),
                Admission::Search(endpoints) => endpoints,
            };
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
        let ground_goal_isolated_from_elevated = both_ground
            && !self.grid.has_elevated_layer_near(goal);
        // Mirror `AStarPathfinder`'s unlayered occupied-goal rejection before
        // running hierarchical zone pruning or allocating `ignore_cells`.
        if ground_goal_isolated_from_elevated
            && !start_obstacle
            && !ignored_goal
            && samples
                .sample(footprint, &self.grid, goal_c, PathfindLayerEnum::Ground)
                .is_some_and(|(_, _, invalid)| invalid)
        {
            return None;
        }
        let seed_line = !start_obstacle && !downhill_only;
        if seed_line
            && self.crate_astar.is_some()
            && both_ground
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
            && both_ground
            && start_layer == PathfindLayerEnum::Ground
            && dest_layer == PathfindLayerEnum::Ground
            && ignore_id.is_none()
            && !self.seeker_is_dozer
            // Someone stuck needs their own way round whatever is in it.
            && let Some(id) = seeker_id
            && let Some(mover) = objects.lookup(&id).filter(|unit| !unit.motion.blocking.is_blocked_and_stuck)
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
                    &cells, mover, from_pos, surfaces, is_crusher, crusher_level,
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
            let cache = has_jumps.then(|| self.bridge_jumps_cache.borrow());
            let jumps = cache.as_deref()
                .and_then(|entry| entry.as_ref())
                .map_or(&[][..], |(_, cached)| cached.as_slice());
            crate_pf.finder.apply_hierarchical_zone_prune_ex(
                start_c, goal_c, surfaces, is_crusher, jumps, false, true, human_extent,
            );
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
        // A closest-path fallback belongs to the caller. Retrying from here
        // would recurse indefinitely for a target sealed behind structures.
        exact_path.map(|cells| self.route_from_search(request, &cells, ground_source))
    }

    /// Queue an actor ID and its transitional route for later resolution.
    /// A replacement order keeps its position even during a burst of group moves.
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

}

#[cfg(test)]
mod crowd_lane_tests;

#[cfg(test)]
mod system_requests_opt_tests;
