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
}

impl MovementFootprint {
    /// C++ `checkForMovement`: `None` when off the map or `enemyFixed`.
    fn check(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<MovementCheck> {
        let mut check = MovementCheck {
            ally_fixed: false,
            ally_moving: false,
        };
        let above = self.radius + i32::from(self.center_in_cell);
        let xs = position.x - self.radius..position.x + above;
        let ys = position.y - self.radius..position.y + above;
        if xs.is_empty() || ys.is_empty() {
            return Some(check);
        }
        if !grid.is_valid_pos(GridPos::new(xs.start, ys.start))
            || !grid.is_valid_pos(GridPos::new(xs.end - 1, ys.end - 1))
        {
            return None;
        }
        if layer.is_elevated() {
            for x in xs {
                for y in ys.clone() {
                    if let Some((position, goal)) =
                        grid.occupancy_unit_ids(GridPos::new(x, y), layer)
                    {
                        self.check_occupant(grid, position, goal, &mut check)?;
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
                    if position != 0 {
                        self.check_occupant(
                            grid,
                            position,
                            grid.occ_goal_unit[start + offset],
                            &mut check,
                        )?;
                    }
                }
            }
        }
        Some(check)
    }

    fn check_occupant(
        &self,
        grid: &PathfindingGrid,
        position: u32,
        goal: u32,
        check: &mut MovementCheck,
    ) -> Option<()> {
        let Some(occupant) = grid.position_occupant_facts(position, self.mover.0) else {
            return Some(());
        };
        if position != goal {
            check.ally_moving |= occupant.allied;
        } else if !(self.is_infantry && occupant.infantry) {
            if occupant.allied {
                check.ally_fixed = true;
            } else if !occupant.can_crush {
                return None;
            }
        }
        Some(())
    }

    /// `examineNeighboringCells` occupancy cost in C++ cost units
    /// (AIPathfind.cpp:6241-6291): `allyMoving` within 10 cells of the start
    /// and any `allyFixedCount` each add `3*COST_DIAGONAL`; `enemyFixed`
    /// skips the cell.
    pub(super) fn cost(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<i32> {
        self.cost_and_ally_block(grid, position, layer)
            .map(|(cost, _)| cost)
    }

    pub(super) fn cost_and_ally_block(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> Option<(i32, bool)> {
        let check = self.check(grid, position, layer)?;
        let near = (position.x - self.start.x).abs() < 10 && (position.y - self.start.y).abs() < 10;
        let mut cost = 0;
        if check.ally_moving && near {
            cost += 3 * COST_DIAGONAL as i32;
        }
        if check.ally_fixed {
            cost += 3 * COST_DIAGONAL as i32;
        }
        Some((cost, check.ally_fixed))
    }

    pub(super) fn blocked_by_ally(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> bool {
        self.check(grid, position, layer).is_some_and(|check| check.ally_fixed)
    }

    /// The line-seed callback aborts on `enemyFixed` or any `allyFixedCount`
    /// (AIPathfind.cpp:6034-6050).
    pub(super) fn line_seed_clear(
        &self,
        grid: &PathfindingGrid,
        position: GridPos,
        layer: PathfindLayerEnum,
    ) -> bool {
        self.check(grid, position, layer)
            .is_some_and(|check| !check.ally_fixed)
    }
}
