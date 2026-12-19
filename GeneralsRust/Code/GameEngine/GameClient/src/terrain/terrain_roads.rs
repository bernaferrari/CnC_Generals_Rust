//! Terrain road/bridge definitions (wrapper over Common ini_road).

use game_engine::common::ini::ini_road as common_roads;

pub use common_roads::{
    BodyDamageType, BridgeTowerType, MAX_BRIDGE_BODY_FX, RGBColor, TerrainRoadCollection,
    TerrainRoadType,
};

/// Access the global terrain road collection (mirrors TheTerrainRoads).
pub fn terrain_roads() -> game_engine::common::owned_lock::ProjectedReadGuard<
    game_engine::common::ini_stores::WorldIniDefs,
    TerrainRoadCollection,
> {
    common_roads::get_terrain_roads()
}

/// Mutable access to the global terrain road collection.
pub fn terrain_roads_mut() -> game_engine::common::owned_lock::ProjectedWriteGuard<
    game_engine::common::ini_stores::WorldIniDefs,
    TerrainRoadCollection,
> {
    common_roads::get_terrain_roads_mut()
}
