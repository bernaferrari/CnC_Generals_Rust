//! # Terrain Visual System
//!
//! Core terrain rendering system that matches the C++ TerrainVisual implementation exactly.
//! Handles heightmaps, texturing, water, roads, and all visual terrain features.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};
use log::{debug, info, warn};
use wgpu::util::DeviceExt;
use wgpu::{
    BindGroup, BindGroupLayout, Buffer, RenderPass, Sampler, SamplerDescriptor, Texture,
    TextureView,
};

use crate::display::image::GameImageError;
use crate::system::SubsystemInterface;
// use crate::display::{RenderDevice, WgpuRenderer}; // These don't exist yet
use super::chunk::{ChunkId, ChunkLightBounds, ChunkLightMode, ChunkManager, ViewFrustum};
use super::roads::{
    RoadCondition, RoadMinimapSample, RoadSyntheticIntersectionKind, RoadType, StoneType,
};
use super::scorch_mesh::{ScorchMark, TerrainScorchBuffer};
use super::terrain_tracks::{TerrainTrackHeightProvider, TerrainTracksConfig};
use super::textures::{
    MAX_BLEND_WEIGHTS, NUM_SOURCE_TILES, TerrainTexture, TerrainTextures, TextureId, TextureKind,
    TextureRule, TextureWeights, TileData,
};
use super::tree_buffer::{
    TREE_MAX_GLOBAL_LIGHTS, TreeGpuVertex, TreeGpuVertexDynamic, TreeGpuVertexStatic,
    TreeObjectLight, TreeSwayGpuUniform, TreeVertexRangeUpdate, W3DTreeBuffer,
    fill_tree_gpu_upload_vertices,
};
use super::w3d_overlay_mesh::{
    BRIDGE_FLOAT_AMT, DEFAULT_ROAD_SCALE, OverlayGpuVertex, ROAD_FLOAT_AMOUNT, WaterGpuVertex,
    bake_bridge_span, bake_straight_road_section, bake_water_tiles_world,
    compute_standing_water_diffuse_from_lights,
    default_sectional_bridge_model, fill_bridge_gpu_upload_vertices, fill_road_gpu_upload_vertices,
    fill_water_gpu_upload_vertices,
};
use crate::fx_list::{DisplayDynamicLight, do_the_dynamic_light};

use super::{
    ExtraBlendDrawMesh, HeightMap, RoadSystem, TerrainConfig, TerrainError, TerrainLOD,
    TerrainModification, TerrainResult, TerrainStats, TerrainTracksRenderObjClassSystem,
    TerrainVertex, TerrainVisual, WaterSystem, calculate_terrain_lod,
};
use bytemuck::cast_slice;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::global_data;
use game_engine::common::ini::get_global_data;
use game_engine::common::ini::ini_terrain;
use game_engine::common::ini::ini_terrain::{TerrainSurface, TerrainType};
use game_engine::common::ini::ini_webpage_url::get_registry_language;
use game_engine::common::system::file::FileAccess;
use game_engine::common::system::file_system::get_file_system;
use game_engine::common::system::file_system::paths::{
    MAP_PREVIEW_DIR_PATH, TERRAIN_TGA_DIR_PATH, TGA_DIR_PATH, USER_TGA_DIR_PATH,
};
use image::GenericImageView;
use image::ImageFormat;

// Live `terrain_visual` module. `include!` keeps one logical module so field
// privacy and the public API stay identical to the former dump.

include!("types.rs");
include!("visual_struct.rs");
include!("impl_core.rs");
include!("impl_roads.rs");
include!("impl_lighting.rs");
mod flow_grid;
pub(crate) use flow_grid::{ScatterLight, SurfacePulses};
pub use flow_grid::SurfaceView;
mod airflow;
mod foundations;
pub use airflow::{SurfaceAirflow, SurfaceDeposits};
use airflow::{SurfaceHistory, WashSamples};
include!("impl_gpu.rs");
include!("impl_pipelines.rs");
include!("quilt.rs");
include!("impl_world.rs");
include!("overlay_gpu.rs");
include!("projected_shadows.rs");
include!("tank_tracks_gpu.rs");
include!("river_gpu.rs");
include!("shroud_gpu.rs");
mod shroud_fade;
pub use shroud_fade::FogField;
include!("environment_gpu.rs");
include!("traits.rs");
include!("tests.rs");
include!("api.rs");

mod snow_camera;

#[cfg(all(test, not(target_arch = "wasm32")))]
mod water_tracks_gpu_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tree_material_gpu_tests;
#[path = "../grove/mod.rs"]
pub mod grove;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod shroud_edge_gpu_tests;
#[cfg(test)]
mod fire_light_tests;
#[cfg(test)]
mod water_shore_tests;
