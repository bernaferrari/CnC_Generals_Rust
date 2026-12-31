use super::*;
use crate::graphics::{
    occlusion_bridge::{OcclusionFrame, OcclusionRole},
    ui_radar::NativeRadarFrame, ui_render_pass::NativeUiOverlay,
};
use game_engine::common::fast_hash::FxHashMap;
use ww3d_engine::RenderFrame;
use ww3d_renderer_3d::rendering::wgpu_main_renderer::SceneOutcome;
use ww3d_renderer_3d::{Renderer, rendering::projected_shroud::FrozenProjectedShroudTexture};

pub(in super::super) struct ForwardScene<'a> {
    pub items: &'a [RenderItem],
    pub camera: FilterCameraMatrices,
    pub lighting: Option<&'a CachedLighting>,
    pub projected_shroud: Option<&'a crate::fow_rendering::ProjectedShroudSnapshot>,
    pub skip_scene: bool,
    pub locked_binding: Option<FrozenDirectDrawableSceneCandidate>,
    #[cfg(feature = "game_client")]
    pub native_terrain: Option<&'a game_client::terrain::terrain_visual::TerrainVisualImpl>,
    #[cfg(feature = "game_client")]
    pub terrain_clear_color: wgpu::Color,
}

impl<'a> ForwardScene<'a> {
    pub(in super::super) fn new(
        items: &'a [RenderItem],
        view: Mat4,
        projection: Mat4,
        position: Vec3,
    ) -> Self {
        Self {
            items,
            camera: FilterCameraMatrices {
                view,
                projection,
                position,
            },
            lighting: None,
            projected_shroud: None,
            skip_scene: false,
            locked_binding: None,
            #[cfg(feature = "game_client")]
            native_terrain: None,
            #[cfg(feature = "game_client")]
            terrain_clear_color: wgpu::Color::BLACK,
        }
    }
}

type FilterCallback<'a> = dyn FnMut(&mut RenderFrame, &mut GraphicsSystem) -> RendererResult<Option<FilterCameraMatrices>>
    + 'a;
type DrawCallback<'a> = dyn FnMut(&mut RenderFrame) -> RendererResult<()> + 'a;

#[derive(Default)]
pub(in super::super) struct FrameOverlays<'a, 'ui> {
    pub post_render: Option<&'a mut FilterCallback<'a>>,
    pub post_draw_overlay: Option<&'a mut DrawCallback<'a>>,
    pub ui_overlay: Option<&'a mut NativeUiOverlay<'ui>>,
}

impl FrameOverlays<'_, '_> {
    fn paint_ui(
        &mut self,
        frame: &mut RenderFrame,
        radar: Option<&NativeRadarFrame>,
    ) -> RendererResult<()> {
        if let Some(ui) = self.ui_overlay.as_deref_mut() {
            ui(frame, radar)?;
        }
        Ok(())
    }

    // W3DView.cpp:1525–1574. The filter may advance the camera. Both the
    // locked Drawable and HUD must use that same pose, in that order.
    fn finish(
        &mut self,
        frame: &mut RenderFrame,
        graphics: &mut GraphicsSystem,
        radar: Option<&NativeRadarFrame>,
        draw_locked: impl FnOnce(&mut RenderFrame, Option<FilterCameraMatrices>) -> RendererResult<()>,
    ) -> RendererResult<()> {
        let updated = match self.post_render.as_deref_mut() {
            Some(filter) => filter(frame, graphics)?,
            None => None,
        };
        draw_locked(frame, updated)?;
        if let Some(overlay) = self.post_draw_overlay.as_deref_mut() {
            overlay(frame)?;
        }
        let reprojected = radar
            .zip(updated)
            .map(|(radar, camera)| radar.with_matrices(camera.view, camera.projection));
        self.paint_ui(frame, reprojected.as_ref().or(radar))
    }
}

// The exact view also determines the camera transform and position.
fn install_camera(camera: &mut CameraClass, pose: FilterCameraMatrices) {
    camera.set_matrices(pose.view, pose.projection);
}

#[derive(Default)]
struct QueuedScene {
    locked: Vec<Arc<MeshClass>>,
    #[cfg(feature = "game_client")]
    reflected: Vec<Arc<MeshClass>>,
    occlusion: Option<OcclusionFrame>,
    queued: usize,
    errors: usize,
    hidden: usize,
}

impl ForwardPass {
    pub(in super::super) fn render(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        scene: ForwardScene<'_>,
        mut overlays: FrameOverlays<'_, '_>,
    ) -> Result<()> {
        #[cfg(feature = "game_client")]
        let pending_effects = std::mem::take(&mut self.pending_client_effects);
        let mut queued = QueuedScene {
            occlusion: self.pending_occlusion.take().filter(|_| !scene.skip_scene),
            ..Default::default()
        };
        self.texture_dirs.clear();
        self.begin_frame_ms = 0.;
        self.finish_frame_ms = 0.;
        // Check if renderer is ready before attempting to render
        // This prevents crashes when engine is shutting down or not initialized
        if !self.is_ready() {
            self.renderer.discard_queued_frame_callbacks();
            warn!("ForwardPass::render - engine not ready, skipping frame");
            return Ok(());
        }

        // C++ parity: first-use textures should resolve quickly; avoid one-texture-per-frame trickle.
        self.stream_pending_textures(self.texture_stream_budget());

        let shroud = self.prepare_scene_lighting(&scene);
        if !self.acquire_frame()? {
            return Ok(());
        }
        let view_proj = scene.camera.projection * scene.camera.view;
        #[cfg(feature = "game_client")]
        let sea_mirror = scene
            .native_terrain
            .filter(|_| !scene.skip_scene)
            .and_then(|terrain| terrain.sea_mirror_targets(view_proj));
        #[cfg(feature = "game_client")]
        let mirror_height = sea_mirror.map(|(level, _, _)| level);
        #[cfg(not(feature = "game_client"))]
        let mirror_height = None;
        let sprites = if scene.skip_scene {
            Vec::new()
        } else {
            self.queue_frame_sprites(graphics_system, scene.items, scene.locked_binding)
        };

        // Never hold the renderer lock while completing the frame.
        {
            let handle = self.renderer.renderer_handle();
            let mut renderer = match handle.try_lock() {
                Ok(guard) => guard,
                Err(error) => {
                    let poisoned = matches!(error, std::sync::TryLockError::Poisoned(_));
                    drop(error);
                    return self.finish_faulted_frame(&mut overlays, poisoned);
                }
            };
            self.configure_renderer(&mut renderer, &scene, shroud);
            // A retained filter image has no draw list. Missing sprite data
            // alone means the mesh fallback is active, not that collection stopped.
            if !scene.skip_scene {
                let mut queue = MeshQueue {
                    pass: self,
                    renderer: &mut renderer,
                    graphics: graphics_system,
                    scene: &scene,
                    output: &mut queued,
                    view_proj,
                    planes: extract_frustum_planes(&view_proj),
                    mirror_height,
                    models: FxHashMap::default(),
                    cache: MeshCache::new(scene.lighting),
                };
                queue.submit(&sprites);
            }
        }
        if !scene.skip_scene {
            self.finish_frame_sprites(view_proj, scene.lighting);
        }
        if let Some(occlusion) = queued.occlusion.take() {
            occlusion.enqueue(
                &mut self.renderer,
                &mut self.occlusion_color_bindings,
                self.tactical_viewport.normalized_bounds(),
            );
        }

        #[cfg(feature = "game_client")]
        let prepared_waypoints = self.prepare_terrain_effects(graphics_system, &scene, view_proj);
        self.submit_frame(
            graphics_system,
            &scene,
            overlays,
            &queued,
            #[cfg(feature = "game_client")]
            NativeDraw {
                pending_effects,
                sea_mirror,
                prepared_waypoints,
            },
        )?;
        self.publish_mesh_stats(&queued);
        Ok(())
    }

    fn prepare_scene_lighting(
        &mut self,
        scene: &ForwardScene<'_>,
    ) -> Option<FrozenProjectedShroudTexture> {
        let lighting = scene.lighting;
        let projected_shroud = scene.projected_shroud;
        #[cfg(feature = "game_client")]
        let native_terrain = scene.native_terrain;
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

        projected_shroud_binding
    }

    fn acquire_frame(&mut self) -> Result<bool> {
        // An occluded window must not fail the frame or present into a drawable
        // the compositor will not take.
        let begin = crate::platform::MonotonicInstant::now();
        if let Err(err) = self.renderer.begin_frame() {
            let message = err.to_string();
            if message.contains("surface occluded") || message.contains("surface timeout") {
                if std::env::var_os("GENERALS_CAMERA_GATE_REQUEST").is_some() {
                    let state = self.renderer.engine.lock().frame_submit_state();
                    let state = state.lock();
                    warn!(
                        "ForwardPass::render skipped surface acquisition: {message}; total_owned_submits={} last_frame_submit_count={} frame_is_active={}",
                        ww3d_engine::total_owned_submits(&state),
                        ww3d_engine::last_frame_submit_count(&state),
                        ww3d_engine::frame_is_active(&state),
                    );
                }
                return Ok(false);
            }
            return Err(anyhow::anyhow!(
                "WW3D renderer begin_frame failed: {message}"
            ));
        }

        self.begin_frame_ms = begin.elapsed().as_secs_f32() * 1000.;

        Ok(true)
    }

    fn finish_faulted_frame(
        &mut self,
        overlays: &mut FrameOverlays<'_, '_>,
        poisoned: bool,
    ) -> Result<()> {
        if !poisoned {
            warn!("WW3D renderer handle already locked - skipping mesh queue");
        }
        // C++ winRepaint still draws the UI after a scene fault.
        let radar = self.native_radar_frame.as_ref();
        let mut overlay = |frame: &mut RenderFrame, _| overlays.paint_ui(frame, radar);
        let cause = if poisoned { "poison" } else { "contention" };
        self.renderer
            .end_frame_with_scoped_native_passes(false, Some(&mut overlay), None)
            .map_err(|error| {
                anyhow::anyhow!("WW3D frame completion after queue {cause}: {error}")
            })?;
        if poisoned {
            return Err(anyhow::anyhow!(
                "WW3D renderer handle poisoned - another thread panicked while holding the lock"
            ));
        }

        Ok(())
    }

    fn configure_renderer(
        &mut self,
        renderer: &mut Renderer,
        scene: &ForwardScene<'_>,
        shroud: Option<FrozenProjectedShroudTexture>,
    ) {
        #[cfg(feature = "game_client")]
        let native_terrain = scene.native_terrain;
        #[cfg(feature = "game_client")]
        {
            self.camera.set_surface_detail(native_terrain.is_some());
            self.camera.set_reef_waterlines(
                native_terrain.map_or([[0.; 4]; 8], |terrain| terrain.reef_waterlines()),
            );
            self.camera
                .set_night_lighting(native_terrain.is_some_and(|terrain| terrain.night()));
        }

        install_camera(&mut self.camera, scene.camera);
        let (viewport_min, viewport_max) = self.tactical_viewport.normalized_bounds();
        self.camera.set_viewport(viewport_min, viewport_max);
        renderer.set_camera(self.camera.clone());
        renderer.set_light_environment(Self::build_light_environment(
            scene.lighting,
            &self.renderer.renderer_3d,
        ));

        renderer.set_projected_shroud(shroud);
        let frame = self.diagnostics.frames;
        self.diagnostics.frames = frame.wrapping_add(1);
        if frame.is_multiple_of(120) {
            Self::log_visibility_probe(
                frame,
                scene.items,
                &scene.camera.view,
                &scene.camera.projection,
                scene.camera.position,
            );
            Self::log_material_probe(frame, scene.items);
        }
        if scene.items.is_empty() {
            trace!("ForwardPass::render - presenting empty scene frame");
        }
    }

    #[cfg(feature = "game_client")]
    fn prepare_terrain_effects(
        &mut self,
        graphics: &GraphicsSystem,
        scene: &ForwardScene<'_>,
        view_proj: Mat4,
    ) -> Option<native_waypoint_overlay::NativeWaypointDraw> {
        let terrain = scene.native_terrain.filter(|_| !scene.skip_scene)?;
        let (min, max) = self.tactical_viewport.normalized_bounds();
        let (to_sun, time, floor) = terrain.sky_state();
        self.renderer
            .set_scene_air(ww3d_renderer_3d::rendering::post_process::SceneAir {
                to_sun,
                time,
                floor,
                night: terrain.night(),
                cover: terrain.skybox.sky.cover,
                rain: terrain.skybox.sky.rain,
                snow: terrain.skybox.sky.snow,
                dust: terrain.skybox.sky.dust,
                flash: terrain.skybox.bolt[3],
                daylight: terrain.skybox.sky.daylight(),
                bolt: terrain.skybox.bolt,
            });
        self.renderer.request_scene_effects(
            self.scene_effects,
            scene.camera.projection,
            scene.camera.view,
            [min.x, min.y, max.x, max.y],
        );

        // Between ticks reuse the previous route and rally paths without
        // copying all their control points on each display frame.
        let paths = std::mem::take(&mut self.pending_waypoint_overlay);
        let draw = self.prepare_native_waypoint_overlay(
            graphics,
            &paths,
            scene.camera.position,
            view_proj,
        );
        self.pending_waypoint_overlay = paths;
        draw
    }

    fn submit_frame(
        &mut self,
        graphics_system: &mut GraphicsSystem,
        scene: &ForwardScene<'_>,
        mut overlays: FrameOverlays<'_, '_>,
        queued: &QueuedScene,
        #[cfg(feature = "game_client")] mut native: NativeDraw<'_>,
    ) -> Result<()> {
        let skip_scene = scene.skip_scene;
        let radar = self.native_radar_frame.as_ref();
        let renderer_handle = self.renderer.renderer_handle();
        let camera = &mut self.camera;
        let mut finish_scene = |frame: &mut RenderFrame, outcome| {
            if outcome == SceneOutcome::Failed {
                return overlays.paint_ui(frame, radar);
            }
            overlays.finish(frame, graphics_system, radar, |frame, updated_camera| {
                if queued.locked.is_empty() {
                    return Ok(());
                }
                let mut renderer = renderer_handle.lock().map_err(|_| {
                    ww3d_renderer_3d::Error::InvalidOperation(
                        "locked Drawable renderer poisoned".into(),
                    )
                })?;
                if let Some(updated) = updated_camera {
                    install_camera(camera, updated);
                    renderer.set_camera(camera.clone());
                }

                renderer.render_mesh_batch_into_frame(frame, &queued.locked)
            })
        };

        let finish = crate::platform::MonotonicInstant::now();
        // Scene effects finish on this frame, before its UI overlay and submission.
        #[cfg(feature = "game_client")]
        {
            use ww3d_renderer_3d::rendering::wgpu_main_renderer::ScopedNativePass;
            let lighting = scene.lighting;
            let viewport = self.tactical_viewport;
            let particle_renderer = &mut self.particle_renderer;
            if let Some(renderer) = particle_renderer.as_mut() {
                renderer.set_particle_sun(
                    lighting
                        .and_then(|l| l.sun_direction)
                        .unwrap_or([-0.5, -1., -0.5]),
                    lighting.and_then(|l| l.sun_color).unwrap_or([1., 0.9, 0.8]),
                );
            }
            let waypoint_gpu = self.waypoint_ribbon_gpu.as_ref();
            let mut native_pass = |kind, frame: &mut RenderFrame| {
                match kind {
                    ScopedNativePass::ClientEffects => {
                        // ParticleCamera already maps into attachment coordinates.
                        let rect = viewport.attachment_rect(frame.size());
                        return native.draw_effect(particle_renderer.as_mut(), frame, rect);
                    }
                    ScopedNativePass::TerrainGround => {
                        native.draw_mirror(
                            &renderer_handle,
                            particle_renderer.as_mut(),
                            &queued.reflected,
                            frame,
                        )?;
                    }
                    _ => {}
                }
                let world_view = viewport.scene_viewport(frame.size());
                let mut draw_waypoints = |frame: &mut RenderFrame| {
                    if let Some(waypoints) = &native.prepared_waypoints {
                        waypoints.record(frame, &renderer_handle, waypoint_gpu, world_view)?;
                    }
                    Ok(())
                };
                native_terrain_pass::record(
                    kind,
                    scene.native_terrain,
                    frame,
                    world_view,
                    scene.terrain_clear_color,
                    native
                        .prepared_waypoints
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
            .end_frame_with_scoped_native_passes(skip_scene, Some(&mut finish_scene), None)
            .map_err(|e| anyhow::anyhow!("WW3D renderer end_frame failed: {e:?}"))?;

        self.finish_frame_ms = finish.elapsed().as_secs_f32() * 1000.;

        Ok(())
    }

    fn publish_mesh_stats(&mut self, queued: &QueuedScene) {
        // The specific draw is part of this frame, after end_frame sampled
        // its ordinary scene counters. Publish its accumulated mesh statistics
        // without reviving old counts on a retained/skip-render offer.
        if !queued.locked.is_empty() {
            self.renderer.snapshot_stats();
        }
        let stats = self.renderer.stats();
        if queued.queued > 0 {
            debug!(
                "ForwardPass presented: queued={} queue_errors={} draw_calls={} meshes={} tris={}",
                queued.queued,
                queued.errors,
                stats.draw_calls,
                stats.meshes_rendered,
                stats.triangles_rendered
            );
        }
    }

    /// Slicing and texture decoding must not hold the renderer mutex.
    fn queue_frame_sprites(
        &mut self,
        graphics_system: &GraphicsSystem,
        render_items: &[RenderItem],
        locked_binding: Option<FrozenDirectDrawableSceneCandidate>,
    ) -> Vec<ForwardVisibility> {
        let Some(sprite_stack) = self.sprite_stack.as_mut() else {
            return Vec::new();
        };
        sprite_stack.begin_frame();
        let mut handled = Vec::with_capacity(render_items.len());
        let device = Arc::clone(&self.device);
        let queue = Arc::clone(&self.queue);
        let assets = self.application_assets.clone();
        let mut decode_tex = |name: &str| {
            crate::graphics::sprite_stack::decode_archive_texture_for_slicer(&assets, name)
        };
        for (idx, item) in render_items.iter().enumerate() {
            let visibility = forward_visibility(item);
            handled.push(visibility);
            let ForwardVisibility::Mesh { ghost } = visibility else {
                continue;
            };
            if item.sea_mirror_only || filter_scene::is_locked_filter_item(item, locked_binding) {
                continue;
            }
            let Some(model) = graphics_system.get_model(&item.model_name) else {
                continue;
            };
            let Some(mesh) = model.meshes.get(item.mesh_index) else {
                continue;
            };
            let pose = if let Some(palette) = &item.admitted_skin {
                Some(Arc::clone(palette.palette()))
            } else if mesh.vertex_influences.is_some() {
                Self::sample_bone_palette_for_item_with_model_resolver(item, |name| {
                    graphics_system.get_model(name).map(Arc::as_ref)
                })
                .map(Arc::new)
            } else {
                None
            };
            if sprite_stack.queue_item(
                &device,
                &queue,
                mesh,
                item,
                &mut decode_tex,
                pose.as_deref().map(Vec::as_slice),
                || sample_resolved_hierarchy_bind_pose_palette(model),
                || {
                    self.field_models.replacement(
                        mesh,
                        item.house_color,
                        model.hierarchy_for_sampled_hlod_or_legacy(),
                    )
                },
            ) {
                handled[idx] = ForwardVisibility::Sprite {
                    mask: !ghost && item.presentation_opacity > 0.01,
                };
            }
        }
        handled
    }

    fn finish_frame_sprites(&mut self, view_proj: Mat4, lighting: Option<&CachedLighting>) {
        let Some(sprite_stack) = self.sprite_stack.as_mut() else {
            return;
        };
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
                    let view = viewport.scene_viewport(frame.size());
                    prepared.record(frame.scene_pass(), view);
                    Ok(())
                });
        }
    }
}

#[derive(Clone, Copy)]
enum ForwardVisibility {
    Excluded,
    Hidden,
    Mesh { ghost: bool },
    Sprite { mask: bool },
}

/// Ghost draws survive shroud fading. Sprite slicing and mesh submission
/// must admit the same items, even when a model falls back to a mesh.
fn forward_visibility(item: &RenderItem) -> ForwardVisibility {
    if item.presentation_opacity <= 0.
        || !matches!(
            item.render_pass,
            RenderPass::ForwardOpaque | RenderPass::ForwardTransparent | RenderPass::Ghost
        )
    {
        ForwardVisibility::Excluded
    } else if item.render_pass == RenderPass::Ghost || item.ghost_render_state.is_some() {
        ForwardVisibility::Mesh { ghost: true }
    } else if item.fow_visibility.visibility_alpha <= 0.01 {
        ForwardVisibility::Hidden
    } else {
        ForwardVisibility::Mesh { ghost: false }
    }
}

#[cfg(feature = "game_client")]
struct NativeDraw<'a> {
    pending_effects: std::collections::VecDeque<NativeClientEffectFrame>,
    sea_mirror: Option<(f32, &'a wgpu::TextureView, &'a wgpu::TextureView)>,
    prepared_waypoints: Option<native_waypoint_overlay::NativeWaypointDraw>,
}

#[cfg(feature = "game_client")]
impl NativeDraw<'_> {
    fn draw_effect(
        &mut self,
        renderer: Option<&mut ParticleRenderer>,
        frame: &mut RenderFrame,
        rect: (f32, f32, f32, f32),
    ) -> RendererResult<()> {
        match (renderer, self.pending_effects.pop_front()) {
            (Some(renderer), Some(data)) => {
                ForwardPass::record_client_effect_draw(renderer, data, rect, frame)
            }
            _ => Err(ww3d_renderer_3d::Error::InvalidOperation(
                "native client effect marker has no receiving owner/frame".into(),
            )),
        }
    }

    // Reflection samples the remaining particle batches without consuming
    // the ordered effect markers used by the main pass.
    fn draw_mirror(
        &self,
        handle: &std::sync::Mutex<Renderer>,
        particles: Option<&mut ParticleRenderer>,
        reflected: &[Arc<MeshClass>],
        frame: &mut RenderFrame,
    ) -> RendererResult<()> {
        let Some((level, color, depth)) = self.sea_mirror else {
            return Ok(());
        };
        handle
            .lock()
            .map_err(|_| {
                ww3d_renderer_3d::Error::InvalidOperation("sea mirror renderer poisoned".into())
            })?
            .render_sea_mirror(frame, reflected, level, color, depth)?;
        if let Some(renderer) = particles {
            for mirror in self
                .pending_effects
                .iter()
                .filter_map(|effects| effects.particles.as_ref()?.mirror.as_ref())
            {
                renderer.render_prepared_sea_particles(frame.encoder(), color, depth, mirror);
            }
        }
        Ok(())
    }
}

// A mesh can be absent from the color pass but still contribute a stencil
// shadow or a sea reflection. Decide before allocating or lighting instances.
#[derive(Debug, PartialEq, Eq)]
enum MeshRoute {
    Skip,
    Locked,
    Shadow,
    Mirror { shadow: bool },
    Main { shadow: bool },
}

fn mesh_route(
    visibility: SceneVisibility,
    locked: bool,
    mirror_only: bool,
    casts_shadow: bool,
) -> MeshRoute {
    if locked {
        return if mirror_only {
            MeshRoute::Skip
        } else {
            MeshRoute::Locked
        };
    }
    let shadow = casts_shadow && !mirror_only;
    match visibility {
        SceneVisibility::Culled if shadow => MeshRoute::Shadow,
        SceneVisibility::Culled => MeshRoute::Skip,
        SceneVisibility::Main if !mirror_only => MeshRoute::Main { shadow },
        _ => MeshRoute::Mirror { shadow },
    }
}

type ModelKey<'a> = (&'a str, usize, &'a str, Option<mesh_prep::Livery>);

/// These caches borrow the current item list. They expire before frame
/// callbacks, while QueuedScene retains only the accepted instances.
struct MeshQueue<'frame, 'items> {
    pass: &'frame mut ForwardPass,
    renderer: &'frame mut Renderer,
    graphics: &'frame GraphicsSystem,
    scene: &'frame ForwardScene<'items>,
    output: &'frame mut QueuedScene,
    view_proj: Mat4,
    planes: [CullingPlane; 6],
    mirror_height: Option<f32>,
    models: FxHashMap<ModelKey<'items>, Arc<CachedMesh>>,
    cache: MeshCache<'items>,
}

impl<'items> MeshQueue<'_, 'items> {
    fn submit(&mut self, sprites: &[ForwardVisibility]) {
        for (idx, item) in self.scene.items.iter().enumerate() {
            let visibility = sprites
                .get(idx)
                .copied()
                .unwrap_or_else(|| forward_visibility(item));
            match visibility {
                ForwardVisibility::Excluded => continue,
                ForwardVisibility::Hidden => {
                    self.output.hidden += 1;
                    continue;
                }
                ForwardVisibility::Mesh { .. } | ForwardVisibility::Sprite { .. } => {}
            };
            let casts_shadow = super::super::ruins::casts_volume_shadow(item);
            if item.shadow_only {
                if casts_shadow {
                    self.queue_shadow(item);
                }
                continue;
            }
            let half_built = casts_shadow && item.shadow_rise < 0.999;
            if half_built && item.shadow_rise > 0.03 {
                let mut walls = item.clone();
                let foot = Vec3::Y * item.world_matrix.w_axis.y;
                walls.world_matrix = Mat4::from_translation(foot)
                    * Mat4::from_scale(Vec3::new(1., item.shadow_rise, 1.))
                    * Mat4::from_translation(-foot)
                    * item.world_matrix;
                walls.construction_front = None;

                self.queue_shadow(&walls);
            }
            let casts_shadow = casts_shadow && !half_built;
            if let ForwardVisibility::Sprite { mask } = visibility {
                if mask {
                    self.queue_sprite_mask(item, casts_shadow);
                }
                self.output.queued += 1;
                continue;
            }

            #[cfg(feature = "game_client")]
            if item.sea_mirror_only && self.mirror_height.is_none() {
                continue;
            }
            if let Err(error) = self.submit_mesh(item, casts_shadow) {
                error!(
                    "Failed to submit mesh for item {}: {error:#}",
                    item.object_id
                );
                self.output.errors += 1;
            }
        }
        trace!(
            "ForwardPass::render - queued {}/{} opaque+transparent items ({} errors, {} hidden-by-alpha)",
            self.output.queued,
            self.scene.items.len(),
            self.output.errors,
            self.output.hidden
        );
    }

    fn queue_shadow(&mut self, item: &RenderItem) {
        if let Ok(Some(mesh)) =
            self.pass
                .prepare_mesh_instance(self.graphics, item, self.scene.lighting)
        {
            self.renderer.queue_shadow_caster(mesh);
        }
    }

    fn queue_sprite_mask(&mut self, item: &RenderItem, casts_shadow: bool) {
        let occlusion = &mut self.output.occlusion;
        let role = occlusion.as_ref().and_then(|frame| frame.role(item));
        if !casts_shadow && role.is_none() {
            return;
        }
        let Ok(Some(mesh)) =
            self.pass
                .prepare_mesh_instance(self.graphics, item, self.scene.lighting)
        else {
            return;
        };
        if casts_shadow {
            self.renderer.queue_shadow_caster(Arc::clone(&mesh));
        }
        if let (Some(frame), Some(role)) = (occlusion, role)
            && role.accepts(&mesh)
        {
            frame.push(role, mesh, self.view_proj, None);
        }
    }

    fn submit_mesh(&mut self, item: &'items RenderItem, casts_shadow: bool) -> Result<()> {
        let key = (
            item.model_name.as_str(),
            item.mesh_index,
            item.material_key.as_str(),
            own_colours(item),
        );
        let entry = match self.models.entry(key) {
            std::collections::hash_map::Entry::Occupied(hit) => hit.into_mut(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                let Some(model) = self.pass.ensure_mesh_model(self.graphics, item)? else {
                    return Ok(());
                };
                slot.insert(model)
            }
        };
        let locked = filter_scene::is_locked_filter_item(item, self.scene.locked_binding);
        let (visibility, world) = if locked || entry.is_empty || entry.is_skinned {
            (SceneVisibility::Main, None)
        } else {
            let world = item.world_matrix * item.mesh_local_transform;
            let (center, radius) = world_sphere(world, entry.bounds());
            (
                scene_visibility(
                    &self.planes,
                    center,
                    radius,
                    self.scene.camera.position,
                    self.mirror_height,
                ),
                Some(world),
            )
        };
        let route = mesh_route(visibility, locked, item.sea_mirror_only, casts_shadow);
        if route == MeshRoute::Skip {
            return Ok(());
        }
        let Some(mesh) = self.pass.prepare_resolved_mesh(
            self.graphics,
            item,
            self.scene.lighting,
            entry,
            world,
            Some(&mut self.cache),
        )?
        else {
            return Ok(());
        };
        let role = if matches!(route, MeshRoute::Main { .. }) {
            self.output.occlusion.as_ref()
                .and_then(|frame| frame.role(item))
                .filter(|role| role.accepts(&mesh))
        } else {
            None
        };
        // Animated meshes use live bone bounds only for accepted mask draws.
        let bounds = (role.is_some() && !entry.is_empty && !locked).then(|| entry.bounds());
        self.route_mesh(role, mesh, route, bounds)
    }

    fn route_mesh(
        &mut self,
        role: Option<OcclusionRole>,
        mesh: Arc<MeshClass>,
        route: MeshRoute,
        bounds: Option<(Vec3, Vec3)>,
    ) -> Result<()> {
        if !mesh.permits_scene_draw() {
            return Ok(());
        }
        #[cfg(feature = "game_client")]
        let reflect = self.mirror_height.is_some();
        match route {
            MeshRoute::Skip => {}
            MeshRoute::Locked => self.output.locked.push(mesh),
            MeshRoute::Shadow => self.renderer.queue_shadow_caster(mesh),
            MeshRoute::Mirror { shadow } => {
                if shadow {
                    self.renderer.queue_shadow_caster(Arc::clone(&mesh));
                }
                #[cfg(feature = "game_client")]
                if reflect {
                    self.output.reflected.push(mesh);
                }
            }
            MeshRoute::Main { shadow } => {
                // Share only accepted instances, preserving pose and tint.
                let occluder = role.map(|role| (role, Arc::clone(&mesh)));
                #[cfg(feature = "game_client")]
                let reflected = reflect.then(|| Arc::clone(&mesh));
                self.renderer
                    .queue_mesh_with_shadow(mesh, shadow)
                    .map_err(|error| anyhow::anyhow!("queue: {error:?}"))?;
                #[cfg(feature = "game_client")]
                if let Some(mesh) = reflected {
                    self.output.reflected.push(mesh);
                }
                if let (Some(frame), Some((role, mesh))) = (&mut self.output.occlusion, occluder) {
                    frame.push(role, mesh, self.view_proj, bounds);
                }
                self.output.queued += 1;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_skin_and_dyed_trim_use_distinct_frame_and_persistent_models() {
        let mut item = RenderItem::new(
            ObjectID(1),
            "trim".into(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        );
        let mut field_key = String::new();
        let mut dye_key = String::new();
        item.field_skin = true;
        let field = own_colours(&item);
        mesh_cache_key(&mut field_key, &item);
        item.field_skin = false;
        item.dye = Some(Vec3::ONE);
        mesh_cache_key(&mut dye_key, &item);
        assert_ne!(field, own_colours(&item));
        assert_ne!(field_key, dye_key);
    }

    #[test]
    fn offscreen_casters_keep_shadows_without_leaking_into_color_pass() {
        use SceneVisibility::{Culled, MirrorOnly};
        assert_eq!(mesh_route(Culled, false, false, false), MeshRoute::Skip);
        assert_eq!(mesh_route(Culled, false, false, true), MeshRoute::Shadow);
        assert_eq!(
            mesh_route(MirrorOnly, false, false, true),
            MeshRoute::Mirror { shadow: true }
        );
        assert_eq!(
            mesh_route(MirrorOnly, false, true, true),
            MeshRoute::Mirror { shadow: false }
        );
        assert_eq!(mesh_route(Culled, false, true, true), MeshRoute::Skip);
    }

    #[test]
    fn locked_drawables_bypass_scene_and_never_draw_a_second_mirror_copy() {
        use SceneVisibility::Main;
        assert_eq!(mesh_route(Main, true, false, true), MeshRoute::Locked);
        assert_eq!(mesh_route(Main, true, true, true), MeshRoute::Skip);
        assert_eq!(
            mesh_route(Main, false, true, true),
            MeshRoute::Mirror { shadow: false }
        );
        assert_eq!(
            mesh_route(Main, false, false, true),
            MeshRoute::Main { shadow: true }
        );
    }
}
