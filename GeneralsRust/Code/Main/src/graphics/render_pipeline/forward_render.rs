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
use crate::graphics::fow_uniform_integration::frozen_fow_model_fields;
use crate::graphics::render_item::RenderItemBonePaletteSource;
use std::fmt::Write;
use ww3d_renderer_3d::rendering::mesh_system::FrozenFowVisibility;
use ww3d_renderer_3d::rendering::wgpu_main_renderer::FramePhase;

#[cfg(feature = "game_client")]
use super::particle_camera::ParticleCamera;
#[cfg(feature = "game_client")]
use game_client::effects::ParticleRenderer;
#[cfg(feature = "game_client")]
use game_client::system::smudge::get_smudge_manager;

mod frame_render;
mod lighting_and_effects;
mod mesh_prep;
mod palette;
#[cfg(test)]
mod tests;

use mesh_prep::{FrameMeshEntry, force_two_sided, local_bounds, mesh_cache_key, world_sphere};
use palette::{FramePaletteCache, sample_resolved_hierarchy_bind_pose_palette};
#[cfg(test)]
use palette::w3d_source_transform_to_render_basis;

impl RenderPipeline {
    /// Only the rendering projection is jittered. Picking and simulation
    /// continue to use the original view, including during replay.
    pub(crate) fn scene_projection(
        &mut self,
        effects: ww3d_renderer_3d::rendering::post_process::SceneEffects,
        projection: Mat4,
        view: Mat4,
    ) -> Mat4 {
        let pass = &mut self.forward_pass;
        let camera = projection * view;
        if effects != pass.scene_effects || pass.temporal_camera != Some(camera) {
            pass.temporal_sample = 0;
            pass.temporal_camera = Some(camera);
        }
        pass.scene_effects = effects;
        if effects.aa != ww3d_renderer_3d::rendering::post_process::EdgeFilter::Temporal {
            return projection;
        }
        let size = pass.renderer.engine.lock().surface_size();
        let (_, _, w, h) = self.tactical_viewport.attachment_rect(size);
        // Reprojection rejects history around thin silhouettes. Fade out the
        // subpixel offset on a parked camera so those edges can converge.
        let age = pass.temporal_sample;
        pass.temporal_sample = age.saturating_add(1);
        let weight = (1.0 - age as f32 / 8.).max(0.);
        if weight == 0. {
            return projection;
        }
        let sample = pass.temporal_phase;
        pass.temporal_phase = sample.wrapping_add(1);
        effects.jitter(sample, (w / weight, h / weight), projection)
    }

    /// W3DView::pickDrawable casts against visible geometry. Resolve the
    /// empty space around towers and rooflines using the last submitted
    /// rigid meshes, without loading assets or reading back GPU data.
    pub(crate) fn building_pick(
        &self,
        id: ObjectID,
        start: Vec3,
        end: Vec3,
        fallback: f32,
    ) -> Option<f32> {
        rigid_building_pick(
            &self.render_items,
            &self.forward_pass.mesh_cache,
            id,
            start,
            end,
            fallback,
        )
    }
}

pub(super) fn rigid_building_pick(
    items: &[RenderItem],
    cache: &HashMap<String, Arc<MeshModelClass>>,
    id: ObjectID,
    start: Vec3,
    end: Vec3,
    fallback: f32,
) -> Option<f32> {
    use ww3d_renderer_3d::rendering::mesh_system::MeshGeometryClass;
    use ww3d_renderer_3d::{LineSegment, render_object_system::RayCollisionTestClass};

    let mut tested = false;
    let mut nearest = None::<f32>;
    let mut key = String::new();
    for item in items {
        if item.owner != RenderItemOwner::Object(id) || item.presentation_opacity <= 0.0 {
            continue;
        }
        mesh_cache_key(&mut key, item);
        let Some(model) = cache.get(&key) else {
            continue;
        };
        if model.triangles.is_empty() || model.get_flag(MeshGeometryClass::SKIN) {
            continue;
        }
        let matrix = item.world_matrix * item.mesh_local_transform;
        if matrix.determinant().abs() < f32::EPSILON {
            continue;
        }
        let inverse = matrix.inverse();
        let segment = LineSegment::new(
            inverse.transform_point3(start),
            inverse.transform_point3(end),
        );
        let mut ray = RayCollisionTestClass::new(segment, 1);
        tested = true;
        if model.cast_ray(&mut ray) {
            let t = ray.result.fraction;
            nearest = Some(nearest.map_or(t, |old| old.min(t)));
        }
    }
    if tested { nearest } else { Some(fallback) }
}

impl ForwardPass {
    /// Retire work belonging to an attempt that never acquired its own frame.
    pub(super) fn discard_unsubmitted_frame_work(&mut self) {
        if self.renderer.has_active_frame() {
            return;
        }
        self.renderer.discard_queued_frame_callbacks();
        self.pending_occlusion = None;
        #[cfg(feature = "game_client")]
        self.pending_client_effects.clear();
        #[cfg(feature = "game_client")]
        self.pending_waypoint_overlay.clear();
    }

    pub(super) fn initialize(
        engine: ww3d_engine::SharedEngine,
        graphics_system: &GraphicsSystem,
    ) -> Result<Self> {
        // Initialize WW3D renderer - this may fail if engine is not initialized
        let clear_color = if std::env::var_os("GENERALS_DEBUG_WW3D_CLEAR_COLOR").is_some() {
            Vec4::new(0.0, 0.55, 0.0, 1.0)
        } else {
            Vec4::new(0.0, 0.0, 0.0, 1.0)
        };
        let renderer_config = WgpuMainRendererConfig {
            clear_color,
            ..WgpuMainRendererConfig::default()
        };
        let renderer = WgpuMainRenderer::from_engine(engine.clone(), renderer_config)
            .map_err(|e| anyhow::anyhow!("Failed to initialize WW3D renderer: {e:?}"))?;

        // Get engine device and queue - these are Arc clones of the global engine resources
        let device = engine.lock().device();
        let queue = engine.lock().queue();

        #[cfg(feature = "game_client")]
        let particle_renderer = match graphics_system.depth_format() {
            Some(depth_format) => match ParticleRenderer::new_with_depth_format(
                Arc::clone(&device),
                Arc::clone(&queue),
                graphics_system.color_format(),
                depth_format,
            ) {
                Ok(renderer) => Some(renderer),
                Err(error) => {
                    warn!("Main particle renderer initialization failed: {error}");
                    None
                }
            },
            None => {
                warn!("Main frame has no depth target; particle draw is unavailable");
                None
            }
        };

        let sprite_stack_config = crate::graphics::sprite_stack::SpriteStackConfig::from_env();
        let sprite_stack = sprite_stack_config.enabled.then(|| {
            crate::graphics::sprite_stack::SpriteStackRenderer::new(
                device.as_ref(),
                graphics_system.color_format(),
                graphics_system
                    .depth_format()
                    .unwrap_or(ww3d_gpu::SCENE_DEPTH_FORMAT),
                sprite_stack_config,
            )
        });

        info!("ForwardPass initialized successfully");

        Ok(Self {
            renderer,
            application_assets: None,
            mesh_cache: HashMap::new(),
            mesh_cache_key: String::new(),
            field_models: field_model::Library::discover(),
            begin_frame_ms: 0.,
            finish_frame_ms: 0.,
            rigid_bounds: HashMap::new(),
            texture_cache: HashMap::new(),
            shared_retail:
                crate::assets::ww3d_asset_manager::SharedRetailContent::for_current_application(),
            texture_dirs: Default::default(),
            pending_texture_stream: VecDeque::new(),
            queued_texture_stream: HashSet::new(),
            fallback_texture: None,
            camera: CameraClass::new(),
            device,
            queue,
            projected_shroud_uploader: crate::graphics::ProjectedShroudGpuUploader::default(),
            ghost_lighting_environment: None,
            object_scene_lights: Default::default(),
            tactical_viewport: Default::default(),
            scene_effects: Default::default(),
            temporal_sample: 0,
            temporal_camera: None,
            temporal_phase: 0,
            native_radar_frame: None,
            pending_occlusion: None,
            occlusion_color_bindings: Default::default(),
            laser_vertex_buffer: None,
            laser_vertex_capacity: 0,
            laser_vertices_uploaded: 0,
            laser_draw_gpu: None,
            #[cfg(feature = "game_client")]
            pending_waypoint_overlay: Vec::new(),
            #[cfg(feature = "game_client")]
            waypoint_ribbon_gpu: None,
            #[cfg(feature = "game_client")]
            particle_renderer,
            #[cfg(feature = "game_client")]
            pending_client_effects: Default::default(),
            sprite_stack,
        })
    }

    /// Enable or disable the experimental 2D sprite-stacking renderer at runtime.
    pub fn set_sprite_stack_enabled(&mut self, enabled: bool) {
        if enabled && self.sprite_stack.is_none() {
            let mut config = crate::graphics::sprite_stack::SpriteStackConfig::from_env();
            config.enabled = true;
            let color_format = self.renderer.engine.lock().color_format();
            self.sprite_stack = Some(crate::graphics::sprite_stack::SpriteStackRenderer::new(
                self.device.as_ref(),
                color_format,
                ww3d_gpu::SCENE_DEPTH_FORMAT,
                config,
            ));
        } else if !enabled {
            self.sprite_stack = None;
        }
    }

    pub fn is_sprite_stack_enabled(&self) -> bool {
        self.sprite_stack.is_some()
    }

    pub(super) fn sprite_stack_pick_hit(
        &self,
        id: crate::game_logic::ObjectId,
        start: glam::Vec3,
        delta: glam::Vec3,
    ) -> Option<Option<f32>> {
        self.sprite_stack.as_ref()?.pick_hit(id, start, delta)
    }

    pub(super) fn sprite_stack_overlaps_screen_rect(
        &self,
        id: crate::game_logic::ObjectId,
        inv_view_proj: glam::Mat4,
        lo: glam::Vec2,
        hi: glam::Vec2,
        viewport: glam::Vec2,
    ) -> Option<bool> {
        self.sprite_stack
            .as_ref()?
            .overlaps_screen_rect(id, inv_view_proj, lo, hi, viewport)
    }

    /// Check if the forward pass is ready to render
    /// Returns true if all required resources are available
    pub(super) fn is_ready(&self) -> bool {
        // Verify engine is still initialized by checking if we can get device/queue
        // The Arc references we hold should still be valid, but engine might have shut down
        true /* SharedEngine always exposes device/queue */
    }

    pub(super) fn enqueue_frame_work<F>(&mut self, phase: FramePhase, work: F)
    where
        F: FnOnce(&mut ww3d_engine::RenderFrame) -> RendererResult<()>
            + wgpu::WasmNotSend
            + 'static,
    {
        self.renderer.enqueue_frame_work(phase, work);
    }
}
