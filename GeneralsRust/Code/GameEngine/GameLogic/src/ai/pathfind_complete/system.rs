//! Per-world adapter from classic XY coordinates and objects to simulation A*.

use super::*;
use generals_sim::pathfinding::PathSchedule;
use std::collections::{HashMap, HashSet};

pub(crate) struct PathfindingSystem {
    pub(super) pathfinder: AStarPathfinder,
    pub(super) bridge_count: u32,
    schedule: PathSchedule,
    extent: (ICoord2D, ICoord2D),
    footprints: HashMap<ObjectID, HashSet<GridCoord>>,
    is_map_ready: bool,
    pub(super) covered: HashMap<GridCoord, PathfindCellType>,
}

impl std::fmt::Debug for PathfindingSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathfindingSystem")
            .field("width", &self.width())
            .field("height", &self.height())
            .field("bridge_count", &self.bridge_count)
            .finish()
    }
}

impl PathfindingSystem {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        Self {
            pathfinder: AStarPathfinder::new(width, height),
            bridge_count: 0,
            schedule: PathSchedule::default(),
            extent: (
                ICoord2D::ZERO,
                ICoord2D::new(width as i32 - 1, height as i32 - 1),
            ),
            footprints: HashMap::new(),
            is_map_ready: false,
            covered: HashMap::new(),
        }
    }

    pub(crate) fn width(&self) -> usize {
        self.pathfinder.width()
    }

    pub(crate) fn height(&self) -> usize {
        self.pathfinder.height()
    }

    pub(crate) fn get_cell_type_at_layer(
        &self,
        pos: &Coord3D,
        layer: PathfindLayerEnum,
    ) -> Option<PathfindCellType> {
        self.pathfinder
            .get_cell_type_on_layer(GridCoord::from_world(pos), layer)
    }

    pub(crate) fn remove_footprint(&mut self, id: ObjectID) {
        if let Some(cells) = self.footprints.remove(&id) {
            for cell in cells {
                if self.pathfinder.clear_cell_obstacle_id(cell, id)
                    && let Some(kind) = self.covered.remove(&cell)
                {
                    self.pathfinder.set_cell_type(cell, kind);
                }
            }
        }
    }

    pub(crate) fn is_point_on_wall(&self, pos: &Coord3D) -> bool {
        self.get_cell_type_at_layer(pos, PathfindLayerEnum::Wall) == Some(PathfindCellType::Clear)
    }
}
