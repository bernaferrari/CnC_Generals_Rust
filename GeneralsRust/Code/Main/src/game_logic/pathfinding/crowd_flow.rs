//! Lazy, instance-owned adapter wiring [`generals_sim::pathfinding::flow_field`]
//! into [`PathfindingSystem`].
//!
//! Zero impact on existing A*, `group_ground`, snapshot, or CRC paths:
//! - No process statics, TLS, `OnceLock`/`LazyLock`, or `unsafe`.
//! - No allocation until a crowd flow method is called.
//! - Horizontal coordinates map host XZ (`Vec3 { x, z }`) to flow-field `Vec2 { x, y }`.

use std::collections::BTreeMap;

use glam::{Vec2, Vec3};

use generals_sim::pathfinding::flow_field::{
    CLEAR_TRAVERSAL_COST, CostField, CrowdUnitState, FlowFieldCache, FlowFieldKey, FormationLayout,
    GridRect, IMPASSABLE_COST, PassageReservationTable, SteeringConfig, SteeringOutput,
    WalkabilityMap, assign_formation_slots, generate_formation_slots, steer_crowd_batch,
};
use generals_sim::pathfinding::{GridCoord, PathfindCellType};

use super::{GridPos, PathfindingGrid, PathfindingSystem};

pub use generals_sim::pathfinding::flow_field::{
    SlotAssignment as FormationAssignment, UnitRequest as CrowdUnitRequest,
};

/// Default per-world cap on cached shared flow fields before LRU eviction.
pub const DEFAULT_CROWD_FLOW_CACHE_CAPACITY: usize = 32;

/// Read-only snapshot of a world's lazy crowd flow-field cache state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CrowdFlowCacheStats {
    /// Number of flow fields currently cached for this world.
    pub cached_fields: usize,
    /// Maximum number of cached flow fields before LRU eviction.
    pub max_entries: usize,
    /// Whether a `WalkabilityMap` snapshot has been built from `PathfindingGrid`.
    pub walkability_synced: bool,
    /// Current revision of the walkability snapshot / invalidation stream.
    pub revision: u64,
    /// Last `PathfindingGrid::terrain_gen` observed by the walkability snapshot.
    pub synced_terrain_gen: u64,
}

/// Host wrapper so `PathfindingSystem` stays `Debug` and instance-isolated
/// while lazily holding per-world flow-field state (mirroring `HostCrateAStar`).
pub(super) struct HostCrowdFlow {
    cache: FlowFieldCache,
    reservations: PassageReservationTable,
    walkability: Option<WalkabilityMap>,
    revision: u64,
    synced_terrain_gen: u64,
    max_entries: usize,
}

impl Default for HostCrowdFlow {
    fn default() -> Self {
        Self {
            cache: FlowFieldCache::new(DEFAULT_CROWD_FLOW_CACHE_CAPACITY),
            reservations: PassageReservationTable::new(),
            walkability: None,
            revision: 0,
            synced_terrain_gen: 0,
            max_entries: DEFAULT_CROWD_FLOW_CACHE_CAPACITY,
        }
    }
}

impl std::fmt::Debug for HostCrowdFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostCrowdFlow")
            .field("cached_fields", &self.cache.len())
            .field("max_entries", &self.max_entries)
            .field("walkability_synced", &self.walkability.is_some())
            .field("revision", &self.revision)
            .field("synced_terrain_gen", &self.synced_terrain_gen)
            .finish_non_exhaustive()
    }
}

#[inline]
fn flow_field_key(goal: GridPos, surface_mask: u8, clearance_radius: u32) -> FlowFieldKey {
    FlowFieldKey {
        goal_cell: GridCoord::new(goal.x, goal.y),
        surface_mask: u32::from(surface_mask),
        clearance_radius: clearance_radius.min(u32::from(u8::MAX)) as u8,
    }
}

#[inline]
fn grid_origin_xz(grid: &PathfindingGrid) -> Vec2 {
    Vec2::new(grid.origin.x, grid.origin.z)
}

#[inline]
fn walkability_matches_grid(map: &WalkabilityMap, grid: &PathfindingGrid) -> bool {
    let origin_xz = grid_origin_xz(grid);
    let cell_size = grid.grid_size.max(f32::EPSILON);
    map.width() == grid.width.max(0) as usize
        && map.height() == grid.height.max(0) as usize
        && map.cell_size().to_bits() == cell_size.to_bits()
        && map.world_origin().x.to_bits() == origin_xz.x.to_bits()
        && map.world_origin().y.to_bits() == origin_xz.y.to_bits()
}

#[inline]
fn expected_walkability_cell(grid: &PathfindingGrid, idx: usize) -> (PathfindCellType, u16) {
    let ty = grid.cell_type_at_index(idx);
    let hard_type = matches!(
        ty,
        PathfindCellType::Obstacle
            | PathfindCellType::Impassable
            | PathfindCellType::BridgeImpassable
    );
    if hard_type {
        (ty, IMPASSABLE_COST)
    } else if PathfindingGrid::bit_test(&grid.blocked_bits, idx)
        || PathfindingGrid::bit_test(&grid.explicit_dynamic_bits, idx)
        || (grid.occ_pos_unit[idx] != 0 && grid.occ_pos_unit[idx] != grid.query_ignore_unit_id)
        || (grid.occ_goal_unit[idx] != 0 && grid.occ_goal_unit[idx] != grid.query_ignore_unit_id)
    {
        (PathfindCellType::Obstacle, IMPASSABLE_COST)
    } else {
        (ty, CLEAR_TRAVERSAL_COST)
    }
}

fn write_grid_cell_to_walkability(
    grid: &PathfindingGrid,
    map: &mut WalkabilityMap,
    pos: GridPos,
    idx: usize,
) -> bool {
    let coord = GridCoord::new(pos.x, pos.y);
    let (expected_ty, expected_cost) = expected_walkability_cell(grid, idx);
    if map.cell_type(coord) == Some(expected_ty) && map.traversal_cost(coord) == expected_cost {
        return false;
    }
    map.set_cell_type(coord, expected_ty);
    if expected_cost != IMPASSABLE_COST {
        map.set_cost(coord, expected_cost);
    }
    true
}

impl PathfindingSystem {
    /// Ensures `crowd_flow.walkability` is allocated and up to date with
    /// `grid.terrain_gen` in O(1) when unchanged.
    fn ensure_crowd_walkability(&mut self) {
        let up_to_date = self.crowd_flow.walkability.as_ref().is_some_and(|map| {
            walkability_matches_grid(map, &self.grid)
                && self.crowd_flow.synced_terrain_gen == self.grid.terrain_gen
        });
        if !up_to_date {
            self.sync_crowd_walkability();
        }
    }

    /// Translates `PathfindingGrid` cell types and blocked/obstacle flags into
    /// this world's `WalkabilityMap`, preserving exact `cell_size` and XZ origin.
    ///
    /// Zero cost when never called. If a matching `WalkabilityMap` already exists,
    /// only changed cells are updated and overlapping cached flow fields are
    /// marked dirty.
    pub fn sync_crowd_walkability(&mut self) {
        let w = self.grid.width.max(0) as usize;
        let h = self.grid.height.max(0) as usize;
        if w == 0 || h == 0 {
            self.crowd_flow.cache.clear();
            self.crowd_flow.walkability = None;
            self.crowd_flow.synced_terrain_gen = self.grid.terrain_gen;
            return;
        }

        let needs_alloc = self
            .crowd_flow
            .walkability
            .as_ref()
            .is_none_or(|map| !walkability_matches_grid(map, &self.grid));

        if needs_alloc {
            self.crowd_flow.cache.clear();
            let mut map =
                WalkabilityMap::new(w, h, self.grid.grid_size, grid_origin_xz(&self.grid));
            for y in 0..self.grid.height {
                for x in 0..self.grid.width {
                    let pos = GridPos::new(x, y);
                    let idx = y as usize * w + x as usize;
                    write_grid_cell_to_walkability(&self.grid, &mut map, pos, idx);
                }
            }
            let rev = map.bump_revision();
            self.crowd_flow.revision = rev;
            self.crowd_flow.synced_terrain_gen = self.grid.terrain_gen;
            self.crowd_flow.walkability = Some(map);
            return;
        }

        let Some(map) = self.crowd_flow.walkability.as_mut() else {
            return;
        };
        let mut dirty: Option<GridRect> = None;
        for y in 0..self.grid.height {
            for x in 0..self.grid.width {
                let pos = GridPos::new(x, y);
                let idx = y as usize * w + x as usize;
                if write_grid_cell_to_walkability(&self.grid, map, pos, idx) {
                    let cell_rect = GridRect::single(GridCoord::new(x, y));
                    dirty = Some(dirty.map_or(cell_rect, |acc| acc.union(&cell_rect)));
                }
            }
        }
        if let Some(rect) = dirty {
            let rev = map.bump_revision();
            self.crowd_flow.revision = rev;
            self.crowd_flow.cache.invalidate_rect(rect, rev);
        }
        self.crowd_flow.synced_terrain_gen = self.grid.terrain_gen;
    }

    /// Refreshes the inclusive cell rectangle `[min, max]` from `PathfindingGrid`,
    /// bumps the walkability revision, and marks only overlapping cached flow
    /// fields dirty (leaving unrelated cached fields valid at the new revision).
    ///
    /// Returns the number of cached flow fields marked dirty.
    pub fn invalidate_crowd_flow_rect(&mut self, min: GridPos, max: GridPos) -> usize {
        let rect = GridRect::new(GridCoord::new(min.x, min.y), GridCoord::new(max.x, max.y));
        let Some(map) = self.crowd_flow.walkability.as_mut() else {
            self.crowd_flow.revision = self.crowd_flow.revision.wrapping_add(1);
            return self
                .crowd_flow
                .cache
                .invalidate_rect(rect, self.crowd_flow.revision);
        };
        if !walkability_matches_grid(map, &self.grid) {
            self.crowd_flow.cache.clear();
            self.crowd_flow.walkability = None;
            self.crowd_flow.revision = self.crowd_flow.revision.wrapping_add(1);
            return 0;
        }
        let w = map.width();
        if let Some(clamped) = rect.clamp_to_grid(w, map.height()) {
            for y in clamped.min.y..=clamped.max.y {
                for x in clamped.min.x..=clamped.max.x {
                    let pos = GridPos::new(x, y);
                    let idx = y as usize * w + x as usize;
                    write_grid_cell_to_walkability(&self.grid, map, pos, idx);
                }
            }
        }
        let new_rev = map.bump_revision();
        self.crowd_flow.revision = new_rev;
        self.crowd_flow.synced_terrain_gen = self.grid.terrain_gen;
        self.crowd_flow.cache.invalidate_rect(rect, new_rev)
    }

    /// Samples a corner-safe unit flow direction toward `goal` at host world
    /// position `pos`.
    ///
    /// Returned `Vec2` lives in the host XZ ground plane (`x` = world `+X`,
    /// `y` = world `+Z`). Returns `None` when the grid is empty, `pos` is on a
    /// blocked/unreachable/goal cell, or no non-zero finite direction exists.
    pub fn crowd_flow_direction(
        &mut self,
        goal: GridPos,
        pos: Vec3,
        surface_mask: u8,
        clearance_radius: u32,
    ) -> Option<Vec2> {
        self.ensure_crowd_walkability();
        let map = self.crowd_flow.walkability.as_ref()?;
        let key = flow_field_key(goal, surface_mask, clearance_radius);
        let view = map.view(key.surface_mask, key.clearance_radius);
        let field = self
            .crowd_flow
            .cache
            .get_or_build_with_cost_field(&view, key);
        let sample_pos = Vec2::new(pos.x, pos.z);
        let cell = field.world_to_cell(sample_pos);
        if !view.is_passable(cell) || !field.is_reachable(cell) {
            return None;
        }
        let dir = field.sample_direction(&view, sample_pos);
        (dir != Vec2::ZERO && dir.is_finite()).then_some(dir)
    }

    /// Generates passable formation slots around `goal` and assigns `units`
    /// deterministically to minimize travel cost using the shared flow field.
    pub fn assign_crowd_formation(
        &mut self,
        goal: GridPos,
        units: &[CrowdUnitRequest],
        layout: FormationLayout,
        spacing: f32,
        surface_mask: u8,
    ) -> Vec<FormationAssignment> {
        if units.is_empty() {
            return Vec::new();
        }
        self.ensure_crowd_walkability();
        let Some(map) = self.crowd_flow.walkability.as_ref() else {
            return Vec::new();
        };
        let key = flow_field_key(goal, surface_mask, 0);
        let view = map.view(key.surface_mask, key.clearance_radius);
        let field = self
            .crowd_flow
            .cache
            .get_or_build_with_cost_field(&view, key);
        let center = view.cell_to_world(key.goal_cell);
        let centroid = units.iter().fold(Vec2::ZERO, |acc, u| acc + u.pos) / (units.len() as f32);
        let facing = (center - centroid).normalize_or_zero();
        let facing = if facing == Vec2::ZERO {
            Vec2::X
        } else {
            facing
        };
        let slots = generate_formation_slots(&view, center, facing, units.len(), spacing, layout);
        assign_formation_slots(units, &slots, Some(field))
    }

    /// Runs deterministic local crowd steering with separation, CPA avoidance,
    /// and wall-slide clamping against the shared flow field for `goal`.
    pub fn steer_crowd_units(
        &mut self,
        goal: GridPos,
        units: &[CrowdUnitState],
        config: &SteeringConfig,
        surface_mask: u8,
    ) -> Vec<SteeringOutput> {
        if units.is_empty() {
            return Vec::new();
        }
        self.ensure_crowd_walkability();
        let Some(map) = self.crowd_flow.walkability.as_ref() else {
            return Vec::new();
        };
        let key = flow_field_key(goal, surface_mask, 0);
        let view = map.view(key.surface_mask, key.clearance_radius);
        let field = self
            .crowd_flow
            .cache
            .get_or_build_with_cost_field(&view, key);
        let no_overrides = BTreeMap::new();
        steer_crowd_batch(units, field, &view, &no_overrides, config)
    }

    /// Read-only access to this world's narrow-passage reservation table.
    pub fn passage_reservations(&self) -> &PassageReservationTable {
        &self.crowd_flow.reservations
    }

    /// Mutable access to this world's narrow-passage reservation table.
    pub fn passage_reservations_mut(&mut self) -> &mut PassageReservationTable {
        &mut self.crowd_flow.reservations
    }

    /// Returns statistics describing this world's lazy crowd flow-field cache.
    pub fn crowd_flow_cache_stats(&self) -> CrowdFlowCacheStats {
        CrowdFlowCacheStats {
            cached_fields: self.crowd_flow.cache.len(),
            max_entries: self.crowd_flow.max_entries,
            walkability_synced: self.crowd_flow.walkability.is_some(),
            revision: self.crowd_flow.revision,
            synced_terrain_gen: self.crowd_flow.synced_terrain_gen,
        }
    }

    /// Clears this world's cached flow fields, walkability snapshot, and
    /// narrow-passage reservations without touching legacy A* state.
    pub fn reset_crowd_flow(&mut self) {
        self.crowd_flow.cache.clear();
        self.crowd_flow.reservations = PassageReservationTable::new();
        self.crowd_flow.walkability = None;
        self.crowd_flow.revision = 0;
        self.crowd_flow.synced_terrain_gen = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::pathfinding::flow_field::PassageSpan;
    use generals_sim::pathfinding::{SURFACE_CLIFF, SURFACE_GROUND, SURFACE_RUBBLE, SURFACE_WATER};

    fn quantize_axis(v: f32) -> i32 {
        if v > 0.25 {
            1
        } else if v < -0.25 {
            -1
        } else {
            0
        }
    }

    fn cell_center_world(sys: &PathfindingSystem, pos: GridPos) -> Vec3 {
        let origin = sys.grid.origin();
        let cs = sys.grid.grid_size();
        Vec3::new(
            origin.x + (pos.x as f32 + 0.5) * cs,
            0.0,
            origin.z + (pos.y as f32 + 0.5) * cs,
        )
    }

    #[test]
    fn crowd_walkability_matches_grid_blocked_flags_cell_types_and_origin() {
        let origin = Vec3::new(-40.0, 0.0, 25.0);
        let mut sys = PathfindingSystem::new_with_origin(origin, 160.0, 120.0);

        let before = sys.crowd_flow_cache_stats();
        assert!(!before.walkability_synced);
        assert_eq!(before.cached_fields, 0);
        assert_eq!(before.revision, 0);
        assert_eq!(before.max_entries, DEFAULT_CROWD_FLOW_CACHE_CAPACITY);

        let water = GridPos::new(1, 1);
        let cliff = GridPos::new(2, 1);
        let rubble = GridPos::new(3, 1);
        let obstacle = GridPos::new(4, 1);
        let bridge_imp = GridPos::new(5, 1);
        let impassable = GridPos::new(6, 1);
        let dyn_clear = GridPos::new(7, 1);
        let dyn_water = GridPos::new(8, 1);

        sys.grid.set_cell_type(water, PathfindCellType::Water);
        sys.grid.set_cell_type(cliff, PathfindCellType::Cliff);
        sys.grid.set_cell_type(rubble, PathfindCellType::Rubble);
        sys.grid.set_cell_type(obstacle, PathfindCellType::Obstacle);
        sys.grid
            .set_cell_type(bridge_imp, PathfindCellType::BridgeImpassable);
        sys.grid
            .set_cell_type(impassable, PathfindCellType::Impassable);
        sys.grid.set_dynamic_blocked(dyn_clear, true);
        sys.grid.set_cell_type(dyn_water, PathfindCellType::Water);
        sys.grid.set_dynamic_blocked(dyn_water, true);

        sys.sync_crowd_walkability();
        let Some(map) = sys.crowd_flow.walkability.as_ref() else {
            panic!("walkability map must be initialized after sync_crowd_walkability");
        };
        assert_eq!(map.width(), sys.grid.width() as usize);
        assert_eq!(map.height(), sys.grid.height() as usize);
        assert_eq!(map.cell_size(), sys.grid.grid_size());
        assert_eq!(map.world_origin(), Vec2::new(origin.x, origin.z));

        for y in 0..sys.grid.height() {
            for x in 0..sys.grid.width() {
                let pos = GridPos::new(x, y);
                let coord = GridCoord::new(x, y);
                assert_eq!(
                    map.is_passable(coord),
                    !sys.grid.is_blocked(pos),
                    "passability mismatch at ({x}, {y})"
                );
                if pos == dyn_clear || pos == dyn_water {
                    assert_eq!(map.traversal_cost(coord), IMPASSABLE_COST);
                    assert_eq!(map.cell_type(coord), Some(PathfindCellType::Obstacle));
                } else {
                    let expected_ty = sys.grid.cell_type(pos);
                    assert_eq!(map.cell_type(coord), Some(expected_ty));
                    let expected_cost = if sys.grid.is_blocked(pos) {
                        IMPASSABLE_COST
                    } else {
                        CLEAR_TRAVERSAL_COST
                    };
                    assert_eq!(map.traversal_cost(coord), expected_cost);
                }
            }
        }

        // Surface filtering views honor preserved cell types.
        assert!(
            map.view(SURFACE_GROUND, 0)
                .is_passable(GridCoord::new(0, 0))
        );
        assert!(
            !map.view(SURFACE_GROUND, 0)
                .is_passable(GridCoord::new(1, 1))
        );
        assert!(map.view(SURFACE_WATER, 0).is_passable(GridCoord::new(1, 1)));
        assert!(map.view(SURFACE_CLIFF, 0).is_passable(GridCoord::new(2, 1)));
        assert!(
            map.view(SURFACE_RUBBLE, 0)
                .is_passable(GridCoord::new(3, 1))
        );

        // Clearing dynamic block restores underlying Water cell type.
        sys.grid.set_dynamic_blocked(dyn_water, false);
        sys.sync_crowd_walkability();
        let Some(map_after) = sys.crowd_flow.walkability.as_ref() else {
            panic!("walkability map must remain initialized");
        };
        assert_eq!(
            map_after.cell_type(GridCoord::new(dyn_water.x, dyn_water.y)),
            Some(PathfindCellType::Water)
        );
        assert!(
            map_after
                .view(SURFACE_WATER, 0)
                .is_passable(GridCoord::new(dyn_water.x, dyn_water.y))
        );
    }

    #[test]
    fn shared_flow_field_serves_128_units_with_zero_corner_cutting() {
        let mut sys = PathfindingSystem::new(320.0, 240.0);
        // L-shaped wall blocking direct east and northeast entry toward goal (22, 12).
        sys.grid.set_blocked(GridPos::new(14, 12), true);
        sys.grid.set_blocked(GridPos::new(15, 12), true);
        sys.grid.set_blocked(GridPos::new(14, 13), true);

        let goal = GridPos::new(22, 12);
        let mut units = Vec::with_capacity(160);
        let mut next_id = 1u32;

        for y in 2..18 {
            for x in 2..12 {
                let pos_cell = GridPos::new(x, y);
                let world = cell_center_world(&sys, pos_cell);
                let dir = sys.crowd_flow_direction(goal, world, SURFACE_GROUND as u8, 0);
                let Some(dir) = dir else {
                    panic!("expected flow direction for unit at ({x}, {y})");
                };
                assert!(dir.is_finite());
                assert!((dir.length() - 1.0).abs() < 1e-3);
                units.push(CrowdUnitState {
                    id: next_id,
                    pos: Vec2::new(world.x, world.z),
                    vel: Vec2::ZERO,
                    radius: 1.5,
                    max_speed: 20.0,
                });
                next_id += 1;
            }
        }
        assert!(units.len() >= 128);
        assert_eq!(sys.crowd_flow_cache_stats().cached_fields, 1);

        // Verify corner safety around every clear cell near the L-shaped wall.
        for y in 10..=15 {
            for x in 12..=17 {
                let cell = GridPos::new(x, y);
                if sys.grid.is_blocked(cell) || cell == goal {
                    continue;
                }
                let world = cell_center_world(&sys, cell);
                let Some(dir) = sys.crowd_flow_direction(goal, world, SURFACE_GROUND as u8, 0)
                else {
                    panic!("expected reachable corner cell ({x}, {y})");
                };
                let sx = quantize_axis(dir.x);
                let sy = quantize_axis(dir.y);
                let target = GridPos::new(x + sx, y + sy);
                assert!(
                    !sys.grid.is_blocked(target),
                    "direction {dir:?} at ({x}, {y}) enters blocked cell {target:?}"
                );
                if sx != 0 && sy != 0 {
                    assert!(
                        !sys.grid.is_blocked(GridPos::new(x + sx, y))
                            && !sys.grid.is_blocked(GridPos::new(x, y + sy)),
                        "direction {dir:?} at ({x}, {y}) cuts blocked corner"
                    );
                }
            }
        }

        // Steering all 160 units reuses the single cached flow field and keeps positions passable.
        let steered = sys.steer_crowd_units(
            goal,
            &units,
            &SteeringConfig::default(),
            SURFACE_GROUND as u8,
        );
        assert_eq!(steered.len(), units.len());
        assert_eq!(sys.crowd_flow_cache_stats().cached_fields, 1);
        for out in &steered {
            assert!(out.next_pos.is_finite());
            let cell = sys
                .grid
                .world_to_grid(Vec3::new(out.next_pos.x, 0.0, out.next_pos.y));
            assert!(!sys.grid.is_blocked(cell));
        }
    }

    #[test]
    fn invalidate_crowd_flow_rect_updates_corridor_and_preserves_unrelated_field() {
        let mut sys = PathfindingSystem::new(400.0, 200.0);
        // Full vertical barrier at x = 25 isolates the left and right zones.
        for y in 0..20 {
            sys.grid.set_blocked(GridPos::new(25, y), true);
        }
        // Wall at x = 14 with a tight gate at y = 10 and a detour gate at y = 16.
        for y in 0..20 {
            if y != 10 && y != 16 {
                sys.grid.set_blocked(GridPos::new(14, y), true);
            }
        }

        let goal_left = GridPos::new(20, 10);
        let goal_right = GridPos::new(35, 10);
        let probe_left = cell_center_world(&sys, GridPos::new(13, 10));
        let probe_right = cell_center_world(&sys, GridPos::new(30, 10));

        let Some(dir_left_before) =
            sys.crowd_flow_direction(goal_left, probe_left, SURFACE_GROUND as u8, 0)
        else {
            panic!("expected initial left corridor direction");
        };
        assert!(
            dir_left_before.x > 0.8,
            "expected east flow, got {dir_left_before:?}"
        );

        let Some(dir_right_before) =
            sys.crowd_flow_direction(goal_right, probe_right, SURFACE_GROUND as u8, 0)
        else {
            panic!("expected initial right zone direction");
        };

        let key_left = flow_field_key(goal_left, SURFACE_GROUND as u8, 0);
        let key_right = flow_field_key(goal_right, SURFACE_GROUND as u8, 0);
        let Some(right_cost_before) = sys
            .crowd_flow
            .cache
            .peek(&key_right)
            .map(|f| f.integration_cost(GridCoord::new(30, 10)))
        else {
            panic!("expected cached right zone field");
        };
        assert_eq!(sys.crowd_flow_cache_stats().cached_fields, 2);

        // Seal the corridor cell at (14, 10) and invalidate only that cell.
        let gate = GridPos::new(14, 10);
        sys.grid.set_blocked(gate, true);
        let dirty_count = sys.invalidate_crowd_flow_rect(gate, gate);
        assert_eq!(dirty_count, 1);
        assert!(sys.crowd_flow.cache.is_dirty(&key_left));
        assert!(!sys.crowd_flow.cache.is_dirty(&key_right));

        let new_rev = sys.crowd_flow_cache_stats().revision;
        let right_after_invalidate = sys.crowd_flow.cache.peek(&key_right).map(|f| {
            (
                f.grid_revision(),
                f.integration_cost(GridCoord::new(30, 10)),
            )
        });
        assert_eq!(right_after_invalidate, Some((new_rev, right_cost_before)));

        // Re-querying left zone immediately routes north toward the detour gate at y = 16.
        let Some(dir_left_after) =
            sys.crowd_flow_direction(goal_left, probe_left, SURFACE_GROUND as u8, 0)
        else {
            panic!("expected detoured left direction");
        };
        assert!(
            dir_left_after.y > 0.5 && dir_left_after.x <= 0.1,
            "expected north detour around blocked corridor, got {dir_left_after:?}"
        );
        assert!(!sys.crowd_flow.cache.is_dirty(&key_left));
        assert!(!sys.crowd_flow.cache.is_dirty(&key_right));

        let Some(dir_right_after) =
            sys.crowd_flow_direction(goal_right, probe_right, SURFACE_GROUND as u8, 0)
        else {
            panic!("expected right zone direction to remain valid");
        };
        assert_eq!(dir_right_after, dir_right_before);
        let right_cost_after = sys
            .crowd_flow
            .cache
            .peek(&key_right)
            .map(|f| f.integration_cost(GridCoord::new(30, 10)));
        assert_eq!(right_cost_after, Some(right_cost_before));

        sys.reset_crowd_flow();
        let reset_stats = sys.crowd_flow_cache_stats();
        assert_eq!(reset_stats.cached_fields, 0);
        assert!(!reset_stats.walkability_synced);
        assert_eq!(reset_stats.revision, 0);
    }

    #[test]
    fn cost_based_formation_assignment_avoids_crossing_paths() {
        let mut sys = PathfindingSystem::new(240.0, 240.0);
        let goal = GridPos::new(18, 12);
        let spacing = 12.0;
        let layout = FormationLayout::Line;
        let count = 8usize;

        sys.sync_crowd_walkability();
        let Some(map) = sys.crowd_flow.walkability.as_ref() else {
            panic!("walkability map must be initialized");
        };
        let view = map.view(SURFACE_GROUND, 0);
        let center = view.cell_to_world(GridCoord::new(goal.x, goal.y));
        let expected_slots =
            generate_formation_slots(&view, center, Vec2::X, count, spacing, layout);
        assert_eq!(expected_slots.len(), count);

        // Place units in reversed lateral order relative to slot positions so naive pairing crosses.
        let units: Vec<CrowdUnitRequest> = (0..count)
            .map(|i| CrowdUnitRequest {
                id: 100 + i as u32,
                pos: Vec2::new(60.0, expected_slots[count - 1 - i].pos.y),
            })
            .collect();

        let assignments =
            sys.assign_crowd_formation(goal, &units, layout, spacing, SURFACE_GROUND as u8);
        assert_eq!(assignments.len(), count);

        let optimal_dist: f32 = assignments
            .iter()
            .enumerate()
            .map(|(i, a)| units[i].pos.distance(expected_slots[a.slot_index].pos))
            .sum();
        let naive_dist: f32 = (0..count)
            .map(|i| units[i].pos.distance(expected_slots[i].pos))
            .sum();
        assert!(
            optimal_dist < naive_dist,
            "expected optimal distance {optimal_dist} < naive {naive_dist}"
        );
        for (i, a) in assignments.iter().enumerate() {
            assert_eq!(a.unit_id, 100 + i as u32);
            assert_eq!(a.slot_index, count - 1 - i);
        }
    }

    #[test]
    fn two_pathfinding_systems_have_isolated_caches_and_passage_tables() {
        let mut sys_a = PathfindingSystem::new(200.0, 200.0);
        let mut sys_b = PathfindingSystem::new(200.0, 200.0);

        // Block direct corridor in sys_a only.
        for y in 7..=12 {
            sys_a.grid.set_blocked(GridPos::new(10, y), true);
        }

        let goal = GridPos::new(15, 10);
        let probe = cell_center_world(&sys_a, GridPos::new(9, 10));
        let dir_a = sys_a.crowd_flow_direction(goal, probe, SURFACE_GROUND as u8, 0);
        let dir_b = sys_b.crowd_flow_direction(goal, probe, SURFACE_GROUND as u8, 0);
        assert!(dir_a.is_some());
        assert!(dir_b.is_some());
        assert_ne!(dir_a, dir_b);

        sys_a
            .passage_reservations_mut()
            .register_passage(PassageSpan {
                id: 1,
                cells: vec![GridCoord::new(10, 5)],
                capacity: 1,
                traversal_ticks: 4,
            });
        sys_b
            .passage_reservations_mut()
            .register_passage(PassageSpan {
                id: 1,
                cells: vec![GridCoord::new(10, 5)],
                capacity: 2,
                traversal_ticks: 4,
            });

        assert!(
            sys_a
                .passage_reservations_mut()
                .request_slot(1, 42, 0, Some(4))
                .is_some()
        );
        assert!(
            sys_b
                .passage_reservations_mut()
                .request_slot(1, 99, 0, Some(4))
                .is_some()
        );

        assert!(sys_a.passage_reservations().can_enter(1, 42, 0));
        assert!(!sys_a.passage_reservations().can_enter(1, 99, 0));
        assert!(sys_b.passage_reservations().can_enter(1, 99, 0));
        assert!(!sys_b.passage_reservations().can_enter(1, 42, 0));

        // Resetting sys_a must leave sys_b completely untouched.
        sys_a.reset_crowd_flow();
        assert_eq!(sys_a.crowd_flow_cache_stats().cached_fields, 0);
        assert!(!sys_a.crowd_flow_cache_stats().walkability_synced);
        assert!(!sys_a.passage_reservations().can_enter(1, 42, 0));
        assert_eq!(sys_b.crowd_flow_cache_stats().cached_fields, 1);
        assert!(sys_b.crowd_flow_cache_stats().walkability_synced);
        assert!(sys_b.passage_reservations().can_enter(1, 99, 0));
    }
}
