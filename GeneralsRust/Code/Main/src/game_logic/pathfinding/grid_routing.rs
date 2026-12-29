//! `PathfindingGrid` routing coordinator and core geometry/query helpers.
//!
//! Submodules under `grid_routing/` own cohesive routing domains:
//! - `occupancy`: dynamic position/goal stamping, movement predicates, and goal restoration.
//! - `destination_checks`: destination, landing, target, and object-footprint validation.
//! - `destination_adjust`: destination, zone reachability, and group-cost adjustment spirals.
//! - `line_and_optimize`: line-of-sight checks, tightening, limited A* cost, and optimization.

use game_engine::base_type::real_to_int_floor;
use super::*;

mod destination_adjust;
mod destination_checks;
mod line_and_optimize;
mod occupancy;

pub(super) const DESTINATION_BUDGET: i32 = 400;

/// AIPathfind.cpp:5331–5487 checks the seed for free and tests the
/// budget only between complete turns. A budget of 1 still visits six
/// neighbors. Landing seeds can be off-map, so advance without wrapping.
pub(super) fn destination_spiral(seed: GridPos, budget: i32) -> impl Iterator<Item = GridPos> {
    let mut remaining = budget.max(1);
    let turns = (1..).step_by(2).map_while(move |side| {
        if remaining <= 0 {
            return None;
        }
        remaining -= 4 * side + 2;
        Some([(1, 0, side), (0, 1, side), (-1, 0, side + 1), (0, -1, side + 1)])
    });
    let steps = turns.flatten().flat_map(|(dx, dy, count)| {
        std::iter::repeat_n((dx, dy), count as usize)
    });
    std::iter::once(seed).chain(steps.scan(seed, |cell, (dx, dy)| {
        cell.x = cell.x.saturating_add(dx);
        cell.y = cell.y.saturating_add(dy);
        Some(*cell)
    }))
}

impl PathfindingGrid {
    /// Aircraft landing and attack positions use truncation after the
    /// half-cell offset. Ground zone queries floor instead.
    pub(super) fn aircraft_destination_seed(&self, mut dest: Vec3, unit_radius: f32) -> (GridPos, i32, bool) {
        let (radius, centered) = Self::radius_and_center(unit_radius, self.grid_size);
        if !centered {
            let half = self.grid_size * 0.5;
            dest.x += half;
            dest.z += half;
        }
        (self.world_to_grid(dest), radius, centered)
    }

    /// Clamp a grid position into the playable rectangle.
    pub fn clamp_pos(&self, pos: GridPos) -> GridPos {
        GridPos::new(
            pos.x.clamp(0, self.width.saturating_sub(1).max(0)),
            pos.y.clamp(0, self.height.saturating_sub(1).max(0)),
        )
    }

    /// Nearest non-blocked cell around `pos` (spiral search). Returns None if none found.
    pub fn nearest_open(&self, pos: GridPos, max_radius: i32) -> Option<GridPos> {
        let origin = self.clamp_pos(pos);
        if self.is_valid_pos(origin) && !self.is_blocked(origin) {
            return Some(origin);
        }
        for r in 1..=max_radius {
            for dx in -r..=r {
                for dy in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let candidate = GridPos::new(origin.x + dx, origin.y + dy);
                    if self.is_valid_pos(candidate) && !self.is_blocked(candidate) {
                        return Some(candidate);
                    }
                }
            }
        }
        None
    }

    /// C++ `validLocomotorSurfacesForCellType` + fence crusher exception.
    pub fn cell_passable_for(&self, pos: GridPos, surfaces: u32, is_crusher: bool) -> bool {
        self.cell_passable_for_layer(pos, PathfindLayerEnum::Ground, surfaces, is_crusher)
    }

    /// Owned obstacle cells are open while `ignore_obstacle` is that object.
    pub fn cell_passable_for_ignoring(
        &self,
        pos: GridPos,
        surfaces: u32,
        is_crusher: bool,
        ignore_obstacle: Option<u32>,
    ) -> bool {
        if self.cell_passable_for(pos, surfaces, is_crusher) {
            return true;
        }
        let Some(id) = ignore_obstacle.filter(|id| *id != 0) else {
            return false;
        };
        self.cell_type(pos) == PathfindCellType::Obstacle
            && self
                .obstacle_owner(pos)
                .is_some_and(|(owner, _, _)| owner == id)
    }

    /// C++ `Pathfinder::getRadiusAndCenter` (AIPathfind.cpp:9670-9696). MAX_RADIUS=2.
    pub fn radius_and_center(unit_radius: f32, grid_size: f32) -> (i32, bool) {
        let cell = grid_size.max(1.0);
        let mut diameter = 2.0 * unit_radius;
        if diameter > cell && diameter < 2.0 * cell {
            diameter = 2.0 * cell;
        }
        let mut radius = real_to_int_floor(diameter / cell + 0.3);
        let mut center_in_cell = false;
        if radius == 0 {
            radius = 1;
        }
        if (radius & 1) != 0 {
            center_in_cell = true;
        }
        radius /= 2;
        if radius > MAX_PATHFIND_RADIUS {
            radius = MAX_PATHFIND_RADIUS;
            center_in_cell = true;
        }
        (radius, center_in_cell)
    }

    /// C++ getRadiusAndCenter + worldToCell (AIPathfind.cpp:9748-9753).
    pub fn cell_for_unit_position(&self, pos: Vec3, center_in_cell: bool) -> GridPos {
        if center_in_cell {
            GridPos {
                x: real_to_int_floor((pos.x - self.origin.x) / self.grid_size),
                y: real_to_int_floor((pos.z - self.origin.z) / self.grid_size),
            }
        } else {
            GridPos {
                x: real_to_int_floor(0.5 + (pos.x - self.origin.x) / self.grid_size),
                y: real_to_int_floor(0.5 + (pos.z - self.origin.z) / self.grid_size),
            }
        }
    }

    /// Vehicle path width in cells. Infantry stay single-cell.
    pub fn path_diameter_for_unit(unit_radius: f32, grid_size: f32, is_vehicle: bool) -> i32 {
        if !is_vehicle {
            return 1;
        }
        let (radius, _) = Self::radius_and_center(unit_radius, grid_size);
        (2 * radius.max(1)).min(4)
    }

    pub fn set_query_footprint(&mut self, path_diameter: i32, is_crusher: bool) {
        self.query_path_diameter = path_diameter.max(1);
        self.query_is_crusher = is_crusher;
    }

    pub fn query_seeker_id(&self) -> u32 {
        self.query_seeker_id
    }

    pub fn set_query_seeker_id(&mut self, id: u32) {
        self.query_seeker_id = id;
    }

    /// C++ `Pathfinder::clearCellForDiameter` (AIPathfind.cpp:6700-6759).
    pub fn clear_cell_for_diameter(&self, crusher: bool, cell: GridPos, path_diameter: i32) -> i32 {
        if path_diameter < 0 {
            return 0;
        }
        // A failed footprint retries two cells narrower, including the final
        // single center cell. Off-map cells end the entire search immediately.
        for radius in (0..=path_diameter / 2).rev() {
            let above = radius.max(1);
            let mut clear = true;
            for dx in -radius..above {
                let edge = dx == -radius || dx == above - 1;
                let inset = i32::from(radius > 1 && edge);
                for dy in (-radius + inset)..(above - inset) {
                    let Some(idx) = self.bit_index(GridPos::new(cell.x + dx, cell.y + dy)) else {
                        return 0;
                    };
                    // Preserve the inner-loop break. Even after a blocker, the
                    // first uncropped cell in a later column can be off-map.
                    if !clear || !self.footprint_cell_clear(idx, crusher, radius) {
                        clear = false;
                        break;
                    }
                }
            }
            if clear {
                return (2 * radius).max(1);
            }
        }
        0
    }

    fn footprint_cell_clear(&self, idx: usize, crusher: bool, radius: i32) -> bool {
        match self.cell_type_at_index(idx) {
            PathfindCellType::Clear => {}
            PathfindCellType::Obstacle if crusher && self.is_obstacle_fence_at_index(idx) => {}
            _ => return false,
        }
        let occupant = self.occ_pos_unit[idx];
        if radius == 0 || occupant == 0 || self.occ_goal_unit[idx] != occupant {
            return true;
        }
        // A missing live owner cannot narrow clearance (AIPathfind.cpp:6733–6745).
        self.occupant_slots
            .get(&occupant)
            .and_then(|slots| slots.observed)
            .is_none_or(|facts| facts.crushable_level <= u8::from(crusher))
    }

    pub(super) fn diameter_allows(&self, crusher: bool, cell: GridPos) -> bool {
        let d = self.query_path_diameter;
        d < 2 || self.clear_cell_for_diameter(crusher, cell, d) == d
    }

    /// C++ `PathfindZoneManager::getEffectiveTerrainZone` residual.
    pub(super) fn terrain_zone_equiv(&self, zone: u16) -> u16 {
        self.terrain_path_zone_equivalences()
            .get(zone as usize)
            .copied()
            .unwrap_or(zone)
    }

    #[inline]
    pub(super) fn skip_diagonal_if_squeezed(i: usize, neighbor_flags: &[bool; 8]) -> bool {
        const FIRST_DIAGONAL: usize = 4;
        const ADJACENT: [usize; 5] = [0, 1, 2, 3, 0];
        i >= FIRST_DIAGONAL && !neighbor_flags[ADJACENT[i - 4]] && !neighbor_flags[ADJACENT[i - 3]]
    }

    /// C++ `checkChangeLayers`: same-XY connect-layer hop (2D residual).
    pub(super) fn change_layer_xy(&self, cell: GridPos) -> Option<GridPos> {
        let connect = self.ground_connect_layer(cell);
        if connect == 0 {
            return None;
        }
        Some(cell)
    }

    pub(super) fn human_extent_allows(&self, pos: GridPos, is_human: bool) -> bool {
        if !self.is_valid_pos(pos) {
            return false;
        }
        if !is_human {
            return true;
        }
        self.in_logical_extent(pos)
    }
}
