//! Instance packing/upload, volumetric vs. full-res batch submission, and auxiliary effect passes.

use std::collections::HashSet;
use std::sync::Arc;

use super::prepared_frame::{self, ParticleRenderFrame};
use super::{
    FieldShader, ParticleRenderer, ParticleShaderType, ParticleSystem, ParticleUniforms,
    ParticleVertex, ParticleViewUpload, get_smudge_manager, volumetric_pass,
};

#[derive(Clone, Copy)]
enum BatchFilter {
    All,
    NonVolumetric,
}

fn vertex_range_for_field(field: FieldShader) -> std::ops::Range<u32> {
    match field {
        FieldShader::Plume { .. } | FieldShader::Fireball
        | FieldShader::Column | FieldShader::Crown | FieldShader::DustFront => 4..12,
        _ => 0..4,
    }
}

/// A pass that loads and stores `view` + `depth_view`, for callers without a
/// shared scene pass.
pub(super) fn begin_load_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    depth_view: &wgpu::TextureView,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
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
    })
}

/// Read-only depth attachment keeps the hardware depth test while letting soft
/// shaders sample the same opaque depth texture in the pass.
fn begin_soft_scene_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    color: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    clip: [u32; 4],
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'e>>,
) -> wgpu::RenderPass<'e> {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Soft scene particles"),
        timestamp_writes,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: None,
            stencil_ops: None,
        }),
        ..Default::default()
    });
    pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
    pass
}

struct BatchDrawRun<'r> {
    pipeline: &'r wgpu::RenderPipeline,
    texture: &'r wgpu::BindGroup,
    instances: std::ops::Range<u64>,
    vertices: std::ops::Range<u32>,
}

/// Coalesces consecutive compatible batches into single instanced draw calls
/// while tracking redundant pipeline/texture bind changes.
struct BatchDrawRecorder<'p, 'pass, 'r> {
    pass: &'p mut wgpu::RenderPass<'pass>,
    pending: Option<BatchDrawRun<'r>>,
    last_pipeline: Option<*const wgpu::RenderPipeline>,
    last_texture: Option<*const wgpu::BindGroup>,
    rendered_batches: usize,
    draw_calls: usize,
}

impl<'p, 'pass, 'r> BatchDrawRecorder<'p, 'pass, 'r> {
    fn new(pass: &'p mut wgpu::RenderPass<'pass>) -> Self {
        Self {
            pass,
            pending: None,
            last_pipeline: None,
            last_texture: None,
            rendered_batches: 0,
            draw_calls: 0,
        }
    }

    fn flush(&mut self, run: BatchDrawRun<'r>) {
        const STRIDE: u64 = std::mem::size_of::<ParticleVertex>() as u64;
        if self.last_pipeline != Some(std::ptr::from_ref(run.pipeline)) {
            self.pass.set_pipeline(run.pipeline);
            self.last_pipeline = Some(std::ptr::from_ref(run.pipeline));
        }
        if self.last_texture != Some(std::ptr::from_ref(run.texture)) {
            self.pass.set_bind_group(1, run.texture, &[]);
            self.last_texture = Some(std::ptr::from_ref(run.texture));
        }
        self.pass.draw(
            run.vertices,
            (run.instances.start / STRIDE) as u32..(run.instances.end / STRIDE) as u32,
        );
        self.draw_calls += 1;
    }

    fn push(
        &mut self,
        pipeline: &'r wgpu::RenderPipeline,
        texture: &'r wgpu::BindGroup,
        instances: &std::ops::Range<u64>,
        vertices: std::ops::Range<u32>,
    ) {
        self.rendered_batches += 1;
        let can_merge = self.pending.as_ref().is_some_and(|run| {
            std::ptr::eq(run.pipeline, pipeline)
                && std::ptr::eq(run.texture, texture)
                && run.vertices == vertices
                && run.instances.end == instances.start
        });
        if can_merge {
            if let Some(run) = &mut self.pending {
                run.instances.end = instances.end;
            }
            return;
        }
        if let Some(run) = self.pending.take() {
            self.flush(run);
        }
        self.pending = Some(BatchDrawRun {
            pipeline,
            texture,
            instances: instances.clone(),
            vertices,
        });
    }

    fn finish(mut self) -> (usize, usize) {
        if let Some(run) = self.pending.take() {
            self.flush(run);
        }
        (self.rendered_batches, self.draw_calls)
    }
}

pub(super) struct ParticleViewBuffers {
    pub(super) uniform_buffer: wgpu::Buffer,
    pub(super) uniform_bind_group: wgpu::BindGroup,
    depth_binding: Option<(wgpu::Texture, wgpu::BindGroup)>,
    instance_buffer: Option<wgpu::Buffer>,
    upload_bytes: Vec<u8>,
    last_instance_bytes: Vec<u8>,
    instance_ranges: Vec<Option<(std::ops::Range<u64>, FieldShader)>>,
    last_upload_bytes: Option<Box<[u8; std::mem::size_of::<ParticleViewUpload>()]>>,
    last_upload_lights_valid: bool,
    sunlight: [f32; 4],
}

impl ParticleViewBuffers {
    pub(super) fn new(device: &wgpu::Device, volume: &volumetric_pass::VolumetricPass) -> Self {
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Particle Uniforms"),
            size: std::mem::size_of::<ParticleViewUpload>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let neutral = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Particle depth disabled"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let uniform_bind_group = volume.make_particle_view_bind_group(
            device, &uniform_buffer, &neutral.create_view(&Default::default()),
        );
        Self {
            uniform_buffer,
            uniform_bind_group,
            depth_binding: None,
            instance_buffer: None,
            upload_bytes: Vec::new(),
            last_instance_bytes: Vec::new(),
            instance_ranges: Vec::new(),
            last_upload_bytes: None,
            last_upload_lights_valid: false,
            sunlight: [0.408248, 0.816497, 0.408248, 1.],
        }
    }

    fn source_sun(&self, z_up: u32) -> [f32; 4] {
        let mut sun = self.sunlight;
        if z_up != 0 {
            sun.swap(1, 2);
        }
        sun
    }

    fn write_upload(
        &mut self,
        queue: &wgpu::Queue,
        prepared: &ParticleRenderFrame,
        skip_if_unchanged: bool,
    ) -> bool {
        let upload = ParticleViewUpload {
            camera: prepared.uniforms,
            lights: prepared.scatter,
            sunlight: self.source_sun(prepared.uniforms.source_z_up),
        };
        let bytes = bytemuck::bytes_of(&upload);
        if skip_if_unchanged
            && self.last_upload_lights_valid
            && let Some(previous) = self.last_upload_bytes.as_deref()
            && previous.as_slice() == bytes
        {
            return false;
        }
        queue.write_buffer(&self.uniform_buffer, 0, bytes);
        let slot = self.last_upload_bytes.get_or_insert_with(|| {
            Box::new([0u8; std::mem::size_of::<ParticleViewUpload>()])
        });
        slot.copy_from_slice(bytes);
        self.last_upload_lights_valid = true;
        true
    }

    pub(super) fn write_raw_uniforms(
        &mut self,
        queue: &wgpu::Queue,
        uniforms: &ParticleUniforms,
    ) -> bool {
        debug_assert_eq!(std::mem::offset_of!(ParticleViewUpload, camera), 0);
        let bytes = bytemuck::bytes_of(uniforms);
        if let Some(previous) = self.last_upload_bytes.as_deref()
            && previous[..bytes.len()] == *bytes
        {
            return false;
        }
        queue.write_buffer(&self.uniform_buffer, 0, bytes);
        let slot = self.last_upload_bytes.get_or_insert_with(|| {
            Box::new([0u8; std::mem::size_of::<ParticleViewUpload>()])
        });
        slot[..bytes.len()].copy_from_slice(bytes);
        self.last_upload_lights_valid = false;
        true
    }

    /// Copy all batch vertices into the persistent instance buffer (growing it
    /// when needed) and retain each batch's byte range (`None` = empty batch).
    /// Returns `true` when non-empty instance data was uploaded.
    fn upload_batch_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        batches: &[prepared_frame::PreparedParticleBatch],
        retail_fields: &HashSet<String>,
        unavailable: &HashSet<String>,
    ) -> bool {
        self.instance_ranges.clear();
        self.upload_bytes.clear();
        let byte_len = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let total: u64 = batches
            .iter()
            .map(|batch| byte_len(std::mem::size_of_val(batch.vertices.as_slice())))
            .sum();
        if total == 0 {
            return false;
        }
        let capacity = self.instance_buffer.as_ref().map_or(0, wgpu::Buffer::size);
        if capacity < total {
            self.instance_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Particle Instance Buffer"),
                size: total.next_power_of_two().max(64 * 1024),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            self.last_instance_bytes.clear();
        }
        let bytes = &mut self.upload_bytes;
        bytes.reserve(usize::try_from(total).unwrap_or(0));
        self.instance_ranges.extend(batches.iter().map(|batch| {
            if batch.vertices.is_empty() {
                return None;
            }
            let start = byte_len(bytes.len());
            let fallback = batch.verify_artwork
                && if batch.field.is_analytic() {
                    !unavailable.contains(&batch.texture_name)
                } else {
                    !retail_fields.contains(&batch.texture_name)
                };
            let field = if fallback {
                FieldShader::Classic
            } else {
                batch.field
            };
            let additive_rgb = batch.verify_artwork
                && !fallback
                && batch.shader_type == ParticleShaderType::Additive
                && !matches!(
                    field,
                    FieldShader::Mist { .. }
                        | FieldShader::Radiance { .. }
                        | FieldShader::Ripple { .. }
                );
            if fallback || additive_rgb {
                for mut vertex in batch.vertices.iter().copied() {
                    if fallback {
                        // Restore full UVs for replacement artwork.
                        if batch.field == FieldShader::Trail
                            && batch.shader_type == ParticleShaderType::Additive
                        {
                            vertex.contact_plane = [0., 0., 0., 1.];
                        }
                        if batch.soil_cloud()
                            || batch.solid_grains()
                            || matches!(batch.field, FieldShader::Burst { .. })
                        {
                            vertex.color[3] = 1.;
                        }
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
        if bytes.is_empty() {
            return false;
        }
        if let Some(buffer) = self.instance_buffer.as_ref() {
            if self.last_instance_bytes != self.upload_bytes {
                queue.write_buffer(buffer, 0, &self.upload_bytes);
                std::mem::swap(&mut self.last_instance_bytes, &mut self.upload_bytes);
            }
            true
        } else {
            false
        }
    }
}

impl ParticleRenderer {
    /// Input is the same native Y-up direction of incoming light as the
    /// opaque pass. A reflection changes the view, never the solar direction.
    pub fn set_particle_sun(&mut self, direction: [f32; 3], color: [f32; 3]) {
        let sun = -glam::Vec3::from_array(direction).normalize_or_zero();
        let power = glam::Vec3::from_array(color).max_element().clamp(0., 1.);
        self.scene_view.sunlight = sun.extend(power).to_array();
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
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        prepared: &ParticleRenderFrame,
    ) {
        let size = color.texture().size();
        self.render_soft_particles_clipped(
            encoder,
            color,
            depth,
            prepared,
            [0, 0, size.width, size.height],
            None,
        );
    }

    pub fn render_soft_particles_clipped(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        prepared: &ParticleRenderFrame,
        clip: [u32; 4],
        mut timing: Option<&mut ww3d_gpu::scene_pass::ScenePass>,
    ) {
        let start_time = crate::ClientInstant::now();
        self.stats.reset_frame_counters();
        self.stats.particles_rendered = prepared.particles_rendered;
        self.stats.source_particle_count = prepared.source_particle_count;
        self.preload_batch_textures(prepared);
        let has_instances = self.scene_view.upload_batch_instances(
            &self.device,
            &self.queue,
            &prepared.batches,
            &self.retail_field_textures,
            &self.unavailable_textures,
        );
        if has_instances {
            // `aux_passes.rs` and `decal_mesh.rs` write through `write_raw_uniforms`,
            // keeping `scene_view`'s upload cache coherent so unchanged uploads can skip.
            self.scene_view.write_upload(&self.queue, prepared, true);
        }

        let depth_tex = depth.texture();
        let depth_usable = depth_tex.sample_count() == 1
            && depth_tex
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING);
        let full_size = (depth_tex.width().max(1), depth_tex.height().max(1));
        let volume_size = volumetric_pass::volume_resolution(full_size);
        let volume_clip = volumetric_pass::volume_clip(clip, full_size, volume_size, 0);
        let depth_clip = volumetric_pass::volume_clip(clip, full_size, volume_size, 1);

        let mut coverage = volumetric_pass::VolumeCoverage::new(&prepared.uniforms, volume_size);
        // Gameplay positions and deck heights are in Z-up source space.
        if prepared.uniforms.source_z_up != 0 {
            coverage.set_sun(self.scene_view.source_sun(prepared.uniforms.source_z_up));
        }
        let mut has_volumetric = false;
        if has_instances && self.volumetric.is_enabled() && depth_usable && volume_clip.is_some() {
            for (batch, inst) in prepared.batches.iter().zip(&self.scene_view.instance_ranges) {
                let Some((range, field)) = inst else { continue };
                if !volumetric_pass::is_volumetric_field(batch.shader_type, *field) {
                    continue;
                }
                has_volumetric = true;
                let soil = batch.soil_cloud();
                let bytes = &self.scene_view.last_instance_bytes[range.start as usize..range.end as usize];
                for vertex in bytes.chunks_exact(std::mem::size_of::<ParticleVertex>()) {
                    coverage.include(&bytemuck::pod_read_unaligned(vertex), *field, soil);
                }
            }
        }

        // One lit medium carries smoke, dust and fire. Other sprites remain.
        let gas_plan = prepared.gas.as_ref().filter(|_| {
            self.volumetric.is_enabled() && depth_usable && volume_clip.is_some()
        }).and_then(|gas| super::gas_volume::GasPlan::new(gas, &prepared.uniforms, volume_size));
        if let Some(plan) = &gas_plan {
            has_volumetric = true;
            for (row, add) in coverage.rows.iter_mut().zip(plan.rows) { *row |= add; }
            if !has_instances {
                self.scene_view.write_upload(&self.queue, prepared, true);
            }
        }

        if !has_volumetric || coverage.rows == [0; 32] {
            // Classic frames, disabled reduced-res mode, and quiet frames with
            // zero volumetric particles bypass the offscreen pass completely.
            let stamps = timing.and_then(|t| t.timestamps("particles"));
            let mut pass = begin_soft_scene_pass(encoder, color, depth, clip, stamps);
            let (batches, draws) = self.draw_scene_batches(
                &mut pass,
                prepared,
                false,
                Some(depth_tex),
                if has_volumetric { BatchFilter::NonVolumetric } else { BatchFilter::All },
            );
            self.stats.batches_rendered = batches;
            self.stats.full_res_draws = draws;
            self.stats.draw_calls = draws;
            self.stats.render_time_ms =
                (prepared.preparation_time + start_time.elapsed()).as_secs_f64() * 1000.0;
            return;
        }

        let volume_clip = volume_clip.expect("checked volume_clip");
        let depth_clip = depth_clip.expect("checked depth_clip");
        let shadow_count = coverage.shadow_count;
        let mut params = volumetric_pass::VolumetricParams::new(full_size, volume_size, coverage);
        params.depth_edge[3] = u8::from(gas_plan.is_some()) as f32;
        self.volumetric.write_params(&self.queue, params);
        self.volumetric
            .ensure_targets(&self.device, depth_tex, &self.scene_view.uniform_buffer);

        if let (Some(plan), Some((_, depth, _))) = (&gas_plan, self.volumetric.pass_attachments()) {
            self.gas.prepare(&self.device, &self.queue, plan, depth);
        }

        // Pass 1: closest-depth reduced-res proxy from full-res opaque_depth.
        let stamps = timing.as_deref_mut().and_then(|t| t.timestamps("volume_depth"));
        self.volumetric.record_depth_downsample(encoder, depth_clip, stamps);

        // Pass 2: render volumetric/atmospheric layers into reduced-res Rgba16Float.
        let (vol_batches, vol_draws) = {
            let (half_color_view, half_depth_view, view_bg) = self
                .volumetric
                .pass_attachments()
                .expect("volumetric targets ensured");
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Volumetric reduced-res particles"),
                timestamp_writes: timing.as_deref_mut().and_then(|t| t.timestamps("volume_draw")),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: half_color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: half_depth_view,
                    depth_ops: None,
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_scissor_rect(volume_clip[0], volume_clip[1], volume_clip[2], volume_clip[3]);
            self.volumetric.shade_receivers(&mut pass, shadow_count);
            if gas_plan.is_some() {
                self.gas.draw(&mut pass);
            }
            pass.set_bind_group(0, view_bg, &[]);
            let (batches, draws) = self.draw_volumetric_batches(&mut pass, prepared);
            (batches, draws + usize::from(gas_plan.is_some()))
        };

        // Pass 3: depth-aware bilateral composite + crisp full-res particles.
        let (full_batches, full_draws) = {
            let stamps = timing.and_then(|t| t.timestamps("particles"));
            let mut pass = begin_soft_scene_pass(encoder, color, depth, clip, stamps);
            self.volumetric.composite(&mut pass);
            self.draw_scene_batches(
                &mut pass,
                prepared,
                false,
                Some(depth_tex),
                BatchFilter::NonVolumetric,
            )
        };

        self.stats.volumetric_active = true;
        self.stats.volumetric_size = volume_size;
        self.stats.volumetric_draws = vol_draws + usize::from(shadow_count != 0);
        self.stats.full_res_draws = full_draws;
        self.stats.batches_rendered = vol_batches + full_batches;
        // Include the depth downsample and bilateral composite draws.
        self.stats.draw_calls = self.stats.volumetric_draws + full_draws + 2;
        self.stats.render_time_ms =
            (prepared.preparation_time + start_time.elapsed()).as_secs_f64() * 1000.0;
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
        // `render_particle_view` ensures every active batch texture via `preload_batch_textures`.
        let mut pass = begin_load_pass(encoder, "Sea mirror particles", color, depth);
        self.render_particle_view(&mut pass, prepared, true, None);
    }

    fn preload_batch_textures(&mut self, prepared: &ParticleRenderFrame) {
        for batch in &prepared.batches {
            if !batch.vertices.is_empty() {
                self.ensure_authored_texture_loaded(&batch.texture_name);
            }
        }
    }

    fn draw_volumetric_batches(
        &self,
        render_pass: &mut wgpu::RenderPass<'_>,
        prepared: &ParticleRenderFrame,
    ) -> (usize, usize) {
        let Some(instance_buffer) = self.scene_view.instance_buffer.as_ref() else {
            return (0, 0);
        };
        render_pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));
        render_pass.set_vertex_buffer(1, instance_buffer.slice(..));

        let mut recorder = BatchDrawRecorder::new(render_pass);
        for (batch, instances) in prepared
            .batches
            .iter()
            .zip(&self.scene_view.instance_ranges)
        {
            let Some((instances, field)) = instances.as_ref() else {
                continue;
            };
            let soil_cloud = batch.soil_cloud();
            let Some(pipeline) =
                self.volumetric
                    .select_pipeline(batch.shader_type, *field, soil_cloud)
            else {
                continue;
            };
            let texture = self.texture_bind_group_or_default(&batch.texture_name);
            let vertices = vertex_range_for_field(*field);
            recorder.push(pipeline, texture, instances, vertices);
        }
        recorder.finish()
    }

    fn draw_scene_batches(
        &mut self,
        render_pass: &mut wgpu::RenderPass<'_>,
        prepared: &ParticleRenderFrame,
        mirror: bool,
        depth: Option<&wgpu::Texture>,
        filter: BatchFilter,
    ) -> (usize, usize) {
        {
            let view = if mirror {
                self.sea_view
                    .get_or_insert_with(|| ParticleViewBuffers::new(&self.device, &self.volumetric))
            } else {
                &mut self.scene_view
            };
            if let Some(texture) = depth
                && view
                    .depth_binding
                    .as_ref()
                    .is_none_or(|(old, _)| old != texture)
            {
                let depth_view = texture.create_view(&wgpu::TextureViewDescriptor {
                    aspect: wgpu::TextureAspect::DepthOnly,
                    ..Default::default()
                });
                let group = self.volumetric.make_particle_view_bind_group(
                    &self.device, &view.uniform_buffer, &depth_view,
                );
                view.depth_binding = Some((texture.clone(), group));
            }
        }
        let view = if mirror {
            self.sea_view.as_ref().expect("sea view initialized")
        } else {
            &self.scene_view
        };
        let binding = if depth.is_some() {
            &view
                .depth_binding
                .as_ref()
                .expect("depth binding initialized")
                .1
        } else {
            &view.uniform_bind_group
        };
        render_pass.set_bind_group(0, binding, &[]);
        render_pass.set_vertex_buffer(0, self.billboard_buffer.slice(..));

        let Some(instance_buffer) = view.instance_buffer.as_ref() else {
            return (0, 0);
        };
        render_pass.set_vertex_buffer(1, instance_buffer.slice(..));

        let mut recorder = BatchDrawRecorder::new(render_pass);
        for (batch, instances) in prepared.batches.iter().zip(&view.instance_ranges) {
            let Some((instances, field)) = instances.as_ref() else {
                continue;
            };
            if matches!(filter, BatchFilter::NonVolumetric)
                && volumetric_pass::is_volumetric_field(batch.shader_type, *field)
            {
                continue;
            }
            // Only after the artwork check. Stock optical sprites
            // have baked rays which rotate with the billboard.
            let pipeline = if batch.shader_type == ParticleShaderType::Additive
                && matches!(field, FieldShader::Glow { .. })
                && (batch.texture_name.eq_ignore_ascii_case("EXStarburst.tga")
                    || batch
                        .texture_name
                        .get(..9)
                        .is_some_and(|s| s.eq_ignore_ascii_case("EXLnzFlar")))
            {
                self.pipelines.point()
            } else if let Some(pipeline) = self.pipelines.select_full_res(
                batch.shader_type,
                *field,
                batch.soil_cloud(),
                batch.solid_grains(),
                depth.is_some(),
            ) {
                pipeline
            } else {
                continue;
            };
            let texture = self.texture_bind_group_or_default(&batch.texture_name);
            let vertices = vertex_range_for_field(*field);
            recorder.push(pipeline, texture, instances, vertices);
        }
        recorder.finish()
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
        self.preload_batch_textures(prepared);
        let view = if mirror {
            let view = self.sea_view.get_or_insert_with(|| {
                ParticleViewBuffers::new(&self.device, &self.volumetric)
            });
            view.sunlight = self.scene_view.sunlight;
            view
        } else {
            &mut self.scene_view
        };
        let has_instances = view.upload_batch_instances(
            &self.device,
            &self.queue,
            &prepared.batches,
            &self.retail_field_textures,
            &self.unavailable_textures,
        );
        if has_instances {
            // `aux_passes.rs` and `decal_mesh.rs` write through `write_raw_uniforms`,
            // keeping `scene_view`'s upload cache coherent alongside `sea_view`.
            view.write_upload(&self.queue, prepared, true);
        }

        let (rendered_batches, draw_calls) =
            self.draw_scene_batches(render_pass, prepared, mirror, depth, BatchFilter::All);
        self.stats.draw_calls += draw_calls;
        self.stats.full_res_draws = draw_calls;
        self.stats.batches_rendered = rendered_batches;

        // Keep the historical metric's CPU collection + GPU encoding scope,
        // although those responsibilities no longer share a manager borrow.
        self.stats.render_time_ms =
            (prepared.preparation_time + start_time.elapsed()).as_secs_f64() * 1000.0;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn try_headless_renderer() -> Option<ParticleRenderer> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).ok()?;
        ParticleRenderer::new_with_depth_format(
            Arc::new(device),
            Arc::new(queue),
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureFormat::Depth32Float,
        )
        .ok()
    }

    #[test]
    fn write_upload_deduplicates_only_when_requested_and_bit_identical() {
        crate::test_support::ensure_ambient_host();
        let Some(mut renderer) = try_headless_renderer() else {
            return;
        };
        let mut frame = ParticleRenderFrame::prepare_owned(
            &[],
            &ParticleUniforms::default(),
            false,
            &mut |lo, _| lo,
        );
        assert!(!renderer.scene_view.upload_batch_instances(
            &renderer.device,
            &renderer.queue,
            &frame.batches,
            &renderer.retail_field_textures,
            &renderer.unavailable_textures,
        ));
        assert!(renderer.scene_view.write_upload(&renderer.queue, &frame, true));
        assert!(!renderer.scene_view.write_upload(&renderer.queue, &frame, true));
        // Signed zero differs in bit representation and must not be skipped.
        frame.uniforms.time = -0.0;
        assert!(renderer.scene_view.write_upload(&renderer.queue, &frame, true));
        // Uncached writes always upload.
        assert!(renderer.scene_view.write_upload(&renderer.queue, &frame, false));
        assert!(renderer.scene_view.write_upload(&renderer.queue, &frame, false));
    }

    #[test]
    fn write_raw_uniforms_keeps_scene_view_cache_coherent_with_write_upload() {
        crate::test_support::ensure_ambient_host();
        let Some(mut renderer) = try_headless_renderer() else {
            return;
        };
        let frame = ParticleRenderFrame::prepare_owned(
            &[],
            &ParticleUniforms::default(),
            false,
            &mut |lo, _| lo,
        );
        // Full upload populates both camera prefix and light tail.
        assert!(renderer.scene_view.write_upload(&renderer.queue, &frame, true));
        // Identical camera prefix skips raw upload without invalidating the full cache.
        assert!(!renderer
            .scene_view
            .write_raw_uniforms(&renderer.queue, &frame.uniforms));
        assert!(!renderer.scene_view.write_upload(&renderer.queue, &frame, true));

        // Divergent camera uploads once, deduplicates repeats, and invalidates the
        // light-tail cache so a subsequent `write_upload` refreshes `scene_view`.
        let mut other = frame.uniforms;
        other.time = -0.0;
        assert!(renderer.scene_view.write_raw_uniforms(&renderer.queue, &other));
        assert!(!renderer.scene_view.write_raw_uniforms(&renderer.queue, &other));
        assert!(renderer.scene_view.write_upload(&renderer.queue, &frame, true));
        assert!(!renderer.scene_view.write_upload(&renderer.queue, &frame, true));

        // Raw write before any `write_upload` still forces the first full upload.
        let mut fresh = ParticleViewBuffers::new(
            &renderer.device,
            &renderer.volumetric,
        );
        assert!(fresh.write_raw_uniforms(&renderer.queue, &frame.uniforms));
        assert!(!fresh.write_raw_uniforms(&renderer.queue, &frame.uniforms));
        assert!(fresh.write_upload(&renderer.queue, &frame, true));
    }
}
