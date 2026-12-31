#![warn(clippy::all)]

use super::*;
use crate::graphics::laser_segment_upload::LaserSegmentUpload;
use std::time::Duration;

#[derive(Default)]
struct FrameTimings {
    collect: Duration,
    sort: Duration,
    terrain: Duration,
    forward: Duration,
}

impl RenderFrame<'_> {
    // Run this once on fresh frames, including an empty list when deliberately
    // skipping the world. Retained camera draws never re-enter the live scene.
    fn resolve_direct_scene(
        &mut self,
        candidates: &[FrozenDirectDrawableSceneCandidate],
    ) -> Vec<FrozenDirectDrawableSceneDecision> {
        #[cfg(feature = "game_client")]
        {
            self.client.receiver.direct_scene_decisions(candidates)
        }
        #[cfg(not(feature = "game_client"))]
        {
            self.callbacks
                .resolve_scene
                .as_mut()
                .map_or_else(Vec::new, |resolve| resolve(candidates))
        }
    }
}

#[cfg(feature = "game_client")]
impl ClientFrame<'_> {
    fn composite_filter(
        &mut self,
        gpu_frame: &mut ww3d_engine::RenderFrame,
        filter_resources: &mut game_client::display::shader_filter::ShaderFilterResources,
        skip_filter_scene: bool,
    ) -> Option<Vec3> {
        let dest = gpu_frame.color_view_arc();
        let format = gpu_frame.color_format();
        let device = gpu_frame.device_arc();
        let queue = gpu_frame.queue_arc();
        let (color_texture, encoder) = gpu_frame.color_texture_and_encoder();
        let width = color_texture.width();
        let height = color_texture.height();
        let scroll =
            game_client::display::view::Vector2::new(self.filter_scroll.x, self.filter_scroll.y);
        let view_filter = self.receiver.view_filter_mut();
        let composite = view_filter.composite(scroll);
        if !filter_resources.prepare(
            device.as_ref(),
            queue.as_ref(),
            format,
            width,
            height,
            &composite,
        ) {
            return None;
        }
        view_filter.tick_fade();
        let composite = view_filter.composite(scroll);
        let post = view_filter.post_render(self.logic_frame, scroll);
        if filter_resources.composite_retained_view_filter(
            device.as_ref(),
            queue.as_ref(),
            encoder,
            dest.as_ref(),
            color_texture,
            format,
            width,
            height,
            &composite,
            &post,
            !skip_filter_scene,
        ) {
            gpu_frame.note_render_pass();
        }
        post.look_at.map(|p| Vec3::new(p.x, p.z, p.y))
    }
}

impl RenderPipeline {
    pub fn execute(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        frame: RenderFrame<'_>,
        ui_overlay: Option<&mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>>,
    ) -> Result<()> {
        if self.forward_pass.renderer.has_active_frame() {
            return Err(anyhow::anyhow!(
                "render pipeline already owns an active frame"
            ));
        }
        if self.reuse_collected_items {
            anyhow::ensure!(
                self.presentation_frame.as_deref().is_some_and(|scene| self.has_collected_scene(scene)),
                "Retained draw requires meshes collected for the installed scene"
            );
        } else {
            // A failed or UI-only draw can clear or partially replace the old
            // items. Only a successful full world pass makes them reusable.
            self.collected_scene = None;
        }
        let result = self.execute_inner(graphics_system, frame, ui_overlay);
        if result.is_err() {
            self.forward_pass.discard_unsubmitted_frame_work();
        }
        result
    }

    fn execute_inner(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        mut frame: RenderFrame<'_>,
        ui_overlay: Option<&mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>>,
    ) -> Result<()> {
        #[cfg(feature = "game_client")]
        let clear_color = self.terrain_clear_color();
        let started = Instant::now();
        let mut timings = FrameTimings::default();
        self.begin_scene(graphics_system, &mut frame)?;
        let camera_lock = self.collect_scene(graphics_system, &mut frame, &mut timings)?;
        let shell_scene = self
            .presentation_frame
            .as_ref()
            .is_some_and(|p| p.fow_shell_bypass);
        if !frame.skip_world_scene {
            if !shell_scene && let Err(error) = self.refresh_minimap_terrain_base() {
                error!("Failed to refresh minimap terrain base: {error}");
            }
            // Refresh shroud even on shell transitions to replace the previous map.
            if let Err(error) = self.update_minimap_fow_texture() {
                error!("Failed to update minimap FOW texture: {error}");
            }
        }
        #[cfg(feature = "game_client")]
        let skip_filter_scene = self.can_reuse_filter_scene(graphics_system, &frame.client);
        #[cfg(feature = "game_client")]
        if !frame.skip_world_scene {
            timings.terrain =
                self.prepare_terrain_draw(graphics_system, &mut frame, skip_filter_scene)?;
        }
        let forward_started = Instant::now();
        self.draw_forward(
            graphics_system,
            &mut frame,
            ui_overlay,
            camera_lock,
            #[cfg(feature = "game_client")]
            clear_color,
            #[cfg(feature = "game_client")]
            skip_filter_scene,
        )?;
        timings.forward = forward_started.elapsed();
        graphics_system.end_frame();
        if !frame.skip_world_scene && !shell_scene {
            self.maybe_load_heightmap_hint_after_first_present(graphics_system);
        }
        self.record_frame_timings(started.elapsed(), timings, !frame.skip_world_scene);
        if !self.reuse_collected_items && !frame.skip_world_scene {
            self.collected_scene = self.presentation_frame.as_ref().map(|scene| CollectedScene {
                publication: scene.publication.clone(),
                camera_lock,
            });
        }
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn prepare_terrain_lighting(
        &mut self,
        prepared_particles: &mut Option<NativeParticleFrame>,
    ) -> Result<Vec<game_client::fx_list::DisplayDynamicLight>> {
        if let Some(lighting) = self
            .presentation_frame
            .as_ref()
            .and_then(|frame| Self::static_terrain_lighting(&frame.world_env))
            && let Some(terrain) = self.native_terrain.as_mut()
        {
            terrain.admit_static_lighting(lighting);
        }
        // Both receivers see the same temporary lights. The presentation
        // frame stays immutable and the mirror never emits a second pulse.
        let effect_tick = self.presentation_frame.as_ref().map_or(0, |frame| {
            self.retained_step(frame.frame.0)
                .map_or(frame.frame.0, |s| s.0)
        });
        let accents = match (
            self.presentation_frame.as_ref(),
            prepared_particles.as_mut().filter(|p| p.enhance_scene),
            self.forward_pass.particle_renderer.as_mut(),
        ) {
            (Some(frame), Some(particles), Some(renderer)) => renderer.scene_accents(
                &mut particles.scene,
                particles.mirror.as_mut(),
                &frame.dynamic_lights,
                effect_tick,
                particles.use_heat,
            ),
            _ => Vec::new(),
        };
        if let Some(terrain) = self.native_terrain.as_mut() {
            if let Some(frame) = self.presentation_frame.as_ref() {
                terrain.admit_water_rules(frame.world_env.terrain_water_rules);
                terrain.admit_water_presentation(&frame.world_env.terrain_water)?;
            }
            let lights = self
                .presentation_frame
                .as_ref()
                .map_or(&[][..], |frame| frame.dynamic_lights.as_slice());
            if accents.is_empty() {
                terrain.admit_dynamic_lights(lights);
            } else {
                terrain.admit_dynamic_lights(&[lights, accents.as_slice()].concat());
            }
        }
        Ok(accents)
    }

    fn begin_scene(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        frame: &mut RenderFrame<'_>,
    ) -> Result<()> {
        #[cfg(feature = "game_client")]
        let accents = self.prepare_terrain_lighting(&mut frame.client.particles)?;
        self.frame_number += 1;
        graphics_system.begin_frame();
        let laser = self
            .presentation_frame
            .as_ref()
            .map_or_else(LaserSegmentUpload::empty, |frame| {
                LaserSegmentUpload::pack_from_presentation(frame)
            });
        if self.forward_pass.upload_laser_segments(&laser) {
            let _ = self
                .forward_pass
                .enqueue_laser_additive_draw(frame.view, frame.projection);
        }
        #[cfg(feature = "game_client")]
        let _ = self.forward_pass.enqueue_client_effect_draw(
            FilterCameraMatrices {
                view: *frame.view,
                projection: *frame.projection,
                position: frame.eye,
            },
            frame.delta_seconds,
            self.presentation_frame
                .as_ref()
                .and_then(|frame| frame.world_env.runtime_heightmap.as_ref())
                .map_or(0., |heightmap| heightmap.lowest_ground),
            std::mem::take(&mut frame.client.radius_items),
            frame.client.particles.take(),
        );

        if self.reuse_collected_items {
            self.interpolation.refresh_retained(&mut self.render_items);
            #[cfg(feature = "game_client")]
            {
                let relief = crate::presentation_frame::relief_grounding::drawn_relief(
                    self.native_terrain.is_some(),
                    frame.client.receiver.ground_conditions(),
                );
                self.refresh_ruins(relief);
                self.refresh_soldiers(relief);
            }
            // A retained camera draw can see a new flash or its extinction.
            // Always replace the transient tail, even if no lights remain.
            #[cfg(feature = "game_client")]
            if let (Some(lighting), Some(frame)) =
                (&mut self.cached_lighting, &self.presentation_frame)
            {
                lighting.dynamic_lights.clone_from(&frame.dynamic_lights);
                lighting.dynamic_lights.extend(accents);
            }
            return Ok(());
        }

        self.sync_receiving_primary_lighting(graphics_system);
        graphics_system.update_global_uniforms(
            frame.view,
            frame.projection,
            frame.eye,
            frame.delta_seconds,
        );
        self.render_items.clear();
        self.begin_item_collection();
        self.debug_last_model_budget_skips = 0;
        self.debug_last_zero_mesh_models = 0;
        self.debug_last_missing_model_samples.clear();
        if !frame.skip_world_scene {
            self.sync_lighting_from_map_metadata();
            #[cfg(feature = "game_client")]
            if let Some(lighting) = self.cached_lighting.as_mut() {
                lighting.dynamic_lights.extend(accents);
            }
        }
        Ok(())
    }

    fn collect_scene(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        frame: &mut RenderFrame<'_>,
        timings: &mut FrameTimings,
    ) -> Result<Option<FrozenDirectDrawableSceneCandidate>> {
        let follow = self.presentation_frame.as_ref().and_then(|frame| frame.camera_follow_object_id);
        if self.reuse_collected_items {
            // execute checked the publication before any draw work. Retain
            // the exact binding, never resolve a replacement by object ID.
            return Ok(self.collected_scene.as_ref()
                .and_then(|scene| scene.camera_lock)
                .filter(|binding| Some(binding.object_id) == follow));
        }
        let mut candidates = Vec::new();
        if frame.skip_world_scene {
            frame.resolve_direct_scene(&candidates);
            self.debug_last_deferred_model_load_budget = 0;
            self.debug_last_deferred_model_loads = 0;
            self.debug_last_alive_objects = 0;
            self.debug_last_fow_filtered = 0;
            self.debug_last_model_missing = 0;
            return Ok(None);
        }
        let mut loading = frame.model_loading;
        self.prewarm_frame_models(graphics_system, &mut loading);
        self.debug_warned_bad_mesh_transforms.clear();
        let collect_started = Instant::now();
        #[cfg(feature = "game_client")]
        self.flush_native_props();
        let volume_shadow_casters = self.collect_render_items(
            graphics_system,
            frame.view,
            frame.projection,
            frame.eye,
            &mut loading,
            frame.delta_seconds,
            &mut candidates,
            #[cfg(feature = "game_client")]
            super::native_frame_receiver::NativeCollectSource::Native(&mut *frame.client.receiver),
            #[cfg(not(feature = "game_client"))]
            frame.callbacks.complete_physics.take(),
        )?;
        timings.collect = collect_started.elapsed();
        let decisions = frame.resolve_direct_scene(&candidates);
        // This stays after collection (and GameClient's callback) but
        // before bridge submissions, sort, and forward render. It never
        // reads FOW alpha: the callback's final C++ scene ordinal is the
        // sole authority for the future projected-shroud material pass.
        apply_frozen_direct_scene_decisions_to_render_items(
            &mut self.render_items,
            &self.presentation_direct_shroud_states,
            self.presentation_direct_shroud_host_epoch,
            &candidates,
            decisions,
        );
        #[cfg(feature = "game_client")]
        self.append_native_terrain_prop_models(
            graphics_system,
            frame.view,
            frame.projection,
            frame.eye,
            &mut loading,
        );
        self.debug_last_deferred_model_load_budget = frame.model_loading.deferred_budget();
        self.debug_last_deferred_model_loads =
            frame.model_loading.deferred_budget() - loading.deferred_budget();

        #[cfg(feature = "game_client")]
        {
            self.drain_render_bridge_submissions(frame.client.bridge, graphics_system, frame.eye);
            self.append_frozen_mesh_ghost_scene(graphics_system, frame.eye, &mut loading);
        }

        // Sort render items for optimal rendering - equivalent to C++ RenderPipeline::SortRenderItems()
        let sort_started = Instant::now();
        self.sort_render_items(&volume_shadow_casters);
        timings.sort = sort_started.elapsed();
        Ok(filter_scene::camera_lock_binding(
            follow,
            &self.presentation_direct_shroud_states,
            self.presentation_direct_shroud_host_epoch,
            &candidates,
        ))
    }

    #[cfg(feature = "game_client")]
    fn can_reuse_filter_scene(
        &self,
        graphics_system: &GraphicsSystem,
        client: &ClientFrame<'_>,
    ) -> bool {
        client.receiver.view_filter().filter() == game_client::display::view::FilterType::MotionBlur
            && client.receiver.view_filter().skip_render()
            && {
                let (width, height) = self.forward_pass.renderer.engine.lock().surface_size();
                self.view_filter_resources.has_scene_capture_for(
                    width,
                    height,
                    graphics_system.color_format(),
                )
            }
    }

    #[cfg(feature = "game_client")]
    fn prepare_terrain_draw(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        frame: &mut RenderFrame<'_>,
        skip_filter_scene: bool,
    ) -> Result<Duration> {
        // CPU-admitted maps must own GPU pipelines before TerrainGround,
        // otherwise record_chunk_draws only paints the skybox clear/gradient.
        if self
            .native_terrain
            .as_ref()
            .is_some_and(|t| !t.debug_gpu_resources_ready())
        {
            let device = graphics_system.device_arc();
            let queue = graphics_system.queue_arc();
            match self.hydrate_native_terrain_gpu(&device, &queue) {
                Ok(true) => {
                    if self.frame_number <= 3 {
                        info!("hydrated native terrain GPU before TerrainGround pass");
                    }
                }
                Ok(false) => {}
                Err(err) => warn!("native terrain GPU hydrate failed: {err}"),
            }
        }
        let terrain_started = Instant::now();
        self.synchronize_native_projected_shadow_casters();
        let scene = self
            .presentation_frame
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("native tree draw requires receiving frame"))?;
        let motion = self
            .retained_step(scene.frame.0)
            .and_then(|(tick, _)| self.retained_effects(scene.frame.0, tick))
            .map_or(scene.world_env.terrain_motion, |fx| fx.motion)
            .native()
            .map_err(anyhow::Error::msg)?;
        if let Some(terrain) = self.native_terrain.as_mut() {
            terrain.set_display_tick(self.interpolation.shown_tick(scene.frame.0));
        }
        if self.reuse_collected_items {
            let min_height = scene
                .world_env
                .runtime_heightmap
                .as_ref()
                .map_or(0., |map| map.lowest_ground);
            if let Some(terrain) = self.native_terrain.as_mut() {
                terrain
                    .render_retained_native_view(
                        frame.view,
                        frame.projection,
                        min_height,
                        frame.client.snow,
                        motion,
                    )
                    .map_err(|e| anyhow::anyhow!("retained terrain camera failed: {e}"))?;
            }
        } else {
            let (poses, terrain) = self.borrow_native_installed_poses_and_terrain();
            let tree_receipt = match terrain {
                Some(terrain) => {
                    terrain.set_skybox_view(frame.view);
                    terrain.observe_native_tree_view(frame.view, frame.projection);
                    frame
                        .client
                        .receiver
                        .complete_tree_cpu_draw(terrain, poses, graphics_system, motion)
                        .map_err(anyhow::Error::msg)?
                }
                None => None,
            };
            self.update_terrain_view(
                frame.view,
                frame.projection,
                frame.client.snow,
                motion,
                Some((
                    tree_receipt.as_ref(),
                    frame.client.receiver,
                    !skip_filter_scene,
                )),
            )?;
        }

        // Scoped draws are consumed on submission. Even when reusing the
        // simulation snapshot, each new target needs its own ground and trees.
        if let Some(terrain) = &mut self.native_terrain {
            terrain.sync_grove();
            use ww3d_renderer_3d::rendering::wgpu_main_renderer::{FramePhase, ScopedNativePass};
            let renderer = &mut self.forward_pass.renderer;
            renderer
                .enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
            if terrain.has_native_tree_scene_draws() {
                renderer
                    .enqueue_scoped_native_pass(FramePhase::Trees, ScopedNativePass::TerrainTrees);
            }
        }
        Ok(terrain_started.elapsed())
    }

    fn draw_forward(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        frame: &mut RenderFrame<'_>,
        ui_overlay: Option<&mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>>,
        camera_lock: Option<FrozenDirectDrawableSceneCandidate>,
        #[cfg(feature = "game_client")] native_terrain_clear_color: wgpu::Color,
        #[cfg(feature = "game_client")] skip_filter_scene: bool,
    ) -> Result<()> {
        #[cfg(feature = "game_client")]
        {
            // C++ W3DScene order: stencil shadow volumes (DoShadows(true)) are
            // recorded by the mesh flush; water (static sort level 2) renders
            // after them and before translucent objects / post filters
            // (W3DScene.cpp:833-836).
            self.execute_water_pass(graphics_system)?;
        }
        #[cfg(feature = "game_client")]
        let camera_fade = self
            .presentation_frame
            .as_ref()
            .filter(|p| !p.fow_shell_bypass)
            .map(|p| self.interpolation.camera_fade(p))
            .unwrap_or_default();
        #[cfg(feature = "game_client")]
        if skip_filter_scene {
            // Reusing an image is not a new accepted draw of its ghost objects.
            self.committed_host_ghost_draws.clear();
        }
        #[cfg(feature = "game_client")]
        let locked_binding = if !skip_filter_scene
            && frame.client.receiver.view_filter().filter()
                != game_client::display::view::FilterType::Null
            && frame.client.receiver.view_filter().mode()
                != game_client::display::view::FilterMode::Null
        {
            camera_lock
        } else {
            None
        };
        #[cfg(feature = "game_client")]
        let filter_resources = &mut self.view_filter_resources;
        #[cfg(feature = "game_client")]
        let mut native_poses = (!self.reuse_collected_items).then(|| {
            self.native_draw_world.borrow_installed_poses(
                &mut self.failed_model_resolutions,
                self.animation_sync_ms,
                self.forward_pass.application_assets.clone(),
            )
        });
        #[cfg(feature = "game_client")]
        let mut finish_filters = |gpu_frame: &mut ww3d_engine::RenderFrame,
                                  graphics: &mut GraphicsSystem| {
            let look_at =
                frame
                    .client
                    .composite_filter(gpu_frame, filter_resources, skip_filter_scene);
            // C++ LookAt executes inside postRender, before the locked Drawable
            // uses the new matrix. This is not another camera/view update.
            let Some(poses) = native_poses.as_mut() else {
                return Ok(None);
            };
            frame
                .client
                .receiver
                .complete_filter_camera(look_at, poses, graphics)
                .map(Some)
                .map_err(ww3d_renderer_3d::Error::InvalidOperation)
        };
        #[cfg(feature = "game_client")]
        let fade_resources = &mut self.camera_fade_resources;
        #[cfg(feature = "game_client")]
        let mut finish_overlay = |frame: &mut ww3d_engine::RenderFrame| {
            let dest = frame.color_view_arc();
            let device = frame.device_arc();
            let queue = frame.queue_arc();
            let format = frame.color_format();
            let encoder = frame.encoder();
            let fade_pass = game_client::display::status_circle::record_camera_fade(
                fade_resources,
                device.as_ref(),
                queue.as_ref(),
                encoder,
                dest.as_ref(),
                format,
                camera_fade.fade,
                camera_fade.intensity,
                camera_fade.diffuse,
            );
            if fade_pass {
                frame.note_render_pass();
            }
            Ok(())
        };
        let projected_shroud = self
            .presentation_frame
            .as_ref()
            .and_then(|frame| frame.terrain_projected_shroud());
        self.forward_pass.render(
            graphics_system,
            forward_render::ForwardScene {
                lighting: self.cached_lighting.as_ref(),
                projected_shroud,
                #[cfg(feature = "game_client")]
                skip_scene: skip_filter_scene,
                #[cfg(feature = "game_client")]
                locked_binding,
                #[cfg(feature = "game_client")]
                native_terrain: self.native_terrain.as_ref(),
                #[cfg(feature = "game_client")]
                terrain_clear_color: native_terrain_clear_color,
                ..forward_render::ForwardScene::new(
                    &self.render_items,
                    *frame.view,
                    *frame.projection,
                    frame.eye,
                )
            },
            forward_render::FrameOverlays {
                #[cfg(feature = "game_client")]
                post_render: Some(&mut finish_filters),
                #[cfg(not(feature = "game_client"))]
                post_render: None,
                #[cfg(feature = "game_client")]
                post_draw_overlay: Some(&mut finish_overlay),
                #[cfg(not(feature = "game_client"))]
                post_draw_overlay: None,
                ui_overlay,
            },
        )?;
        Ok(())
    }

    fn record_frame_timings(
        &mut self,
        execute_elapsed: Duration,
        timings: FrameTimings,
        render_world_scene: bool,
    ) {
        let FrameTimings {
            collect: collect_elapsed,
            sort: sort_elapsed,
            terrain: terrain_elapsed,
            forward: forward_elapsed,
        } = timings;
        self.debug_last_present_ms = execute_elapsed.as_secs_f32() * 1000.0;
        self.debug_last_collect_ms = collect_elapsed.as_secs_f32() * 1000.0;
        self.debug_last_terrain_ms = terrain_elapsed.as_secs_f32() * 1000.0;
        self.debug_last_forward_ms = forward_elapsed.as_secs_f32() * 1000.0;
        if execute_elapsed >= std::time::Duration::from_millis(200) {
            warn!(
                "RenderPipeline breakdown: total={:?} collect={:?} sort={:?} terrain={:?} forward={:?} render_world_scene={} render_items={} model_missing={} deferred_loads={}/{}",
                execute_elapsed,
                collect_elapsed,
                sort_elapsed,
                terrain_elapsed,
                forward_elapsed,
                render_world_scene,
                self.render_items.len(),
                self.debug_last_model_missing,
                self.debug_last_deferred_model_loads,
                self.debug_last_deferred_model_load_budget
            );
        }
    }

    fn sync_receiving_primary_lighting(&mut self, graphics_system: &mut GraphicsSystem) {
        let Some(frame) = self.presentation_frame.as_ref() else {
            return;
        };
        let object = frame.world_env.primary_object_lighting;
        let terrain = frame.world_env.primary_terrain_lighting;
        if let Some(light) = object {
            let state = self
                .cached_lighting
                .get_or_insert_with(CachedLighting::default);
            let direction = light.object_light_active.then(|| light.render_light_pos());
            let diffuse = light.object_light_active.then_some(light.diffuse);
            let changed = state.ambient_color != Some(light.ambient)
                || direction.is_some_and(|value| state.sun_direction != Some(value))
                || diffuse.is_some_and(|value| state.sun_color != Some(value));
            state.ambient_color = Some(light.ambient);
            if let Some(direction) = direction {
                state.sun_direction = Some(direction);
            }
            if let Some(diffuse) = diffuse {
                state.sun_color = Some(diffuse);
            }
            if changed {
                graphics_system.set_lighting(Some(light.ambient), diffuse, direction, None);
            }
        }
        if let Some(light) = terrain {
            let state = self
                .cached_terrain_lighting
                .get_or_insert_with(CachedLighting::default);
            let direction = light.render_light_pos();
            let changed = state.ambient_color != Some(light.ambient)
                || state.sun_direction != Some(direction)
                || state.sun_color != Some(light.diffuse);
            state.ambient_color = Some(light.ambient);
            state.sun_direction = Some(direction);
            state.sun_color = Some(light.diffuse);
            if changed {
                let state = state.clone();
                self.apply_cached_lighting_to_terrain(&state);
            }
        }
    }

    pub(super) fn sync_lighting_from_map_metadata(&mut self) {
        // Presentation-only: frozen world_env (no live map-settings re-read).
        let Some(pres) = self.presentation_frame.as_ref() else {
            return;
        };
        #[cfg(feature = "game_client")]
        {
            let lighting = self
                .cached_lighting
                .get_or_insert_with(CachedLighting::default);
            lighting.dynamic_lights.clone_from(&pres.dynamic_lights);
        }
        let env = &pres.world_env;
        if !env.has_map_metadata
            && env.sun_direction.is_none()
            && env.sun_color.is_none()
            && env.ambient_color.is_none()
        {
            return;
        }
        let derived = CachedLighting {
            #[cfg(feature = "game_client")]
            dynamic_lights: Vec::new(),
            sun_direction: env.sun_direction,
            sun_color: env.sun_color,
            ambient_color: env.ambient_color,
            fog_color: env.fog_color,
            fog_range: env.fog_range(),
            fogged_light_fraction: Some(env.fogged_light_fraction()),
        };

        match &mut self.cached_lighting {
            Some(existing) => {
                if existing.sun_direction.is_none() {
                    existing.sun_direction = derived.sun_direction;
                }
                if existing.sun_color.is_none() {
                    existing.sun_color = derived.sun_color;
                }
                if existing.ambient_color.is_none() {
                    existing.ambient_color = derived.ambient_color;
                }
                if existing.fog_color.is_none() {
                    existing.fog_color = derived.fog_color;
                }
                if existing.fog_range.is_none() {
                    existing.fog_range = derived.fog_range;
                }
                if existing.fogged_light_fraction.is_none() {
                    existing.fogged_light_fraction = derived.fogged_light_fraction;
                }
            }
            None => {
                self.cached_lighting = Some(derived);
            }
        }
    }
}

#[cfg(feature = "game_client")]
impl RenderPipeline {
    pub(crate) fn capture_native_particles(
        &self,
        manager: &mut game_client::effects::particle_manager::ParticleSystemManager,
        view: Mat4,
        projection: Mat4,
        position: Vec3,
        time: f32,
    ) -> Option<NativeParticleFrame> {
        let min_height = self
            .presentation_frame
            .as_ref()
            .and_then(|frame| frame.world_env.runtime_heightmap.as_ref())
            .map_or(0., |heightmap| heightmap.lowest_ground);
        let level = self
            .native_terrain
            .as_ref()
            .and_then(|terrain| terrain.visible_sea_level(projection * view));
        ForwardPass::prepare_client_particles(
            manager, view, projection, position, time, min_height, level,
        )
    }
}
