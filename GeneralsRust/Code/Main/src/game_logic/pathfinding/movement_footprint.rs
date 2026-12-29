use super::*;

/// Per-search facts used when examining every cell covered by a mover.
pub(super) struct MovementFootprint {
    pub(super) mover: ObjectId,
    pub(super) start: GridPos,
    pub(super) radius: i32,
    pub(super) center_in_cell: bool,
    pub(super) is_infantry: bool,
}

/// C++ `TCheckMovementInfo` results for one footprint (AIPathfind.cpp:4971-5075),
/// with `considerTransient == false` as every caller here uses it.
struct MovementCheck {
    ally_fixed: bool,
    ally_moving: bool,
    /// C++ `!checkForMovement(...) || info.enemyFixed` at the caller. Enemy-fixed
    /// cells still carry any ally costs accumulated during the scan; tunneling
    /// may expand them even though they do not clear the tunneling state.
    movement_invalid: bool,
}

impl MovementFootprint {
    /// C++ `checkForMovement` plus its caller's `enemyFixed` test. The scan
    /// always returns the occupancy facts gathered before the rejection so a
    /// tunneling search can preserve C++'s ally surcharges.
    #[inline(always)]
    fn check(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> MovementCheck {
        let mut check = MovementCheck {
            ally_fixed: false,
            ally_moving: false,
            movement_invalid: false,
        };
        // Fast path: 1x1 ground footprint (infantry / single-cell units).
        if self.radius == 0 && self.center_in_cell && !layer.is_elevated() {
            if !grid.is_valid_pos(position) {
                check.movement_invalid = true;
                return check;
            }
            let idx = position.y as usize * grid.width as usize + position.x as usize;
            let occ = grid.occ_pos_unit[idx];
            if occ != 0 {
                let _ = self.check_occupant(grid, occ, grid.occ_goal_unit[idx], &mut check);
            }
            return check;
        }
        let above = self.radius + i32::from(self.center_in_cell);
        let xs = position.x - self.radius..position.x + above;
        let ys = position.y - self.radius..position.y + above;
        if xs.is_empty() || ys.is_empty() {
            return check;
        }
        if !grid.is_valid_pos(GridPos::new(xs.start, ys.start))
            || !grid.is_valid_pos(GridPos::new(xs.end - 1, ys.end - 1))
        {
            check.movement_invalid = true;
            return check;
        }
        if layer.is_elevated() {
            for x in xs {
                for y in ys.clone() {
                    if let Some((position, goal)) =
                        grid.occupancy_unit_ids(GridPos::new(x, y), layer)
                    {
                        if self.check_occupant(grid, position, goal, &mut check) {
                            return check;
                        }
                    }
                }
            }
        } else {
            // The common 2..=5 footprints keep a compile-time row width
            // so an empty row costs one reduction and one branch.
            let start = ys.start as usize * grid.width as usize + xs.start as usize;
            match xs.len() {
                2 => self.check_square::<2>(grid, start, &mut check),
                3 => self.check_square::<3>(grid, start, &mut check),
                4 => self.check_square::<4>(grid, start, &mut check),
                5 => self.check_square::<5>(grid, start, &mut check),
                _ => {
                    for row in (start..).step_by(grid.width as usize).take(ys.len()) {
                        if self.check_row(
                            grid,
                            row,
                            &grid.occ_pos_unit[row..row + xs.len()],
                            &mut check,
                        ) {
                            break;
                        }
                    }
                }
            }
        }
        check
    }

    #[inline]
    fn check_square<const N: usize>(
        &self,
        grid: &PathfindingGrid,
        mut row: usize,
        check: &mut MovementCheck,
    ) {
        for _ in 0..N {
            let positions = &grid.occ_pos_unit[row..row + N];
            if positions.iter().fold(0, |ids, &id| ids | id) != 0
                && self.check_row(grid, row, positions, check)
            {
                break;
            }
            row += grid.width as usize;
        }
    }

    #[inline]
    fn check_row(
        &self,
        grid: &PathfindingGrid,
        row: usize,
        positions: &[u32],
        check: &mut MovementCheck,
    ) -> bool {
        positions.iter().enumerate().any(|(offset, &position)| {
            position != 0
                && self.check_occupant(grid, position, grid.occ_goal_unit[row + offset], check)
        })
    }

    /// Returns true when C++ `checkForMovement` returns false immediately
    /// (a fixed ally without an AI update). Enemy-fixed cells only mark the
    /// footprint invalid and the scan continues, as in C++.
    #[inline]
    fn check_occupant(
        &self,
        grid: &PathfindingGrid,
        position: u32,
        goal: u32,
        check: &mut MovementCheck,
    ) -> bool {
        let Some(occupant) = grid.position_occupant_facts(position, self.mover.0) else {
            return false;
        };
        if position != goal {
            check.ally_moving |= occupant.allied;
        } else if !(self.is_infantry && occupant.infantry) {
            if occupant.allied {
                if !occupant.has_ai {
                    check.movement_invalid = true;
                    return true;
                }
                check.ally_fixed = true;
            } else if !occupant.can_crush {
                check.movement_invalid = true;
            }
        }
        false
    }

    /// `examineNeighboringCells` occupancy cost in C++ cost units
    /// (AIPathfind.cpp:6241-6291): `allyMoving` within 10 cells of the start
    /// and any `allyFixedCount` each add `3*COST_DIAGONAL`; invalid footprints
    /// are rejected unless the caller is tunneling.
    #[inline]
    pub(super) fn cost(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<i32> {
        self.cost_and_ally_block(grid, position, layer)
            .map(|(cost, _)| cost)
    }

    #[inline(always)]
    pub(super) fn cost_and_ally_block(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<(i32, bool)> {
        let (cost, ally_fixed, movement_invalid) =
            self.cost_ally_block_and_invalid(grid, position, layer);
        (!movement_invalid).then_some((cost, ally_fixed))
    }

    /// Occupancy cost and validity separated. C++ tunneling still expands a
    /// cell when the footprint is invalid, but the invalid footprint must not
    /// clear `m_isTunneling` (AIPathfind.cpp:6241-6249).
    #[inline(always)]
    pub(super) fn cost_ally_block_and_invalid(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> (i32, bool, bool) {
        let check = self.check(grid, position, layer);
        let near = (position.x - self.start.x).abs() < 10 && (position.y - self.start.y).abs() < 10;
        let mut cost = 0;
        if check.ally_moving && near {
            cost += 3 * COST_DIAGONAL as i32;
        }
        if check.ally_fixed {
            cost += 3 * COST_DIAGONAL as i32;
        }
        (cost, check.ally_fixed, check.movement_invalid)
    }

    /// The line-seed callback aborts when the movement check is invalid or any
    /// `allyFixedCount` is present (AIPathfind.cpp:6034-6050).
    #[inline]
    pub(super) fn line_seed_clear(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> bool {
        let check = self.check(grid, position, layer);
        !check.movement_invalid && !check.ally_fixed
    }
}
