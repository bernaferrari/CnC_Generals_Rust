//! Pathfinder goal-cell reservation, updates, and cell-radius math for `UnitAiState`.

use super::super::ai_core::UnitAiState;
use super::super::identity::Unit;
use super::super::registry::get_unit_arc;
use crate::ai::pathfind_complete::PathfindingSystem;
use crate::ai::{Pathfinder, the_ai};
use crate::common::{
    Coord3D, DisabledType, ICoord2D, INVALID_ID, KindOf, ObjectID, PathfindLayerEnum, Real,
};
use crate::modules::ai_world::AiWorld;
use crate::path::PATHFIND_CELL_SIZE_F;
use generals_sim::pathfinding::PathfindLayerEnum as ClassicPathLayer;

impl UnitAiState {
    pub(in crate::object::unit) fn update_goal_position(
        &mut self,
        goal: &Coord3D,
        layer: PathfindLayerEnum,
    ) -> Result<(), String> {
        self.update_goal_position_impl(goal, layer, None, None, None)
    }

    pub(super) fn update_goal_position_with_pathfinder(
        &mut self,
        goal: &Coord3D,
        layer: PathfindLayerEnum,
        pathfinder: &mut PathfindingSystem,
    ) -> Result<(), String> {
        self.update_goal_position_impl(goal, layer, Some(pathfinder), None, None)
    }

    pub(in crate::object::unit) fn update_ground_goal_position_with_observed_height(
        &mut self,
        goal: &Coord3D,
        height: Real,
        pathfinder: &mut PathfindingSystem,
    ) -> Result<(), String> {
        self.update_goal_position_impl(
            goal,
            PathfindLayerEnum::Ground,
            Some(pathfinder),
            None,
            Some(height),
        )
    }

    pub(in crate::object::unit) fn update_goal_position_with_world(
        &mut self,
        goal: &Coord3D,
        layer: PathfindLayerEnum,
        world: &mut dyn AiWorld,
    ) -> Result<(), String> {
        self.update_goal_position_impl(goal, layer, None, Some(world), None)
    }

    fn update_goal_position_impl(
        &mut self,
        goal: &Coord3D,
        layer: PathfindLayerEnum,
        mut driving_pathfinder: Option<&mut PathfindingSystem>,
        mut world: Option<&mut dyn AiWorld>,
        ground_height: Option<Real>,
    ) -> Result<(), String> {
        let owner_arc = self
            .native_owner()
            .ok_or_else(|| "unit owner no longer available".to_string())?;
        let is_ground_movement = if ground_height.is_some() {
            true
        } else if let Some(world) = world.as_deref() {
            let owner = owner_arc.read().map_err(|_| "unit owner lock poisoned")?;
            self.is_doing_ground_movement_for_owner_with_world(&owner, Some(world))?
        } else {
            self.is_doing_ground_movement()
        };
        let mut owner = owner_arc
            .write()
            .map_err(|_| "unit owner lock poisoned".to_string())?;
        let owner_id = owner.get_id();
        let mut adjusted = *goal;
        let terrain_layer = match layer {
            PathfindLayerEnum::Invalid => crate::path::PathfindLayerEnum::Invalid,
            PathfindLayerEnum::Ground => crate::path::PathfindLayerEnum::Ground,
            PathfindLayerEnum::Wall => crate::path::PathfindLayerEnum::Wall,
            PathfindLayerEnum::Tunnel
            | PathfindLayerEnum::Water
            | PathfindLayerEnum::Air
            | PathfindLayerEnum::Last => crate::path::PathfindLayerEnum::Ground,
            other => crate::path::PathfindLayerEnum::from_u32(other as u32),
        };
        let mut interacts_with_bridge_end = false;
        if let Some(height) = ground_height {
            adjusted.z = height;
            owner.set_destination_layer(PathfindLayerEnum::Ground);
        } else if let Some(world) = world.as_deref() {
            adjusted.z = world.goal_layer_height(adjusted.x, adjusted.y, layer);
            if layer != PathfindLayerEnum::Ground {
                interacts_with_bridge_end = world.bridge_layer_interaction(&owner, layer)?;
            }
            owner.set_destination_layer(layer);
        } else if let Ok(terrain) = crate::terrain::get_terrain_logic().read() {
            if layer == PathfindLayerEnum::Wall {
                adjusted.z = the_ai()
                    .read()
                    .ok()
                    .map(|ai| ai.get_ai_data().wall_height)
                    .unwrap_or(adjusted.z);
            } else {
                adjusted.z =
                    terrain.get_layer_height(adjusted.x, adjusted.y, terrain_layer, None, true);
            }
            if layer != PathfindLayerEnum::Ground {
                interacts_with_bridge_end =
                    terrain.object_interacts_with_bridge_layer(&owner, terrain_layer, true);
            }
            owner.set_destination_layer(layer);
        }
        if let Some(path) = self.data.current_path_snapshot.as_mut() {
            path.update_last_node(&adjusted);
        }
        if let Some(active_path) = self
            .data
            .locomotor_set
            .get_active_mut()
            .and_then(|loco| loco.active_path.as_mut())
        {
            active_path.set_last_waypoint(adjusted);
        }
        let is_immobile = owner.is_kind_of(KindOf::Immobile);
        let is_unmanned_heli = owner.is_kind_of(KindOf::ProducedAtHelipad)
            && owner.is_disabled_by_type(DisabledType::DisabledUnmanned);
        let (radius_cells, center_in_cell) = Self::compute_pathfind_radius_and_center_from_radius(
            owner.get_geometry_info().get_bounding_circle_radius(),
        );
        drop(owner);
        if is_immobile {
            return Ok(());
        }
        let path_layer = ClassicPathLayer::from_u32(layer as u32);
        let new_cell = Self::compute_goal_cell(&adjusted, center_in_cell);
        let is_aircraft = !is_ground_movement && !is_unmanned_heli;
        if let Some(world) = world.as_deref_mut() {
            let pf = world
                .pathfinder()
                .ok_or("supplied goal pathfinder missing")?;
            if is_aircraft {
                self.update_aircraft_goal_cells(
                    pf,
                    owner_id,
                    new_cell,
                    radius_cells,
                    center_in_cell,
                );
            } else {
                self.update_ground_goal_cells(
                    pf,
                    owner_id,
                    new_cell,
                    path_layer,
                    radius_cells,
                    center_in_cell,
                    interacts_with_bridge_end,
                );
            }
        } else if let Some(pf) = driving_pathfinder.as_deref_mut() {
            if is_aircraft {
                self.update_aircraft_goal_cells_with_system(
                    pf,
                    owner_id,
                    new_cell,
                    radius_cells,
                    center_in_cell,
                );
            } else {
                self.update_ground_goal_cells_with_system(
                    pf,
                    owner_id,
                    new_cell,
                    path_layer,
                    radius_cells,
                    center_in_cell,
                    interacts_with_bridge_end,
                );
            }
        } else if let Ok(ai) = the_ai().read()
            && let Some(pathfinder) = ai.pathfinder()
            && let Ok(mut pf) = pathfinder.write()
        {
            if is_aircraft {
                self.update_aircraft_goal_cells(
                    &mut pf,
                    owner_id,
                    new_cell,
                    radius_cells,
                    center_in_cell,
                );
            } else {
                self.update_ground_goal_cells(
                    &mut pf,
                    owner_id,
                    new_cell,
                    path_layer,
                    radius_cells,
                    center_in_cell,
                    interacts_with_bridge_end,
                );
            }
        }
        Ok(())
    }

    pub(in crate::object::unit) fn remove_stored_pathfinder_goal(&mut self) {
        let (owner_id, radius, center_in_cell) = match self.owner.as_ref() {
            Some(owner) => {
                let Some(owner) = owner.upgrade() else {
                    return;
                };
                let Ok(owner) = owner.read() else {
                    return;
                };
                let radius = owner.get_geometry_info().get_bounding_circle_radius();
                let (radius, center_in_cell) =
                    Self::compute_pathfind_radius_and_center_from_radius(radius);
                (owner.get_id(), radius, center_in_cell)
            }
            None => {
                let Some(unit) = get_unit_arc(self.unit_id) else {
                    return;
                };
                let Ok(guard) = unit.read() else {
                    return;
                };
                let Some(base) = guard.get_base_object() else {
                    return;
                };
                let owner_id = base
                    .read()
                    .ok()
                    .map(|obj| obj.get_id())
                    .unwrap_or(INVALID_ID);
                let (radius, center_in_cell) = Self::compute_pathfind_radius_and_center(&guard);
                (owner_id, radius, center_in_cell)
            }
        };
        let ai_store = the_ai();
        let Ok(ai_lock) = ai_store.read() else {
            return;
        };
        let Some(pathfinder) = ai_lock.pathfinder() else {
            return;
        };
        let Ok(mut pf_guard) = pathfinder.write() else {
            return;
        };
        self.remove_goal_cells(&mut pf_guard, owner_id, radius, center_in_cell);
    }

    pub(in crate::object::unit) fn remove_goal_cells(
        &mut self,
        pathfinder: &mut Pathfinder,
        unit_id: ObjectID,
        radius: i32,
        center_in_cell: bool,
    ) {
        self.data
            .remove_goal_cells(pathfinder, unit_id, radius, center_in_cell)
    }

    fn goal_cells_unchanged(&self, new_cell: ICoord2D, layer: ClassicPathLayer) -> bool {
        self.data.pathfind_goal_layer == layer
            && self.data.pathfind_goal_cell.x == new_cell.x
            && self.data.pathfind_goal_cell.y == new_cell.y
    }

    fn commit_ground_goal(
        &mut self,
        new_cell: ICoord2D,
        layer: ClassicPathLayer,
        interacts_with_bridge_end: bool,
    ) -> (bool, bool) {
        self.data.pathfind_goal_cell = new_cell;
        self.data.pathfind_goal_layer = layer;
        let do_layer = layer != ClassicPathLayer::Ground;
        let do_ground = !do_layer || interacts_with_bridge_end;
        (do_ground, do_layer)
    }

    pub(in crate::object::unit) fn update_aircraft_goal_cells(
        &mut self,
        pathfinder: &mut Pathfinder,
        unit_id: ObjectID,
        new_cell: ICoord2D,
        radius: i32,
        center_in_cell: bool,
    ) {
        self.remove_goal_cells(pathfinder, unit_id, radius, center_in_cell);
        if !self.data.is_aircraft_that_adjusts_destination() {
            return;
        }
        self.data.pathfind_goal_cell = new_cell;
        self.data.pathfind_goal_layer = ClassicPathLayer::Ground;
        pathfinder.set_aircraft_goal_cells(unit_id, new_cell, radius, center_in_cell);
    }

    fn update_aircraft_goal_cells_with_system(
        &mut self,
        pathfinder: &mut PathfindingSystem,
        unit_id: ObjectID,
        new_cell: ICoord2D,
        radius: i32,
        center_in_cell: bool,
    ) {
        self.data
            .remove_goal_cells_with_system(pathfinder, unit_id, radius, center_in_cell);
        if !self.data.is_aircraft_that_adjusts_destination() {
            return;
        }
        self.data.pathfind_goal_cell = new_cell;
        self.data.pathfind_goal_layer = ClassicPathLayer::Ground;
        pathfinder.set_aircraft_goal_cells(unit_id, new_cell, radius, center_in_cell);
    }

    fn update_ground_goal_cells_with_system(
        &mut self,
        pathfinder: &mut PathfindingSystem,
        unit_id: ObjectID,
        new_cell: ICoord2D,
        layer: ClassicPathLayer,
        radius: i32,
        center_in_cell: bool,
        interacts_with_bridge_end: bool,
    ) {
        if self.goal_cells_unchanged(new_cell, layer) {
            return;
        }
        self.data
            .remove_goal_cells_with_system(pathfinder, unit_id, radius, center_in_cell);
        let (do_ground, do_layer) =
            self.commit_ground_goal(new_cell, layer, interacts_with_bridge_end);
        pathfinder.set_goal_cells(
            unit_id,
            new_cell,
            radius,
            center_in_cell,
            layer,
            do_ground,
            do_layer,
        );
    }

    pub(in crate::object::unit) fn update_ground_goal_cells(
        &mut self,
        pathfinder: &mut Pathfinder,
        unit_id: ObjectID,
        new_cell: ICoord2D,
        layer: ClassicPathLayer,
        radius: i32,
        center_in_cell: bool,
        interacts_with_bridge_end: bool,
    ) {
        if self.goal_cells_unchanged(new_cell, layer) {
            return;
        }
        self.remove_goal_cells(pathfinder, unit_id, radius, center_in_cell);
        let (do_ground, do_layer) =
            self.commit_ground_goal(new_cell, layer, interacts_with_bridge_end);
        pathfinder.set_goal_cells(
            unit_id,
            new_cell,
            radius,
            center_in_cell,
            layer,
            do_ground,
            do_layer,
        );
    }

    pub(in crate::object::unit) fn compute_pathfind_radius_and_center(unit: &Unit) -> (i32, bool) {
        let radius = unit
            .base_arc()
            .read()
            .ok()
            .map(|obj| obj.get_geometry_info().get_bounding_circle_radius())
            .unwrap_or(PATHFIND_CELL_SIZE_F * 0.5);
        Self::compute_pathfind_radius_and_center_from_radius(radius)
    }

    pub(super) fn compute_pathfind_radius_and_center_from_radius(radius: Real) -> (i32, bool) {
        let mut diameter = 2.0 * radius;
        if diameter > PATHFIND_CELL_SIZE_F && diameter < 2.0 * PATHFIND_CELL_SIZE_F {
            diameter = 2.0 * PATHFIND_CELL_SIZE_F;
        }

        let mut radius = (diameter / PATHFIND_CELL_SIZE_F + 0.3).floor() as i32;
        let mut center_in_cell = false;

        if radius == 0 {
            radius = 1;
        }
        if (radius & 1) != 0 {
            center_in_cell = true;
        }
        radius /= 2;
        if radius > 2 {
            radius = 2;
            center_in_cell = true;
        }

        (radius, center_in_cell)
    }

    pub(in crate::object::unit) fn compute_goal_cell(
        pos: &Coord3D,
        center_in_cell: bool,
    ) -> ICoord2D {
        if center_in_cell {
            ICoord2D::new(
                (pos.x / PATHFIND_CELL_SIZE_F).floor() as i32,
                (pos.y / PATHFIND_CELL_SIZE_F).floor() as i32,
            )
        } else {
            ICoord2D::new(
                (0.5 + pos.x / PATHFIND_CELL_SIZE_F).floor() as i32,
                (0.5 + pos.y / PATHFIND_CELL_SIZE_F).floor() as i32,
            )
        }
    }
}
