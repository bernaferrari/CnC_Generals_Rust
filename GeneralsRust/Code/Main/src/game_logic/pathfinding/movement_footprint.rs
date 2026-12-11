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
        // Fast unrolled ground path for 2x2 (radius=1, center=false) and 3x3
        // (radius=1, center=true) vehicles using row bitwise OR to skip empty rows
        // with one branch.
        if self.radius == 1 && !layer.is_elevated() {
            let x0 = position.x - 1;
            let y0 = position.y - 1;
            let span = if self.center_in_cell { 3 } else { 2 };
            if x0 < 0 || y0 < 0 || x0 + span > grid.width || y0 + span > grid.height {
                check.movement_invalid = true;
                return check;
            }
            let width = grid.width as usize;
            let occ_pos = grid.occ_pos_unit.as_slice();
            let occ_goal = grid.occ_goal_unit.as_slice();
            let mut row = y0 as usize * width + x0 as usize;
            if span == 3 {
                for _ in 0..3 {
                    let a = occ_pos[row];
                    let b = occ_pos[row + 1];
                    let c = occ_pos[row + 2];
                    if (a | b | c) != 0 {
                        if a != 0 && self.check_occupant(grid, a, occ_goal[row], &mut check) {
                            return check;
                        }
                        if b != 0 && self.check_occupant(grid, b, occ_goal[row + 1], &mut check) {
                            return check;
                        }
                        if c != 0 && self.check_occupant(grid, c, occ_goal[row + 2], &mut check) {
                            return check;
                        }
                    }
                    row += width;
                }
            } else {
                for _ in 0..2 {
                    let a = occ_pos[row];
                    let b = occ_pos[row + 1];
                    if (a | b) != 0 {
                        if a != 0 && self.check_occupant(grid, a, occ_goal[row], &mut check) {
                            return check;
                        }
                        if b != 0 && self.check_occupant(grid, b, occ_goal[row + 1], &mut check) {
                            return check;
                        }
                    }
                    row += width;
                }
            }
            return check;
        }
        // Fast unrolled ground path for 4x4 (radius=2, center=false) and 5x5
        // (radius=2, center=true) large vehicles (dozers, heavy tanks, trucks).
        if self.radius == 2 && !layer.is_elevated() {
            let x0 = position.x - 2;
            let y0 = position.y - 2;
            let span = if self.center_in_cell { 5 } else { 4 };
            if x0 < 0 || y0 < 0 || x0 + span > grid.width || y0 + span > grid.height {
                check.movement_invalid = true;
                return check;
            }
            let width = grid.width as usize;
            let occ_pos = grid.occ_pos_unit.as_slice();
            let occ_goal = grid.occ_goal_unit.as_slice();
            let mut row = y0 as usize * width + x0 as usize;
            if span == 4 {
                for _ in 0..4 {
                    let a = occ_pos[row];
                    let b = occ_pos[row + 1];
                    let c = occ_pos[row + 2];
                    let d = occ_pos[row + 3];
                    if (a | b | c | d) != 0 {
                        if a != 0 && self.check_occupant(grid, a, occ_goal[row], &mut check) {
                            return check;
                        }
                        if b != 0 && self.check_occupant(grid, b, occ_goal[row + 1], &mut check) {
                            return check;
                        }
                        if c != 0 && self.check_occupant(grid, c, occ_goal[row + 2], &mut check) {
                            return check;
                        }
                        if d != 0 && self.check_occupant(grid, d, occ_goal[row + 3], &mut check) {
                            return check;
                        }
                    }
                    row += width;
                }
            } else {
                for _ in 0..5 {
                    let a = occ_pos[row];
                    let b = occ_pos[row + 1];
                    let c = occ_pos[row + 2];
                    let d = occ_pos[row + 3];
                    let e = occ_pos[row + 4];
                    if (a | b | c | d | e) != 0 {
                        if a != 0 && self.check_occupant(grid, a, occ_goal[row], &mut check) {
                            return check;
                        }
                        if b != 0 && self.check_occupant(grid, b, occ_goal[row + 1], &mut check) {
                            return check;
                        }
                        if c != 0 && self.check_occupant(grid, c, occ_goal[row + 2], &mut check) {
                            return check;
                        }
                        if d != 0 && self.check_occupant(grid, d, occ_goal[row + 3], &mut check) {
                            return check;
                        }
                        if e != 0 && self.check_occupant(grid, e, occ_goal[row + 4], &mut check) {
                            return check;
                        }
                    }
                    row += width;
                }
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
            // Ground stamps are row-major. Scan contiguous IDs, and read
            // the goal and live facts only for occupied cells.
            let width = grid.width as usize;
            for y in ys {
                let row = y as usize * width;
                let start = row + xs.start as usize;
                let end = row + xs.end as usize;
                for (offset, &position) in grid.occ_pos_unit[start..end].iter().enumerate() {
                    if position != 0
                        && self.check_occupant(
                            grid,
                            position,
                            grid.occ_goal_unit[start + offset],
                            &mut check,
                        )
                    {
                        return check;
                    }
                }
            }
        }
        check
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

    #[inline]
    pub(super) fn blocked_by_ally(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> bool {
        self.check(grid, position, layer).ally_fixed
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
