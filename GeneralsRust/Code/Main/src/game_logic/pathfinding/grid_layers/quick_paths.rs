//! Quick reachability queries over static terrain and locomotor-specific zones.
use super::*;

impl PathfindingGrid {
    pub fn rebuild_path_zones(&mut self) {
        self.connectivity.rebuild(
            &mut self.path_zones,
            self.width.max(0) as usize,
            |i| Self::decode_cell(self.cell_types[i]),
            |i| Self::bit_test(&self.fence_bits, i),
            &self.ground_connect,
        );
    }

    pub(in crate::game_logic::pathfinding) fn terrain_path_zone_equivalences(&self) -> &[u16] {
        self.connectivity.terrain()
    }

    pub(in crate::game_logic::pathfinding) fn get_effective_zone(
        &self,
        surfaces: u32,
        crusher: bool,
        zone: u16,
    ) -> u16 {
        self.connectivity.effective_zone(surfaces, crusher, zone)
    }

    pub fn terrain_zone(&self, pos: GridPos) -> u16 {
        self.terrain_zone_equiv(self.path_zone(pos))
    }

    /// C++ Pathfinder::clientSafeQuickDoesPathExistForUI (AIPathfind.cpp:8055).
    /// Ignore structures even when neither endpoint lies inside one.
    pub fn quick_path_exists_for_ui(&self, from: Vec3, to: Vec3, surfaces: u32) -> bool {
        let start = self.world_to_grid(from);
        let goal = self.world_to_grid(to);
        if self.cell_type(goal) == PathfindCellType::Cliff {
            return false;
        }
        self.terrain_zones_connected(self.path_zone(start), self.path_zone(goal), surfaces, false)
    }

    /// C++ folds structures into ground before and after applying the
    /// locomotor's surface equivalences (AIPathfind.cpp:8030–8043, 8080–8094).
    fn terrain_zones_connected(&self, a: u16, b: u16, surfaces: u32, crusher: bool) -> bool {
        if a == 0 || b == 0 {
            return true;
        }
        let effective = |zone| {
            let terrain = self.terrain_zone_equiv(zone);
            self.terrain_zone_equiv(self.get_effective_zone(surfaces, crusher, terrain))
        };
        effective(a) == effective(b)
    }

    pub fn path_zone(&self, pos: GridPos) -> u16 {
        self.bit_index(pos)
            .and_then(|idx| self.path_zones.get(idx).copied())
            .unwrap_or(0)
    }

    /// C++ assigns one zone to each layer, then joins it to connected ground
    /// zones. The ground cell below a deck is a separate pathfinding cell.
    pub(in crate::game_logic::pathfinding) fn path_zone_on_layer(
        &self,
        pos: GridPos,
        layer: PathfindLayerEnum,
    ) -> u16 {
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
        // Built from exactly 0..=max_zone whenever the topology changes.
        let max_zone = self.connectivity.terrain().len().saturating_sub(1) as u16;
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

    /// A missing zone means connectivity is still unknown.
    pub(in crate::game_logic::pathfinding) fn zones_connected(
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
    pub(in crate::game_logic::pathfinding) fn quick_path_exists_with_ground(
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
    pub(in crate::game_logic::pathfinding) fn quick_path_exists_on_layers(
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
        if start_type == PathfindCellType::Obstacle || goal_type == PathfindCellType::Obstacle {
            return self.terrain_zones_connected(z1, z2, surfaces, is_crusher);
        }
        self.get_effective_zone(surfaces, is_crusher, z1)
            == self.get_effective_zone(surfaces, is_crusher, z2)
    }
}
