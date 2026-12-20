//! Terrain Chunk System
//!
//! Manages terrain in spatial chunks for efficient rendering and level-of-detail.
//! This system divides the terrain into manageable pieces for culling, LOD,
//! and streaming optimizations.

use crate::fx_list::{DisplayDynamicLight, do_the_dynamic_light};
use crate::terrain::{
    HeightMap, TerrainConfig, TerrainError, TerrainLOD, TerrainModification, TerrainResult,
    TerrainVertex, calculate_terrain_lod,
};
use glam::{Mat4, Vec2, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;
use crate::ClientInstant as Instant;
use wgpu::RenderPass;

mod geometry;
mod lighting;
mod manager;
mod render_queries;
#[cfg(test)]
mod tests;

/// Bounds of the mesh positions in the light scene's Z-up basis.
#[derive(Debug, Clone)]
pub(super) struct ChunkLightBounds {
    min: [f32; 3],
    max: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChunkLightMode {
    Static,
    Quantized,
    PossiblyLit,
}

/// Lighting admitted by the terrain's owning session. Positions use the
/// renderer's Y-up basis; the first source light supplies ambient in C++.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainStaticLighting {
    pub lights: Vec<(Vec3, [f32; 3])>,
    pub ambient: [f32; 3],
    /// C++ `updateScorches` reads terrain diffuse light zero directly, even
    /// when that light is not active for directional terrain shading.
    pub scorch_diffuse: [f32; 3],
}

impl Default for TerrainStaticLighting {
    fn default() -> Self {
        // Construct defaults locally: creating a terrain must not select or
        // publish another world's GameData.
        let data = game_engine::common::ini::ini_game_data::GlobalData::new();
        let count = data.num_global_lights.clamp(0, 3) as usize;
        let lights = (0..count)
            .map(|i| {
                let pos = data.terrain_light_pos[i];
                let color = data.terrain_diffuse[i];
                (Vec3::new(pos.x, pos.z, pos.y), [color.r, color.g, color.b])
            })
            .collect();
        let ambient = data.terrain_ambient[0];
        let scorch_diffuse = data.terrain_diffuse[0];
        Self {
            lights,
            ambient: [ambient.r, ambient.g, ambient.b],
            scorch_diffuse: [scorch_diffuse.r, scorch_diffuse.g, scorch_diffuse.b],
        }
    }
}

pub(super) const COLOR_FLOOR: f32 = 0.35;

/// Unique identifier for terrain chunks
pub type ChunkId = u32;

/// Size of terrain chunks in world units
pub const CHUNK_SIZE: f32 = 128.0;

/// Map cells per side of one terrain chunk: C++ `VERTEX_BUFFER_TILE_LENGTH`
/// (HeightMap.h), the 32x32-cell block each heightmap vertex buffer covers.
pub const CHUNK_CELLS: u32 = 32;

/// Maximum LOD level (0 = highest detail)
pub const MAX_LOD_LEVEL: u8 = 4;

/// Terrain chunk containing geometry and rendering data
#[derive(Debug, Clone)]
pub struct TerrainChunk {
    /// Unique identifier for this chunk
    pub id: ChunkId,

    /// World position of chunk center
    pub position: Vec3,

    /// Current level of detail (0 = highest)
    pub lod_level: u8,

    /// Chunk dimensions in world units
    pub size: f32,

    /// Heightmap data for this chunk
    pub heights: Vec<Vec<f32>>,

    /// Per-sample normals (row-major, same shape as `heights`) computed from
    /// the whole map like C++ `HeightMapRenderObjClass` (central differences
    /// that read across chunk edges). Empty when the heights were edited
    /// locally; the mesh then falls back to chunk-local differences.
    pub sample_normals: Vec<Vec3>,

    /// Vertex data for rendering
    pub vertices: Vec<TerrainVertex>,

    /// Pre-dynamic VB diffuse (C++ `vbMirror`) used each `doTheDynamicLight` bake.
    pub base_colors: Vec<[f32; 4]>,

    /// This chunk still holds pulse-lit CPU colors and needs one static restore.
    dynamic_lit: bool,

    /// Last manager light revision baked into this geometry.
    baked_light_revision: Option<u64>,
    light_bounds: Option<ChunkLightBounds>,
    light_mode: Option<ChunkLightMode>,
    view_dirty: bool,

    /// Index data for triangle rendering
    pub indices: Vec<u32>,

    /// Texture blend weights for multi-texturing
    pub texture_weights: Vec<[f32; 4]>,

    /// Whether this chunk needs geometry regeneration
    pub dirty: bool,

    /// Whether this chunk is currently visible
    pub visible: bool,

    /// Distance from camera (for LOD calculations)
    pub camera_distance: f32,

    /// Bounding box for frustum culling
    pub bounds: ChunkBounds,

    /// Performance metrics
    pub stats: ChunkStats,

    /// Monotonic geometry revision that increments whenever vertices/indices change
    pub geometry_revision: u64,
}

/// Bounding box for terrain chunks
#[derive(Debug, Clone)]
pub struct ChunkBounds {
    pub min: Vec3,
    pub max: Vec3,
}

/// Performance statistics for terrain chunks
#[derive(Debug, Clone)]
pub struct ChunkStats {
    pub vertex_count: u32,
    pub triangle_count: u32,
    pub texture_memory: u64,
    pub last_render_time: crate::ClientInstant,
    pub render_count: u64,
}

impl Default for ChunkStats {
    fn default() -> Self {
        Self {
            vertex_count: 0,
            triangle_count: 0,
            texture_memory: 0,
            last_render_time: crate::ClientInstant::now(),
            render_count: 0,
        }
    }
}

/// Manages collection of terrain chunks
#[derive(Debug)]
pub struct ChunkManager {
    /// All terrain chunks indexed by ID
    chunks: HashMap<ChunkId, TerrainChunk>,

    /// Spatial grid for fast chunk lookup
    spatial_grid: HashMap<(i32, i32), ChunkId>,

    /// World-space origin of spatial_grid, which can include map border cells.
    grid_origin: Vec2,

    /// Configuration for chunk management
    config: TerrainConfig,

    /// World size of one chunk side of the current grid.
    chunk_world_size: f32,

    /// Immutable input to this manager's terrain mesh bakes.
    static_lighting: TerrainStaticLighting,

    dynamic_lights: Vec<DisplayDynamicLight>,
    dynamic_light_revision: u64,

    /// Next available chunk ID
    next_chunk_id: ChunkId,

    /// Camera position for LOD calculations
    camera_position: Vec3,

    /// View frustum for culling
    view_frustum: ViewFrustum,
    last_chunk_view: Option<ChunkViewInputs>,

    /// Performance statistics
    stats: ChunkManagerStats,
}

#[derive(Debug, PartialEq, Eq)]
struct ChunkViewInputs {
    camera: [u32; 3],
    view: [u32; 16],
    projection: [u32; 16],
}

/// View frustum for chunk culling
#[derive(Debug, Clone)]
pub struct ViewFrustum {
    pub planes: [Vec3; 6], // Left, Right, Top, Bottom, Near, Far
    pub view_matrix: Mat4,
    pub projection_matrix: Mat4,
}

/// Performance statistics for chunk manager
#[derive(Debug, Default)]
pub struct ChunkManagerStats {
    pub total_chunks: u32,
    pub visible_chunks: u32,
    pub rendered_chunks: u32,
    pub lod_transitions: u64,
    pub geometry_updates: u64,
    pub culling_time: std::time::Duration,
    pub update_time: std::time::Duration,
}

impl ChunkBounds {
    /// Check if point is inside bounds
    pub fn contains_point(&self, point: &Vec3) -> bool {
        point.x >= self.min.x
            && point.x <= self.max.x
            && point.y >= self.min.y
            && point.y <= self.max.y
            && point.z >= self.min.z
            && point.z <= self.max.z
    }

    /// Check if bounds intersect with another bounds
    pub fn intersects(&self, other: &ChunkBounds) -> bool {
        !(self.max.x < other.min.x
            || self.min.x > other.max.x
            || self.max.y < other.min.y
            || self.min.y > other.max.y
            || self.max.z < other.min.z
            || self.min.z > other.max.z)
    }
}

impl Default for ChunkManager {
    fn default() -> Self {
        Self::new()
    }
}

pub(super) fn same_terrain_lights(previous: &[DisplayDynamicLight], current: &[DisplayDynamicLight]) -> bool {
    previous.len() == current.len()
        && previous.iter().zip(current).all(|(a, b)| {
            a.enabled == b.enabled
                && a.far_attenuation == b.far_attenuation
                && a.pos.map(f32::to_bits) == b.pos.map(f32::to_bits)
                && a.color.map(f32::to_bits) == b.color.map(f32::to_bits)
                && a.far_atten_start.to_bits() == b.far_atten_start.to_bits()
                && a.far_atten_end.to_bits() == b.far_atten_end.to_bits()
        })
}

impl Default for ViewFrustum {
    fn default() -> Self {
        Self {
            planes: [Vec3::ZERO; 6],
            view_matrix: Mat4::IDENTITY,
            projection_matrix: Mat4::IDENTITY,
        }
    }
}
