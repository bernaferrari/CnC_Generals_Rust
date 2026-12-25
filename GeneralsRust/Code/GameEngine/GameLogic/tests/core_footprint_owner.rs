use game_engine::system::geometry::{GeometryInfo as Shape, GeometryType};
use generals_sim::pathfinding::{GridCoord, PathfindCellType};
use gamelogic::ai::pathfind_complete::{PathfindingSystem, SURFACE_GROUND, UNINITIALIZED_ZONE};
use gamelogic::common::{
    AsciiString, DefaultThingTemplate, GeometryInfo, KindOf, ObjectStatusMaskType, ThingTemplate,
};
use gamelogic::object::Object;
use gamelogic::system::engine_stores::{new_world_services, with_world_services};
use glam::Vec3;
use std::sync::Arc;

/// Publish a throwaway world for one raw-object harness operation.
///
/// The footprint math under test is world-local, but the production `Object`
/// plumbing the harness drives (`set_geometry_info`, `set_position`) resolves
/// the C++ legacy singletons through the scoped published world:
/// `ThePartitionManager` centre index and `TheGameLogic` frame lock the
/// world's GameLogic mutex, while terrain height, trigger-area tracking, and
/// the compatibility collision pose read the world's services. There is no
/// process-wide fallback bag, so an unscoped harness panics. Publishing an
/// empty world matches the C++ global singletons these paths observe; the
/// detached objects are never admitted to the world's object registry.
fn with_published_world(f: impl FnOnce()) {
    with_world_services(&new_world_services(), f);
}

#[derive(Debug)]
struct FenceTemplate(DefaultThingTemplate);

impl ThingTemplate for FenceTemplate {
    fn get_name(&self) -> &AsciiString {
        self.0.get_name()
    }
    fn get_template_geometry_info(&self) -> GeometryInfo {
        self.0.get_template_geometry_info()
    }
    fn calc_vision_range(&self) -> f32 {
        self.0.calc_vision_range()
    }
    fn calc_shroud_clearing_range(&self) -> f32 {
        self.0.calc_shroud_clearing_range()
    }
    fn is_kind_of(&self, kind: KindOf) -> bool {
        self.0.is_kind_of(kind)
    }
    fn get_fence_width(&self) -> f32 {
        40.0
    }
    fn get_fence_x_offset(&self) -> f32 {
        20.0
    }
}

#[test]
fn spherical_structure_matches_the_original_cell_raster() {
    with_published_world(|| {
        let mut template = DefaultThingTemplate::new("RoundStructure".into());
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Immobile);
        let mut object = Object::new_raw(Arc::new(template), 42, ObjectStatusMaskType::NONE, None);
        let shape = Shape::new(GeometryType::Sphere, false, 10.0, 10.0, 10.0);
        object.set_geometry_info(GeometryInfo {
            shape,
            ..GeometryInfo::default()
        });
        object.set_position(&Vec3::new(55.0, 55.0, 0.0)).unwrap();
        let mut world = PathfindingSystem::new(10, 10);
        world.classify_object_footprint(&object).unwrap();
        let expected = [(4, 5), (5, 4), (5, 5), (5, 6), (6, 5)];
        for x in 0..10 {
            for y in 0..10 {
                let pos = GridCoord::new(x, y).to_world(0.0);
                let cell_type = if expected.contains(&(x, y)) {
                    PathfindCellType::Obstacle
                } else {
                    PathfindCellType::Clear
                };
                assert_eq!(world.get_cell_type(&pos), Some(cell_type), "cell {x},{y}");
            }
        }
    });
}

#[cfg(feature = "internal")]
#[test]
fn body_observation_failure_is_returned_before_mutating_the_grid() {
    with_published_world(|| {
        let mut template = DefaultThingTemplate::new("PoisonedStructure".into());
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Immobile);
        let mut object = Object::new_test_from_template(45, 100.0, Arc::new(template));
        object.set_geometry_info(GeometryInfo {
            shape: Shape::new(GeometryType::Box, false, 10.0, 10.0, 5.0),
            ..GeometryInfo::default()
        });
        object.set_position(&Vec3::new(55.0, 55.0, 0.0)).unwrap();
        let body = object.get_body_module().unwrap();
        let _ = std::thread::spawn(move || {
            let _guard = body.lock().unwrap();
            panic!("inject body lock failure");
        })
        .join();
        let mut world = PathfindingSystem::new(10, 10);
        assert!(world.classify_object_footprint(&object).is_err());
        assert_eq!(
            world.get_cell_type(&Vec3::new(55.0, 55.0, 0.0)),
            Some(PathfindCellType::Clear)
        );
    });
}

#[test]
fn uninitialized_zone_matches_the_original_value() {
    assert_eq!(UNINITIALIZED_ZONE, 0);
}

