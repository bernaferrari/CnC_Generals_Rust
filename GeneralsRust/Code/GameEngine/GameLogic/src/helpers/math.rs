// Terrain height, LOS, extent, and waypoint math helpers
//
// Split from `helpers.rs` for module-size parity.
// Observable behavior is unchanged.

/// Terrain logic bridge for gameplay queries (matching C++ TheTerrainLogic).
/// Nested queries must `try_read`: C++ `TheTerrainLogic` is a raw pointer
/// (`TerrainLogic.cpp:1230` loadMap / `addBridgeToLogic`). A blocking
/// `RwLock::read` deadlocks when `load_map_data` already holds the write lock
/// and `classify_bridge_cells` asks for layer height.
pub struct TheTerrainLogic;

impl TheTerrainLogic {
    pub fn get() -> Option<&'static Self> {
        static TERRAIN: TheTerrainLogic = TheTerrainLogic;
        Some(&TERRAIN)
    }

    pub(crate) fn get_layer_height_in(
        terrain: &crate::terrain::TerrainLogic,
        x: Real,
        y: Real,
        layer: PathfindLayerEnum,
    ) -> Real {
        let terrain_layer = match layer {
            PathfindLayerEnum::Air => crate::path::PathfindLayerEnum::Top,
            PathfindLayerEnum::Tunnel | PathfindLayerEnum::Water | PathfindLayerEnum::Last => {
                crate::path::PathfindLayerEnum::Ground
            }
            other => crate::path::PathfindLayerEnum::from_u32(other as u32),
        };
        terrain.get_layer_height(x, y, terrain_layer, None, true)
    }

    /// Get ground height with optional normal output (mirrors TerrainLogic::getGroundHeight).
    pub fn get_ground_height(&self, x: Real, y: Real, mut normal: Option<&mut Coord3D>) -> Real {
        let terrain = crate::terrain::get_terrain_logic();
        let Ok(guard) = terrain.try_read() else {
            if let Some(n) = normal.as_deref_mut() {
                *n = Coord3D::new(0.0, 0.0, 1.0);
            }
            return 0.0;
        };
        guard.get_ground_height(x, y, normal)
    }
}
