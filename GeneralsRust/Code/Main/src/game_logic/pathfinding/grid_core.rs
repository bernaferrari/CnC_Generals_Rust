use generals_game_domain::math::PortableMath as _;
use game_engine::base_type::{real_to_int_ceil, real_to_int_floor};
use super::*;

/// One lookup covers 8x8 landscape samples. The presence mask invalidates
/// old values without clearing or allocating 64 cost records per observation.
#[derive(Clone, Debug, Default)]
pub(super) struct ExposureMap {
    index: game_engine::common::fast_hash::FxHashMap<(i32, i32), usize>,
    pages: Vec<ExposurePage>,
    occupied: usize,
    hazardous: usize,
    observer: Observer,
}

// A cloned grid cannot acknowledge changes on behalf of its source.
#[derive(Debug, Default)]
struct Observer(std::sync::Arc<()>);

impl Clone for Observer {
    fn clone(&self) -> Self { Self::default() }
}

#[derive(Clone, Debug)]
struct ExposurePage {
    present: u64,
    harmful: [u64; 2],
    costs: [[u16; 3]; 64],
}

impl ExposureMap {
    fn clear(&mut self) {
        self.index.clear();
        self.occupied = 0;
        self.hazardous = 0;
    }

    fn is_empty(&self) -> bool {
        self.occupied == 0
    }

    fn slot(x: i32, z: i32) -> usize {
        ((z & 7) * 8 + (x & 7)) as usize
    }

    fn insert(&mut self, (x, z): (i32, i32), costs: [u16; 3]) {
        let next = self.index.len();
        let page = *self.index.entry((x >> 3, z >> 3)).or_insert(next);
        if page == next {
            if next == self.pages.len() {
                self.pages.push(ExposurePage { present: 0, harmful: [0; 2], costs: [[0; 3]; 64] });
            }
            self.pages[page].present = 0;
            self.pages[page].harmful = [0; 2];
        }
        let page = &mut self.pages[page];
        let slot = Self::slot(x, z);
        let bit = 1 << slot;
        // Track the last live cost and hazard without rescanning old pages.
        self.occupied -= usize::from(page.present & bit != 0);
        self.hazardous -= usize::from((page.harmful[0] | page.harmful[1]) & bit != 0);
        if costs != [0; 3] {
            self.occupied += 1;
            page.present |= bit;
        } else {
            page.present &= !bit;
        }
        self.hazardous += usize::from(costs[0] != 0 || costs[1] != 0);
        for (mask, cost) in page.harmful.iter_mut().zip(costs) {
            if cost != 0 {
                *mask |= bit;
            } else {
                *mask &= !bit;
            }
        }
        page.costs[slot] = costs;
    }

    fn get(&self, x: i32, z: i32) -> [u16; 3] {
        let Some(&index) = self.index.get(&(x >> 3, z >> 3)) else { return [0; 3] };
        let page = &self.pages[index];
        let slot = Self::slot(x, z);
        if page.present & (1 << slot) != 0 { page.costs[slot] } else { [0; 3] }
    }

    // The line walker never leaves its endpoint rectangle. Avoid cell-by-cell
    // sampling between distant fires, even inside the global affected bounds.
    fn may_cross(&self, a: glam::IVec2, b: glam::IVec2, foot: bool) -> bool {
        let lo = a.min(b);
        let hi = a.max(b);
        let x0 = lo.x >> 3;
        let x1 = hi.x >> 3;
        let z0 = lo.y >> 3;
        let z1 = hi.y >> 3;
        if (x1 - x0 + 1) as i64 * (z1 - z0 + 1) as i64 > 16 {
            return true;
        }
        for z in z0..=z1 {
            let bottom = (lo.y - (z << 3)).max(0) * 8;
            let top = (hi.y - (z << 3)).min(7) * 8;
            let rows = (u64::MAX << bottom) & (u64::MAX >> (56 - top));
            for x in x0..=x1 {
                let Some(&index) = self.index.get(&(x, z)) else { continue };
                let left = (lo.x - (x << 3)).max(0);
                let right = (hi.x - (x << 3)).min(7);
                let columns = ((255u64 << left) & (255u64 >> (7 - right))) * 0x0101_0101_0101_0101;
                if self.pages[index].harmful[foot as usize] & rows & columns != 0 {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
#[test]
fn exposure_pages_follow_local_changes_and_observer_replacement() {
    use generals_sim::environment::landscape::Ground;
    let mut field = Ground::default();
    let mut grid = PathfindingGrid::new(512., 512., 8.);
    let p = glam::Vec2::splat(24.);
    grid.refresh_landscape(&mut field);
    field.wet(p, 1.);
    field.wet(p, 1.);
    grid.refresh_landscape(&mut field);
    assert!(grid.has_hazards());
    let mut other = grid.clone();
    field.evaporate(p, 100.);
    other.refresh_landscape(&mut field);
    assert!(!other.has_hazards());
    grid.refresh_landscape(&mut field);
    assert!(!grid.has_hazards());
    field.burn(p, 2.);
    grid.refresh_landscape(&mut field);
    assert!(grid.has_hazards());
    grid.refresh_landscape(&mut Ground::default());
    assert!(!grid.has_hazards());
}

#[cfg(test)]
#[test]
fn exposure_pages_cover_signed_edges_and_clear_reused_costs() {
    let mut pages = ExposureMap::default();
    for x in -9..=9 {
        for z in -9..=9 {
            pages.clear();
            pages.insert((x, z), [0, 11, 3]);
            assert_eq!(pages.get(x, z), [0, 11, 3]);
            assert_eq!(pages.get(x, z - 1), [0; 3]);
            let here = glam::IVec2::new(x, z);
            for offset in [glam::IVec2::new(7, -8), glam::IVec2::new(-8, 7), glam::IVec2::ZERO] {
                assert!(pages.may_cross(here + offset, here - offset, true));
                assert!(!pages.may_cross(here - offset, here + offset, false));
            }
            assert!(!pages.may_cross(here + glam::IVec2::X, here + glam::IVec2::ONE, true));
            pages.insert((x, z), [7, 11, 3]);
            assert_eq!(pages.hazardous, 1);
            pages.insert((x, z), [0, 0, 3]);
            assert_eq!(pages.hazardous, 0);
            assert!(!pages.is_empty());
            pages.insert((x, z), [0; 3]);
            assert!(pages.is_empty());
        }
    }
}

impl PathfindingGrid {
    pub fn new(world_width: f32, world_height: f32, grid_size: f32) -> Self {
        Self::new_with_origin(Vec3::ZERO, world_width, world_height, grid_size)
    }

    pub fn new_with_origin(
        origin: Vec3,
        world_width: f32,
        world_height: f32,
        grid_size: f32,
    ) -> Self {
        let width = (world_width / grid_size).ceil() as i32;
        let height = (world_height / grid_size).ceil() as i32;
        let cells = (width.max(0) as usize).saturating_mul(height.max(0) as usize);
        let words = cells.div_ceil(64);
        Self {
            width,
            height,
            grid_size,
            origin,
            exposure: Default::default(),
            exposure_bounds: None,
            blocked_bits: vec![0u64; words],
            explicit_dynamic_bits: vec![0u64; words],
            cell_types: vec![PathfindCellType::Clear as u8; cells],
            pinched_bits: vec![0u64; words],
            terrain_zones: vec![0u16; cells],
            occ_goal_unit: vec![0u32; cells],
            occ_pos_unit: vec![0u32; cells],
            occupant_slots: Default::default(),
            occ_goal_aircraft: vec![0u32; cells],
            fence_bits: vec![0u64; words],
            transparent_bits: vec![0u64; words],
            path_zones: vec![0u16; cells],
            path_zone_equiv: Vec::new(),
            ground_water_zones: Vec::new(),
            ground_cliff_zones: Vec::new(),
            ground_rubble_zones: Vec::new(),
            crusher_zones: Vec::new(),
            player_ally_masks: [0u16; 16],
            ground_connect: vec![0u8; cells],
            query_layer: PathfindLayerEnum::Ground as u8,
            query_seeker_id: 0,
            query_occupants_seeker: 0,
            query_seeker_infantry: false,
            query_ignore_unit_id: 0,
            courtesy: false,
            parked: Default::default(),
            departing: Vec::new(),
            query_check_for_aircraft: false,
            query_from: None,
            query_orig_dest: None,
            logical_extent_lo: GridPos::new(0, 0),
            logical_extent_hi: GridPos::new(
                ((world_width / grid_size).floor() as i32 - 1)
                    .min(width.saturating_sub(1))
                    .max(0),
                ((world_height / grid_size).floor() as i32 - 1)
                    .min(height.saturating_sub(1))
                    .max(0),
            ),
            world_extent_w: world_width,
            world_extent_h: world_height,
            query_is_human: false,
            occ_obstacle_id: vec![0u32; cells],
            obstacle_cells_by_id: Default::default(),
            occ_obstacle_owner: vec![0xFFu8; cells],
            occ_obstacle_team: vec![0xFFu8; cells],
            permanent_blast_crater_cells: HashSet::new(),
            bridge_layers: Vec::new(),
            flight_bridge_order: Vec::new(),
            layer_occ: HashMap::new(),
            wall_pieces: Vec::new(),
            wall_cells: WallCells::default(),
            wall_classified_as_bridge: false,
            wall_map_initialized: false,
            wall_height: 0.0,
            terrain_gen: 1,
            query_path_diameter: 1,
            query_is_crusher: false,
        }
    }

    /// C++ `processPathfindQueue` receives its driving terrain's active boundary
    /// (AIPathfind.cpp:5887-5897). Construction retains the declared grid extent.
    pub(crate) fn admit_logical_extent(&mut self, lo: Vec3, hi: Vec3) {
        let cell = self.grid_size.max(1.0);
        if hi.x <= lo.x || hi.z <= lo.z {
            return;
        }
        // Leftover/C++ terrain is XY; host grid is XZ with origin.
        // C++ REAL_TO_INT_FLOOR (AIPathfind.cpp:5891-5896).
        let mut lo_x = real_to_int_floor((lo.x - self.origin.x) / cell);
        let mut lo_y = real_to_int_floor((lo.z - self.origin.z) / cell);
        let mut hi_x = real_to_int_floor((hi.x - self.origin.x) / cell) - 1;
        let mut hi_y = real_to_int_floor((hi.z - self.origin.z) / cell) - 1;
        lo_x = lo_x.max(0);
        lo_y = lo_y.max(0);
        hi_x = hi_x.min(self.width.saturating_sub(1)).max(lo_x);
        hi_y = hi_y.min(self.height.saturating_sub(1)).max(lo_y);
        self.logical_extent_lo = GridPos::new(lo_x, lo_y);
        self.logical_extent_hi = GridPos::new(hi_x, hi_y);
    }

    #[inline]
    pub fn in_logical_extent(&self, cell: GridPos) -> bool {
        cell.x >= self.logical_extent_lo.x
            && cell.y >= self.logical_extent_lo.y
            && cell.x <= self.logical_extent_hi.x
            && cell.y <= self.logical_extent_hi.y
    }

    pub fn set_logical_extent(&mut self, lo: GridPos, hi: GridPos) {
        self.logical_extent_lo = lo;
        self.logical_extent_hi = hi;
    }

    pub fn set_query_is_human(&mut self, is_human: bool) {
        self.query_is_human = is_human;
    }

    /// C++ Player relationship ALLIES bits for occupancy crush-through.
    pub fn set_player_ally_masks(&mut self, masks: [u16; 16]) {
        self.player_ally_masks = masks;
    }

    #[inline]
    pub(super) fn ally_mask_for(&self, player: u32) -> u16 {
        self.player_ally_masks[player.min(15) as usize]
    }
    #[inline]
    pub(super) fn bit_index(&self, pos: GridPos) -> Option<usize> {
        if !self.is_valid_pos(pos) {
            return None;
        }
        Some(pos.y as usize * self.width as usize + pos.x as usize)
    }

    /// Last position owner on the ground layer, or zero when unoccupied.
    pub fn ground_position_unit(&self, pos: GridPos) -> u32 {
        self.bit_index(pos)
            .and_then(|idx| self.occ_pos_unit.get(idx).copied())
            .unwrap_or(0)
    }

    /// C++ `getCell(layer, x, y)->getPosUnit()`, resolving a missing layer
    /// cell to ground like `getCell`.
    pub fn position_unit_on_layer(&self, pos: GridPos, layer: PathfindLayerEnum) -> u32 {
        self.raw_occupancy_bits(pos, layer).pos_unit
    }

    /// C++ `getCell(layer, x, y)->getGoalUnit()`, with `getCell`'s ground fallback.
    pub fn goal_unit_on_layer(&self, pos: GridPos, layer: PathfindLayerEnum) -> u32 {
        self.raw_occupancy_bits(pos, layer).goal_unit
    }

    #[inline]
    pub(super) fn bit_test(bits: &[u64], idx: usize) -> bool {
        let w = idx >> 6;
        let b = idx & 63;
        bits.get(w)
            .map(|word| (word >> b) & 1 == 1)
            .unwrap_or(false)
    }

    #[inline]
    pub(super) fn bit_set(bits: &mut [u64], idx: usize, on: bool) {
        let w = idx >> 6;
        let b = idx & 63;
        if let Some(word) = bits.get_mut(w) {
            if on {
                *word |= 1u64 << b;
            } else {
                *word &= !(1u64 << b);
            }
        }
    }

    #[inline]
    pub fn is_valid_pos(&self, pos: GridPos) -> bool {
        pos.x >= 0 && pos.x < self.width && pos.y >= 0 && pos.y < self.height
    }

    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    #[inline]
    pub fn world_to_grid(&self, world_pos: Vec3) -> GridPos {
        // C++ Pathfinder::worldToGrid REAL_TO_INT truncate-toward-zero
        // (AIPathfind.h:856-858, BaseType.h:213). Host ground plane is XZ.
        GridPos {
            x: ((world_pos.x - self.origin.x) / self.grid_size) as i32,
            y: ((world_pos.z - self.origin.z) / self.grid_size) as i32,
        }
    }

    /// Pure grid geometry; no mutable terrain observation is needed for XZ-only work.
    pub(super) fn cell_corner_xz(&self, pos: GridPos) -> glam::Vec2 {
        glam::Vec2::new(
            self.origin.x + pos.x as f32 * self.grid_size,
            self.origin.z + pos.y as f32 * self.grid_size,
        )
    }

    pub fn grid_to_world(&self, pos: GridPos, ground_source: &PathfindingGround<'_>) -> Vec3 {
        let x = self.origin.x + pos.x as f32 * self.grid_size;
        let z = self.origin.z + pos.y as f32 * self.grid_size;
        Vec3::new(x, self.cell_world_height(pos, x, z, ground_source), z)
    }

    /// C++ `adjustCoordToCell` / `TerrainLogic::getLayerHeight` on a known layer.
    pub fn grid_to_world_on_layer(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let x = self.origin.x + pos.x as f32 * self.grid_size;
        let z = self.origin.z + pos.y as f32 * self.grid_size;
        Vec3::new(
            x,
            self.layer_world_height(pos, layer, x, z, ground_source),
            z,
        )
    }

    /// C++ `Pathfinder::adjustCoordToCell` (AIPathfind.cpp:8936-8946).
    /// Infantry / odd-diameter: cell center (+0.5). Vehicles / even: +0.05 inset.
    pub fn adjust_coord_to_cell(
        &self,
        pos: GridPos,
        center_in_cell: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let bias = if center_in_cell { 0.5 } else { 0.05 };
        let x = self.origin.x + (pos.x as f32 + bias) * self.grid_size;
        let z = self.origin.z + (pos.y as f32 + bias) * self.grid_size;
        Vec3::new(x, self.cell_world_height(pos, x, z, ground_source), z)
    }

    /// C++ `Pathfinder::snapPosition`: adjust this cell only. No neighbor walk.
    pub fn snap_position(
        &self,
        pos: Vec3,
        center_in_cell: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let mut adjust = pos;
        if !center_in_cell {
            let half = self.grid_size * 0.5;
            adjust.x += half;
            adjust.z += half;
        }
        let cell = self.world_to_grid(adjust);
        self.adjust_coord_to_cell_on_layer(
            cell,
            center_in_cell,
            PathfindLayerEnum::Ground,
            ground_source,
        )
    }

    /// C++ `adjustCoordToCell(..., LAYER_GROUND)`.
    pub fn adjust_coord_to_ground_cell(
        &self,
        pos: GridPos,
        center_in_cell: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        self.adjust_coord_to_cell_on_layer(
            pos,
            center_in_cell,
            PathfindLayerEnum::Ground,
            ground_source,
        )
    }

    pub fn adjust_coord_to_cell_on_layer(
        &self,
        pos: GridPos,
        center_in_cell: bool,
        layer: PathfindLayerEnum,
        ground_source: &PathfindingGround<'_>,
    ) -> Vec3 {
        let bias = if center_in_cell { 0.5 } else { 0.05 };
        let x = self.origin.x + (pos.x as f32 + bias) * self.grid_size;
        let z = self.origin.z + (pos.y as f32 + bias) * self.grid_size;
        Vec3::new(
            x,
            self.layer_world_height(pos, layer, x, z, ground_source),
            z,
        )
    }

    pub(super) fn cell_world_height(
        &self,
        pos: GridPos,
        x: f32,
        z: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> f32 {
        if !self.wall_classified_as_bridge
            && self.wall_cells.get(pos).is_some()
            && self.wall_height > 0.0
        {
            return self.wall_height;
        }
        if let Some(id) = self.host_deck_layer_at(pos) {
            return self.layer_world_height(
                pos,
                PathfindLayerEnum::from_u32(id as u32),
                x,
                z,
                ground_source,
            );
        }
        ground_source.height_at(Vec3::new(x, 0.0, z))
    }

    pub(super) fn layer_world_height(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        x: f32,
        z: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> f32 {
        let _ = pos;
        let location = Vec3::new(x, 0.0, z);
        self.layer_height_clipped(location, layer as u8, ground_source.height_at(location))
    }

    pub fn is_blocked(&self, pos: GridPos) -> bool {
        self.is_static_blocked(pos)
            || self.bit_index(pos).is_some_and(|idx| {
                Self::bit_test(&self.explicit_dynamic_bits, idx)
                    || (self.occ_pos_unit[idx] != 0
                        && self.occ_pos_unit[idx] != self.query_ignore_unit_id)
                    || (self.occ_goal_unit[idx] != 0
                        && self.occ_goal_unit[idx] != self.query_ignore_unit_id)
            })
    }

    pub fn is_static_blocked(&self, pos: GridPos) -> bool {
        let Some(idx) = self.bit_index(pos) else {
            return true;
        };
        self.base_blocked(idx)
    }

    fn base_blocked(&self, idx: usize) -> bool {
        Self::bit_test(&self.blocked_bits, idx)
            || matches!(
                self.base_cell_type(idx),
                PathfindCellType::Impassable
                    | PathfindCellType::Obstacle
                    | PathfindCellType::BridgeImpassable
            )
    }

    #[inline]
    pub(super) fn cell_type_at_index(&self, idx: usize) -> PathfindCellType {
        self.base_cell_type(idx)
    }

    #[inline]
    fn base_cell_type(&self, idx: usize) -> PathfindCellType {
        Self::decode_cell(self.cell_types.get(idx).copied().unwrap_or(0))
    }

    fn decode_cell(tag: u8) -> PathfindCellType {
        match tag {
            0x01 => PathfindCellType::Water,
            0x02 => PathfindCellType::Cliff,
            0x03 => PathfindCellType::Rubble,
            0x04 => PathfindCellType::Obstacle,
            0x05 => PathfindCellType::BridgeImpassable,
            0x06 => PathfindCellType::Impassable,
            _ => PathfindCellType::Clear,
        }
    }

    /// C++ PathfindCell::getType residual (AIPathfind.h:233-242).
    #[inline]
    pub fn cell_type(&self, pos: GridPos) -> PathfindCellType {
        match self.bit_index(pos) {
            Some(idx) => self.cell_type_at_index(idx),
            None => PathfindCellType::Impassable,
        }
    }

    /// Classify a cell without claiming full locomotor surfaces.
    /// Water/Cliff stay walk-costed (not hard-blocked); Impassable/Obstacle set bits.
    /// Fence/transparent bits are independent flags (C++ PathfindCellInfo).
    pub fn set_cell_type(&mut self, pos: GridPos, ty: PathfindCellType) {
        let Some(idx) = self.bit_index(pos) else {
            return;
        };
        if let Some(slot) = self.cell_types.get_mut(idx) {
            *slot = ty as u8;
        }
        let hard = matches!(
            ty,
            PathfindCellType::Impassable
                | PathfindCellType::Obstacle
                | PathfindCellType::BridgeImpassable
        );
        Self::bit_set(&mut self.blocked_bits, idx, hard);
        if !matches!(ty, PathfindCellType::Obstacle) {
            Self::bit_set(&mut self.fence_bits, idx, false);
            Self::bit_set(&mut self.transparent_bits, idx, false);
            self.set_obstacle_id(idx, 0);
            if let Some(slot) = self.occ_obstacle_owner.get_mut(idx) {
                *slot = 0xFF;
            }
            if let Some(slot) = self.occ_obstacle_team.get_mut(idx) {
                *slot = 0xFF;
            }
        }
        self.terrain_gen = self.terrain_gen.wrapping_add(1);
    }

    /// C++ `PathfindCell::setTypeAsObstacle(..., isFence)`.
    pub fn set_cell_obstacle(&mut self, pos: GridPos, is_fence: bool, is_transparent: bool) {
        self.set_cell_obstacle_owned(pos, is_fence, is_transparent, 0, None, None);
    }

    /// C++ `setTypeAsObstacle` + `getObstacleID` owner for dozerHack.
    pub fn set_cell_obstacle_owned(
        &mut self,
        pos: GridPos,
        is_fence: bool,
        is_transparent: bool,
        object_id: u32,
        owner_player: Option<u32>,
        team: Option<Team>,
    ) {
        self.set_cell_type(pos, PathfindCellType::Obstacle);
        let Some(idx) = self.bit_index(pos) else {
            return;
        };
        Self::bit_set(&mut self.fence_bits, idx, is_fence);
        Self::bit_set(&mut self.transparent_bits, idx, is_transparent);
        self.set_obstacle_id(idx, object_id);
        if let Some(slot) = self.occ_obstacle_owner.get_mut(idx) {
            *slot = owner_player
                .filter(|&p| p <= 15)
                .map(|p| p as u8)
                .unwrap_or(0xFF);
        }
        if let Some(slot) = self.occ_obstacle_team.get_mut(idx) {
            *slot = team.map(|t| t as u8).unwrap_or(0xFF);
        }
    }

    fn set_obstacle_id(&mut self, index: usize, id: u32) {
        let previous = std::mem::replace(&mut self.occ_obstacle_id[index], id);
        if previous == id {
            return;
        }
        if previous != 0 {
            let cells = self
                .obstacle_cells_by_id
                .get_mut(&previous)
                .expect("indexed obstacle owner");
            cells.remove(&index);
            if cells.is_empty() {
                self.obstacle_cells_by_id.remove(&previous);
            }
        }
        if id != 0 {
            self.obstacle_cells_by_id.entry(id).or_default().insert(index);
        }
    }

    pub(super) fn obstacle_cells_owned(&self, id: u32) -> impl Iterator<Item = GridPos> + '_ {
        self.obstacle_cells_by_id
            .get(&id)
            .into_iter()
            .flatten()
            .filter_map(|&index| {
                if self.cell_type_at_index(index) != PathfindCellType::Obstacle {
                    return None;
                }
                let width = self.width as usize;
                Some(GridPos::new((index % width) as i32, (index / width) as i32))
            })
    }

    /// C++ PathfindCell::setTypeAsObstacle keeps an existing obstacle (or
    /// rubble) instead of replacing its owner when footprints overlap.
    fn classify_obstacle_if_available(
        &mut self,
        pos: GridPos,
        is_fence: bool,
        is_transparent: bool,
        object_id: u32,
        owner_player: Option<u32>,
        team: Option<Team>,
        as_rubble: bool,
    ) -> bool {
        if !self.is_valid_pos(pos)
            || !matches!(
                self.cell_type(pos),
                PathfindCellType::Clear | PathfindCellType::Impassable
            )
        {
            return false;
        }
        if as_rubble {
            self.set_cell_type(pos, PathfindCellType::Rubble);
        } else {
            self.set_cell_obstacle_owned(
                pos,
                is_fence,
                is_transparent,
                object_id,
                owner_player,
                team,
            );
        }
        true
    }

    /// C++ `PathfindCell::removeObstacle` (AIPathfind.cpp:1473-1483).
    pub fn clear_cell_obstacle_owned(&mut self, pos: GridPos, object_id: u32) -> bool {
        if self.cell_type(pos) == PathfindCellType::Rubble {
            self.set_cell_type(pos, PathfindCellType::Clear);
        }
        let Some((id, _, _)) = self.obstacle_owner(pos) else {
            return false;
        };
        if id != object_id {
            return false;
        }
        self.set_cell_type(pos, PathfindCellType::Clear);
        true
    }

    pub(super) fn obstacle_owner(&self, pos: GridPos) -> Option<(u32, Option<u32>, Option<Team>)> {
        let idx = self.bit_index(pos)?;
        let id = *self.occ_obstacle_id.get(idx)?;
        if id == 0 {
            return None;
        }
        let owner = self
            .occ_obstacle_owner
            .get(idx)
            .copied()
            .and_then(|p| if p == 0xFF { None } else { Some(p as u32) });
        let team = self
            .occ_obstacle_team
            .get(idx)
            .copied()
            .and_then(|t| match t {
                0 => Some(Team::GLA),
                1 => Some(Team::USA),
                2 => Some(Team::China),
                3 => Some(Team::Neutral),
                _ => None,
            });
        Some((id, owner, team))
    }

    /// C++ `Pathfinder::validMovementPosition` / `isObstaclePresent`.
    /// A nonzero ignore id opens the cell only when it is `CELL_OBSTACLE` and that id owns it.
    pub fn valid_movement_position(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
        ignore_id: u32,
    ) -> bool {
        if ignore_id != 0
            && self.path_cell_on_layer(pos, layer).0 == PathfindLayerEnum::Ground
            && self.resolved_cell_type(layer, pos) == PathfindCellType::Obstacle
            && self
                .obstacle_owner(pos)
                .is_some_and(|(id, _, _)| id == ignore_id)
        {
            return true;
        }
        self.cell_passable_for_layer(pos, layer, surfaces, is_crusher)
    }
    #[inline]
    pub fn is_obstacle_fence(&self, pos: GridPos) -> bool {
        self.bit_index(pos)
            .is_some_and(|idx| Self::bit_test(&self.fence_bits, idx))
    }

    #[inline]
    pub(super) fn is_obstacle_fence_at_index(&self, idx: usize) -> bool {
        Self::bit_test(&self.fence_bits, idx)
    }

    pub fn is_obstacle_transparent(&self, pos: GridPos) -> bool {
        self.bit_index(pos)
            .is_some_and(|idx| Self::bit_test(&self.transparent_bits, idx))
    }

    /// C++ Pathfinder::isAttackViewBlockedByObstacle residual (static obstacles only).
    /// Bresenham walk from `from`→`to`; only CELL_OBSTACLE blocks, after identity
    /// / transparent / victim-cell skips. No Chebyshev-4 blind zone.
    pub fn is_attack_view_blocked_static(&self, from: Vec3, to: Vec3) -> bool {
        self.is_attack_view_blocked_static_ex(from, to, 0, &[])
    }

    /// C++ `attackBlockedByObstacleCallback` + leftover skip-3 / identity / victim-cell.
    pub(super) fn is_attack_view_blocked_static_ex(
        &self,
        from: Vec3,
        to: Vec3,
        mut skip_count: i32,
        skip_ids: &[u32],
    ) -> bool {
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        if start == goal {
            return false;
        }
        if start.manhattan_distance(goal) <= 1 {
            return false;
        }
        let victim_obs = self.obstacle_owner(goal).map(|(id, _, _)| id).unwrap_or(0);
        let mut x0 = start.x;
        let mut y0 = start.y;
        let x1 = goal.x;
        let y1 = goal.y;
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            let e2 = 2 * err;
            if e2 >= dy {
                if x0 == x1 {
                    break;
                }
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                if y0 == y1 {
                    break;
                }
                err += dx;
                y0 += sy;
            }
            let cell = GridPos::new(x0, y0);
            if cell == goal {
                break;
            }
            if !self.is_valid_pos(cell) {
                continue;
            }
            // C++ skipCount: first N cells off a bridge/rooftop are see-through.
            if skip_count > 0 {
                skip_count -= 1;
                continue;
            }
            // C++ attackBlockedByObstacleCallback: only CELL_OBSTACLE.
            if self.cell_type(cell) != PathfindCellType::Obstacle {
                continue;
            }
            if self.is_obstacle_transparent(cell) {
                continue;
            }
            let obs_id = self.obstacle_owner(cell).map(|(id, _, _)| id).unwrap_or(0);
            if obs_id != 0 {
                if skip_ids.contains(&obs_id) {
                    continue;
                }
                if victim_obs != 0 && obs_id == victim_obs {
                    continue;
                }
            }
            return true;
        }
        false
    }

    /// Live-host name used by attack/mood/save. Same residual as static LOS.
    pub fn is_attack_view_blocked(&self, from: Vec3, to: Vec3) -> bool {
        self.is_attack_view_blocked_static(from, to)
    }

    pub fn set_blocked(&mut self, pos: GridPos, blocked: bool) {
        if blocked {
            self.set_cell_type(pos, PathfindCellType::Obstacle);
        } else {
            self.set_cell_type(pos, PathfindCellType::Clear);
        }
    }

    /// C++ `setTypeAsObstacle` BODY_RUBBLE → CELL_RUBBLE.
    pub fn stamp_rubble_footprint(&mut self, center: GridPos, radius_cells: i32) {
        let r = radius_cells.max(0);
        for dy in -r..=r {
            for dx in -r..=r {
                let p = GridPos::new(center.x + dx, center.y + dy);
                // The owner was unclassified before this stamp. A spill
                // must never erase the next house, water or a cliff.
                if let Some(idx) = self.bit_index(p)
                    && self.base_cell_type(idx) == PathfindCellType::Clear
                    && !Self::bit_test(&self.blocked_bits, idx)
                {
                    self.set_cell_type(p, PathfindCellType::Rubble);
                }
            }
        }
    }

    pub(super) fn object_is_pathfind_rubble(obj: &Object) -> bool {
        use generals_sim::object::BodyDamageType;
        obj.status.keep_as_rubble
            || obj.body_damage_state == BodyDamageType::Rubble
            || obj.death_effects.keep_object_die.as_ref().is_some_and(|d| d.is_rubble)
    }

    /// C++ `Pathfinder::classifyFence` raster (AIPathfind.cpp:3983+).
    pub fn classify_fence_world(
        &mut self,
        world: Vec3,
        orientation: f32,
        fence_width: f32,
        fence_x_offset: f32,
        is_transparent: bool,
        object_id: u32,
        owner_player: Option<u32>,
        team: Option<Team>,
        as_rubble: bool,
        insert: bool,
    ) -> Option<(GridPos, GridPos)> {
        if fence_width <= 0.0 {
            return None;
        }
        self.stamp_rectangle(
            world,
            orientation,
            glam::Vec2::new(fence_width * 0.5, self.grid_size / 10.0),
            fence_x_offset,
            |grid, cell| {
                if insert {
                    grid.classify_obstacle_if_available(
                        cell, true, is_transparent, object_id, owner_player, team, as_rubble,
                    );
                } else {
                    grid.clear_cell_obstacle_owned(cell, object_id);
                }
                true
            },
        )
    }

    /// A centered box starts one half-length behind the origin. A fence
    /// can instead place its origin at a post anywhere along its length.
    fn stamp_rectangle(
        &mut self,
        world: Vec3,
        host_yaw: f32,
        half: glam::Vec2,
        x_offset: f32,
        mut stamp: impl FnMut(&mut Self, GridPos) -> bool,
    ) -> Option<(GridPos, GridPos)> {
        // Like placement and the physical hull, positive host yaw points
        // from +X toward -Z. The raster below walks the XZ plane.
        let (s, c) = (-host_yaw).p_sin_cos();
        let step = self.grid_size * 0.5;
        // The original ceil samples the far edge of an integral span.
        let columns = real_to_int_ceil(2.0 * half.x / step);
        let rows = real_to_int_ceil(2.0 * half.y / step);
        let mut row_x = world.x - x_offset * c - half.y * s;
        let mut row_z = world.z + half.y * c - x_offset * s;
        let mut lo = GridPos::new(i32::MAX, i32::MAX);
        let mut hi = GridPos::new(i32::MIN, i32::MIN);
        for _ in 0..rows {
            let mut x = row_x;
            let mut z = row_z;
            for _ in 0..columns {
                let cell = self.classify_world_to_cell(x, z);
                if self.is_valid_pos(cell) && stamp(self, cell) {
                    Self::expand_stamp_bounds(&mut lo, &mut hi, cell);
                }
                x += c * step;
                z += s * step;
            }
            row_x += s * step;
            row_z -= c * step;
        }
        (lo.x <= hi.x).then_some((lo, hi))
    }

    /// C++ `REAL_TO_INT_FLOOR((x+0.5)/PATHFIND_CELL_SIZE)` used by classify raster.
    pub(super) fn classify_world_to_cell(&self, x: f32, z: f32) -> GridPos {
        GridPos {
            x: real_to_int_floor((x - self.origin.x + 0.5) / self.grid_size),
            y: real_to_int_floor((z - self.origin.z + 0.5) / self.grid_size),
        }
    }

    pub(super) fn expand_stamp_bounds(lo: &mut GridPos, hi: &mut GridPos, cell: GridPos) {
        lo.x = lo.x.min(cell.x);
        lo.y = lo.y.min(cell.y);
        hi.x = hi.x.max(cell.x);
        hi.y = hi.y.max(cell.y);
    }

    /// Leftover `classify.rs` / C++ `internal_classifyObjectFootprint` (AIPathfind.cpp:4175-4290).
    /// Oriented GEOMETRY_BOX raster or cylinder/sphere disc. Returns stamped bounds.
    pub fn classify_object_footprint(
        &mut self,
        obj: &Object,
        as_rubble: bool,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<(GridPos, GridPos)> {
        self.classify_object_footprint_change(obj, as_rubble, ground_source, true)
    }

    /// Apply the same footprint raster for C++ removal and admission.
    pub(super) fn classify_object_footprint_change(
        &mut self,
        obj: &Object,
        as_rubble: bool,
        ground_source: &PathfindingGround<'_>,
        insert: bool,
    ) -> Option<(GridPos, GridPos)> {
        if obj.is_kind_of(KindOf::Mine)
            || obj.is_kind_of(KindOf::Projectile)
            || obj.is_kind_of(KindOf::BridgeTower)
        {
            return None;
        }
        let fence_width = obj.thing().template.fence_width;
        if fence_width > 0.0 && !obj.is_kind_of(KindOf::DefensiveWall) {
            return self.classify_fence_world(
                obj.get_position(),
                obj.get_orientation(),
                fence_width,
                obj.thing().template.fence_x_offset,
                obj.is_kind_of(KindOf::CanSeeThrough),
                obj.id.0,
                obj.owner_player_id,
                Some(obj.team),
                as_rubble,
                insert,
            );
        }
        if !obj.is_kind_of(KindOf::Structure) {
            return None;
        }
        if obj.is_mobile() {
            return None;
        }
        let geom = (*obj.geometry_info());
        if geom.authored && geom.is_small {
            return None;
        }
        let pos = obj.get_position();
        let height_above = pos.y - ground_source.height_at(pos);
        let is_blast_crater = obj.is_kind_of(KindOf::BlastCrater);
        if !insert && is_blast_crater {
            return None;
        }
        // C++ skips airborne bounds unless KINDOF_BLAST_CRATER (AIPathfind.cpp:4168-4171).
        if height_above > self.grid_size && !is_blast_crater {
            return None;
        }
        let is_transparent = obj.is_kind_of(KindOf::CanSeeThrough);
        self.stamp_object_cells(obj, |grid, cell| {
            if insert {
                let inserted = grid.classify_obstacle_if_available(
                    cell, false, is_transparent, obj.id.0, obj.owner_player_id, Some(obj.team), as_rubble,
                );
                if inserted && is_blast_crater {
                    grid.permanent_blast_crater_cells.insert((cell.x, cell.y));
                }
            } else {
                grid.clear_cell_obstacle_owned(cell, obj.id.0);
            }
            // Refresh the whole footprint, including overlapping obstacles.
            true
        })
    }

    /// Temporary walls also admit mobile objects and replace existing stamps.
    /// On removal only cells still owned by this object need refreshing.
    pub fn internal_classify_object_footprint(
        &mut self,
        obj: &Object,
        insert: bool,
    ) -> Option<(GridPos, GridPos)> {
        let is_transparent = obj.is_kind_of(KindOf::CanSeeThrough);
        self.stamp_object_cells(obj, |grid, cell| {
            if insert {
                grid.set_cell_obstacle_owned(
                    cell, false, is_transparent, obj.id.0, obj.owner_player_id, Some(obj.team),
                );
                true
            } else {
                grid.clear_cell_obstacle_owned(cell, obj.id.0)
            }
        })
    }

    /// Admission, removal and temporary walls visit identical samples.
    /// The caller decides which cells contribute to the changed bounds.
    fn stamp_object_cells(
        &mut self,
        obj: &Object,
        mut stamp: impl FnMut(&mut Self, GridPos) -> bool,
    ) -> Option<(GridPos, GridPos)> {
        let geom = obj.geometry_info();
        let pos = obj.get_position();
        let major = if geom.authored && geom.major_radius > 0.0 {
            geom.major_radius
        } else {
            obj.selection_radius.max(self.grid_size * 0.5)
        };
        if geom.authored && geom.geom_type == crate::game_logic::HostGeometryType::Box {
            let minor = if geom.minor_radius > 0.0 { geom.minor_radius } else { major };
            return self.stamp_rectangle(
                pos, obj.get_orientation(), glam::Vec2::new(major, minor), major, stamp,
            );
        }

        // Spheres, cylinders and fallback geometry use a cell-center disc.
        let size = major / self.grid_size + 0.4;
        let r2 = size * size;
        let center_x = (pos.x - self.origin.x) / self.grid_size;
        let center_y = (pos.z - self.origin.z) / self.grid_size;
        // AIPathfind.cpp:4254-4263 floors the corner, then truncates the sum.
        let left = real_to_int_floor(0.5 + (pos.x - self.origin.x - major) / self.grid_size) - 1;
        let top = real_to_int_floor(0.5 + (pos.z - self.origin.z - major) / self.grid_size) - 1;
        let right = (left as f32 + 2.0 * size + 2.0) as i32;
        let bottom = (top as f32 + 2.0 * size + 2.0) as i32;
        let mut lo = GridPos::new(i32::MAX, i32::MAX);
        let mut hi = GridPos::new(i32::MIN, i32::MIN);
        for y in top.max(0)..bottom.min(self.height()) {
            for x in left.max(0)..right.min(self.width()) {
                let dx = x as f32 + 0.5 - center_x;
                let dy = y as f32 + 0.5 - center_y;
                let cell = GridPos::new(x, y);
                if dx * dx + dy * dy <= r2 && stamp(self, cell) {
                    Self::expand_stamp_bounds(&mut lo, &mut hi, cell);
                }
            }
        }
        (lo.x <= hi.x).then_some((lo, hi))
    }

    /// C++ `Pathfinder::createAWallFromMyFootprint`.
    pub fn create_wall_from_object(&mut self, obj: &Object) -> Option<(GridPos, GridPos)> {
        let bounds = self.internal_classify_object_footprint(obj, true)?;
        self.refresh_pinched_bounds(bounds.0, bounds.1);
        Some(bounds)
    }

    /// C++ `Pathfinder::removeWallFromMyFootprint`.
    pub fn remove_wall_from_object(&mut self, obj: &Object) -> Option<(GridPos, GridPos)> {
        let bounds = self.internal_classify_object_footprint(obj, false)?;
        self.refresh_pinched_bounds(bounds.0, bounds.1);
        Some(bounds)
    }

    /// C++ never-remove: re-OR BLAST_CRATER cells after terrain/object rebuild.
    pub(super) fn restamp_permanent_blast_craters(
        &mut self,
        lo: &mut GridPos,
        hi: &mut GridPos,
        did: &mut bool,
    ) {
        let cells: Vec<(i32, i32)> = self.permanent_blast_crater_cells.iter().copied().collect();
        for (x, y) in cells {
            let cell = GridPos::new(x, y);
            self.set_cell_obstacle(cell, false, false);
            Self::expand_stamp_bounds(lo, hi, cell);
            *did = true;
        }
    }

    /// Leftover `AStarPathfinder::refresh_pinched_cells_in_bounds` (C++ AIPathfind.cpp:4404-4477).
    pub fn refresh_pinched_cells_in_bounds(&mut self, lo: GridPos, hi: GridPos) {
        let min_x = lo.x.max(0);
        let min_y = lo.y.max(0);
        let max_x = hi.x.min(self.width.saturating_sub(1));
        let max_y = hi.y.min(self.height.saturating_sub(1));
        if min_x > max_x || min_y > max_y {
            return;
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let p = GridPos::new(x, y);
                if self.cell_type(p) == PathfindCellType::Impassable {
                    self.set_cell_type(p, PathfindCellType::Clear);
                }
                self.set_pinched(p, false);
            }
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let p = GridPos::new(x, y);
                if self.cell_type(p) != PathfindCellType::Clear {
                    continue;
                }
                let mut total_count = 0;
                let mut orthogonal_count = 0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let n = GridPos::new(x + dx, y + dy);
                        if !self.is_valid_pos(n) {
                            continue;
                        }
                        if self.cell_type(n) == PathfindCellType::Clear {
                            total_count += 1;
                            if dx == 0 || dy == 0 {
                                orthogonal_count += 1;
                            }
                        }
                    }
                }
                if orthogonal_count < 2 || total_count < 4 {
                    self.set_pinched(p, true);
                }
            }
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let p = GridPos::new(x, y);
                if self.is_pinched(p) && self.cell_type(p) == PathfindCellType::Clear {
                    self.set_cell_type(p, PathfindCellType::Impassable);
                    self.set_pinched(p, false);
                }
            }
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let p = GridPos::new(x, y);
                if self.cell_type(p) != PathfindCellType::Clear {
                    continue;
                }
                let mut obstacle_adjacent = false;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        if dx != 0 && dy != 0 {
                            continue;
                        }
                        let n = GridPos::new(x + dx, y + dy);
                        if !self.is_valid_pos(n) {
                            continue;
                        }
                        if self.cell_type(n) == PathfindCellType::Obstacle {
                            obstacle_adjacent = true;
                            break;
                        }
                    }
                    if obstacle_adjacent {
                        break;
                    }
                }
                if obstacle_adjacent {
                    self.set_pinched(p, true);
                }
            }
        }
    }

    /// Leftover `refresh_pinched_bounds`: expand stamped region by 2 cells then pinch.
    pub fn refresh_pinched_bounds(&mut self, lo: GridPos, hi: GridPos) {
        if lo.x == i32::MAX {
            return;
        }
        let lo = GridPos::new((lo.x - 2).max(0), (lo.y - 2).max(0));
        let hi = GridPos::new(
            (hi.x + 2).min(self.width.saturating_sub(1)),
            (hi.y + 2).min(self.height.saturating_sub(1)),
        );
        self.refresh_pinched_cells_in_bounds(lo, hi);
    }

    pub fn clear_static_blocks(&mut self) {
        self.blocked_bits.fill(0);
        self.cell_types.fill(PathfindCellType::Clear as u8);
        self.pinched_bits.fill(0);
        self.terrain_zones.fill(0);
        self.path_zones.fill(0);
        self.path_zone_equiv.clear();
        self.ground_water_zones.clear();
        self.ground_cliff_zones.clear();
        self.ground_rubble_zones.clear();
        self.crusher_zones.clear();
        self.fence_bits.fill(0);
        self.transparent_bits.fill(0);
        self.ground_connect.fill(0);
        self.bridge_layers.clear();
        self.flight_bridge_order.clear();
        // C++ classifyMap keeps m_layers[LAYER_WALL] when pieces remain
        // (AIPathfind.cpp:4650-4651). Do not drop the deck on terrain rebuild.
        self.classify_wall_layer();
    }

    // Only base terrain is saved here. Dynamic occupants and rubble have
    // their own owners. A blocked bit alone loses the distinction between
    // terrain limits, bridge pieces and obstacles with chassis collision.
    pub(crate) fn saved_cells(&self) -> &[u8] {
        &self.cell_types
    }

    pub(crate) fn restore_cells(&mut self, width: u32, height: u32, cells: &[u8]) -> bool {
        if (self.width as u32, self.height as u32) != (width, height)
            || cells.len() != self.cell_types.len()
            || cells.iter().any(|&tag| tag > PathfindCellType::Impassable as u8)
        {
            return false;
        }
        self.reclassify_ground();
        for (idx, &tag) in cells.iter().enumerate() {
            let ty = Self::decode_cell(tag);
            // Collapse footprints are reapplied after rebuilding the roster.
            // Restoring their rubble before the pinch pass makes the gaps
            // between fragments look like isolated, impassable terrain.
            if !matches!(ty, PathfindCellType::Clear | PathfindCellType::Rubble) {
                let pos = GridPos::new(idx as i32 % self.width, idx as i32 / self.width);
                self.set_cell_type(pos, ty);
            }
        }
        true
    }

    pub fn export_static_block_mask(&self) -> Vec<bool> {
        let mut mask = vec![false; (self.width.max(0) * self.height.max(0)) as usize];
        for y in 0..self.height {
            for x in 0..self.width {
                let idx = (y * self.width + x) as usize;
                mask[idx] = self.base_blocked(idx);
            }
        }
        mask
    }

    pub fn import_static_block_mask(&mut self, width: i32, height: i32, mask: &[bool]) -> bool {
        if width != self.width || height != self.height {
            return false;
        }

        let expected_len = (self.width * self.height) as usize;
        if mask.len() != expected_len {
            return false;
        }

        self.reclassify_ground();
        for y in 0..self.height {
            for x in 0..self.width {
                let idx = (y * self.width + x) as usize;
                if mask[idx] {
                    self.set_blocked(GridPos::new(x, y), true);
                }
            }
        }
        true
    }

    pub fn grid_size(&self) -> f32 {
        self.grid_size
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn set_dynamic_blocked(&mut self, pos: GridPos, blocked: bool) {
        if let Some(idx) = self.bit_index(pos) {
            Self::bit_set(&mut self.explicit_dynamic_bits, idx, blocked);
        }
    }

    pub fn clear_dynamic_blocks(&mut self) {
        self.clear_dynamic_observations();
        self.occ_goal_unit.fill(0);
        self.occupant_slots.clear();
        self.occ_goal_aircraft.fill(0);
        self.layer_occ.clear();
        self.query_ignore_unit_id = 0;
    }

    /// Refresh derived obstacles without disturbing event-owned goals.
    pub(super) fn clear_dynamic_observations(&mut self) {
        self.explicit_dynamic_bits.fill(0);
        self.clear_position_cells();
    }

    /// Clear transient position owners when a receiving map is rebuilt.
    pub(super) fn clear_position_cells(&mut self) {
        self.occ_pos_unit.fill(0);
        self.occupant_slots.retain(|_, slots| {
            slots.positions = 0;
            slots.goals != 0
        });
        self.layer_occ.retain(|_, occ| {
            occ.occ_pos_unit.clear();
            !occ.occ_goal_unit.is_empty()
        });
    }

    #[inline]
    pub fn is_pinched(&self, pos: GridPos) -> bool {
        self.bit_index(pos)
            .is_some_and(|idx| Self::bit_test(&self.pinched_bits, idx))
    }

    #[inline]
    pub(super) fn is_pinched_at_index(&self, idx: usize) -> bool {
        Self::bit_test(&self.pinched_bits, idx)
    }

    pub fn set_pinched(&mut self, pos: GridPos, pinched: bool) {
        if let Some(idx) = self.bit_index(pos) {
            Self::bit_set(&mut self.pinched_bits, idx, pinched);
        }
    }

    /// C++ Pathfinder::classifyMap cliff expand (AIPathfind.cpp:4591-4632).
    pub fn pinch_tighten_cliffs(&mut self) {
        let w = self.width;
        let h = self.height;
        if w <= 0 || h <= 0 {
            return;
        }
        self.pinched_bits.fill(0);
        let mut first_ring = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let pos = GridPos::new(x, y);
                if self.cell_type(pos) != PathfindCellType::Cliff {
                    continue;
                }
                for ny in (y - 1).max(0)..=(y + 1).min(h - 1) {
                    for nx in (x - 1).max(0)..=(x + 1).min(w - 1) {
                        let n = GridPos::new(nx, ny);
                        if self.cell_type(n) == PathfindCellType::Clear {
                            first_ring.push(n);
                        }
                    }
                }
            }
        }
        for pos in &first_ring {
            self.set_pinched(*pos, true);
        }
        for pos in first_ring {
            if self.cell_type(pos) == PathfindCellType::Clear {
                self.set_cell_type(pos, PathfindCellType::Cliff);
            }
        }
        let mut second_ring = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let pos = GridPos::new(x, y);
                if self.cell_type(pos) != PathfindCellType::Cliff {
                    continue;
                }
                for ny in (y - 1).max(0)..=(y + 1).min(h - 1) {
                    for nx in (x - 1).max(0)..=(x + 1).min(w - 1) {
                        let n = GridPos::new(nx, ny);
                        if self.cell_type(n) == PathfindCellType::Clear {
                            second_ring.push(n);
                        }
                    }
                }
            }
        }
        for pos in second_ring {
            self.set_pinched(pos, true);
        }
        self.terrain_gen = self.terrain_gen.wrapping_add(1);
    }
}

impl PathfindingGrid {
    /// Traverse every cell crossed by a ground march, even when the final
    /// cell is clear. Allow units spawned inside a footprint to leave it.
    pub(crate) fn solid_contact(&self, from: Vec3, to: Vec3, crush_fences: bool) -> Option<Vec3> {
        self.solid_crossing(from, to, crush_fences).map(|(point, _)| point)
    }

    // Return the crossed face with the safe point. A corner has no unique
    // tangent, so keep both directions blocked there.
    fn solid_crossing(&self, from: Vec3, to: Vec3, crush_fences: bool) -> Option<(Vec3, Vec3)> {
        self.first_blocked_crossing(from, to, |cell| {
            self.is_static_blocked(cell) && !(crush_fences && self.is_obstacle_fence(cell))
        })
    }

    fn blocks_ground(&self, cell: GridPos, surfaces: u32, crusher: bool) -> bool {
        if crusher && self.is_obstacle_fence(cell) {
            return false;
        }
        self.is_static_blocked(cell) || !Self::type_passable_for(self.cell_type(cell), surfaces)
    }

    /// A change inside an accepted goal cell can still send the approach
    /// over a riverbank. Walk the actual segment, including corner ties.
    pub(crate) fn ground_leg_clear(&self, from: Vec3, to: Vec3, surfaces: u32, crusher: bool) -> bool {
        let blocked = |cell| self.blocks_ground(cell, surfaces, crusher);
        from.is_finite() && to.is_finite()
            && self.is_valid_pos(self.world_to_grid(from))
            && self.is_valid_pos(self.world_to_grid(to))
            && !blocked(self.world_to_grid(to))
            && self.first_blocked_crossing(from, to, blocked).is_none()
    }

    fn first_blocked_crossing(
        &self, from: Vec3, to: Vec3, solid: impl Fn(GridPos) -> bool,
    ) -> Option<(Vec3, Vec3)> {
        let mut cell = self.world_to_grid(from);
        let end = self.world_to_grid(to);
        if cell == end || !self.is_valid_pos(cell) {
            return None;
        }
        let mut inside = solid(cell);
        let d = to - from;
        let sx = (end.x - cell.x).signum();
        let sy = (end.y - cell.y).signum();
        // Only the axis just crossed needs a new boundary. Compute from the
        // integer cell each time to preserve exact corner ties on long rays.
        let crossing = |index: i32, end: i32, origin: f32, start: f32, step: f32| {
            if index == end {
                return f32::INFINITY;
            }
            let low = origin + index as f32 * self.grid_size;
            let edge = if step > 0.0 { low + self.grid_size } else { low };
            (edge - start) / step
        };
        let next_x = |x| crossing(x, end.x, self.origin.x, from.x, d.x);
        let next_y = |y| crossing(y, end.y, self.origin.z, from.z, d.z);
        let mut tx = next_x(cell.x);
        let mut ty = next_y(cell.y);
        while cell != end {
            // A diagonal move cannot squeeze through two touching wall corners.
            let pinched = tx == ty && solid(GridPos {x:cell.x+sx,y:cell.y})
                && solid(GridPos {x:cell.x,y:cell.y+sy});
            let advance_x = tx <= ty;
            let advance_y = ty <= tx;
            if advance_x { cell.x += sx; }
            if advance_y { cell.y += sy; }
            if !self.is_valid_pos(cell) { return None; }
            let blocked = pinched || solid(cell);
            if blocked && !inside {
                let skin = 0.01 / d.x.abs().max(d.z.abs());
                let tangent = if tx < ty { Vec3::Z } else if ty < tx { Vec3::X } else { Vec3::ZERO };
                return Some((from + d * (tx.min(ty) - skin).clamp(0.0, 1.0), tangent));
            }
            if advance_x { tx = next_x(cell.x); }
            if advance_y { ty = next_y(cell.y); }
            inside = blocked;
        }
        None
    }
}

impl PathfindingGrid {
    /// Continuous separating-axis test between an oriented chassis and the
    /// solid cells it crosses. Path nodes alone cannot catch a grazing flank.
    pub(crate) fn chassis_contact(
        &self, from: Vec3, to: Vec3, forward: glam::Vec2, radii: glam::Vec2, crush: bool,
    ) -> Option<(Vec3, glam::Vec2)> {
        self.sweep_chassis(from, to, forward, radii, true, |cell| {
            self.blocks_body(cell, crush, None)
        })
    }

    /// Passing needs clearance from terrain as well as objects.
    pub(crate) fn passing_lane_end(
        &self, from: Vec3, to: Vec3, forward: glam::Vec2, radii: glam::Vec2, crush: bool,
    ) -> Option<Vec3> {
        self.sweep_chassis(from, to, forward, radii, false, |cell| {
            self.blocks_body(cell, crush, None)
        }).map(|(point, _)| point)
    }

    // While steering out, the rear can still overlap the last
    // blocked shoulder cell. Check for new obstructions ahead.
    pub(crate) fn steering_contact(
        &self, from: Vec3, to: Vec3, forward: glam::Vec2, radii: glam::Vec2, crush: bool,
    ) -> Option<Vec3> {
        self.chassis_contact(from, to, forward, radii, crush).map(|(point, _)| point)
    }

    fn sweep_chassis(
        &self, from: Vec3, to: Vec3, forward: glam::Vec2, radii: glam::Vec2,
        allow_exit: bool, blocks: impl Fn(GridPos) -> bool,
    ) -> Option<(Vec3, glam::Vec2)> {
        use glam::Vec2;
        let delta = Vec2::new(to.x - from.x, to.z - from.z);
        if (allow_exit && delta == Vec2::ZERO) || !delta.is_finite() || !radii.is_finite() {
            return None;
        }
        let side = forward.perp();
        let bounds = forward.abs() * radii.x + side.abs() * radii.y;
        let offset = Vec3::new(bounds.x, 0., bounds.y);
        let lo = self.world_to_grid(from.min(to) - offset);
        let hi = self.world_to_grid(from.max(to) + offset);
        let half = self.grid_size * 0.5;
        let start = Vec2::new(from.x, from.z);
        let mut earliest = 1.0_f32;
        let mut normal = Vec2::ZERO;
        let (left, right) = (lo.x.max(0), hi.x.min(self.width() - 1));
        // A diagonal sweep touches a strip, not its entire bounding box.
        // Clip the center's time interval to each row expanded by the hull.
        // One spare cell at either end covers rounding at grid boundaries.
        let strip = right.saturating_sub(left) > 6 && delta.y.abs() > self.grid_size;
        for y in lo.y.max(0)..=hi.y.min(self.height() - 1) {
            let (first, last) = if strip {
                let z = self.origin.z + y as f32 * self.grid_size - start.y;
                let x_at = |offset: f32| start.x + delta.x * (offset / delta.y).clamp(0., 1.);
                let a = x_at(z - bounds.y);
                let b = x_at(z + self.grid_size + bounds.y);
                let column = |x: f32| ((x - self.origin.x) / self.grid_size) as i32;
                (left.max(column(a.min(b) - bounds.x).saturating_sub(1)),
                 right.min(column(a.max(b) + bounds.x).saturating_add(1)))
            } else {
                (left, right)
            };
            'cell: for x in first..=last {
                let cell = GridPos { x, y };
                if !blocks(cell) {
                    continue;
                }
                // Object rasterization expands even a point to a full grid cell.
                // Use the stamped sample center for these cells to avoid counting
                // half a cell of extra padding on each side of narrow passages.
                // The centerline guard below still blocks the full occupied cell.
                let padding = if self.obstacle_owner(cell).is_some() { 0. } else { half };
                let relative = start - (self.cell_corner_xz(cell) + Vec2::splat(half));
                let mut entry = f32::NEG_INFINITY;
                let mut exit = earliest;
                let mut axis_hit = Vec2::ZERO;
                let mut depth = f32::INFINITY;
                for axis in [Vec2::X, Vec2::Y, forward, side] {
                    let extent = padding * axis.abs().element_sum()
                        + radii.x * axis.dot(forward).abs() + radii.y * axis.dot(side).abs();
                    let p = relative.dot(axis);
                    let v = delta.dot(axis);
                    if v.abs() < 1e-6 {
                        // sin(PI) is a few ulps from zero. An exact fit
                        // must clear in both directions of the same lane.
                        if p.abs() + 1e-5 >= extent { continue 'cell; }
                        // A stationary pose has no entry time. Return the
                        // shallowest separating axis for a blocked turn.
                        if delta == Vec2::ZERO && extent - p.abs() < depth {
                            depth = extent - p.abs();
                            axis_hit = p.signum() * axis;
                        }
                        continue;
                    }
                    let a = (-extent - p) / v;
                    let b = (extent - p) / v;
                    if a.min(b) > entry {
                        entry = a.min(b);
                        axis_hit = -v.signum() * axis;
                    }
                    exit = exit.min(a.max(b));
                    if entry >= exit { continue 'cell; }
                }
                // A real vehicle may leave its factory. A proposed lane
                // starting inside a wall has no usable length at all.
                if !allow_exit && entry < 0. && exit > 0. {
                    return Some((from, axis_hit));
                }
                if entry >= 0. && entry < earliest {
                    earliest = entry;
                    normal = axis_hit;
                }
            }
        }
        if normal == Vec2::ZERO { return None; }
        let t = (earliest - 0.01 / delta.length()).max(0.);
        Some((from.lerp(to, t), normal))
    }

    /// Production exits and construction routes can start inside a
    /// footprint. Limit that permission to the assigned building while
    /// its leg is active. An attack target or neighboring wall stays solid.
    fn route_access(obj: &Object) -> Option<u32> {
        let target = obj.ignored_obstacle_id?;
        (obj.producer_id == Some(target)
            || obj.dozer_task_build_target() == Some(target)
            || obj.dozer_task_repair_target() == Some(target)).then_some(target.0)
    }

    fn blocks_body(&self, cell: GridPos, crush: bool, site: Option<u32>) -> bool {
        self.is_static_blocked(cell)
            && !(crush && self.is_obstacle_fence(cell))
            && !site.is_some_and(|id| self.cell_type(cell) == PathfindCellType::Obstacle
                && self.obstacle_owner(cell).is_some_and(|(owner, _, _)| owner == id))
    }

    /// A long chassis reaches a low deck before its center can change layers.
    /// Only the overhang may clear the under-deck stamp, and only while
    /// approaching a live connector on the route. Railings remain solid.
    fn overhangs_bridge_entry(&self, obj: &Object, from: Vec3, to: Vec3, cell: GridPos) -> bool {
        if self.cell_type(cell) != PathfindCellType::BridgeImpassable
            || obj.pathfind_layer != PathfindLayerEnum::Ground as u8
            || !obj.road_chassis() || !obj.is_alive()
        {
            return false;
        }
        // The active point can still be the last ground node at the ramp.
        let motion = &obj.movement;
        let Some(layer) = motion.path.iter_from_raw(motion.path_cursor.current()).take(2)
            .filter_map(|(_, node)| node.layer)
            .find(|&id| id > PathfindLayerEnum::Ground as u8 && id < LAYER_WALL_ID)
        else { return false };
        let Some(span) = self.bridge_layers.iter().find(|b| b.id == layer && !b.destroyed)
        else { return false };
        if !matches!(span.cells.get(&(cell.x, cell.y)), Some((PathfindCellType::Clear, _))) {
            return false;
        }

        // Project the center's course to the entry line, half a cell
        // before the bridge end (cell_is_bridge_entry). A side approach
        // or an approach from the wrong elevation must not board the deck.
        let a = (span.from_left + span.from_right) * 0.5;
        let b = (span.to_left + span.to_right) * 0.5;
        let axis = (b - a).with_y(0.).normalize_or_zero();
        let step = (to - from).with_y(0.);
        let along = step.dot(axis);
        if along.abs() < 1e-6 {
            return false;
        }
        let ahead = if along > 0. { (a - from).dot(axis) } else { (from - b).dot(axis) };
        if ahead < 0. {
            return false;
        }
        let entry = from + step * ((ahead - 0.5 * self.grid_size).max(0.) / along.abs());
        let gate = self.world_to_grid(entry);
        self.ground_connect_layer(gate) == layer
            && !self.blocks_ground(gate, obj.ground_surfaces(), obj.crusher_level > 0)
            && self.object_interacts_with_bridge_layer(entry, 0., obj.pathfind_layer, layer)
    }

    /// Side clearance belongs to the hull. Surface permissions belong to
    /// the point of support. A tank can overhang a bank, but cannot drive
    /// down it. A bridge entry uses the next node's layer instead of the
    /// water underneath. Inert debris only collides with solid geometry.
    fn ground_hit(&self, obj: &Object, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3)> {
        if from.x == to.x && from.z == to.z {
            return None;
        }
        let crush = obj.crusher_level > 0;
        let site = Self::route_access(obj);
        let center = self.first_blocked_crossing(from, to, |cell| {
            if self.is_static_blocked(cell) {
                return self.blocks_body(cell, crush, site);
            }
            if self.cell_type(cell) == PathfindCellType::Clear
                || !(obj.road_chassis() || obj.loco_appearance == LocomotorAppearance::LegsTwo)
                || !obj.is_alive() || obj.allow_invalid_position
            {
                return false;
            }
            let motion = &obj.movement;
            let deck = motion.path_cursor.current()
                .and_then(|i| motion.path.node(i))
                .and_then(|node| node.layer)
                .filter(|&next| next != PathfindLayerEnum::Ground as u8);
            if deck.is_some() && self.host_deck_layer_at(cell) == deck {
                return false;
            }
            self.blocks_ground(cell, obj.ground_surfaces(), crush)
        });
        let geom = obj.geometry_info();
        if !geom.authored || geom.geom_type != crate::game_logic::HostGeometryType::Box
            || geom.major_radius <= 0. || geom.minor_radius <= 0.
        {
            return center;
        }
        let radii = glam::Vec2::new(geom.major_radius, geom.minor_radius);
        let end = center.map_or(to, |(point, _)| point);
        self.sweep_chassis(from, end, obj.unit_direction_vector_2d(), radii, true, |cell| {
            self.blocks_body(cell, crush, site) && !self.overhangs_bridge_entry(obj, from, end, cell)
        })
        .map(|(stop, axis)| (stop, Vec3::new(-axis.y, 0., axis.x)))
        .or(center)
    }

    /// Enclose the whole arc in a box aligned with its midpoint. A corner
    /// can cross a wall even when both end poses fit. In the midpoint frame,
    /// sin bounds each corner's transverse travel and 1 - cos bounds the
    /// translation from rotating around an offset axle.
    pub(in crate::game_logic) fn pivot_arc_clear(
        &self, obj: &Object, arm: f32, middle: f32, half_turn: f32,
    ) -> bool {
        self.pivot_contact(obj, arm, middle, half_turn).is_none()
    }

    fn pivot_contact(
        &self, obj: &Object, arm: f32, middle: f32, half_turn: f32,
    ) -> Option<glam::Vec2> {
        let from = obj.get_position();
        let (sin, cos) = (obj.get_orientation() + middle).p_sin_cos();
        let heading = glam::Vec2::new(cos, -sin);
        let shift = (obj.unit_direction_vector_2d() - heading) * arm;
        let at = from + Vec3::new(shift.x, 0., shift.y);
        let geom = obj.geometry_info();
        let (long, wide) = (geom.major_radius, geom.minor_radius);
        let (s, c) = half_turn.min(std::f32::consts::FRAC_PI_2).p_sin_cos();
        let radii = glam::Vec2::new(
            long + wide * s + arm.abs() * (1. - c),
            wide + (long + arm.abs()) * s,
        );
        let site = Self::route_access(obj);
        self.sweep_chassis(at, at, heading, radii, false, |cell| {
            self.blocks_body(cell, obj.crusher_level > 0, site)
                && !self.overhangs_bridge_entry(obj, obj.get_position(), at, cell)
        }).map(|(_, normal)| normal)
    }

    /// A stationary hull against a jamb cannot rotate further around its
    /// center. The wall reaction pushes it along the separating axis. Use
    /// the corner's travel as the displacement limit, then sweep as usual.
    pub(in crate::game_logic) fn pivot_runout(
        &self, obj: &Object, goal: Vec3, max_turn: f32,
    ) -> Option<Vec3> {
        let angle = obj.relative_angle_2d_to(goal).clamp(-max_turn, max_turn);
        if angle.abs() < 1e-4 {
            return None;
        }
        let normal = self.pivot_contact(obj, 0., angle, 0.)?;
        let geom = obj.geometry_info();
        let reach = geom.major_radius.p_hypot(geom.minor_radius);
        Some(Vec3::new(normal.x, 0., normal.y) * (angle.abs() * reach))
    }

    /// A correction around another body can enter cells the original
    /// step never visited. Recheck it without generating another slide.
    pub(crate) fn ground_step_clear(&self, obj: &Object, from: Vec3, to: Vec3) -> bool {
        self.ground_hit(obj, from, to).is_none()
    }

    /// Can the chassis start this leg at its current orientation? A driver
    /// can turn as it advances. Check the first half-width of the route at
    /// today's yaw, then leave the remaining route to the heading sweep.
    pub(in crate::game_logic) fn can_enter_heading(&self, obj: &Object, heading: Vec3, distance: f32) -> bool {
        let from = obj.get_position();
        let reach = obj.geometry_info().minor_radius.max(1.).min(distance);
        self.ground_step_clear(obj, from, from + heading * reach)
    }

    pub(crate) fn march_contact(
        &self, obj: &Object, from: Vec3, to: Vec3,
        rules: generals_sim::world_rules::MotionRules,
    ) -> Option<(Vec3, Vec3)> {
        if !rules.enhanced() && obj.loco_appearance != LocomotorAppearance::LegsTwo {
            return self.ground_hit(obj, from, to).map(|(stop, _)| (stop, Vec3::ZERO));
        }
        self.ground_contact(obj, from, to)
    }

    /// A short powered step, an inertial step and a correction must agree
    /// on the first obstacle. Keep the unspent tangent until a second face.
    pub(crate) fn ground_contact(&self, obj: &Object, from: Vec3, to: Vec3) -> Option<(Vec3, Vec3)> {
        let (stop, tangent) = self.ground_hit(obj, from, to)?;
        let slide = stop + tangent * (to - stop).dot(tangent);
        if let Some((corner, _)) = self.ground_hit(obj, stop, slide) {
            return Some((corner, Vec3::ZERO));
        }
        Some((slide, tangent * obj.physical_velocity().dot(tangent)))
    }
}

impl PathfindingGrid {
    /// Route cost, cover and hazard checks share the same local changes.
    pub(crate) fn refresh_landscape(
        &mut self,
        ground: &mut generals_sim::environment::landscape::Ground,
    ) {
        use generals_sim::environment::landscape::SPAN;
        let observer = self.exposure.observer.0.clone();
        let incremental = ground.changes_since_observation(&observer, |p, c| {
            let k = (p / SPAN).floor().as_ivec2();
            let costs = Self::surface_costs(c);
            if self.exposure.get(k.x, k.y) == costs { return; }
            self.exposure.insert((k.x, k.y), costs);
            if costs[0] != 0 || costs[1] != 0 {
                let (lo, hi) = self.exposure_bounds.get_or_insert((p, p));
                *lo = lo.min(p);
                *hi = hi.max(p);
            }
        });
        if !incremental || self.exposure.index.len() > 1536 {
            self.observe_landscape(ground);
        } else if self.exposure.hazardous == 0 {
            self.exposure_bounds = None;
        }
    }

    fn surface_costs(c: generals_sim::environment::landscape::Cell) -> [u16; 3] {
        [c.crossing_cost(false), c.crossing_cost(true), (c.cover() * 2.).min(8.) as u16]
    }

    pub(crate) fn observe_landscape(
        &mut self,
        ground: &generals_sim::environment::landscape::Ground,
    ) {
        use generals_sim::environment::landscape::SPAN;
        self.exposure.clear();
        self.exposure_bounds = None;
        for (p, c) in ground.iter() {
            let costs = Self::surface_costs(c);
            if costs != [0; 3] {
                let k = (p / SPAN).floor();
                self.exposure.insert((k.x as i32, k.y as i32), costs);
                if costs[0] > 0 || costs[1] > 0 {
                    let (lo, hi) = self.exposure_bounds.get_or_insert((p, p));
                    *lo = lo.min(p);
                    *hi = hi.max(p);
                }
            }
        }
    }
    pub(in crate::game_logic) fn has_hazards(&self) -> bool {
        self.exposure_bounds.is_some()
    }
    // Reuse the exact A* samples when reconsidering an installed segment.
    pub(in crate::game_logic) fn segment_risk(&self, from: Vec3, to: Vec3, foot: bool) -> i32 {
        self.trace_exposure(from, to, foot, false)
    }
    fn trace_exposure(&self, from: Vec3, to: Vec3, foot: bool, shortcut: bool) -> i32 {
        use glam::Vec3Swizzles;
        let Some((lo, hi)) = self.exposure_bounds else {
            return 0;
        };
        // Include the path grid's rounding margin at both ends. Most
        // armies are well outside the occupied part of the surface field.
        let pad =
            glam::Vec2::splat(generals_sim::environment::landscape::SPAN * 0.5 + self.grid_size);
        if from.xz().min(to.xz()).cmpgt(hi + pad).any()
            || from.xz().max(to.xz()).cmplt(lo - pad).any()
        {
            return 0;
        }
        let (a, b) = (self.world_to_grid(from), self.world_to_grid(to));
        if a.x.abs_diff(b.x).max(a.y.abs_diff(b.y)) >= 4 {
            let tile = |cell| {
                ((self.cell_corner_xz(cell) + glam::Vec2::splat(self.grid_size * 0.5))
                    / generals_sim::environment::landscape::SPAN).floor().as_ivec2()
            };
            if !self.exposure.may_cross(tile(a), tile(b), foot) {
                return 0;
            }
        }
        let mut cost = 0;
        generals_sim::pathfinding::visit_cell_line((a.x, a.y), (b.x, b.y), |_, xy| {
            let p = GridPos::new(xy.0, xy.1);
            // Count each corner once. Smoothing only tests the interior
            // since the endpoint is required on both paths.
            if p != a && (!shortcut || p != b) {
                cost += self.hazard_cost(p, PathfindLayerEnum::Ground, foot);
            }
            !shortcut || cost == 0
        });
        cost
    }
    fn local_exposure(&self, pos: GridPos, layer: PathfindLayerEnum) -> [u16; 3] {
        use generals_sim::environment::landscape::SPAN;
        if self.exposure.is_empty() || layer != PathfindLayerEnum::Ground {
            return [0; 3];
        }
        let k =
            ((self.cell_corner_xz(pos) + glam::Vec2::splat(self.grid_size * 0.5)) / SPAN).floor();
        self.exposure.get(k.x as i32, k.y as i32)
    }
    pub(super) fn hazard_cost(&self, pos: GridPos, layer: PathfindLayerEnum, foot: bool) -> i32 {
        self.local_exposure(pos, layer)[foot as usize] as i32
    }
    pub(super) fn tactical_cost(&self, pos: GridPos, layer: PathfindLayerEnum, foot: bool) -> i32 {
        let costs = self.local_exposure(pos, layer);
        // Preserve positive step costs. Safe low cover breaks ties for infantry.
        costs[foot as usize] as i32 - if foot { costs[2].min(3) as i32 } else { 0 }
    }
    pub(super) fn cuts_hazard(&self, a: Vec3, b: Vec3, layer: PathfindLayerEnum) -> bool {
        if layer != PathfindLayerEnum::Ground { return false; }
        if !self.parked.is_empty() {
            let (from, to) = (self.world_to_grid(a), self.world_to_grid(b));
            let mut free = true;
            generals_sim::pathfinding::visit_cell_line((from.x, from.y), (to.x, to.y), |_, c| {
                let at = GridPos::new(c.0, c.1);
                free = at == from || at == to || self.parked.get(&at) != Some(&true);
                free
            });
            if !free { return true; }
        }
        if self.exposure.is_empty() {
            return false;
        }
        self.trace_exposure(a, b, self.query_seeker_infantry, true) > 0
    }
}

#[cfg(test)]
#[test]
fn diagonal_hull_scans_a_strip_and_keeps_every_possible_contact() {
    use glam::Vec2;
    let grid = PathfindingGrid::new(1600., 1600., 10.);
    let radii = Vec2::new(14., 6.);
    let facing = Vec2::new(0.8, 0.6);
    for end in [(1385., 1470.), (1385., 125.), (170., 1440.), (95., 95.)] {
        let from = Vec3::new(800., 0., 800.);
        let to = Vec3::new(end.0, 0., end.1);
        let visited = std::cell::RefCell::new(std::collections::HashSet::new());
        assert_eq!(grid.sweep_chassis(from, to, facing, radii, true, |p| {
            visited.borrow_mut().insert((p.x, p.y));
            false
        }), None);
        let visited = visited.into_inner();
        assert!(visited.len() < 1000);
        // Independent sample of the entire expanded footprint along the leg.
        for i in 0..=500 {
            let p = from.lerp(to, i as f32 / 500.);
            for x in -14..=14 {
                for z in -6..=6 {
                    let d = facing * x as f32 + facing.perp() * z as f32;
                    let c = grid.world_to_grid(p + Vec3::new(d.x, 0., d.y));
                    assert!(visited.contains(&(c.x, c.y)), "missed {c:?} toward {to:?}");
                }
            }
        }
    }
}
