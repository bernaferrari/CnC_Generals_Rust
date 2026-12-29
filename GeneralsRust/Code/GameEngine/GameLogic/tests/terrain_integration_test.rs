//! Terrain Integration Test
//! Verifies TerrainQuery implementation and PhysicsEngine integration

use gamelogic::common::Coord3D;
use gamelogic::physics::{PhysicsState, PhysicsType, TerrainQuery};
use gamelogic::terrain::{TerrainLogic, TerrainQueryWrapper};

#[test]
fn test_terrain_query_trait_implementation() {
    // Test that TerrainLogic implements TerrainQuery
    let terrain = TerrainLogic::new();
    let query: &dyn TerrainQuery = &terrain;

    // Should return 0.0 for no terrain loaded
    let height = query.get_ground_height(50.0, 50.0);
    assert_eq!(height, 0.0, "Empty terrain should return 0 height");

    let slope = query.get_terrain_slope(50.0, 50.0);
    assert_eq!(slope, 0.0, "Empty terrain should return 0 slope");

    let depth = query.get_water_depth(50.0, 50.0);
    assert_eq!(depth, 0.0, "Empty terrain should return 0 water depth");
}

#[test]
fn test_terrain_query_wrapper() {
    let wrapper = TerrainQueryWrapper::new(std::sync::Arc::new(std::sync::RwLock::new(
        TerrainLogic::new(),
    )));

    // Test via trait interface
    let query: &dyn TerrainQuery = &wrapper;
    let height = query.get_ground_height(100.0, 100.0);
    assert!(height >= 0.0, "Height should be non-negative");
}

#[test]
fn test_terrain_logic_access_uses_the_current_world() {
    use gamelogic::system::engine_stores::{new_world_services, with_world_services};
    let world = new_world_services();
    let terrain = with_world_services(&world, gamelogic::terrain::get_terrain_logic);
    assert!(std::sync::Arc::ptr_eq(&terrain, world.terrain()));
    assert_eq!(terrain.read().unwrap().get_ground_height(0.0, 0.0, None), 0.0);
}

#[test]
fn test_terrain_slope_calculation() {
    use gamelogic::terrain::TerrainLogic;

    let terrain = TerrainLogic::new();
    let query: &dyn TerrainQuery = &terrain;

    // On flat terrain, slope should be 0
    let slope = query.get_terrain_slope(50.0, 50.0);
    assert_eq!(slope, 0.0, "Flat terrain should have 0 slope");
}

#[test]
fn test_terrain_bridge_detection() {
    use gamelogic::terrain::TerrainLogic;

    let terrain = TerrainLogic::new();
    let query: &dyn TerrainQuery = &terrain;

    // No bridge loaded, should return false
    let pos = Coord3D::new(100.0, 100.0, 5.0);
    let (on_bridge, height) = query.is_on_bridge(&pos);
    assert!(!on_bridge, "Empty terrain should have no bridges");
    assert_eq!(height, 0.0, "Bridge height should be 0 when no bridge");
}

#[test]
fn test_terrain_cliff_detection() {
    use gamelogic::terrain::TerrainLogic;

    let terrain = TerrainLogic::new();
    let query: &dyn TerrainQuery = &terrain;

    // Flat terrain should not be a cliff
    let pos = Coord3D::new(50.0, 50.0, 0.0);
    let is_cliff = query.is_cliff(&pos);
    assert!(!is_cliff, "Flat terrain should not be detected as cliff");
}

#[test]
fn test_terrain_surface_type() {
    use gamelogic::physics::SurfaceType;
    use gamelogic::terrain::TerrainLogic;

    let terrain = TerrainLogic::new();
    let query: &dyn TerrainQuery = &terrain;

    // Default surface should be Ground
    let surface = query.get_surface_type(50.0, 50.0);
    assert_eq!(
        surface,
        SurfaceType::Ground,
        "Default surface should be Ground"
    );
}

