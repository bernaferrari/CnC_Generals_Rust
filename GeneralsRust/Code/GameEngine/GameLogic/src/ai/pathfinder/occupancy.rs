//! Pathfinder cell, goal, unit, object-footprint, and wall occupancy mutations.
//!
//! C++ authority: `GeneralsMD/Code/GameEngine/Source/GameLogic/AI/AIPathfind.cpp`.

use std::collections::HashSet;

use generals_sim::pathfinding::{GridCoord, PathfindCellType, PathfindLayerEnum};

use super::Pathfinder;
use crate::ai::dual_world_registry_unavailable;
use crate::common::{Coord3D, ICoord2D, KindOf, ObjectID};
use crate::object::Object;
use crate::object::registry::OBJECT_REGISTRY;
use crate::path::PATHFIND_CELL_SIZE_F;

pub(crate) fn object_footprint_positions(obj: &Object) -> Option<Vec<Coord3D>> {
    object_footprint_positions_with_height(obj, |x, y| {
        crate::helpers::TheTerrainLogic::get().map_or(0.0, |terrain| {
            terrain.get_layer_height(x, y, crate::common::PathfindLayerEnum::Ground)
        })
    })
}

pub(crate) fn object_footprint_positions_with_height(
    obj: &Object,
    mut height: impl FnMut(f32, f32) -> f32,
) -> Option<Vec<Coord3D>> {
    if obj.is_kind_of(KindOf::Mine)
        || obj.is_kind_of(KindOf::Projectile)
        || obj.is_kind_of(KindOf::BridgeTower)
    {
        return None;
    }

    if !obj.is_kind_of(KindOf::Structure) && !obj.is_kind_of(KindOf::Barrier) {
        return None;
    }

    if obj.get_height_above_terrain() > PATHFIND_CELL_SIZE_F {
        return None;
    }

    let pos = *obj.get_position();
    let geom = obj.get_geometry_info();
    let angle = obj.get_orientation();

    let mut cells = HashSet::new();

    match obj.get_template_geometry_type() {
        Some(game_engine::system::geometry::GeometryType::Box) => {
            let halfsize_x = geom.get_major_radius();
            let halfsize_y = geom.get_minor_radius();
            let c = angle.cos();
            let s = angle.sin();
            let step = PATHFIND_CELL_SIZE_F * 0.5;
            let num_steps_x = ((2.0 * halfsize_x) / step).ceil() as i32;
            let num_steps_y = ((2.0 * halfsize_y) / step).ceil() as i32;
            let mut tl_x = pos.x - halfsize_x * c - halfsize_y * s;
            let mut tl_y = pos.y + halfsize_y * c - halfsize_x * s;
            let ydx = s * step;
            let ydy = -c * step;
            let xdx = c * step;
            let xdy = s * step;

            for _ in 0..num_steps_y {
                let mut x = tl_x;
                let mut y = tl_y;
                for _ in 0..num_steps_x {
                    let cx = ((x + 0.5) / PATHFIND_CELL_SIZE_F).floor() as i32;
                    let cy = ((y + 0.5) / PATHFIND_CELL_SIZE_F).floor() as i32;
                    if cx >= 0 && cy >= 0 {
                        cells.insert((cx, cy));
                    }
                    x += xdx;
                    y += xdy;
                }
                tl_x += ydx;
                tl_y += ydy;
            }
        }
        Some(game_engine::system::geometry::GeometryType::Sphere)
        | Some(game_engine::system::geometry::GeometryType::Cylinder)
        | None => {
            let radius = geom.get_major_radius();
            let top_left_x = ((0.5 + (pos.x - radius) / PATHFIND_CELL_SIZE_F).floor() as i32) - 1;
            let top_left_y = ((0.5 + (pos.y - radius) / PATHFIND_CELL_SIZE_F).floor() as i32) - 1;
            let mut size = radius / PATHFIND_CELL_SIZE_F;
            size += 0.4;
            let r2 = size * size;
            let bottom_right_x = top_left_x + (2.0 * size).ceil() as i32 + 2;
            let bottom_right_y = top_left_y + (2.0 * size).ceil() as i32 + 2;
            let center_x = pos.x / PATHFIND_CELL_SIZE_F;
            let center_y = pos.y / PATHFIND_CELL_SIZE_F;

            for j in top_left_y..bottom_right_y {
                for i in top_left_x..bottom_right_x {
                    let dx = i as f32 + 0.5 - center_x;
                    let dy = j as f32 + 0.5 - center_y;
                    if dx * dx + dy * dy <= r2 && i >= 0 && j >= 0 {
                        cells.insert((i, j));
                    }
                }
            }
        }
    }

    if cells.is_empty() {
        return Some(vec![pos]);
    }

    let mut positions = Vec::with_capacity(cells.len());
    for (cx, cy) in cells {
        let coord = GridCoord::new(cx, cy);
        let mut world = coord.to_world(0.0);
        world.z = height(world.x, world.y);
        positions.push(world);
    }
    Some(positions)
}

fn resolve_object_positions(object_id: ObjectID) -> Vec<Coord3D> {
    OBJECT_REGISTRY
        .with_object(object_id, object_footprint_positions)
        .flatten()
        .unwrap_or_default()
}

impl Pathfinder {
    pub fn set_cell_type_at(&mut self, pos: &Coord3D, cell_type: PathfindCellType) {
        self.set_cell_type_at_layer(pos, crate::path::PathfindLayerEnum::Ground, cell_type);
    }

    pub fn set_cell_type_at_layer(
        &mut self,
        pos: &Coord3D,
        layer: crate::path::PathfindLayerEnum,
        cell_type: PathfindCellType,
    ) {
        self.inner.set_cell_type_at_layer(
            pos,
            PathfindLayerEnum::from_u32(layer as u32),
            cell_type,
        );
    }

    #[cfg(test)]
    pub fn set_cell_type_for_test(&mut self, pos: &Coord3D, cell_type: PathfindCellType) {
        self.set_cell_type_at(pos, cell_type);
    }

    /// C++ `Pathfinder::updateAircraftGoal`.
    pub fn update_aircraft_goal(
        &mut self,
        goal_pos: &Coord3D,
        unit_id: ObjectID,
        radius: i32,
        center_in_cell: bool,
    ) {
        self.inner
            .update_aircraft_goal(goal_pos, unit_id, radius, center_in_cell);
    }

    /// C++ `Pathfinder::updateGoal`.
    pub fn update_goal_cells(
        &mut self,
        cell: GridCoord,
        unit_id: ObjectID,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
        interacts_with_bridge_end: bool,
    ) {
        self.inner.update_goal(
            cell,
            unit_id,
            layer,
            radius,
            center_in_cell,
            interacts_with_bridge_end,
        );
    }

    /// C++ `Pathfinder::updatePos`.
    pub fn update_pos_cells(
        &mut self,
        cell: GridCoord,
        unit_id: ObjectID,
        layer: PathfindLayerEnum,
        radius: i32,
        center_in_cell: bool,
        interacts_with_bridge_end: bool,
    ) {
        self.inner.update_pos(
            cell,
            unit_id,
            layer,
            radius,
            center_in_cell,
            interacts_with_bridge_end,
        );
    }

    /// C++ `Pathfinder::removePos` — clear previous occupancy without touching goal.
    pub fn remove_pos_cells(
        &mut self,
        unit_id: ObjectID,
        radius: i32,
        center_in_cell: bool,
        layer: PathfindLayerEnum,
    ) {
        self.inner
            .remove_pos(unit_id, radius, center_in_cell, layer);
    }

    /// C++ `Pathfinder::removeUnitFromPathfindMap`.
    pub fn remove_unit_from_pathfind_map(
        &mut self,
        unit_id: ObjectID,
        radius: i32,
        center_in_cell: bool,
        layer: PathfindLayerEnum,
    ) {
        self.inner
            .remove_unit_from_pathfind_map(unit_id, radius, center_in_cell, layer);
    }

    pub fn set_goal_cells(
        &mut self,
        unit_id: ObjectID,
        center_cell: ICoord2D,
        radius: i32,
        center_in_cell: bool,
        layer: PathfindLayerEnum,
        do_ground: bool,
        do_layer: bool,
    ) {
        self.inner.set_goal_cells(
            unit_id,
            center_cell,
            radius,
            center_in_cell,
            layer,
            do_ground,
            do_layer,
        );
    }

    pub fn clear_goal_cells(
        &mut self,
        unit_id: ObjectID,
        center_cell: ICoord2D,
        radius: i32,
        center_in_cell: bool,
        layer: PathfindLayerEnum,
        clear_ground: bool,
        clear_layer: bool,
    ) {
        self.inner.clear_goal_cells(
            unit_id,
            center_cell,
            radius,
            center_in_cell,
            layer,
            clear_ground,
            clear_layer,
        );
    }

    pub fn set_aircraft_goal_cells(
        &mut self,
        unit_id: ObjectID,
        center_cell: ICoord2D,
        radius: i32,
        center_in_cell: bool,
    ) {
        self.inner
            .set_aircraft_goal_cells(unit_id, center_cell, radius, center_in_cell);
    }

    pub fn clear_aircraft_goal_cells(
        &mut self,
        unit_id: ObjectID,
        center_cell: ICoord2D,
        radius: i32,
        center_in_cell: bool,
    ) {
        self.inner
            .clear_aircraft_goal_cells(unit_id, center_cell, radius, center_in_cell);
    }

    /// C++ `Pathfinder::removeObjectFromPathfindMap(obj)` (AIPathfind.cpp
    /// classifyObjectFootprint(obj, false)): clears this object's own
    /// footprint obstacle ids, and rubble cells, leaving foreign obstacles.
    pub fn remove_object_from_pathfind_map(&mut self, obj: &Object) -> Result<(), String> {
        self.inner.classify_object_footprint_ex(obj, false)
    }

    /// C++ `Pathfinder::addObjectToPathfindMap(obj)` (AIPathfind.cpp
    /// classifyObjectFootprint(obj, true)).
    pub fn add_object_to_pathfind_map(&mut self, obj: &Object) -> Result<(), String> {
        self.inner.classify_object_footprint_ex(obj, true)
    }

    pub(crate) fn refresh_completed_object_footprint(
        &mut self,
        obj: &Object,
    ) -> Result<(), String> {
        self.inner.refresh_completed_object_footprint(obj)
    }

    pub fn add_object_to_map(
        &mut self,
        object_id: ObjectID,
        positions: &[Coord3D],
        is_fence: bool,
    ) {
        // Wave 263: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let _ = is_fence;
        let scratch = resolve_object_positions(object_id);
        let use_positions = if scratch.is_empty() {
            positions
        } else {
            scratch.as_slice()
        };
        self.set_object_map_cells(use_positions, PathfindCellType::Obstacle);
    }

    pub fn remove_object_from_map(&mut self, object_id: ObjectID, positions: &[Coord3D]) {
        // Wave 263: empty dual-world → no factory object walks.
        if dual_world_registry_unavailable() {
            return;
        }

        let scratch = resolve_object_positions(object_id);
        let use_positions = if scratch.is_empty() {
            positions
        } else {
            scratch.as_slice()
        };
        self.set_object_map_cells(use_positions, PathfindCellType::Clear);
    }

    /// Remove pathfinding occupancy using positions already captured from the
    /// object. Destruction calls this while holding that object's write guard,
    /// so it must not resolve the ObjectID through OBJECT_REGISTRY again.
    pub(crate) fn remove_object_from_map_at_positions(&mut self, positions: &[Coord3D]) {
        // The driving caller already resolved its exact Object footprint.
        // C++ AIPathfind.h:889-897 needs no object-registry availability test.
        self.set_object_map_cells(positions, PathfindCellType::Clear);
    }

    /// Insert the footprint already borrowed from the driving Object, without
    /// rediscovering a possibly different same-ID owner or taking its lock.
    /// Matches the existing add entry point's cell/refresh operation; full
    /// C++ obstacle/rubble/fence classification remains a separate contract.
    pub(crate) fn add_object_to_map_at_positions(&mut self, positions: &[Coord3D]) {
        self.set_object_map_cells(positions, PathfindCellType::Obstacle);
    }

    fn set_object_map_cells(&mut self, positions: &[Coord3D], cell_type: PathfindCellType) {
        for pos in positions {
            self.inner.set_cell_type(pos, cell_type);
        }
        self.inner.refresh_pinched_for_positions(positions);
    }

    pub fn create_wall_from_object(&mut self, obj: &Object) {
        self.stamp_wall_cells(obj, true);
    }

    pub fn remove_wall_from_object(&mut self, obj: &Object) {
        self.stamp_wall_cells(obj, false);
    }

    fn stamp_wall_cells(&mut self, obj: &Object, insert: bool) {
        self.inner.mark_zones_dirty();
        let cell = generals_sim::pathfinding::PATHFIND_CELL_SIZE_F;
        let pos = *obj.get_position();
        let geom = obj.get_geometry_info();
        let kind = if insert {
            PathfindCellType::Obstacle
        } else {
            PathfindCellType::Clear
        };
        if geom.get_geometry_type() == game_engine::system::geometry::GeometryType::Box {
            let angle = obj.get_orientation();
            let half_x = geom.get_major_radius();
            let half_y = geom.get_minor_radius();
            let (s, c) = angle.sin_cos();
            let step = cell * 0.5;
            if step <= 0.0 {
                return;
            }
            let ydx = s * step;
            let ydy = -c * step;
            let xdx = c * step;
            let xdy = s * step;
            let num_x = (2.0 * half_x / step).ceil().max(0.0) as i32;
            let num_y = (2.0 * half_y / step).ceil().max(0.0) as i32;
            let mut tl_x = pos.x - half_x * c - half_y * s;
            let mut tl_y = pos.y + half_y * c - half_x * s;
            for _iy in 0..num_y {
                let mut x = tl_x;
                let mut y = tl_y;
                for _ix in 0..num_x {
                    self.inner
                        .set_cell_type(&Coord3D::new(x + 0.5, y + 0.5, 0.0), kind);
                    x += xdx;
                    y += xdy;
                }
                tl_x += ydx;
                tl_y += ydy;
            }
            self.inner.mark_zones_dirty();
            return;
        }

        let radius = geom.get_major_radius();
        let mut size = radius / cell;
        let center_x = pos.x / cell;
        let center_y = pos.y / cell;
        let top_x = (0.5 + (pos.x - radius) / cell).floor() as i32 - 1;
        let top_y = (0.5 + (pos.y - radius) / cell).floor() as i32 - 1;
        size += 0.4;
        let r2 = size * size;
        let bottom_x = top_x + (2.0 * size) as i32 + 2;
        let bottom_y = top_y + (2.0 * size) as i32 + 2;
        for j in top_y..bottom_y {
            for i in top_x..bottom_x {
                if i < 0 || j < 0 {
                    continue;
                }
                let delta_x = i as f32 + 0.5 - center_x;
                let delta_y = j as f32 + 0.5 - center_y;
                if delta_x * delta_x + delta_y * delta_y > r2 {
                    continue;
                }
                let world_x = (i as f32 + 0.5) * cell;
                let world_y = (j as f32 + 0.5) * cell;
                self.inner
                    .set_cell_type(&Coord3D::new(world_x, world_y, 0.0), kind);
            }
        }
        self.inner.mark_zones_dirty();
    }
}
