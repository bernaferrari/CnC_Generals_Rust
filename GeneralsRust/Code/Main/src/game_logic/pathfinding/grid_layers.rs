use super::*;

impl HostWallPiece {
    pub(super) fn new(id: u32, pos: Vec3, orientation: f32, major: f32, minor: f32) -> Self {
        Self {
            id,
            pos_x: pos.x,
            pos_z: pos.z,
            orientation,
            major,
            minor,
            inverse_rotation: (-orientation).sin_cos(),
        }
    }
}

impl WallCells {
    pub(super) fn bounds(&self) -> Option<(GridPos, GridPos)> {
        self.bounds
    }

    pub(super) fn clear(&mut self) {
        self.cells.clear();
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
            self.cells.iter().copied().enumerate().filter_map(move |(index, ty)| {
                (ty != PathfindCellType::Impassable).then(|| {
                    let pos = GridPos::new(lo.x + (index % width) as i32, lo.y + (index / width) as i32);
                    (pos, ty)
                })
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
        self.cells.reserve(width * height);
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
            self.cells.extend(top.iter().zip(&bottom).map(|(top, bottom)| {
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
                if self.cells[index] != PathfindCellType::Clear {
                    continue;
                }
                let near_edge = (row - 1..=row + 1).any(|neighbor| {
                    let left = neighbor * width + col - 1;
                    self.cells[left..left + 3].iter().any(|ty| {
                        !matches!(ty, PathfindCellType::Clear | PathfindCellType::Cliff)
                    })
                });
                if near_edge {
                    self.cells[index] = PathfindCellType::Cliff;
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
    pub(super) fn terrain_zone_passable(ty: PathfindCellType) -> bool {
        // Terrain-only: structures (Obstacle) are ignored for UI zones.
        !matches!(
            ty,
            PathfindCellType::Water
                | PathfindCellType::Cliff
                | PathfindCellType::Impassable
                | PathfindCellType::BridgeImpassable
        )
    }

    /// Flood-fill terrain zones ignoring structure obstacles (C++ effectiveTerrainZone).
    pub fn rebuild_terrain_zones(&mut self) {
        let cells = self.terrain_zones.len();
        self.terrain_zones.fill(0);
        let mut next_zone = 1u16;
        let w = self.width;
        let h = self.height;
        for y in 0..h {
            for x in 0..w {
                let start = GridPos::new(x, y);
                let Some(sidx) = self.bit_index(start) else {
                    continue;
                };
                if self.terrain_zones[sidx] != 0 {
                    continue;
                }
                if !Self::terrain_zone_passable(self.cell_type_at_index(sidx)) {
                    continue;
                }
                let zone = next_zone;
                next_zone = next_zone.saturating_add(1);
                let mut stack = vec![start];
                while let Some(cur) = stack.pop() {
                    let Some(idx) = self.bit_index(cur) else {
                        continue;
                    };
                    if self.terrain_zones[idx] != 0 {
                        continue;
                    }
                    if !Self::terrain_zone_passable(self.cell_type_at_index(idx)) {
                        continue;
                    }
                    self.terrain_zones[idx] = zone;
                    stack.push(GridPos::new(cur.x + 1, cur.y));
                    stack.push(GridPos::new(cur.x - 1, cur.y));
                    stack.push(GridPos::new(cur.x, cur.y + 1));
                    stack.push(GridPos::new(cur.x, cur.y - 1));
                }
                let _ = cells;
            }
        }
        let mut zones = std::mem::take(&mut self.terrain_zones);
        self.merge_zones_via_connect_layer(&mut zones);
        self.terrain_zones = zones;
    }

    pub fn terrain_zone(&self, pos: GridPos) -> u16 {
        self.bit_index(pos)
            .and_then(|idx| self.terrain_zones.get(idx).copied())
            .unwrap_or(0)
    }

    /// C++ Pathfinder::clientSafeQuickDoesPathExistForUI (AIPathfind.cpp:8055).
    pub fn quick_path_exists_for_ui(&self, from: Vec3, to: Vec3) -> bool {
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        if self.cell_type(goal) == PathfindCellType::Cliff {
            return false;
        }
        let z1 = self.terrain_zone(start);
        let z2 = self.terrain_zone(goal);
        // C++ UNINITIALIZED_ZONE → false-positive true.
        if z1 == 0 || z2 == 0 {
            return true;
        }
        z1 == z2
    }

    /// Flood kind for structure-aware zones: same-type connectivity.
    /// C++ `calculateZones` joins only equal `getType()`; leftover
    /// `flood_fill_type`. Rubble is not Clear. Impassable / Obstacle /
    /// BridgeImpassable get real zone ids (not zone 0).
    pub(super) fn path_zone_flood_kind(ty: PathfindCellType) -> Option<u8> {
        Some(ty as u8)
    }

    pub(super) fn pair_water_ground(a: PathfindCellType, b: PathfindCellType) -> bool {
        matches!(
            (a, b),
            (PathfindCellType::Clear, PathfindCellType::Water)
                | (PathfindCellType::Water, PathfindCellType::Clear)
        )
    }

    pub(super) fn pair_ground_cliff(a: PathfindCellType, b: PathfindCellType) -> bool {
        matches!(
            (a, b),
            (PathfindCellType::Clear, PathfindCellType::Cliff)
                | (PathfindCellType::Cliff, PathfindCellType::Clear)
        )
    }

    pub(super) fn pair_ground_rubble(a: PathfindCellType, b: PathfindCellType) -> bool {
        matches!(
            (a, b),
            (PathfindCellType::Clear, PathfindCellType::Rubble)
                | (PathfindCellType::Rubble, PathfindCellType::Clear)
        )
    }

    /// C++ `crusherGround` — CELL_OBSTACLE-with-isObstacleFence <-> CELL_CLEAR.
    pub(super) fn pair_crusher_ground(
        a: PathfindCellType,
        b: PathfindCellType,
        a_fence: bool,
        b_fence: bool,
    ) -> bool {
        (a == PathfindCellType::Obstacle && a_fence && b == PathfindCellType::Clear)
            || (b == PathfindCellType::Obstacle && b_fence && a == PathfindCellType::Clear)
    }

    /// C++ `PathfindZoneManager::calculateZones` resolveZones
    /// (`AIPathfind.cpp:2629-2633`): CLEAR ground cells with
    /// `getConnectLayer() > LAYER_GROUND` merge with that bridge layer's
    /// zone in `m_hierarchicalZones`. Leftover `build_surface_combiners`
    /// already does this; live floods store the effective id on the cell.
    pub(super) fn merge_zones_via_connect_layer(&self, zones: &mut [u16]) {
        if zones.len() != self.ground_connect.len() {
            return;
        }
        let mut max_z = 0u16;
        for &z in zones.iter() {
            if z > max_z {
                max_z = z;
            }
        }
        if max_z == 0 {
            return;
        }
        let mut parent: Vec<u16> = (0..=max_z).collect();
        fn find(parent: &mut [u16], mut z: u16) -> u16 {
            while (z as usize) < parent.len() && parent[z as usize] != z {
                let p = parent[z as usize];
                if (p as usize) < parent.len() {
                    parent[z as usize] = parent[p as usize];
                }
                z = p;
            }
            z
        }
        fn union(parent: &mut [u16], a: u16, b: u16) {
            if a == 0 || b == 0 {
                return;
            }
            let pa = find(parent, a);
            let pb = find(parent, b);
            if pa == pb {
                return;
            }
            // C++ resolveZones keeps the lower zone id.
            if pa < pb {
                parent[pb as usize] = pa;
            } else {
                parent[pa as usize] = pb;
            }
        }
        // Union every CLEAR ground cell that shares a connectLayer
        // (equivalent to resolveZones(cell.zone, layer.zone)).
        let mut layer_rep = [0u16; 16];
        for (idx, &cl) in self.ground_connect.iter().enumerate() {
            if cl <= PathfindLayerEnum::Ground as u8 || (cl as usize) >= layer_rep.len() {
                continue;
            }
            if self.cell_type_at_index(idx) != PathfindCellType::Clear {
                continue;
            }
            let z = zones.get(idx).copied().unwrap_or(0);
            if z == 0 {
                continue;
            }
            let slot = cl as usize;
            if layer_rep[slot] == 0 {
                layer_rep[slot] = z;
            } else {
                union(&mut parent, layer_rep[slot], z);
            }
        }
        for z in zones.iter_mut() {
            if *z != 0 {
                *z = find(&mut parent, *z);
            }
        }
    }

    /// Structure-aware zones (C++ clientSafeQuickDoesPathExist).
    pub fn rebuild_path_zones(&mut self) {
        let mut zones = std::mem::take(&mut self.path_zones);
        zones.fill(0);
        let mut next_zone = 1u16;
        let (w, h) = (self.width.max(0) as usize, self.height.max(0) as usize);
        let mut pending = Vec::new();
        // Keep row-major component seeds so zone IDs retain their original order.
        for y in 0..h {
            for x in 0..w {
                let start = y * w + x;
                if zones[start] != 0 {
                    continue;
                }
                let Some(kind) = Self::path_zone_flood_kind(self.cell_type_at_index(start)) else {
                    continue;
                };
                let zone = next_zone;
                next_zone = next_zone.saturating_add(1);
                let matches_kind = |index| {
                    Self::path_zone_flood_kind(self.cell_type_at_index(index)) == Some(kind)
                };
                pending.push((y, x));
                while let Some((row, column)) = pending.pop() {
                    let offset = row * w;
                    let is_open = |index| zones[index] == 0 && matches_kind(index);
                    if !is_open(offset + column) {
                        continue;
                    }
                    let mut left = column;
                    while left > 0 && is_open(offset + left - 1) {
                        left -= 1;
                    }
                    let mut right = column + 1;
                    while right < w && is_open(offset + right) {
                        right += 1;
                    }
                    zones[offset + left..offset + right].fill(zone);
                    // Each adjacent open run needs only one seed. Processing it
                    // extends the span beyond the overlap with the current row.
                    for neighbor in [row.checked_sub(1), (row + 1 < h).then_some(row + 1)]
                        .into_iter()
                        .flatten()
                    {
                        let offset = neighbor * w;
                        let mut in_run = false;
                        for x in left..right {
                            let open = zones[offset + x] == 0 && matches_kind(offset + x);
                            if open && !in_run {
                                pending.push((neighbor, x));
                            }
                            in_run = open;
                        }
                    }
                }
            }
        }
        self.merge_zones_via_connect_layer(&mut zones);
        self.path_zones = zones;
        self.path_zone_equiv = self.compute_path_zone_equivalences();
        self.build_surface_combiners();
    }

    /// True when `goal` is sealed off from `start` and every blocking cell on
    /// the separating boundary is a CELL_OBSTACLE structure (no terrain
    /// Impassable / BridgeImpassable). C++ `AIUpdateInterface::computePath`
    /// (AIUpdate.cpp:1713-1717) walks a unit to the closest reachable cell
    /// when `Pathfinder::findPath` fails — the classic click-on-a-building
    /// case `Pathfinder::findClosestPath` exists for. A boundary that mixes
    /// terrain walls with a doze-able obstacle gap is terrain-sealed: the
    /// pathfinder fails closed like `Pathfinder::findPath` itself
    /// (AIPathfind.cpp:6364-6436) so non-dozers cannot dozerHack the gap.
    pub(super) fn structure_sealed_goal(&self, start: GridPos, goal: GridPos) -> bool {
        if !self.is_valid_pos(start) || !self.is_valid_pos(goal) {
            return false;
        }
        let blocking = |p: GridPos| {
            matches!(
                self.cell_type(p),
                PathfindCellType::Obstacle
                    | PathfindCellType::Impassable
                    | PathfindCellType::BridgeImpassable
            )
        };
        let mut visited = vec![false; (self.width * self.height) as usize];
        let mut stack = vec![start];
        if let Some(idx) = self.bit_index(start) {
            visited[idx] = true;
        }
        let mut boundary: Vec<GridPos> = Vec::new();
        while let Some(cur) = stack.pop() {
            if cur == goal {
                return false;
            }
            for n in [
                GridPos::new(cur.x + 1, cur.y),
                GridPos::new(cur.x - 1, cur.y),
                GridPos::new(cur.x, cur.y + 1),
                GridPos::new(cur.x, cur.y - 1),
            ] {
                if !self.is_valid_pos(n) {
                    continue;
                }
                let Some(idx) = self.bit_index(n) else {
                    continue;
                };
                if visited[idx] {
                    continue;
                }
                if blocking(n) {
                    if !boundary.contains(&n) {
                        boundary.push(n);
                    }
                    continue;
                }
                visited[idx] = true;
                stack.push(n);
            }
        }
        !boundary.is_empty()
            && boundary
                .iter()
                .all(|c| self.cell_type(*c) == PathfindCellType::Obstacle)
    }

    /// Leftover `ZoneManager::build_surface_combiners` (GROUND+WATER / GROUND+CLIFF).
    pub(super) fn build_surface_combiners(&mut self) {
        let mut max_z = 0u16;
        for &z in &self.path_zones {
            if z > max_z {
                max_z = z;
            }
        }
        let n = max_z as usize + 1;
        let mut water: Vec<u16> = (0..n as u16).collect();
        let mut cliff: Vec<u16> = (0..n as u16).collect();
        let mut rubble: Vec<u16> = (0..n as u16).collect();
        let mut crusher: Vec<u16> = (0..n as u16).collect();
        let resolve = |table: &mut [u16], a: u16, b: u16| {
            if a == 0 || b == 0 || a == b {
                return;
            }
            let za = table.get(a as usize).copied().unwrap_or(a);
            let zb = table.get(b as usize).copied().unwrap_or(b);
            if za == zb {
                return;
            }
            let final_z = za.min(zb);
            for z in table.iter_mut() {
                if *z == za || *z == zb {
                    *z = final_z;
                }
            }
        };
        let w = self.width;
        let h = self.height;
        for y in 0..h {
            for x in 0..w {
                let Some(idx) = self.bit_index(GridPos::new(x, y)) else {
                    continue;
                };
                let z1 = self.path_zones[idx];
                if z1 == 0 {
                    continue;
                }
                let t1 = self.cell_type_at_index(idx);
                if x > 0 {
                    if let Some(nidx) = self.bit_index(GridPos::new(x - 1, y)) {
                        let z0 = self.path_zones[nidx];
                        let t0 = self.cell_type_at_index(nidx);
                        if z0 != 0 && z0 != z1 {
                            if Self::pair_crusher_ground(
                                t0,
                                t1,
                                Self::bit_test(&self.fence_bits, nidx),
                                Self::bit_test(&self.fence_bits, idx),
                            ) {
                                resolve(&mut crusher, z0, z1);
                            }
                            if Self::pair_water_ground(t0, t1) {
                                resolve(&mut water, z0, z1);
                            } else if Self::pair_ground_rubble(t0, t1) {
                                resolve(&mut rubble, z0, z1);
                            } else if Self::pair_ground_cliff(t0, t1) {
                                resolve(&mut cliff, z0, z1);
                            }
                        }
                    }
                }
                if y > 0 {
                    if let Some(nidx) = self.bit_index(GridPos::new(x, y - 1)) {
                        let z0 = self.path_zones[nidx];
                        let t0 = self.cell_type_at_index(nidx);
                        if z0 != 0 && z0 != z1 {
                            if Self::pair_crusher_ground(
                                t0,
                                t1,
                                Self::bit_test(&self.fence_bits, nidx),
                                Self::bit_test(&self.fence_bits, idx),
                            ) {
                                resolve(&mut crusher, z0, z1);
                            }
                            if Self::pair_water_ground(t0, t1) {
                                resolve(&mut water, z0, z1);
                            } else if Self::pair_ground_rubble(t0, t1) {
                                resolve(&mut rubble, z0, z1);
                            } else if Self::pair_ground_cliff(t0, t1) {
                                resolve(&mut cliff, z0, z1);
                            }
                        }
                    }
                }
            }
        }
        self.ground_water_zones = water;
        self.ground_cliff_zones = cliff;
        self.ground_rubble_zones = rubble;
        self.crusher_zones = crusher;
    }

    /// CPP terrain() / m_terrainZones: fold OBSTACLE into CLEAR in the
    /// existing path-zone namespace. Water/cliff/rubble keep distinct zones
    /// C++ `m_terrainZones` (AIPathfind.cpp:2217): the terrain-equivalence
    /// table is computed once when zones are built, not per query.
    pub(super) fn terrain_path_zone_equivalences(&self) -> &[u16] {
        &self.path_zone_equiv
    }

    /// Recompute `path_zone_equiv` over the current `path_zones`
    /// so the ordinary locomotor surface combiners still apply afterward.
    fn compute_path_zone_equivalences(&self) -> Vec<u16> {
        let max_zone = self.path_zones.iter().copied().max().unwrap_or(0);
        // Union-find over zone ids; each component's root is its smallest
        // zone id, matching the previous linear-scan merge (which always
        // collapsed a pair toward the minimum representative).
        let mut parent: Vec<u16> = (0..=max_zone).collect();
        fn find(parent: &mut [u16], mut x: u16) -> u16 {
            while parent[x as usize] != x {
                let next = parent[x as usize];
                parent[x as usize] = parent[next as usize];
                x = parent[x as usize];
            }
            x
        }
        let terrain_type = |kind| {
            if kind == PathfindCellType::Obstacle {
                PathfindCellType::Clear
            } else {
                kind
            }
        };
        for y in 0..self.height {
            for x in 0..self.width {
                let cell = GridPos::new(x, y);
                let zone = self.path_zone(cell);
                for neighbor in [GridPos::new(x - 1, y), GridPos::new(x, y - 1)] {
                    if !self.is_valid_pos(neighbor)
                        || terrain_type(self.cell_type(cell))
                            != terrain_type(self.cell_type(neighbor))
                    {
                        continue;
                    }
                    let other = self.path_zone(neighbor);
                    if zone == 0 || other == 0 {
                        continue;
                    }
                    let a = find(&mut parent, zone);
                    let b = find(&mut parent, other);
                    if a == b {
                        continue;
                    }
                    parent[a.max(b) as usize] = a.min(b);
                }
            }
        }
        (0..=max_zone)
            .map(|zone| find(&mut parent, zone))
            .collect()
    }

    /// C++ `PathfindZoneManager::getEffectiveZone` (AIPathfind.cpp:3118).
    /// Crusher maps `m_crusherZones` BEFORE ground-cliff/water/rubble lookups.
    pub(super) fn get_effective_zone(&self, surfaces: u32, crusher: bool, mut zone: u16) -> u16 {
        if (surfaces & SURFACE_AIR) != 0 {
            return 1;
        }
        if (surfaces & SURFACE_GROUND) != 0
            && (surfaces & SURFACE_WATER) != 0
            && (surfaces & SURFACE_CLIFF) != 0
        {
            return 1;
        }
        if zone == 0 {
            return 0;
        }
        if crusher {
            if let Some(&z) = self.crusher_zones.get(zone as usize) {
                zone = z;
            }
        }
        if (surfaces & SURFACE_GROUND) != 0 && (surfaces & SURFACE_CLIFF) != 0 {
            return self
                .ground_cliff_zones
                .get(zone as usize)
                .copied()
                .unwrap_or(zone);
        }
        if (surfaces & SURFACE_GROUND) != 0 && (surfaces & SURFACE_WATER) != 0 {
            return self
                .ground_water_zones
                .get(zone as usize)
                .copied()
                .unwrap_or(zone);
        }
        if (surfaces & SURFACE_GROUND) != 0 && (surfaces & SURFACE_RUBBLE) != 0 {
            return self
                .ground_rubble_zones
                .get(zone as usize)
                .copied()
                .unwrap_or(zone);
        }
        zone
    }

    pub fn path_zone(&self, pos: GridPos) -> u16 {
        self.bit_index(pos)
            .and_then(|idx| self.path_zones.get(idx).copied())
            .unwrap_or(0)
    }

    /// C++ assigns one zone to each layer, then joins it to connected ground
    /// zones. The ground cell below a deck is a separate pathfinding cell.
    pub(super) fn path_zone_on_layer(&self, pos: GridPos, layer: PathfindLayerEnum) -> u16 {
        let (actual, _) = self.path_cell_on_layer(pos, layer);
        if actual == PathfindLayerEnum::Ground {
            return self.path_zone(pos);
        }
        if let Some(bridge) = self
            .bridge_layers
            .iter()
            .find(|bridge| bridge.id == actual as u8)
        {
            for &(x, y) in &bridge.ground_connect_cells {
                let ground = GridPos::new(x, y);
                if self.ground_connect_layer(ground) == bridge.id
                    && self.cell_type(ground) == PathfindCellType::Clear
                {
                    let zone = self.path_zone(ground);
                    if zone != 0 {
                        return zone;
                    }
                }
            }
        }
        // An unconnected layer has its own zone, disjoint from ground zones.
        // Zero retains the existing meaning of zones not having been built.
        let max_zone = self.path_zones.iter().copied().max().unwrap_or(0);
        if max_zone == 0 {
            0
        } else {
            max_zone.checked_add(actual as u16).unwrap_or_else(|| {
                // Near the u16 limit, use a free ground-zone ID below the
                // maximum rather than collapsing distinct layers together.
                let used: std::collections::HashSet<u16> =
                    self.path_zones.iter().copied().collect();
                (1..=max_zone)
                    .rev()
                    .filter(|zone| !used.contains(zone))
                    .nth(actual as usize)
                    .unwrap_or(0)
            })
        }
    }

    /// Leftover `ZoneManager::are_connected` — effective-zone compare.
    pub(super) fn zones_connected(
        &self,
        start: GridPos,
        goal: GridPos,
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        if !self.is_valid_pos(start) || !self.is_valid_pos(goal) {
            return false;
        }
        let z1 = self.path_zone(start);
        let z2 = self.path_zone(goal);
        if z1 == 0 || z2 == 0 {
            return true;
        }
        self.get_effective_zone(surfaces, is_crusher, z1)
            == self.get_effective_zone(surfaces, is_crusher, z2)
    }

    /// C++ Pathfinder::clientSafeQuickDoesPathExist (structure-aware, ground).
    pub fn quick_path_exists(&self, from: Vec3, to: Vec3) -> bool {
        self.quick_path_exists_for(from, to, SURFACE_GROUND)
    }

    /// C++ `clientSafeQuickDoesPathExist` with locomotor surfaces.
    pub fn quick_path_exists_for(&self, from: Vec3, to: Vec3, surfaces: u32) -> bool {
        self.quick_path_exists_for_crusher(from, to, surfaces, false)
    }

    /// C++ `clientSafeQuickDoesPathExist` with surfaces + crusher combiners.
    pub fn quick_path_exists_for_crusher(
        &self,
        from: Vec3,
        to: Vec3,
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        self.quick_path_exists_on_layers(
            start,
            PathfindLayerEnum::Ground,
            goal,
            PathfindLayerEnum::Ground,
            surfaces,
            is_crusher,
        )
    }

    /// Resolve each endpoint against the terrain belonging to this query.
    pub(super) fn quick_path_exists_with_ground(
        &self,
        from: Vec3,
        to: Vec3,
        surfaces: u32,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.quick_path_exists_on_layers(
            self.world_to_grid(from),
            self.layer_for_destination(from, ground_source),
            self.world_to_grid(to),
            self.layer_for_destination(to, ground_source),
            surfaces,
            false,
        )
    }

    /// C++ checks the resolved cells and their zones on the actual endpoint layers.
    pub(super) fn quick_path_exists_on_layers(
        &self,
        start: GridPos,
        start_layer: PathfindLayerEnum,
        goal: GridPos,
        goal_layer: PathfindLayerEnum,
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        let start_type = self.resolved_cell_type(start_layer, start);
        let goal_type = self.resolved_cell_type(goal_layer, goal);
        if goal_type == PathfindCellType::Cliff
            || !self.cell_passable_for_layer(goal, goal_layer, surfaces, is_crusher)
        {
            return false;
        }
        let z1 = self.path_zone_on_layer(start, start_layer);
        let z2 = self.path_zone_on_layer(goal, goal_layer);
        if z1 == 0 || z2 == 0 {
            // Uninitialized: treat as possible (C++ UNINITIALIZED_ZONE).
            return true;
        }
        if start_type == PathfindCellType::Obstacle
            || goal_type == PathfindCellType::Obstacle
        {
            let terrain = self.terrain_path_zone_equivalences();
            let terrain_effective = |zone: u16| {
                let zone = terrain.get(zone as usize).copied().unwrap_or(zone);
                let zone = self.get_effective_zone(surfaces, is_crusher, zone);
                terrain.get(zone as usize).copied().unwrap_or(zone)
            };
            return terrain_effective(z1) == terrain_effective(z2);
        }
        self.get_effective_zone(surfaces, is_crusher, z1)
            == self.get_effective_zone(surfaces, is_crusher, z2)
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
            self.wall_cells.bounds().expect("allocated wall layer has bounds")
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
                if connect == PathfindLayerEnum::Ground as u8 {
                    if let Some(idx) = self.bit_index(pos) {
                        if let Some(slot) = self.ground_connect.get_mut(idx) {
                            *slot = layer_id;
                        }
                    }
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
        if self.wall_pieces.is_empty() {
            return false;
        }
        let cell = self.world_to_grid(pos);
        matches!(
            self.layer_cell_type(LAYER_WALL_ID, cell),
            Some(PathfindCellType::Clear)
        )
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
        let (s, c) = piece.orientation.sin_cos();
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
        if (requested as u8) > PathfindLayerEnum::Ground as u8 {
            if let Some(ty) = self.layer_cell_type(requested as u8, pos) {
                if ty != PathfindCellType::Impassable {
                    return (requested, ty);
                }
            }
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
        if layer > 1 {
            if let Some(ty) = self.layer_cell_type(layer, cell) {
                if ty != PathfindCellType::Impassable {
                    return ty;
                }
            }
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

    /// Whether the resolved C++ PathfindCell already owns an info record.
    /// Occupancy, aircraft goals and obstacle cells retain their info between
    /// searches; a free cell receives the next query's coordinates instead.
    pub(super) fn has_retained_cell_info(&self, pos: GridPos, layer: PathfindLayerEnum) -> bool {
        let (resolved_layer, cell_type) = self.path_cell_on_layer(pos, layer);
        if self
            .occupancy_unit_ids(pos, resolved_layer)
            .is_some_and(|(position, goal)| position != 0 || goal != 0)
        {
            return true;
        }
        cell_type == PathfindCellType::Obstacle
            || (resolved_layer == PathfindLayerEnum::Ground && self.goal_aircraft(pos) != 0)
    }

    /// C++ getCell occupancy resolves missing or impassable layer cells to ground.
    pub(super) fn occupancy_bits(&self, pos: GridPos, layer: PathfindLayerEnum) -> OccBits {
        self.raw_occupancy_bits(pos, layer)
            .ignoring_unit(self.query_ignore_unit_id)
    }

    /// Cell observations without the current search's ignore filter.
    #[inline]
    pub(super) fn raw_occupancy_bits(&self, pos: GridPos, layer: PathfindLayerEnum) -> OccBits {
        self.raw_occupancy_bits_with(pos, layer, |id| {
            self.query_occupants.get(&id).copied().flatten()
        })
    }

    /// Cell observations with occupant facts from an explicit source.
    #[inline]
    pub(super) fn raw_occupancy_bits_with(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        facts: impl Fn(u32) -> Option<OccupantFacts>,
    ) -> OccBits {
        let Some((position, goal)) = self.occupancy_unit_ids(pos, layer) else {
            return OccBits::default();
        };
        OccBits::from_cell(goal, position, facts)
    }

    /// Stored position and goal IDs on the C++ `getCell` resolved layer.
    /// Consumers that only use these identities avoid resolving either owner's facts.
    #[inline]
    pub(super) fn occupancy_unit_ids(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<(u32, u32)> {
        if layer.is_elevated()
            && self
                .layer_cell_type(layer as u8, pos)
                .is_some_and(|ty| ty != PathfindCellType::Impassable)
        {
            let occ = self.layer_occ.get(&(layer as u8))?;
            let key = (pos.x, pos.y);
            return Some((
                occ.occ_pos_unit.get(&key).copied().unwrap_or(0),
                occ.occ_goal_unit.get(&key).copied().unwrap_or(0),
            ));
        }
        let index = self.bit_index(pos)?;
        Some((self.occ_pos_unit[index], self.occ_goal_unit[index]))
    }

    #[inline]
    pub(super) fn position_occupant_facts(&self, position: u32, mover: u32) -> Option<OccupantFacts> {
        if position == 0 || position == mover || position == self.query_ignore_unit_id {
            return None;
        }
        self.query_occupants.get(&position).copied().flatten()
    }

    /// Resolve one stored occupant as `mover` observes it in the receiving
    /// world (C++ `findObjectByID`, `obj->getRelationship(unit)` and
    /// `canCrushOrSquish`, AIPathfind.cpp:4943-4953, 5009-5063). `None` when the
    /// occupant no longer exists, which C++ skips (`if (unit)`).
    pub(super) fn resolve_occupant(
        objects: HostObjectRead<'_>,
        mover: Option<&Object>,
        id: u32,
        player_ally_masks: &[u16; 16],
    ) -> Option<OccupantFacts> {
        let unit = objects.lookup(&ObjectId(id))?;
        // Order matters: whether the seeker considers the unit an ally.
        let allied = mover.is_some_and(|mover| match objects.relationship(mover, unit) {
            Some(relationship) => relationship == game_engine::common::game_common::Relationship::Allies,
            None => Self::player_mask_allied(mover, unit, player_ally_masks),
        });
        Some(OccupantFacts {
            allied,
            has_ai: unit.has_ai_update_interface(),
            infantry: unit.is_kind_of(KindOf::Infantry),
            can_crush: mover.is_some_and(|mover| mover.can_crush_or_squish(unit, false)),
            crushable_level: unit.crushable_level,
        })
    }

    /// Resolve every stored occupant as the query seeker observes it, from the
    /// receiving world's live objects, for this search's occupancy checks.
    pub fn bind_query_occupants(
        &mut self,
        objects: HostObjectRead<'_>,
        seeker: Option<ObjectId>,
    ) {
        // Without a live seeker, C++ checks run with `obj == NULL`.
        let mover = seeker.filter(|id| id.0 != 0).and_then(|id| objects.lookup(&id));
        self.query_occupants_seeker = mover.map_or(0, |mover| mover.id.0);
        self.query_seeker_infantry = mover.is_some_and(|mover| mover.is_kind_of(KindOf::Infantry));
        self.query_occupants.clear();
        // Release historical peak capacity after large drops in occupancy.
        let peak_limit = self.occupant_slots.len().saturating_mul(4).max(64);
        if self.occupant_slots.capacity() > peak_limit {
            self.occupant_slots.shrink_to_fit();
        }
        if self.query_occupants.capacity() > peak_limit {
            self.query_occupants.shrink_to(self.occupant_slots.len().max(16));
        }
        let ally_masks = &self.player_ally_masks;
        for &id in self.occupant_slots.keys() {
            self.query_occupants.insert(id, Self::resolve_occupant(objects, mover, id, ally_masks));
        }
    }

    /// Relationship for an object view without its world's player/team tables
    /// (standalone grid fixtures): owner-player ALLIES via the admitted masks.
    fn player_mask_allied(mover: &Object, unit: &Object, player_ally_masks: &[u16; 16]) -> bool {
        let owner = |object: &Object| object.owner_player_id.unwrap_or(object.team as u32);
        let (seeker, other) = (owner(mover), owner(unit));
        seeker == other || player_ally_masks[seeker.min(15) as usize] & (1u16 << other.min(15)) != 0
    }

    pub(super) fn occupancy_cost(
        &self,
        pos: GridPos,
        seeker_is_infantry: bool,
        start: Option<GridPos>,
    ) -> Option<f32> {
        self.occupancy_cost_on_layer(pos, seeker_is_infantry, start, self.query_layer_enum())
    }

    /// One cell of C++ `checkForMovement` with `considerTransient == false`
    /// (AIPathfind.cpp:4971-5075) as consumed by `examineNeighboringCells`
    /// (AIPathfind.cpp:6241-6291): `None` is `enemyFixed`; otherwise the extra
    /// cost of `allyMoving` near the start plus `allyFixedCount > 0`.
    pub(super) fn occupancy_cost_on_layer(
        &self,
        pos: GridPos,
        seeker_is_infantry: bool,
        start: Option<GridPos>,
        layer: PathfindLayerEnum,
    ) -> Option<f32> {
        const ALLY_COST: f32 = 3.0 * std::f32::consts::SQRT_2;
        // `if (!obj) return true;` and NO_UNITS / own position: nothing to check.
        if self.query_occupants_seeker == 0 {
            return Some(0.0);
        }
        let Some((position, goal)) = self.occupancy_unit_ids(pos, layer) else {
            return Some(0.0);
        };
        let Some(occupant) = self.position_occupant_facts(position, self.query_occupants_seeker)
        else {
            return Some(0.0);
        };
        if position != goal {
            // Moving units are only checked when considering transients; an
            // allied one still marks allyMoving.
            let near = start.is_some_and(|s| (pos.x - s.x).abs() < 10 && (pos.y - s.y).abs() < 10);
            return Some(if occupant.allied && near {
                ALLY_COST
            } else {
                0.0
            });
        }
        // UNIT_PRESENT_FIXED.
        if seeker_is_infantry && occupant.infantry {
            return Some(0.0); // INFANTRY_MOVES_THROUGH_INFANTRY
        }
        if occupant.allied {
            return Some(ALLY_COST);
        }
        occupant.can_crush.then_some(0.0)
    }

    /// C++ `checkForMovement` occupancy used by `patchPath`
    /// (AIPathfind.cpp:10419-10442): any `allyFixedCount` or `enemyFixed` stops
    /// the patch.
    pub(super) fn patch_cell_occupied(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        consider_transient: bool,
        seeker_is_infantry: bool,
        radius: i32,
        center_in_cell: bool,
    ) -> bool {
        let above = if center_in_cell { radius + 1 } else { radius };
        for x in (cell.x - radius)..(cell.x + above) {
            for y in (cell.y - radius)..(cell.y + above) {
                let p = GridPos::new(x, y);
                if !self.is_valid_pos(p) {
                    return true;
                }
                if self.patch_occupant_blocks(p, layer, consider_transient, seeker_is_infantry) {
                    return true;
                }
            }
        }
        false
    }

    /// One cell of C++ `checkForMovement` for `patchPath`: a checked occupant
    /// (fixed, or moving when transients count) that the seeker considers an
    /// ally, or cannot crush, blocks (AIPathfind.cpp:5007-5066).
    pub(super) fn patch_occupant_blocks(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
        consider_transient: bool,
        seeker_is_infantry: bool,
    ) -> bool {
        if self.query_occupants_seeker == 0 {
            return false;
        }
        let Some((position, goal)) = self.occupancy_unit_ids(pos, layer) else {
            return false;
        };
        if position != goal && !consider_transient {
            return false;
        }
        self.position_occupant_facts(position, self.query_occupants_seeker)
            .is_some_and(|occupant| {
                !(seeker_is_infantry && occupant.infantry) && (occupant.allied || !occupant.can_crush)
            })
    }

    /// C++ `PathfindCell::getConnectLayer` hop target (same XY, other layer).
    pub(super) fn connect_layer_of(
        &self,
        pos: GridPos,
        current: PathfindLayerEnum,
    ) -> Option<PathfindLayerEnum> {
        if matches!(
            current,
            PathfindLayerEnum::Ground | PathfindLayerEnum::Invalid
        ) {
            let cl = self.ground_connect_layer(pos);
            if cl != 0 {
                return Some(PathfindLayerEnum::from_u32(cl as u32));
            }
            return None;
        }
        if current as u8 == LAYER_WALL_ID && self.wall_cells.bounds().is_some() && !self.wall_classified_as_bridge {
            return None;
        }
        self.bridge_layers
            .iter()
            .find(|layer| layer.id == current as u8)
            .and_then(|layer| layer.cells.get(&(pos.x, pos.y)))
            .and_then(|(_, connect)| {
                if *connect != 0 && *connect != current as u8 {
                    Some(PathfindLayerEnum::from_u32(*connect as u32))
                } else {
                    None
                }
            })
    }

    /// C++ `Pathfinder::checkChangeLayers` (AIPathfind.cpp:5942-5981).
    /// Enqueue the same-XY connect-layer cell at parent cost if not closed.
    pub(super) fn enqueue_connect_layer(
        &self,
        cell: GridPos,
        layer: PathfindLayerEnum,
        g: i32,
        f: i32,
        closed: &HashSet<(i32, i32, u8)>,
        g_score: &mut HashMap<(i32, i32, u8), i32>,
        enqueue: &mut impl FnMut(i32, i32, i32, i32, u8),
    ) -> bool {
        let Some(cl) = self.connect_layer_of(cell, layer) else {
            return false;
        };
        let lid = cl as u8;
        let key = (cell.x, cell.y, lid);
        if closed.contains(&key) {
            return false;
        }
        if g_score.get(&key).is_some_and(|&og| g >= og) {
            return false;
        }
        g_score.insert(key, g);
        enqueue(f, g, cell.x, cell.y, lid);
        true
    }

    /// C++ `examineNeighboringCells` attackDistance occupancy (AIPathfind.cpp:6228-6310).
    /// `None` = enemyFixed skip. Extra is added to the ortho/diag step.
    pub(super) fn attack_step_occupancy(
        &self,
        pos: GridPos,
        start: GridPos,
        seeker_is_infantry: bool,
        is_vehicle: bool,
        layer: PathfindLayerEnum,
    ) -> Option<i32> {
        const COST_ORTHO: i32 = 10;
        let movement = self.occupancy_cost_on_layer(pos, seeker_is_infantry, Some(start), layer)?;
        let mut extra = (movement * 10.0).round() as i32;
        // checkForMovement sets allyGoal from the cell flags alone, before the
        // own/ignored-unit checks (AIPathfind.cpp:4996-4998): UNIT_GOAL or
        // UNIT_GOAL_OTHER_MOVING, whatever the goal owner's relationship.
        let raw = self.raw_occupancy_bits(pos, layer);
        if raw.goal_unit != 0 && raw.goal_unit != raw.pos_unit {
            extra += if is_vehicle { 3 * COST_ORTHO } else { COST_ORTHO };
        }
        Some(extra)
    }

    /// C++ `Pathfinder::updatePos` / `updateGoal` cell stamp. Return the
    /// previous owner only when a ground or layered slot actually changes.
    pub(super) fn replace_occupancy_slot(
        &mut self,
        pos: GridPos,
        goal: bool,
        unit_id: u32,
        layer: PathfindLayerEnum,
    ) -> Option<u32> {
        let previous = if (layer as u8) > PathfindLayerEnum::Ground as u8
            && self.layer_cell_type(layer as u8, pos).is_some()
        {
            let occ = self.layer_occ.entry(layer as u8).or_default();
            let key = (pos.x, pos.y);
            if goal {
                // C++ stores one goal unit per cell: a newer owner replaces it.
                occ.occ_goal_unit.insert(key, unit_id).unwrap_or(0)
            } else {
                let previous = occ.occ_pos_unit.get(&key).copied().unwrap_or(0);
                let goal_id = occ.occ_goal_unit.get(&key).copied().unwrap_or(0);
                if previous != 0 && previous == goal_id {
                    return None;
                }
                occ.occ_pos_unit.insert(key, unit_id);
                previous
            }
        } else {
            let idx = self.bit_index(pos)?;
            let slot = if goal {
                &mut self.occ_goal_unit[idx]
            } else {
                let previous = self.occ_pos_unit[idx];
                if previous != 0 && previous == self.occ_goal_unit[idx] {
                    return None;
                }
                &mut self.occ_pos_unit[idx]
            };
            std::mem::replace(slot, unit_id)
        };
        (previous != unit_id).then_some(previous)
    }

    #[cfg(test)]
    pub(super) fn mark_occupancy(
        &mut self,
        pos: GridPos,
        goal: bool,
        unit_id: u32,
        layer: PathfindLayerEnum,
    ) {
        let mut changes = FootprintOccupancyChanges::new();
        changes.record(self.replace_occupancy_slot(pos, goal, unit_id, layer));
        self.count_footprint_occupancy(changes, goal, unit_id);
    }

    pub(super) fn count_footprint_occupancy(
        &mut self,
        mut changes: FootprintOccupancyChanges,
        goal: bool,
        unit_id: u32,
    ) {
        if unit_id != 0 && changes.added != 0 {
            *self.occupant_slots.entry(unit_id).or_default().count_mut(goal) += changes.added;
        }
        let displaced = &mut changes.displaced[..changes.displaced_count];
        displaced.sort_unstable();
        for same_owner in displaced.chunk_by(|a, b| a == b) {
            self.remove_occupant_slots(same_owner[0], goal, same_owner.len());
        }
    }

    pub(super) fn remove_occupant_slots(&mut self, unit_id: u32, goal: bool, count: usize) {
        if unit_id == 0 || count == 0 {
            return;
        }
        let mut entry = match self.occupant_slots.entry(unit_id) {
            std::collections::hash_map::Entry::Occupied(entry) => entry,
            std::collections::hash_map::Entry::Vacant(_) => unreachable!("missing cell owner"),
        };
        let slots = entry.get_mut().count_mut(goal);
        *slots = slots.checked_sub(count).expect("removed more slots than the owner claimed");
        if entry.get().is_empty() {
            entry.remove();
        }
    }

    /// Bulk grid replacement and layer removal copy/drop raw cell storage.
    pub(super) fn rebuild_occupant_slots(&mut self) {
        self.occupant_slots.clear();
        let positions = self.occ_pos_unit.iter().chain(
            self.layer_occ.values().flat_map(|layer| layer.occ_pos_unit.values()),
        );
        for &id in positions.filter(|&&id| id != 0) {
            self.occupant_slots.entry(id).or_default().positions += 1;
        }
        let goals = self.occ_goal_unit.iter().chain(
            self.layer_occ.values().flat_map(|layer| layer.occ_goal_unit.values()),
        );
        for &id in goals.filter(|&&id| id != 0) {
            self.occupant_slots.entry(id).or_default().goals += 1;
        }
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
