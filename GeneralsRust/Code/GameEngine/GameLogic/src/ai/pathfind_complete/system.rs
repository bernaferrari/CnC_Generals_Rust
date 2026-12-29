//! Per-world adapter from classic XY coordinates and objects to simulation A*.

use super::*;
use crate::common::{INVALID_ID, KindOf};
use crate::object::Object;
use generals_game_domain::ObjectId;
use generals_sim::pathfinding::{PathSchedule, SearchOptions, SearchPathNode};
use std::collections::{HashMap, HashSet};

pub struct PathfindingSystem {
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
    pub fn new(width: usize, height: usize) -> Self {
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

    pub fn reset(&mut self) {
        *self = Self::new(0, 0);
    }

    pub fn width(&self) -> usize {
        self.pathfinder.width()
    }

    pub fn height(&self) -> usize {
        self.pathfinder.height()
    }

    pub fn is_map_ready(&self) -> bool {
        self.is_map_ready
    }

    pub fn new_map(&mut self) {
        self.pathfinder.reset();
        self.footprints.clear();
        self.bridge_count = 0;
        self.covered.clear();
        self.extent = (
            ICoord2D::ZERO,
            ICoord2D::new(self.width() as i32 - 1, self.height() as i32 - 1),
        );
        self.new_map_from_classified_cells();
    }

    pub fn new_map_from_classified_cells(&mut self) {
        self.schedule = PathSchedule::default();
        self.clear_zone_passable_flags();
        self.is_map_ready = self.width() > 0 && self.height() > 0;
    }

    pub fn clear_zone_passable_flags(&mut self) {
        self.pathfinder.clear_zone_passable_flags();
    }

    pub fn logical_extent(&self) -> (ICoord2D, ICoord2D) {
        self.extent
    }

    pub fn set_logical_extent(&mut self, lo: ICoord2D, hi: ICoord2D) {
        self.extent = (lo, hi);
    }

    pub fn queue_for_path(&mut self, object_id: ObjectID) -> bool {
        object_id != INVALID_ID && self.schedule.queue_unit(ObjectId(object_id))
    }

    pub fn process_queue_with_owner(
        &mut self,
        max_per_frame: usize,
        mut do_pathfind: impl FnMut(ObjectID, &mut PathfindingSystem) -> Result<bool, String>,
    ) -> Result<usize, String> {
        self.schedule.begin_frame();
        let mut processed = 0;
        // A callback can queue itself for another attempt on the next tick.
        for _ in 0..max_per_frame.min(self.schedule.request_count()) {
            if !self.schedule.budget_remaining() {
                break;
            }
            let Some(request) = self.schedule.pop() else {
                break;
            };
            processed += usize::from(do_pathfind(request.unit_id.0, self)?);
        }
        Ok(processed)
    }

    fn ignored_cells(&self, id: Option<ObjectID>) -> Option<&HashSet<GridCoord>> {
        self.footprints.get(&id?)
    }

    /// Return the accepted grid chain, including the seed and the actual
    /// endpoint. A partial route never substitutes the requested destination.
    pub fn find_path(&mut self, request: PathRequest) -> Option<Vec<SearchPathNode>> {
        let start = GridCoord::from_world(&request.from);
        let goal = GridCoord::from_world(&request.to);
        let (lo, hi) = self.extent;
        let inside = |c: GridCoord| c.x >= lo.x && c.x <= hi.x && c.y >= lo.y && c.y <= hi.y;
        let options = SearchOptions {
            is_crusher: request.is_crusher,
            allow_partial: request.allow_partial,
            ignore_cells: self.ignored_cells(request.ignore_obstacle_id),
            cell_allowed: if request.is_human {
                Some(&inside)
            } else {
                None
            },
            starts_tunneling: self.pathfinder.get_cell_type(start)
                == Some(PathfindCellType::Obstacle),
            seed_line_to_goal: true,
            ..Default::default()
        };
        match self
            .pathfinder
            .search(start, goal, request.surfaces, options)
        {
            Ok((nodes, cells)) => {
                self.schedule.charge(cells);
                Some(nodes)
            }
            Err(cells) => {
                self.schedule.charge(cells);
                None
            }
        }
    }

    pub fn set_cell_type(&mut self, pos: &Coord3D, kind: PathfindCellType) {
        self.set_cell_type_at_layer(pos, PathfindLayerEnum::Ground, kind);
    }

    pub fn get_cell_type(&self, pos: &Coord3D) -> Option<PathfindCellType> {
        self.pathfinder.get_cell_type(GridCoord::from_world(pos))
    }

    pub fn get_cell_type_at_cell(
        &self,
        layer: PathfindLayerEnum,
        x: i32,
        y: i32,
    ) -> Option<PathfindCellType> {
        self.pathfinder
            .get_cell_type_on_layer(GridCoord::new(x, y), layer)
    }

    pub fn get_cell_type_at_layer(
        &self,
        pos: &Coord3D,
        layer: PathfindLayerEnum,
    ) -> Option<PathfindCellType> {
        self.pathfinder
            .get_cell_type_on_layer(GridCoord::from_world(pos), layer)
    }

    pub fn set_cell_type_at_layer(
        &mut self,
        pos: &Coord3D,
        layer: PathfindLayerEnum,
        kind: PathfindCellType,
    ) {
        let cell = GridCoord::from_world(pos);
        if layer == PathfindLayerEnum::Ground {
            self.detach_owner(cell);
        }
        self.pathfinder.set_cell_type_on_layer(cell, layer, kind);
    }

    pub fn get_cell_obstacle_id(&self, cell: GridCoord) -> Option<ObjectID> {
        self.pathfinder.get_cell_obstacle_id(cell)
    }

    pub fn client_safe_quick_does_path_exist(
        &self,
        locomotors: &crate::locomotor::LocomotorSet,
        from: &Coord3D,
        to: &Coord3D,
    ) -> bool {
        self.pathfinder
            .search(
                GridCoord::from_world(from),
                GridCoord::from_world(to),
                locomotors.valid_surfaces(),
                SearchOptions {
                    seed_line_to_goal: true,
                    ..Default::default()
                },
            )
            .is_ok()
    }

    pub fn is_line_passable_for_surfaces_on_layer(
        &self,
        from: &Coord3D,
        to: &Coord3D,
        surfaces: u32,
        layer: PathfindLayerEnum,
        ignore: Option<ObjectID>,
    ) -> bool {
        let start = GridCoord::from_world(from);
        let end = GridCoord::from_world(to);
        let ignored = self.ignored_cells(ignore);
        let passable = |cell| {
            self.pathfinder
                .is_passable_on_layer_with_ignore(cell, layer, surfaces, false, ignored)
        };
        if !passable(start) {
            return false;
        }
        if start == end {
            return true;
        }
        let mut clear = true;
        generals_sim::pathfinding::visit_cell_line(
            (start.x, start.y),
            (end.x, end.y),
            |(px, py), (x, y)| {
                let cell = GridCoord::new(x, y);
                if self.pathfinder.get_cell_type(cell).is_none() {
                    return false;
                }
                // A clear deck continues an existing crossing. Entry from shore
                // and the initial cell still require a matching surface.
                clear = (layer.is_elevated()
                    && self
                        .pathfinder
                        .resolved_layer_at(GridCoord::new(px, py), layer)
                        == Some(layer)
                    && self.pathfinder.get_cell_type_on_layer(cell, layer)
                        == Some(PathfindCellType::Clear))
                    || passable(cell);
                clear && cell != end
            },
        );
        clear
    }

    pub fn valid_locomotor_surfaces_for_cell_type(
        kind: PathfindCellType,
    ) -> LocomotorSurfaceTypeMask {
        AStarPathfinder::valid_locomotor_surfaces_for_cell_type(kind)
    }

    pub fn valid_movement_position(
        &self,
        surfaces: LocomotorSurfaceTypeMask,
        is_crusher: bool,
        pos: &Coord3D,
        ignore: Option<ObjectID>,
    ) -> bool {
        self.pathfinder.is_passable_on_layer_with_ignore(
            GridCoord::from_world(pos),
            PathfindLayerEnum::Ground,
            surfaces,
            is_crusher,
            self.ignored_cells(ignore),
        )
    }

    fn detach_owner(&mut self, cell: GridCoord) {
        if let Some(owner) = self.get_cell_obstacle_id(cell) {
            self.pathfinder.clear_cell_obstacle_id(cell, owner);
            self.covered.remove(&cell);
            if let Some(cells) = self.footprints.get_mut(&owner) {
                cells.remove(&cell);
            }
        }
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

    pub fn classify_object_footprint(&mut self, obj: &Object) -> Result<(), String> {
        let id = obj.get_id();
        let rubble = match obj.get_body_module() {
            Some(body) => {
                body.lock()
                    .map_err(|_| format!("Cannot read body of object {id}"))?
                    .get_damage_state()
                    == crate::common::BodyDamageType::Rubble
            }
            None => false,
        };
        self.remove_footprint(id);
        if rubble || !(obj.is_kind_of(KindOf::Structure) || obj.is_kind_of(KindOf::Immobile)) {
            return Ok(());
        }
        let fence = obj.get_template().get_fence_width() > 0.0;
        let cells = self.footprint_cells(obj);
        for &cell in &cells {
            let terrain = self
                .covered
                .get(&cell)
                .copied()
                .or_else(|| self.pathfinder.get_cell_type(cell));
            self.detach_owner(cell);
            if let Some(kind) = terrain.filter(|kind| *kind != PathfindCellType::Clear) {
                self.covered.insert(cell, kind);
            }
            self.pathfinder.set_cell_obstacle_id(cell, id, fence, false);
        }
        self.footprints.insert(id, cells);
        Ok(())
    }

    fn footprint_cells(&self, obj: &Object) -> HashSet<GridCoord> {
        use game_engine::system::geometry::GeometryType;
        let shape = &obj.get_geometry_info().shape;
        let center = obj.get_position().truncate();
        let radius = shape.bounding_circle_radius;
        let axis = glam::Vec2::from_angle(-obj.get_orientation());
        let mut cells = HashSet::new();
        let lo = ((center - radius) / PATHFIND_CELL_SIZE_F)
            .floor()
            .as_ivec2()
            .max(ICoord2D::ZERO);
        let hi = ((center + radius) / PATHFIND_CELL_SIZE_F)
            .floor()
            .as_ivec2()
            .min(ICoord2D::new(
                self.width() as i32 - 1,
                self.height() as i32 - 1,
            ));
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                let cell = GridCoord::new(x, y);
                let delta = cell.to_world(0.0).truncate() - center;
                let inside = if shape.geometry_type == GeometryType::Box {
                    let local = axis.rotate(delta).abs();
                    local.x <= shape.major_radius() && local.y <= shape.minor_radius()
                } else {
                    delta.length_squared() <= radius * radius
                };
                if inside {
                    cells.insert(cell);
                }
            }
        }
        cells
    }

    pub fn is_point_on_wall(&self, pos: &Coord3D) -> bool {
        self.get_cell_type_at_layer(pos, PathfindLayerEnum::Wall) == Some(PathfindCellType::Clear)
    }
}
