//! Heightmap-draped decal tessellation, batch grouping, and GPU submission.

use bytemuck::{Pod, Zeroable};

use super::super::decals::DecalRenderItem;
use super::draw::begin_load_pass;
use super::{ParticleRenderer, ParticleUniforms};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct DecalVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    pub uv: [f32; 2],
}

/// Terrain-height observation supplied by the receiving visual world for one
/// CPU decal preparation pass. The fallback remains the legacy active-world
/// compatibility lookup for ownerless harnesses only.
pub type ParticleGroundHeight<'a> = dyn Fn(f32, f32) -> Option<f32> + 'a;

pub(super) const SHADOW_DECAL_TYPE: u32 = 0x0000_0001;
pub(super) const SHADOW_ADDITIVE_DECAL_TYPE: u32 = 0x0000_0040;
const SHADOW_PROJECTION_TYPE: u32 = 0x0000_0004;
/// C++ `MAP_XY_FACTOR` (10.0 world units per heightmap cell, `W3DProjectedShadow.cpp:1006-1055`).
const DECAL_HEIGHTMAP_CELL_SIZE: f32 = 10.0;
const DECAL_DRAPE_MIN_GRID: usize = 1;
const DECAL_DRAPE_MAX_GRID: usize = 64;
const DECAL_DRAPE_DEFAULT_VERTEX_RESERVE: usize = 16 * 6;
pub(super) const DECAL_HEIGHT_LIFT: f32 = 0.15;

pub(super) struct DecalLattice {
    pub(super) cells_x: usize,
    pub(super) cells_y: usize,
    pub(super) vertices: Vec<DecalVertex>,
}

/// C++ flushDecals is an ordered texture/type boundary, not a global bin.
/// Only the immediately preceding compatible batch can absorb vertices.
pub(super) fn decal_batch_vertices(
    groups: &mut Vec<(String, u32, Vec<DecalVertex>)>,
    key: (String, u32),
) -> &mut Vec<DecalVertex> {
    if groups
        .last()
        .is_none_or(|(texture, kind, _)| texture != &key.0 || *kind != key.1)
    {
        groups.push((
            key.0,
            key.1,
            Vec::with_capacity(DECAL_DRAPE_DEFAULT_VERTEX_RESERVE),
        ));
    }
    &mut groups.last_mut().expect("active decal batch").2
}

fn decal_half_extents(decal: &DecalRenderItem) -> (f32, f32) {
    let hx = if decal.size_x > 0.0 {
        decal.size_x
    } else {
        decal.size
    } * 0.5;
    let hy = if decal.size_y > 0.0 {
        decal.size_y
    } else {
        decal.size
    } * 0.5;
    (hx.max(0.0), hy.max(0.0))
}

fn sample_decal_ground_z(
    x: f32,
    y: f32,
    fallback: f32,
    ground_height: Option<&ParticleGroundHeight<'_>>,
) -> f32 {
    if let Some(ground_height) = ground_height {
        return ground_height(x, y)
            .filter(|height| height.is_finite())
            .unwrap_or(fallback);
    }
    gamelogic::helpers::TheTerrainLogic::get()
        .map(|terrain| terrain.get_ground_height(x, y, None))
        .filter(|height| height.is_finite())
        .unwrap_or(fallback)
}

pub(super) fn build_decal_lattice(
    decal: &DecalRenderItem,
    ground_height: Option<&ParticleGroundHeight<'_>>,
) -> Option<DecalLattice> {
    let (half_x, half_y) = decal_half_extents(decal);
    if half_x <= 0.0 || half_y <= 0.0 {
        return None;
    }
    // C++ W3DProjectedShadow.cpp:1006-1055 tessellates the footprint per
    // heightmap cell (MAP_XY_FACTOR = 10.0) so large decals drape across slopes.
    let cells_x = ((half_x * 2.0) / DECAL_HEIGHTMAP_CELL_SIZE)
        .ceil()
        .clamp(DECAL_DRAPE_MIN_GRID as f32, DECAL_DRAPE_MAX_GRID as f32) as usize;
    let cells_y = ((half_y * 2.0) / DECAL_HEIGHTMAP_CELL_SIZE)
        .ceil()
        .clamp(DECAL_DRAPE_MIN_GRID as f32, DECAL_DRAPE_MAX_GRID as f32) as usize;
    let points_x = cells_x + 1;
    let points_y = cells_y + 1;
    let sin_r = decal.rotation.sin();
    let cos_r = decal.rotation.cos();
    let base = decal.position;
    let color = decal.color;
    let mut vertices = Vec::with_capacity(points_x * points_y);
    // Adjacent cells share the same world position, height and UV at each corner.
    for iy in 0..points_y {
        let v = iy as f32 / cells_y as f32;
        let ly = -half_y + v * half_y * 2.0;
        for ix in 0..points_x {
            let u = ix as f32 / cells_x as f32;
            let lx = -half_x + u * half_x * 2.0;
            let rot_x = lx * cos_r - ly * sin_r;
            let rot_y = lx * sin_r + ly * cos_r;
            let wx = base.x + rot_x;
            let wy = base.y + rot_y;
            let ground_z = sample_decal_ground_z(wx, wy, base.z, ground_height);
            // C++ W3DProjectedShadow.cpp:819-823, 1018-1055:
            // non-ground objects clamp every vertex to max(terrainHeight, layerHeight);
            // ground decals add a small terrain lift.
            let wz = match decal.layer_height {
                Some(layer_height) if layer_height.is_finite() && layer_height != 0.0 => {
                    ground_z.max(layer_height)
                }
                _ => ground_z + DECAL_HEIGHT_LIFT,
            };
            vertices.push(DecalVertex {
                position: [wx, wy, wz],
                color,
                uv: [u + decal.uv_offset[0], v + decal.uv_offset[1]],
            });
        }
    }
    Some(DecalLattice {
        cells_x,
        cells_y,
        vertices,
    })
}

fn append_draped_decal(vertices: &mut Vec<DecalVertex>, lattice: &DecalLattice) {
    let stride = lattice.cells_x + 1;
    vertices.reserve(lattice.cells_x * lattice.cells_y * 6);
    for iy in 0..lattice.cells_y {
        for ix in 0..lattice.cells_x {
            let top_left = lattice.vertices[iy * stride + ix];
            let top_right = lattice.vertices[iy * stride + ix + 1];
            let bottom_left = lattice.vertices[(iy + 1) * stride + ix];
            let bottom_right = lattice.vertices[(iy + 1) * stride + ix + 1];
            vertices.extend_from_slice(&[
                top_left,
                top_right,
                bottom_left,
                bottom_left,
                top_right,
                bottom_right,
            ]);
        }
    }
}

fn resolve_decal_texture_name(decal: &DecalRenderItem) -> String {
    if decal.texture_name.is_empty()
        || decal.texture_name.contains('.')
        || decal.shadow_type == SHADOW_PROJECTION_TYPE
    {
        decal.texture_name.clone()
    } else {
        format!("{}.tga", decal.texture_name)
    }
}

fn build_decal_batches(
    decals: &[DecalRenderItem],
    ground_height: Option<&ParticleGroundHeight<'_>>,
    mut ensure_texture: impl FnMut(&str),
) -> Vec<(String, u32, Vec<DecalVertex>)> {
    // C++ flushDecals batches by texture + ShadowType. Group the same way.
    let mut groups: Vec<(String, u32, Vec<DecalVertex>)> = Vec::new();
    for decal in decals {
        let Some(lattice) = build_decal_lattice(decal, ground_height) else {
            continue;
        };
        let texture_name = resolve_decal_texture_name(decal);
        if !texture_name.is_empty() {
            ensure_texture(&texture_name);
        }
        let key = (texture_name, decal.shadow_type);
        append_draped_decal(decal_batch_vertices(&mut groups, key), &lattice);
    }
    groups
}

impl ParticleRenderer {
    /// Draw `decals` in their own pass on `view` + `depth_view`.
    pub fn render_decals(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        decals: &[DecalRenderItem],
        uniforms: &ParticleUniforms,
    ) {
        self.render_decals_with_ground_height(encoder, view, depth_view, decals, uniforms, None);
    }

    /// Draw `decals` using the receiving world's terrain observation.
    pub fn render_decals_with_ground_height(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        decals: &[DecalRenderItem],
        uniforms: &ParticleUniforms,
        ground_height: Option<&ParticleGroundHeight<'_>>,
    ) {
        if decals.is_empty() {
            return;
        }
        let mut render_pass = begin_load_pass(encoder, "Decal Render Pass", view, depth_view);
        self.record_decals_with_ground_height(&mut render_pass, decals, uniforms, ground_height);
    }

    /// Draw `decals` into an open scene pass (C++ `flushDecals`).
    pub fn record_decals(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        decals: &[DecalRenderItem],
        uniforms: &ParticleUniforms,
    ) {
        self.record_decals_with_ground_height(render_pass, decals, uniforms, None);
    }

    /// Draw `decals` into an open scene pass using an explicit terrain observation.
    pub fn record_decals_with_ground_height(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        decals: &[DecalRenderItem],
        uniforms: &ParticleUniforms,
        ground_height: Option<&ParticleGroundHeight<'_>>,
    ) {
        if decals.is_empty() {
            return;
        }

        let groups = build_decal_batches(decals, ground_height, |name| {
            self.ensure_clamped_decal_texture(name);
        });
        if groups.is_empty() {
            return;
        }

        self.scene_view.write_raw_uniforms(&self.queue, uniforms);

        let start_time = crate::ClientInstant::now();
        for (texture_name, shadow_type, vertices) in groups {
            let vertex_buffer = self.geometry_ring.alloc(
                &self.device,
                &self.queue,
                bytemuck::cast_slice(&vertices),
            );
            {
                let pipeline = self.pipelines.select_decal(shadow_type);
                let bind_group = self.texture_bind_group_or_default(&texture_name);
                render_pass.set_pipeline(pipeline);
                render_pass.set_bind_group(0, &self.scene_view.uniform_bind_group, &[]);
                render_pass.set_bind_group(1, bind_group, &[]);
                render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                render_pass.draw(0..vertices.len() as u32, 0..1);
            }
            self.stats.draw_calls += 1;
            self.stats.particles_rendered += vertices.len();
        }
        self.stats.render_time_ms += start_time.elapsed().as_secs_f64() * 1000.0;
    }
}
