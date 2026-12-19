//! Grow-only frame geometry ring and auxiliary effect passes (weather, tracers/rays, heat haze).

use super::draw::begin_load_pass;
use super::{
    FieldShader, ParticleRenderer, ParticleShaderType, ParticleUniforms, ParticleVertex,
    TracerRayFxRenderInput, WeatherParticle,
};

/// Grow-only geometry storage for the per-call effect passes (renderer plan
/// R6): each pass appends its vertices/indices at a rising offset with one
/// `write_buffer`, and the cursor rewinds at `begin_frame`. Regions are never
/// reused inside a frame, so every recorded pass keeps its own data until
/// submit; a full buffer is replaced (the old one lives until its passes run).
#[derive(Default)]
pub(super) struct FrameGeometryRing {
    buffer: Option<wgpu::Buffer>,
    capacity: u64,
    cursor: u64,
}

/// A sub-range of the ring; `slice(..)` yields exactly the allocation.
pub(super) struct RingSlice {
    buffer: wgpu::Buffer,
    range: std::ops::Range<u64>,
}

impl RingSlice {
    pub(super) fn slice(&self, _: std::ops::RangeFull) -> wgpu::BufferSlice<'_> {
        self.buffer.slice(self.range.clone())
    }
}

impl FrameGeometryRing {
    const ALIGN: u64 = 256;

    pub(super) fn begin_frame(&mut self) {
        self.cursor = 0;
    }

    pub(super) fn alloc(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
    ) -> RingSlice {
        let len = bytes.len() as u64;
        let padded = len.max(4).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        let start = self.cursor.next_multiple_of(Self::ALIGN);
        let buffer = match self.buffer.as_ref() {
            Some(buffer) if start + padded <= self.capacity => buffer.clone(),
            _ => {
                let capacity = (self.capacity * 2)
                    .max(padded.next_power_of_two())
                    .max(64 * 1024);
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

impl ParticleRenderer {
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

        let mut vertices = Vec::with_capacity(particles.len());
        for particle in particles {
            if particle.age >= particle.lifetime || particle.alpha <= 0.0 {
                continue;
            }
            let alpha = (particle.alpha * particle.color[3]).clamp(0.0, 1.0);
            vertices.push(ParticleVertex {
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
            });
        }

        if vertices.is_empty() {
            return;
        }

        self.scene_view.write_raw_uniforms(&self.queue, uniforms);

        let vertex_buffer =
            self.geometry_ring
                .alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));

        let start_time = crate::ClientInstant::now();
        {
            let mut render_pass =
                begin_load_pass(encoder, "Weather Particle Render Pass", view, depth_view);
            let pipeline = self
                .pipelines
                .select_full_res(
                    ParticleShaderType::Alpha,
                    FieldShader::Classic,
                    false,
                    false,
                    false,
                )
                .expect("alpha pipeline exists");
            render_pass.set_pipeline(pipeline);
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
            let p0 = mesh.vertices[0].position;
            let p1 = mesh.vertices[1].position;
            let wx = p1[0] - p0[0];
            let wy = p1[1] - p0[1];
            let wz = p1[2] - p0[2];
            let width = (wx * wx + wy * wy + wz * wz).sqrt().max(0.05);
            let color = mesh.vertices[0].color;
            vertices.push(ParticleVertex {
                position: [
                    (start[0] + end[0]) * 0.5,
                    (start[1] + end[1]) * 0.5,
                    (start[2] + end[2]) * 0.5,
                ],
                size: [length, width],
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
        self.scene_view.write_raw_uniforms(&self.queue, uniforms);
        let vertex_buffer =
            self.geometry_ring
                .alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));
        {
            let mut render_pass =
                begin_load_pass(encoder, "Tracer Ray FX Render Pass", view, depth_view);
            let pipeline = self
                .pipelines
                .select_full_res(
                    ParticleShaderType::Additive,
                    FieldShader::Classic,
                    false,
                    false,
                    false,
                )
                .expect("additive pipeline exists");
            render_pass.set_pipeline(pipeline);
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
        self.scene_view.write_raw_uniforms(&self.queue, uniforms);
        let vertex_buffer =
            self.geometry_ring
                .alloc(&self.device, &self.queue, bytemuck::cast_slice(&vertices));
        let index_buffer =
            self.geometry_ring
                .alloc(&self.device, &self.queue, bytemuck::cast_slice(&indices));
        {
            let render_pass = scene.scene_pass();
            if let Some([x, y, w, h]) = clip {
                render_pass.set_scissor_rect(x, y, w, h);
            }
            render_pass.set_pipeline(self.pipelines.select_heat_haze(enhanced));
            render_pass.set_bind_group(0, &self.scene_view.uniform_bind_group, &[]);
            render_pass.set_bind_group(1, self.scene_copy_bind_group_or_default(), &[]);
            render_pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            render_pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            render_pass.draw_indexed(0..indices.len() as u32, 0, 0..1);
            if let (Some(_), Some(source)) = (clip, scene_source) {
                render_pass.set_scissor_rect(0, 0, source.width(), source.height());
            }
        }
        self.stats.draw_calls += 1;
    }
}
