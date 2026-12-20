//! PartitionManager.cpp:3123-3316 FASTER_GCO visitation; no ambient object lookup.
use super::*;

impl PartitionManager {
    /// C++ `getClosestObjects` cell ordering: cells sorted by radius bucket,
    /// then Y/X offset, matching `m_radiusVec` ring visitation under
    /// FASTER_GCO.
    fn sorted_search_cells(
        &self,
        position: &Coord3D,
        range: f32,
    ) -> Vec<(i32, i32, i32, CellCoord)> {
        let center = CellCoord::from_world_pos(position);
        let max_radius = super::super::partition_coi::world_to_cell_dist(range.max(0.0));
        let cell_size = f64::from(PARTITION_CELL_SIZE);
        let mut cells = self
            .cells
            .keys()
            .filter_map(|cell| {
                let dx = cell.x - center.x;
                let dy = cell.y - center.y;
                let gap_x = f64::from((dx.abs() - 1).max(0)) * cell_size;
                let gap_y = f64::from((dy.abs() - 1).max(0)) * cell_size;
                let gap = ((gap_x * gap_x + gap_y * gap_y) as f32).sqrt();
                // calcMinRadius uses sqrtf before the original REAL_TO_INT_CEIL.
                let radius =
                    game_engine::base_type::real_to_int_ceil((f64::from(gap) / cell_size) as f32);
                (range >= HUGE_DIST || radius <= max_radius).then_some((radius, dy, dx, *cell))
            })
            .collect::<Vec<_>>();
        cells.sort_by_key(|(radius, y, x, _)| (*radius, *y, *x));
        cells
    }

    /// Candidate identity order is radius bucket, Y/X offset, then newest COI first.
    /// Callers perform the original live distance and filter observations afterwards.
    pub(crate) fn ordered_search_candidates(
        &self,
        position: &Coord3D,
        range: f32,
    ) -> Vec<ObjectId> {
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for (_, _, _, coord) in self.sorted_search_cells(position, range) {
            for id in &self.cells[&coord].objects {
                if seen.insert(*id) {
                    result.push(*id);
                }
            }
        }
        result
    }

    /// C++ `getClosestObject` under FASTER_GCO (PartitionManager.cpp:3245-3315):
    /// rings are visited innermost-first, each cell's COI list head-first with
    /// done-flag dedup. `accept(id, best_distance)` returns `Some(distance)`
    /// only for a strictly-closer allowed candidate; the first ring that
    /// accepts one ends the search after that ring finishes.
    pub(crate) fn closest_ordered_candidate(
        &self,
        position: &Coord3D,
        range: f32,
        mut accept: impl FnMut(ObjectId, f32) -> Option<f32>,
    ) -> Option<ObjectId> {
        let mut seen = HashSet::new();
        let mut best: Option<(ObjectId, f32)> = None;
        let mut accepted_ring = None;
        for (radius, _, _, coord) in self.sorted_search_cells(position, range) {
            if accepted_ring.is_some_and(|ring| ring != radius) {
                break;
            }
            for id in &self.cells[&coord].objects {
                if !seen.insert(*id) {
                    continue;
                }
                let best_distance = best.map_or(range * range, |(_, distance)| distance);
                if let Some(distance) = accept(*id, best_distance) {
                    best = Some((*id, distance));
                    accepted_ring = Some(radius);
                }
            }
        }
        best.map(|(id, _)| id)
    }
}
