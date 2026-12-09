//! Cost calculations used by `Pathfinder::findClosestPath`.
//!
//! These mirror `PathfindCell::costToGoal`, `costSoFar`, and
//! `Pathfinder::examineNeighboringCells` in AIPathfind.cpp.

pub(super) const COST_ORTHO: i32 = 10;
pub(super) const COST_DIAG: i32 = 14;
/// C++ `AIPathfind.cpp:6275`: `newCostSoFar += 7 * COST_DIAGONAL` for a flat
/// non-pinched cliff cell (`fabs(fromPos.z - toPos.z) < PATHFIND_CELL_SIZE_F`).
pub(super) const FLAT_CLIFF_SURCHARGE: i32 = 7 * COST_DIAG;
/// C++ `AIPathfind.cpp:6314`: `if (notZonePassable) newCostSoFar += 100 * COST_ORTHOGONAL`.
pub(super) const IMPASSABLE_ZONE_SURCHARGE: i32 = 100 * COST_ORTHO;
/// C++ `AIPathfind.cpp:6317`: `if (newCell->getType() == CELL_OBSTACLE) newCostSoFar += 100 * COST_ORTHOGONAL`.
pub(super) const OBSTACLE_SURCHARGE: i32 = 100 * COST_ORTHO;

pub(super) fn heuristic(dx: i32, dy: i32) -> i32 {
    let dx = dx.abs();
    let dy = dy.abs();
    COST_ORTHO * dx.max(dy) + 5 * dx.min(dy)
}

pub(super) fn step(
    previous: Option<(i32, i32)>,
    parent: (i32, i32),
    next: (i32, i32),
    pinched: bool,
) -> i32 {
    let direction = (parent.0 - next.0, parent.1 - next.1);
    let mut cost = if direction.0 == 0 || direction.1 == 0 {
        COST_ORTHO
    } else {
        COST_DIAG
    };
    if pinched {
        cost += COST_DIAG;
    }
    if let Some(previous) = previous {
        let prior = (previous.0 - parent.0, previous.1 - parent.1);
        if prior != direction {
            let dot = prior.0 * direction.0 + prior.1 * direction.1;
            cost += if dot > 0 {
                4
            } else if dot == 0 {
                8
            } else {
                16
            };
        }
    }
    cost
}

/// C++ `Pathfinder::examineNeighboringCells` surcharges (`AIPathfind.cpp:6263-6279`,
/// `:6313-6318`).
pub(super) fn neighbor_surcharges(
    is_cliff: bool,
    pinched: bool,
    is_flat_cliff: bool,
    not_zone_passable: bool,
    is_obstacle: bool,
) -> i32 {
    let mut extra = 0;
    if is_cliff && !pinched {
        if is_flat_cliff {
            extra += FLAT_CLIFF_SURCHARGE;
        }
    } else if pinched {
        extra += COST_ORTHO;
    }
    if not_zone_passable {
        extra += IMPASSABLE_ZONE_SURCHARGE;
    }
    if is_obstacle {
        extra += OBSTACLE_SURCHARGE;
    }
    extra
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbor_surcharges_match_cpp_examine_neighboring_cells() {
        assert_eq!(neighbor_surcharges(false, false, false, false, false), 0);
        // Flat cliff (not pinched): +7*COST_DIAGONAL = 98.
        assert_eq!(neighbor_surcharges(true, false, true, false, false), 98);
        // Steep cliff (not pinched): +0.
        assert_eq!(neighbor_surcharges(true, false, false, false, false), 0);
        // Pinched cliff takes the else-if pinched branch (+COST_ORTHO = 10), not flat cliff.
        assert_eq!(neighbor_surcharges(true, true, true, false, false), 10);
        // Impassable zone and obstacle each add +100*COST_ORTHOGONAL = 1000.
        assert_eq!(neighbor_surcharges(false, false, false, true, false), 1000);
        assert_eq!(neighbor_surcharges(false, false, false, false, true), 1000);
        assert_eq!(neighbor_surcharges(false, false, false, true, true), 2000);
    }
}
