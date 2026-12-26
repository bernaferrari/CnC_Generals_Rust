#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;
use crate::graphics::laser_segment_upload::LaserSegmentUpload;

impl RenderPipeline {
    pub fn execute(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        #[cfg(feature = "game_client")]
        render_bridge: &mut game_client::render_bridge::RenderBridge,
        // Immutable presentation boundary: world collect reads only
        // `self.presentation_frame` (engine always seeds a frame before execute).
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        time: f32,
        allow_sync_model_loads: bool,
        deferred_startup_model_load_budget: usize,
        skip_world_scene: bool,
        // Called synchronously after frozen collection and before sort/forward.
        // Main owns this callback and may resolve candidates against
        // GameClient; RenderPipeline itself remains free of GameClient/live
        // logic access. It returns Main-owned, full-keyed decisions that are
        // revalidated against this exact frozen sidecar before item mutation.
        #[cfg(not(feature = "game_client"))] mut direct_scene_decision_resolver: Option<
            &mut dyn FnMut(
                &[FrozenDirectDrawableSceneCandidate],
            ) -> Vec<FrozenDirectDrawableSceneDecision>,
        >,
        #[cfg(feature = "game_client")] native_receiver: &mut dyn NativeFrameRenderReceiver,
        #[cfg(feature = "game_client")] native_radius_items: Vec<
            game_client::effects::decals::DecalRenderItem,
        >,
        #[cfg(feature = "game_client")] prepared_particles: Option<NativeParticleFrame>,
        #[cfg(feature = "game_client")] snow: &game_client::snow::SnowRenderState,
        #[cfg(feature = "game_client")] filter_scroll: glam::Vec2,
        #[cfg(feature = "game_client")] filter_logic_frame: u32,
        ui_overlay: Option<&mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>>,
        #[cfg(not(feature = "game_client"))] complete_physics_visual: Option<
            &mut dyn FnMut(
                &mut crate::presentation_frame::UnitRenderInput,
                &crate::presentation_frame::PresentationFrame,
            ) -> std::result::Result<Option<Mat4>, String>,
        >,
    ) -> Result<()> {
        if self.forward_pass.renderer.has_active_frame() {
            return Err(anyhow::anyhow!(
                "render pipeline already owns an active frame"
            ));
        }
        let result = self.execute_inner(
            graphics_system,
            #[cfg(feature = "game_client")]
            render_bridge,
            view_matrix,
            projection_matrix,
            camera_position,
            time,
            allow_sync_model_loads,
            deferred_startup_model_load_budget,
            skip_world_scene,
            #[cfg(not(feature = "game_client"))]
            direct_scene_decision_resolver,
            #[cfg(feature = "game_client")]
            native_receiver,
            #[cfg(feature = "game_client")]
            native_radius_items,
            #[cfg(feature = "game_client")]
            prepared_particles,
            #[cfg(feature = "game_client")]
            snow,
            #[cfg(feature = "game_client")]
            filter_scroll,
            #[cfg(feature = "game_client")]
            filter_logic_frame,
            ui_overlay,
            #[cfg(not(feature = "game_client"))]
            complete_physics_visual,
        );
        if result.is_err() {
            self.forward_pass.discard_unsubmitted_frame_work();
        }
        result
    }

    fn execute_inner(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        #[cfg(feature = "game_client")]
        render_bridge: &mut game_client::render_bridge::RenderBridge,
        // Immutable presentation boundary: world collect reads only
        // `self.presentation_frame` (engine always seeds a frame before execute).
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        time: f32,
        allow_sync_model_loads: bool,
        deferred_startup_model_load_budget: usize,
        skip_world_scene: bool,
        // Called synchronously after frozen collection and before sort/forward.
        // Main owns this callback and may resolve candidates against
        // GameClient; RenderPipeline itself remains free of GameClient/live
        // logic access. It returns Main-owned, full-keyed decisions that are
        // revalidated against this exact frozen sidecar before item mutation.
        #[cfg(not(feature = "game_client"))] mut direct_scene_decision_resolver: Option<
            &mut dyn FnMut(
                &[FrozenDirectDrawableSceneCandidate],
            ) -> Vec<FrozenDirectDrawableSceneDecision>,
        >,
        #[cfg(feature = "game_client")] native_receiver: &mut dyn NativeFrameRenderReceiver,
        #[cfg(feature = "game_client")] native_radius_items: Vec<
            game_client::effects::decals::DecalRenderItem,
        >,
        #[cfg(feature = "game_client")] prepared_particles: Option<NativeParticleFrame>,
        #[cfg(feature = "game_client")] snow: &game_client::snow::SnowRenderState,
        #[cfg(feature = "game_client")] filter_scroll: glam::Vec2,
        #[cfg(feature = "game_client")] filter_logic_frame: u32,
        ui_overlay: Option<&mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>>,
        #[cfg(not(feature = "game_client"))] complete_physics_visual: Option<
            &mut dyn FnMut(
                &mut crate::presentation_frame::UnitRenderInput,
                &crate::presentation_frame::PresentationFrame,
            ) -> std::result::Result<Option<Mat4>, String>,
        >,
    ) -> Result<()> {
        #[cfg(feature = "game_client")]
        let native_terrain_clear_color = self.terrain_clear_color();

        let execute_started = Instant::now();
        #[cfg(feature = "game_client")]
        if let Some(lighting) = self
            .presentation_frame
            .as_ref()
            .and_then(|frame| Self::static_terrain_lighting(&frame.world_env))
        {
            if let Some(terrain) = self.native_terrain.as_mut() {
                terrain.admit_static_lighting(lighting);
            }
        }
        // Both receivers see the same temporary lights. The presentation
        // frame stays immutable and the mirror never emits a second pulse.
        #[cfg(feature = "game_client")]
        let mut prepared_particles = prepared_particles;
        #[cfg(feature = "game_client")]
        let effect_tick = self.presentation_frame.as_ref().map_or(0, |frame| {
            self.retained_step(frame.frame.0).map_or(frame.frame.0, |s| s.0)
        });
        #[cfg(feature = "game_client")]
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
        #[cfg(feature = "game_client")]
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
        trace!("RenderPipeline::execute frame {}", self.frame_number + 1);
        if (self.frame_number + 1).is_multiple_of(300) {
            debug!(
                "RenderPipeline frame {} - {} objects queued",
                self.frame_number + 1,
                self.render_items.len()
            );
        }

        self.frame_number += 1;
        if self.frame_number <= 5 {
            info!(
                "RenderPipeline::execute frame {} start (skip_world_scene={})",
                self.frame_number, skip_world_scene
            );
        }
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
                .enqueue_laser_additive_draw(view_matrix, projection_matrix);
        }
        #[cfg(feature = "game_client")]
        let _ = self.forward_pass.enqueue_client_effect_draw(
            view_matrix,
            projection_matrix,
            camera_position,
            time,
            self.presentation_frame
                .as_ref()
                .and_then(|frame| frame.world_env.runtime_heightmap.as_ref())
                .map_or(0., |heightmap| heightmap.lowest_ground),
            native_radius_items,
            prepared_particles,
        );

        // The host already supplies elapsed visual seconds (zero while frozen).
        let delta_time = time;

        // The frozen session is the source of both scene and terrain light.
        // A valid empty view (fog, open water) is still a completed scene.
        // Recollection requires the live scene, which may be animating on the worker.
        let reuse_scene = self.reuse_collected_items;
        // A changed time of day must replace the previous frame's values.
        if !reuse_scene {
            self.sync_receiving_primary_lighting(graphics_system);

            // Update global uniforms
            graphics_system.update_global_uniforms(
                view_matrix,
                projection_matrix,
                camera_position,
                time,
            );
            // Clear render items from previous frame
            self.render_items.clear();
            self.begin_item_collection();
        } else {
            self.interpolation.refresh_retained(&mut self.render_items);
            #[cfg(feature = "game_client")]
            {
                let relief = crate::presentation_frame::relief_grounding::drawn_relief(
                    self.native_terrain.is_some(), native_receiver.ground_conditions(),
                );
                self.refresh_ruins(relief);
                self.refresh_soldiers(relief);
            }
            // A retained camera draw can see a new flash or its extinction.
            // Always replace the transient tail, even if no lights remain.
            #[cfg(feature = "game_client")]
            if let (Some(lighting), Some(frame)) = (&mut self.cached_lighting, &self.presentation_frame) {
                lighting.dynamic_lights.clone_from(&frame.dynamic_lights);
                lighting.dynamic_lights.extend_from_slice(&accents);
            }
        }

        let render_world_scene = !skip_world_scene;

        let mut collect_elapsed = std::time::Duration::ZERO;
        let mut sort_elapsed = std::time::Duration::ZERO;
        let mut terrain_elapsed = std::time::Duration::ZERO;
        // Bounded to the current execute call. The collector emits at most
        // one record per complete direct Drawable binding, regardless of the
        // number of W3D Draw modules or meshes that produced render items.
        let mut direct_scene_candidates = Vec::new();
        if render_world_scene && !reuse_scene {
            self.sync_lighting_from_map_metadata();
            #[cfg(feature = "game_client")]
            if let Some(lighting) = self.cached_lighting.as_mut() {
                lighting.dynamic_lights.extend(accents);
            }
            if allow_sync_model_loads {
                if self.frame_number <= 5 {
                    info!(
                        "RenderPipeline::execute frame {} prewarm_start",
                        self.frame_number
                    );
                }
                self.prewarm_startup_models(graphics_system, allow_sync_model_loads);
                self.prewarm_frozen_draw_animation_bindings(None);
                self.prewarm_cached_hlod_aggregate_render_objects(graphics_system);
                if self.frame_number <= 5 {
                    info!(
                        "RenderPipeline::execute frame {} prewarm_done",
                        self.frame_number
                    );
                }
            }

            // Shell/menu startup needs to make visible progress without stalling first paint.
            let mut deferred_model_load_budget = if allow_sync_model_loads {
                usize::MAX
            } else {
                deferred_startup_model_load_budget
            };
            let initial_deferred_model_load_budget = if allow_sync_model_loads {
                0
            } else {
                deferred_model_load_budget
            };
            if !allow_sync_model_loads {
                // Preserve geometry progress while allowing a few companion
                // clips for resident ShellMap models through the same budget.
                let companion_budget = deferred_model_load_budget.min(2);
                deferred_model_load_budget -=
                    self.prewarm_frozen_draw_animation_bindings(Some(companion_budget));
            }
            self.debug_last_model_budget_skips = 0;
            self.debug_last_zero_mesh_models = 0;
            self.debug_last_missing_model_samples.clear();
            self.debug_warned_bad_mesh_transforms.clear();

            // Collect render items from game objects - equivalent to C++ RenderPipeline::CollectRenderItems()
            let collect_started = Instant::now();
            if self.frame_number <= 5 {
                info!(
                    "RenderPipeline::execute frame {} collect_start (items={})",
                    self.frame_number,
                    self.render_items.len()
                );
            }
            #[cfg(feature = "game_client")]
            self.flush_native_props();
            let volume_shadow_casters = self.collect_render_items(
                graphics_system,
                view_matrix,
                projection_matrix,
                camera_position,
                allow_sync_model_loads,
                &mut deferred_model_load_budget,
                delta_time,
                &mut direct_scene_candidates,
                #[cfg(feature = "game_client")]
                super::native_frame_receiver::NativeCollectSource::Native(&mut *native_receiver),
                #[cfg(not(feature = "game_client"))]
                complete_physics_visual,
            )?;
            collect_elapsed = collect_started.elapsed();
            #[cfg(feature = "game_client")]
            let direct_scene_decisions =
                native_receiver.direct_scene_decisions(&direct_scene_candidates);
            #[cfg(not(feature = "game_client"))]
            let direct_scene_decisions = direct_scene_decision_resolver
                .as_deref_mut()
                .map_or_else(Vec::new, |resolver| resolver(&direct_scene_candidates));
            // This stays after collection (and GameClient's callback) but
            // before bridge submissions, sort, and forward render. It never
            // reads FOW alpha: the callback's final C++ scene ordinal is the
            // sole authority for the future projected-shroud material pass.
            apply_frozen_direct_scene_decisions_to_render_items(
                &mut self.render_items,
                &self.presentation_direct_shroud_states,
                self.presentation_direct_shroud_host_epoch,
                &direct_scene_candidates,
                direct_scene_decisions,
            );
            #[cfg(feature = "game_client")]
            self.append_native_terrain_prop_models(
                graphics_system,
                view_matrix,
                projection_matrix,
                camera_position,
                allow_sync_model_loads,
                &mut deferred_model_load_budget,
            );
            if self.frame_number <= 5 {
                info!(
                    "RenderPipeline::execute frame {} collect_done ({} items, {:?})",
                    self.frame_number,
                    self.render_items.len(),
                    collect_elapsed
                );
            }
            self.debug_last_deferred_model_load_budget = initial_deferred_model_load_budget;
            self.debug_last_deferred_model_loads = if allow_sync_model_loads {
                0
            } else {
                initial_deferred_model_load_budget.saturating_sub(deferred_model_load_budget)
            };

            #[cfg(feature = "game_client")]
            {
                self.drain_render_bridge_submissions(
                    render_bridge,
                    graphics_system,
                    camera_position,
                    &mut deferred_model_load_budget,
                );
                self.append_frozen_mesh_ghost_scene(
                    graphics_system,
                    camera_position,
                    allow_sync_model_loads,
                    &mut deferred_model_load_budget,
                );
            }

            // Sort render items for optimal rendering - equivalent to C++ RenderPipeline::SortRenderItems()
            let sort_started = Instant::now();
            self.sort_render_items(&volume_shadow_casters);
            sort_elapsed = sort_started.elapsed();
            // Removed excessive logging

            static LOGGED_STARTUP_RENDER_ITEM_SUMMARY: std::sync::OnceLock<()> =
                std::sync::OnceLock::new();
            if !self.render_items.is_empty() && LOGGED_STARTUP_RENDER_ITEM_SUMMARY.set(()).is_ok() {
                let sample_items: Vec<String> = self
                    .render_items
                    .iter()
                    .take(12)
                    .map(|item| format!("{}#{}", item.model_name, item.mesh_index))
                    .collect();
                info!(
                    "Startup render summary: render_items={} sample_models={:?}",
                    self.render_items.len(),
                    sample_items
                );
            }
        } else if !reuse_scene {
            #[cfg(feature = "game_client")]
            let _ = native_receiver.direct_scene_decisions(&direct_scene_candidates);
            #[cfg(not(feature = "game_client"))]
            if let Some(resolver) = direct_scene_decision_resolver.as_deref_mut() {
                // Preserve the callback contract for a deliberately skipped
                // world scene without carrying decisions into a later frame.
                let _ = resolver(&direct_scene_candidates);
            }
            self.debug_last_deferred_model_load_budget = 0;
            self.debug_last_deferred_model_loads = 0;
            self.debug_last_model_budget_skips = 0;
            self.debug_last_zero_mesh_models = 0;
            self.debug_last_missing_model_samples.clear();
            self.debug_last_alive_objects = 0;
            self.debug_last_fow_filtered = 0;
            self.debug_last_model_missing = 0;
        }

        let shell_scene = self
            .presentation_frame
            .as_ref()
            .map(|p| p.fow_shell_bypass)
            .unwrap_or(false);
        if render_world_scene && !shell_scene {
            // Presentation-owned bounds/heights when frame is set; live GameLogic
            // is only a boot fallback (execute already passes None with snapshot).
            if let Err(e) = self.refresh_minimap_terrain_base() {
                error!("Failed to refresh minimap terrain base: {}", e);
            }
        }
        if render_world_scene {
            // Feed the current world's shroud even for shell transitions so an
            // earlier map cannot leave an overlay on the replacement terrain.
            if let Err(e) = self.update_minimap_fow_texture() {
                error!("Failed to update minimap FOW texture: {}", e);
            }
        }

        #[cfg(feature = "game_client")]
        let skip_filter_scene = native_receiver.view_filter().filter()
            == game_client::display::view::FilterType::MotionBlur
            && native_receiver.view_filter().skip_render()
            && {
                let (width, height) = self.forward_pass.renderer.engine.lock().surface_size();
                self.view_filter_resources.has_scene_capture_for(
                    width,
                    height,
                    graphics_system.color_format(),
                )
            };

        #[cfg(feature = "game_client")]
        if render_world_scene {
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
            let scene = self.presentation_frame.as_ref()
                .ok_or_else(|| anyhow::anyhow!("native tree draw requires receiving frame"))?;
            let motion = self.retained_step(scene.frame.0)
                .and_then(|(tick, _)| self.retained_effects(scene.frame.0, tick))
                .map_or(scene.world_env.terrain_motion, |fx| fx.motion)
                .native().map_err(anyhow::Error::msg)?;
            if let Some(terrain) = self.native_terrain.as_mut() {
                terrain.set_display_tick(self.interpolation.shown_tick(scene.frame.0));
            }
            if reuse_scene {
                let min_height = self.presentation_frame.as_ref()
                    .and_then(|frame| frame.world_env.runtime_heightmap.as_ref())
                    .map_or(0., |map| map.lowest_ground);
                if let Some(terrain) = self.native_terrain.as_mut() {
                    terrain.render_retained_native_view(
                        view_matrix, projection_matrix, min_height, snow, motion,
                    ).map_err(|e| anyhow::anyhow!("retained terrain camera failed: {e}"))?;
                }
            } else {
                let (poses, terrain) = self.borrow_native_installed_poses_and_terrain();
                let tree_receipt = match terrain {
                    Some(terrain) => {
                        terrain.set_skybox_view(view_matrix);
                        terrain.observe_native_tree_view(view_matrix, projection_matrix);
                        native_receiver
                            .complete_tree_cpu_draw(terrain, poses, graphics_system, motion)
                            .map_err(anyhow::Error::msg)?
                    }
                    None => None,
                };
                self.update_terrain_view(
                    view_matrix,
                    projection_matrix,
                    snow,
                    motion,
                    Some((tree_receipt.as_ref(), native_receiver, !skip_filter_scene)),
                )?;
            }

            // Scoped draws are consumed on submission. Even when reusing the
            // simulation snapshot, each new target needs its own ground and trees.
            if let Some(terrain) = &mut self.native_terrain {
                terrain.sync_grove();
                use ww3d_renderer_3d::rendering::wgpu_main_renderer::{FramePhase, ScopedNativePass};
                let renderer = &mut self.forward_pass.renderer;
                renderer.enqueue_scoped_native_pass(FramePhase::Terrain, ScopedNativePass::TerrainGround);
                if terrain.has_native_tree_scene_draws() {
                    renderer.enqueue_scoped_native_pass(FramePhase::Trees, ScopedNativePass::TerrainTrees);
                }
            }
            terrain_elapsed = terrain_started.elapsed();
        }

        let forward_started = Instant::now();
        if self.frame_number <= 5 {
            info!(
                "RenderPipeline::execute frame {} forward_pass_start (items={})",
                self.frame_number,
                self.render_items.len()
            );
        }
        #[cfg(feature = "game_client")]
        {
            // C++ W3DScene order: stencil shadow volumes (DoShadows(true)) are
            // recorded by the mesh flush; water (static sort level 2) renders
            // after them and before translucent objects / post filters
            // (W3DScene.cpp:833-836).
            self.execute_water_pass(graphics_system)?;
        }
        #[cfg(feature = "game_client")]
        let camera_fade = if shell_scene {
            crate::presentation_frame::PresentationCameraFade::default()
        } else {
            self.presentation_frame
                .as_ref()
                .map(|frame| self.interpolation.camera_fade(frame))
                .unwrap_or_default()
        };
        #[cfg(feature = "game_client")]
        if skip_filter_scene {
            // Reusing an image is not a new accepted draw of its ghost objects.
            self.committed_host_ghost_draws.clear();
        }
        #[cfg(feature = "game_client")]
        let locked_binding = if !skip_filter_scene
            && native_receiver.view_filter().filter()
                != game_client::display::view::FilterType::Null
            && native_receiver.view_filter().mode() != game_client::display::view::FilterMode::Null
        {
            filter_scene::camera_lock_binding(
                self.presentation_frame
                    .as_ref()
                    .and_then(|f| f.camera_follow_object_id),
                &self.presentation_direct_shroud_states,
                self.presentation_direct_shroud_host_epoch,
                &direct_scene_candidates,
            )
        } else {
            None
        };
        #[cfg(feature = "game_client")]
        let filter_resources = &mut self.view_filter_resources;
        #[cfg(feature = "game_client")]
        let mut native_poses = (!reuse_scene).then(|| self.native_draw_world.borrow_installed_poses(
            &mut self.failed_model_resolutions,
            self.animation_sync_ms,
            self.forward_pass.application_assets.clone(),
        ));
        #[cfg(feature = "game_client")]
        let mut finish_filters = |gpu_frame: &mut ww3d_engine::RenderFrame,
                                  graphics: &mut GraphicsSystem| {
            let mut look_at = None;
            let dest = gpu_frame.color_view_arc();
            let format = gpu_frame.color_format();
            let device = gpu_frame.device_arc();
            let queue = gpu_frame.queue_arc();
            let (color_texture, encoder) = gpu_frame.color_texture_and_encoder();
            let width = color_texture.width();
            let height = color_texture.height();
            let scroll = game_client::display::view::Vector2::new(filter_scroll.x, filter_scroll.y);
            let mut filter_pass = false;
            {
                let view_filter = native_receiver.view_filter_mut();
                let composite = view_filter.composite(scroll);
                if filter_resources.prepare(
                    device.as_ref(),
                    queue.as_ref(),
                    format,
                    width,
                    height,
                    &composite,
                ) {
                    view_filter.tick_fade();
                    let composite = view_filter.composite(scroll);
                    let post = view_filter.post_render(filter_logic_frame, scroll);
                    filter_pass = filter_resources.composite_retained_view_filter(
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
                    );
                    look_at = post
                        .look_at
                        .map(|position| Vec3::new(position.x, position.z, position.y));
                }
            }
            if filter_pass {
                gpu_frame.note_render_pass();
            }
            // C++ LookAt executes inside postRender, before the locked Drawable
            // uses the new matrix. This is not another camera/view update.
            let Some(poses) = native_poses.as_mut() else { return Ok(None); };
            native_receiver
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
            &self.render_items,
            view_matrix,
            projection_matrix,
            camera_position,
            self.cached_lighting.as_ref(),
            projected_shroud,
            #[cfg(feature = "game_client")]
            skip_filter_scene,
            #[cfg(not(feature = "game_client"))]
            false,
            #[cfg(feature = "game_client")]
            Some(&mut finish_filters),
            #[cfg(not(feature = "game_client"))]
            None,
            #[cfg(feature = "game_client")]
            locked_binding,
            #[cfg(not(feature = "game_client"))]
            None,
            #[cfg(feature = "game_client")]
            Some(&mut finish_overlay),
            #[cfg(not(feature = "game_client"))]
            None,
            ui_overlay,
            #[cfg(feature = "game_client")]
            self.native_terrain.as_ref(),
            #[cfg(feature = "game_client")]
            native_terrain_clear_color,
        )?;

        let forward_elapsed = forward_started.elapsed();
        if self.frame_number <= 5 {
            info!(
                "RenderPipeline::execute frame {} forward_pass_done ({:?})",
                self.frame_number, forward_elapsed
            );
        }

        graphics_system.end_frame();
        if render_world_scene && !shell_scene {
            self.maybe_load_heightmap_hint_after_first_present(graphics_system);
        }

        // Removed excessive logging
        let execute_elapsed = execute_started.elapsed();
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
        Ok(())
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
