//! # GPU Particle Renderer
//!
//! Particle rendering with WGPU.
//! Supports all C++ particle shader modes: additive, alpha, alpha test, multiply.
//! Prepares ordered CPU particle batches and submits instanced GPU draws.

use bytemuck::{Pod, Zeroable};
use image::{DynamicImage, GenericImageView};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use wgpu::util::DeviceExt;

use super::decals::DecalRenderItem;
use super::particle_manager::*;
use super::particle_system::{Particle, ParticleSystem};
use super::weather_complete::WeatherParticle;
use crate::system::smudge::get_smudge_manager;
use glam::{Mat4, Vec2, Vec3};

#[path = "particle_render_frame.rs"]
mod prepared_frame;
pub use prepared_frame::ParticleRenderFrame;
pub use prepared_frame::{CollapseDust, COLLAPSE_DUST_SECONDS, collapse_jets, CrashBreakup, CRASH_BREAKUP_SECONDS};
pub use prepared_frame::{SlideSpray, SprayKind, slide_spray_puffs};

/// Material at the pickup point, retained for the lifetime of a drifting puff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RotorSurface {
    Water,
    Ground(crate::terrain::scorch_mesh::ImpactSurface),
}

/// C++ `W3DParticleSystemManager::MAX_POINTS_PER_GROUP`.
///
/// W3D builds and submits one point group per `ParticleSystem` in creation
/// order, with this fixed per-system cap.  It is deliberately not a global
/// renderer throughput limit: merging systems changes translucent blend order.
pub const MAX_PARTICLES_PER_BATCH: usize = 512;

/// C++ `SC_MUL_SPRITE`: SRCBLEND_ZERO, DSTBLEND_SRC_COLOR → dest * src.
pub fn particle_multiply_color_blend() -> wgpu::BlendComponent {
    wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::Src,
        operation: wgpu::BlendOperation::Add,
    }
}

/// A pass that loads and stores `view` + `depth_view`, for callers without a
/// shared scene pass.
fn begin_load_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
) -> wgpu::RenderPass<'e> {
    let load = wgpu::Operations {
        load: wgpu::LoadOp::Load,
        store: wgpu::StoreOp::Store,
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: load,
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        occlusion_query_set: None,
        timestamp_writes: None,
        multiview_mask: None,
    })
}

/// Particle vertex data for GPU (matches C++ billboard rendering)
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct ParticleVertex {
    /// World position
    pub position: [f32; 3],
    /// Size (width, height, 0, 0)
    pub size: [f32; 2],
    /// Color (RGBA)
    pub color: [f32; 4],
    /// UV coordinates (u_min, v_min, u_max, v_max)
    pub uv_rect: [f32; 4],
    /// Rotation angle in radians
    pub rotation: f32,
    /// Alpha value (for separate alpha control)
    pub alpha: f32,
    /// 1 = camera billboard (C++ shouldBillboard), 0 = world-XZ ground quad (Y-up host).
    pub billboard: f32,
    /// Normalized terrain distance at the center (w) and its gradient
    /// in particle space (xyz). A constant one keeps full coverage. Hot
    /// additive trails instead carry previous-endpoint RGB in xyz and
    /// reserve w for shared exposure.
    pub contact_plane: [f32; 4],
    /// Signed clearance below an overhead span, independent of the floor.
    pub ceiling_plane: [f32; 4],
}

impl Default for ParticleVertex {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            size: [1.0, 1.0],
            color: [1.0; 4],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            rotation: 0.0,
            alpha: 1.0,
            billboard: 1.0,
            contact_plane: [0., 0., 0., 1.],
            ceiling_plane: [0., 0., 0., 1.],
        }
    }
}

/// GPU uniform data for particle rendering
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct ParticleUniforms {
    /// View matrix
    pub view_matrix: [[f32; 4]; 4],
    /// Projection matrix  
    pub projection_matrix: [[f32; 4]; 4],
    /// Camera position
    pub camera_position: [f32; 3],
    /// Time for animation
    pub time: f32,
    /// Screen dimensions
    pub screen_size: [f32; 2],
    /// Particle count this frame
    pub particle_count: u32,
    /// Original effect positions use Z-up; native host positions use Y-up.
    pub source_z_up: u32,
}

// Only particle draws use the light tail. Decals and heat retain the camera ABI.
use crate::terrain::terrain_visual::SurfacePulses;
#[cfg(test)]
use crate::terrain::terrain_visual::ScatterLight;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ParticleViewUpload {
    camera: ParticleUniforms,
    lights: SurfacePulses,
}

impl Default for ParticleUniforms {
    fn default() -> Self {
        Self {
            view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            projection_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            camera_position: [0.0; 3],
            time: 0.0,
            screen_size: [1024.0, 768.0],
            particle_count: 0,
            source_z_up: 0,
        }
    }
}

/// Particle batch for rendering (groups particles by shader type and texture)
pub struct ParticleBatch {
    /// Shader type for this batch
    pub shader_type: ParticleShaderType,
    /// Texture name/path
    pub texture_name: String,
    /// Particle vertices
    pub vertices: Vec<ParticleVertex>,
    /// Needs buffer update
    pub dirty: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct DecalVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    pub uv: [f32; 2],
}

/// C++ flushDecals is an ordered texture/type boundary, not a global bin.
/// Only the immediately preceding compatible batch can absorb vertices.
fn decal_batch_vertices(
    groups: &mut Vec<(String, u32, Vec<DecalVertex>)>,
    key: (String, u32),
) -> &mut Vec<DecalVertex> {
    if groups
        .last()
        .is_none_or(|(texture, kind, _)| texture != &key.0 || *kind != key.1)
    {
        groups.push((key.0, key.1, Vec::with_capacity(DECAL_DRAPE_DEFAULT_VERTEX_RESERVE)));
    }
    &mut groups.last_mut().expect("active decal batch").2
}

const SHADOW_DECAL_TYPE: u32 = 0x0000_0001;
const SHADOW_ADDITIVE_DECAL_TYPE: u32 = 0x0000_0040;
const SHADOW_PROJECTION_TYPE: u32 = 0x0000_0004;
/// C++ `MAP_XY_FACTOR` (10.0 world units per heightmap cell, `W3DProjectedShadow.cpp:1006-1055`).
const DECAL_HEIGHTMAP_CELL_SIZE: f32 = 10.0;
const DECAL_DRAPE_MIN_GRID: usize = 1;
const DECAL_DRAPE_MAX_GRID: usize = 64;
const DECAL_DRAPE_DEFAULT_VERTEX_RESERVE: usize = 16 * 6;
struct DecalLattice {
    cells_x: usize,
    cells_y: usize,
    vertices: Vec<DecalVertex>,
}
const DECAL_HEIGHT_LIFT: f32 = 0.15;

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

/// Terrain-height observation supplied by the receiving visual world for one
/// CPU decal preparation pass. The fallback remains the legacy active-world
/// compatibility lookup for ownerless harnesses only.
pub type ParticleGroundHeight<'a> = dyn Fn(f32, f32) -> Option<f32> + 'a;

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

fn build_decal_lattice(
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

impl ParticleBatch {
    pub fn new(shader_type: ParticleShaderType, texture_name: String) -> Self {
        Self {
            shader_type,
            texture_name,
            vertices: Vec::with_capacity(MAX_PARTICLES_PER_BATCH),
            dirty: true,
        }
    }

    /// Add particle to batch
    pub fn add_particle(&mut self, particle: &Particle, system: &ParticleSystem) {
        if self.vertices.len() >= MAX_PARTICLES_PER_BATCH {
            return; // Batch full
        }

        let vertex = particle_billboard_vertex(particle, system);

        self.vertices.push(vertex);
        self.dirty = true;
    }

    /// C++ `StreakLineClass`: one ribbon through all live particles.
    pub fn add_streak_polyline(&mut self, system: &ParticleSystem) {
        append_streak_polyline(&mut self.vertices, system, false);
        self.dirty = true;
    }

    /// Compatibility adapter for a single point through the same volume group algorithm.
    pub fn add_volume_particle(
        &mut self,
        particle: &Particle,
        system: &ParticleSystem,
        camera_position: [f32; 3],
    ) {
        self.append_volume_group(&[particle], system, camera_position);
    }

    /// W3DParticleSys.cpp:224 caps SOURCE points before PointGroup expands layers.
    fn add_volume_system(&mut self, system: &ParticleSystem, camera_position: [f32; 3]) {
        let particles: Vec<_> = system
            .particles()
            .iter()
            .filter(|particle| particle.is_draw_alive())
            .take(MAX_PARTICLES_PER_BATCH)
            .collect();
        self.append_volume_group(&particles, system, camera_position);
    }

    fn append_volume_group(
        &mut self,
        particles: &[&Particle],
        system: &ParticleSystem,
        camera_position: [f32; 3],
    ) {
        let Some(first) = particles.first() else {
            return;
        };
        debug_assert!(particles.len() <= MAX_PARTICLES_PER_BATCH);
        // ParticleSys.h:560 returns a fixed six layers for VOLUME_PARTICLE;
        // the serialized m_volumeParticleDepth is not the render-time selector.
        let depth = if system.info().particle_type == ParticleType::VolumeParticle {
            OPTIMUM_VOLUME_PARTICLE_DEPTH.min(MAX_VOLUME_PARTICLE_DEPTH) as usize
        } else {
            1
        };
        self.vertices.reserve(particles.len() * depth);
        let camera_position = Vec3::from(camera_position);
        let reciprocal_depth = 0.1 / depth as f32;
        // PointGroup::RenderVolumeParticle (pointgr.cpp:1626-1814) renders
        // every source point in a layer before beginning the next layer.
        for layer in 0..depth {
            // The original dereferences current_size, not current_size[i].
            let shift = layer as f32 * first.size * reciprocal_depth;
            for particle in particles {
                let mut vertex = particle_billboard_vertex(particle, system);
                if system.should_billboard() {
                    let mut toward_camera = camera_position - particle.position;
                    // Vector3::Normalize leaves a zero-length vector unchanged.
                    let length_squared = toward_camera.length_squared();
                    if length_squared != 0.0 {
                        toward_camera *= 1.0 / length_squared.sqrt();
                    }
                    let position = particle.position + toward_camera * shift;
                    vertex.position = position.to_array();
                }
                // The C++ attenuation block is commented out: retain full alpha.
                self.vertices.push(vertex);
            }
        }
        self.dirty = true;
    }

    /// Clear batch
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.dirty = true;
    }
}

mod particle_quad;
pub use particle_quad::{expand_particle_world_corners, particle_ground_quad_axes};
mod volumetric;

/// C++ billboard instance vertex used by the wgpu particle pass.
#[must_use]
pub fn bake_particle_gpu_vertex(particle: &Particle, system: &ParticleSystem) -> ParticleVertex {
    particle_billboard_vertex(particle, system)
}

pub fn bake_particle_system_gpu_mesh(system: &ParticleSystem) -> Vec<ParticleVertex> {
    let info = system.info();
    let mut vertices = Vec::new();
    if matches!(
        info.particle_type,
        ParticleType::Invalid | ParticleType::Drawable
    ) || system_is_heat_smudge(system)
    {
        return vertices;
    }
    if info.shader_type == ParticleShaderType::Invalid {
        return vertices;
    }
    if info.particle_type == ParticleType::Streak {
        append_streak_polyline(&mut vertices, system, false);
        return vertices;
    }
    for particle in system.particles() {
        if !particle.is_draw_alive() {
            continue;
        }
        match info.particle_type {
            ParticleType::VolumeParticle | ParticleType::Particle => {
                vertices.push(particle_billboard_vertex(particle, system))
            }
            ParticleType::Streak
            | ParticleType::Invalid
            | ParticleType::Drawable
            | ParticleType::Smudge => {}
        }
    }
    vertices
}

/// C++ `W3DParticleSys.cpp:143` DWORD prefix `0x44554D53` ("SMUD").
#[must_use]
pub fn particle_type_name_is_smud(name: &str) -> bool {
    name.as_bytes().get(..4) == Some(b"SMUD")
}

/// C++ `doParticles` checks only the DWORD "SMUD" ParticleName prefix.
/// Its `isUsingSmudge()` test is explicitly commented out. An authored
/// SMUDGE normally uses "SMUDGE RESERVED", but a nonprefix native name
/// must take the ordinary capped particle loop rather than the heat path.
#[must_use]
pub fn system_is_heat_smudge(system: &ParticleSystem) -> bool {
    particle_type_name_is_smud(&system.info().particle_type_name)
}

/// C++ `doParticles` start: `setSmudgeCountLastFrame(0)` then one `addSmudgeSet`.
pub fn begin_particle_heat_smudge_frame_on(
    smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
) {
    let Ok(mut manager) = smudge_manager.lock() else {
        return;
    };
    manager.set_smudge_count_last_frame(0);
    manager.reset();
    let _ = manager.add_smudge_set();
}

/// Ownerless harness compatibility for the original ambient manager.
pub fn begin_particle_heat_smudge_frame() {
    begin_particle_heat_smudge_frame_on(&get_smudge_manager());
}

/// Convert a SMUD-prefixed particle-name system into `TheSmudgeManager` heat smudges.
/// C++ `W3DParticleSys.cpp:142-172` — never drawn as sprites.
pub fn feed_system_heat_smudges_on(
    system: &ParticleSystem,
    random: &mut dyn FnMut(f32, f32) -> f32,
    smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
) -> usize {
    if !system_is_heat_smudge(system) {
        return 0;
    }
    let use_heat = game_engine::common::global_data::read_safe()
        .map(|data| data.use_heat_effects)
        .unwrap_or(true);
    let Ok(mut manager) = smudge_manager.lock() else {
        return 0;
    };
    if !manager.get_hardware_support() || !use_heat {
        return 0;
    }
    let visible = {
        let mut set = manager.current_smudge_set();
        let mut visible = 0usize;
        for particle in system.particles() {
            if !particle.is_draw_alive() {
                continue;
            }
            let smudge = set.add_smudge_to_set();
            smudge.pos = glam::Vec3::new(
                particle.position.x,
                particle.position.y,
                particle.position.z,
            );
            smudge.offset = glam::Vec2::new(
                random(-0.06, 0.06),
                random(-0.03, 0.03),
            );
            smudge.size = particle.size;
            smudge.opacity = particle.alpha;
            visible += 1;
        }
        visible
    };
    let added = i32::try_from(visible).unwrap_or(i32::MAX);
    let prev = manager.get_smudge_count_last_frame();
    manager.set_smudge_count_last_frame(prev.saturating_add(added));
    visible
}

/// Ownerless harness compatibility for the original ambient manager.
pub fn feed_system_heat_smudges(system: &ParticleSystem, random: &mut dyn FnMut(f32, f32) -> f32) -> usize {
    feed_system_heat_smudges_on(system, random, &get_smudge_manager())
}

fn particle_billboard_vertex(particle: &Particle, system: &ParticleSystem) -> ParticleVertex {
    ParticleVertex {
        position: [
            particle.position.x,
            particle.position.y,
            particle.position.z,
        ],
        size: [particle.size, particle.size],
        color: [particle.color[0], particle.color[1], particle.color[2], 1.0],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
        rotation: particle.angle_z,
        alpha: particle.alpha,
        billboard: if system.should_billboard() { 1.0 } else { 0.0 },
        contact_plane: [0., 0., 0., 1.],
        ceiling_plane: [0., 0., 0., 1.],
    }
}

fn live_streak_particles(system: &ParticleSystem) -> Vec<&Particle> {
    system
        .particles()
        .iter()
        .filter(|particle| particle.is_draw_alive())
        .collect()
}

/// C++ W3DParticleSys.cpp:233-274 — one StreakLine through creation order.
fn append_streak_polyline(
    vertices: &mut Vec<ParticleVertex>,
    system: &ParticleSystem,
    ribbon: bool,
) {
    let live = live_streak_particles(system);
    if live.len() < 2 {
        return;
    }
    for index in 0..live.len() - 1 {
        if vertices.len() >= MAX_PARTICLES_PER_BATCH {
            break;
        }
        let mut vertex = particle_streak_segment(live[index], live[index + 1], system);
        if ribbon {
            // The ribbon vertex shader needs the actual 3D segment, including
            // altitude. Classic and mod fallback restore the full atlas rect.
            let delta = live[index + 1].position - live[index].position;
            vertex.uv_rect = [delta.x, delta.y, delta.z, live[index].size.max(0.001)];
        }
        if ribbon && system.info().shader_type == ParticleShaderType::Additive {
            // A luminous ribbon has no ground plane. Carry the previous
            // endpoint RGB in xyz so color is continuous across joints;
            // w is reserved for the hot-trail exposure multiplier.
            let start = if index > 1 { live[index].color } else { [0.; 3] };
            vertex.contact_plane = [start[0], start[1], start[2], 1.];
        }
        if index == 0 {
            // C++ zeros RGBA[0] to kill the trailing scissor edge.
            vertex.color = [0.0, 0.0, 0.0, 0.0];
            vertex.alpha = 0.0;
        }
        vertices.push(vertex);
    }
}

fn particle_streak_segment(
    from: &Particle,
    to: &Particle,
    system: &ParticleSystem,
) -> ParticleVertex {
    let delta = to.position - from.position;
    let length = (delta.x * delta.x + delta.y * delta.y + delta.z * delta.z)
        .sqrt()
        .max(0.001);
    let midpoint = from.position + delta * 0.5;
    let mut vertex = particle_billboard_vertex(to, system);
    vertex.position = [midpoint.x, midpoint.y, midpoint.z];
    vertex.size = [length, to.size.max(0.001)];
    vertex.rotation = delta.y.atan2(delta.x);
    vertex
}

/// GPU particle renderer
/// Explicit receiving-client tracer/ray inputs for the legacy compatibility
/// beam pass. Empty slices are the correct ownerless/no-client input.
pub struct TracerRayFxRenderInput<'a> {
    pub tracer_meshes: &'a [crate::effects::tracer_fx::TracerGpuMesh],
    pub rays: &'a [crate::effects::ray_effect_system::LiveRayEffect],
}

impl TracerRayFxRenderInput<'_> {
    pub fn empty() -> Self {
        Self {
            tracer_meshes: &[],
            rays: &[],
        }
    }
}

struct ParticleViewBuffers {
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    depth_binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
    instance_buffer: Option<wgpu::Buffer>,
    upload_bytes: Vec<u8>,
    instance_ranges: Vec<Option<(std::ops::Range<u64>, FieldShader)>>,
}

impl ParticleViewBuffers {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        // Create uniform buffer
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Particle Uniforms"),
            size: std::mem::size_of::<ParticleViewUpload>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let neutral = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Particle depth disabled"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[],
        });
        let uniform_bind_group = Self::bind_view(device, layout, &uniform_buffer, &neutral);
        Self {
            uniform_buffer,
            uniform_bind_group,
            depth_binding: None,
            instance_buffer: None,
            upload_bytes: Vec::new(),
            instance_ranges: Vec::new(),
        }
    }

    fn bind_view(
        device: &wgpu::Device, layout: &wgpu::BindGroupLayout,
        uniforms: &wgpu::Buffer, depth: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        let view = depth.create_view(&wgpu::TextureViewDescriptor {
            aspect: wgpu::TextureAspect::DepthOnly,
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Particle view and opaque depth"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            ],
        })
    }

    /// Copy all batch vertices into the persistent instance buffer (growing it
    /// when needed) and retain each batch's byte range (`None` = empty batch).
    fn upload_batch_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batches: &[prepared_frame::PreparedParticleBatch],
        retail_fields: &HashSet<String>,
        unavailable: &HashSet<String>,
    ) {
        self.instance_ranges.clear();
        self.upload_bytes.clear();
        let byte_len = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let total: u64 = batches
            .iter()
            .map(|batch| byte_len(std::mem::size_of_val(batch.vertices.as_slice())))
            .sum();
        if total == 0 {
            return;
        }
        let capacity = self.instance_buffer.as_ref().map_or(0, wgpu::Buffer::size);
        if capacity < total {
            self.instance_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Particle Instance Buffer"),
                size: total.next_power_of_two().max(64 * 1024),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let bytes = &mut self.upload_bytes;
        bytes.reserve(usize::try_from(total).unwrap_or(0));
        self.instance_ranges.extend(batches
            .iter()
            .map(|batch| {
                if batch.vertices.is_empty() {
                    return None;
                }
                let start = byte_len(bytes.len());
                let fallback = batch.verify_artwork && if batch.field.is_analytic() {
                    !unavailable.contains(&batch.texture_name)
                } else {
                    !retail_fields.contains(&batch.texture_name)
                };
                let field = if fallback { FieldShader::Classic } else { batch.field };
                let additive_rgb = batch.verify_artwork && !fallback
                    && batch.shader_type == ParticleShaderType::Additive
                    && !matches!(field, FieldShader::Mist { .. } | FieldShader::Radiance { .. } | FieldShader::Ripple { .. });
                if fallback || additive_rgb {
                    for mut vertex in batch.vertices.iter().copied() {
                        if fallback {
                            // Restore full UVs for replacement artwork.
                            if batch.field == FieldShader::Trail && batch.shader_type == ParticleShaderType::Additive {
                                vertex.contact_plane = [0., 0., 0., 1.];
                            }
                            if batch.soil_cloud() || batch.solid_grains() || matches!(batch.field, FieldShader::Burst { .. }) { vertex.color[3] = 1.; }
                            vertex.uv_rect = [0., 0., 1., 1.];
                        } else {
                            // Retail additive effects fade via RGB. FireLarge01
                            // leaves all alpha keys zero. Preserve texture alpha.
                            batch.compose_vertex(&mut vertex);
                            vertex.alpha = 1.;
                        }
                        bytes.extend_from_slice(bytemuck::bytes_of(&vertex));
                    }
                } else {
                    bytes.extend_from_slice(bytemuck::cast_slice(&batch.vertices));
                }
                Some((start..byte_len(bytes.len()), field))
            }));
        if let Some(buffer) = self.instance_buffer.as_ref() {
            queue.write_buffer(buffer, 0, bytes);
        }
    }
}

/// Per-phase GPU timestamp source for the timed particle passes. Each call
/// borrows the source only for the lifetime of the returned writes, so a
/// scene recorder can hand out `vol_depth` / `vol_smoke` / `particles`
/// regions one pass at a time.
pub trait ParticlePhaseTimings {
    fn timestamps(&mut self, label: &'static str) -> Option<wgpu::RenderPassTimestampWrites<'_>>;
}

/// Which pipeline family a pass draws with. `Volumetric` selects the
/// half-resolution premultiplied pipelines and skips sharp batches;
/// `Sharp` selects the full-resolution pipelines.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BatchDrawMode {
    Sharp,
    Volumetric,
}

pub struct ParticleRenderer {
    /// Per-frame geometry for weather/tracers/heat haze/decals (R6).
    geometry_ring: FrameGeometryRing,
    /// Graphics device
    device: Arc<wgpu::Device>,
    /// Command queue
    queue: Arc<wgpu::Queue>,

    /// Render pipelines for different shader modes
    additive_pipeline: wgpu::RenderPipeline,
    field_pipeline: wgpu::RenderPipeline,
    flame_pipeline: wgpu::RenderPipeline,
    burst_pipeline: wgpu::RenderPipeline,
    fireball_pipeline: wgpu::RenderPipeline,
    ripple_pipeline: wgpu::RenderPipeline,
    plume_pipeline: wgpu::RenderPipeline,
    dust_front_pipeline: wgpu::RenderPipeline,
    crown_pipeline: wgpu::RenderPipeline,
    column_pipeline: wgpu::RenderPipeline,
    grit_pipeline: wgpu::RenderPipeline,
    grain_pipeline: wgpu::RenderPipeline,
    soil_pipeline: wgpu::RenderPipeline,
    glow_pipeline: wgpu::RenderPipeline,
    spark_pipeline: wgpu::RenderPipeline,
    wave_pipeline: wgpu::RenderPipeline,
    combustion_pipeline: wgpu::RenderPipeline,
    signal_pipeline: wgpu::RenderPipeline,
    spray_pipeline: wgpu::RenderPipeline,
    frost_pipeline: wgpu::RenderPipeline,
    oil_pipeline: wgpu::RenderPipeline,
    fragment_pipeline: wgpu::RenderPipeline,
    cutout_pipeline: wgpu::RenderPipeline,
    soot_pipeline: wgpu::RenderPipeline,
    beacon_pipeline: wgpu::RenderPipeline,
    point_pipeline: wgpu::RenderPipeline,
    puff_pipeline: wgpu::RenderPipeline,
    trail_additive_pipeline: wgpu::RenderPipeline,
    trail_alpha_pipeline: wgpu::RenderPipeline,
    volume_glow_pipeline: wgpu::RenderPipeline,
    foam_pipeline: wgpu::RenderPipeline,
    radiance_pipeline: wgpu::RenderPipeline,
    alpha_pipeline: wgpu::RenderPipeline,
    alpha_test_pipeline: wgpu::RenderPipeline,
    read_only_alpha_test_pipeline: wgpu::RenderPipeline,
    read_only_cutout_pipeline: wgpu::RenderPipeline,
    multiply_pipeline: wgpu::RenderPipeline,
    decal_pipeline: wgpu::RenderPipeline,
    decal_modulate_pipeline: wgpu::RenderPipeline,
    decal_additive_pipeline: wgpu::RenderPipeline,
    heat_haze_pipeline: wgpu::RenderPipeline,
    heat_detail_pipeline: wgpu::RenderPipeline,
    volumetric: volumetric::VolumetricPass,

    // Both passes are encoded before queue submission. Queue writes to a
    // shared buffer would make the mirror draw read the main camera's data.
    scene_view: ParticleViewBuffers,
    sea_view: Option<ParticleViewBuffers>,
    texture_bind_group_layout: wgpu::BindGroupLayout,

    /// Texture atlas for particle textures
    texture_atlas: HashMap<String, wgpu::Texture>,
    texture_bind_groups: HashMap<String, wgpu::BindGroup>,
    /// Texture names that were definitively absent or undecodable.  Keep a
    /// fail-closed default texture, but do not re-query the archive every
    /// frame for an authored asset that is not installed.
    unavailable_textures: HashSet<String>,
    retail_field_textures: HashSet<String>,

    /// Default texture for particles without specific texture
    default_texture: wgpu::Texture,
    default_bind_group: wgpu::BindGroup,
    /// C++ `W3DSmudgeManager::m_backgroundTexture` — COPY_SRC scene snapshot.
    heat_haze_sampler: wgpu::Sampler,
    scene_copy: Option<wgpu::Texture>,
    scene_copy_bind_group: Option<wgpu::BindGroup>,

    /// Billboard vertices (quad)
    billboard_buffer: wgpu::Buffer,

    /// Performance stats
    pub stats: ParticleRenderStats,
}

/// Particle rendering statistics
#[derive(Debug, Default)]
pub struct ParticleRenderStats {
    pub particles_rendered: usize,
    /// Source point-group count for diagnostics (C++ getOnScreenParticleCount).
    pub source_particle_count: usize,
    pub batches_rendered: usize,
    pub draw_calls: usize,
    pub gpu_memory_used: usize,
    pub render_time_ms: f64,
}

impl ParticleRenderStats {
    fn reset_frame_counters(&mut self) {
        self.particles_rendered = 0;
        self.source_particle_count = 0;
        self.batches_rendered = 0;
        self.draw_calls = 0;
        self.render_time_ms = 0.0;
    }
}

/// Smoke, dust and other straight-alpha fields, including their fire light.
pub(crate) const PARTICLE_ALPHA_SHADER: &str = concat!(
    include_str!("../shaders/surface_lights.wgsl"),
    include_str!("../shaders/light_rolloff.wgsl"),
    include_str!("shaders/particle_view.wgsl"), "\n",
    include_str!("shaders/particle_contact.wgsl"), "\n",
    include_str!("shaders/particle_alpha.wgsl"), "\n",
    include_str!("shaders/particle_soil.wgsl"),
);

impl ParticleRenderer {
    /// Create new particle renderer
    pub fn new(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        surface_format: wgpu::TextureFormat,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new_with_depth_format(
            device,
            queue,
            surface_format,
            ww3d_gpu::SCENE_DEPTH_FORMAT,
        )
    }

    /// Create a particle renderer for an existing WGPU frame target.
    ///
    /// [`Self::new`] keeps the standalone GameClient display on its C++-matching
    /// `Depth32Float` target. A host that owns a different WGPU frame lifecycle
    /// must make particle pipelines agree with that target instead of assuming
    /// the two depth attachments are interchangeable.
    pub fn new_with_depth_format(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        surface_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        // Create bind group layout for uniforms
        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Particle Uniform Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }, wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });

        // Create bind group layout for textures
        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Particle Texture Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let scene_view = ParticleViewBuffers::new(&device, &uniform_bind_group_layout);

        // Create render pipeline layout
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Particle Pipeline Layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        // Load shaders
        let vertex_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Vertex Shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../shaders/surface_lights.wgsl"),
                include_str!("shaders/particle_view.wgsl"), "\n",
                include_str!("shaders/particle_vertex.wgsl"),
            ).into()),
        });

        let additive_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Additive Fragment Shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(include_str!("shaders/particle_contact.wgsl"), "\n", include_str!("shaders/particle_additive.wgsl")).into()),
        });

        let alpha_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Alpha Fragment Shader"),
            source: wgpu::ShaderSource::Wgsl(PARTICLE_ALPHA_SHADER.into()),
        });

        let alpha_test_fragment_shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Particle Alpha Test Fragment Shader"),
                source: wgpu::ShaderSource::Wgsl(
                    include_str!("shaders/particle_alpha_test.wgsl").into(),
                ),
            });

        let multiply_fragment_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particle Multiply Fragment Shader"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../shaders/surface_lights.wgsl"),
                include_str!("shaders/particle_view.wgsl"), "\n",
                include_str!("shaders/particle_multiply.wgsl"),
            ).into()),
        });

        let decal_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Decal Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/decal.wgsl").into()),
        });

        // Create vertex buffer layout
        let vertex_buffer_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ParticleVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 20,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 36,
                    shader_location: 3,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 52,
                    shader_location: 4,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 56,
                    shader_location: 5,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 60,
                    shader_location: 8,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: std::mem::offset_of!(ParticleVertex, contact_plane) as u64,
                    shader_location: 9,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: std::mem::offset_of!(ParticleVertex, ceiling_plane) as u64,
                    shader_location: 10,
                },
            ],
        };

        // Create billboard quad vertices
        #[repr(C)]
        #[derive(Clone, Copy, Pod, Zeroable)]
        struct BillboardVertex {
            position: [f32; 2],
            tex_coord: [f32; 2],
        }

        // Circumscribe the shader's support with a triangle strip. The
        // corners outside it contribute exactly zero, even at peak curl.
        let vertex = |[x, y]: [f32; 2]| BillboardVertex {
            position: [x, y], tex_coord: [x + 0.5, 0.5 - y],
        };
        let mut billboard_vertices = vec![
            vertex([-0.5, -0.5]), vertex([0.5, -0.5]),
            vertex([-0.5, 0.5]), vertex([0.5, 0.5]),
        ];
        for inset in [0.21, 0.31] {
            billboard_vertices.extend([
                [-inset, -0.5], [inset, -0.5], [-0.5, -inset], [0.5, -inset],
                [-0.5, inset], [0.5, inset], [-inset, 0.5], [inset, 0.5],
            ].map(vertex));
        }

        let billboard_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Billboard Vertex Buffer"),
            contents: bytemuck::cast_slice(&billboard_vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let billboard_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BillboardVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 6,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 7,
                },
            ],
        };

        let decal_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<DecalVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 28,
                    shader_location: 2,
                },
            ],
        };

        // Create additive blend pipeline
        let luminous = |label, vs, fs, color| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_shader,
                entry_point: Some(vs),
                buffers: &[
                    Some(billboard_layout.clone()),
                    Some(vertex_buffer_layout.clone()),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &additive_fragment_shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState {
                        color,
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false), // Particles don't write depth
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let blend = |src_factor, dst_factor| wgpu::BlendComponent {
            src_factor, dst_factor, operation: wgpu::BlendOperation::Add,
        };
        use wgpu::BlendFactor::{One, OneMinusDst, OneMinusSrcAlpha, SrcAlpha};
        let additive = |label, vs, fs| luminous(label, vs, fs, blend(SrcAlpha, One));
        let additive_pipeline = additive("Particle Additive Pipeline", "vs_main", "fs_main");
        // Fireballs also absorb background light so their hot folds remain
        // visible over bright snow. Small bursts use the same premultiplied coverage.
        let fireball_pipeline = luminous("Fireball", "vs_field", "fs_fireball", blend(One, OneMinusSrcAlpha));
        let burst_pipeline = luminous("Impact burst", "vs_burst", "fs_burst", blend(One, OneMinusSrcAlpha));
        let screen = |label, vs, fs| luminous(label, vs, fs, blend(OneMinusDst, One));
        let flame_pipeline = screen("Flame", "vs_flame", "fs_flame");
        let ripple_pipeline = additive("Ripple", "vs_field", "fs_ripple");
        let radiance_pipeline = additive("Ground radiance", "vs_field", "fs_radiance");
        let field_pipeline = additive("Ground field", "vs_field", "fs_field");

        // Create alpha blend pipeline
        let alpha = |label, vs, fs| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_shader,
                entry_point: Some(vs),
                buffers: &[
                    Some(billboard_layout.clone()),
                    Some(vertex_buffer_layout.clone()),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &alpha_fragment_shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let alpha_pipeline = alpha("Particle Alpha Pipeline", "vs_main", "fs_main");
        let column_pipeline = alpha("Column", "vs_scatter", "fs_column");
        let crown_pipeline = alpha("Crown", "vs_scatter", "fs_crown");
        let dust_front_pipeline = alpha("DustFront", "vs_scatter", "fs_dust_front");
        let plume_pipeline = alpha("Plume", "vs_plume", "fs_plume");
        let soil_pipeline = alpha("Suspended soil", "vs_scatter", "fs_soil");
        let grain_pipeline = alpha("Soil grains", "vs_scatter", "fs_grain");
        let grit_pipeline = alpha("Grit", "vs_scatter", "fs_grit");
        let glow_pipeline = additive("Glow", "vs_field", "fs_glow");
        let spark_pipeline = additive("Spark", "vs_field", "fs_spark");
        let wave_pipeline = additive("Wave", "vs_field", "fs_wave");
        let combustion_pipeline = screen("Combustion", "vs_field", "fs_combustion");
        let signal_pipeline = additive("Signal", "vs_field", "fs_signal");
        let spray_pipeline = alpha("Spray", "vs_soft", "fs_spray");
        let frost_pipeline = alpha("Frost", "vs_soft", "fs_frost");
        let oil_pipeline = alpha("Oil", "vs_soft", "fs_oil");
        let fragment_pipeline = alpha("Fragment", "vs_soft", "fs_fragment");
        let point_pipeline = additive("Point", "vs_point", "fs_point");
        let beacon_pipeline = additive("Beacon", "vs_field", "fs_beacon");
        let puff_pipeline = alpha("Puff", "vs_soft", "fs_puff");
        let trail_additive_pipeline = additive("Emissive trail", "vs_hot_trail", "fs_trail");
        let trail_alpha_pipeline = alpha("Smoke trail", "vs_trail", "fs_trail");
        let volume_glow_pipeline = additive("Volume glow", "vs_main", "fs_volume_glow");
        let foam_pipeline = alpha("Foam", "vs_soft", "fs_foam");

        // Create alpha test pipeline
        let alpha_test = |vs, fs, write_depth| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Particle Alpha Test Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_shader,
                entry_point: Some(vs),
                buffers: &[
                    Some(billboard_layout.clone()),
                    Some(vertex_buffer_layout.clone()),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &alpha_test_fragment_shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: None, // No blending for alpha test
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(write_depth),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let alpha_test_pipeline = alpha_test("vs_main", "fs_main", true);
        let cutout_pipeline = alpha_test("vs_soft", "fs_cutout", true);
        // Debris shares the soft particle pass with smoke. Its sampled depth
        // attachment must remain read-only for every pipeline in that pass.
        let read_only_alpha_test_pipeline = alpha_test("vs_main", "fs_main", false);
        let read_only_cutout_pipeline = alpha_test("vs_soft", "fs_cutout", false);

        // Create multiply pipeline
        let multiply = |vs, fs| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Particle Multiply Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex_shader,
                entry_point: Some(vs),
                buffers: &[
                    Some(billboard_layout.clone()),
                    Some(vertex_buffer_layout.clone()),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &multiply_fragment_shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState {
                        color: particle_multiply_color_blend(),
                        alpha: wgpu::BlendComponent::OVER,
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let multiply_pipeline = multiply("vs_main", "fs_main");
        let soot_pipeline = multiply("vs_soft", "fs_soot");

        let heat_haze_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Heat Haze Shader"),
            source: wgpu::ShaderSource::Wgsl(
                include_str!("shaders/particle_heat_haze.wgsl").into(),
            ),
        });
        let heat_haze_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<crate::effects::heat_haze::HeatHazeGpuVertex>()
                as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 20,
                    shader_location: 2,
                },
            ],
        };
        let heat = |fs| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Heat Haze Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &heat_haze_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(heat_haze_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &heat_haze_shader,
                entry_point: Some(fs),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let heat_haze_pipeline = heat("fs_main");
        let heat_detail_pipeline = heat("fs_detail");

        let decal_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Decal Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &decal_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(decal_vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &decal_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: depth_format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let decal_modulate_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Decal Modulate Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &decal_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(decal_vertex_layout.clone())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &decal_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        blend: Some(wgpu::BlendState {
                            color: particle_multiply_color_blend(),
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::Zero,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });

        let decal_additive_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Decal Additive Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &decal_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(decal_vertex_layout)],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &decal_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                // WW3D SC_ADDITIVE uses ONE/ONE. Shadow.h supplies
                                // the opacity-scaled packed diffuse components.
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: depth_format,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });

        // Create default white texture
        let default_texture = Self::create_default_texture(&device, &queue);
        let default_bind_group = Self::create_texture_bind_group(
            &device,
            &texture_bind_group_layout,
            &default_texture,
            false,
        );
        let heat_haze_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Heat Haze Scene Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let volumetric = volumetric::VolumetricPass::new(
            &device,
            surface_format,
            depth_format,
            &pipeline_layout,
            &billboard_layout,
            &vertex_buffer_layout,
        );

        Ok(Self {
            geometry_ring: FrameGeometryRing::default(),
            device,
            queue,

            additive_pipeline,
            field_pipeline,
            flame_pipeline,
            burst_pipeline,
            fireball_pipeline,
            ripple_pipeline,
            plume_pipeline,
            dust_front_pipeline,
            crown_pipeline,
            column_pipeline,
            grit_pipeline,
            grain_pipeline,
            soil_pipeline,
            glow_pipeline,
            spark_pipeline,
            wave_pipeline,
            combustion_pipeline,
            signal_pipeline,
            spray_pipeline,
            frost_pipeline,
            oil_pipeline,
            fragment_pipeline,
            cutout_pipeline,
            soot_pipeline,
            beacon_pipeline,
            point_pipeline,
            puff_pipeline,
            trail_additive_pipeline,
            trail_alpha_pipeline,
            volume_glow_pipeline,
            foam_pipeline,
            radiance_pipeline,
            alpha_pipeline,
            alpha_test_pipeline,
            read_only_alpha_test_pipeline,
            read_only_cutout_pipeline,
            multiply_pipeline,
            decal_pipeline,
            decal_modulate_pipeline,
            decal_additive_pipeline,
            heat_haze_pipeline,
            heat_detail_pipeline,
            volumetric,

            scene_view,
            sea_view: None,
            texture_bind_group_layout,

            texture_atlas: HashMap::new(),
            texture_bind_groups: HashMap::new(),
            unavailable_textures: HashSet::new(),
            retail_field_textures: HashSet::new(),


            default_texture,
            default_bind_group,
            heat_haze_sampler,
            scene_copy: None,
            scene_copy_bind_group: None,

            billboard_buffer,

            stats: ParticleRenderStats::default(),
        })
    }

    /// Render all particle systems through an explicitly owned smudge manager.
    pub fn render_particles_with_smudge_manager(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        client_random: &mut game_engine::common::random_value::RandomState,
        smudge_manager: &Arc<std::sync::Mutex<crate::system::smudge::SmudgeManager>>,
    ) {
        let prepared = ParticleRenderFrame::prepare_with_smudge_manager(
            systems,
            uniforms,
            client_random,
            smudge_manager,
        );
        let mut render_pass = begin_load_pass(encoder, "Particle Render Pass", view, depth_view);
        self.render_prepared_particles(&mut render_pass, &prepared);
    }

    /// Ownerless harness compatibility for the original ambient manager.
    pub fn render_particles(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        systems: &[&ParticleSystem],
        uniforms: &ParticleUniforms,
        client_random: &mut game_engine::common::random_value::RandomState,
    ) {
        self.render_particles_with_smudge_manager(
            encoder,
            view,
            depth_view,
            systems,
            uniforms,
            client_random,
            &get_smudge_manager(),
        );
    }

    /// Submit immutable CPU data. No live ParticleSystem or manager borrow
    /// survives into texture loading, buffer upload, or command encoding.
    /// Start a frame of effect geometry: the per-call passes (weather,
    /// tracers, heat haze, decals) recorded after this share one ring.
    pub fn begin_effects_frame(&mut self) {
        self.geometry_ring.begin_frame();
    }

    /// Draw `prepared`'s batches into an open scene pass.
    pub fn render_prepared_particles(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        prepared: &ParticleRenderFrame,
    ) {
        self.render_particle_view(render_pass, prepared, false, None);
    }

    /// Sample the current opaque depth without a full-resolution copy.
    /// Read-only depth keeps the hardware depth test for hidden fragments.
    pub fn render_soft_particles(
        &mut self, encoder: &mut wgpu::CommandEncoder, color: &wgpu::TextureView,
        depth: &wgpu::TextureView, prepared: &ParticleRenderFrame,
    ) {
        let size = color.texture().size();
        self.render_soft_particles_clipped(encoder, color, depth, prepared, [0, 0, size.width, size.height], None);
    }

    pub fn render_soft_particles_clipped(
        &mut self, encoder: &mut wgpu::CommandEncoder, color: &wgpu::TextureView,
        depth: &wgpu::TextureView, prepared: &ParticleRenderFrame, clip: [u32; 4],
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        struct OnceTimings<'a> {
            writes: Option<wgpu::RenderPassTimestampWrites<'a>>,
        }
        impl ParticlePhaseTimings for OnceTimings<'_> {
            fn timestamps(&mut self, label: &'static str) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
                if label == "particles" { self.writes.take() } else { None }
            }
        }
        self.render_soft_particles_timed(encoder, color, depth, prepared, clip, OnceTimings { writes: timestamp_writes });
    }

    /// Soft scene particles with per-phase GPU timestamps. Giant volumetrics
    /// (plumes, columns, fireballs, glows) render at half resolution into a
    /// premultiplied target and composite back inside the single full-res
    /// pass; everything crisp stays at native resolution.
    pub fn render_soft_particles_timed(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        prepared: &ParticleRenderFrame,
        clip: [u32; 4],
        mut timings: impl ParticlePhaseTimings,
    ) {
        let start_time = crate::ClientInstant::now();
        self.stats.reset_frame_counters();
        self.stats.particles_rendered = prepared.particles_rendered;
        self.stats.source_particle_count = prepared.source_particle_count;
        // Preserve creation order and reuse the frozen vertices directly.
        for batch in &prepared.batches {
            if !batch.vertices.is_empty() {
                self.ensure_authored_texture_loaded(&batch.texture_name);
            }
        }
        // Mutating preparation on the shared scene view: uniforms, packed
        // instances, and the full-res depth binding. Both the half-res
        // volumetric pass and the full-res sharp pass share this upload.
        {
            let view = &mut self.scene_view;
            self.queue.write_buffer(
                &view.uniform_buffer,
                0,
                bytemuck::bytes_of(&ParticleViewUpload {
                    camera: prepared.uniforms,
                    lights: prepared.scatter,
                }),
            );
            view.upload_batch_instances(
                &self.device, &self.queue, &prepared.batches, &self.retail_field_textures,
                &self.unavailable_textures,
            );
            let full_texture = depth.texture();
            if view.depth_binding.as_ref().is_none_or(|(old, _)| old != full_texture) {
                let group = ParticleViewBuffers::bind_view(
                    &self.device, &self.alpha_pipeline.get_bind_group_layout(0),
                    &view.uniform_buffer, &full_texture,
                );
                view.depth_binding = Some((full_texture.clone(), group));
            }
        }

        let full_size = color.texture().size();
        let (full_w, full_h) = (full_size.width, full_size.height);
        let batch_count = prepared.batches.len();
        let vol_flags: Vec<bool> = prepared
            .batches
            .iter()
            .zip(&self.scene_view.instance_ranges)
            .map(|(batch, instances)| {
                instances.as_ref().is_some_and(|(_, field)| {
                    self.volumetric
                        .volumetric_pipeline(batch.shader_type, field, batch)
                        .is_some()
                })
            })
            .collect();
        let has_volumetric =
            full_w >= 4 && full_h >= 4 && vol_flags.iter().any(|&flag| flag);

        if !has_volumetric {
            // Exactly the historical single full-res pass.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Soft scene particles"),
                timestamp_writes: timings.timestamps("particles"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth, depth_ops: None, stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
            pass.set_bind_group(0, &self.scene_view.depth_binding.as_ref().expect("depth binding").1, &[]);
            pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));
            let mut rendered_batches = 0usize;
            let mut draw_calls = 0usize;
            if let Some(instance_buffer) = self.scene_view.instance_buffer.as_ref() {
                let ranges: Vec<_> = self.scene_view.instance_ranges.clone();
                let (rb, dc) = self.draw_particle_batches(
                    &mut pass, prepared, &ranges, instance_buffer, true,
                    BatchDrawMode::Sharp, false, 0..batch_count,
                );
                rendered_batches += rb;
                draw_calls += dc;
            }
            self.stats.draw_calls += draw_calls;
            self.stats.batches_rendered += rendered_batches;
            drop(pass);
            self.stats.render_time_ms =
                (prepared.preparation_time + start_time.elapsed()).as_secs_f64() * 1000.0;
            return;
        }

        // Half-resolution volumetric path.
        self.volumetric.ensure_targets(&self.device, full_w, full_h);
        let full_texture = depth.texture();
        let (downsample_bg, composite_bg) = {
            let (d, c) = self.volumetric.depth_bind_groups(&self.device, &full_texture);
            (d.clone(), c.clone())
        };
        let vol_view_bg = {
            let layout = self.alpha_pipeline.get_bind_group_layout(0);
            self.volumetric
                .vol_view_bind_group(&self.device, &layout, &self.scene_view.uniform_buffer)
                .clone()
        };
        let (half_color_view, half_depth_view) = {
            let targets = self.volumetric.targets.as_ref().expect("volumetric targets");
            (targets.half_color_view.clone(), targets.half_depth_view.clone())
        };
        let hx = clip[0] / 2;
        let hy = clip[1] / 2;
        let hr = (clip[0] + clip[2]).div_ceil(2);
        let hb = (clip[1] + clip[3]).div_ceil(2);
        let half_clip = [hx, hy, hr - hx, hb - hy];
        let ranges: Vec<_> = self.scene_view.instance_ranges.clone();
        let mut rendered_batches = 0usize;
        let mut draw_calls = 0usize;

        // Pass 1: checkerboard min/max depth downsample into half depth.
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Volumetric depth downsample"),
                timestamp_writes: timings.timestamps("vol_depth"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &half_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_scissor_rect(half_clip[0], half_clip[1], half_clip[2], half_clip[3]);
            pass.set_pipeline(&self.volumetric.downsample_pipeline);
            pass.set_bind_group(0, &downsample_bg, &[]);
            pass.draw(0..3, 0..1);
        }

        // Pass 2: half-res volumetric smoke into premultiplied color +
        // transmittance, depth-tested against the downsampled half depth.
        if let Some(instance_buffer) = self.scene_view.instance_buffer.as_ref() {
            let instance_buffer = instance_buffer.clone();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Volumetric smoke"),
                timestamp_writes: timings.timestamps("vol_smoke"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &half_color_view, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &half_depth_view, depth_ops: None, stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_scissor_rect(half_clip[0], half_clip[1], half_clip[2], half_clip[3]);
            pass.set_bind_group(0, &vol_view_bg, &[]);
            pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));
            let (rb, dc) = self.draw_particle_batches(
                &mut pass, prepared, &ranges, &instance_buffer, true,
                BatchDrawMode::Volumetric, true, 0..batch_count,
            );
            rendered_batches += rb;
            draw_calls += dc;
        }

        // Pass 3: the single full-res particles pass. Sharp batches before
        // the first volumetric, one bilateral composite triangle, then the
        // remaining sharp batches in their exact relative order.
        {
            let first_vol = vol_flags.iter().position(|&flag| flag).unwrap_or(batch_count);
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Soft scene particles"),
                timestamp_writes: timings.timestamps("particles"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color, depth_slice: None, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth, depth_ops: None, stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
            pass.set_bind_group(0, &self.scene_view.depth_binding.as_ref().expect("depth binding").1, &[]);
            pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));
            if let Some(instance_buffer) = self.scene_view.instance_buffer.as_ref() {
                let instance_buffer = instance_buffer.clone();
                let (rb, dc) = self.draw_particle_batches(
                    &mut pass, prepared, &ranges, &instance_buffer, true,
                    BatchDrawMode::Sharp, true, 0..first_vol,
                );
                rendered_batches += rb;
                draw_calls += dc;

                pass.set_pipeline(&self.volumetric.composite_pipeline);
                pass.set_bind_group(0, &composite_bg, &[]);
                pass.draw(0..3, 0..1);
                draw_calls += 1;
                pass.set_bind_group(0, &self.scene_view.depth_binding.as_ref().expect("depth binding").1, &[]);

                let (rb, dc) = self.draw_particle_batches(
                    &mut pass, prepared, &ranges, &instance_buffer, true,
                    BatchDrawMode::Sharp, true, first_vol..batch_count,
                );
                rendered_batches += rb;
                draw_calls += dc;
            }
        }

        self.stats.draw_calls += draw_calls;
        self.stats.batches_rendered += rendered_batches;
        self.stats.render_time_ms =
            (prepared.preparation_time + start_time.elapsed()).as_secs_f64() * 1000.0;
    }

    /// Pipeline for a full-resolution sharp batch. `None` for invalid
    /// shader types (the batch is skipped).
    fn sharp_pipeline(
        &self,
        shader_type: ParticleShaderType,
        field: &FieldShader,
        batch: &prepared_frame::PreparedParticleBatch,
        depth_read_only: bool,
    ) -> Option<&wgpu::RenderPipeline> {
        let pipeline = match shader_type {
            ParticleShaderType::Invalid => return None,
            ParticleShaderType::Additive => {
                match field {
                    FieldShader::Point { .. } => &self.point_pipeline,
                    FieldShader::Beacon { .. } => &self.beacon_pipeline,
                    FieldShader::Trail => &self.trail_additive_pipeline,
                    FieldShader::VolumeGlow => &self.volume_glow_pipeline,
                    // Only after the artwork check. Stock optical sprites
                    // have baked rays which rotate with the billboard.
                    FieldShader::Glow { .. } if batch.texture_name.eq_ignore_ascii_case("EXStarburst.tga")
                        || batch.texture_name.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("EXLnzFlar"))
                        => &self.point_pipeline,
                    FieldShader::Glow { .. } => &self.glow_pipeline,
                    FieldShader::Spark { .. } => &self.spark_pipeline,
                    FieldShader::Wave { .. } => &self.wave_pipeline,
                    FieldShader::Combustion { .. } => &self.combustion_pipeline,
                    FieldShader::Signal { .. } => &self.signal_pipeline,
                    FieldShader::Fireball => &self.fireball_pipeline,
                    FieldShader::Burst { .. } => &self.burst_pipeline,
                    FieldShader::Flame { .. } => &self.flame_pipeline,
                    FieldShader::Ripple { .. } => &self.ripple_pipeline,
                    FieldShader::Mist { .. } => &self.field_pipeline,
                    FieldShader::Radiance { .. } => &self.radiance_pipeline,
                    _ => &self.additive_pipeline,
                }
            }
            ParticleShaderType::Alpha => {
                match field {
                    FieldShader::Trail => &self.trail_alpha_pipeline,
                    FieldShader::Column => &self.column_pipeline,
                    FieldShader::Crown => &self.crown_pipeline,
                    FieldShader::DustFront => &self.dust_front_pipeline,
                    FieldShader::Plume { .. } if batch.soil_cloud() => &self.soil_pipeline,
                    FieldShader::Plume { .. } => &self.plume_pipeline,
                    FieldShader::Grit { .. } if batch.solid_grains() => &self.grain_pipeline,
                    FieldShader::Grit { .. } => &self.grit_pipeline,
                    FieldShader::Puff { .. } => &self.puff_pipeline,
                    FieldShader::Spray { .. } => &self.spray_pipeline,
                    FieldShader::Frost { .. } => &self.frost_pipeline,
                    FieldShader::Oil { .. } => &self.oil_pipeline,
                    FieldShader::Fragment { .. } => &self.fragment_pipeline,
                    FieldShader::Foam { .. } => &self.foam_pipeline,
                    _ => &self.alpha_pipeline,
                }
            }
            ParticleShaderType::AlphaTest => {
                match (depth_read_only, field) {
                    (_, FieldShader::Grit { .. }) if batch.solid_grains() => &self.grain_pipeline,
                    (true, FieldShader::Cutout { .. }) => &self.read_only_cutout_pipeline,
                    (true, _) => &self.read_only_alpha_test_pipeline,
                    (false, FieldShader::Cutout { .. }) => &self.cutout_pipeline,
                    (false, _) => &self.alpha_test_pipeline,
                }
            }
            ParticleShaderType::Multiply => {
                match field {
                    FieldShader::Soot { .. } => &self.soot_pipeline,
                    _ => &self.multiply_pipeline,
                }
            }
        };
        Some(pipeline)
    }

    /// Sprite vertex subrange for a pipeline. Plumes and fireballs vanish at
    /// r >= 0.5; cloud lobes extend to 0.49 + (0.09 + 0.06)/2 = 0.565.
    fn sprite_vertex_range(&self, pipeline: &wgpu::RenderPipeline, mode: BatchDrawMode) -> std::ops::Range<u32> {
        let (plume, fireball, column, crown, dust_front) = match mode {
            BatchDrawMode::Sharp => (
                &self.plume_pipeline, &self.fireball_pipeline, &self.column_pipeline,
                &self.crown_pipeline, &self.dust_front_pipeline,
            ),
            BatchDrawMode::Volumetric => (
                &self.volumetric.plume_pipeline, &self.volumetric.fireball_pipeline,
                &self.volumetric.column_pipeline, &self.volumetric.crown_pipeline,
                &self.volumetric.dust_front_pipeline,
            ),
        };
        if std::ptr::eq(pipeline, plume) || std::ptr::eq(pipeline, fireball) {
            4..12
        } else if std::ptr::eq(pipeline, column)
            || std::ptr::eq(pipeline, crown)
            || std::ptr::eq(pipeline, dust_front)
        {
            12..20
        } else {
            0..4
        }
    }

    /// Draw a contiguous batch-index span into an open pass, coalescing
    /// consecutive batches that share pipeline and texture into one draw.
    /// `Volumetric` mode draws only volumetric batches with the half-res
    /// pipelines; `Sharp` mode with `vol_active` skips volumetric batches.
    /// Returns `(batches_rendered, draw_calls)`.
    #[allow(clippy::too_many_arguments)]
    fn draw_particle_batches(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        prepared: &ParticleRenderFrame,
        ranges: &[Option<(std::ops::Range<u64>, FieldShader)>],
        instance_buffer: &wgpu::Buffer,
        depth_read_only: bool,
        mode: BatchDrawMode,
        vol_active: bool,
        indices: std::ops::Range<usize>,
    ) -> (usize, usize) {
        let mut rendered_batches = 0usize;
        let mut draw_calls = 0usize;
        let mut pending: Option<(
            &wgpu::RenderPipeline,
            &wgpu::BindGroup,
            std::ops::Range<u64>,
        )> = None;
        // Every sprite pipeline shares the layout and the packed stream.
        // Advance first_instance without rebinding a different slice.
        render_pass.set_vertex_buffer(1, instance_buffer.slice(..));
        let mut last_pipeline = None;
        let mut last_texture = None;
        let mut draw = |
            pipeline: &wgpu::RenderPipeline,
            texture: &wgpu::BindGroup,
            range: std::ops::Range<u64>,
        | {
            if last_pipeline != Some(std::ptr::from_ref(pipeline)) {
                render_pass.set_pipeline(pipeline);
                last_pipeline = Some(std::ptr::from_ref(pipeline));
            }
            if last_texture != Some(std::ptr::from_ref(texture)) {
                render_pass.set_bind_group(1, texture, &[]);
                last_texture = Some(std::ptr::from_ref(texture));
            }
            let stride = std::mem::size_of::<ParticleVertex>() as u64;
            let vertices = self.sprite_vertex_range(pipeline, mode);
            render_pass.draw(vertices, (range.start / stride) as u32..(range.end / stride) as u32);
            draw_calls += 1;
        };

        for idx in indices {
            let batch = &prepared.batches[idx];
            let Some((instances, field)) = ranges[idx].as_ref() else {
                continue;
            };

            let pipeline = match mode {
                BatchDrawMode::Volumetric => {
                    let Some(pipeline) = self.volumetric.volumetric_pipeline(batch.shader_type, field, batch) else {
                        continue;
                    };
                    pipeline
                }
                BatchDrawMode::Sharp => {
                    if vol_active
                        && self.volumetric.volumetric_pipeline(batch.shader_type, field, batch).is_some()
                    {
                        continue;
                    }
                    let Some(pipeline) = self.sharp_pipeline(batch.shader_type, field, batch, depth_read_only) else {
                        continue;
                    };
                    pipeline
                }
            };

            // Set texture bind group
            let texture_bind_group = self
                .texture_bind_groups
                .get(&batch.texture_name)
                .unwrap_or(&self.default_bind_group);
            rendered_batches += 1;

            if let Some((old_pipeline, old_texture, range)) = &mut pending
                && std::ptr::eq(*old_pipeline, pipeline)
                && std::ptr::eq(*old_texture, texture_bind_group)
                && range.end == instances.start
            {
                range.end = instances.end;
            } else {
                if let Some((pipeline, texture, range)) = pending.take() {
                    draw(pipeline, texture, range);
                }
                pending = Some((pipeline, texture_bind_group, instances.clone()));
            }
        }
        if let Some((pipeline, texture, range)) = pending.take() {
            draw(pipeline, texture, range);
        }
        (rendered_batches, draw_calls)
    }

    /// Composite particles over the reflected meshes before water samples them.
    pub fn render_prepared_sea_particles(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        prepared: &ParticleRenderFrame,
    ) {
        if prepared.batches.is_empty() {
            return;
        }
        self.preload_authored_textures(prepared.preloaded_texture_assets());
        let mut pass = begin_load_pass(encoder, "Sea mirror particles", color, depth);
        self.render_particle_view(&mut pass, prepared, true, None);
    }

    fn render_particle_view(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        prepared: &ParticleRenderFrame,
        mirror: bool,
        depth: Option<&wgpu::Texture>,
    ) {
        let start_time = crate::ClientInstant::now();
        self.stats.reset_frame_counters();
        self.stats.particles_rendered = prepared.particles_rendered;
        self.stats.source_particle_count = prepared.source_particle_count;
        // Preserve creation order and reuse the frozen vertices directly.
        for batch in &prepared.batches {
            if !batch.vertices.is_empty() {
                self.ensure_authored_texture_loaded(&batch.texture_name);
            }
        }
        // Mutating view preparation: uniform upload, instance packing, and
        // the depth binding. Scoped so the draw below borrows immutably.
        {
            let view = if mirror {
                self.sea_view.get_or_insert_with(|| {
                    ParticleViewBuffers::new(&self.device, &self.alpha_pipeline.get_bind_group_layout(0))
                })
            } else {
                &mut self.scene_view
            };
            self.queue.write_buffer(
                &view.uniform_buffer,
                0,
                bytemuck::bytes_of(&ParticleViewUpload {
                    camera: prepared.uniforms,
                    lights: prepared.scatter,
                }),
            );
            view.upload_batch_instances(
                &self.device, &self.queue, &prepared.batches, &self.retail_field_textures,
                &self.unavailable_textures,
            );
            if let Some(texture) = depth
                && view.depth_binding.as_ref().is_none_or(|(old, _)| old != texture)
            {
                let group = ParticleViewBuffers::bind_view(
                    &self.device, &self.alpha_pipeline.get_bind_group_layout(0),
                    &view.uniform_buffer, texture,
                );
                view.depth_binding = Some((texture.clone(), group));
            }
        }

        // Render batches
        {
            let view = if mirror { self.sea_view.as_ref().expect("sea view") } else { &self.scene_view };
            // Set uniform bind group
            let binding = if depth.is_some() {
                &view.depth_binding.as_ref().expect("depth binding").1
            } else {
                &view.uniform_bind_group
            };
            render_pass.set_bind_group(0, binding, &[]);

            // Set billboard vertices
            render_pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));

            let mut rendered_batches = 0usize;
            let mut draw_calls = 0usize;
            if let Some(instance_buffer) = view.instance_buffer.as_ref() {
                let ranges: Vec<_> = view.instance_ranges.clone();
                let instance_buffer = instance_buffer.clone();
                let (rb, dc) = self.draw_particle_batches(
                    render_pass, prepared, &ranges, &instance_buffer,
                    depth.is_some(), BatchDrawMode::Sharp, false, 0..prepared.batches.len(),
                );
                rendered_batches += rb;
                draw_calls += dc;
            }

            self.stats.draw_calls += draw_calls;
            self.stats.batches_rendered = rendered_batches;
        }

        // Keep the historical metric's CPU collection + GPU encoding scope,
        // although those responsibilities no longer share a manager borrow.
        self.stats.render_time_ms =
            (prepared.preparation_time + start_time.elapsed()).as_secs_f64() * 1000.0;
    }

    /// Render weather particles (rain/snow/dust) using the alpha pipeline.
    pub fn render_weather_particles(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        particles: &[WeatherParticle],
        uniforms: &ParticleUniforms,
    ) {
        if particles.is_empty() {
            return;
        }

        self.queue
            .write_buffer(&self.scene_view.uniform_buffer, 0, bytemuck::cast_slice(&[*uniforms]));

        let mut vertices = Vec::with_capacity(particles.len());
        for particle in particles {
            if particle.age >= particle.lifetime || particle.alpha <= 0.0 {
                continue;
            }
            let alpha = (particle.alpha * particle.color[3]).clamp(0.0, 1.0);
            let vertex = ParticleVertex {
                position: [
                    particle.position.x,
                    particle.position.y,
                    particle.position.z,
                ],
                size: [particle.size, particle.size],
                color: [particle.color[0], particle.color[1], particle.color[2], 1.0],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                rotation: particle.rotation,
                alpha,
                billboard: 1.0,
                contact_plane: [0., 0., 0., 1.],
                ceiling_plane: [0., 0., 0., 1.],
            };
            vertices.push(vertex);
        }

        if vertices.is_empty() {
            return;
        }

        let vertex_buffer = self.geometry_ring.alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));

        let start_time = crate::ClientInstant::now();
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Weather Particle Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });

            render_pass.set_pipeline(&self.alpha_pipeline);
            render_pass.set_bind_group(0, &self.scene_view.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, &self.default_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));
            render_pass.set_vertex_buffer(1, vertex_buffer.slice(..));
            render_pass.draw(0..4, 0..vertices.len() as u32);
        }

        self.stats.draw_calls += 1;
        self.stats.particles_rendered += vertices.len();
        self.stats.render_time_ms += start_time.elapsed().as_secs_f64() * 1000.0;
    }

    /// Submit FXList tracer streaks and ray beams into the live wgpu pass.
    pub fn render_tracer_and_ray_fx(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        depth_view: &wgpu::TextureView,
        uniforms: &ParticleUniforms,
        input: &TracerRayFxRenderInput<'_>,
    ) {
        let mut vertices = Vec::new();
        for mesh in input.tracer_meshes {
            if mesh.vertices.len() < 4 {
                continue;
            }
            let start = mesh.vertices[0].position;
            let end = mesh.vertices[2].position;
            let dx = end[0] - start[0];
            let dy = end[1] - start[1];
            let dz = end[2] - start[2];
            let length = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
            let color = mesh.vertices[0].color;
            vertices.push(ParticleVertex {
                position: [
                    (start[0] + end[0]) * 0.5,
                    (start[1] + end[1]) * 0.5,
                    (start[2] + end[2]) * 0.5,
                ],
                size: [
                    length,
                    mesh.vertices.len() as f32 * 0.0 + {
                        let p0 = mesh.vertices[0].position;
                        let p1 = mesh.vertices[1].position;
                        let wx = p1[0] - p0[0];
                        let wy = p1[1] - p0[1];
                        let wz = p1[2] - p0[2];
                        (wx * wx + wy * wy + wz * wz).sqrt().max(0.05)
                    },
                ],
                color,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                rotation: dy.atan2(dx),
                alpha: color[3],
                billboard: 1.0,
                contact_plane: [0., 0., 0., 1.],
                ceiling_plane: [0., 0., 0., 1.],
            });
        }
        for ray in input.rays {
            let dx = ray.end[0] - ray.start[0];
            let dy = ray.end[1] - ray.start[1];
            let dz = ray.end[2] - ray.start[2];
            let length = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
            let alpha = ray.width_scalar.clamp(0.0, 1.0);
            let width = (ray.outer_beam_width * alpha.max(0.05)).max(0.05);
            let mut color = ray.color;
            color[3] *= alpha;
            if !ray.texture_name.is_empty() {
                self.ensure_authored_texture_loaded(&ray.texture_name);
            }
            vertices.push(ParticleVertex {
                position: ray.midpoint,
                size: [length, width],
                color,
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                rotation: dy.atan2(dx),
                alpha,
                billboard: 1.0,
                contact_plane: [0., 0., 0., 1.],
                ceiling_plane: [0., 0., 0., 1.],
            });
        }
        if vertices.is_empty() {
            return;
        }
        self.queue
            .write_buffer(&self.scene_view.uniform_buffer, 0, bytemuck::cast_slice(&[*uniforms]));
        let vertex_buffer = self.geometry_ring.alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Tracer Ray FX Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            render_pass.set_pipeline(&self.additive_pipeline);
            render_pass.set_bind_group(0, &self.scene_view.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, &self.default_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));
            render_pass.set_vertex_buffer(1, vertex_buffer.slice(..));
            render_pass.draw(0..4, 0..vertices.len() as u32);
        }
        self.stats.draw_calls += 1;
        self.stats.particles_rendered += vertices.len();
    }

    /// C++ `W3DSmudgeManager::render`: copy the scene, then draw the smudge
    /// quads sampling it into `scene`'s pass.
    pub fn render_heat_haze(
        &mut self,
        scene: &mut dyn ww3d_gpu::scene_pass::SceneRecorder,
        scene_source: Option<&wgpu::Texture>,
        smudges: &[crate::effects::heat_haze::HeatHazeSmudge],
        uniforms: &ParticleUniforms,
    ) {
        self.render_heat_haze_with_detail(scene, scene_source, smudges, uniforms, false, None);
    }

    pub fn render_heat_haze_with_detail(
        &mut self,
        scene: &mut dyn ww3d_gpu::scene_pass::SceneRecorder,
        scene_source: Option<&wgpu::Texture>,
        smudges: &[crate::effects::heat_haze::HeatHazeSmudge],
        uniforms: &ParticleUniforms,
        enhanced: bool,
        clip: Option<[u32; 4]>,
    ) {
        let (vertices, indices) = crate::effects::heat_haze::heat_haze_gpu_mesh(
            smudges,
            &uniforms.view_matrix,
            &uniforms.projection_matrix,
            [0.5, 0.5],
            [1.0, 1.0],
        );
        if vertices.is_empty() || indices.is_empty() {
            return;
        }
        // C++ `W3DSmudgeManager::render` CopyRects of the backbuffer into
        // `m_backgroundTexture` so the 5-vertex quads can sample the scene
        // while writing the color target.
        if let Some(source) = scene_source {
            self.copy_scene_for_heat_haze(scene.encoder(), source);
        }
        self.queue
            .write_buffer(&self.scene_view.uniform_buffer, 0, bytemuck::cast_slice(&[*uniforms]));
        let vertex_buffer = self.geometry_ring.alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));
        let index_buffer = self.geometry_ring.alloc(&self.device, &self.queue, bytemuck::cast_slice(&indices));
        {
            let render_pass = scene.scene_pass();
            if let Some([x, y, w, h]) = clip {
                render_pass.set_scissor_rect(x, y, w, h);
            }
            render_pass.set_pipeline(if enhanced {
                &self.heat_detail_pipeline
            } else {
                &self.heat_haze_pipeline
            });
            render_pass.set_bind_group(0, &self.scene_view.uniform_bind_group, &[]);
            let scene_bind_group = self
                .scene_copy_bind_group
                .as_ref()
                .unwrap_or(&self.default_bind_group);
            render_pass.set_bind_group(1, scene_bind_group, &[]);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            render_pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
            if let (Some(_), Some(source)) = (clip, scene_source) {
                render_pass.set_scissor_rect(0, 0, source.width(), source.height());
            }
        }
        self.stats.draw_calls += 1;
    }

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

        self.queue
            .write_buffer(&self.scene_view.uniform_buffer, 0, bytemuck::cast_slice(&[*uniforms]));

        // C++ flushDecals batches by texture + ShadowType. Group the same way.
        let mut groups: Vec<(String, u32, Vec<DecalVertex>)> = Vec::new();
        for decal in decals {
            let Some(lattice) = build_decal_lattice(decal, ground_height) else {
                continue;
            };
            let texture_name = if decal.texture_name.is_empty()
                || decal.texture_name.contains('.')
                || decal.shadow_type == SHADOW_PROJECTION_TYPE
            {
                decal.texture_name.clone()
            } else {
                format!("{}.tga", decal.texture_name)
            };
            if !texture_name.is_empty() {
                self.ensure_clamped_decal_texture(&texture_name);
            }
            let key = (texture_name, decal.shadow_type);
            append_draped_decal(decal_batch_vertices(&mut groups, key), &lattice);
        }

        if groups.is_empty() {
            return;
        }

        let start_time = crate::ClientInstant::now();
        for (texture_name, shadow_type, vertices) in groups {
            let vertex_buffer = self.geometry_ring.alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));
            {
                let pipeline = if shadow_type == SHADOW_ADDITIVE_DECAL_TYPE {
                    &self.decal_additive_pipeline
                } else if shadow_type == SHADOW_DECAL_TYPE {
                    &self.decal_modulate_pipeline
                } else {
                    &self.decal_pipeline
                };
                let bind_group = self
                    .texture_bind_groups
                    .get(&texture_name)
                    .unwrap_or(&self.default_bind_group);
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

    /// Load texture for particles
    pub fn load_texture(
        &mut self,
        name: &str,
        texture_data: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        if texture_data.is_empty() {
            return Err("Texture data is empty".into());
        }

        let image = image::load_from_memory(texture_data)?;
        self.load_texture_image(name, &image, false)
    }

    /// Upload an already decoded texture.  The engine filesystem resolver
    /// produces decoded TGA/DDS images for authored particle names, while the
    /// asset pipeline uses [`Self::load_texture`] for raw loaded bytes.
    fn load_texture_image(
        &mut self,
        name: &str,
        image: &DynamicImage,
        clamp: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let rgba = image.to_rgba8();
        let (width, height) = image.dimensions();

        // Retain the original texels for close-ups. The trilinear sprite
        // sampler needs the smaller levels when the camera pulls back.
        // Clamped decals intentionally retain their single authored level.
        let texture = if clamp {
            self.device.create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: Some("Decal Texture"),
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &rgba,
            )
        } else {
            ww3d_gpu::mips::create_rgba8_texture_with_mips(
                &self.device, &self.queue, "Particle Texture",
                wgpu::TextureFormat::Rgba8Unorm, width, height, &rgba,
            )
        };
        let texture_bytes = |texture: &wgpu::Texture| -> usize {
            (0..texture.mip_level_count()).map(|level| {
                let w = (texture.width() >> level).max(1) as usize;
                let h = (texture.height() >> level).max(1) as usize;
                w * h * 4
            }).sum()
        };
        let uploaded = texture_bytes(&texture);

        let bind_group = Self::create_texture_bind_group(
            &self.device,
            &self.texture_bind_group_layout,
            &texture,
            clamp,
        );

        let replaced = self.texture_atlas.insert(name.to_string(), texture);
        self.stats.gpu_memory_used = self.stats.gpu_memory_used
            .saturating_sub(replaced.as_ref().map_or(0, texture_bytes))
            .saturating_add(uploaded);
        self.texture_bind_groups
            .insert(name.to_string(), bind_group);
        // An archive may become available after an early presentation frame,
        // or AssetManager may upload the same texture later.  A successful
        // upload must reopen the exact-name path rather than preserve an old
        // miss forever.
        // Fingerprint decoded pixels once per upload, independent of container.
        if let Some((w, h, hash, _)) = sprite_material(name) {
            if (width, height) == (w, h) && crc32fast::hash(rgba.as_raw()) == hash {
                self.retail_field_textures.insert(name.to_owned());
            } else {
                self.retail_field_textures.remove(name);
            }
        }
        self.unavailable_textures.remove(name);
        Ok(())
    }

    fn ensure_authored_texture_loaded(&mut self, name: &str) {
        if name == "default"
            || self.texture_bind_groups.contains_key(name)
            || self.unavailable_textures.contains(name)
        {
            return;
        }

        match crate::display::image::load_image_from_engine_filesystem(name) {
            Ok(image) => {
                if let Err(error) = self.load_texture_image(name, &image, false) {
                    log::warn!("failed to upload particle texture {name}: {error}");
                    self.unavailable_textures.insert(name.to_string());
                }
            }
            Err(error) => {
                log::debug!("particle texture {name} is unavailable: {error}");
                self.unavailable_textures.insert(name.to_string());
            }
        }
    }

    /// C++ decal textures use clamp and no mip filtering.
    fn ensure_clamped_decal_texture(&mut self, name: &str) {
        if name == "default"
            || self.texture_bind_groups.contains_key(name)
            || self.unavailable_textures.contains(name)
        {
            return;
        }
        match crate::display::image::load_image_from_engine_filesystem(name) {
            Ok(image) => {
                if let Err(error) = self.load_texture_image(name, &image, true) {
                    log::warn!("failed to upload decal texture {name}: {error}");
                    self.unavailable_textures.insert(name.to_string());
                }
            }
            Err(error) => {
                log::debug!("decal texture {name} is unavailable: {error}");
                self.unavailable_textures.insert(name.to_string());
            }
        }
    }

    /// Preload exact `ParticleName` assets before the first live effect frame.
    ///
    /// This is the WGPU counterpart of C++
    /// `ParticleSystemManager::preloadAssets` → `Display::preloadTextureAssets`.
    /// It is also safe to call before a renderer is registered: the live draw
    /// path repeats the same idempotent check if a texture was not preloaded.
    pub fn preload_authored_textures(&mut self, names: &[String]) {
        for name in names {
            // The explicit C++ preload phase happens after asset initialization
            // and is the right time to retry a one-off early lookup miss.
            self.unavailable_textures.remove(name);
            self.ensure_authored_texture_loaded(name);
        }
    }

    /// Create default white texture
    fn create_default_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Default Particle Texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // Upload white pixel.  The old implementation encoded a copy but
        // never submitted that encoder, leaving fallback particles with
        // undefined GPU contents.  A queue write is immediate and matches the
        // texture upload path used for actual authored particle images.
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        texture
    }

    /// Create bind group for texture
    fn create_texture_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        texture: &wgpu::Texture,
        clamp: bool,
    ) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let address = if clamp {
            wgpu::AddressMode::ClampToEdge
        } else {
            wgpu::AddressMode::Repeat
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(if clamp {
                "Decal Texture Sampler"
            } else {
                "Particle Texture Sampler"
            }),
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: if clamp {
                wgpu::MipmapFilterMode::Nearest
            } else {
                wgpu::MipmapFilterMode::Linear
            },
            ..Default::default()
        });

        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Particle Texture Bind Group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        })
    }

    /// C++ `W3DSmudgeManager::render` `background->Copy(..., backBuffer)`.
    fn copy_scene_for_heat_haze(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        source: &wgpu::Texture,
    ) {
        if !source.usage().contains(wgpu::TextureUsages::COPY_SRC) || source.sample_count() != 1 {
            return;
        }
        let size = source.size();
        let format = source.format();
        let rebuild = self
            .scene_copy
            .as_ref()
            .is_none_or(|tex| tex.size() != size || tex.format() != format);
        if rebuild {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Heat Haze Scene Copy"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Heat Haze Scene Bind Group"),
                layout: &self.texture_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.heat_haze_sampler),
                    },
                ],
            });
            self.scene_copy = Some(texture);
            self.scene_copy_bind_group = Some(bind_group);
        }
        let Some(dest) = self.scene_copy.as_ref() else {
            return;
        };
        encoder.copy_texture_to_texture(
            source.as_image_copy(),
            dest.as_image_copy(),
            wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::particle_system::ParticleInfo;
    use super::*;
    use parking_lot::Mutex;

    #[test]
    fn decal_batches_flush_at_each_original_texture_or_type_boundary() {
        crate::test_support::ensure_ambient_host();
        let mut groups = Vec::new();
        let vertex = |stamp| DecalVertex {
            position: [stamp, 0.0, 0.0],
            ..DecalVertex::zeroed()
        };
        for (texture, kind, stamp) in [
            ("A.tga", 2, 1.0),
            ("A.tga", 2, 2.0),
            ("B.tga", 2, 3.0),
            ("A.tga", 2, 4.0),
            ("A.tga", 1, 5.0),
            ("A.tga", 2, 6.0),
        ] {
            decal_batch_vertices(&mut groups, (texture.into(), kind)).push(vertex(stamp));
        }
        let actual: Vec<_> = groups
            .iter()
            .map(|(texture, kind, vertices)| {
                (
                    texture.as_str(),
                    *kind,
                    vertices
                        .iter()
                        .map(|vertex| vertex.position[0])
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            actual,
            vec![
                ("A.tga", 2, vec![1.0, 2.0]),
                ("B.tga", 2, vec![3.0]),
                ("A.tga", 2, vec![4.0]),
                ("A.tga", 1, vec![5.0]),
                ("A.tga", 2, vec![6.0]),
            ]
        );
    }

    #[test]
    fn decal_lattice_uses_explicit_receiving_ground_height() {
        let decal = DecalRenderItem {
            position: Vec3::new(10.0, 20.0, 3.0),
            size: 4.0,
            size_x: 0.0,
            size_y: 0.0,
            rotation: 0.0,
            color: [1.0; 4],
            texture_name: String::new(),
            shadow_type: 0,
            uv_offset: [0.0; 2],
            layer_height: None,
        };
        let calls = std::cell::Cell::new(0usize);
        let ground_height = |_: f32, _: f32| {
            calls.set(calls.get() + 1);
            Some(7.0)
        };
        let lattice = build_decal_lattice(&decal, Some(&ground_height))
            .expect("valid decal lattice");
        assert_eq!(calls.get(), (lattice.cells_x + 1) * (lattice.cells_y + 1));
        assert!(
            lattice.vertices.iter().all(|vertex| {
                (vertex.position[2] - (7.0 + DECAL_HEIGHT_LIFT)).abs() < f32::EPSILON
            }),
            "every draped decal point must use the explicit receiving terrain height"
        );
    }

    #[test]
    fn decal_lattice_clamps_to_bridge_layer_height_like_cpp() {
        let decal = DecalRenderItem {
            position: Vec3::new(10.0, 20.0, 25.0),
            size: 4.0,
            size_x: 4.0,
            size_y: 4.0,
            rotation: 0.0,
            color: [1.0; 4],
            texture_name: String::new(),
            shadow_type: 0,
            uv_offset: [0.0; 2],
            layer_height: Some(26.5),
        };
        // Terrain is below the bridge on the left (x < 10) and above on the right (x >= 10).
        let ground_height = |x: f32, _: f32| Some(if x < 10.0 { 5.0 } else { 30.0 });
        let lattice = build_decal_lattice(&decal, Some(&ground_height))
            .expect("valid bridge decal lattice");
        for vertex in &lattice.vertices {
            let expected = if vertex.position[0] < 10.0 { 26.5 } else { 30.0 };
            assert!(
                (vertex.position[2] - expected).abs() < f32::EPSILON,
                "C++ W3DProjectedShadow.cpp:1026 max(terrainHeight, layerHeight) mismatch at x={}",
                vertex.position[0]
            );
        }
    }

    static HEAT_SMUDGE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn test_system(particle_type: ParticleType, depth: u32) -> ParticleSystem {
        let mut template = ParticleSystemTemplate::new("test".to_string());
        template.info_mut().particle_type = particle_type;
        template.info_mut().volume_particle_depth = depth;
        ParticleSystem::new(Arc::new(template), 1, false)
    }

    #[test]
    fn test_particle_vertex_layout() {
        crate::test_support::ensure_ambient_host();
        // Test that ParticleVertex is correctly sized and aligned
        assert_eq!(std::mem::size_of::<ParticleVertex>(), 96);
        assert_eq!(std::mem::align_of::<ParticleVertex>(), 4);
        assert_eq!(std::mem::offset_of!(ParticleVertex, position), 0);
        assert_eq!(std::mem::offset_of!(ParticleVertex, size), 12);
        assert_eq!(std::mem::offset_of!(ParticleVertex, color), 20);
        assert_eq!(std::mem::offset_of!(ParticleVertex, uv_rect), 36);
        assert_eq!(std::mem::offset_of!(ParticleVertex, rotation), 52);
        assert_eq!(std::mem::offset_of!(ParticleVertex, alpha), 56);
        assert_eq!(std::mem::offset_of!(ParticleVertex, billboard), 60);
    }

    #[test]
    fn test_particle_batch() {
        crate::test_support::ensure_ambient_host();
        let mut batch = ParticleBatch::new(ParticleShaderType::Alpha, "test.tga".to_string());
        assert_eq!(batch.vertices.len(), 0);
        assert!(batch.dirty);
    }
    #[test]
    fn streak_system_emits_polyline_segments_in_creation_order() {
        crate::test_support::ensure_ambient_host();
        let mut template = ParticleSystemTemplate::new("test".into());
        template.info_mut().particle_type = ParticleType::Streak;
        template.info_mut().shader_type = ParticleShaderType::Additive;
        let mut system = ParticleSystem::new(Arc::new(template), 1, false);
        let mut first = ParticleInfo::default();
        first.position = Vec3::new(0.0, 0.0, 2.0);
        first.size = 0.5;
        first.color_keys[0].color = [1.0, 0.0, 0.0];
        let mut second = ParticleInfo::default();
        second.position = Vec3::new(4.0, 3.0, 2.0);
        second.size = 0.5;
        second.color_keys[0].color = [0.0, 1.0, 0.0];
        let mut third = ParticleInfo::default();
        third.position = Vec3::new(4.0, 3.0, 6.0);
        third.size = 0.25;
        third.color_keys[0].color = [0.0, 0.0, 1.0];
        system.push_particle(Particle::new(&first, 0, 0));
        system.push_particle(Particle::new(&second, 1, 0));
        system.push_particle(Particle::new(&third, 2, 0));

        let vertices = bake_particle_system_gpu_mesh(&system);
        assert_eq!(vertices.len(), 2);
        assert_eq!(vertices[0].position, [2.0, 1.5, 2.0]);
        assert_eq!(vertices[0].size[0], 5.0);
        assert_eq!(vertices[0].color, [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(vertices[0].alpha, 0.0);
        assert_eq!(vertices[1].position, [4.0, 3.0, 4.0]);
        assert_eq!(vertices[1].size[0], 4.0);
        assert_eq!(vertices[1].size[1], 0.25);
        assert_eq!(vertices[1].color[2], 1.0);
        let mut ribbon = Vec::new();
        append_streak_polyline(&mut ribbon, &system, true);
        assert_eq!(ribbon[0].uv_rect, [4., 3., 0., 0.5]);
        assert_eq!(ribbon[1].uv_rect, [0., 0., 4., 0.5]);
        assert_eq!(vertices[1].uv_rect, [0., 0., 1., 1.]);
        system.push_particle(Particle::new(&first, 3, 0));
        ribbon.clear();
        append_streak_polyline(&mut ribbon, &system, true);
        assert_eq!(ribbon[2].contact_plane[..3], ribbon[1].color[..3]);
    }

    #[test]
    fn ground_aligned_particles_disable_camera_billboard() {
        crate::test_support::ensure_ambient_host();
        let mut template = ParticleSystemTemplate::new("ground".to_string());
        template.info_mut().particle_type = ParticleType::Particle;
        template.info_mut().is_ground_aligned = true;
        let system = ParticleSystem::new(Arc::new(template), 1, false);
        let info = ParticleInfo::default();
        let particle = Particle::new(&info, 0, 0);
        let vertex = bake_particle_gpu_vertex(&particle, &system);
        assert_eq!(vertex.billboard, 0.0);
        assert!(!system.should_billboard());
    }

    /// C++ PointGroup `!Billboard` keeps Z constant (Z-up ground = world-XY).
    /// Host is Y-up, so the live collect path must emit world-XZ quads.
    #[test]
    fn collect_system_particles_emits_world_xz_quads_when_ground_aligned() {
        crate::test_support::ensure_ambient_host();
        let mut template = ParticleSystemTemplate::new("ground".to_string());
        template.info_mut().particle_type = ParticleType::Particle;
        template.info_mut().is_ground_aligned = true;
        let mut system = ParticleSystem::new(Arc::new(template), 1, false);
        let mut info = ParticleInfo::default();
        info.position = Vec3::new(10.0, 5.0, 20.0);
        info.size = 4.0;
        system.push_particle(Particle::new(&info, 0, 0));

        let vertices = bake_particle_system_gpu_mesh(&system);
        assert_eq!(vertices.len(), 1);
        assert_eq!(vertices[0].billboard, 0.0);
        assert!(!system.should_billboard());

        let corners = expand_particle_world_corners(&vertices[0]);
        for corner in corners {
            assert!(
                (corner[1] - 5.0).abs() < 1e-5,
                "ground-aligned quad must stay on world-XZ (Y-up); got {corner:?}"
            );
        }
        let spans_x = corners.iter().any(|c| (c[0] - 10.0).abs() > 0.1);
        let spans_z = corners.iter().any(|c| (c[2] - 20.0).abs() > 0.1);
        assert!(
            spans_x && spans_z,
            "quad must extend in X and Z, not stand up: {corners:?}"
        );

        let shader = include_str!("shaders/particle_vertex.wgsl");
        assert!(
            shader.contains("up = vec3<f32>(0.0, 0.0, 1.0)"),
            "live vertex shader must use world-Z as the ground-quad V axis (Y-up host)"
        );
        assert!(
            shader.contains("if uniforms.source_z_up != 0u")
                && shader.contains("up = vec3<f32>(0.0, 1.0, 0.0)"),
            "source Z-up draws require XY while default host draws retain XZ"
        );
    }

    #[test]
    fn volume_particle_emits_default_depth_layers() {
        crate::test_support::ensure_ambient_host();
        let system = test_system(ParticleType::VolumeParticle, 0);
        let mut info = ParticleInfo::default();
        info.position = Vec3::new(0.0, 0.0, 3.0);
        info.size = 6.0;
        info.alpha_keys[0].value = 0.75;
        let particle = Particle::new(&info, 0, 0);
        let mut batch = ParticleBatch::new(ParticleShaderType::Alpha, "test.tga".to_string());

        batch.add_volume_particle(&particle, &system, [0.0, 0.0, 0.0]);

        assert_eq!(batch.vertices.len(), OPTIMUM_VOLUME_PARTICLE_DEPTH as usize);
        assert!(
            batch
                .vertices
                .iter()
                .all(|vertex| vertex.alpha == particle.alpha)
        );
        assert_eq!(
            batch.vertices.first().unwrap().position,
            particle.position.to_array()
        );
        assert!(batch.vertices.last().unwrap().position[2] < particle.position.z);
    }

    #[test]
    fn particle_stats_frame_reset_preserves_gpu_memory() {
        crate::test_support::ensure_ambient_host();
        let mut stats = ParticleRenderStats {
            particles_rendered: 17,
            source_particle_count: 17,
            batches_rendered: 3,
            draw_calls: 3,
            gpu_memory_used: 4096,
            render_time_ms: 2.5,
        };

        stats.reset_frame_counters();

        assert_eq!(stats.particles_rendered, 0);
        assert_eq!(stats.source_particle_count, 0);
        assert_eq!(stats.batches_rendered, 0);
        assert_eq!(stats.draw_calls, 0);
        assert_eq!(stats.gpu_memory_used, 4096);
        assert_eq!(stats.render_time_ms, 0.0);
    }

    fn smudge_named_system(type_name: &str, particle_type: ParticleType) -> ParticleSystem {
        let mut template = ParticleSystemTemplate::new("heat".to_string());
        template.info_mut().particle_type = particle_type;
        template.info_mut().particle_type_name = type_name.to_string();
        ParticleSystem::new(Arc::new(template), 1, false)
    }

    fn live_particle(x: f32, y: f32, z: f32, size: f32, alpha: f32) -> Particle {
        let mut info = ParticleInfo::default();
        info.position = Vec3::new(x, y, z);
        info.size = size;
        let mut particle = Particle::new(&info, 0, 0);
        particle.alpha = alpha;
        particle
    }

    #[test]
    fn particle_type_name_smud_matches_cpp_dword_prefix() {
        crate::test_support::ensure_ambient_host();
        assert!(particle_type_name_is_smud("SMUD"));
        assert!(particle_type_name_is_smud("SMUDGE RESERVED"));
        assert!(particle_type_name_is_smud("SMUDjetExhaust.tga"));
        assert!(!particle_type_name_is_smud("smudge.tga"));
        assert!(!particle_type_name_is_smud("SMU"));
        assert!(!particle_type_name_is_smud("EXSmokePuff.tga"));
        assert!(!particle_type_name_is_smud(""));
    }

    #[test]
    fn smud_prefix_system_feeds_smudge_manager_not_sprites() {
        crate::test_support::ensure_ambient_host();
        let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
        begin_particle_heat_smudge_frame();

        let mut system = smudge_named_system("SMUDGE RESERVED", ParticleType::Particle);
        system.push_particle(live_particle(10.0, 20.0, 30.0, 8.0, 0.4));
        let mut dead = live_particle(1.0, 1.0, 1.0, 4.0, 1.0);
        dead.lifetime_left = 0;
        system.push_particle(dead);
        let mut culled = live_particle(2.0, 2.0, 2.0, 4.0, 1.0);
        culled.is_culled = true;
        system.push_particle(culled);

        assert!(bake_particle_system_gpu_mesh(&system).is_empty());
        assert_eq!(feed_system_heat_smudges(&system, &mut |lo, _| lo), 1);

        let items = get_smudge_manager()
            .lock()
            .unwrap()
            .collect_decal_render_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].position, Vec3::new(10.0, 20.0, 30.0));
        assert_eq!(items[0].size, 8.0);
        assert!((items[0].color[3] - 0.4).abs() < f32::EPSILON);

        let smudges = get_smudge_manager().lock().unwrap().collect_used_smudges();
        assert_eq!(smudges.len(), 1);
        assert!(smudges[0].offset.x >= -0.06 && smudges[0].offset.x <= 0.06);
        assert!(smudges[0].offset.y >= -0.03 && smudges[0].offset.y <= 0.03);

        begin_particle_heat_smudge_frame();
        assert!(
            get_smudge_manager()
                .lock()
                .unwrap()
                .collect_decal_render_items()
                .is_empty()
        );
    }

    #[test]
    fn explicit_smudge_owner_feeds_only_the_receiving_manager() {
        crate::test_support::ensure_ambient_host();
        let receiving = Arc::new(std::sync::Mutex::new(
            crate::system::smudge::SmudgeManager::new(),
        ));
        let foreign = Arc::new(std::sync::Mutex::new(
            crate::system::smudge::SmudgeManager::new(),
        ));
        begin_particle_heat_smudge_frame_on(&receiving);
        begin_particle_heat_smudge_frame_on(&foreign);

        let mut system = smudge_named_system("SMUDjetExhaust.tga", ParticleType::Particle);
        system.push_particle(live_particle(10.0, 20.0, 30.0, 8.0, 0.4));
        assert_eq!(
            feed_system_heat_smudges_on(&system, &mut |lo, _| lo, &receiving),
            1
        );

        assert_eq!(
            receiving.lock().unwrap().collect_decal_render_items().len(),
            1
        );
        assert!(
            foreign
                .lock()
                .unwrap()
                .collect_decal_render_items()
                .is_empty()
        );
    }

    #[test]
    fn heat_effects_off_skips_smudge_insert_and_sprites() {
        crate::test_support::ensure_ambient_host();
        let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
        let previous = game_engine::common::global_data::read().use_heat_effects;
        game_engine::common::global_data::write().use_heat_effects = false;
        begin_particle_heat_smudge_frame();

        let mut system = smudge_named_system("SMUDjetExhaust.tga", ParticleType::Smudge);
        system.push_particle(live_particle(0.0, 0.0, 5.0, 3.0, 0.8));

        let feed_count = feed_system_heat_smudges(&system, &mut |lo, _| lo);
        let empty_mesh = bake_particle_system_gpu_mesh(&system).is_empty();
        let empty_items = get_smudge_manager()
            .lock()
            .unwrap()
            .collect_decal_render_items()
            .is_empty();

        game_engine::common::global_data::write().use_heat_effects = previous;
        begin_particle_heat_smudge_frame();

        assert!(empty_mesh);
        assert_eq!(feed_count, 0);
        assert!(empty_items);
    }

    #[test]
    fn smudge_type_without_smud_prefix_does_not_take_heat_path() {
        crate::test_support::ensure_ambient_host();
        let mut system = smudge_named_system("HeatHaze.tga", ParticleType::Smudge);
        system.push_particle(live_particle(4.0, 5.0, 6.0, 2.5, 0.55));

        assert!(system.is_using_smudge());
        assert!(!system_is_heat_smudge(&system));
        assert!(bake_particle_system_gpu_mesh(&system).is_empty());
        assert_eq!(feed_system_heat_smudges(&system, &mut |lo, _| lo), 0);
    }

    #[test]
    fn ordinary_particle_does_not_feed_heat_smudges() {
        crate::test_support::ensure_ambient_host();
        let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
        begin_particle_heat_smudge_frame();

        let mut system = smudge_named_system("EXSmokePuff.tga", ParticleType::Particle);
        system.push_particle(live_particle(1.0, 2.0, 3.0, 1.0, 1.0));

        assert!(!system.is_using_smudge());
        assert!(!system_is_heat_smudge(&system));
        assert_eq!(feed_system_heat_smudges(&system, &mut |lo, _| lo), 0);
        assert_eq!(bake_particle_system_gpu_mesh(&system).len(), 1);
        assert!(
            get_smudge_manager()
                .lock()
                .unwrap()
                .collect_decal_render_items()
                .is_empty()
        );

        begin_particle_heat_smudge_frame();
    }

    #[test]
    fn multiply_blend_is_dest_times_src_not_subtract_to_black() {
        crate::test_support::ensure_ambient_host();
        let blend = particle_multiply_color_blend();
        assert_eq!(blend.src_factor, wgpu::BlendFactor::Zero);
        assert_eq!(blend.dst_factor, wgpu::BlendFactor::Src);
        assert_eq!(blend.operation, wgpu::BlendOperation::Add);
        let dest = 0.8_f32;
        let src = 0.5_f32;
        let src_term = src * blend_factor_value(src, dest, blend.src_factor);
        let dest_term = dest * blend_factor_value(src, dest, blend.dst_factor);
        let out = src_term + dest_term;
        assert!((out - dest * src).abs() < 1.0e-5);
        assert!((out - 0.4).abs() < 1.0e-5);
    }

    fn blend_factor_value(src: f32, dest: f32, factor: wgpu::BlendFactor) -> f32 {
        match factor {
            wgpu::BlendFactor::Zero => 0.0,
            wgpu::BlendFactor::One => 1.0,
            wgpu::BlendFactor::Src => src,
            wgpu::BlendFactor::Dst => dest,
            _ => panic!("unexpected factor"),
        }
    }
    #[test]
    fn sea_particle_capture_freezes_its_cull_and_leaves_scene_heat_rng_untouched() {
        crate::test_support::ensure_ambient_host();
        let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
        let mut manager = ParticleSystemManager::new();
        for (id, name) in [(1, "Reflection"), (2, "Main"), (3, "SMUDGE RESERVED")] {
            let mut template = ParticleSystemTemplate::new(name.into());
            template.info_mut().particle_type = ParticleType::Particle;
            template.info_mut().particle_type_name = name.into();
            template.info_mut().shader_type = ParticleShaderType::Alpha;
            template.info_mut().priority = ParticlePriorityType::AlwaysRender;
            manager.create_particle_system_with_id_and_random(
                &Arc::new(template), id, false, &mut |lo, _| lo,
            ).unwrap();
            let x = if id == 1 { 100. } else { 0. };
            manager.admit_particle(id, live_particle(x, 0., 0., 2., 0.75)).unwrap();
        }
        let uniforms = ParticleUniforms::default();
        manager.seed_presentation_random(72);
        manager.cull_particles_to_visible_box([100., 0., 0.], [10.; 3], 512);
        let mirror = manager.prepare_sea_particle_frame(&uniforms).unwrap();
        manager.cull_particles_to_visible_box([0.; 3], [10.; 3], 512);
        let heat_only = manager.prepare_sea_particle_frame(&uniforms).unwrap();
        let scene = manager.prepare_render_frame(&uniforms, true).unwrap();
        assert_eq!(mirror.batches.len(), 1);
        assert_eq!(mirror.batches[0].texture_name, "Reflection");
        assert_eq!(scene.batches.len(), 1);
        assert_eq!(scene.batches[0].texture_name, "Main");
        assert!(heat_only.heat_smudges().is_empty());
        assert_eq!(scene.heat_smudges().len(), 1);
        manager.seed_presentation_random(72);
        let control = manager.prepare_render_frame(&uniforms, true).unwrap();
        assert_eq!(scene.heat_smudges(), control.heat_smudges());
    }

    #[test]
    fn prepared_particle_frame_keeps_real_manager_order_culling_and_peer_identity() {
        crate::test_support::ensure_ambient_host();
        let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
        fn owner(x: f32) -> ParticleSystemManager {
            let mut manager = ParticleSystemManager::new();
            for (id, texture) in [(19, "FirstTexture"), (3, "SecondTexture")] {
                let mut template = ParticleSystemTemplate::new(texture.into());
                template.info_mut().particle_type = ParticleType::Particle;
                template.info_mut().particle_type_name = texture.into();
                template.info_mut().shader_type = ParticleShaderType::Alpha;
                template.info_mut().priority = ParticlePriorityType::AlwaysRender;
                manager
                    .create_particle_system_with_id_and_random(
                        &Arc::new(template),
                        id,
                        false,
                        &mut |lo, _| lo,
                    )
                    .unwrap();
                manager
                    .admit_particle(id, live_particle(x, 0.0, 0.0, 2.0, 0.75))
                    .unwrap();
                manager
                    .admit_particle(id, live_particle(1000.0, 0.0, 0.0, 2.0, 0.75))
                    .unwrap();
            }
            manager.cull_particles_to_visible_box([0.0; 3], [10.0; 3], 512);
            manager
        }
        let mut first = owner(2.0);
        let mut peer = owner(7.0);
        let uniforms = ParticleUniforms {
            particle_count: 4,
            time: 3.0,
            ..Default::default()
        };
        let frame = ParticleRenderFrame::prepare(&first.draw_particle_systems(), &uniforms, &mut Default::default());
        let frozen = frame.clone();
        assert_eq!(frame.uniforms, uniforms);
        assert_eq!(frame.batches.len(), 2);
        assert_eq!(frame.batches[0].texture_name, "FirstTexture");
        assert_eq!(frame.batches[1].texture_name, "SecondTexture");
        assert_eq!(frame.particles_rendered, 2);
        assert_eq!(frame.batches[0].vertices.len(), 1);
        assert_eq!(frame.batches[0].vertices[0].position, [2.0, 0.0, 0.0]);
        assert_eq!(frame.batches[0].shader_type, ParticleShaderType::Alpha);
        let other = ParticleRenderFrame::prepare(&peer.draw_particle_systems(), &uniforms, &mut Default::default());
        assert_eq!(other.batches[0].vertices[0].position, [7.0, 0.0, 0.0]);
        peer.destroy_particle_system(19);
        peer.update(0, 1);
        first.find_particle_system_mut(19).unwrap().particles_mut()[0].position =
            Vec3::new(9.0, 0.0, 0.0);
        first.destroy_particle_system(3);
        assert_eq!(
            frame, frozen,
            "completed vertex/shader/texture/uniform data cannot follow either live owner"
        );
        assert_eq!(
            ParticleRenderFrame::prepare(&first.draw_particle_systems(), &uniforms, &mut Default::default()).batches[0]
                .vertices[0]
                .position,
            [9.0, 0.0, 0.0]
        );
    }
    #[test]
    fn prepared_particle_frame_freezes_smud_values_before_another_preparation() {
        crate::test_support::ensure_ambient_host();
        let _guard = HEAT_SMUDGE_TEST_LOCK.lock();
        let mut system = smudge_named_system("SMUDGE RESERVED", ParticleType::Smudge);
        system.push_particle(live_particle(4.0, 5.0, 6.0, 2.5, 0.55));
        let frame = ParticleRenderFrame::prepare(&[&system], &ParticleUniforms::default(), &mut Default::default());
        assert!(frame.batches.is_empty());
        assert_eq!(frame.heat_smudges().len(), 1);
        assert_eq!(frame.heat_smudges()[0].world_pos, [4.0, 5.0, 6.0]);
        assert_eq!(frame.heat_smudges()[0].size, 2.5);
        assert_eq!(frame.heat_smudges()[0].opacity, 0.55);
        let before = frame.clone();
        let empty = ParticleRenderFrame::prepare(&[], &ParticleUniforms::default(), &mut Default::default());
        assert!(empty.heat_smudges().is_empty());
        assert_eq!(frame, before);
    }
}

/// Grow-only geometry storage for the per-call effect passes (renderer plan
/// R6): each pass appends its vertices/indices at a rising offset with one
/// `write_buffer`, and the cursor rewinds at `begin_frame`. Regions are never
/// reused inside a frame, so every recorded pass keeps its own data until
/// submit; a full buffer is replaced (the old one lives until its passes run).
#[derive(Default)]
struct FrameGeometryRing {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    cursor: u64,
}

/// A sub-range of the ring; `slice(..)` yields exactly the allocation.
struct RingSlice {
    buffer: wgpu::Buffer,
    range: std::ops::Range<u64>,
}

impl RingSlice {
    fn slice(&self, _: std::ops::RangeFull) -> wgpu::BufferSlice<'_> {
        self.buffer.slice(self.range.clone())
    }
}

impl FrameGeometryRing {
    const ALIGN: u64 = 256;

    fn begin_frame(&mut self) {
        self.cursor = 0;
    }

    fn alloc(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> RingSlice {
        let len = bytes.len() as u64;
        let padded = len.max(4).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        let start = self.cursor.next_multiple_of(Self::ALIGN);
        let buffer = match self.buffer.as_ref() {
            Some(buffer) if start + padded <= self.capacity => buffer.clone(),
            _ => {
                let capacity = (self.capacity * 2).max(padded.next_power_of_two()).max(64 * 1024);
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Effects Frame Geometry Ring"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX
                        | wgpu::BufferUsages::INDEX
                        | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                self.buffer = Some(buffer.clone());
                self.capacity = capacity;
                self.cursor = 0;
                buffer
            }
        };
        let start = self.cursor.next_multiple_of(Self::ALIGN);
        if padded == len {
            queue.write_buffer(&buffer, start, bytes);
        } else {
            let mut data = bytes.to_vec();
            data.resize(padded as usize, 0);
            queue.write_buffer(&buffer, start, &data);
        }
        self.cursor = start + padded;
        RingSlice {
            buffer,
            range: start..start + len.max(1),
        }
    }
}

#[cfg(test)]
mod volumetric_gpu_tests {
    use super::super::particle_system::ParticleInfo;
    use super::*;
    use std::sync::Arc;

    /// Renders a bright smoke plume behind a hard foreground depth occluder
    /// through the half-resolution volumetric path. Background pixels pick
    /// up smoke; foreground pixels right up to the silhouette edge must
    /// stay clean because the bilateral composite rejects depth-distant
    /// half-res neighbors.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires a native GPU adapter"]
    fn half_res_volumetric_smoke_protects_foreground_depth_edge() {
        use wgpu::*;
        crate::test_support::ensure_ambient_host();
        let Some(base) = std::env::var_os("GENERALS_BASE_DIR") else {
            eprintln!("volumetric edge test skips without GENERALS_BASE_DIR");
            return;
        };
        {
            use game_engine::common::system::big_file_system::BigArchiveBackend;
            use game_engine::common::system::file_system::{FileSystemBackend, get_file_system};
            let fs = get_file_system();
            let mut files = fs.lock().unwrap();
            let big = files.ensure_backend(BigArchiveBackend::new);
            if let Some(zh) = std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT") {
                big.add_search_path(zh);
            }
            big.add_search_path(base);
            big.init();
        }
        let instance = Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (device, queue) = (Arc::new(device), Arc::new(queue));
        let format = TextureFormat::Rgba8Unorm;
        let mut renderer = ParticleRenderer::new(device.clone(), queue.clone(), format).unwrap();
        renderer.ensure_authored_texture_loaded("EXexplo03.tga");
        assert!(
            renderer.retail_field_textures.contains("EXexplo03.tga"),
            "retail EXexplo03 missing"
        );

        const W: u32 = 128;
        const H: u32 = 128;
        let size = Extent3d { width: W, height: H, depth_or_array_layers: 1 };
        let color = device.create_texture(&TextureDescriptor {
            label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
            format, usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC, view_formats: &[],
        });
        let depth = device.create_texture(&TextureDescriptor {
            label: None, size, mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
            format: ww3d_gpu::SCENE_DEPTH_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        // Minimal occluder pipeline: solid left-half quad writing depth 0.2.
        let occluder_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("occluder"),
            source: ShaderSource::Wgsl(
                r#"
@vertex
fn vs_occ(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4f {
    // Left half of the screen in NDC: x in [-1, 0], y in [-1, 1].
    var pos = array<vec2f, 4>(
        vec2f(-1.0, -1.0), vec2f(0.0, -1.0), vec2f(-1.0, 1.0), vec2f(0.0, 1.0)
    );
    return vec4f(pos[idx], 0.0, 1.0);
}
struct OccOut {
    @location(0) color: vec4f,
    @builtin(frag_depth) depth: f32,
}
@fragment
fn fs_occ() -> OccOut {
    var out: OccOut;
    out.color = vec4f(0.0, 0.0, 0.0, 1.0);
    out.depth = 0.2;
    return out;
}
"#
                .into(),
            ),
        });
        let occluder_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("occluder"),
            layout: None,
            vertex: VertexState {
                module: &occluder_shader,
                entry_point: Some("vs_occ"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &occluder_shader,
                entry_point: Some("fs_occ"),
                targets: &[Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: Some(DepthStencilState {
                format: ww3d_gpu::SCENE_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

        // A wide bank of bright mid-life plume lobes at z = 0, which the
        // symmetric orthographic projection maps to depth 0.5: behind the
        // 0.2 foreground occluder, in front of the 0.9 background.
        let mut template = ParticleSystemTemplate::new("EdgeSmoke".into());
        template.field_shader = FieldShader::Plume { motion: 1.0, density: 1.0 };
        let info = template.info_mut();
        info.particle_type = ParticleType::Particle;
        info.shader_type = ParticleShaderType::Alpha;
        info.particle_type_name = "EXexplo03.tga".into();
        info.is_ground_aligned = false;
        let mut system = ParticleSystem::new_with_random(Arc::new(template), 1, false, &mut |lo, _| lo);
        for x in [-24.0_f32, -8.0, 8.0, 24.0] {
            let mut particle = Particle::new(&ParticleInfo::default(), 3, 60);
            particle.lifetime = 100;
            particle.lifetime_left = 60;
            particle.position = Vec3::new(x, 0.0, 0.0);
            particle.size = 30.0;
            particle.color = [0.6, 0.58, 0.55];
            particle.alpha = 0.85;
            system.push_particle(particle);
        }
        let projection = Mat4::orthographic_rh(-30., 30., -30., 30., -30., 30.).to_cols_array_2d();
        let uniforms = ParticleUniforms { source_z_up: 1, projection_matrix: projection, ..Default::default() };
        let mut frame = ParticleRenderFrame::prepare_owned(&[&system], &uniforms, false, &mut |lo, _| lo);
        frame.scatter.index();

        let color_view = color.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        // Scene: clear color to black and depth to the 0.9 background, then
        // write the 0.2 foreground occluder over the left half.
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("occluder setup"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color_view, depth_slice: None, resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(Color::BLACK), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(Operations { load: LoadOp::Clear(0.9), store: StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&occluder_pipeline);
            pass.draw(0..4, 0..1);
        }
        renderer.render_soft_particles(&mut encoder, &color_view, &depth_view, &frame);

        let buffer = device.create_buffer(&BufferDescriptor {
            label: None,
            size: (W * H * 4) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(color.as_image_copy(), TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(W * 4), rows_per_image: None },
        }, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(MapMode::Read, move |result| tx.send(result).unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap();
        let pixels: Vec<u8> = buffer.slice(..).get_mapped_range().unwrap().to_vec();

        let lum = |x: u32, y: u32| -> u32 {
            let i = ((y * W + x) * 4) as usize;
            pixels[i] as u32 + pixels[i + 1] as u32 + pixels[i + 2] as u32
        };
        let avg_region = |x0: u32, x1: u32| -> f64 {
            let mut total = 0u64;
            let mut count = 0u64;
            for y in (H / 4)..(H * 3 / 4) {
                for x in x0..x1 {
                    total += lum(x, y) as u64;
                    count += 1;
                }
            }
            total as f64 / count.max(1) as f64
        };

        let background = avg_region(80, 120);
        let foreground_interior = avg_region(6, 20);
        let foreground_edge = avg_region(56, 63);
        assert!(
            background > 30.0,
            "smoke visibly shades the background behind the plume: {background}"
        );
        assert!(
            foreground_interior < background * 0.25 + 6.0,
            "foreground interior stays clean: interior {foreground_interior} vs background {background}"
        );
        assert!(
            foreground_edge < foreground_interior + 24.0,
            "no significant smoke bleed onto the occluder at the silhouette: edge {foreground_edge} vs interior {foreground_interior}"
        );
    }
}
