use game_engine::system::geometry::{GeometryInfo as Shape, GeometryType};
use gamelogic::ai::pathfind_complete::{PathfindingSystem, SURFACE_GROUND};
use gamelogic::common::{DefaultThingTemplate, GeometryInfo, KindOf, ObjectStatusMaskType};
use gamelogic::object::Object;
use gamelogic::system::engine_stores::{new_world_services, with_world_services};
use generals_sim::pathfinding::{GridCoord, PathfindCellType};
use glam::Vec3;
use std::sync::Arc;

fn structure(id: u32, x: f32) -> Object {
    let mut template = DefaultThingTemplate::new("Obstacle".into());
    template.add_kind_of(KindOf::Structure);
    template.add_kind_of(KindOf::Immobile);
    let mut object = Object::new_raw(Arc::new(template), id, ObjectStatusMaskType::NONE, None);
    // The Object plumbing below resolves C++ legacy singletons through the
    // scoped published world (no process-wide fallback bag); the footprint
    // math the tests drive afterwards is fully world-local.
    with_world_services(&new_world_services(), || {
        object.set_geometry_info(GeometryInfo {
            shape: Shape::new(GeometryType::Box, false, 10.0, 10.0, 5.0),
            ..GeometryInfo::default()
        });
        object.set_position(&Vec3::new(x, 55.0, 0.0)).unwrap();
    });
    object
}

#[test]
fn path_search_ignores_only_the_receiving_grids_obstacle_owner() {
    with_world_services(&new_world_services(), || {
        use gamelogic::ai::pathfind_complete::PathRequest;
        let first = structure(41, 55.0);
        let second = structure(42, 55.0);
        let mut world = PathfindingSystem::new(12, 10);
        let mut peer = PathfindingSystem::new(12, 10);
        world.new_map();
        peer.new_map();
        world.classify_object_footprint(&first).unwrap();
        peer.classify_object_footprint(&second).unwrap();
        world.new_map_from_classified_cells();
        peer.new_map_from_classified_cells();
        let mut request = PathRequest::new(
            GridCoord::new(1, 5).to_world(0.0),
            GridCoord::new(5, 5).to_world(0.0),
            SURFACE_GROUND,
        );
        request.ignore_obstacle_id = Some(41);
        assert!(
            world.find_path(request).is_some(),
            "the world must use its own stored obstacle identity"
        );
        assert!(
            peer.find_path(request).is_none(),
            "a different obstacle owner cannot be ignored"
        );
        assert!(
            world.find_path(request).is_some(),
            "the peer query must not affect the first world"
        );
    });
}

#[test]
fn a_replaced_footprint_cannot_ignore_or_erase_its_successor() {
    with_world_services(&new_world_services(), || {
        let mut grid = PathfindingSystem::new(16, 10);
        let pos = GridCoord::new(5, 5).to_world(0.0);
        grid.set_cell_type(&pos, PathfindCellType::Water);
        grid.classify_object_footprint(&structure(41, 55.0))
            .unwrap();
        grid.classify_object_footprint(&structure(42, 55.0))
            .unwrap();
        assert!(!grid.valid_movement_position(SURFACE_GROUND, false, &pos, Some(41)));
        grid.classify_object_footprint(&structure(41, 115.0))
            .unwrap();
        assert_eq!(grid.get_cell_obstacle_id(GridCoord::new(5, 5)), Some(42));
        grid.classify_object_footprint(&structure(42, 145.0))
            .unwrap();
        assert_eq!(grid.get_cell_type(&pos), Some(PathfindCellType::Water));
        grid.new_map();
        assert!(grid.get_cell_obstacle_id(GridCoord::new(11, 5)).is_none());
    });
}
