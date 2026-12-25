//! # Terrain Module
//!
//! Comprehensive terrain rendering and management system for Command & Conquer
//! Generals Zero Hour, including heightmaps, texturing, roads, and water.
//!
//! ## Features
//!
//! - High-resolution heightmap-based terrain
//! - Multi-layer texture blending with detail textures
//! - Road and path rendering system
//! - Water body rendering with reflection/refraction
//! - Terrain deformation for explosions and construction
//! - LOD system for performance optimization
//! - Collision detection and pathfinding integration
//!
//! ## Architecture
//!
//! The terrain system consists of several main components:
//! - [`TerrainManager`] - Central coordinator for all terrain operations
//! - [`TerrainChunk`] - Individual terrain tiles for efficient rendering
//! - [`TerrainTextures`] - Multi-layer texture management
//! - [`RoadSystem`] - Road and path rendering
//! - [`WaterSystem`] - Water body management
//!
//! ## Example Usage
//!
//! ```rust,no_run
//! use game_client_rust::terrain::{TerrainManager, TerrainConfig};
//!
//! let mut terrain = TerrainManager::new();
//! terrain.init().unwrap();
//!
//! // Load heightmap and texture layers
//! terrain.load_heightmap("Data/Maps/Example/ExampleHeight.raw").unwrap();
//! terrain
//!     .load_texture_layers(&[
//!         "Data/Terrain/Grass.dds",
//!         "Data/Terrain/Cliff.dds",
//!         "Data/Terrain/Snow.dds",
//!         "Data/Terrain/Sand.dds",
//!     ])
//!     .unwrap();
//!
//! // Feed the camera each frame before drawing
//! terrain.update(delta_time);
//! terrain.render(view_matrix, projection_matrix);
//! ```

pub mod chunk;
pub mod collision;
pub mod height_map;
pub mod roads;
pub mod scorch_mesh;
pub mod terrain_background;
pub mod terrain_roads;
pub mod terrain_tracks;
pub mod terrain_visual;
pub use terrain_visual::grove;
pub mod terrain_visual_archive;
pub mod textures;
pub mod tree_buffer;
pub mod vertex;
pub mod w3d_overlay_mesh;
pub mod water;
pub mod water_buoyancy;
pub mod water_tracks;

use glam::{Mat4, Vec3};
use std::collections::HashMap;
use thiserror::Error;

use crate::display::image::GameImageError;
use crate::system::SubsystemInterface;
use game_engine::common::ini::ini_terrain::TerrainError as IniTerrainError;

// Re-export main types for convenience
pub use chunk::{ChunkId, TerrainChunk};
pub use height_map::{HeightMap, HeightMapUvData, ShoreLineTile, TCliffInfo};
pub use roads::{Road, RoadSystem, RoadType};
pub use scorch_mesh::{MAX_SCORCH_INDEX, MAX_SCORCH_MARKS, MAX_SCORCH_VERTEX, SCORCH_FLOAT_AMOUNT, SCORCH_MARKS_IN_TEXTURE, SCORCH_PER_ROW, ScorchGpuMesh, ScorchHeightSource, ScorchMark, ScorchVertex, TerrainScorchBuffer, add_terrain_scorch, resolve_scorch_type, terrain_scorch_marks};
pub use terrain_background::{
    IRegion2D, TEX_1X, TEX_2X, TEX_4X, TerrainBackgroundCullStatus, TerrainBackgroundHeightMap,
    W3DTerrainBackground,
};
pub use terrain_tracks::{
    BRIDGE_OFFSET_FACTOR, TerrainTrackHeightProvider, TerrainTrackLayer, TerrainTracksConfig,
    TerrainTracksRenderObjClassSystem, compute_track_spacing,
};
pub use terrain_visual::{
    TerrainSmudge, TerrainWaterArea, ensure_radar_terrain_paint_source_registered,
    leftover_radar_bridge_at, leftover_radar_terrain_color_at, notify_terrain_unit_moved,
    rebuild_shoreline, rebuild_tank_tracks,
};
pub use textures::{BlendMode, TerrainTextures};
pub use tree_buffer::{
    ANGULAR_LIMIT, BreezeInfo, CONSTRUCTION_TREE_COLLISION_RADIUS, DELETED_TREE_TYPE,
    END_OF_PARTITION, MAX_TEX_WIDTH, MAX_TILES, MAX_TREE_INDEX, MAX_TREE_VERTEX, MAX_TREES,
    MAX_TYPES, PARTITION_WIDTH_HEIGHT, TILE_BYTES_PER_PIXEL, TILE_PIXEL_EXTENT,
    TREE_MAX_GLOBAL_LIGHTS, TREE_RADIUS_APPROX, TREE_TILE_DATA_LEN, TreeCollisionUnit,
    TreeConstructionGeometry, TreeCpuDrawCursor, TreeCpuDrawReceipt, TreeFxEvent, TreeFxKind,
    TreeGeometryType, TreeGpuVertex, TreeModuleData, TreeMoveCursor, TreeObjectLight, TreeRandom,
    TreeRegion2D, TreeSaveRecord, TreeShroudStatus, TreeSphere, TreeTgaHeader, TreeTileImageSpec,
    TreeTypeMesh, TreeVertexXyznduv1, W3D_TOPPLE_OPTIONS_NO_BOUNCE, W3D_TOPPLE_OPTIONS_NO_FX,
    W3D_TOPPLE_OPTIONS_NONE, W3DToppleState, W3DTreeBuffer, TreeStand, blit_tree_tile_into_atlas,
    count_tree_tiles, do_lighting, do_tree_atlas_mip, fill_tree_gpu_upload_vertices,
    generate_box_mip_chain, square_width_from_tile_count, tree_atlas_pixel_size,
};
pub use vertex::TerrainVertex;
pub use w3d_overlay_mesh::{BRIDGE_FLOAT_AMT, BridgeMeshQuad, BridgeOverlayBuffers, BridgeOverlayVertex, MAX_BRIDGE_INDEX, MAX_BRIDGE_VERTEX, MAX_SEG_INDEX, MAX_SEG_VERTEX, MIN_ROAD_SEGMENT, NUM_BUMP_FRAMES, OverlayGpuVertex, PATCH_SIZE, PATCH_UV_SCALE, PATCH_WIDTH, ROAD_FLOAT_AMOUNT, RoadSegVertex, SeaPatchVertex, WaterGpuVertex, bake_bridge_span, bake_water_patch_world, bake_water_tiles_world, default_sectional_bridge_model, fill_bridge_gpu_upload_vertices, fill_road_gpu_upload_vertices, fill_water_gpu_upload_vertices, generate_water_index_buffer, generate_water_vertex_buffer, triangle_list_from_strip, unpack_bgra_rgb, unpack_bgra_rgba, water_strip_index_count};
pub use water::{WaterBody, WaterSettings, WaterSystem};
pub use water_tracks::{
    DEFAULT_WATER_TRACK_MODULES, WATER_TRACK_WAVE_INFO, WaterTrackHeightProvider,
    WaterTrackSaveRecord, WaterTrackType, WaterTrackVertex, WaterTracksFlush, WaterTracksObj,
    WaterTracksRenderSystem,
};

/// Result type for terrain operations
pub type TerrainResult<T> = Result<T, TerrainError>;

/// Terrain system errors
#[derive(Error, Debug)]
pub enum TerrainError {
    #[error("Terrain initialization failed: {0}")]
    InitializationError(String),

    #[error("Heightmap loading error: {0}")]
    HeightmapError(String),

    #[error("Texture loading error: {0}")]
    TextureError(#[from] GameImageError),

    #[error("Mesh generation error: {0}")]
    MeshError(String),

    #[error("GPU resource error: {0}")]
    GPUError(String),

    #[error("Invalid terrain coordinates: ({x}, {y})")]
    InvalidCoordinates { x: f32, y: f32 },

    #[error("Terrain chunk not found: {0}")]
    ChunkNotFound(ChunkId),

    #[error("Road system error: {0}")]
    RoadError(String),

    #[error("Water system error: {0}")]
    WaterError(String),

    #[error("Invalid terrain data: {0}")]
    InvalidData(String),
}

impl From<IniTerrainError> for TerrainError {
    fn from(value: IniTerrainError) -> Self {
        TerrainError::InvalidData(value.to_string())
    }
}

/// Terrain configuration settings
#[derive(Debug, Clone)]
pub struct TerrainConfig {
    /// Terrain world dimensions
    pub world_size: (f32, f32),

    /// Heightmap resolution
    pub heightmap_resolution: (u32, u32),

    /// Maximum terrain height
    pub max_height: f32,

    /// Height scale factor
    pub height_scale: f32,

    /// Chunk size for LOD and culling
    pub chunk_size: u32,

    /// Number of texture layers
    pub max_texture_layers: usize,

    /// Enable/disable terrain features
    pub roads_enabled: bool,
    pub water_enabled: bool,
    pub deformation_enabled: bool,

    /// LOD settings
    pub lod_near_distance: f32,
    pub lod_medium_distance: f32,
    pub lod_far_distance: f32,

    /// Performance settings
    pub max_chunks_per_frame: usize,
    pub enable_frustum_culling: bool,
}

impl Default for TerrainConfig {
    fn default() -> Self {
        Self {
            world_size: (1024.0, 1024.0),
            heightmap_resolution: (512, 512),
            max_height: 100.0,
            height_scale: 1.0,
            chunk_size: 64,
            max_texture_layers: 4,
            roads_enabled: true,
            water_enabled: true,
            deformation_enabled: true,
            lod_near_distance: 100.0,
            lod_medium_distance: 300.0,
            lod_far_distance: 600.0,
            max_chunks_per_frame: 20,
            enable_frustum_culling: true,
        }
    }
}

/// Level of detail for terrain rendering
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainLOD {
    /// Full detail with all features
    High,
    /// Reduced triangle count and detail
    Medium,
    /// Low triangle count, basic texturing
    Low,
    /// No rendering (too far)
    None,
}

/// Calculate terrain LOD based on distance
pub fn calculate_terrain_lod(distance: f32, config: &TerrainConfig) -> TerrainLOD {
    if distance <= config.lod_near_distance {
        TerrainLOD::High
    } else if distance <= config.lod_medium_distance {
        TerrainLOD::Medium
    } else if distance <= config.lod_far_distance {
        TerrainLOD::Low
    } else {
        TerrainLOD::None
    }
}

/// Terrain statistics for debugging and optimization
#[derive(Debug, Default)]
pub struct TerrainStats {
    /// Number of chunks loaded
    pub loaded_chunks: usize,

    /// Number of chunks rendered this frame
    pub rendered_chunks: usize,

    /// Number of chunks culled this frame
    pub culled_chunks: usize,

    /// Total triangles rendered
    pub triangles_rendered: usize,

    /// GPU memory usage in bytes
    pub gpu_memory_used: usize,

    /// CPU update time in milliseconds
    pub update_time_ms: f64,

    /// GPU render time in milliseconds
    pub render_time_ms: f64,

    /// Number of terrain modifications this frame
    pub modifications_applied: usize,
}

impl TerrainStats {
    /// Reset all statistics
    pub fn reset(&mut self) {
        self.rendered_chunks = 0;
        self.culled_chunks = 0;
        self.triangles_rendered = 0;
        self.modifications_applied = 0;
        // Keep loaded_chunks and gpu_memory_used as they persist
    }
}

/// Legacy terrain visual interface for compatibility
pub trait TerrainVisual: SubsystemInterface {
    /// Render terrain with given view parameters
    fn render(&mut self, view_matrix: &Mat4, projection_matrix: &Mat4) -> Result<(), TerrainError>;

    /// Get terrain height at world position
    fn get_height_at(&self, x: f32, y: f32) -> Result<f32, TerrainError>;

    /// Get terrain normal at world position
    fn get_normal_at(&self, x: f32, y: f32) -> Result<Vec3, TerrainError>;

    /// Check if position is valid terrain coordinate
    fn is_valid_position(&self, x: f32, y: f32) -> bool;

    /// Expose chunk manager for render passes.
    fn chunk_manager(&self) -> &crate::terrain::chunk::ChunkManager;

    /// Visible chunk count for stats.
    fn chunk_draw_count(&self) -> usize;

    /// Oversize the terrain mesh/visibility for script-driven map reveal effects.
    fn oversize_terrain(&mut self, _amount: i32) {}

    /// Forward C++ `setTerrainTracksDetail` into the owned terrain-track system.
    fn set_terrain_tracks_detail(&mut self) {}
}

/// Terrain utilities
pub mod utils {
    use super::*;

}

#[cfg(test)]
mod tests {
    use super::utils::*;
    use super::*;

    #[test]
    fn test_terrain_config_defaults() {
        crate::test_support::ensure_ambient_host();
        let config = TerrainConfig::default();

        assert_eq!(config.world_size, (1024.0, 1024.0));
        assert_eq!(config.heightmap_resolution, (512, 512));
        assert_eq!(config.max_height, 100.0);
        assert_eq!(config.chunk_size, 64);
        assert!(config.roads_enabled);
        assert!(config.water_enabled);
    }

    #[test]
    fn test_terrain_lod_calculation() {
        crate::test_support::ensure_ambient_host();
        let config = TerrainConfig::default();

        assert_eq!(calculate_terrain_lod(50.0, &config), TerrainLOD::High);
        assert_eq!(calculate_terrain_lod(200.0, &config), TerrainLOD::Medium);
        assert_eq!(calculate_terrain_lod(500.0, &config), TerrainLOD::Low);
        assert_eq!(calculate_terrain_lod(1000.0, &config), TerrainLOD::None);
    }

    #[test]
    fn test_terrain_stats() {
        crate::test_support::ensure_ambient_host();
        let mut stats = TerrainStats::default();

        stats.rendered_chunks = 10;
        stats.triangles_rendered = 5000;

        stats.reset();

        assert_eq!(stats.rendered_chunks, 0);
        assert_eq!(stats.triangles_rendered, 0);
        // loaded_chunks should persist
    }
}
