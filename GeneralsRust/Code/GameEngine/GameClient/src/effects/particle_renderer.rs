//! # GPU Particle Renderer
//!
//! Particle rendering with WGPU.
//! Supports all C++ particle shader modes: additive, alpha, alpha test, multiply.
//! Prepares ordered CPU particle batches and submits instanced GPU draws.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::particle_manager::*;
use super::particle_system::{Particle, ParticleSystem};
use super::weather_complete::WeatherParticle;
use crate::system::smudge::get_smudge_manager;

#[path = "particle_render_frame.rs"]
mod prepared_frame;
// `volumetric_pass.rs` sits beside this file under `effects/`, not in `particle_renderer/`.
mod aux_passes;
mod decal_mesh;
mod draw;
mod particle_quad;
mod pipelines;
#[cfg(test)]
mod tests;
mod textures;
#[path = "gas_volume.rs"]
mod gas_volume;
pub use gas_volume::GasLight;
#[path = "volumetric_pass.rs"]
mod volumetric_pass;

pub use decal_mesh::{DecalVertex, ParticleGroundHeight};
pub use particle_quad::{expand_particle_world_corners, particle_ground_quad_axes};
pub use prepared_frame::{
    COLLAPSE_DUST_SECONDS, CRASH_BREAKUP_SECONDS, CollapseDust, CLOUD_TICKS, CrashBreakup, GunRound, Motor, Wake, Burst, BurstKind, Charge, ChargeKind, SmokingHull, SCAR_SECONDS, SkyBeam, Worksite, Zone, ZoneKind, Liquid, Spout, GroundBlast, NuclearBurst,
    ParticleRenderFrame, SlideSpray, SprayKind, collapse_jets, slide_spray_puffs,
};

/// Material at the pickup point, retained for the lifetime of a drifting puff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupSurface {
    Water,
    Ground(crate::terrain::scorch_mesh::ImpactSurface),
}

// Kept for existing callers of the rotor-only API.
pub use PickupSurface as RotorSurface;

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

/// Smoke, dust and other straight-alpha fields, including their fire light.
pub(crate) const PARTICLE_ALPHA_SHADER: &str = concat!(
    include_str!("../shaders/surface_lights.wgsl"),
    include_str!("../shaders/light_rolloff.wgsl"),
    include_str!("shaders/particle_view.wgsl"),
    "\n",
    include_str!("shaders/particle_contact.wgsl"),
    "\n",
    include_str!("shaders/particle_volume.wgsl"),
    include_str!("shaders/particle_alpha.wgsl"),
    "\n",
    include_str!("shaders/particle_soil.wgsl"),
);

/// Particle vertex data for GPU (matches C++ billboard rendering).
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

/// GPU uniform data for particle rendering.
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

// Only particle draws use the light tail. Decals and heat retain the camera ABI.
#[cfg(test)]
use crate::terrain::terrain_visual::ScatterLight;
use crate::terrain::terrain_visual::SurfacePulses;
#[cfg(test)]
use image::DynamicImage;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ParticleViewUpload {
    camera: ParticleUniforms,
    lights: SurfacePulses,
    sunlight: [f32; 4],
}

/// Particle batch for rendering (groups particles by shader type and texture).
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

impl ParticleBatch {
    pub fn new(shader_type: ParticleShaderType, texture_name: String) -> Self {
        Self {
            shader_type,
            texture_name,
            vertices: Vec::with_capacity(MAX_PARTICLES_PER_BATCH),
            dirty: true,
        }
    }

    /// Add particle to batch.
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

    /// Clear batch.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.dirty = true;
    }
}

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
            smudge.offset = glam::Vec2::new(random(-0.06, 0.06), random(-0.03, 0.03));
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
pub fn feed_system_heat_smudges(
    system: &ParticleSystem,
    random: &mut dyn FnMut(f32, f32) -> f32,
) -> usize {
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
            let start = if index > 1 {
                live[index].color
            } else {
                [0.; 3]
            };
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

/// Particle rendering statistics.
#[derive(Debug, Default)]
pub struct ParticleRenderStats {
    pub particles_rendered: usize,
    /// Source point-group count for diagnostics (C++ getOnScreenParticleCount).
    pub source_particle_count: usize,
    pub batches_rendered: usize,
    pub draw_calls: usize,
    pub gpu_memory_used: usize,
    pub render_time_ms: f64,
    /// Whether the reduced-resolution volumetric pass ran this frame.
    pub volumetric_active: bool,
    /// Dimensions of the reduced-resolution volumetric target when active, else `(0, 0)`.
    pub volumetric_size: (u32, u32),
    /// Particle draw calls routed into the reduced-resolution volumetric pass.
    pub volumetric_draws: usize,
    /// Particle draw calls rendered at full resolution.
    pub full_res_draws: usize,
}

impl ParticleRenderStats {
    fn reset_frame_counters(&mut self) {
        self.particles_rendered = 0;
        self.source_particle_count = 0;
        self.batches_rendered = 0;
        self.draw_calls = 0;
        self.render_time_ms = 0.0;
        self.volumetric_active = false;
        self.volumetric_size = (0, 0);
        self.volumetric_draws = 0;
        self.full_res_draws = 0;
    }
}

/// GPU particle renderer.
pub struct ParticleRenderer {
    /// Per-frame geometry for weather/tracers/heat haze/decals (R6).
    geometry_ring: aux_passes::FrameGeometryRing,
    /// Graphics device
    device: Arc<wgpu::Device>,
    /// Command queue
    queue: Arc<wgpu::Queue>,

    /// Compiled render pipelines for particles, decals, and heat haze.
    pipelines: pipelines::ParticlePipelines,

    // Both passes are encoded before queue submission. Queue writes to a
    // shared buffer would make the mirror draw read the main camera's data.
    scene_view: draw::ParticleViewBuffers,
    sea_view: Option<draw::ParticleViewBuffers>,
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
    sprite_sampler: wgpu::Sampler,
    decal_sampler: wgpu::Sampler,
    heat_haze_sampler: wgpu::Sampler,
    scene_copy: Option<wgpu::Texture>,
    scene_copy_bind_group: Option<wgpu::BindGroup>,

    /// Billboard vertices (quad)
    billboard_buffer: wgpu::Buffer,

    /// Half-resolution offscreen pass for Enhanced volumetric particles.
    volumetric: volumetric_pass::VolumetricPass,
    gas: gas_volume::GasVolume,

    /// Performance stats
    pub stats: ParticleRenderStats,
}

impl ParticleRenderer {
    /// Create new particle renderer.
    pub fn new(
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
        surface_format: wgpu::TextureFormat,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::new_with_depth_format(device, queue, surface_format, ww3d_gpu::SCENE_DEPTH_FORMAT)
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
        let resources = pipelines::ParticlePipelines::build(&device, &queue, surface_format, depth_format);
        let scene_view =
            draw::ParticleViewBuffers::new(&device, &resources.volumetric);
        let default_texture = Self::create_default_texture(&device, &queue);
        let sprite_sampler = Self::create_sprite_sampler(&device, false);
        let decal_sampler = Self::create_sprite_sampler(&device, true);
        let default_bind_group = Self::create_texture_bind_group(
            &device,
            &resources.texture_bind_group_layout,
            &default_texture,
            &sprite_sampler,
        );
        let heat_haze_sampler = Self::create_heat_haze_sampler(&device);

        Ok(Self {
            geometry_ring: aux_passes::FrameGeometryRing::default(),
            device,
            queue,
            pipelines: resources.pipelines,
            scene_view,
            sea_view: None,
            texture_bind_group_layout: resources.texture_bind_group_layout,
            texture_atlas: HashMap::new(),
            texture_bind_groups: HashMap::new(),
            unavailable_textures: HashSet::new(),
            retail_field_textures: HashSet::new(),
            default_texture,
            default_bind_group,
            sprite_sampler,
            decal_sampler,
            heat_haze_sampler,
            scene_copy: None,
            scene_copy_bind_group: None,
            billboard_buffer: resources.billboard_buffer,
            volumetric: resources.volumetric,
            gas: Default::default(),
            stats: ParticleRenderStats::default(),
        })
    }

    /// Enable or disable the reduced-resolution volumetric pass for Enhanced
    /// atmospheric particles. Defaults to `true` when `opaque_depth` is
    /// available; Classic batches always render directly at full resolution.
    pub fn set_volumetric_half_res(&mut self, enabled: bool) {
        self.volumetric.set_enabled(enabled);
    }

    /// Whether the reduced-resolution volumetric pass is enabled.
    #[must_use]
    pub fn volumetric_half_res(&self) -> bool {
        self.volumetric.is_enabled()
    }

    /// Allocated reduced-resolution volumetric target dimensions, or `None` if no
    /// volumetric frame has been rendered yet.
    #[must_use]
    pub fn volumetric_target_size(&self) -> Option<(u32, u32)> {
        self.volumetric.target_size()
    }

    /// Start a frame of effect geometry: the per-call passes (weather,
    /// tracers, heat haze, decals) recorded after this share one ring.
    pub fn begin_effects_frame(&mut self) {
        self.geometry_ring.begin_frame();
    }
}
