use game_engine::system::geometry::{GeometryInfo as Shape, GeometryType};
use gamelogic::ai::pathfind_complete::{PathfindingSystem, UNINITIALIZED_ZONE};
use gamelogic::common::{
    AsciiString, DefaultThingTemplate, GeometryInfo, KindOf, ObjectStatusMaskType, ThingTemplate,
};
use gamelogic::object::Object;
use gamelogic::system::engine_stores::{new_world_services, with_world_services};
use generals_sim::pathfinding::{GridCoord, PathfindCellType};
use glam::Vec3;
use std::sync::Arc;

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
fn spherical_structure_matches_the_original_cell_raster() -> Result<(), String> {
    with_world_services(&new_world_services(), || {
        let mut template = DefaultThingTemplate::new("RoundStructure".into());
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Immobile);
        let mut object = Object::new_raw(Arc::new(template), 42, ObjectStatusMaskType::NONE, None);
        let shape = Shape::new(GeometryType::Sphere, false, 10.0, 10.0, 10.0);
        object.set_geometry_info(GeometryInfo {
            shape,
            ..GeometryInfo::default()
        });
        object.set_position(&Vec3::new(55.0, 55.0, 0.0))?;
        let mut world = PathfindingSystem::new(10, 10);
        world.classify_object_footprint(&object)?;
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
        Ok(())
    })
}

#[cfg(feature = "internal")]
#[test]
fn body_observation_failure_is_returned_before_mutating_the_grid() -> Result<(), String> {
    with_world_services(&new_world_services(), || {
        let mut template = DefaultThingTemplate::new("PoisonedStructure".into());
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::Immobile);
        let mut object = Object::new_test_from_template(45, 100.0, Arc::new(template));
        object.set_geometry_info(GeometryInfo {
            shape: Shape::new(GeometryType::Box, false, 10.0, 10.0, 5.0),
            ..GeometryInfo::default()
        });
        object.set_position(&Vec3::new(55.0, 55.0, 0.0))?;
        let body = object.get_body_module().ok_or("missing fixture body")?;
        let injected = std::thread::spawn(move || {
            let Ok(_guard) = body.lock() else {
                return;
            };
            panic!("inject body lock failure");
        })
        .join();
        assert!(
            injected.is_err(),
            "the body mutex must be poisoned by this test"
        );
        let mut world = PathfindingSystem::new(10, 10);
        assert!(world.classify_object_footprint(&object).is_err());
        assert_eq!(
            world.get_cell_type(&Vec3::new(55.0, 55.0, 0.0)),
            Some(PathfindCellType::Clear)
        );
        Ok(())
    })
}

#[test]
fn uninitialized_zone_matches_the_original_value() {
    assert_eq!(UNINITIALIZED_ZONE, 0);
}

#[test]
fn an_authored_fence_blocks_ordinary_units_but_allows_crushers() -> Result<(), String> {
    use gamelogic::ai::pathfind_complete::{PathRequest, SURFACE_GROUND};
    with_world_services(&new_world_services(), || {
        let mut template = DefaultThingTemplate::new("Fence".into());
        template.add_kind_of(KindOf::Immobile);
        let mut object = Object::new_raw(
            Arc::new(FenceTemplate(template)),
            42,
            ObjectStatusMaskType::NONE,
            None,
        );
        object.set_geometry_info(GeometryInfo {
            shape: Shape::new(GeometryType::Box, false, 10.0, 5.0, 25.0),
            ..GeometryInfo::default()
        });
        object.set_position(&Vec3::new(45.0, 25.0, 0.0))?;
        let mut world = PathfindingSystem::new(9, 5);
        world.classify_object_footprint(&object)?;
        world.new_map_from_classified_cells();
        let mut request = PathRequest::new(
            GridCoord::new(0, 2).to_world(0.0),
            GridCoord::new(8, 2).to_world(0.0),
            SURFACE_GROUND,
        );
        assert!(world.find_path(request).is_none());
        request.is_crusher = true;
        assert!(world.find_path(request).is_some());
        Ok(())
    })
}
