use super::*;

impl ForwardPass {
    #[allow(unused_assignments)]
    pub(in super::super) fn render(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        render_items: &[RenderItem],
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        lighting: Option<&CachedLighting>,
        projected_shroud: Option<&crate::fow_rendering::ProjectedShroudSnapshot>,
        skip_scene: bool,
        mut post_render: Option<
            &mut dyn FnMut(
                &mut ww3d_engine::RenderFrame,
                &mut GraphicsSystem,
            ) -> RendererResult<Option<FilterCameraMatrices>>,
        >,
        locked_binding: Option<FrozenDirectDrawableSceneCandidate>,
        mut post_draw_overlay: Option<
            &mut dyn FnMut(&mut ww3d_engine::RenderFrame) -> RendererResult<()>,
        >,
        mut ui_overlay: Option<&mut crate::graphics::ui_render_pass::NativeUiOverlay<'_>>,
        #[cfg(feature = "game_client")] native_terrain: Option<
            &game_client::terrain::terrain_visual::TerrainVisualImpl,
        >,
        #[cfg(feature = "game_client")] terrain_clear_color: wgpu::Color,
    ) -> Result<()> {
        #[cfg(feature = "game_client")]
        let mut pending_effects = std::mem::take(&mut self.pending_client_effects);
        #[cfg(feature = "game_client")]
        // Frames drawn while a tick is still running have no new set. Without
        // the last one every route and rally line would blink at tick rate.
        let waypoint_overlay = self.pending_waypoint_overlay.clone();

        self.texture_dirs.clear();
        self.begin_frame_ms = 0.;
        self.finish_frame_ms = 0.;
        let mut occlusion = self.pending_occlusion.take().filter(|_| !skip_scene);
        let native_radar_frame = self.native_radar_frame.clone();
        // Check if renderer is ready before attempting to render
        // This prevents crashes when engine is shutting down or not initialized
        if !self.is_ready() {
            self.renderer.discard_queued_frame_callbacks();
            warn!("ForwardPass::render - engine not ready, skipping frame");
            return Ok(());
        }

        // C++ parity: first-use textures should resolve quickly; avoid one-texture-per-frame trickle.
        self.stream_pending_textures(self.texture_stream_budget());

        // The receiving terrain has already synced this frame's R8 levels.
        // Draw shares that resource when it is an exact match, or uses its own uploader.
        #[cfg(feature = "game_client")]
        let receiving_shroud = projected_shroud.and_then(|snapshot| {
            let (view, sampler) = native_terrain?.matching_shroud_sampling_resources(
                &self.device,
                snapshot.texture_extent()?,
                &snapshot.texels,
            )?;
            self.projected_shroud_uploader
                .bind_receiving_terrain_texture(snapshot, view, sampler)
        });
        #[cfg(not(feature = "game_client"))]
        let receiving_shroud = None;
        let projected_shroud_binding = receiving_shroud.or_else(|| {
            let Some(snapshot) = projected_shroud else {
                self.projected_shroud_uploader.clear();
                return None;
            };
            self.projected_shroud_uploader.sync_renderer_binding(
                self.device.as_ref(),
                self.queue.as_ref(),
                snapshot,
            )
        });
        // Frozen buildings bypass the projected material pass. Give their
        // ambient and directional light the same midtone lift as the ground.
        #[cfg(feature = "game_client")]
        let ghost_fraction_override = native_terrain
            .filter(|terrain| terrain.uses_explored_relief())
            .and(lighting)
            .map(|source| {
                let level = source.fogged_light_fraction.unwrap_or(0.5).clamp(0., 1.);
                level + 0.84 * level * (1. - level)
            });
        #[cfg(not(feature = "game_client"))]
        let ghost_fraction_override = None;
        self.ghost_lighting_environment =
            Self::build_always_fogged_light_environment_with_fraction(
                lighting,
                &self.renderer.renderer_3d,
                ghost_fraction_override,
            )
            .map(Arc::new);

        // An occluded window must not fail the frame or present into a drawable
        // the compositor will not take.
        let begin = crate::platform::MonotonicInstant::now();
        if let Err(err) = self.renderer.begin_frame() {
            let message = err.to_string();
            if message.contains("surface occluded") || message.contains("surface timeout") {
                if std::env::var_os("GENERALS_CAMERA_GATE_REQUEST").is_some() {
                    warn!(
                        "ForwardPass::render skipped surface acquisition: {message}; total_owned_submits={} last_frame_submit_count={} frame_is_active={}",
                        {
                            let eng = &self.renderer.engine;
                            let fs = eng.lock().frame_submit_state();
                            ww3d_engine::total_owned_submits(&fs.lock())
                        },
                        {
                            let eng = &self.renderer.engine;
                            let fs = eng.lock().frame_submit_state();
                            ww3d_engine::last_frame_submit_count(&fs.lock())
                        },
                        {
                            let eng = &self.renderer.engine;
                            let fs = eng.lock().frame_submit_state();
                            ww3d_engine::frame_is_active(&fs.lock())
                        }
                    );
                }
                return Ok(());
            }
            return Err(anyhow::anyhow!(
                "WW3D renderer begin_frame failed: {message}"
            ));
        }

        self.begin_frame_ms = begin.elapsed().as_secs_f32() * 1000.;
        let mut locked_meshes = Vec::new();
        let view_proj = *projection_matrix * *view_matrix;
        #[cfg(feature = "game_client")]
        let sea_mirror = native_terrain
            .filter(|_| !skip_scene)
            .and_then(|terrain| terrain.sea_mirror_targets(view_proj));
        #[cfg(feature = "game_client")]
        let mut reflected_meshes = Vec::new();
        let mut queued_count_total = 0usize;
        let mut queue_error_total = 0usize;

        // When sprite-stacking is enabled, run slicing & disk cache lookups OUTSIDE the
        // `renderer_handle` mutex lock so CPU/IO work never holds the 3D renderer lock.
        // Only effects and locked filter items require their native passes.
        let mut sprite_stack_handled: Vec<bool> = Vec::new();
        if !skip_scene {
            if let Some(sprite_stack) = self.sprite_stack.as_mut() {
                sprite_stack.begin_frame();
                sprite_stack_handled.resize(render_items.len(), false);
                let device = Arc::clone(&self.device);
                let queue = Arc::clone(&self.queue);
                let assets = self.application_assets.clone();
                let mut decode_tex = |name: &str| {
                    crate::graphics::sprite_stack::decode_archive_texture_for_slicer(&assets, name)
                };
                for (idx, item) in render_items.iter().enumerate() {
                    if item.sea_mirror_only
                        || item.presentation_opacity <= 0.0
                        || !matches!(
                            item.render_pass,
                            RenderPass::ForwardOpaque
                                | RenderPass::ForwardTransparent
                                | RenderPass::Ghost
                        )
                    {
                        continue;
                    }
                    let is_ghost =
                        item.render_pass == RenderPass::Ghost || item.ghost_render_state.is_some();
                    if !is_ghost && item.fow_visibility.visibility_alpha <= 0.01 {
                        continue;
                    }
                    if filter_scene::is_locked_filter_item(item, locked_binding) {
                        continue;
                    }
                    let Some(model) = graphics_system.get_model(&item.model_name) else { continue };
                    let Some(mesh) = model.meshes.get(item.mesh_index) else { continue };
                    let pose = if let Some(palette) = &item.admitted_skin {
                        Some(Arc::clone(palette.palette()))
                    } else if mesh.vertex_influences.is_some() {
                        Self::sample_bone_palette_for_item_with_model_resolver(item, |name| {
                            graphics_system.get_model(name).map(Arc::as_ref)
                        }).map(Arc::new)
                    } else {
                        None
                    };
                    sprite_stack_handled[idx] = sprite_stack.queue_item(
                        &device, &queue, mesh, item, &mut decode_tex, pose.as_deref().map(Vec::as_slice),
                        || sample_resolved_hierarchy_bind_pose_palette(model),
                        || self.field_models.replacement(mesh, item.house_color,
                            model.hierarchy_for_sampled_hlod_or_legacy()),
                    );
                }
            }
        }

        // Scope to ensure mutex lock is released before end_frame

        // Scope to ensure mutex lock is released before end_frame
        {
            let renderer_handle = self.renderer.renderer_handle();
            let mut renderer = match renderer_handle.try_lock() {
                Ok(guard) => guard,
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    // C++ winRepaint still runs after a 3D fault. End the
                    // WW3D frame so pending_frame is not leaked and the UI
                    // overlay still flushes.
                    let mut overlay = |frame: &mut ww3d_engine::RenderFrame| {
                        if let Some(ui) = ui_overlay.as_deref_mut() {
                            ui(frame, native_radar_frame.as_ref())
                        } else {
                            Ok(())
                        }
                    };
                    self.renderer
                        .end_frame_with_post_render(Some(&mut overlay))
                        .map_err(|error| {
                            anyhow::anyhow!("WW3D frame completion after queue poison: {error}")
                        })?;
                    return Err(anyhow::anyhow!(
                        "WW3D renderer handle poisoned - another thread panicked while holding the lock"
                    ));
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    warn!("WW3D renderer handle already locked - skipping mesh queue");
                    let mut overlay = |frame: &mut ww3d_engine::RenderFrame| {
                        if let Some(ui) = ui_overlay.as_deref_mut() {
                            ui(frame, native_radar_frame.as_ref())
                        } else {
                            Ok(())
                        }
                    };
                    self.renderer
                        .end_frame_with_post_render(Some(&mut overlay))
                        .map_err(|error| {
                            anyhow::anyhow!("WW3D frame completion after queue contention: {error}")
                        })?;
                    return Ok(());
                }
            };

            // Update camera state - must happen before queueing meshes.
            // Order matters: set_position marks the camera dirty and would
            // rebuild the just-installed matrices from view-plane/clip
            // defaults (90° FOV, near 1, far 1000), so it must run FIRST.
            // The explicit view/projection are installed last and stay
            // authoritative (C++ CameraClass::Apply parity: the D3D
            // projection built from ViewPlane/clip planes is what renders).
            #[cfg(feature = "game_client")]
            {
                self.camera.set_surface_detail(
                    native_terrain.is_some(),
                );
                self.camera.set_reef_waterlines(
                    native_terrain.map_or([[0.; 4]; 8], |terrain| terrain.reef_waterlines()),
                );
                self.camera.set_night_lighting(
                    native_terrain.is_some_and(|terrain| terrain.night()),
                );
            }
            self.camera.set_position(camera_position);
            self.camera.set_view_matrix(*view_matrix);
            self.camera.set_projection_matrix(*projection_matrix);
            let (viewport_min, viewport_max) = self.tactical_viewport.normalized_bounds();
            self.camera.set_viewport(viewport_min, viewport_max);
            renderer.set_camera(self.camera.clone());
            renderer.set_light_environment(Self::build_light_environment(
                lighting,
                &self.renderer.renderer_3d,
            ));
            renderer.set_projected_shroud(projected_shroud_binding);
            Self::log_visibility_probe(
                render_items,
                view_matrix,
                projection_matrix,
                camera_position,
            );
            Self::log_material_probe(render_items);

            if render_items.is_empty() {
                trace!("ForwardPass::render - presenting empty scene frame");
            }

            // Queue opaque + transparent geometry for rendering (skipping items handled by sprite_stack)
            use ww3d_renderer_3d::rendering::mesh_system::MeshGeometryClass;
            let mut queued_count = 0;
            let mut error_count = 0;
            let mut hidden_count = 0usize;
            let planes = extract_frustum_planes(&view_proj);
            let force_two_sided = force_two_sided();
            let has_object_scene_lights = self.object_scene_lights[0].is_some();
            #[cfg(feature = "game_client")]
            let has_dynamic_lights =
                lighting.is_some_and(|l| l.dynamic_lights.iter().any(|pulse| pulse.enabled));
            #[cfg(not(feature = "game_client"))]
            let has_dynamic_lights = false;
            let mut frame_meshes: game_engine::common::fast_hash::FxHashMap<
                (&str, usize, &str, Option<u32>),
                FrameMeshEntry,
            > = game_engine::common::fast_hash::FxHashMap::default();
            let mut frame_palettes = FramePaletteCache::default();
            let mut frame_drawable_lights: game_engine::common::fast_hash::FxHashMap<
                ([u32; 3], Option<[u32; 3]>),
                Arc<LightEnvironmentClass>,
            > = game_engine::common::fast_hash::FxHashMap::default();
            let has_sprite_stack_handled = !sprite_stack_handled.is_empty();
            #[cfg(feature = "game_client")]
            let mirror_height = sea_mirror.as_ref().map(|(level, _, _)| *level);
            #[cfg(not(feature = "game_client"))]
            let mirror_height = None;
            for (idx, item) in render_items.iter().enumerate() {
                if item.presentation_opacity <= 0.0
                    || !matches!(
                        item.render_pass,
                        RenderPass::ForwardOpaque
                            | RenderPass::ForwardTransparent
                            | RenderPass::Ghost
                    )
                {
                    continue;
                }
                let is_ghost =
                    item.render_pass == RenderPass::Ghost || item.ghost_render_state.is_some();
                if !is_ghost && item.fow_visibility.visibility_alpha <= 0.01 {
                    hidden_count += 1;
                    continue;
                }
                let casts_shadow = super::super::ruins::casts_volume_shadow(item);
                if item.shadow_only {
                    if casts_shadow && let Ok(Some(mesh)) = self.prepare_mesh_instance(graphics_system, item, lighting) {
                        renderer.queue_shadow_caster(mesh);
                    }
                    continue;
                }
                let half_built = casts_shadow && item.shadow_rise < 0.999;
                if half_built && item.shadow_rise > 0.03 {
                    let mut walls = item.clone();
                    let foot = Vec3::Y * item.world_matrix.w_axis.y;
                    walls.world_matrix = Mat4::from_translation(foot)
                        * Mat4::from_scale(Vec3::new(1., item.shadow_rise, 1.))
                        * Mat4::from_translation(-foot) * item.world_matrix;
                    walls.construction_front = None;
                    if let Ok(Some(mesh)) = self.prepare_mesh_instance(graphics_system, &walls, lighting) {
                        renderer.queue_shadow_caster(mesh);
                    }
                }
                let casts_shadow = casts_shadow && !half_built;
                if has_sprite_stack_handled && sprite_stack_handled[idx] {
                    if !is_ghost
                        && item.presentation_opacity > 0.01
                        && (casts_shadow
                            || occlusion.as_ref().is_some_and(|frame| frame.wants(item)))
                        && let Ok(Some(mesh)) =
                            self.prepare_mesh_instance(graphics_system, item, lighting)
                    {
                        if casts_shadow {
                            renderer.queue_shadow_caster(Arc::clone(&mesh));
                        }
                        if let Some(frame) = &mut occlusion
                            && frame.accepts(item, &mesh)
                        {
                            frame.push(item.object_id, mesh, view_proj, None);
                        }
                    }
                    queued_count += 1;
                    continue;
                }

                #[cfg(feature = "game_client")]
                if item.sea_mirror_only && sea_mirror.is_none() {
                    continue;
                }

                let field_livery = item
                    .field_skin
                    .then(|| field_model::livery(item.house_color));
                let mesh_key = (
                    item.model_name.as_str(),
                    item.mesh_index,
                    item.material_key.as_str(),
                    field_livery,
                );
                let entry = match frame_meshes.entry(mesh_key) {
                    std::collections::hash_map::Entry::Occupied(hit) => hit.into_mut(),
                    std::collections::hash_map::Entry::Vacant(slot) => {
                        let model = match self.ensure_mesh_model(graphics_system, item) {
                            Ok(Some(model)) => model,
                            Ok(None) => continue,
                            Err(e) => {
                                error!("Failed to resolve mesh for item {}: {e}", item.object_id);
                                error_count += 1;
                                continue;
                            }
                        };
                        let is_skinned = model.is_skinned();
                        let is_empty = model.vertices.is_empty();
                        let has_skin_flag = model.get_flag(MeshGeometryClass::SKIN);
                        slot.insert(FrameMeshEntry {
                            model,
                            is_skinned,
                            is_empty,
                            has_skin_flag,
                            bounds: None,
                        })
                    }
                };
                let locked =
                    !skip_scene && filter_scene::is_locked_filter_item(item, locked_binding);
                // Marker masks also need model-space bounds for animated meshes.
                // Share the scene cache and transform those bounds with the live bones.
                if !locked && !entry.is_empty && entry.bounds.is_none()
                    && (!entry.is_skinned || occlusion.as_ref().is_some_and(|f| f.wants(item)))
                {
                    mesh_cache_key(&mut self.mesh_cache_key, item);
                    entry.bounds = Some(match self.rigid_bounds.get(self.mesh_cache_key.as_str()) {
                        Some(&bounds) => bounds,
                        None => {
                            let bounds = local_bounds(&entry.model);
                            self.rigid_bounds.insert(self.mesh_cache_key.clone(), bounds);
                            bounds
                        }
                    });
                }
                let (visibility, precomputed_world) = if locked
                    || entry.is_skinned
                    || entry.is_empty
                {
                    (SceneVisibility::Main, None)
                } else {
                    // Cache in model space alongside the immutable asset. Test the
                    // frozen child pose before allocating an instance or lighting it.
                    let bounds = entry.bounds.expect("nonempty rigid model bounds");
                    let world_transform = item.world_matrix * item.mesh_local_transform;
                    let (center, radius) = world_sphere(world_transform, bounds);
                    (
                        scene_visibility(&planes, center, radius, camera_position, mirror_height),
                        Some(world_transform),
                    )
                };
                if visibility == SceneVisibility::Culled
                    && (!casts_shadow || item.sea_mirror_only)
                {
                    continue;
                }
                let model = Arc::clone(&entry.model);
                let has_skin_flag = entry.has_skin_flag;
                match self.prepare_resolved_mesh_inner(
                    graphics_system,
                    item,
                    lighting,
                    model,
                    has_skin_flag,
                    precomputed_world,
                    Some(&mut frame_palettes),
                    has_object_scene_lights
                        .then_some((&mut frame_drawable_lights, has_dynamic_lights)),
                    force_two_sided,
                ) {
                    Ok(Some(mesh)) => {
                        // C++ hides the locked Drawable during the refreshed
                        // filtered scene. Prepare its meshes once, then draw
                        // them after postRender using the new camera.
                        if locked {
                            if !item.sea_mirror_only {
                                locked_meshes.push(mesh);
                            }
                            continue;
                        }
                        // Keep offscreen casters in the stencil pass. Skinned
                        // meshes and locked filter targets retain their own bounds.
                        if visibility == SceneVisibility::Culled {
                            if casts_shadow && !item.sea_mirror_only {
                                renderer.queue_shadow_caster(mesh);
                            }
                            continue;
                        }
                        #[cfg(feature = "game_client")]
                        let reflect = sea_mirror.is_some()
                            && mesh.is_not_hidden_at_all()
                            && !mesh.is_disabled_by_debugger;
                        #[cfg(feature = "game_client")]
                        if item.sea_mirror_only || visibility == SceneVisibility::MirrorOnly {
                            if casts_shadow && !item.sea_mirror_only {
                                renderer.queue_shadow_caster(Arc::clone(&mesh));
                            }
                            if reflect {
                                reflected_meshes.push(mesh);
                            }
                            continue;
                        }
                        let occlusion_mesh = occlusion.as_ref().and_then(|frame| {
                            frame.accepts(item, &mesh).then(|| Arc::clone(&mesh))
                        });
                        // Reflect only accepted visible meshes. The same prepared
                        // instance carries pose, textures, tint and shroud.
                        #[cfg(feature = "game_client")]
                        let reflected = reflect.then(|| Arc::clone(&mesh));
                        // Queue mesh for rendering
                        if let Err(e) =
                            renderer.queue_mesh_with_shadow(mesh, casts_shadow)
                        {
                            error!("Failed to queue mesh for item {}: {e:?}", item.object_id);
                            error_count += 1;
                            // Continue processing other items instead of failing entire frame
                            continue;
                        }
                        #[cfg(feature = "game_client")]
                        if let Some(mesh) = reflected {
                            reflected_meshes.push(mesh);
                        }
                        if let (Some(frame), Some(mesh)) = (&mut occlusion, occlusion_mesh) {
                            frame.push(item.object_id, mesh, view_proj, entry.bounds);
                        }
                        queued_count += 1;
                    }
                    Ok(None) => {
                        // Model not available - already logged in prepare_mesh_instance
                        continue;
                    }
                    Err(e) => {
                        error!("Failed to prepare mesh for item {}: {e}", item.object_id);
                        error_count += 1;
                        // Continue processing other items
                        continue;
                    }
                }
            }

            trace!(
                "ForwardPass::render - queued {}/{} opaque+transparent items ({} errors, {} hidden-by-alpha)",
                queued_count,
                render_items.len(),
                error_count,
                hidden_count
            );
            queued_count_total = queued_count;
            queue_error_total = error_count;
        } // Mutex lock released here

        if !skip_scene {
            if let Some(sprite_stack) = self.sprite_stack.as_mut() {
                let sun_dir = lighting
                    .and_then(|l| l.sun_direction)
                    .map(Vec3::from_array)
                    .unwrap_or_else(|| Vec3::new(-0.4, -0.8, -0.4))
                    .normalize_or_zero();
                let sun_color = lighting
                    .and_then(|l| l.sun_color)
                    .map(Vec3::from_array)
                    .unwrap_or(Vec3::new(0.95, 0.92, 0.86));
                let ambient_color = lighting
                    .and_then(|l| l.ambient_color)
                    .map(Vec3::from_array)
                    .unwrap_or(Vec3::new(0.45, 0.48, 0.54));
                if let Some(prepared) = sprite_stack.finish_frame(
                    self.device.as_ref(),
                    self.queue.as_ref(),
                    view_proj,
                    sun_dir,
                    sun_color,
                    ambient_color,
                ) {
                    let viewport = self.tactical_viewport;
                    self.renderer
                        .enqueue_frame_work(FramePhase::OccludedStencil, move |frame| {
                            let size = frame.size();
                            let rect = viewport.attachment_rect(size);
                            prepared.record(frame.scene_pass(), rect, size);
                            Ok(())
                        });
                }
            }
        }

        if let Some(occlusion) = occlusion {
            occlusion.enqueue(
                &mut self.renderer,
                &mut self.occlusion_color_bindings,
                self.tactical_viewport.normalized_bounds(),
            );
        }

        #[cfg(feature = "game_client")]
        if !skip_scene && let Some(terrain) = native_terrain {
            let (min, max) = self.tactical_viewport.normalized_bounds();
            let (to_sun, time, floor) = terrain.sky_state();
            self.renderer.set_scene_air(ww3d_renderer_3d::rendering::post_process::SceneAir {
                to_sun,
                time,
                floor,
                night: terrain.night(),
                cover: terrain.sky.cover,
                rain: terrain.sky.rain,
                snow: terrain.sky.snow,
                dust: terrain.sky.dust,
                flash: terrain.bolt[3],
                daylight: terrain.sky.daylight(),
                bolt: terrain.bolt,
            });
            self.renderer.request_scene_effects(
                self.scene_effects, *projection_matrix, *view_matrix, [min.x, min.y, max.x, max.y],
            );
        }

        #[cfg(feature = "game_client")]
        let prepared_waypoints = if !skip_scene && native_terrain.is_some() {
            self.prepare_native_waypoint_overlay(
                graphics_system,
                waypoint_overlay,
                camera_position,
                view_proj,
            )
        } else {
            None
        };

        // C++ W3DInGameUI::draw paints the GUI exactly once post-scene
        // (winRepaint at the end of the frame). A pre-scene flush here
        // double-paints the UI, double-applies alpha, and consumes button
        // clock requests in an erased pass (clock rings vanish), so only
        // the post-frame registration below remains. Error paths above
        // still enqueue post-frame flushes so the overlay survives 3D faults.
        let renderer_handle = self.renderer.renderer_handle();
        let camera = &mut self.camera;
        let mut finish_scene = |frame: &mut ww3d_engine::RenderFrame| {
            let updated_camera = if let Some(callback) = post_render.as_mut() {
                callback(frame, graphics_system)?
            } else {
                None
            };
            // A late filter may commit a new receiving camera. Use that exact
            // submitted pose for the HUD; this only projects, never advances it.
            let radar_for_draw = native_radar_frame.as_ref().map(|radar| {
                updated_camera.map_or_else(
                    || radar.clone(),
                    |camera| radar.with_matrices(camera.view, camera.projection),
                )
            });
            if !skip_scene && !locked_meshes.is_empty() {
                let mut renderer = renderer_handle.lock().map_err(|_| {
                    ww3d_renderer_3d::Error::InvalidOperation(
                        "locked Drawable renderer poisoned".into(),
                    )
                })?;
                if let Some(updated) = updated_camera {
                    camera.set_position(updated.position);
                    camera.set_view_matrix(updated.view);
                    camera.set_projection_matrix(updated.projection);
                    renderer.set_camera(camera.clone());
                }
                renderer.render_mesh_batch_into_frame(frame, &locked_meshes)?;
            }
            if let Some(overlay) = post_draw_overlay.as_mut() {
                overlay(frame)?;
            }
            if let Some(ui) = ui_overlay.as_deref_mut() {
                ui(frame, radar_for_draw.as_ref())?;
            }
            Ok(())
        };

        let finish = crate::platform::MonotonicInstant::now();
        // Scene effects finish on this frame, before its UI overlay and submission.
        #[cfg(feature = "game_client")]
        {
            let viewport = self.tactical_viewport;
            let particle_renderer = &mut self.particle_renderer;
            if let Some(renderer) = particle_renderer.as_mut() {
                renderer.set_particle_sun(
                    lighting.and_then(|l| l.sun_direction).unwrap_or([-0.5, -1., -0.5]),
                    lighting.and_then(|l| l.sun_color).unwrap_or([1., 0.9, 0.8]),
                );
            }
            let waypoint_gpu = self.waypoint_ribbon_gpu.as_ref();
            let mut draw_waypoints = |frame: &mut ww3d_engine::RenderFrame| {
                if let Some(waypoints) = prepared_waypoints.as_ref() {
                    let rect = viewport.attachment_rect(frame.size());
                    waypoints.record(frame, &renderer_handle, waypoint_gpu, rect)?;
                }
                Ok(())
            };
            let mut native_pass = |kind, frame: &mut ww3d_engine::RenderFrame| {
                if kind == ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::ClientEffects {
                    return match (particle_renderer.as_mut(), pending_effects.pop_front()) {
                        (Some(renderer),Some(data))=>Self::record_client_effect_draw(renderer,data,viewport.attachment_rect(frame.size()),frame),
                        _=>Err(ww3d_renderer_3d::Error::InvalidOperation("native client effect marker has no receiving owner/frame".into())),
                    };
                }
                if kind == ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass::TerrainGround {
                    if let Some((level, color, depth)) = sea_mirror {
                        renderer_handle.lock().map_err(|_| {
                            ww3d_renderer_3d::Error::InvalidOperation("sea mirror renderer poisoned".into())
                        })?.render_sea_mirror(frame, &reflected_meshes, level, color, depth)?;
                        if let Some(renderer) = particle_renderer.as_mut() {
                            for effects in &pending_effects {
                                if let Some(mirror) = effects.particles.as_ref().and_then(|p| p.mirror.as_ref()) {
                                    renderer.render_prepared_sea_particles(frame.encoder(), color, depth, mirror);
                                }
                            }
                        }
                    }
                }
                let rect = viewport.attachment_rect(frame.size());
                native_terrain_pass::record(
                    kind,
                    native_terrain,
                    frame,
                    rect,
                    terrain_clear_color,
                    prepared_waypoints
                        .as_ref()
                        .map(|_| &mut draw_waypoints as &mut _),
                )
            };
            self.renderer
                .end_frame_with_scoped_native_passes(
                    skip_scene,
                    Some(&mut finish_scene),
                    Some(&mut native_pass),
                )
                .map_err(|e| anyhow::anyhow!("WW3D renderer end_frame failed: {e:?}"))?;
        }
        #[cfg(not(feature = "game_client"))]
        self.renderer
            .end_frame_with_scene_policy(skip_scene, Some(&mut finish_scene))
            .map_err(|e| anyhow::anyhow!("WW3D renderer end_frame failed: {e:?}"))?;

        self.finish_frame_ms = finish.elapsed().as_secs_f32() * 1000.;
        // The specific draw is part of this frame, after end_frame sampled
        // its ordinary scene counters. Publish its accumulated mesh statistics
        // without reviving old counts on a retained/skip-render offer.
        if !skip_scene && !locked_meshes.is_empty() {
            self.renderer.snapshot_stats();
        }
        let stats = self.renderer.stats();
        if queued_count_total > 0 {
            debug!(
                "ForwardPass presented: queued={} queue_errors={} draw_calls={} meshes={} tris={}",
                queued_count_total,
                queue_error_total,
                stats.draw_calls,
                stats.meshes_rendered,
                stats.triangles_rendered
            );
        }

        Ok(())
    }
}
