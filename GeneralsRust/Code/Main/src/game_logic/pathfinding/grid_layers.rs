use generals_game_domain::math::PortableMath as _;
use super::*;

mod occupancy;
mod quick_paths;

impl HostWallPiece {
    pub(super) fn new(id: u32, pos: Vec3, orientation: f32, major: f32, minor: f32) -> Self {
        Self {
            id,
            pos_x: pos.x,
            pos_z: pos.z,
            orientation,
            major,
            minor,
            inverse_rotation: (-orientation).p_sin_cos(),
        }
    }
}

impl WallCells {
    pub(super) fn bounds(&self) -> Option<(GridPos, GridPos)> {
        self.bounds
    }

    pub(super) fn clear(&mut self) {
        // Reuse unobserved capacity. A retained frame owns the old rows.
        if let Some(rows) = std::sync::Arc::get_mut(&mut self.cells) {
            rows.clear();
        } else {
            self.cells = Default::default();
        }
    }

    pub(super) fn get(&self, pos: GridPos) -> Option<PathfindCellType> {
        let (lo, hi) = self.bounds?;
        if pos.x < lo.x || pos.y < lo.y || pos.x > hi.x || pos.y > hi.y {
            return None;
        }
        let width = (hi.x - lo.x + 1) as usize;
        let index = (pos.y - lo.y) as usize * width + (pos.x - lo.x) as usize;
        self.cells
            .get(index)
            .copied()
            .filter(|ty| *ty != PathfindCellType::Impassable)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (GridPos, PathfindCellType)> + '_ {
        self.bounds.into_iter().flat_map(move |(lo, hi)| {
            let width = (hi.x - lo.x + 1) as usize;
            self.cells
                .iter()
                .copied()
                .enumerate()
                .filter(|&(_, ty)| ty != PathfindCellType::Impassable)
                .map(move |(index, ty)| {
                    let pos =
                        GridPos::new(lo.x + (index % width) as i32, lo.y + (index / width) as i32);
                    (pos, ty)
                })
        })
    }

    fn classify(&mut self, origin: Vec3, step: f32, pieces: &[HostWallPiece]) {
        let Some((lo, hi)) = self.bounds else { return };
        if pieces.is_empty() {
            return;
        }
        let width = (hi.x - lo.x + 1) as usize;
        let height = (hi.y - lo.y + 1) as usize;
        let rows = std::sync::Arc::make_mut(&mut self.cells);
        rows.reserve(width * height);
        let columns: Vec<_> = (lo.x..=hi.x)
            .map(|x| {
                let left = origin.x + x as f32 * step;
                (left, left + step)
            })
            .collect();
        let mut top = vec![[false; 2]; width];
        let mut bottom = vec![[false; 2]; width];
        let mut previous_bottom = None;
        for y in lo.y..=hi.y {
            let top_z = origin.z + y as f32 * step;
            let bottom_z = top_z + step;
            // Preserve each cell's original arithmetic. At fractional
            // origins the previous bottom and this top can round differently.
            if previous_bottom == Some(top_z.to_bits()) {
                std::mem::swap(&mut top, &mut bottom);
            } else {
                Self::sample_row(&columns, top_z, pieces, &mut top);
            }
            Self::sample_row(&columns, bottom_z, pieces, &mut bottom);
            previous_bottom = Some(bottom_z.to_bits());
            rows.extend(top.iter().zip(&bottom).map(|(top, bottom)| {
                match u8::from(top[0]) + u8::from(top[1]) + u8::from(bottom[0]) + u8::from(bottom[1]) {
                    0 => PathfindCellType::Impassable,
                    4 => PathfindCellType::Clear,
                    _ => PathfindCellType::BridgeImpassable,
                }
            }));
        }

        // AIPathfind.cpp:3554-3579 uses the original classifications for every
        // neighbor check. Cliff can only be written by this pass, so it still
        // represents an originally clear neighbor.
        for row in 1..height.saturating_sub(1) {
            for col in 1..width.saturating_sub(1) {
                let index = row * width + col;
                if rows[index] != PathfindCellType::Clear {
                    continue;
                }
                let near_edge = (row - 1..=row + 1).any(|neighbor| {
                    let left = neighbor * width + col - 1;
                    rows[left..left + 3].iter().any(|ty| {
                        !matches!(ty, PathfindCellType::Clear | PathfindCellType::Cliff)
                    })
                });
                if near_edge {
                    rows[index] = PathfindCellType::Cliff;
                }
            }
        }
    }

    fn sample_row(
        columns: &[(f32, f32)],
        z: f32,
        pieces: &[HostWallPiece],
        row: &mut [[bool; 2]],
    ) {
        let covered = |x| pieces.iter().any(|piece| PathfindingGrid::wall_piece_contains(piece, x, z));
        let mut previous = None;
        for (&(left, right), sample) in columns.iter().zip(row) {
            let left_covered = match previous {
                Some((x, covered)) if x == left.to_bits() => covered,
                _ => covered(left),
            };
            let right_covered = if left.to_bits() == right.to_bits() {
                left_covered
            } else {
                covered(right)
            };
            *sample = [left_covered, right_covered];
            previous = Some((right.to_bits(), right_covered));
        }
    }
}

impl PathfindingGrid {
    /// Whether any elevated-layer access touches the 3x3 neighborhood of a
    /// ground cell: a connect-layer ground cell, a bridge layer cell, or a
    /// wall cell. C++ ground paths can step onto a layer only within one
    /// expansion of the goal, so a distant bridge or wall must not disable
    /// the occupied-goal early-out.
    pub(super) fn has_elevated_layer_near(&self, pos: GridPos) -> bool {
        if self.bridge_layers.is_empty() && self.wall_cells.bounds().is_none() {
            return false;
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (pos.x + dx, pos.y + dy);
                if nx < 0 || ny < 0 || nx >= self.width || ny >= self.height {
                    continue;
                }
                let idx = ny as usize * self.width as usize + nx as usize;
                if self.ground_connect.get(idx).copied().unwrap_or(0) != 0 {
                    return true;
                }
                if self
                    .bridge_layers
                    .iter()
                    .any(|layer| layer.cells.contains_key(&(nx, ny)))
                {
                    return true;
                }
                if self.wall_cells.get(GridPos::new(nx, ny)).is_some() {
                    return true;
                }
            }
        }
        false
    }

    /// C++ Pathfinder::classifyMapCell (AIPathfind.cpp:4485-4519).
    /// Cliff at the cell top-left; water if any of 4 corners — water wins;
    /// a cell that already held a structure obstacle stays CELL_OBSTACLE
    /// (`hasObstacle`, AIPathfind.cpp:4490/4514-4516).
    /// No terrain-slope Impassable gate.
    pub fn classify_map_cell(
        cliff_top_left: bool,
        water_any_corner: bool,
        has_obstacle: bool,
    ) -> PathfindCellType {
        if has_obstacle {
            return PathfindCellType::Obstacle;
        }
        let mut ty = PathfindCellType::Clear;
        if cliff_top_left {
            ty = PathfindCellType::Cliff;
        }
        if water_any_corner {
            ty = PathfindCellType::Water;
        }
        ty
    }

    /// C++ `PathfindLayer::classifyCells` / `classifyLayerMapCell`.
    /// Deck lives on its own layer (CLEAR); sides are BRIDGE_IMPASSABLE;
    /// only end/entry cells connect to LAYER_GROUND. Does **not** flatten
    /// the deck onto `m_map`. Low-clearance ground under the deck is stamped
    /// BRIDGE_IMPASSABLE. Destroyed: layer cells become BRIDGE_IMPASSABLE and
    /// ground connects are dropped — water/ground under the span stays.
    pub fn stamp_bridge_deck(
        &mut self,
        from_left: Vec3,
        from_right: Vec3,
        to_left: Vec3,
        to_right: Vec3,
        destroyed: bool,
        ground_source: &PathfindingGround<'_>,
    ) {
        let layer = self.alloc_or_find_bridge_layer(from_left, from_right, to_left, to_right);
        self.stamp_reserved_bridge_layer(layer, destroyed, ground_source);
    }

    /// Classify an already admitted canonical slot; never allocate by geometry.
    pub(crate) fn stamp_reserved_bridge_layer(
        &mut self,
        layer_id: u8,
        destroyed: bool,
        ground_source: &PathfindingGround<'_>,
    ) {
        // C++ changeBridgeState returns on the unused Ground layer. A
        // Ground result from addBridge did not allocate a bridge slot.
        if layer_id == PathfindLayerEnum::Ground as u8 {
            return;
        }
        // newMap allocates bridge cells only below LAYER_LAST. Slot 15 is
        // classified as a wall there, even when its bridge pointer is set.
        if layer_id == LAYER_WALL_ID && self.wall_cells.bounds().is_none() {
            if let Some(layer) = self.bridge_layers.iter_mut().find(|b| b.id == layer_id) {
                layer.destroyed = destroyed;
                layer.cells.clear();
            }
            self.terrain_gen = self.terrain_gen.wrapping_add(1);
            return;
        }
        let Some(layer) = self.bridge_layers.iter().find(|b| b.id == layer_id) else {
            return;
        };
        if layer_id == LAYER_WALL_ID && layer.destroyed == destroyed {
            return;
        }
        let (from_left, from_right, to_left, to_right) = (
            layer.from_left,
            layer.from_right,
            layer.to_left,
            layer.to_right,
        );
        let corners = [from_left, from_right, to_right, to_left];
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut min_z = f32::MAX;
        let mut max_z = f32::MIN;
        for c in corners {
            min_x = min_x.min(c.x);
            max_x = max_x.max(c.x);
            min_z = min_z.min(c.z);
            max_z = max_z.max(c.z);
        }
        // Entry/side lines sit up to ~1 cell outside the deck AABB.
        let pad = self.grid_size;
        let (lo, hi) = if layer_id == LAYER_WALL_ID {
            let Some(bounds) = self.wall_cells.bounds() else {
                return;
            };
            bounds
        } else {
            (
                self.world_to_grid(Vec3::new(min_x - pad, 0.0, min_z - pad)),
                self.world_to_grid(Vec3::new(max_x + pad, 0.0, max_z + pad)),
            )
        };
        self.disconnect_ground_from_layer(layer_id);

        let mut cells: HashMap<(i32, i32), (PathfindCellType, u8)> = HashMap::new();
        for y in lo.y.min(hi.y)..=lo.y.max(hi.y) {
            for x in lo.x.min(hi.x)..=lo.x.max(hi.x) {
                let pos = GridPos::new(x, y);
                if !self.is_valid_pos(pos) {
                    continue;
                }
                let Some((ty, connect)) = self.classify_layer_map_cell(
                    pos, &corners, from_left, from_right, to_left, to_right,
                ) else {
                    continue;
                };
                if connect == PathfindLayerEnum::Ground as u8
                    && let Some(idx) = self.bit_index(pos)
                    && let Some(slot) = self.ground_connect.get_mut(idx)
                {
                    *slot = layer_id;
                }
                // C++ classifyLayerMapCell clearance (AIPathfind.cpp:3711-3721).
                if connect != PathfindLayerEnum::Ground as u8 {
                    let center = self.cell_center_xz(pos);
                    let deck_h = bridge_deck_height(&corners, center.0, center.1);
                    let ground_h = ground_source.height_at(Vec3::new(center.0, 0.0, center.1));
                    if ground_h + LAYER_Z_CLOSE_ENOUGH_F > deck_h
                        && self.cell_type(pos) != PathfindCellType::Obstacle
                    {
                        self.set_cell_type(pos, PathfindCellType::BridgeImpassable);
                    }
                }
                cells.insert((x, y), (ty, connect));
            }
        }

        let ground_connect_cells: Vec<(i32, i32)> = cells
            .iter()
            .filter(|(_, (_, connect))| *connect == PathfindLayerEnum::Ground as u8)
            .map(|(&(x, y), _)| (x, y))
            .collect();

        if destroyed {
            // C++ classifyCells m_destroyed: EVERY allocated layer cell becomes
            // BRIDGE_IMPASSABLE and ground connect drops (AIPathfind.cpp:3504-3519).
            // The C++ layer is a full rectangular allocation, so cells that never
            // classified onto the bridge must be filled explicitly — a missing
            // entry would resolve through to the ground map instead of blocking.
            self.disconnect_ground_from_layer(layer_id);
            for y in lo.y.min(hi.y)..=lo.y.max(hi.y) {
                for x in lo.x.min(hi.x)..=lo.x.max(hi.x) {
                    if self.is_valid_pos(GridPos::new(x, y)) {
                        cells.insert((x, y), (PathfindCellType::BridgeImpassable, 0));
                    }
                }
            }
        }
        if layer_id == LAYER_WALL_ID {
            self.wall_classified_as_bridge = true;
        }

        if let Some(layer) = self
            .bridge_layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
        {
            layer.from_left = from_left;
            layer.from_right = from_right;
            layer.to_left = to_left;
            layer.to_right = to_right;
            layer.cells = cells;
            layer.destroyed = destroyed;
            if !ground_connect_cells.is_empty() {
                layer.ground_connect_cells = ground_connect_cells;
            }
        }
        self.terrain_gen = self.terrain_gen.wrapping_add(1);
    }

    /// C++ `PathfindLayer::getCell` type (NULL/IMPASSABLE → None).
    pub fn layer_cell_type(&self, layer: u8, pos: GridPos) -> Option<PathfindCellType> {
        if layer == LAYER_WALL_ID && self.wall_cells.bounds().is_some() && !self.wall_classified_as_bridge {
            return self.wall_cells.get(pos);
        }
        self.bridge_layers
            .iter()
            .find(|l| l.id == layer)
            .and_then(|l| l.cells.get(&(pos.x, pos.y)).map(|(ty, _)| *ty))
    }

    /// C++ `Pathfinder::isPointOnWall` (AIPathfind.cpp:3929-3942).
    pub fn is_point_on_wall(&self, pos: Vec3) -> bool {
        self.flight_layers().is_point_on_wall(pos)
    }

    pub fn wall_height(&self) -> f32 {
        self.wall_height
    }

    pub fn set_wall_height(&mut self, h: f32) {
        self.wall_height = h;
    }

    pub fn wall_piece_count(&self) -> usize {
        self.wall_pieces.len()
    }

    pub(super) fn wall_piece_contains(piece: &HostWallPiece, x: f32, z: f32) -> bool {
        // C++ PathfindLayer::isPointOnWall — Cos/Sin(-orientation).
        let (s, c) = piece.inverse_rotation;
        let ptx = x - piece.pos_x;
        let ptz = z - piece.pos_z;
        let ptx_new = (ptx * c - ptz * s).abs();
        let ptz_new = (ptx * s + ptz * c).abs();
        ptx_new <= piece.major && ptz_new <= piece.minor
    }

    pub(super) fn wall_piece_aabb(piece: &HostWallPiece) -> (f32, f32, f32, f32) {
        let (s, c) = piece.orientation.p_sin_cos();
        let mut lo_x = f32::MAX;
        let mut lo_z = f32::MAX;
        let mut hi_x = f32::MIN;
        let mut hi_z = f32::MIN;
        for &sx in &[-piece.major, piece.major] {
            for &sz in &[-piece.minor, piece.minor] {
                let x = piece.pos_x + sx * c - sz * s;
                let z = piece.pos_z + sx * s + sz * c;
                lo_x = lo_x.min(x);
                lo_z = lo_z.min(z);
                hi_x = hi_x.max(x);
                hi_z = hi_z.max(z);
            }
        }
        (lo_x, lo_z, hi_x, hi_z)
    }

    /// C++ `allocateCellsForWallLayer` + `classifyWallCells` (AIPathfind.cpp:3386-3583).
    pub fn allocate_and_classify_wall_layer(&mut self) {
        self.wall_cells.clear();
        if self.wall_pieces.is_empty() {
            self.terrain_gen = self.terrain_gen.wrapping_add(1);
            return;
        }
        let mut lo_x = f32::MAX;
        let mut lo_z = f32::MAX;
        let mut hi_x = f32::MIN;
        let mut hi_z = f32::MIN;
        for piece in &self.wall_pieces {
            let (a, b, c, d) = Self::wall_piece_aabb(piece);
            lo_x = lo_x.min(a);
            lo_z = lo_z.min(b);
            hi_x = hi_x.max(c);
            hi_z = hi_z.max(d);
        }
        let pad = self.grid_size / 100.0;
        let mut min_cell = self.world_to_grid(Vec3::new(lo_x - pad, 0.0, lo_z - pad));
        // Native allocation uses ceil(hi + pad) + 1 as an exclusive end.
        let mut max_cell = GridPos::new(
            game_engine::base_type::real_to_int_ceil((hi_x + pad - self.origin.x) / self.grid_size),
            game_engine::base_type::real_to_int_ceil((hi_z + pad - self.origin.z) / self.grid_size),
        );
        min_cell.x -= 1;
        min_cell.y -= 1;
        min_cell.x = min_cell.x.max(0);
        min_cell.y = min_cell.y.max(0);
        max_cell.x = max_cell.x.min(self.width.saturating_sub(2));
        max_cell.y = max_cell.y.min(self.height.saturating_sub(2));
        if max_cell.x < min_cell.x || max_cell.y < min_cell.y {
            self.terrain_gen = self.terrain_gen.wrapping_add(1);
            return;
        }
        self.wall_cells.bounds = Some((min_cell, max_cell));
        self.classify_wall_layer();
    }

    /// Reclassify existing wall storage without changing its allocation.
    pub(super) fn classify_wall_layer(&mut self) {
        self.wall_classified_as_bridge = false;
        self.wall_cells.clear();
        let Some((min_cell, max_cell)) = self.wall_cells.bounds() else {
            self.terrain_gen = self.terrain_gen.wrapping_add(1);
            return;
        };
        // AIPathfind.cpp:3789 resets each raw Wall cell, including its
        // PathfindCellInfo. Ground cells under this extent keep their claims.
        if let Some(mut occupancy) = self.layer_occ.remove(&LAYER_WALL_ID) {
            let outside = |x, y| {
                !(min_cell.x..=max_cell.x).contains(&x) || !(min_cell.y..=max_cell.y).contains(&y)
            };
            occupancy.occ_pos_unit.retain(|&(x, y), id| {
                if outside(x, y) {
                    return true;
                }
                self.remove_occupant_slots(*id, false, 1);
                false
            });
            occupancy.occ_goal_unit.retain(|&(x, y), id| {
                if outside(x, y) {
                    return true;
                }
                self.remove_occupant_slots(*id, true, 1);
                false
            });
            if !occupancy.occ_pos_unit.is_empty() || !occupancy.occ_goal_unit.is_empty() {
                self.layer_occ.insert(LAYER_WALL_ID, occupancy);
            }
        }
        if self.bridge_layers.iter().any(|b| b.id == LAYER_WALL_ID && b.destroyed) {
            self.terrain_gen = self.terrain_gen.wrapping_add(1);
            return;
        }
        self.wall_cells.classify(self.origin, self.grid_size, &self.wall_pieces);
        self.terrain_gen = self.terrain_gen.wrapping_add(1);
    }

    /// C++ `Pathfinder::addWallPiece` (AIPathfind.cpp:3885-3890).
    pub fn add_wall_piece(&mut self, id: u32, pos: Vec3, orientation: f32, major: f32, minor: f32) {
        if self.wall_pieces.len() >= MAX_WALL_PIECES.saturating_sub(1) {
            return;
        }
        // Native records duplicates; removal searches for the first matching ID.
        self.wall_pieces.push(HostWallPiece::new(
            id, pos, orientation, major.max(0.1), minor.max(0.1),
        ));
    }

    /// Emulate both removal phases for direct grid callers.
    pub fn remove_wall_piece(&mut self, id: u32) {
        if self.unregister_wall_piece(id) {
            self.classify_wall_layer();
        }
    }

    /// C++ Pathfinder::removeWallPiece only compacts membership. The
    /// destructor reclassifies the allocated deck after unlinking the Object.
    pub(super) fn unregister_wall_piece(&mut self, id: u32) -> bool {
        let Some(index) = self.wall_pieces.iter().position(|piece| piece.id == id) else {
            return false;
        };
        self.wall_pieces.swap_remove(index);
        true
    }

    /// C++ `m_map[i][j].getConnectLayer()` (0 = LAYER_INVALID).
    pub fn ground_connect_layer(&self, pos: GridPos) -> u8 {
        self.bit_index(pos)
            .and_then(|idx| self.ground_connect.get(idx).copied())
            .unwrap_or(0)
    }

    pub fn first_bridge_layer_id(&self) -> Option<u8> {
        self.bridge_layers.first().map(|l| l.id)
    }

    /// Bind leftover/host bridge object id onto the matching span.
    pub fn bind_bridge_layer_object_id(
        &mut self,
        from_left: Vec3,
        from_right: Vec3,
        to_left: Vec3,
        to_right: Vec3,
        object_id: u32,
    ) {
        if object_id == 0 {
            return;
        }
        if let Some(layer) = self.bridge_layers.iter_mut().find(|layer| {
            span_xz_eq(layer.from_left, from_left)
                && span_xz_eq(layer.from_right, from_right)
                && span_xz_eq(layer.to_left, to_left)
                && span_xz_eq(layer.to_right, to_right)
        }) {
            layer.object_id = object_id;
        }
    }

    /// C++ `Pathfinder::findBrokenBridge` layer scan (destroyed + connectsZones).
    pub fn find_broken_bridge(&self, from: Vec3, to: Vec3) -> Option<ObjectId> {
        let from_c = self.world_to_grid(from);
        let to_c = self.world_to_grid(to);
        let zone1 = self.path_zone(from_c);
        let zone2 = self.path_zone(to_c);
        if zone1 == zone2 {
            return None;
        }
        for layer in &self.bridge_layers {
            if !layer.destroyed || layer.object_id == 0 {
                continue;
            }
            let mut found1 = false;
            let mut found2 = false;
            for &(x, y) in &layer.ground_connect_cells {
                let z = self.path_zone(GridPos::new(x, y));
                if z == 0 {
                    continue;
                }
                if z == zone1 {
                    found1 = true;
                }
                if z == zone2 {
                    found2 = true;
                }
                if found1 && found2 {
                    return Some(ObjectId(layer.object_id));
                }
            }
        }
        None
    }

    /// C++ `TerrainLogic::getLayerForDestination` (host Y-up).
    /// Nearest deck/ground height among bridges whose quad covers XZ.
    pub fn layer_for_destination(
        &self,
        pos: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> PathfindLayerEnum {
        let ground_y = ground_source.height_at(pos);
        let mut best_layer = PathfindLayerEnum::Ground;
        let mut best_distance = (pos.y - ground_y).abs();
        // C++ TerrainLogic::getLayerForDestination checks the wall first
        // when |z-ground| > wallHeight/2 (TerrainLogic.cpp:1674-1682).
        if best_distance > self.wall_height * 0.5 && self.is_point_on_wall(pos) {
            let delta = (pos.y - self.wall_height).abs();
            if delta < best_distance {
                best_layer = PathfindLayerEnum::Wall;
                best_distance = delta;
            }
        }
        let terrain = match ground_source {
            PathfindingGround::Receiving(terrain) => Some(*terrain),
            _ => None,
        };
        self.for_each_flight_bridge(terrain, pos, |layer, deck_y, _, _| {
            let delta = (pos.y - deck_y).abs();
            if delta < best_distance {
                best_layer = PathfindLayerEnum::from_u32(layer as u32);
                best_distance = delta;
            }
        });
        if best_layer != PathfindLayerEnum::Ground {
            return best_layer;
        }
        PathfindLayerEnum::Ground
    }

    pub(super) fn host_deck_layer_at(&self, pos: GridPos) -> Option<u8> {
        self.bridge_layers.iter().find_map(|layer| {
            if layer.id == LAYER_WALL_ID && self.wall_cells.bounds().is_some() && !self.wall_classified_as_bridge {
                return None;
            }
            layer.cells.get(&(pos.x, pos.y)).and_then(|(ty, _)| {
                if matches!(
                    *ty,
                    PathfindCellType::Impassable | PathfindCellType::BridgeImpassable
                ) {
                    None
                } else {
                    Some(layer.id)
                }
            })
        })
    }

    /// Resolve C++ getCell to the actual owning layer and cell type.
    /// PathfindLayer::getCell treats CELL_IMPASSABLE as absent, but retains
    /// CELL_BRIDGE_IMPASSABLE as a real, blocked layer cell.
    #[inline]
    pub(super) fn path_cell_on_layer(
        &self,
        pos: GridPos,
        requested: PathfindLayerEnum,
    ) -> (PathfindLayerEnum, PathfindCellType) {
        if (requested as u8) > PathfindLayerEnum::Ground as u8
            && let Some(ty) = self.layer_cell_type(requested as u8, pos)
            && ty != PathfindCellType::Impassable
        {
            return (requested, ty);
        }
        (PathfindLayerEnum::Ground, self.cell_type(pos))
    }

    /// C++ `Pathfinder::getCell(layer, x, y)` type (Impassable/missing → ground).
    pub fn resolved_cell_type(&self, layer: PathfindLayerEnum, pos: GridPos) -> PathfindCellType {
        self.path_cell_on_layer(pos, layer).1
    }

    /// C++ `Pathfinder::getCell(layer, x, y)` for locomotor selection.
    /// Off the map is Clear. A missing layer cell or layer `IMPASSABLE`
    /// falls through to the ground map. `BRIDGE_IMPASSABLE` stays on the layer.
    pub fn locomotor_cell_type(&self, pos: Vec3, layer: u8) -> PathfindCellType {
        let cell = self.world_to_grid(pos);
        if !self.is_valid_pos(cell) {
            return PathfindCellType::Clear;
        }
        if layer > 1
            && let Some(ty) = self.layer_cell_type(layer, cell)
            && ty != PathfindCellType::Impassable
        {
            return ty;
        }
        self.cell_type(cell)
    }

    #[inline]
    pub(super) fn type_passable_for(ty: PathfindCellType, surfaces: u32) -> bool {
        let cell_surfaces = match ty {
            PathfindCellType::Obstacle
            | PathfindCellType::Impassable
            | PathfindCellType::BridgeImpassable => SURFACE_AIR,
            PathfindCellType::Clear => SURFACE_GROUND | SURFACE_AIR,
            PathfindCellType::Water => SURFACE_WATER | SURFACE_AIR,
            PathfindCellType::Rubble => SURFACE_RUBBLE | SURFACE_AIR,
            PathfindCellType::Cliff => SURFACE_CLIFF | SURFACE_AIR,
        };
        (cell_surfaces & surfaces) != 0
    }

    /// `cell_passable_for` on `layer` (C++ `validMovementPosition(..., layer, ...)`).
    #[inline]
    pub fn cell_passable_for_layer(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        if !self.is_valid_pos(pos) {
            return false;
        }
        let (actual_layer, cell_type) = self.path_cell_on_layer(pos, layer);
        if actual_layer == PathfindLayerEnum::Ground && self.is_obstacle_fence(pos) && is_crusher {
            return true;
        }
        Self::type_passable_for(cell_type, surfaces)
    }

    pub(super) fn cell_center_xz(&self, pos: GridPos) -> (f32, f32) {
        let tl = self.cell_corner_xz(pos);
        (tl.x + self.grid_size * 0.5, tl.y + self.grid_size * 0.5)
    }

    pub(super) fn alloc_or_find_bridge_layer(
        &mut self,
        from_left: Vec3,
        from_right: Vec3,
        to_left: Vec3,
        to_right: Vec3,
    ) -> u8 {
        if let Some(existing) = self.bridge_layers.iter().find(|layer| {
            span_xz_eq(layer.from_left, from_left)
                && span_xz_eq(layer.from_right, from_right)
                && span_xz_eq(layer.to_left, to_left)
                && span_xz_eq(layer.to_right, to_right)
        }) {
            return existing.id;
        }
        self.reserve_bridge_layer(from_left, from_right, to_left, to_right)
    }

    /// C++ addBridge reserves the first unused slot, before map cells exist.
    /// Exhaustion must leave every previously admitted layer unchanged.
    pub(crate) fn reserve_bridge_layer(
        &mut self,
        from_left: Vec3,
        from_right: Vec3,
        to_left: Vec3,
        to_right: Vec3,
    ) -> u8 {
        let Some(id) = (2u8..=LAYER_WALL_ID).find(|id| {
            !self.bridge_layers.iter().any(|b| b.id == *id)
                && (*id != LAYER_WALL_ID || self.wall_cells.bounds().is_none())
        }) else {
            return PathfindLayerEnum::Ground as u8;
        };
        let bridge = HostBridgeLayer {
            id,
            from_left,
            from_right,
            to_left,
            to_right,
            cells: HashMap::new(),
            destroyed: false,
            object_id: 0,
            ground_connect_cells: Vec::new(),
        };
        self.flight_bridge_order.insert(0, id);
        self.bridge_layers.push(bridge);
        id
    }

    pub(super) fn disconnect_ground_from_layer(&mut self, layer_id: u8) {
        for slot in &mut self.ground_connect {
            if *slot == layer_id {
                *slot = 0;
            }
        }
    }

    /// C++ `PathfindLayer::classifyLayerMapCell` (AIPathfind.cpp:3647-3724).
    pub(super) fn classify_layer_map_cell(
        &self,
        pos: GridPos,
        corners: &[Vec3; 4],
        from_left: Vec3,
        from_right: Vec3,
        to_left: Vec3,
        to_right: Vec3,
    ) -> Option<(PathfindCellType, u8)> {
        let tl = self.cell_corner_xz(pos);
        let s = self.grid_size;
        let pts = [
            (tl.x, tl.y),
            (tl.x, tl.y + s),
            (tl.x + s, tl.y + s),
            (tl.x + s, tl.y),
        ];
        let mut count = 0u32;
        for (px, pz) in pts {
            if point_in_bridge_quad(px, pz, corners) {
                count += 1;
            }
        }
        let bounds = CellXz {
            lo_x: tl.x,
            lo_z: tl.y,
            hi_x: tl.x + s,
            hi_z: tl.y + s,
        };
        let mut ty = PathfindCellType::Impassable;
        let mut connect = 0u8;
        if count == 4 {
            ty = PathfindCellType::Clear;
        } else {
            if count != 0 {
                ty = PathfindCellType::BridgeImpassable;
            }
            if cell_on_bridge_side(&bounds, from_left, from_right, to_left, to_right, s) {
                ty = PathfindCellType::BridgeImpassable;
            } else {
                if cell_on_bridge_end(&bounds, from_left, from_right, to_left, to_right, s) {
                    ty = PathfindCellType::Clear;
                }
                if cell_is_bridge_entry(&bounds, from_left, from_right, to_left, to_right, s) {
                    ty = PathfindCellType::Clear;
                    connect = PathfindLayerEnum::Ground as u8;
                }
            }
        }
        if ty == PathfindCellType::Impassable {
            None
        } else {
            Some((ty, connect))
        }
    }

    pub(super) fn query_layer_enum(&self) -> PathfindLayerEnum {
        PathfindLayerEnum::from_u32(self.query_layer as u32)
    }

    /// C++ TerrainLogic::objectInteractsWithBridgeLayer for the receiving grid.
    pub(crate) fn object_interacts_with_bridge_layer(
        &self,
        pos: Vec3,
        minor_radius: f32,
        current_layer: u8,
        requested_layer: u8,
    ) -> bool {
        if requested_layer == PathfindLayerEnum::Ground as u8 {
            return false;
        }
        if requested_layer == PathfindLayerEnum::Wall as u8 {
            return current_layer == requested_layer || self.is_point_on_wall(pos);
        }
        let Some(bridge) = self.bridge_layers.iter().find(|bridge| bridge.id == requested_layer) else {
            return false;
        };
        if bridge.destroyed {
            return false;
        }
        let corners = [bridge.from_left, bridge.from_right, bridge.to_right, bridge.to_left];
        let radius = minor_radius + self.grid_size * 0.5;
        let bounds = CellXz {
            lo_x: pos.x - radius,
            lo_z: pos.z - radius,
            hi_x: pos.x + radius,
            hi_z: pos.z + radius,
        };
        (super::grid_flight::flight_point_on_bridge(pos, &corners)
            || cell_on_bridge_end(
                &bounds, bridge.from_left, bridge.from_right,
                bridge.to_left, bridge.to_right, self.grid_size,
            ))
            && (pos.y - bridge_deck_height(&corners, pos.x, pos.z)).abs()
                <= LAYER_Z_CLOSE_ENOUGH_F
    }

    /// C++ `TerrainLogic::objectInteractsWithBridgeEnd` (TerrainLogic.cpp:1799).
    pub(crate) fn object_interacts_with_bridge_end(
        &self,
        pos: Vec3,
        minor_radius: f32,
        layer: PathfindLayerEnum,
    ) -> bool {
        if layer == PathfindLayerEnum::Ground {
            return false;
        }
        let Some(bridge) = self
            .bridge_layers
            .iter()
            .find(|layer_rec| layer_rec.id == layer as u8)
        else {
            return false;
        };
        let r = minor_radius + self.grid_size * 0.5;
        let cell = CellXz {
            lo_x: pos.x - r,
            lo_z: pos.z - r,
            hi_x: pos.x + r,
            hi_z: pos.z + r,
        };
        if !cell_on_bridge_end(
            &cell,
            bridge.from_left,
            bridge.from_right,
            bridge.to_left,
            bridge.to_right,
            self.grid_size,
        ) {
            return false;
        }
        let corners = [
            bridge.from_left,
            bridge.from_right,
            bridge.to_right,
            bridge.to_left,
        ];
        let deck_h = bridge_deck_height(&corners, pos.x, pos.z);
        (pos.y - deck_h).abs() <= LAYER_Z_CLOSE_ENOUGH_F
    }
}
