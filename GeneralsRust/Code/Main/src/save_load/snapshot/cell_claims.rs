//! Who stands on, and who is heading for, each ground cell of the pathfinder.
//!
//! Units may overlap, and a cell only knows the last one that claimed it. That
//! cannot be worked out again from where the units stand, so it is saved.

use crate::game_logic::pathfinding::{GridPos, PathGoalUpdate, PathPositionFootprint, PathfindingGrid};
use crate::game_logic::{GameLogic, ObjectId};
use generals_sim::pathfinding::PathfindLayerEnum;
use glam::Vec3;
use serde::{Deserialize, Serialize};

const GROUND: u8 = PathfindLayerEnum::Ground as u8;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Claim {
    x: i32,
    y: i32,
    standing: u32,
    heading: u32,
    flying: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CellClaims(Vec<Claim>);

fn claim_at(grid: &PathfindingGrid, x: i32, y: i32) -> Claim {
    let cell = GridPos::new(x, y);
    Claim {
        x,
        y,
        standing: grid.ground_position_unit(cell),
        heading: grid.ground_goal_unit(cell),
        flying: grid.goal_aircraft(cell),
    }
}

impl CellClaims {
    pub(super) fn capture(grid: &PathfindingGrid) -> Self {
        let cells = (0..grid.height()).flat_map(|y| (0..grid.width()).map(move |x| (x, y)));
        Self(
            cells
                .map(|(x, y)| claim_at(grid, x, y))
                .filter(|c| c.standing != 0 || c.heading != 0 || c.flying != 0)
                .collect(),
        )
    }

    /// Restore last-writer ownership of occupied cells. Classic reconstructs
    /// its goal cells from AI state, including the original half-cell shift.
    pub(super) fn apply(&self, world: &mut GameLogic) {
        let known = |id: u32| if world.objects.get(&ObjectId(id)).is_some() { id } else { 0 };
        let saved: std::collections::HashMap<_, _> = self
            .0
            .iter()
            .map(|c| {
                ((c.x, c.y), Claim {
                    standing: known(c.standing),
                    heading: known(c.heading),
                    flying: known(c.flying),
                    ..*c
                })
            })
            .collect();
        let restore_goals = world.rules.motion_rules.enhanced();
        let grid = &mut world.pathfinding_system.grid;
        // A radius of nothing is a footprint of one cell.
        let one = |unit_id| PathPositionFootprint { unit_id, radius: 0., layer: GROUND, on_ground: true };
        let mut wrong = Vec::new();
        for y in 0..grid.height() {
            for x in 0..grid.width() {
                let now = claim_at(grid, x, y);
                let then = saved.get(&(x, y)).copied()
                    .unwrap_or(Claim { x, y, standing: 0, heading: 0, flying: 0 });
                if now != then {
                    wrong.push((now, then));
                }
            }
        }
        // Clearing a goal also clears the cells around it, so clear them all
        // before anything is written.
        for (now, then) in &wrong {
            if now.standing != then.standing && now.standing != 0 {
                grid.clear_path_position_square(now.standing, 0., (now.x, now.y), GROUND);
            }
            if !restore_goals {
                continue;
            }
            for (was, is) in [(now.heading, then.heading), (now.flying, then.flying)] {
                if was != is && was != 0 {
                    grid.clear_path_goal_square(was, 0., (now.x, now.y), GROUND);
                }
            }
        }
        for then in saved.values() {
            let now = claim_at(grid, then.x, then.y);
            let (size, origin) = (grid.grid_size(), grid.origin());
            let middle = origin + Vec3::new(then.x as f32 + 0.5, 0., then.y as f32 + 0.5) * size;
            if then.standing != 0 && now.standing != then.standing {
                grid.update_path_position_cell(&one(then.standing), (-1, -1), middle);
            }
            if !restore_goals {
                continue;
            }
            if then.heading != 0 && now.heading != then.heading {
                grid.update_path_goal_cell(PathGoalUpdate {
                    unit_id: then.heading,
                    radius: 0.,
                    old_cell: (-1, -1),
                    old_layer: GROUND,
                    new_layer: GROUND,
                    new_on_ground: true,
                    goal: middle,
                });
            }
            if then.flying != 0 && now.flying != then.flying {
                grid.update_aircraft_goal_cell(then.flying, 0., (-1, -1), GROUND, middle, true);
            }
        }
    }
}
