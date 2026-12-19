//! Owned crowd flow-field cache: a small bounded LRU of shared Dijkstra
//! flow fields keyed by goal cell, locomotor surfaces, crusher flag, and the
//! grid's static-terrain revision. Pure runtime steering data — never
//! serialized, zero process globals. Classic mode never builds one.

use std::sync::Arc;

use generals_sim::pathfinding::flow_field::FlowField;
use glam::Vec2;

use super::{GridPos, PathfindingSystem};

const CACHE_CAPACITY: usize = 16;
/// Padding in cells around the group bounds when sizing a field window.
const WINDOW_PAD_CELLS: i32 = 12;

#[derive(Debug)]
struct CrowdFlowEntry {
    goal_cell: (i32, i32),
    surfaces: u32,
    crusher: bool,
    revision: u64,
    /// Insertion/use tick for LRU eviction.
    last_use: u64,
    field: Arc<FlowField>,
}

/// Bounded LRU of shared crowd flow fields, owned by `PathfindingSystem`.
#[derive(Debug, Default)]
pub(crate) struct CrowdFlowCache {
    entries: Vec<CrowdFlowEntry>,
    use_clock: u64,
}

impl CrowdFlowCache {
    fn lookup(
        &self,
        goal_cell: (i32, i32),
        surfaces: u32,
        crusher: bool,
        revision: u64,
    ) -> Option<&Arc<FlowField>> {
        self.entries
            .iter()
            .find(|entry| {
                entry.goal_cell == goal_cell
                    && entry.surfaces == surfaces
                    && entry.crusher == crusher
                    && entry.revision == revision
            })
            .map(|entry| &entry.field)
    }

    fn insert(&mut self, entry: CrowdFlowEntry) {
        if self.entries.len() >= CACHE_CAPACITY {
            if let Some((index, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_use)
            {
                self.entries.remove(index);
            }
        }
        self.entries.push(entry);
    }
}

impl PathfindingSystem {
    /// Fast O(16) lookup during tick steering: reuse only when the cached
    /// field matches goal/surfaces/crusher and the grid revision is current.
    /// Never builds — the march loop must not pay construction costs.
    pub(crate) fn lookup_crowd_flow(
        &self,
        goal_cell: (i32, i32),
        surfaces: u32,
        is_crusher: bool,
    ) -> Option<Arc<FlowField>> {
        self.crowd_flow_cache
            .lookup(goal_cell, surfaces, is_crusher, self.grid.terrain_gen)
            .cloned()
    }

    /// Build or reuse the shared flow field for a group move order. The
    /// window covers `[bounds_min, bounds_max] ∪ {goal}` padded by 12 cells.
    pub(crate) fn get_or_build_crowd_flow(
        &mut self,
        goal: glam::Vec3,
        bounds_min: glam::Vec3,
        bounds_max: glam::Vec3,
        surfaces: u32,
        is_crusher: bool,
    ) -> Arc<FlowField> {
        let goal_grid = self.grid.world_to_grid(goal);
        let goal_cell = (goal_grid.x, goal_grid.y);
        let revision = self.grid.terrain_gen;
        if let Some(existing) =
            self.crowd_flow_cache
                .lookup(goal_cell, surfaces, is_crusher, revision)
        {
            // Reuse when the cached window covers the request bounds.
            let covers = |world: glam::Vec3| {
                let cell = self.grid.world_to_grid(world);
                existing.contains_cell(cell.x, cell.y)
            };
            if covers(bounds_min) && covers(bounds_max) {
                return Arc::clone(existing);
            }
        }

        let min_grid = self.grid.world_to_grid(bounds_min);
        let max_grid = self.grid.world_to_grid(bounds_max);
        let min_cell = (
            min_grid.x.min(max_grid.x).min(goal_cell.0) - WINDOW_PAD_CELLS,
            min_grid.y.min(max_grid.y).min(goal_cell.1) - WINDOW_PAD_CELLS,
        );
        let max_cell = (
            min_grid.x.max(max_grid.x).max(goal_cell.0) + WINDOW_PAD_CELLS,
            min_grid.y.max(max_grid.y).max(goal_cell.1) + WINDOW_PAD_CELLS,
        );
        let cell_size = self.grid.grid_size();
        let grid = &self.grid;
        let field = FlowField::build(
            goal_cell,
            min_cell,
            max_cell,
            cell_size,
            Vec2::new(grid.origin().x, grid.origin().z),
            |cx, cy| {
                grid.cell_passable_for(GridPos { x: cx, y: cy }, surfaces, is_crusher)
            },
        );
        let field = Arc::new(field);
        self.crowd_flow_cache.use_clock += 1;
        self.crowd_flow_cache.insert(CrowdFlowEntry {
            goal_cell,
            surfaces,
            crusher: is_crusher,
            revision,
            last_use: self.crowd_flow_cache.use_clock,
            field: Arc::clone(&field),
        });
        field
    }
}
