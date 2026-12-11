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

fn bgra_u32_to_rgba_f32(packed: u32) -> [f32; 4] {
    let b = (packed & 0xFF) as f32 / 255.0;
    let g = ((packed >> 8) & 0xFF) as f32 / 255.0;
    let r = ((packed >> 16) & 0xFF) as f32 / 255.0;
    let a = ((packed >> 24) & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

fn rgba_f32_to_bgra_u32(color: [f32; 4]) -> u32 {
    let r = (color[0].clamp(0.0, 1.0) * 255.0) as u32;
    let g = (color[1].clamp(0.0, 1.0) * 255.0) as u32;
    let b = (color[2].clamp(0.0, 1.0) * 255.0) as u32;
    let a = (color[3].clamp(0.0, 1.0) * 255.0) as u32;
    b | (g << 8) | (r << 16) | (a << 24)
}

/// Bounds of the mesh positions in the light scene's Z-up basis.
#[derive(Debug, Clone)]
pub(super) struct ChunkLightBounds {
    min: [f32; 3],
    max: [f32; 3],
}

impl ChunkLightBounds {
    pub(super) fn new(vertices: &[TerrainVertex]) -> Option<Self> {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for vertex in vertices {
            let [x, height, y] = vertex.position;
            for (axis, coordinate) in [x, y, height].into_iter().enumerate() {
                if !coordinate.is_finite() {
                    return None;
                }
                min[axis] = min[axis].min(coordinate);
                max[axis] = max[axis].max(coordinate);
            }
        }
        (!vertices.is_empty()).then_some(Self { min, max })
    }

    fn can_be_lit_by(&self, light: &DisplayDynamicLight) -> bool {
        if !light.enabled || !light.far_attenuation || light.far_atten_start < 0.1 {
            return false;
        }
        if !light.far_atten_end.is_finite() || !light.pos.iter().all(|value| value.is_finite()) {
            return true;
        }
        let [dx, dy, dz] = std::array::from_fn(|axis| {
            let center = light.pos[axis];
            center.clamp(self.min[axis], self.max[axis]) - center
        });
        // Match do_the_dynamic_light's distance and far-radius cutoff.
        (dx * dx + dy * dy + dz * dz).sqrt() < light.far_atten_end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ChunkLightMode {
    Static,
    Quantized,
    PossiblyLit,
}

impl ChunkLightMode {
    pub(super) fn for_scene(bounds: Option<&ChunkLightBounds>, lights: &[DisplayDynamicLight]) -> Self {
        if lights.is_empty() {
            Self::Static
        } else if bounds.is_some_and(|bounds| !lights.iter().any(|light| bounds.can_be_lit_by(light))) {
            Self::Quantized
        } else {
            Self::PossiblyLit
        }
    }

}

fn falloff_weight(distance: f32, radius: f32, falloff: f32) -> f32 {
    if radius <= 0.0 {
        return 0.0;
    }

    let normalized = 1.0 - (distance / radius).clamp(0.0, 1.0);
    if normalized <= 0.0 {
        return 0.0;
    }

    if falloff <= 0.0 {
        normalized
    } else {
        normalized.powf(falloff.max(1.0))
    }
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

/// C++ `BaseHeightMapRenderObjClass::getStaticDiffuse` analog.
/// Sums clamped N·L diffuse over all global lights like `doTheLight`
/// (`BaseHeightMap.cpp:491-566`), plus a Rust-only 0.35 floor.
fn static_diffuse_from_normal(normal: Vec3, lighting: &TerrainStaticLighting) -> [f32; 4] {
    const COLOR_FLOOR: f32 = 0.35;
    let mut color = super::terrain_visual::TerrainVisualImpl::terrain_static_diffuse_from_normal(
        normal,
        &lighting.lights,
        lighting.ambient,
    );
    color[0] = color[0].max(COLOR_FLOOR);
    color[1] = color[1].max(COLOR_FLOOR);
    color[2] = color[2].max(COLOR_FLOOR);
    color
}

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

impl TerrainChunk {
    /// Create a new terrain chunk
    pub fn new(id: ChunkId, position: Vec3, size: f32) -> Self {
        let bounds = ChunkBounds {
            min: Vec3::new(
                position.x - size / 2.0,
                0.0, // Will be updated based on heightmap
                position.z - size / 2.0,
            ),
            max: Vec3::new(
                position.x + size / 2.0,
                0.0, // Will be updated based on heightmap
                position.z + size / 2.0,
            ),
        };

        Self {
            id,
            position,
            lod_level: 0,
            size,
            heights: Vec::new(),
            sample_normals: Vec::new(),
            vertices: Vec::new(),
            base_colors: Vec::new(),
            dynamic_lit: false,
            baked_light_revision: None,
            light_bounds: None,
            light_mode: None,
            view_dirty: true,
            indices: Vec::new(),
            texture_weights: Vec::new(),
            dirty: true,
            visible: false,
            camera_distance: 0.0,
            bounds,
            stats: ChunkStats::default(),
            geometry_revision: 0,
        }
    }

    /// Generate geometry for this chunk based on heightmap
    pub fn generate_geometry(&mut self, resolution: u32) -> TerrainResult<()> {
        self.generate_geometry_with_static_lighting(resolution, &TerrainStaticLighting::default())
    }

    /// Bake this chunk using the definitions admitted by its terrain owner.
    pub fn generate_geometry_with_static_lighting(
        &mut self,
        resolution: u32,
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        self.generate_geometry_with_lights(resolution, &[], static_lighting)
    }

    fn generate_geometry_with_lights(
        &mut self,
        resolution: u32,
        lights: &[DisplayDynamicLight],
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        self.build_geometry(resolution, resolution, lights, static_lighting)
    }

    /// C++ `HeightMapRenderObjClass` mesh: one quad per map cell, vertices at
    /// the cell corners with the exact sample heights. The chunk grid is
    /// cell-aligned (`CHUNK_CELLS`), so neighbouring chunks share their edge
    /// vertices exactly and there is no LOD, as in C++.
    pub fn generate_cell_geometry_with_lights(
        &mut self,
        lights: &[DisplayDynamicLight],
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        let rows = self.heights.len() as u32;
        let cols = self.heights.first().map_or(0, Vec::len) as u32;
        if rows < 2 || cols < 2 {
            return Err(TerrainError::InvalidData(
                "No heightmap data available".to_string(),
            ));
        }
        self.build_geometry(cols, rows, lights, static_lighting)
    }

    fn build_geometry(
        &mut self,
        resolution_x: u32,
        resolution_z: u32,
        lights: &[DisplayDynamicLight],
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        if self.heights.is_empty() || resolution_x < 2 || resolution_z < 2 {
            return Err(TerrainError::InvalidData(
                "No heightmap data available".to_string(),
            ));
        }

        self.vertices.clear();
        self.base_colors.clear();
        self.indices.clear();

        let step_x = (self.bounds.max.x - self.bounds.min.x) / (resolution_x as f32 - 1.0);
        let step_z = (self.bounds.max.z - self.bounds.min.z) / (resolution_z as f32 - 1.0);
        // The mesh lands exactly on the height samples: read them directly.
        let on_samples = self.heights.len() == resolution_z as usize
            && self.heights.iter().all(|row| row.len() == resolution_x as usize);
        let map_normals = on_samples
            && self.sample_normals.len() == (resolution_x * resolution_z) as usize;

        // Generate vertices
        for z in 0..resolution_z {
            for x in 0..resolution_x {
                let tex_u = x as f32 / (resolution_x - 1) as f32;
                let tex_v = z as f32 / (resolution_z - 1) as f32;
                let world_x = self.bounds.min.x + (x as f32 * step_x);
                let world_z = self.bounds.min.z + (z as f32 * step_z);

                // Sample the chunk-local height field continuously. The populated height grid
                // matches the source terrain sample density, not the requested mesh resolution.
                let height = if on_samples {
                    self.heights[z as usize][x as usize]
                } else {
                    self.sample_height_bilinear(tex_u, tex_v)
                };

                // Calculate normal using central differences so lighting matches the legacy renderer.
                let normal = if map_normals {
                    self.sample_normals[(z * resolution_x + x) as usize]
                } else {
                    self.compute_normal(tex_u, tex_v)
                };

                // C++ HeightMap.cpp: vb->diffuse = getStaticDiffuse(x,y) then doTheDynamicLight.
                let base_color = static_diffuse_from_normal(normal, static_lighting);
                self.base_colors.push(base_color);
                self.vertices.push(TerrainVertex::from_components(
                    Vec3::new(world_x, height, world_z),
                    normal,
                    (tex_u, tex_v),
                    [0; 4],
                    [0.0; 4],
                    base_color,
                ));
            }
        }

        // C++ cell split p0→p2 (BaseHeightMap.cpp):
        //   p3 ----- p2
        //    |    /  |
        //    |  /    |
        //   p0 ----- p1
        for z in 0..(resolution_z - 1) {
            for x in 0..(resolution_x - 1) {
                let i = z * resolution_x + x;
                let p0 = i;
                let p1 = i + 1;
                let p3 = i + resolution_x;
                let p2 = i + resolution_x + 1;
                self.indices.push(p0);
                self.indices.push(p1);
                self.indices.push(p2);
                self.indices.push(p0);
                self.indices.push(p2);
                self.indices.push(p3);
            }
        }

        // Update bounding box
        self.update_bounds();

        // C++ HeightMap::doTheDynamicLight bakes pulse lights into VB diffuse.
        self.apply_dynamic_lights(lights);

        // Update statistics
        self.stats.vertex_count = self.vertices.len() as u32;
        self.stats.triangle_count = self.indices.len() as u32 / 3;
        self.geometry_revision = self.geometry_revision.wrapping_add(1);

        self.dirty = false;
        Ok(())
    }

    /// C++ per-vertex dynamic light bake (`doTheDynamicLight`) into chunk VB colours.
    /// Starts from sun-lit `base_colors` (`getStaticDiffuse` / `vbMirror`) then adds pulses.
    /// Map coords are C++ Z-up: `(x, y, z) = (wgpu.x, wgpu.z, wgpu.y)`.
    pub fn apply_dynamic_lights(&mut self, lights: &[DisplayDynamicLight]) {
        // Standalone callers can edit the public vertex data.
        self.light_bounds = None;
        self.light_mode = None;
        self.baked_light_revision = None;
        self.apply_managed_lights(lights, lights.iter().any(|light| light.enabled));
    }

    fn apply_managed_lights(&mut self, lights: &[DisplayDynamicLight], lights_active: bool) {
        let mode = ChunkLightMode::for_scene(self.light_bounds.as_ref(), lights);
        self.dynamic_lit = lights_active;
        if self.light_mode == Some(mode) && mode != ChunkLightMode::PossiblyLit {
            return;
        }
        for (i, vertex) in self.vertices.iter_mut().enumerate() {
            let base = self
                .base_colors
                .get(i)
                .copied()
                .unwrap_or([1.0, 1.0, 1.0, 1.0]);
            let base_packed = rgba_f32_to_bgra_u32(base);
            let packed = match mode {
                ChunkLightMode::Static => base_packed,
                ChunkLightMode::Quantized => {
                    do_the_dynamic_light([0.0; 3], [0.0; 3], base_packed, &[])
                }
                ChunkLightMode::PossiblyLit => {
                    let [x, height, z] = vertex.position;
                    let [nx, ny, nz] = vertex.normal;
                    do_the_dynamic_light([x, z, height], [nx, nz, ny], base_packed, lights)
                }
            };
            vertex.color = bgra_u32_to_rgba_f32(packed);
        }
        self.light_mode = Some(mode);
    }

    /// C++ HeightMap fragment: texture sample * vb.diffuse (already lit).
    #[must_use]
    pub fn modulate_terrain_sample_by_vb_color(
        sample_rgb: [f32; 3],
        vb_color: [f32; 4],
    ) -> [f32; 3] {
        [
            (sample_rgb[0] * vb_color[0]).clamp(0.0, 1.0),
            (sample_rgb[1] * vb_color[1]).clamp(0.0, 1.0),
            (sample_rgb[2] * vb_color[2]).clamp(0.0, 1.0),
        ]
    }

    fn sample_height_grid(&self, x: usize, z: usize) -> f32 {
        if self.heights.is_empty() {
            return 0.0;
        }

        let z_idx = z.min(self.heights.len() - 1);
        let x_idx = x.min(self.heights[z_idx].len() - 1);
        self.heights[z_idx][x_idx]
    }

    fn sample_height_bilinear(&self, u: f32, v: f32) -> f32 {
        if self.heights.is_empty() {
            return 0.0;
        }

        let max_z = self.heights.len().saturating_sub(1);
        let max_x = self.heights[0].len().saturating_sub(1);
        let sample_x = u.clamp(0.0, 1.0) * max_x as f32;
        let sample_z = v.clamp(0.0, 1.0) * max_z as f32;
        let x0 = sample_x.floor() as usize;
        let z0 = sample_z.floor() as usize;
        let x1 = (x0 + 1).min(max_x);
        let z1 = (z0 + 1).min(max_z);
        let tx = sample_x - x0 as f32;
        let tz = sample_z - z0 as f32;

        let h00 = self.sample_height_grid(x0, z0); // p0
        let h10 = self.sample_height_grid(x1, z0); // p1
        let h01 = self.sample_height_grid(x0, z1); // p3
        let h11 = self.sample_height_grid(x1, z1); // p2
        // Same plane split as HeightMap::get_height_at / C++ fy > fx upper triangle.
        if tz > tx {
            h01 + (1.0 - tz) * (h00 - h01) + tx * (h11 - h01)
        } else {
            h10 + tz * (h11 - h10) + (1.0 - tx) * (h00 - h10)
        }
    }

    fn compute_normal(&self, u: f32, v: f32) -> Vec3 {
        let texel_x = if self.heights.first().map_or(0, Vec::len) > 1 {
            1.0 / (self.heights[0].len() as f32 - 1.0)
        } else {
            1.0
        };
        let texel_z = if self.heights.len() > 1 {
            1.0 / (self.heights.len() as f32 - 1.0)
        } else {
            1.0
        };

        let h_l = self.sample_height_bilinear(u - texel_x, v);
        let h_r = self.sample_height_bilinear(u + texel_x, v);
        let h_u = self.sample_height_bilinear(u, v - texel_z);
        let h_d = self.sample_height_bilinear(u, v + texel_z);

        // Approximate the partial derivatives using central differences.
        // h_l/h_r and h_u/h_d are one source-height sample apart. C++
        // HeightMap.cpp uses a 2 * MAP_XY_FACTOR vector for those samples;
        // dividing by mesh LOD spacing makes the same slope change brightness
        // as the camera zooms between 65/33/17-vertex chunk meshes.
        let sample_step_x = (self.bounds.max.x - self.bounds.min.x)
            / self.heights[0].len().saturating_sub(1).max(1) as f32;
        let sample_step_z = (self.bounds.max.z - self.bounds.min.z)
            / self.heights.len().saturating_sub(1).max(1) as f32;
        let dx = (h_r - h_l) / (2.0 * sample_step_x.max(f32::EPSILON));
        let dz = (h_d - h_u) / (2.0 * sample_step_z.max(f32::EPSILON));

        Vec3::new(-dx, 1.0, -dz).normalize()
    }

    /// Update LOD level based on camera distance
    pub fn update_lod(&mut self, camera_position: &Vec3, config: &TerrainConfig) {
        self.camera_distance = self.position.distance(*camera_position);

        // Keep chunk mesh density aligned with the terrain system's configured LOD bands
        // instead of using a second unrelated hardcoded policy.
        let new_lod = match calculate_terrain_lod(self.camera_distance, config) {
            TerrainLOD::High => 0,
            TerrainLOD::Medium => 1,
            TerrainLOD::Low => 2,
            TerrainLOD::None => {
                if self.camera_distance <= config.lod_far_distance * 2.0 {
                    3
                } else {
                    4
                }
            }
        };

        // The game mesh is one quad per map cell at every distance (C++ has
        // no terrain LOD), so a band change does not dirty the geometry.
        self.lod_level = new_lod;
    }

    /// Update bounding box based on current vertices
    fn update_bounds(&mut self) {
        if self.vertices.is_empty() {
            return;
        }

        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for vertex in &self.vertices {
            let position = vertex.position();
            min_y = min_y.min(position.y);
            max_y = max_y.max(position.y);
        }

        self.view_dirty |= (self.bounds.min.y.to_bits(), self.bounds.max.y.to_bits())
            != (min_y.to_bits(), max_y.to_bits());
        self.bounds.min.y = min_y;
        self.bounds.max.y = max_y;
    }

    /// Check if chunk is visible in view frustum
    pub fn is_visible(&self, frustum: &ViewFrustum) -> bool {
        self.is_visible_in(frustum.projection_matrix * frustum.view_matrix, || {
            frustum.view_matrix.inverse().transform_point3(Vec3::ZERO)
        })
    }

    fn is_visible_in(&self, view_proj: Mat4, camera: impl FnOnce() -> Vec3) -> bool {
        let min = self.bounds.min;
        let max = self.bounds.max;
        // Degenerate Y=0 slabs (pre-geometry) sit on the ground plane and
        // must still pass; inflate so a flat AABB is not a zero-thickness test.
        let min_y = min.y.min(0.0);
        let max_y = max.y.max(min_y + 64.0);

        let corners = [
            Vec3::new(min.x, min_y, min.z),
            Vec3::new(max.x, min_y, min.z),
            Vec3::new(min.x, max_y, min.z),
            Vec3::new(max.x, max_y, min.z),
            Vec3::new(min.x, min_y, max.z),
            Vec3::new(max.x, min_y, max.z),
            Vec3::new(min.x, max_y, max.z),
            Vec3::new(max.x, max_y, max.z),
        ];

        // A box is outside only when the same plane rejects all eight
        // corners. Once the intersection is empty, more corners cannot
        // change the result.
        let mut common_outside_planes = 0b11_1111;
        for corner in corners {
            let clip = view_proj * corner.extend(1.0);
            let outside_planes = u8::from(clip.x < -clip.w)
                | (u8::from(clip.x > clip.w) << 1)
                | (u8::from(clip.y < -clip.w) << 2)
                | (u8::from(clip.y > clip.w) << 3)
                | (u8::from(clip.z < 0.0) << 4)
                | (u8::from(clip.z > clip.w) << 5);
            common_outside_planes &= outside_planes;
            if common_outside_planes == 0 {
                return true;
            }
        }

        // C++ HeightMap draws a window around the camera. If the clip test
        // rejects everything (identity/wrong clip space), keep chunks under
        // the look-at so Alpine is not a blue void.
        let camera = camera();
        let pad = (max.x - min.x).abs().max((max.z - min.z).abs()).max(512.0);
        camera.x + pad >= min.x
            && camera.x - pad <= max.x
            && camera.z + pad >= min.z
            && camera.z - pad <= max.z
    }

    /// Apply terrain modification to this chunk
    pub fn apply_modification(&mut self, modification: &TerrainModification) -> TerrainResult<()> {
        // Local edits invalidate the map-wide normals until the next populate.
        self.sample_normals.clear();
        match modification {
            TerrainModification::Raise {
                position,
                radius,
                strength,
                falloff,
            } => {
                self.apply_height_modification(position, *radius, *strength, *falloff)?;
            }
            TerrainModification::Lower {
                position,
                radius,
                strength,
                falloff,
            } => {
                self.apply_height_modification(position, *radius, -*strength, *falloff)?;
            }
            TerrainModification::Flatten {
                position,
                radius,
                target_height,
                falloff,
            } => {
                self.apply_flatten_modification(position, *radius, *target_height, *falloff)?;
            }
            TerrainModification::CreateCrater {
                position,
                radius,
                depth,
            } => {
                self.apply_crater_modification(position, *radius, *depth)?;
            }
            TerrainModification::Smooth {
                position,
                radius,
                strength,
            } => {
                self.apply_smooth_modification(position, *radius, *strength)?;
            }
        }

        self.dirty = true;
        Ok(())
    }

    /// Apply height modification (raise/lower)
    fn apply_height_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        strength: f32,
        falloff: f32,
    ) -> TerrainResult<()> {
        if radius <= 0.0 || self.heights.is_empty() || self.heights[0].is_empty() {
            return Ok(());
        }

        let radius_sq = radius * radius;
        let (rows, cols, step_x, step_z) = self.grid_metrics();

        let mut affected = false;
        for row in 0..rows {
            let world_z = self.bounds.min.z + step_z * row as f32;

            for col in 0..cols {
                let world_x = self.bounds.min.x + step_x * col as f32;

                let dx = world_x - position.x;
                let dz = world_z - position.z;
                let distance_sq = dx * dx + dz * dz;

                if distance_sq > radius_sq {
                    continue;
                }

                let distance = distance_sq.sqrt();
                let weight = falloff_weight(distance, radius, falloff);
                if weight <= 0.0 {
                    continue;
                }

                self.heights[row][col] += strength * weight;
                affected = true;
            }
        }

        if affected {
            self.recompute_vertical_bounds();
            self.dirty = true;
        }

        Ok(())
    }

    /// Apply flatten modification
    fn apply_flatten_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        target_height: f32,
        falloff: f32,
    ) -> TerrainResult<()> {
        if radius <= 0.0 || self.heights.is_empty() || self.heights[0].is_empty() {
            return Ok(());
        }

        let radius_sq = radius * radius;
        let (rows, cols, step_x, step_z) = self.grid_metrics();
        let mut affected = false;

        for row in 0..rows {
            let world_z = self.bounds.min.z + step_z * row as f32;

            for col in 0..cols {
                let world_x = self.bounds.min.x + step_x * col as f32;

                let dx = world_x - position.x;
                let dz = world_z - position.z;
                let distance_sq = dx * dx + dz * dz;

                if distance_sq > radius_sq {
                    continue;
                }

                let distance = distance_sq.sqrt();
                let weight = falloff_weight(distance, radius, falloff);
                if weight <= 0.0 {
                    continue;
                }

                let current = self.heights[row][col];
                self.heights[row][col] = current + (target_height - current) * weight;
                affected = true;
            }
        }

        if affected {
            self.recompute_vertical_bounds();
            self.dirty = true;
        }

        Ok(())
    }

    /// Apply crater modification
    fn apply_crater_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        depth: f32,
    ) -> TerrainResult<()> {
        let depth = depth.abs();
        self.apply_height_modification(position, radius, -depth, 2.0)
    }

    /// Apply smooth modification
    fn apply_smooth_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        strength: f32,
    ) -> TerrainResult<()> {
        if radius <= 0.0 || self.heights.is_empty() || self.heights[0].is_empty() {
            return Ok(());
        }

        let radius_sq = radius * radius;
        let (rows, cols, step_x, step_z) = self.grid_metrics();
        let mut new_heights = self.heights.clone();
        let mut affected = false;

        let strength = strength.clamp(0.0, 1.0);

        for row in 0..rows {
            let world_z = self.bounds.min.z + step_z * row as f32;

            for col in 0..cols {
                let world_x = self.bounds.min.x + step_x * col as f32;

                let dx = world_x - position.x;
                let dz = world_z - position.z;
                let distance_sq = dx * dx + dz * dz;

                if distance_sq > radius_sq {
                    continue;
                }

                let distance = distance_sq.sqrt();
                let influence = falloff_weight(distance, radius, 1.0);
                if influence <= 0.0 {
                    continue;
                }

                let mut total = 0.0;
                let mut count = 0.0;
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        let nz = (row as isize + dz).clamp(0, rows as isize - 1) as usize;
                        let nx = (col as isize + dx).clamp(0, cols as isize - 1) as usize;
                        total += self.heights[nz][nx];
                        count += 1.0;
                    }
                }

                if count > 0.0 {
                    let average = total / count;
                    let weight = (strength * influence).clamp(0.0, 1.0);
                    new_heights[row][col] =
                        self.heights[row][col] + (average - self.heights[row][col]) * weight;
                    affected = true;
                }
            }
        }

        if affected {
            self.heights = new_heights;
            self.recompute_vertical_bounds();
            self.dirty = true;
        }

        Ok(())
    }

    fn grid_metrics(&self) -> (usize, usize, f32, f32) {
        let rows = self.heights.len();
        let cols = self.heights[0].len();

        let extent_x = (self.bounds.max.x - self.bounds.min.x).max(0.0);
        let extent_z = (self.bounds.max.z - self.bounds.min.z).max(0.0);

        let step_x = if cols > 1 {
            extent_x / (cols as f32 - 1.0)
        } else {
            0.0
        };

        let step_z = if rows > 1 {
            extent_z / (rows as f32 - 1.0)
        } else {
            0.0
        };

        (rows, cols, step_x, step_z)
    }

    fn recompute_vertical_bounds(&mut self) {
        self.view_dirty = true;
        let mut min_height = f32::INFINITY;
        let mut max_height = f32::NEG_INFINITY;

        for row in &self.heights {
            for &sample in row {
                min_height = min_height.min(sample);
                max_height = max_height.max(sample);
            }
        }

        if !min_height.is_finite() || !max_height.is_finite() {
            min_height = 0.0;
            max_height = 0.0;
        }

        self.bounds.min.y = min_height;
        self.bounds.max.y = max_height;
    }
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

impl ChunkManager {
    /// Create a new chunk manager with default configuration.
    pub fn new() -> Self {
        Self::with_config(TerrainConfig::default())
    }

    /// Create a new chunk manager using the provided configuration.
    pub fn with_config(config: TerrainConfig) -> Self {
        Self {
            chunks: HashMap::new(),
            spatial_grid: HashMap::new(),
            grid_origin: Vec2::ZERO,
            chunk_world_size: config.chunk_size.max(1) as f32,
            config,
            static_lighting: TerrainStaticLighting::default(),
            dynamic_lights: Vec::new(),
            dynamic_light_revision: 0,
            next_chunk_id: 1,
            camera_position: Vec3::new(0.0, 0.0, 0.0),
            view_frustum: ViewFrustum {
                planes: [Vec3::ZERO; 6],
                view_matrix: Mat4::IDENTITY,
                projection_matrix: Mat4::IDENTITY,
            },
            last_chunk_view: None,
            stats: ChunkManagerStats::default(),
        }
    }

    /// Update the terrain configuration used by the manager.
    pub fn set_config(&mut self, config: TerrainConfig) {
        self.config = config;
        self.last_chunk_view = None;
    }

    /// Access the current configuration.
    pub fn config(&self) -> &TerrainConfig {
        &self.config
    }

    pub(crate) fn static_lighting(&self) -> &TerrainStaticLighting {
        &self.static_lighting
    }

    pub(crate) fn admit_static_lighting(&mut self, lighting: TerrainStaticLighting) -> bool {
        if self.static_lighting == lighting {
            return false;
        }
        self.static_lighting = lighting;
        for chunk in self.chunks.values_mut() {
            chunk.dirty = true;
        }
        true
    }

    /// Initialise the manager. Creates a default chunk grid if none exists.
    pub fn init(&mut self) -> TerrainResult<()> {
        self.stats = ChunkManagerStats::default();
        self.camera_position = Vec3::new(0.0, 0.0, 0.0);
        self.view_frustum = ViewFrustum::default();
        self.last_chunk_view = None;
        Ok(())
    }

    /// Reset the manager, discarding all chunk state.
    pub fn reset(&mut self) -> TerrainResult<()> {
        self.clear();
        Ok(())
    }

    /// Set the camera position used for LOD evaluation.
    pub fn set_camera(&mut self, camera_position: Vec3) {
        self.camera_position = camera_position;
    }

    /// Set the view frustum used for visibility checks.
    pub fn set_view_frustum(&mut self, view_frustum: ViewFrustum) {
        self.view_frustum = view_frustum;
    }

    /// Load the given heightmap into the chunk system, regenerating chunk data.
    pub fn load_heightmap(
        &mut self,
        heightmap: &HeightMap,
        config: &TerrainConfig,
    ) -> TerrainResult<()> {
        self.set_config(config.clone());
        self.clear();

        if !heightmap.scale.is_finite() || heightmap.scale <= f32::EPSILON {
            return Err(TerrainError::InvalidData(
                "Heightmap cell scale must be positive".to_string(),
            ));
        }
        // Chunks are whole 32-cell blocks (C++ VERTEX_BUFFER_TILE_LENGTH) so
        // every chunk edge lies on a cell edge; a world-unit chunk size that
        // is not a multiple of the cell size resampled the height field and
        // left cracks/seams along chunk rows.
        let chunk_size = CHUNK_CELLS as f32 * heightmap.scale;
        self.config.chunk_size = chunk_size.round().max(1.0) as u32;
        // C++ HeightMap.cpp ADJUST_FROM_INDEX_TO_REAL: the authored border is
        // terrain too, although the playable camera bounds begin at world 0.
        let border = heightmap.border_size as f32;
        let min = Vec3::new(-border * heightmap.scale, 0.0, -border * heightmap.scale);
        let max = Vec3::new(
            (heightmap.width.saturating_sub(1) as f32 - border) * heightmap.scale,
            0.0,
            (heightmap.height.saturating_sub(1) as f32 - border) * heightmap.scale,
        );
        self.create_chunks_for_region(min, max, chunk_size)?;

        self.chunks.par_iter_mut().for_each(|(_, chunk)| {
            Self::populate_chunk_from_heightmap(chunk, heightmap);
        });

        self.stats.total_chunks = self.chunks.len() as u32;
        Ok(())
    }

    /// Mark all chunks overlapping the region as dirty so their geometry will be regenerated.
    pub fn mark_region_dirty(&mut self, min_x: f32, min_z: f32, max_x: f32, max_z: f32) {
        for chunk in self.chunks.values_mut() {
            let chunk_min_x = chunk.bounds.min.x;
            let chunk_max_x = chunk.bounds.max.x;
            let chunk_min_z = chunk.bounds.min.z;
            let chunk_max_z = chunk.bounds.max.z;

            let intersects_x = chunk_min_x <= max_x && chunk_max_x >= min_x;
            let intersects_z = chunk_min_z <= max_z && chunk_max_z >= min_z;

            if intersects_x && intersects_z {
                chunk.dirty = true;
            }
        }
    }

    /// Resample all chunks flagged as dirty from the authoritative heightmap data.
    pub fn refresh_dirty_chunks(&mut self, heightmap: &HeightMap) {
        for chunk in self.chunks.values_mut().filter(|chunk| chunk.dirty) {
            Self::populate_chunk_from_heightmap(chunk, heightmap);
        }
    }

    /// Validate renderable chunk state for the current frame.
    ///
    /// GPU submission is handled by `TerrainVisualImpl`, but this method mirrors the C++ split
    /// between visibility/update traversal and the draw step.
    pub fn render(&self, _view_matrix: &Mat4, _projection_matrix: &Mat4) -> TerrainResult<()> {
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            if chunk.vertices.is_empty() || chunk.indices.is_empty() {
                // Dirty chunks are expected to be regenerated before they become renderable.
                if !chunk.dirty {
                    log::debug!(
                        "Chunk {} is visible but missing geometry (lod={}, verts={}, indices={})",
                        chunk.id,
                        chunk.lod_level,
                        chunk.vertices.len(),
                        chunk.indices.len()
                    );
                }
            }
        }
        Ok(())
    }

    /// Validate visible chunk state while a render pass is active.
    pub fn render_pass<'a>(&'a self, render_pass: &mut RenderPass<'a>) -> TerrainResult<()> {
        let _ = render_pass;
        self.render(
            &self.view_frustum.view_matrix,
            &self.view_frustum.projection_matrix,
        )
    }

    /// Validate visible chunk state while a depth-only render pass is active.
    pub fn render_depth<'a>(&'a self, render_pass: &mut RenderPass<'a>) -> TerrainResult<()> {
        self.render_pass(render_pass)
    }

    /// Submit GPU draw calls for all visible chunks.
    ///
    /// Caller must set the terrain pipeline and camera bind group (group 0) first.
    /// `bind_group_fn` returns per-chunk texture bind group (group 1). `mesh_fn`
    /// returns (vertex_slice, index_slice, index_count).
    pub fn render_pass_draw<'a, FBindGroup, FMesh>(
        &'a self,
        render_pass: &mut RenderPass<'_>,
        mut bind_group_fn: FBindGroup,
        mut mesh_fn: FMesh,
    ) -> TerrainResult<()>
    where
        FBindGroup: FnMut(ChunkId) -> Option<wgpu::BindGroup>,
        FMesh: FnMut(ChunkId) -> Option<(wgpu::BufferSlice<'a>, wgpu::BufferSlice<'a>, u32)>,
    {
        self.render(
            &self.view_frustum.view_matrix,
            &self.view_frustum.projection_matrix,
        )?;

        for chunk in self.chunks.values().filter(|chunk| {
            chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
        }) {
            if let Some(bg) = bind_group_fn(chunk.id) {
                render_pass.set_bind_group(1, &bg, &[]);
            }

            let Some((vertex_slice, index_slice, index_count)) = mesh_fn(chunk.id) else {
                continue;
            };

            render_pass.set_vertex_buffer(0, vertex_slice);
            render_pass.set_index_buffer(index_slice, wgpu::IndexFormat::Uint32);
            render_pass.draw_indexed(0..index_count, 0, 0..1);
        }

        Ok(())
    }

    /// Number of visible chunks with generated geometry.
    pub fn renderable_chunk_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .count()
    }

    /// Number of visible chunks still waiting for geometry.
    pub fn pending_visible_chunk_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .count()
    }

    /// Total triangle count for visible chunks.
    pub fn visible_triangle_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.indices.len() / 3)
            .sum()
    }

    /// Total vertex count for visible chunks.
    pub fn visible_vertex_count(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.vertices.len())
            .sum()
    }

    /// Returns true when every visible chunk has geometry ready for drawing.
    pub fn all_visible_chunks_renderable(&self) -> bool {
        self.pending_visible_chunk_count() == 0
    }

    /// Convenience used by renderer diagnostics.
    pub fn visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| chunk.id)
            .collect()
    }

    /// Convenience used by renderer diagnostics.
    pub fn pending_visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .map(|chunk| chunk.id)
            .collect()
    }

    /// Convenience used by renderer diagnostics.
    pub fn chunk_geometry_revision(&self, chunk_id: ChunkId) -> Option<u64> {
        self.chunks
            .get(&chunk_id)
            .map(|chunk| chunk.geometry_revision)
    }

    /// Sum of all chunk geometry revisions, used by renderer diagnostics/tests.
    pub fn total_geometry_revision(&self) -> u64 {
        self.chunks
            .values()
            .map(|chunk| chunk.geometry_revision)
            .sum()
    }

    /// Number of chunks waiting for terrain geometry regeneration.
    pub fn dirty_chunk_count(&self) -> usize {
        self.chunks.values().filter(|chunk| chunk.dirty).count()
    }

    /// Clear chunk dirty flags for diagnostics that need to observe a later invalidation.
    pub fn clear_dirty_flags_for_diagnostics(&mut self) {
        for chunk in self.chunks.values_mut() {
            chunk.dirty = false;
        }
    }

    /// Total number of chunks currently tracked.
    pub fn total_chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Expose immutable iterator support for downstream render code.
    pub fn iter_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values()
    }

    /// Expose immutable iterator over visible chunks for renderer code.
    pub fn iter_visible_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values().filter(|chunk| chunk.visible)
    }

    /// Expose immutable iterator over renderable visible chunks for renderer code.
    pub fn iter_renderable_visible_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values().filter(|chunk| {
            chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
        })
    }

    /// Expose immutable iterator over pending visible chunks for renderer code.
    pub fn iter_pending_visible_chunks(&self) -> impl Iterator<Item = &TerrainChunk> {
        self.chunks.values().filter(|chunk| {
            chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
        })
    }

    /// Report whether any chunks are currently visible.
    pub fn has_visible_chunks(&self) -> bool {
        self.chunks.values().any(|chunk| chunk.visible)
    }

    /// Report whether any visible chunks are awaiting geometry.
    pub fn has_pending_visible_chunks(&self) -> bool {
        self.chunks
            .values()
            .any(|chunk| chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty()))
    }

    /// Report whether any visible chunk is renderable.
    pub fn has_renderable_visible_chunks(&self) -> bool {
        self.chunks
            .values()
            .any(|chunk| chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty())
    }

    /// Count visible chunks by LOD level.
    pub fn visible_chunk_count_by_lod(&self) -> [usize; (MAX_LOD_LEVEL as usize) + 1] {
        let mut counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            counts[lod] += 1;
        }
        counts
    }

    /// Count renderable visible chunks by LOD level.
    pub fn renderable_chunk_count_by_lod(&self) -> [usize; (MAX_LOD_LEVEL as usize) + 1] {
        let mut counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| {
            chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
        }) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            counts[lod] += 1;
        }
        counts
    }

    /// Count pending visible chunks by LOD level.
    pub fn pending_chunk_count_by_lod(&self) -> [usize; (MAX_LOD_LEVEL as usize) + 1] {
        let mut counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| {
            chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
        }) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            counts[lod] += 1;
        }
        counts
    }

    /// Aggregate visible geometry memory estimate in bytes.
    pub fn visible_geometry_memory_bytes(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| chunk.visible)
            .map(|chunk| {
                chunk.vertices.len() * std::mem::size_of::<TerrainVertex>()
                    + chunk.indices.len() * std::mem::size_of::<u32>()
            })
            .sum()
    }

    /// Aggregate renderable geometry memory estimate in bytes.
    pub fn renderable_geometry_memory_bytes(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .map(|chunk| {
                chunk.vertices.len() * std::mem::size_of::<TerrainVertex>()
                    + chunk.indices.len() * std::mem::size_of::<u32>()
            })
            .sum()
    }

    /// Aggregate pending geometry memory estimate in bytes.
    pub fn pending_geometry_memory_bytes(&self) -> usize {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && (chunk.vertices.is_empty() || chunk.indices.is_empty())
            })
            .map(|chunk| {
                chunk.vertices.len() * std::mem::size_of::<TerrainVertex>()
                    + chunk.indices.len() * std::mem::size_of::<u32>()
            })
            .sum()
    }

    /// Returns true when the visible chunk set is empty.
    pub fn visible_set_is_empty(&self) -> bool {
        !self.has_visible_chunks()
    }

    /// Returns true when the renderable visible chunk set is empty.
    pub fn renderable_visible_set_is_empty(&self) -> bool {
        !self.has_renderable_visible_chunks()
    }

    /// Returns true when the pending visible chunk set is empty.
    pub fn pending_visible_set_is_empty(&self) -> bool {
        !self.has_pending_visible_chunks()
    }

    /// Diagnostic summary string for renderer logging.
    pub fn render_diagnostic_summary(&self) -> String {
        let mut lod_counts = [0usize; (MAX_LOD_LEVEL as usize) + 1];
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            let lod = chunk.lod_level.min(MAX_LOD_LEVEL) as usize;
            lod_counts[lod] += 1;
        }

        format!(
            "chunks total={} visible={} renderable={} pending={} tris={} verts={} lods={:?}",
            self.total_chunk_count(),
            self.get_visible_chunks().len(),
            self.renderable_chunk_count(),
            self.pending_visible_chunk_count(),
            self.visible_triangle_count(),
            self.visible_vertex_count(),
            lod_counts,
        )
    }

    /// Generate a concise chunk-id list for diagnostics.
    pub fn renderable_visible_chunk_ids(&self) -> Vec<ChunkId> {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .map(|chunk| chunk.id)
            .collect()
    }

    /// Returns true when chunk geometry revisions are monotonically non-zero for visible chunks.
    pub fn visible_chunk_revisions_valid(&self) -> bool {
        self.chunks
            .values()
            .filter(|chunk| {
                chunk.visible && !chunk.vertices.is_empty() && !chunk.indices.is_empty()
            })
            .all(|chunk| chunk.geometry_revision > 0)
    }

    /// Render-time sanity check used by diagnostics.
    pub fn validate_visible_chunk_geometry(&self) -> TerrainResult<()> {
        for chunk in self.chunks.values().filter(|chunk| chunk.visible) {
            if chunk.vertices.is_empty() || chunk.indices.is_empty() {
                continue;
            }
            if chunk.indices.len() % 3 != 0 {
                return Err(TerrainError::InvalidData(format!(
                    "Chunk {} has non-triangle index count {}",
                    chunk.id,
                    chunk.indices.len()
                )));
            }
        }
        Ok(())
    }

    fn populate_chunk_from_heightmap(chunk: &mut TerrainChunk, heightmap: &HeightMap) {
        chunk.view_dirty = true;
        let half_size = chunk.size * 0.5;
        let border = heightmap.border_size as f32;
        let map_min = -border * heightmap.scale;
        let map_max_x = (heightmap.width.saturating_sub(1) as f32 - border) * heightmap.scale;
        let map_max_z = (heightmap.height.saturating_sub(1) as f32 - border) * heightmap.scale;

        let min_world_x = (chunk.position.x - half_size).clamp(map_min, map_max_x);
        let max_world_x = (chunk.position.x + half_size).clamp(map_min, map_max_x);
        let min_world_z = (chunk.position.z - half_size).clamp(map_min, map_max_z);
        let max_world_z = (chunk.position.z + half_size).clamp(map_min, map_max_z);

        let step_x = heightmap.scale;
        let step_z = heightmap.scale;
        let span_x = (max_world_x - min_world_x).max(step_x);
        let span_z = (max_world_z - min_world_z).max(step_z);

        let samples_x = ((span_x / step_x).ceil() as usize).max(1) + 1;
        let samples_z = ((span_z / step_z).ceil() as usize).max(1) + 1;

        chunk.heights = vec![vec![0.0; samples_x]; samples_z];
        // Cell-aligned chunks sample the height map exactly at its grid.
        let to_index = |world: f32| world / heightmap.scale + border;
        let aligned = |world: f32| (to_index(world) - to_index(world).round()).abs() < 1e-3;
        let cell_index = |world_x: f32, world_z: f32| {
            (aligned(world_x) && aligned(world_z)).then(|| {
                (
                    to_index(world_x).round().max(0.0) as u32,
                    to_index(world_z).round().max(0.0) as u32,
                )
            })
        };

        let mut min_height = f32::INFINITY;
        let mut max_height = f32::NEG_INFINITY;

        for (row_index, row) in chunk.heights.iter_mut().enumerate() {
            let t_z = if samples_z <= 1 {
                0.0
            } else {
                row_index as f32 / (samples_z as f32 - 1.0)
            };
            let world_z = min_world_z + t_z * (max_world_z - min_world_z);

            for (col_index, sample) in row.iter_mut().enumerate() {
                let t_x = if samples_x <= 1 {
                    0.0
                } else {
                    col_index as f32 / (samples_x as f32 - 1.0)
                };
                let world_x = min_world_x + t_x * (max_world_x - min_world_x);

                let height = match cell_index(world_x, world_z) {
                    Some((ix, iz)) => heightmap.world_height_at_index(ix, iz),
                    None => heightmap.get_height_at(world_x, world_z),
                };
                *sample = height;
                min_height = min_height.min(height);
                max_height = max_height.max(height);
            }
        }

        if !min_height.is_finite() || !max_height.is_finite() {
            min_height = 0.0;
            max_height = 0.0;
        }

        // C++ HeightMapRenderObjClass normals: central differences over
        // 2 * MAP_XY_FACTOR, neighbours clamped to the map, read across chunk
        // edges so adjacent chunks light their shared vertices identically.
        chunk.sample_normals.clear();
        let corner = cell_index(min_world_x, min_world_z);
        if let Some((ix0, iz0)) = corner {
            let last_x = heightmap.width.saturating_sub(1);
            let last_z = heightmap.height.saturating_sub(1);
            chunk.sample_normals.reserve(samples_x * samples_z);
            for row in 0..samples_z as u32 {
                for col in 0..samples_x as u32 {
                    let (ix, iz) = ((ix0 + col).min(last_x), (iz0 + row).min(last_z));
                    chunk
                        .sample_normals
                        .push(heightmap.render_normal_at_sample(ix, iz));
                }
            }
        }

        chunk.bounds.min.x = min_world_x;
        chunk.bounds.max.x = max_world_x;
        chunk.bounds.min.z = min_world_z;
        chunk.bounds.max.z = max_world_z;
        chunk.bounds.min.y = min_height;
        chunk.bounds.max.y = max_height;
        chunk.dirty = true;
    }

    /// Create chunks for terrain region
    pub fn create_chunks_for_region(
        &mut self,
        min_pos: Vec3,
        max_pos: Vec3,
        chunk_size: f32,
    ) -> TerrainResult<()> {
        self.grid_origin = Vec2::new(min_pos.x, min_pos.z);
        self.chunk_world_size = chunk_size.max(f32::EPSILON);
        let extent_x = (max_pos.x - min_pos.x).max(chunk_size);
        let extent_z = (max_pos.z - min_pos.z).max(chunk_size);
        let chunks_x = (extent_x / chunk_size).ceil() as i32;
        let chunks_z = (extent_z / chunk_size).ceil() as i32;

        for z in 0..chunks_z {
            for x in 0..chunks_x {
                let chunk_pos = Vec3::new(
                    min_pos.x + (x as f32 + 0.5) * chunk_size,
                    0.0,
                    min_pos.z + (z as f32 + 0.5) * chunk_size,
                );

                let chunk = TerrainChunk::new(self.next_chunk_id, chunk_pos, chunk_size);

                self.spatial_grid.insert((x, z), self.next_chunk_id);
                self.chunks.insert(self.next_chunk_id, chunk);
                self.next_chunk_id += 1;
            }
        }

        self.stats.total_chunks = self.chunks.len() as u32;
        Ok(())
    }

    /// Get chunk by world position
    pub fn get_chunk_at_position(&self, position: &Vec3) -> Option<&TerrainChunk> {
        // Convert world position to grid coordinates
        let chunk_size = self.chunk_world_size;
        let grid_x = ((position.x - self.grid_origin.x) / chunk_size).floor() as i32;
        let grid_z = ((position.z - self.grid_origin.y) / chunk_size).floor() as i32;

        if let Some(&chunk_id) = self.spatial_grid.get(&(grid_x, grid_z)) {
            self.chunks.get(&chunk_id).filter(|chunk| {
                (chunk.bounds.min.x..=chunk.bounds.max.x).contains(&position.x)
                    && (chunk.bounds.min.z..=chunk.bounds.max.z).contains(&position.z)
            })
        } else {
            None
        }
    }

    /// Get mutable chunk by world position
    pub fn get_chunk_at_position_mut(&mut self, position: &Vec3) -> Option<&mut TerrainChunk> {
        let chunk_size = self.chunk_world_size;
        let grid_x = ((position.x - self.grid_origin.x) / chunk_size).floor() as i32;
        let grid_z = ((position.z - self.grid_origin.y) / chunk_size).floor() as i32;

        let chunk_id = self.spatial_grid.get(&(grid_x, grid_z))?;
        let chunk = self.chunks.get_mut(chunk_id).filter(|chunk| {
            (chunk.bounds.min.x..=chunk.bounds.max.x).contains(&position.x)
                && (chunk.bounds.min.z..=chunk.bounds.max.z).contains(&position.z)
        })?;
        chunk.baked_light_revision = None;
        chunk.light_bounds = None;
        chunk.light_mode = None;
        chunk.view_dirty = true;
        Some(chunk)
    }

    /// Update all chunks for the current frame using the stored camera state.
    pub fn update(&mut self) -> TerrainResult<()> {
        self.update_with_dynamic_lights(&[])
    }

    /// Update using the light scene of the game driving this terrain.
    pub fn update_with_dynamic_lights(
        &mut self,
        scene_lights: &[DisplayDynamicLight],
    ) -> TerrainResult<()> {
        let start_time = Instant::now();

        let camera_position = self.camera_position;
        let view = self.view_frustum.view_matrix;
        let projection = self.view_frustum.projection_matrix;
        let inputs = ChunkViewInputs {
            camera: camera_position.to_array().map(f32::to_bits),
            view: view.to_cols_array().map(f32::to_bits),
            projection: projection.to_cols_array().map(f32::to_bits),
        };
        let view_changed = self.last_chunk_view.as_ref() != Some(&inputs);
        self.last_chunk_view = Some(inputs);
        // Fade counters and targets are consumed by the light scene. A bake
        // only observes the ordered lights' current values (HeightMap.cpp).
        if !same_terrain_lights(&self.dynamic_lights, scene_lights) {
            self.dynamic_lights.clear();
            self.dynamic_lights.extend_from_slice(scene_lights);
            self.dynamic_light_revision = self.dynamic_light_revision.wrapping_add(1);
        }
        let light_revision = Some(self.dynamic_light_revision);
        let lights_active = scene_lights.iter().any(|light| light.enabled);

        self.stats.visible_chunks = 0;
        self.stats.rendered_chunks = 0;

        let view_projection = projection * view;
        let fallback_camera_position = view.inverse().transform_point3(Vec3::ZERO);
        let work_count = self
            .chunks
            .values()
            .filter(|chunk| {
                chunk.dirty
                    || (chunk.baked_light_revision != light_revision
                        && !chunk.vertices.is_empty()
                        && (lights_active || chunk.dynamic_lit))
            })
            .take(2)
            .count();

        // Steady frames usually have no chunk baking to do. Keep those on the
        // original serial lane rather than paying fan-out/result allocation
        // for a visibility-only pass.
        if work_count < 2 {
            for chunk in self.chunks.values_mut() {
                if view_changed || chunk.view_dirty {
                    let old_lod = chunk.lod_level;
                    chunk.update_lod(&camera_position, &self.config);
                    if old_lod != chunk.lod_level {
                        self.stats.lod_transitions += 1;
                    }
                    chunk.visible =
                        chunk.is_visible_in(view_projection, || fallback_camera_position);
                    chunk.view_dirty = false;
                }
                if chunk.visible {
                    self.stats.visible_chunks += 1;
                }

                let lighting_stale = chunk.baked_light_revision != light_revision
                    && !chunk.vertices.is_empty()
                    && (lights_active || chunk.dynamic_lit);
                if !chunk.dirty && !lighting_stale {
                    continue;
                }
                // Frustum rejection still admits dirty or relit chunks near the look-at.
                if !chunk.visible {
                    let cx = (chunk.bounds.min.x + chunk.bounds.max.x) * 0.5;
                    let cz = (chunk.bounds.min.z + chunk.bounds.max.z) * 0.5;
                    let dx = cx - camera_position.x;
                    let dz = cz - camera_position.z;
                    if dx * dx + dz * dz > 512.0 * 512.0 {
                        continue;
                    }
                }
                if chunk.dirty {
                    if let Err(error) = chunk
                        .generate_cell_geometry_with_lights(scene_lights, &self.static_lighting)
                    {
                        log::warn!(
                            "Failed to generate geometry for chunk {}: {}",
                            chunk.id,
                            error
                        );
                    } else {
                        chunk.light_bounds = ChunkLightBounds::new(&chunk.vertices);
                        chunk.light_mode = Some(ChunkLightMode::for_scene(
                            chunk.light_bounds.as_ref(),
                            scene_lights,
                        ));
                        chunk.baked_light_revision = light_revision;
                        self.stats.geometry_updates += 1;
                    }
                } else {
                    chunk.apply_managed_lights(scene_lights, lights_active);
                    chunk.baked_light_revision = light_revision;
                }
            }
            self.stats.rendered_chunks = self.stats.visible_chunks;
            self.stats.update_time = start_time.elapsed();
            return Ok(());
        }

        // Chunk meshes are independent CPU derivations from already-populated
        // height samples plus the immutable light scene. Fan that bake out
        // when several chunks need it; all manager statistics and diagnostics
        // are folded back on the driving thread in chunk-id order so admission
        // remains deterministic.
        let config = self.config.clone();
        let static_lighting = self.static_lighting.clone();
        let mut outcomes: Vec<(ChunkId, bool, bool, bool, Option<String>)> = self
            .chunks
            .par_iter_mut()
            .map(|(_, chunk)| {
                let mut lod_transition = false;
                if view_changed || chunk.view_dirty {
                    let old_lod = chunk.lod_level;
                    chunk.update_lod(&camera_position, &config);
                    lod_transition = old_lod != chunk.lod_level;
                    chunk.visible = chunk.is_visible_in(view_projection, || fallback_camera_position);
                    chunk.view_dirty = false;
                }

                let lighting_stale = chunk.baked_light_revision != light_revision
                    && !chunk.vertices.is_empty()
                    && (lights_active || chunk.dynamic_lit);
                let mut geometry_update = false;
                let mut warning = None;
                if chunk.dirty || lighting_stale {
                    // Frustum rejection still admits dirty or relit chunks near the look-at.
                    let near_camera = if chunk.visible {
                        true
                    } else {
                        let cx = (chunk.bounds.min.x + chunk.bounds.max.x) * 0.5;
                        let cz = (chunk.bounds.min.z + chunk.bounds.max.z) * 0.5;
                        let dx = cx - camera_position.x;
                        let dz = cz - camera_position.z;
                        dx * dx + dz * dz <= 512.0 * 512.0
                    };
                    if near_camera {
                        if chunk.dirty {
                            match chunk.generate_cell_geometry_with_lights(
                                scene_lights,
                                &static_lighting,
                            ) {
                                Err(error) => {
                                    warning = Some(format!(
                                        "Failed to generate geometry for chunk {}: {}",
                                        chunk.id, error
                                    ));
                                }
                                Ok(()) => {
                                    // Only manager-built geometry can retain bounds. Public
                                    // mutable chunk access may change vertices directly.
                                    chunk.light_bounds = ChunkLightBounds::new(&chunk.vertices);
                                    chunk.light_mode = Some(ChunkLightMode::for_scene(
                                        chunk.light_bounds.as_ref(),
                                        scene_lights,
                                    ));
                                    chunk.baked_light_revision = light_revision;
                                    geometry_update = true;
                                }
                            }
                        } else {
                            chunk.apply_managed_lights(scene_lights, lights_active);
                            chunk.baked_light_revision = light_revision;
                        }
                    }
                }

                (
                    chunk.id,
                    chunk.visible,
                    lod_transition,
                    geometry_update,
                    warning,
                )
            })
            .collect();
        outcomes.sort_unstable_by_key(|(id, _, _, _, _)| *id);
        for (_, visible, lod_transition, geometry_update, warning) in outcomes {
            if visible {
                self.stats.visible_chunks += 1;
            }
            if lod_transition {
                self.stats.lod_transitions += 1;
            }
            if geometry_update {
                self.stats.geometry_updates += 1;
            }
            if let Some(warning) = warning {
                log::warn!("{warning}");
            }
        }

        self.stats.rendered_chunks = self.stats.visible_chunks;
        self.stats.update_time = start_time.elapsed();
        Ok(())
    }

    /// Get all visible chunks for rendering
    pub fn get_visible_chunks(&self) -> Vec<&TerrainChunk> {
        self.chunks.values().filter(|chunk| chunk.visible).collect()
    }

    /// Returns true if a chunk with the specified identifier exists.
    pub fn has_chunk(&self, id: ChunkId) -> bool {
        self.chunks.contains_key(&id)
    }

    /// Retrieve a chunk by identifier.
    pub fn get_chunk(&self, id: ChunkId) -> Option<&TerrainChunk> {
        self.chunks.get(&id)
    }

    /// Apply terrain modification to affected chunks
    pub fn apply_modification(&mut self, modification: &TerrainModification) -> TerrainResult<()> {
        let position = match modification {
            TerrainModification::Raise { position, .. }
            | TerrainModification::Lower { position, .. }
            | TerrainModification::Flatten { position, .. }
            | TerrainModification::CreateCrater { position, .. }
            | TerrainModification::Smooth { position, .. } => *position,
        };

        let radius = match modification {
            TerrainModification::Raise { radius, .. }
            | TerrainModification::Lower { radius, .. }
            | TerrainModification::Flatten { radius, .. }
            | TerrainModification::CreateCrater { radius, .. }
            | TerrainModification::Smooth { radius, .. } => *radius,
        };

        // Find all chunks that might be affected
        let affected_chunks: Vec<ChunkId> = self
            .chunks
            .values()
            .filter(|chunk| {
                let distance = chunk.position.distance(position);
                distance <= radius + chunk.size / 2.0
            })
            .map(|chunk| chunk.id)
            .collect();

        // Apply modification to each affected chunk
        for chunk_id in affected_chunks {
            if let Some(chunk) = self.chunks.get_mut(&chunk_id) {
                chunk.apply_modification(modification)?;
            }
        }

        Ok(())
    }

    /// Get performance statistics
    pub fn get_stats(&self) -> &ChunkManagerStats {
        &self.stats
    }

    /// Clear all chunks
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.spatial_grid.clear();
        self.dynamic_lights.clear();
        self.dynamic_light_revision = 0;
        self.grid_origin = Vec2::ZERO;
        self.next_chunk_id = 1;
        self.stats = ChunkManagerStats::default();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bordered_heightmap_chunks_cover_authored_samples_without_edge_overhang() {
        crate::test_support::ensure_ambient_host();
        // C++ HeightMap.cpp converts every full-map sample i to
        // (i - border) * MAP_XY_FACTOR. The playable world is only the
        // interior; the renderer still has geometry for the authored border.
        let mut heightmap = HeightMap::new(24, 24, 255.0, 10.0);
        heightmap.border_size = 2;
        heightmap.set_height_at_index(0, 0, 1.0);
        heightmap.set_height_at_index(23, 23, 0.5);
        let config = TerrainConfig {
            world_size: (200.0, 200.0),
            chunk_size: 64,
            ..TerrainConfig::default()
        };
        let mut manager = ChunkManager::with_config(config.clone());
        manager.load_heightmap(&heightmap, &config).unwrap();

        assert!(
            manager
                .get_chunk_at_position(&Vec3::new(-10.0, 0.0, -10.0))
                .is_some()
        );
        assert!(
            manager
                .get_chunk_at_position(&Vec3::new(205.0, 0.0, 205.0))
                .is_some()
        );
        assert!(
            manager
                .get_chunk_at_position(&Vec3::new(211.0, 0.0, 211.0))
                .is_none()
        );
        let southwest = manager
            .get_chunk_at_position(&Vec3::new(-20.0, 0.0, -20.0))
            .unwrap();
        assert!((southwest.heights[0][0] - 255.0).abs() < 0.001);
        let northeast = manager
            .get_chunk_at_position(&Vec3::new(210.0, 0.0, 210.0))
            .unwrap();
        assert!((northeast.heights.last().unwrap().last().unwrap() - 127.5).abs() < 0.001);

        for chunk in manager.chunks.values_mut() {
            chunk.generate_geometry(3).unwrap();
            for vertex in &chunk.vertices {
                let position = vertex.position();
                assert!(
                    (-20.0..=210.0).contains(&position.x),
                    "vertex x={}",
                    position.x
                );
                assert!(
                    (-20.0..=210.0).contains(&position.z),
                    "vertex z={}",
                    position.z
                );
            }
        }
    }

    #[test]
    fn test_chunk_creation() {
        crate::test_support::ensure_ambient_host();
        let chunk = TerrainChunk::new(1, Vec3::new(0.0, 0.0, 0.0), 64.0);
        assert_eq!(chunk.id, 1);
        assert_eq!(chunk.size, 64.0);
        assert!(chunk.dirty);
        assert!(!chunk.visible);
    }

    #[test]
    fn frustum_culling_keeps_the_clip_volume_and_camera_fallback() {
        let frustum = ViewFrustum::default();
        let crossing = TerrainChunk::new(0, Vec3::new(-8.0, 0.0, -8.0), 16.0);
        assert!(crossing.is_visible_in(
            frustum.projection_matrix * frustum.view_matrix,
            || panic!("a box that crosses the clip volume needs no camera fallback"),
        ));

        let nearby = TerrainChunk::new(1, Vec3::new(300.0, 0.0, 200.0), 32.0);
        let distant = TerrainChunk::new(2, Vec3::new(1024.0, 0.0, 960.0), 32.0);
        assert!(nearby.is_visible(&frustum));
        assert!(!distant.is_visible(&frustum));
    }

    #[test]
    fn test_chunk_bounds() {
        crate::test_support::ensure_ambient_host();
        let bounds = ChunkBounds {
            min: Vec3::new(-10.0, -5.0, -10.0),
            max: Vec3::new(10.0, 5.0, 10.0),
        };

        assert!(bounds.contains_point(&Vec3::new(0.0, 0.0, 0.0)));
        assert!(!bounds.contains_point(&Vec3::new(15.0, 0.0, 0.0)));
    }

    #[test]
    fn test_chunk_manager_creation() {
        crate::test_support::ensure_ambient_host();
        let config = TerrainConfig::default();
        let manager = ChunkManager::with_config(config);
        assert_eq!(manager.chunks.len(), 0);
        assert_eq!(manager.next_chunk_id, 1);
    }

    #[test]
    fn test_chunk_region_creation() {
        crate::test_support::ensure_ambient_host();
        let config = TerrainConfig::default();
        let mut manager = ChunkManager::with_config(config);

        let result = manager.create_chunks_for_region(
            Vec3::new(-64.0, 0.0, -64.0),
            Vec3::new(64.0, 0.0, 64.0),
            64.0,
        );

        assert!(result.is_ok());
        assert_eq!(manager.chunks.len(), 4); // 2x2 grid
    }

    #[test]
    fn test_lod_calculation() {
        crate::test_support::ensure_ambient_host();
        let mut chunk = TerrainChunk::new(1, Vec3::new(0.0, 0.0, 0.0), 64.0);
        let config = TerrainConfig::default();

        // Close camera - should be LOD 0
        chunk.update_lod(&Vec3::new(25.0, 0.0, 0.0), &config);
        assert_eq!(chunk.lod_level, 0);

        chunk.update_lod(&Vec3::new(250.0, 0.0, 0.0), &config);
        assert_eq!(chunk.lod_level, 1);

        chunk.update_lod(&Vec3::new(500.0, 0.0, 0.0), &config);
        assert_eq!(chunk.lod_level, 2);

        // Very distant camera - should be coarsest LOD
        chunk.update_lod(&Vec3::new(1500.0, 0.0, 0.0), &config);
        assert_eq!(chunk.lod_level, 4);
    }

    #[test]
    fn generate_geometry_uses_p0_p2_split_like_cpp_heightmap() {
        let mut chunk = TerrainChunk::new(1, Vec3::new(32.0, 0.0, 32.0), 64.0);
        chunk.heights = vec![vec![0.0, 10.0], vec![20.0, 30.0]];

        chunk.generate_geometry(4).unwrap();

        let center = &chunk.vertices[5];
        let center_height = center.position().y;
        assert!(
            center_height > 10.0 && center_height < 20.0,
            "center vertex should interpolate chunk heights, got {center_height}"
        );
        assert_eq!(chunk.indices.len(), 3 * 3 * 2 * 3);
        assert_eq!(chunk.indices[0], 0);
        assert_eq!(chunk.indices[1], 1);
        assert_eq!(chunk.indices[2], 5);
        assert_eq!(chunk.indices[3], 0);
        assert_eq!(chunk.indices[4], 5);
        assert_eq!(chunk.indices[5], 4);
        let upper = chunk.sample_height_bilinear(0.25, 0.75);
        assert!(
            (upper - 17.5).abs() < 0.01,
            "upper triangle p0-p2 plane, got {upper}"
        );

        let last_col_top = chunk.vertices[3].position().y;
        assert!(
            (last_col_top - 10.0).abs() < 0.001,
            "top-right corner should preserve corner height, got {last_col_top}"
        );
    }

    #[test]
    fn terrain_normal_uses_source_sample_spacing_across_mesh_lods() {
        crate::test_support::ensure_ambient_host();
        // C++ HeightMap.cpp builds its normal vectors from neighboring map
        // samples separated by MAP_XY_FACTOR. The output should not steepen
        // when the chunk mesh changes from 17 to 65 vertices during zoom.
        let mut chunk = TerrainChunk::new(1, Vec3::new(32.0, 0.0, 32.0), 64.0);
        let sample_step = 64.0 / 7.0;
        chunk.heights = (0..8)
            .map(|z| vec![z as f32 * sample_step * 0.2; 8])
            .collect();
        let expected = Vec3::new(0.0, 1.0, -0.2).normalize();

        for resolution in [17, 65] {
            chunk.generate_geometry(resolution).unwrap();
            let center = (resolution / 2 * resolution + resolution / 2) as usize;
            let normal = Vec3::from_array(chunk.vertices[center].normal);
            assert!(
                normal.distance(expected) < 0.02,
                "resolution {resolution} normal {normal:?} differs from source slope {expected:?}"
            );
        }
    }

    #[test]
    fn generate_geometry_bakes_do_the_dynamic_light_into_vertex_color() {
        crate::test_support::ensure_ambient_host();
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene, do_the_dynamic_light};
        let mut scene = DisplayLightScene::default();
        assert!(scene.create_pulse(DisplayLightPulse {
            pos: [0.0, 0.0, 0.0],
            color: [1.0, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 80.0,
            increase_frames: 0,
            decay_frames: 0,
        }));

        let mut chunk = TerrainChunk::new(1, Vec3::new(0.0, 0.0, 0.0), 32.0);
        chunk.heights = vec![vec![0.0, 0.0], vec![0.0, 0.0]];
        chunk.generate_geometry(3).unwrap();
        assert!(!chunk.vertices.is_empty());
        // White global fill clamps added light; C++ vbMirror is sun-lit gray.
        for base in &mut chunk.base_colors {
            *base = [0.2, 0.2, 0.2, 1.0];
        }
        let lights = scene.lights();
        chunk.apply_dynamic_lights(lights);
        let v = &chunk.vertices[0];
        let expected = do_the_dynamic_light(
            [v.position[0], v.position[2], v.position[1]],
            [v.normal[0], v.normal[2], v.normal[1]],
            super::rgba_f32_to_bgra_u32([0.2, 0.2, 0.2, 1.0]),
            lights,
        );
        let expected_color = super::bgra_u32_to_rgba_f32(expected);
        for i in 0..4 {
            assert!(
                (v.color[i] - expected_color[i]).abs() < 1e-5,
                "vertex color[{i}]={} expected={}",
                v.color[i],
                expected_color[i]
            );
        }
        assert!(
            v.color[0] > v.color[1] + 0.05,
            "red pulse must raise R vs G from gray base, got {:?}",
            v.color
        );

        // Shipped wgpu FS must multiply sample by this baked color (no fake N·L).
        let shaded = TerrainChunk::modulate_terrain_sample_by_vb_color([1.0, 1.0, 1.0], v.color);
        assert!((shaded[0] - v.color[0]).abs() < 1e-5);
        assert!((shaded[1] - v.color[1]).abs() < 1e-5);
        assert!(shaded[0] > shaded[1] + 0.05);

        let shader = include_str!("../shaders/terrain.wgsl");
        assert!(
            shader.contains("out.color = vertex.color"),
            "terrain VS must pass baked doTheDynamicLight color"
        );
        assert!(
            shader.contains("final_color.rgb * in.color.rgb"),
            "terrain FS must modulate by vb.diffuse"
        );
        assert!(
            !shader.contains("light_dir = normalize(vec3<f32>(0.3, 0.7, 0.2))"),
            "terrain FS must not fake-N·L after HeightMap bake"
        );
        assert!(
            shader.contains("mode & 1") && shader.contains("mode & 2"),
            "terrain FS must gate cloud/noise on UseCloudMap/UseLightMap flags"
        );
        assert!(
            !shader.contains("final_color.rgb * cloud * noise"),
            "terrain FS must not multiply cloud+noise unconditionally"
        );
        assert!(
            !shader.contains("hash2(cloud_uv)") && !shader.contains("hash2(noise_uv"),
            "terrain FS must use smooth interpolated noise rather than per-pixel white noise"
        );
        assert!(
            shader.contains("smooth_fbm(cloud_uv)") && shader.contains("smooth_value_noise("),
            "terrain FS must sample smooth cloud/lightmap noise"
        );

        let sea_shader = include_str!("shaders/water_sea.wgsl");
        assert!(
            !sea_shader.contains("in.tex_coords * 0.25"),
            "sea water FS must not map per-tile UVs across the clamped reflection texture"
        );
        assert!(
            sea_shader.contains("in.world_position.xz") && sea_shader.contains("in.proj_clip"),
            "sea water FS must use seamless world-space ripples and screen-projected reflection"
        );
    }

    #[test]
    fn dynamic_light_expiry_restores_static_color_once_then_skips_quiet_frames() {
        crate::test_support::ensure_ambient_host();
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
        let mut scene = DisplayLightScene::default();

        let mut chunk = TerrainChunk::new(1, Vec3::ZERO, 32.0);
        chunk.heights = vec![vec![0.0; 2]; 2];
        chunk.generate_geometry(3).unwrap();
        for base in &mut chunk.base_colors {
            *base = [0.2, 0.2, 0.2, 1.0];
        }
        chunk.apply_dynamic_lights(&[]);
        let static_color = chunk.vertices[0].color;

        let mut manager = ChunkManager::with_config(TerrainConfig {
            lod_near_distance: 10_000.0,
            ..TerrainConfig::default()
        });
        manager.chunks.insert(chunk.id, chunk);
        assert!(scene.create_pulse(DisplayLightPulse {
            pos: [0.0, 0.0, 0.0],
            color: [1.0, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 80.0,
            increase_frames: 0,
            decay_frames: 0,
        }));

        manager.update_with_dynamic_lights(scene.lights()).unwrap();
        let lit_color = manager.get_chunk(1).unwrap().vertices[0].color;
        assert!(lit_color[0] > lit_color[1] + 0.05, "{lit_color:?}");

        scene.clear_lights();
        manager.set_camera(Vec3::new(5_000.0, 0.0, 5_000.0));
        manager.set_view_frustum(ViewFrustum {
            view_matrix: Mat4::from_translation(Vec3::new(-5_000.0, 0.0, -5_000.0)),
            ..ViewFrustum::default()
        });
        manager.update().unwrap();
        assert_eq!(manager.get_chunk(1).unwrap().vertices[0].color, lit_color);

        manager.set_camera(Vec3::ZERO);
        manager.set_view_frustum(ViewFrustum::default());
        manager.update().unwrap();
        assert_eq!(
            manager.get_chunk(1).unwrap().vertices[0].color,
            static_color
        );

        // A distinct value detects an unnecessary per-vertex repack on a
        // subsequent empty-light frame without relying on elapsed time.
        let sentinel = [0.123, 0.234, 0.345, 1.0];
        manager.chunks.get_mut(&1).unwrap().vertices[0].color = sentinel;
        manager.update().unwrap();
        assert_eq!(manager.get_chunk(1).unwrap().vertices[0].color, sentinel);
    }

    #[test]
    fn cached_chunk_view_refreshes_after_camera_and_config_changes() {
        let mut manager = ChunkManager::new();
        let min = Vec3::new(4_000.0, 0.0, 4_000.0);
        let max = min + Vec3::new(32.0, 0.0, 32.0);
        manager.create_chunks_for_region(min, max, 32.0).unwrap();
        let center = min + Vec3::new(16.0, 0.0, 16.0);
        manager.get_chunk_at_position_mut(&center).unwrap().heights = vec![vec![0.0; 2]; 2];

        manager.update().unwrap();
        assert!(!manager.get_chunk(1).unwrap().visible);
        manager.update().unwrap();
        assert!(!manager.get_chunk(1).unwrap().visible);

        manager.set_view_frustum(ViewFrustum {
            view_matrix: Mat4::from_translation(-center),
            ..ViewFrustum::default()
        });
        manager.set_camera(center + Vec3::new(3.0, 0.0, 0.0));
        manager.update().unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert!(chunk.visible);
        assert_eq!(chunk.camera_distance, 3.0);
        assert_eq!(chunk.lod_level, 0);

        let mut config = manager.config().clone();
        config.lod_near_distance = 0.0;
        config.lod_medium_distance = 0.0;
        config.lod_far_distance = 1.0;
        manager.set_config(config);
        manager.update().unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert_eq!(chunk.lod_level, 4);
    }

    #[test]
    fn managed_distant_pulses_keep_exact_cpu_colors_through_restore() {
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene};

        let mut manager = ChunkManager::new();
        manager.load_heightmap(&HeightMap::new(8, 8, 255.0, 10.0), &TerrainConfig::default()).unwrap();
        let mut scene = DisplayLightScene::default();
        assert!(scene.create_pulse(DisplayLightPulse {
            pos: [15.0, 15.0, 20.0],
            color: [0.4, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 40.0,
            increase_frames: 0,
            decay_frames: 0,
        }));
        let near = scene.lights().to_vec();
        let mut far = near.clone();
        far[0].pos[0] = 5_000.0;
        let mut farther = far.clone();
        farther[0].pos[1] = 5_000.0;
        for (lights, mode) in [
            (near.as_slice(), ChunkLightMode::PossiblyLit),
            (far.as_slice(), ChunkLightMode::Quantized),
            (farther.as_slice(), ChunkLightMode::Quantized),
            (near.as_slice(), ChunkLightMode::PossiblyLit),
            (&[][..], ChunkLightMode::Static),
        ] {
            manager.update_with_dynamic_lights(lights).unwrap();
            let chunk = manager.get_chunk(1).unwrap();
            assert_eq!(chunk.light_mode, Some(mode));
            let mut unculled = chunk.clone();
            unculled.apply_dynamic_lights(lights);
            for (cached, fresh) in chunk.vertices.iter().zip(unculled.vertices) {
                assert_eq!(cached.color.map(f32::to_bits), fresh.color.map(f32::to_bits));
            }
        }
    }

    #[test]
    fn cpu_light_bake_reuses_colors_until_lighting_or_geometry_changes() {
        crate::test_support::ensure_ambient_host();
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene};

        let mut manager = ChunkManager::with_config(TerrainConfig {
            lod_near_distance: 10_000.0,
            ..TerrainConfig::default()
        });
        manager
            .create_chunks_for_region(Vec3::ZERO, Vec3::new(32.0, 0.0, 32.0), 32.0)
            .unwrap();
        let center = Vec3::new(16.0, 0.0, 16.0);
        let mut scene = DisplayLightScene::default();
        assert!(scene.create_pulse(DisplayLightPulse {
            pos: [16.0, 16.0, 10.0],
            color: [0.25, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 80.0,
            increase_frames: 0,
            decay_frames: 0,
        }));
        let mut lights = scene.lights().to_vec();
        let gray = [0.2, 0.2, 0.2, 1.0];
        let chunk = manager.get_chunk_at_position_mut(&center).unwrap();
        chunk.heights = vec![vec![0.0; 2]; 2];
        chunk.generate_geometry(3).unwrap();
        chunk.base_colors.fill(gray);

        manager.update_with_dynamic_lights(&lights).unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        let lit = chunk.vertices[0].color;
        assert!(lit[0] > lit[1], "{lit:?}");
        let light_revision = chunk.baked_light_revision.unwrap();

        // Check that repeated updates skip the vertex walk, even when the
        // source light advances its clock without changing its current color.
        let sentinel = [0.125, 0.25, 0.375, 1.0];
        manager.chunks.get_mut(&1).unwrap().vertices[0].color = sentinel;
        manager.update_with_dynamic_lights(&lights).unwrap();
        lights[0].cur_decay_frames = 1;
        manager.update_with_dynamic_lights(&lights).unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert_eq!(chunk.vertices[0].color, sentinel);
        assert_eq!(chunk.baked_light_revision, Some(light_revision));

        // The public mutable accessor must invalidate the cached bake.
        manager.get_chunk_at_position_mut(&center).unwrap().base_colors[0] = [0.0; 4];
        manager.update_with_dynamic_lights(&lights).unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert_ne!(chunk.vertices[0].color, sentinel);
        assert_eq!(chunk.vertices[0].color[3], 0.0);
        assert_eq!(chunk.baked_light_revision, Some(light_revision));

        lights[0].color = [0.0, 0.0, 0.25];
        manager.update_with_dynamic_lights(&lights).unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert!(chunk.vertices[0].color[2] > chunk.vertices[0].color[0]);
        assert_ne!(chunk.baked_light_revision, Some(light_revision));

        let geometry_revision = chunk.geometry_revision;
        manager.get_chunk_at_position_mut(&center).unwrap().dirty = true;
        manager.update_with_dynamic_lights(&lights).unwrap();
        let chunk = manager.get_chunk(1).unwrap();
        assert!(chunk.geometry_revision > geometry_revision);
        assert_eq!(chunk.baked_light_revision, Some(manager.dynamic_light_revision));
        let mut freshly_baked = chunk.clone();
        freshly_baked.apply_dynamic_lights(&lights);
        for (cached, fresh) in chunk.vertices.iter().zip(freshly_baked.vertices) {
            assert_eq!(cached.color, fresh.color);
        }
    }

    #[test]
    fn load_heightmap_preserves_exact_edge_samples_for_render_chunks() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(4, 4, 100.0, 1.0);
        heightmap.set_height_at_index(3, 0, 0.25);
        heightmap.set_height_at_index(0, 3, 0.5);
        heightmap.set_height_at_index(3, 3, 0.75);

        let config = TerrainConfig {
            world_size: (3.0, 3.0),
            chunk_size: 3,
            ..Default::default()
        };
        let mut manager = ChunkManager::with_config(config.clone());
        manager.load_heightmap(&heightmap, &config).unwrap();

        let chunk = manager.get_chunk(1).unwrap();
        let top_right = *chunk.heights.first().and_then(|row| row.last()).unwrap();
        let bottom_left = chunk
            .heights
            .last()
            .and_then(|row| row.first())
            .copied()
            .unwrap();
        let bottom_right = chunk
            .heights
            .last()
            .and_then(|row| row.last())
            .copied()
            .unwrap();

        assert!((top_right - 25.0).abs() < 0.001);
        assert!((bottom_left - 50.0).abs() < 0.001);
        assert!((bottom_right - 75.0).abs() < 0.001);
    }
}
