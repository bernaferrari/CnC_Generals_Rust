use super::*;

impl ForwardPass {
    /// Upload the packed line vertices and retain their draw count.
    pub(in super::super) fn upload_laser_segments(
        &mut self,
        upload: &crate::graphics::laser_segment_upload::LaserSegmentUpload,
    ) -> bool {
        if upload.vertex_bytes.is_empty() {
            self.laser_vertices_uploaded = 0;
            return false;
        }

        if self.laser_draw_gpu.is_none() {
            let color_format = self.renderer.engine.lock().color_format();
            self.laser_draw_gpu = Some(crate::graphics::laser_draw::LaserDrawGpu::new(
                self.device.as_ref(),
                color_format,
            ));
        }
        if let Some(gpu) = self.laser_draw_gpu.as_mut() {
            gpu.prepare(&self.device, upload, |name| {
                let mut assets = self.application_assets.as_ref()?.lock().ok()?;
                assets.prime_texture_raw_blocking(name);
                let texture = assets.gpu_texture_for_cached_raw(&self.device, &self.queue, name).ok()?;
                Some(texture.view.clone())
            });
        }
        let needed = upload.vertex_bytes.len().max(16);
        if self.laser_vertex_buffer.is_none() || needed > self.laser_vertex_capacity {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("laser_segliner_vertex"),
                size: needed as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.laser_vertex_buffer = Some(Arc::new(buffer));
            self.laser_vertex_capacity = needed;
        }

        if let Some(buffer) = self.laser_vertex_buffer.as_ref() {
            self.queue.write_buffer(buffer, 0, &upload.vertex_bytes);
            self.laser_vertices_uploaded = upload.vertex_count();
            true
        } else {
            self.laser_vertices_uploaded = 0;
            false
        }
    }

    /// Enqueue the live additive SegLine draw for vertices just uploaded.
    ///
    /// The draw call lives in [`crate::graphics::laser_draw::LaserDrawGpu::draw`]
    /// and is issued from a post-frame callback so lasers are visible.
    pub(in super::super) fn enqueue_laser_additive_draw(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
    ) -> bool {
        let vertex_count = self.laser_vertices_uploaded;
        let Some(buffer) = self.laser_vertex_buffer.clone() else {
            return false;
        };
        if vertex_count < 2 {
            return false;
        }
        let view_proj = *projection_matrix * *view_matrix;
        let Some(gpu) = self.laser_draw_gpu.as_ref() else {
            return false;
        };
        let gpu = gpu.clone();
        let queue = Arc::clone(&self.queue);
        let viewport = self.tactical_viewport;
        self.renderer
            .enqueue_frame_work(FramePhase::Translucent, move |frame| {
                let (_, _, width, height) = viewport.attachment_rect(frame.size());
                gpu.set_camera(&queue, view_proj, width, height);
                gpu.draw(frame.scene_pass(), &buffer, vertex_count);
                Ok(())
            });
        true
    }

    #[cfg(feature = "game_client")]
    pub(in super::super) fn prepare_client_particles(
        manager: &mut game_client::effects::particle_manager::ParticleSystemManager,
        view: Mat4,
        projection: Mat4,
        position: Vec3,
        time: f32,
        min_height: f32,
        sea_level: Option<f32>,
    ) -> Option<super::super::NativeParticleFrame> {
        let camera = ParticleCamera::capture(view, projection, position, time, min_height)?;
        // Capture the auxiliary view first. The final cull and the only
        // committed random stream advance belong to the main camera.
        let mirror = sea_level.and_then(|level| {
            let reflected = ParticleCamera::sea_mirror(view, projection, position, time, level)?;
            manager.cull_particles_to_visible_box(
                reflected.visible.center,
                reflected.visible.extent,
                512,
            );
            manager.prepare_sea_particle_frame(&reflected.uniforms)
        });
        manager.cull_particles_to_visible_box(camera.visible.center, camera.visible.extent, 512);
        let use_heat = game_engine::common::global_data::read_safe()
            .map(|rules| rules.terrain.use_heat_effects)
            .unwrap_or(true);
        let scene = manager.prepare_render_frame(&camera.uniforms, use_heat)?;
        Some(super::super::NativeParticleFrame { scene, mirror, use_heat, enhance_scene: false })
    }

    /// Queue GameClient particle and decal draws on Main's sole WGPU
    /// frame.  `GameClient::Display::draw` stays disconnected: it would create
    /// and present a second surface instead of sharing this post-scene target.
    #[cfg(feature = "game_client")]
    pub(in super::super) fn enqueue_client_effect_draw(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        time: f32,
        min_terrain_height: f32,
        native_radius_items: Vec<game_client::effects::decals::DecalRenderItem>,
        prepared_particles: Option<super::super::NativeParticleFrame>,
    ) -> bool {
        if self.particle_renderer.is_none() {
            return false;
        }

        // Legacy effect positions are Z-up. Freeze the receiving camera after
        // its HAG/terrain/FX/shake work; the deferred draw never resolves a view.
        let Some(camera) = ParticleCamera::capture(
            *view_matrix,
            *projection_matrix,
            camera_position,
            time,
            min_terrain_height,
        ) else {
            warn!("Invalid receiving camera; skipping native effect draw");
            return false;
        };
        let mut uniforms = camera.uniforms;
        let mut prepared_particles = prepared_particles;
        let (min, max) = self.tactical_viewport.normalized_bounds();
        if min != glam::Vec2::ZERO || max != glam::Vec2::ONE {
            uniforms.projection_matrix =
                ParticleCamera::attachment_projection(*projection_matrix, min, max).to_cols_array_2d();
            if let Some(particles) = &mut prepared_particles {
                particles.scene.set_attachment_projection(uniforms.projection_matrix);
            }
        }

        self.pending_client_effects
            .push_back(NativeClientEffectFrame {
                uniforms,
                radius_items: native_radius_items,
                particles: prepared_particles,
            });
        self.renderer.enqueue_scoped_native_pass(
            FramePhase::Particles,
            ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::ClientEffects,
        );
        true
    }

    #[cfg(feature = "game_client")]
    pub(super) fn record_client_effect_draw(
        renderer: &mut game_client::effects::ParticleRenderer,
        data: NativeClientEffectFrame,
        rect: (f32, f32, f32, f32),
        frame: &mut ww3d_engine::RenderFrame,
    ) -> RendererResult<()> {
        let NativeClientEffectFrame {
            uniforms,
            radius_items: native_radius_items,
            particles: prepared_particles,
        } = data;
        let enhanced_heat = prepared_particles.as_ref().is_some_and(|frame| frame.enhance_scene);
        let prepared_particles = prepared_particles.map(|frame| frame.scene);

        if frame.depth_view().is_none() {
            // The renderer was constructed for a depth-backed Main frame;
            // do not issue a depth-test pipeline against an absent target.
            return Ok(());
        }
        // Projection already maps into the attachment. Scissor only, to
        // prevent billboards and distortion from drawing over the HUD.
        let (w, h) = frame.size();
        let x = (rect.0.round() as u32).min(w);
        let y = (rect.1.round() as u32).min(h);
        let right = ((rect.0 + rect.2).round() as u32).min(w);
        let bottom = ((rect.1 + rect.3).round() as u32).min(h);
        if right <= x || bottom <= y {
            return Ok(());
        }
        let clip = [x, y, right - x, bottom - y];
        let color_texture = frame.color_texture().clone();

        renderer.begin_effects_frame();
        if let Some(prepared) = prepared_particles.as_ref() {
            renderer.preload_authored_textures(prepared.preloaded_texture_assets());
        }
        // Exact receiving lifetime was frozen before the render callback.
        // No live particle owner is discovered or advanced from GPU work.
        // Only enhanced standing sprites need to sample the opaque scene.
        if let Some(prepared) = prepared_particles.as_ref() {
            if prepared.needs_soft_depth()
                && let Some(depth) = frame.depth_view_arc()
                && depth.texture().sample_count() == 1
                && depth.texture().usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
            {
                let color = frame.color_view_arc();
                let (encoder, timing) = frame.encoder_with_timings();
                renderer.render_soft_particles_clipped(encoder, &color, &depth, prepared, clip, Some(timing));
            } else {
                let pass = frame.scene_pass();
                pass.set_scissor_rect(x, y, clip[2], clip[3]);
                renderer.render_prepared_particles(pass, prepared);
                pass.set_scissor_rect(0, 0, w, h);
            }
        }

        // Client decals follow particle/tracer submission. Retail snow is
        // emitted by terrain overlays, not an unconfigured weather manager.
        // Only the driving native client's resources belong to this pass.
        // Standalone Core Draw/Effects managers cannot contribute a peer
        // scene through their retained compatibility publications. Native
        // Radius handles are already frozen from the exact receiving owner.
        let decals = native_radius_items;

        if !decals.is_empty() {
            let mut decal_uniforms = uniforms;
            decal_uniforms.particle_count = decals.len().min(u32::MAX as usize) as u32;
            let pass = frame.scene_pass();
            pass.set_scissor_rect(x, y, clip[2], clip[3]);
            renderer.record_decals(pass, &decals, &decal_uniforms);
            pass.set_scissor_rect(0, 0, w, h);
        }

        let smudges = prepared_particles
            .as_ref()
            .map(|frame| frame.heat_smudges())
            .unwrap_or_default();
        if !smudges.is_empty() {
            // The scene copy ends the scene pass; the smudges open the next.
            renderer.render_heat_haze_with_detail(
                frame, Some(&color_texture), smudges, &uniforms, enhanced_heat, Some(clip),
            );
        }

        Ok(())
    }

    pub(in super::super) fn build_light_environment(
        lighting: Option<&CachedLighting>,
        r3d: &ww3d_renderer_3d::Renderer3dState,
    ) -> Option<LightEnvironmentClass> {
        let mut env = LightEnvironmentClass::new();
        let have_metadata = lighting
            .map(|v| {
                v.sun_direction.is_some()
                    || v.sun_color.is_some()
                    || v.ambient_color.is_some()
                    || v.fog_color.is_some()
                    || v.fog_range.is_some()
            })
            .unwrap_or(false);

        let ambient = lighting
            .and_then(|v| v.ambient_color)
            .or_else(|| lighting.and_then(|v| v.fog_color))
            .or_else(|| lighting.and_then(|v| v.sun_color))
            .unwrap_or([0.30, 0.30, 0.30]);
        env.set_ambient(Vec3::from_array(ambient));

        let direction = lighting
            .and_then(|v| v.sun_direction)
            .unwrap_or([-0.5, -1.0, -0.5]);
        let color = lighting
            .and_then(|v| v.sun_color)
            .or_else(|| lighting.and_then(|v| v.fog_color))
            .or_else(|| lighting.and_then(|v| v.ambient_color))
            .unwrap_or([1.0, 0.9, 0.8]);

        let direction = Vec3::from_array(direction).normalize_or_zero();
        let mut light = LightClass::directional(direction, Vec3::from_array(color), 1.0);
        light.enabled = true;
        env.add_light(r3d, light);

        #[cfg(feature = "game_client")]
        for light in Self::dynamic_scene_lights(lighting) {
            env.add_light(r3d, light);
        }

        static LOGGED_FALLBACK_LIGHTING: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        if !have_metadata && LOGGED_FALLBACK_LIGHTING.set(()).is_ok() {
            warn!(
                "ForwardPass lighting metadata unavailable/incomplete; using fallback ambient+sun lighting"
            );
        }
        Some(env)
    }

    #[cfg(feature = "game_client")]
    pub(super) fn dynamic_scene_lights(
        lighting: Option<&CachedLighting>,
    ) -> impl Iterator<Item = LightClass> {
        lighting
            .into_iter()
            .flat_map(|lighting| lighting.dynamic_lights.iter())
            .filter(|pulse| pulse.enabled)
            .map(|pulse| {
                let position = Vec3::new(pulse.pos[0], pulse.pos[2], pulse.pos[1]);
                let color = Vec3::from_array(pulse.color);
                // The scene already animated the RGB values. Multiplying by
                // their peak a second time squares the brightness ramp.
                let inner = pulse.far_atten_start.max(0.);
                let outer = pulse.far_atten_end.max(inner).max(0.1);
                let mut light = LightClass::point(position, color, 1., outer);
                light.far_atten_start = inner;
                light.far_attenuation = pulse.far_attenuation;
                light.attenuation.start = inner;
                light.attenuation.enabled = pulse.far_attenuation;
                if pulse.far_attenuation {
                    // Match dx8wrapper.cpp and pack_output_light for ordinary
                    // meshes, which bypass the per-drawable light environment.
                    if inner > 0. && outer - inner >= 1e-5 {
                        light.attenuation.linear = 0.1 / inner;
                    }
                    light.attenuation.quadratic = 8. / (outer * outer);
                }
                light
            })
    }

    pub(super) fn build_drawable_light_environment(
        &self,
        tint: DrawableSceneLightTint,
        center: Vec3,
        lighting: Option<&CachedLighting>,
    ) -> Option<Arc<LightEnvironmentClass>> {
        let primary = self.object_scene_lights[0]?;
        let mut env =
            LightEnvironmentClass::for_drawable_color(center, Vec3::from_array(primary.ambient));
        let tint = Vec3::from_array(tint.0);
        for authored in self.object_scene_lights.into_iter().flatten() {
            if !authored.object_light_active {
                continue;
            }
            // W3DDisplay uses the authored light position as Transform.Z.
            let authored_direction = Vec3::from_array(authored.render_light_pos());
            let direction = if authored_direction == Vec3::ZERO {
                Vec3::X
            } else {
                -authored_direction
            };
            let light =
                LightClass::directional(direction, Vec3::from_array(authored.diffuse) + tint, 1.0);
            env.add_light(&self.renderer.renderer_3d, light);
        }
        // W3DScene adds the signed tint after the global lights and before dynamic lighting.
        env.ambient += tint;
        #[cfg(feature = "game_client")]
        for light in Self::dynamic_scene_lights(lighting) {
            env.add_light(&self.renderer.renderer_3d, light);
        }
        // The WGPU material evaluates world-space normals. Keep the original
        // light ordering and ambient clamp while retaining directions in that basis.
        env.pre_render_update(Mat4::IDENTITY);
        Some(Arc::new(env))
    }

    /// Build the C++ `m_foggedLightEnv` equivalent for W3D ghosts. The ratio
    /// is frozen from GlobalData at the presentation boundary; no live FOW or
    /// GameLogic query is permitted here.
    #[cfg(test)]
    pub(in super::super) fn build_always_fogged_light_environment(
        lighting: Option<&CachedLighting>,
        r3d: &ww3d_renderer_3d::Renderer3dState,
    ) -> Option<LightEnvironmentClass> {
        Self::build_always_fogged_light_environment_with_fraction(lighting, r3d, None)
    }

    pub(super) fn build_always_fogged_light_environment_with_fraction(
        lighting: Option<&CachedLighting>,
        r3d: &ww3d_renderer_3d::Renderer3dState,
        fraction_override: Option<f32>,
    ) -> Option<LightEnvironmentClass> {
        let mut env = Self::build_light_environment(lighting, r3d)?;
        let fraction = fraction_override
            .or_else(|| lighting.and_then(|value| value.fogged_light_fraction))
            .unwrap_or(0.5)
            .clamp(0.0, 1.0);
        env.ambient *= fraction;
        for light in &mut env.lights {
            light.color *= fraction;
        }
        Some(env)
    }

    pub(in super::super) fn log_visibility_probe(
        render_items: &[RenderItem],
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
    ) {
        let frame = crate::main_services::main_services()
            .probe_frame_counter
            .fetch_add(1, Ordering::Relaxed);
        if !frame.is_multiple_of(120) {
            return;
        }

        let sample_limit = render_items.len().min(512);
        let view_proj = *projection_matrix * *view_matrix;
        let mut finite = 0usize;
        let mut in_front = 0usize;
        let mut in_ndc = 0usize;
        let mut ndc_samples: Vec<String> = Vec::new();

        for item in render_items.iter().take(sample_limit) {
            let world = item.world_position.extend(1.0);
            let clip = view_proj * world;
            if !clip.x.is_finite()
                || !clip.y.is_finite()
                || !clip.z.is_finite()
                || !clip.w.is_finite()
            {
                continue;
            }
            finite += 1;
            if clip.w <= 0.0 {
                continue;
            }
            in_front += 1;

            let inv_w = 1.0 / clip.w;
            let ndc = clip * inv_w;
            if ndc.x >= -1.2
                && ndc.x <= 1.2
                && ndc.y >= -1.2
                && ndc.y <= 1.2
                && ndc.z >= -0.2
                && ndc.z <= 1.2
            {
                in_ndc += 1;
                if ndc_samples.len() < 3 {
                    ndc_samples.push(format!(
                        "{} ndc=({:.2},{:.2},{:.2}) world=({:.1},{:.1},{:.1})",
                        item.model_name,
                        ndc.x,
                        ndc.y,
                        ndc.z,
                        item.world_position.x,
                        item.world_position.y,
                        item.world_position.z
                    ));
                }
            }
        }

        debug!(
            "VisibilityProbe frame={} items={} sampled={} finite={} in_front={} in_ndc={} cam=({:.1},{:.1},{:.1}) sample={:?}",
            frame,
            render_items.len(),
            sample_limit,
            finite,
            in_front,
            in_ndc,
            camera_position.x,
            camera_position.y,
            camera_position.z,
            ndc_samples
        );

        if sample_limit > 0 && in_front > 0 && in_ndc == 0 {
            warn!(
                "VisibilityProbe anomaly: no items in NDC despite in_front={} sampled={} (cam=({:.1},{:.1},{:.1})) sample={:?}",
                in_front,
                sample_limit,
                camera_position.x,
                camera_position.y,
                camera_position.z,
                ndc_samples
            );
        }
    }

    pub(in super::super) fn log_material_probe(render_items: &[RenderItem]) {
        let frame = crate::main_services::main_services()
            .material_probe_frame_counter
            .fetch_add(1, Ordering::Relaxed);
        if !frame.is_multiple_of(120) {
            return;
        }

        let sample_limit = render_items.len().min(512);
        let mut textured = 0usize;
        let mut near_black_diffuse = 0usize;
        let mut near_zero_opacity = 0usize;
        let mut emissive = 0usize;
        let mut samples: Vec<String> = Vec::new();

        for item in render_items.iter().take(sample_limit) {
            let mat = &item.material;
            if mat.texture_name.is_some() {
                textured += 1;
            }
            let max_diffuse = mat
                .diffuse_color
                .x
                .max(mat.diffuse_color.y)
                .max(mat.diffuse_color.z);
            if max_diffuse <= 0.02 {
                near_black_diffuse += 1;
            }
            if mat.opacity <= 0.02 {
                near_zero_opacity += 1;
            }
            if mat.emissive_color.length_squared() > 0.0001 {
                emissive += 1;
            }

            if samples.len() < 3 {
                samples.push(format!(
                    "{} tex={:?} diffuse=({:.2},{:.2},{:.2}) opacity={:.2} blend={:?}",
                    mat.name,
                    mat.texture_name,
                    mat.diffuse_color.x,
                    mat.diffuse_color.y,
                    mat.diffuse_color.z,
                    mat.opacity,
                    mat.blend_mode
                ));
            }
        }

        debug!(
            "MaterialProbe frame={} items={} sampled={} textured={} black_diffuse={} zero_opacity={} emissive={} sample={:?}",
            frame,
            render_items.len(),
            sample_limit,
            textured,
            near_black_diffuse,
            near_zero_opacity,
            emissive,
            samples
        );

        if sample_limit > 0
            && (near_zero_opacity * 100 / sample_limit >= 90
                || near_black_diffuse * 100 / sample_limit >= 90)
        {
            warn!(
                "MaterialProbe anomaly: mostly non-visible materials (sampled={} textured={} black_diffuse={} zero_opacity={} emissive={}) sample={:?}",
                sample_limit, textured, near_black_diffuse, near_zero_opacity, emissive, samples
            );
        }
    }
}
