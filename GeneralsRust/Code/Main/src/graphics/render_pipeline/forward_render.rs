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

#[inline]
fn push_usize_ascii(dst: &mut String, mut value: usize) {
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    loop {
        digits[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
        if value == 0 {
            break;
        }
    }
    while len > 0 {
        len -= 1;
        dst.push(digits[len] as char);
    }
}

#[cfg(feature = "game_client")]
use super::particle_camera::ParticleCamera;
#[cfg(feature = "game_client")]
use game_client::effects::ParticleRenderer;
#[cfg(feature = "game_client")]
use game_client::system::smudge::get_smudge_manager;

// Fog snapshots outlive their original scene object. Test the geometry
// actually being submitted, including the frozen child pose. Never use the
// current (possibly destroyed or moved) building to place a remembered one.
fn local_bounds(model: &MeshModelClass) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in &model.vertices {
        let point = Vec3::new(v.x, v.y, v.z);
        min = min.min(point);
        max = max.max(point);
    }
    ((min + max) * 0.5, (max - min) * 0.5)
}

fn world_sphere(transform: Mat4, (center, half): (Vec3, Vec3)) -> (Vec3, f32) {
    let extent = transform.x_axis.truncate().abs() * half.x
        + transform.y_axis.truncate().abs() * half.y
        + transform.z_axis.truncate().abs() * half.z;
    (transform.transform_point3(center), extent.length())
}

struct FrameMeshEntry {
    model: Arc<MeshModelClass>,
    is_skinned: bool,
    is_empty: bool,
    has_skin_flag: bool,
    bounds: Option<(Vec3, Vec3)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FramePaletteKind {
    FrozenDraw,
    HierarchyBind,
    HmodelBind(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum FramePaletteClip<'a> {
    None,
    Local(usize),
    Companion(usize, &'a str),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FramePaletteKey<'a> {
    model: &'a str,
    kind: FramePaletteKind,
    clip: FramePaletteClip<'a>,
    frame_bits: u32,
}

struct ControlledPaletteEntry<'a> {
    key: FramePaletteKey<'a>,
    controls: Vec<(i32, [u32; 16])>,
    palette: Option<Vec<Mat4>>,
}

#[derive(Default)]
struct FramePaletteCache<'a> {
    plain: game_engine::common::fast_hash::FxHashMap<FramePaletteKey<'a>, Option<Vec<Mat4>>>,
    controlled: game_engine::common::fast_hash::FxHashMap<u64, Vec<ControlledPaletteEntry<'a>>>,
}

fn frame_palette_clip(
    binding: Option<&crate::assets::W3dAnimationBinding>,
) -> FramePaletteClip<'_> {
    use crate::assets::W3dAnimationBinding;
    match binding {
        None => FramePaletteClip::None,
        Some(W3dAnimationBinding::Local { index }) => FramePaletteClip::Local(*index),
        Some(W3dAnimationBinding::Companion {
            identity,
            animation,
        }) => FramePaletteClip::Companion(Arc::as_ptr(animation) as usize, identity.as_str()),
    }
}

fn controls_match_bits(raw: &[(i32, Mat4)], bits: &[(i32, [u32; 16])]) -> bool {
    raw.len() == bits.len()
        && raw
            .iter()
            .zip(bits.iter())
            .all(|((ri, rm), (bi, bm))| ri == bi && rm.to_cols_array().map(f32::to_bits) == *bm)
}

impl<'a> FramePaletteCache<'a> {
    fn resolve<'model, F>(&mut self, item: &'a RenderItem, resolve_model: F) -> Option<Vec<Mat4>>
    where
        F: FnMut(&str) -> Option<&'model crate::assets::W3DModel>,
    {
        let (key, use_controls) = match &item.bone_palette_source {
            RenderItemBonePaletteSource::HmodelBindPose {
                source_model_cache_key,
                hmodel_index,
            } => (
                FramePaletteKey {
                    model: source_model_cache_key.as_str(),
                    kind: FramePaletteKind::HmodelBind(*hmodel_index),
                    clip: FramePaletteClip::None,
                    frame_bits: 0,
                },
                false,
            ),
            RenderItemBonePaletteSource::FrozenDrawState => {
                if item.animation_binding.is_none() && item.capture_bone_controls.is_empty() {
                    return None;
                }
                (
                    FramePaletteKey {
                        model: item.model_name.as_str(),
                        kind: FramePaletteKind::FrozenDraw,
                        clip: frame_palette_clip(item.animation_binding.as_ref()),
                        frame_bits: item.animation_frame.to_bits(),
                    },
                    !item.capture_bone_controls.is_empty(),
                )
            }
            RenderItemBonePaletteSource::HierarchyBindPose => (
                FramePaletteKey {
                    model: item.model_name.as_str(),
                    kind: FramePaletteKind::HierarchyBind,
                    clip: frame_palette_clip(item.animation_binding.as_ref()),
                    frame_bits: item.animation_frame.to_bits(),
                },
                !item.capture_bone_controls.is_empty(),
            ),
        };
        if !use_controls {
            return match self.plain.entry(key) {
                std::collections::hash_map::Entry::Occupied(hit) => hit.get().clone(),
                std::collections::hash_map::Entry::Vacant(slot) => {
                    let computed = ForwardPass::sample_bone_palette_for_item_with_model_resolver(
                        item,
                        resolve_model,
                    );
                    let out = computed.clone();
                    slot.insert(computed);
                    out
                }
            };
        }
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut hasher = game_engine::common::fast_hash::FxBuildHasher::default().build_hasher();
        key.hash(&mut hasher);
        item.capture_bone_controls.len().hash(&mut hasher);
        for (idx, mat) in &item.capture_bone_controls {
            idx.hash(&mut hasher);
            for value in mat.to_cols_array() {
                value.to_bits().hash(&mut hasher);
            }
        }
        let bucket = hasher.finish();
        let entries = self.controlled.entry(bucket).or_default();
        if let Some(hit) = entries.iter().find(|entry| {
            entry.key == key && controls_match_bits(&item.capture_bone_controls, &entry.controls)
        }) {
            return hit.palette.clone();
        }
        let computed =
            ForwardPass::sample_bone_palette_for_item_with_model_resolver(item, resolve_model);
        let controls = item
            .capture_bone_controls
            .iter()
            .map(|(idx, mat)| (*idx, mat.to_cols_array().map(f32::to_bits)))
            .collect();
        entries.push(ControlledPaletteEntry {
            key,
            controls,
            palette: computed.clone(),
        });
        computed
    }
}

fn force_two_sided() -> bool {
    static FORCE_TWO_SIDED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORCE_TWO_SIDED.get_or_init(|| {
        let enabled = std::env::var_os("GENERALS_FORCE_TWO_SIDED").is_some();
        if enabled {
            warn!(
                "GENERALS_FORCE_TWO_SIDED enabled: forcing two-sided pipelines for mesh diagnostics"
            );
        }
        enabled
    })
}

fn mesh_cache_key(key: &mut String, item: &RenderItem) {
    key.clear();
    key.push_str(&item.model_name);
    key.push_str("::");
    push_usize_ascii(key, item.mesh_index);
    key.push_str("::");
    key.push_str(&item.material_key);
    if item.field_skin {
        key.push_str("::field");
        push_usize_ascii(key, field_model::livery(item.house_color) as usize);
    }
}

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

    /// Produce the GPU palette from the exact binding frozen on the render
    /// item. This compatibility helper can only resolve the item's own model;
    /// an HMODEL source key that differs from `item.model_name` fails closed.
    /// The live forward path uses
    /// [`Self::sample_bone_palette_for_item_with_model_resolver`] so a strict
    /// child mesh can retain a separately owned HMODEL palette source.
    pub(super) fn sample_bone_palette_for_item(
        w3d_model: &crate::assets::W3DModel,
        item: &RenderItem,
    ) -> Option<Vec<Mat4>> {
        match &item.bone_palette_source {
            RenderItemBonePaletteSource::FrozenDrawState => w3d_model
                .animation_palette_for_binding_and_capture_controls(
                    item.animation_binding.as_ref(),
                    item.animation_frame,
                    &item.capture_bone_controls,
                ),
            RenderItemBonePaletteSource::HierarchyBindPose => w3d_model
                .animation_palette_for_binding_and_capture_controls(
                    item.animation_binding.as_ref(),
                    item.animation_frame,
                    &item.capture_bone_controls,
                )
                .or_else(|| sample_resolved_hierarchy_bind_pose_palette(w3d_model)),
            RenderItemBonePaletteSource::HmodelBindPose {
                source_model_cache_key,
                hmodel_index,
            } => (source_model_cache_key == &item.model_name)
                .then(|| w3d_model.hmodel_bind_pose_palette(*hmodel_index))
                .flatten(),
        }
    }

    /// Resolve the exact model whose source owns this item's palette.
    ///
    /// This is deliberately keyed by the explicit `RenderItem` palette
    /// source, not by the draw mesh's model. An HMODEL SKIN_NODE can resolve a
    /// strict mesh token from another source file while its C++ `MeshClass`
    /// container remains the HMODEL's own named/default HTree.
    pub(super) fn sample_bone_palette_for_item_with_model_resolver<'model, F>(
        item: &RenderItem,
        mut resolve_model: F,
    ) -> Option<Vec<Mat4>>
    where
        F: FnMut(&str) -> Option<&'model crate::assets::W3DModel>,
    {
        match &item.bone_palette_source {
            RenderItemBonePaletteSource::FrozenDrawState => {
                let w3d_model = resolve_model(&item.model_name)?;
                w3d_model.animation_palette_for_binding_and_capture_controls(
                    item.animation_binding.as_ref(),
                    item.animation_frame,
                    &item.capture_bone_controls,
                )
            }
            RenderItemBonePaletteSource::HierarchyBindPose => {
                let w3d_model = resolve_model(&item.model_name)?;
                w3d_model
                    .animation_palette_for_binding_and_capture_controls(
                        item.animation_binding.as_ref(),
                        item.animation_frame,
                        &item.capture_bone_controls,
                    )
                    .or_else(|| sample_resolved_hierarchy_bind_pose_palette(w3d_model))
            }
            RenderItemBonePaletteSource::HmodelBindPose {
                source_model_cache_key,
                hmodel_index,
            } => resolve_model(source_model_cache_key)?.hmodel_bind_pose_palette(*hmodel_index),
        }
    }

    /// Validate the final renderer mesh against an HMODEL-owned palette.
    /// Collection already validates the immutable W3D source mesh; this last
    /// check also rejects a stale or incompatible prebuilt `MeshModelClass`
    /// instead of letting its fallback bone data render with a wrong palette.
    fn hmodel_skin_mesh_matches_palette(mesh_model: &MeshModelClass, palette: &[Mat4]) -> bool {
        !palette.is_empty()
            && mesh_model.is_skinned()
            && mesh_model.vertex_influences().is_some_and(|influences| {
                !influences.is_empty()
                    && influences
                        .iter()
                        .all(|influence| usize::from(influence.bone_idx) < palette.len())
            })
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

    /// Upload the packed line vertices and retain their draw count.
    pub(super) fn upload_laser_segments(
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
    pub(super) fn enqueue_laser_additive_draw(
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
    pub(super) fn prepare_client_particles(
        manager: &mut game_client::effects::particle_manager::ParticleSystemManager,
        view: Mat4,
        projection: Mat4,
        position: Vec3,
        time: f32,
        min_height: f32,
        sea_level: Option<f32>,
    ) -> Option<super::NativeParticleFrame> {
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
            .map(|rules| rules.use_heat_effects)
            .unwrap_or(true);
        let scene = manager.prepare_render_frame(&camera.uniforms, use_heat)?;
        Some(super::NativeParticleFrame { scene, mirror, use_heat, enhance_scene: false })
    }

    /// Queue GameClient particle and decal draws on Main's sole WGPU
    /// frame.  `GameClient::Display::draw` stays disconnected: it would create
    /// and present a second surface instead of sharing this post-scene target.
    #[cfg(feature = "game_client")]
    pub(super) fn enqueue_client_effect_draw(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        camera_position: Vec3,
        time: f32,
        min_terrain_height: f32,
        native_radius_items: Vec<game_client::effects::decals::DecalRenderItem>,
        prepared_particles: Option<super::NativeParticleFrame>,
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
    fn record_client_effect_draw(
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
                let (encoder, timestamps) = frame.timed_encoder("particles");
                renderer.render_soft_particles_clipped(encoder, &color, &depth, prepared, clip, timestamps);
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

    /// Check if the forward pass is ready to render
    /// Returns true if all required resources are available
    pub(super) fn is_ready(&self) -> bool {
        // Verify engine is still initialized by checking if we can get device/queue
        // The Arc references we hold should still be valid, but engine might have shut down
        true /* SharedEngine always exposes device/queue */
    }

    #[allow(unused_assignments)]
    pub(super) fn prewarm_textures_blocking<I, S>(
        &mut self,
        texture_names: I,
    ) -> Result<TexturePrewarmStats>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut stats = TexturePrewarmStats::default();
        let mut unique = HashSet::new();
        let mut requested: Vec<(String, String)> = Vec::new();

        for texture_name in texture_names {
            let texture_name = texture_name.as_ref().trim();
            if !Self::is_valid_texture_name(texture_name) {
                continue;
            }
            let cache_key = texture_name.to_ascii_lowercase();
            if !unique.insert(cache_key.clone()) {
                continue;
            }
            stats.requested += 1;
            if self.texture_cache.contains_key(&cache_key) {
                stats.cache_hits += 1;
                continue;
            }
            requested.push((texture_name.to_string(), cache_key));
        }

        // Prime all raw payloads while holding the asset manager lock once, matching C++ upfront loads.
        if let Some(asset_manager_arc) = self.application_assets.as_ref() {
            let mut asset_manager = asset_manager_arc
                .lock()
                .map_err(|_| anyhow::anyhow!("Asset manager mutex poisoned"))?;
            asset_manager.prime_textures_raw_blocking(requested.iter().map(|(name, _)| name));
        }

        for (texture_name, cache_key) in requested {
            if self.texture_cache.contains_key(&cache_key) {
                stats.cache_hits += 1;
                continue;
            }

            if self.is_known_missing_texture(&texture_name) {
                stats.missing += 1;
                if let Ok(fallback) = self.ensure_fallback_texture() {
                    self.texture_cache.insert(cache_key, fallback);
                }
                continue;
            }

            if let Ok(texture) = self.create_texture_from_cached_assets(&texture_name) {
                self.texture_cache.insert(cache_key, texture);
                stats.resolved += 1;
            } else {
                let _ = self.prime_texture_raw_blocking(&texture_name);
                if let Ok(texture) = self.create_texture_from_cached_assets(&texture_name) {
                    self.texture_cache.insert(cache_key, texture);
                    stats.resolved += 1;
                } else {
                    self.queue_texture_stream(&texture_name);
                }
            }
        }

        // Drain queued texture stream before first visible menu frame.
        for _ in 0..32 {
            if self.pending_texture_stream.is_empty() {
                break;
            }

            let pending_before = self.pending_texture_stream.len();
            let budget = pending_before.clamp(64, 2048);
            self.stream_pending_textures(budget);
            if self.pending_texture_stream.len() >= pending_before {
                break;
            }
        }
        stats.queued_remaining = self.pending_texture_stream.len();
        Ok(stats)
    }

    #[allow(unused_assignments)]
    pub(super) fn render(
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
        let waypoint_overlay = std::mem::take(&mut self.pending_waypoint_overlay);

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
        let begin = std::time::Instant::now();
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
                    let pose = if mesh.vertex_influences.is_some() {
                        Self::sample_bone_palette_for_item_with_model_resolver(item, |name| {
                            graphics_system.get_model(name).map(Arc::as_ref)
                        })
                    } else {
                        None
                    };
                    sprite_stack_handled[idx] = sprite_stack.queue_item(
                        &device, &queue, mesh, item, &mut decode_tex, pose.as_deref(),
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
                    native_terrain.is_some_and(|terrain| terrain.surface_detail_enabled()),
                );
                self.camera.set_reef_waterlines(
                    native_terrain.map_or([[0.; 4]; 8], |terrain| terrain.reef_waterlines()),
                );
                self.camera.set_night_lighting(
                    native_terrain.is_some_and(|terrain| terrain.night_surface_detail()),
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
                if has_sprite_stack_handled && sprite_stack_handled[idx] {
                    if !is_ghost
                        && item.presentation_opacity > 0.01
                        && (item.casts_volume_shadow
                            || occlusion.as_ref().is_some_and(|frame| frame.wants(item)))
                        && let Ok(Some(mesh)) =
                            self.prepare_mesh_instance(graphics_system, item, lighting)
                    {
                        if item.casts_volume_shadow {
                            renderer.queue_shadow_caster(Arc::clone(&mesh));
                        }
                        if let Some(frame) = &mut occlusion
                            && frame.accepts(item, &mesh)
                        {
                            frame.push(item.object_id, mesh);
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
                let (visibility, precomputed_world) = if locked
                    || entry.is_skinned
                    || entry.is_empty
                {
                    (SceneVisibility::Main, None)
                } else {
                    // Cache in model space alongside the immutable asset. Test the
                    // frozen child pose before allocating an instance or lighting it.
                    let bounds = if let Some(bounds) = entry.bounds {
                        bounds
                    } else {
                        mesh_cache_key(&mut self.mesh_cache_key, item);
                        let bounds = match self.rigid_bounds.get(self.mesh_cache_key.as_str()) {
                            Some(&bounds) => bounds,
                            None => {
                                let bounds = local_bounds(&entry.model);
                                self.rigid_bounds
                                    .insert(self.mesh_cache_key.clone(), bounds);
                                bounds
                            }
                        };
                        entry.bounds = Some(bounds);
                        bounds
                    };
                    let world_transform = item.world_matrix * item.mesh_local_transform;
                    let (center, radius) = world_sphere(world_transform, bounds);
                    (
                        scene_visibility(&planes, center, radius, camera_position, mirror_height),
                        Some(world_transform),
                    )
                };
                if visibility == SceneVisibility::Culled
                    && (!item.casts_volume_shadow || item.sea_mirror_only)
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
                            if item.casts_volume_shadow && !item.sea_mirror_only {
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
                            if item.casts_volume_shadow && !item.sea_mirror_only {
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
                            renderer.queue_mesh_with_shadow(mesh, item.casts_volume_shadow)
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
                            frame.push(item.object_id, mesh);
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
            occlusion.enqueue(&mut self.renderer, &mut self.occlusion_color_bindings);
        }

        #[cfg(feature = "game_client")]
        if !skip_scene && native_terrain.is_some() {
            let (min, max) = self.tactical_viewport.normalized_bounds();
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

        let finish = std::time::Instant::now();
        // Scene effects finish on this frame, before its UI overlay and submission.
        #[cfg(feature = "game_client")]
        {
            let viewport = self.tactical_viewport;
            let particle_renderer = &mut self.particle_renderer;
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

    pub(super) fn build_light_environment(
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
    fn dynamic_scene_lights(lighting: Option<&CachedLighting>) -> impl Iterator<Item = LightClass> {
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

    fn build_drawable_light_environment(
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
    pub(super) fn build_always_fogged_light_environment(
        lighting: Option<&CachedLighting>,
        r3d: &ww3d_renderer_3d::Renderer3dState,
    ) -> Option<LightEnvironmentClass> {
        Self::build_always_fogged_light_environment_with_fraction(lighting, r3d, None)
    }

    fn build_always_fogged_light_environment_with_fraction(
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

    pub(super) fn log_visibility_probe(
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

    pub(super) fn log_material_probe(render_items: &[RenderItem]) {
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

    pub(super) fn prepare_mesh_instance(
        &mut self,
        graphics_system: &GraphicsSystem,
        item: &RenderItem,
        lighting: Option<&CachedLighting>,
    ) -> Result<Option<Arc<MeshClass>>> {
        let Some(model) = self.ensure_mesh_model(graphics_system, item)? else {
            return Ok(None);
        };
        self.prepare_resolved_mesh(graphics_system, item, lighting, model)
    }

    fn prepare_resolved_mesh(
        &self,
        graphics_system: &GraphicsSystem,
        item: &RenderItem,
        lighting: Option<&CachedLighting>,
        mesh_model: Arc<MeshModelClass>,
    ) -> Result<Option<Arc<MeshClass>>> {
        use ww3d_renderer_3d::rendering::mesh_system::MeshGeometryClass;
        let has_skin_flag = mesh_model.get_flag(MeshGeometryClass::SKIN);
        self.prepare_resolved_mesh_inner(
            graphics_system,
            item,
            lighting,
            mesh_model,
            has_skin_flag,
            None,
            None,
            None,
            force_two_sided(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_resolved_mesh_inner<'a>(
        &self,
        graphics_system: &GraphicsSystem,
        item: &'a RenderItem,
        lighting: Option<&CachedLighting>,
        mesh_model: Arc<MeshModelClass>,
        has_skin_flag: bool,
        precomputed_world: Option<Mat4>,
        palette_cache: Option<&mut FramePaletteCache<'a>>,
        drawable_light_cache: Option<(
            &mut game_engine::common::fast_hash::FxHashMap<
                ([u32; 3], Option<[u32; 3]>),
                Arc<LightEnvironmentClass>,
            >,
            bool,
        )>,
        force_two_sided: bool,
    ) -> Result<Option<Arc<MeshClass>>> {
        let requires_exact_palette = matches!(
            &item.bone_palette_source,
            RenderItemBonePaletteSource::HmodelBindPose { .. }
                | RenderItemBonePaletteSource::HierarchyBindPose
        );
        // MeshClass::Render processes skin geometry only for SKIN meshes.
        // A rigid HLOD child already carries its animated pivot in mesh_local_transform.
        let palette = if requires_exact_palette || has_skin_flag {
            match palette_cache {
                Some(cache) => cache.resolve(item, |model_key| {
                    graphics_system
                        .get_model(model_key)
                        .map(|model| model.as_ref())
                }),
                None => Self::sample_bone_palette_for_item_with_model_resolver(item, |model_key| {
                    graphics_system
                        .get_model(model_key)
                        .map(|model| model.as_ref())
                }),
            }
        } else {
            None
        };
        if requires_exact_palette {
            let Some(palette) = palette.as_deref() else {
                // An explicit skin owner is not optional. Rendering it
                // without the exact source HTree would silently substitute a
                // parent, whole-file, or renderer identity-pad palette.
                return Ok(None);
            };
            if matches!(
                &item.bone_palette_source,
                RenderItemBonePaletteSource::HmodelBindPose { .. }
            ) && !Self::hmodel_skin_mesh_matches_palette(mesh_model.as_ref(), palette)
            {
                return Ok(None);
            }
        }

        let mut mesh = MeshClass::new();
        mesh.set_transform(
            precomputed_world.unwrap_or_else(|| item.world_matrix * item.mesh_local_transform),
        );
        mesh.shadow_length_scale = item.shadow_length_scale;
        mesh.model = Some(mesh_model);
        // FOW was captured on the RenderItem during collection. The draw path
        // must carry that snapshot, not consult GameLogic/FOW again.
        let is_ghost = item.render_pass == RenderPass::Ghost
            || item
                .ghost_render_state
                .as_ref()
                .is_some_and(|state| state.lighting_route == GhostLightingRoute::AlwaysFogged);
        if is_ghost {
            mesh.set_lighting_environment(self.ghost_lighting_environment.clone());
            mesh.set_projected_shroud_eligible(false);
        } else {
            let frozen_fow = frozen_fow_model_fields(item.fow_visibility);
            mesh.set_frozen_fow_visibility(FrozenFowVisibility::new(
                frozen_fow.visibility_alpha,
                frozen_fow.visibility_falloff,
                frozen_fow.is_explored,
            ));
            mesh.set_projected_shroud_eligible(item.pushes_projected_shroud_pass());
            mesh.alpha_override = item.fow_visibility.visibility_alpha;
            mesh.is_hidden = item.fow_visibility.visibility_alpha <= 0.01;
            if let Some(tint) = item.scene_light_tint {
                let center = mesh.transform.w_axis.truncate();
                let env = match drawable_light_cache {
                    Some((cache, has_dynamic_lights)) => {
                        let key = (
                            tint.0.map(f32::to_bits),
                            has_dynamic_lights.then(|| center.to_array().map(f32::to_bits)),
                        );
                        match cache.entry(key) {
                            std::collections::hash_map::Entry::Occupied(hit) => {
                                Some(Arc::clone(hit.get()))
                            }
                            std::collections::hash_map::Entry::Vacant(slot) => {
                                let built =
                                    self.build_drawable_light_environment(tint, center, lighting);
                                if let Some(env) = &built {
                                    slot.insert(Arc::clone(env));
                                }
                                built
                            }
                        }
                    }
                    None => self.build_drawable_light_environment(tint, center, lighting),
                };
                mesh.set_lighting_environment(env);
            }
        }
        mesh.construction_front = if is_ghost { None } else { item.construction_front };
        mesh.set_presentation_opacity(item.presentation_opacity);
        // C++ `dx8renderer.cpp:1854-1886` Material_Override: HLOD ghosts force
        // LinearOffset to customUVOffset(0,0) for this draw only. The shared
        // Arc<W3DModel> mapper config is left untouched for live items.
        let uv_override = if is_ghost
            && item
                .ghost_render_state
                .as_ref()
                .is_some_and(|state| state.uv_animations_disabled)
        {
            Some([0.0, 0.0])
        } else {
            item.uv_offset_override.map(|offset| [offset.x, offset.y])
        };
        mesh.set_uv_offset_override(uv_override);
        if force_two_sided {
            mesh.is_decal_instance = true;
        }

        if let Some(matrices) = palette {
            mesh.set_bone_palette(matrices);
        }

        Ok(Some(Arc::new(mesh)))
    }

    pub(super) fn enqueue_frame_work<F>(&mut self, phase: FramePhase, work: F)
    where
        F: FnOnce(&mut ww3d_engine::RenderFrame) -> RendererResult<()>
            + wgpu::WasmNotSend
            + 'static,
    {
        self.renderer.enqueue_frame_work(phase, work);
    }

    pub(super) fn ensure_mesh_model(
        &mut self,
        graphics_system: &GraphicsSystem,
        item: &RenderItem,
    ) -> Result<Option<Arc<MeshModelClass>>> {
        mesh_cache_key(&mut self.mesh_cache_key, item);
        if let Some(model) = self.mesh_cache.get(self.mesh_cache_key.as_str()) {
            return Ok(Some(Arc::clone(model)));
        }

        let w3d_model = match graphics_system.get_model(&item.model_name) {
            Some(model) => Arc::clone(model),
            None => {
                warn!("No cached W3D model for '{}'", item.model_name);
                return Ok(None);
            }
        };

        let mesh = match w3d_model.meshes.get(item.mesh_index) {
            Some(mesh) => mesh,
            None => {
                warn!(
                    "Model '{}' missing mesh index {}",
                    item.model_name, item.mesh_index
                );
                return Ok(None);
            }
        };

        let cache_key = self.mesh_cache_key.clone();
        if item.field_skin && let Some(Replacement { mesh: skin, palette }) =
            self.field_models.replacement(mesh, item.house_color, w3d_model.hierarchy_for_sampled_hlod_or_legacy())
        {
            let Some(pixels) = palette else {
                let model = Arc::new(self.build_mesh_model(&cache_key, &skin, &item.material)?);
                self.mesh_cache.insert(cache_key, model.clone());
                return Ok(Some(model));
            };
            let label = format!("field-{:08x}.rgba", crc32fast::hash(&pixels));
            let mut texture = TextureClass::with_format(
                &label, (pixels.len() / 4) as u32, 1, TextureFormat::Rgba8Unorm,
            );
            if texture.replace_pixels(pixels).is_ok() {
                self.texture_cache.insert(label.to_ascii_lowercase(), Arc::new(texture));
                let mut mat = item.material.clone();
                // Only the band is dyed. The source ZHC approximation tints every texel.
                mat.diffuse_color = Vec3::ONE;
                mat.specular_color = Vec3::splat(0.08);
                mat.emissive_color = Vec3::splat(0.07);
                mat.texture_name = Some(label.clone());
                mat.stage0_mapping.texture_name = Some(label.into());
                if let Ok(model) = self.build_mesh_model(&cache_key, &skin, &mat) {
                    let model = Arc::new(model);
                    self.mesh_cache.insert(cache_key, Arc::clone(&model));
                    log::info!("Loaded field skin for {}", mesh.name);
                    return Ok(Some(model));
                }
            }
        }
        if let Some(mesh_model) = w3d_model.ww3d_mesh_models.get(&mesh.name) {
            let mesh_model = Arc::clone(mesh_model);
            self.mesh_cache.insert(cache_key, mesh_model.clone());
            return Ok(Some(mesh_model));
        }

        let mesh_model = Arc::new(self.build_mesh_model(&cache_key, mesh, &item.material)?);
        self.mesh_cache.insert(cache_key, mesh_model.clone());
        Ok(Some(mesh_model))
    }
}

/// C++ `HTreeClass::Base_Update` for the HLOD-named HTree, converted to the
/// same render basis `W3DModel` uses for rigid children and HAnim palettes.
///
/// `animation_palette_for_binding_and_capture_controls` deliberately returns
/// `None` for a bind-pose Draw state so rigid items do not upload clip zero.
/// SKIN items stamp [`RenderItemBonePaletteSource::HierarchyBindPose`] and
/// fall through here instead of the renderer's identity 64-mat pad.
fn sample_resolved_hierarchy_bind_pose_palette(
    w3d_model: &crate::assets::W3DModel,
) -> Option<Vec<Mat4>> {
    if w3d_model.hlod_parse_failed {
        return None;
    }
    let hierarchy = match w3d_model.hlods.len() {
        0 => w3d_model.hierarchy.as_ref()?,
        1 => {
            let hlod = w3d_model.hlods.first()?;
            if hlod.has_invalid_trailing_records || hlod.hierarchy_name.is_empty() {
                return None;
            }
            w3d_model
                .hierarchies
                .iter()
                .find(|hierarchy| {
                    hierarchy
                        .name
                        .eq_ignore_ascii_case(hlod.hierarchy_name.as_str())
                })
                .or_else(|| {
                    w3d_model.hierarchy.as_ref().filter(|hierarchy| {
                        hierarchy
                            .name
                            .eq_ignore_ascii_case(hlod.hierarchy_name.as_str())
                    })
                })?
        }
        _ => {
            let first_name = w3d_model.hlods.first()?.hierarchy_name.as_str();
            if first_name.is_empty()
                || w3d_model.hlods.iter().any(|hlod| {
                    hlod.has_invalid_trailing_records
                        || !hlod.hierarchy_name.eq_ignore_ascii_case(first_name)
                })
            {
                return None;
            }
            w3d_model
                .hierarchies
                .iter()
                .find(|hierarchy| hierarchy.name.eq_ignore_ascii_case(first_name))
                .or_else(|| {
                    w3d_model
                        .hierarchy
                        .as_ref()
                        .filter(|hierarchy| hierarchy.name.eq_ignore_ascii_case(first_name))
                })?
        }
    };
    if hierarchy.pivots.is_empty() || hierarchy.pivots[0].parent_idx != u32::MAX {
        return None;
    }

    let mut globals = Vec::with_capacity(hierarchy.pivots.len());
    globals.push(Mat4::IDENTITY);
    for (pivot_index, pivot) in hierarchy.pivots.iter().enumerate().skip(1) {
        let parent_index = usize::try_from(pivot.parent_idx).ok()?;
        if parent_index >= pivot_index {
            return None;
        }
        let global = globals[parent_index] * pivot_local_transform(pivot);
        globals.push(global);
    }
    for global in &mut globals {
        *global = w3d_source_transform_to_render_basis(*global);
    }
    Some(globals)
}

fn pivot_local_transform(pivot: &crate::assets::W3dPivot) -> Mat4 {
    let x = pivot.rotation[0];
    let y = pivot.rotation[1];
    let z = pivot.rotation[2];
    let w = pivot.rotation[3];
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    Mat4::from_cols_array(&[
        1.0 - 2.0 * (yy + zz),
        2.0 * (xy + wz),
        2.0 * (xz - wy),
        0.0,
        2.0 * (xy - wz),
        1.0 - 2.0 * (xx + zz),
        2.0 * (yz + wx),
        0.0,
        2.0 * (xz + wy),
        2.0 * (yz - wx),
        1.0 - 2.0 * (xx + yy),
        0.0,
        pivot.translation[0],
        pivot.translation[1],
        pivot.translation[2],
        1.0,
    ])
}

fn w3d_source_transform_to_render_basis(transform: Mat4) -> Mat4 {
    // Conjugating by the Y/Z swap permutation matrix swaps rows 1/2 and cols 1/2.
    let c = transform.to_cols_array();
    Mat4::from_cols_array(&[
        c[0], c[2], c[1], c[3], c[8], c[10], c[9], c[11], c[4], c[6], c[5], c[7], c[12], c[14],
        c[13], c[15],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn w3d_source_transform_to_render_basis_matches_axis_conjugation() {
        let axis = Mat4::from_cols_array(&[
            1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ]);
        let transform = Mat4::from_cols_array(&[
            1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0,
        ]);
        assert_eq!(
            w3d_source_transform_to_render_basis(transform),
            axis * transform * axis
        );
    }

    #[test]
    fn sample_resolved_hierarchy_bind_pose_palette_matches_nested_pivots() {
        let mut model = W3DModel::new("Nested".to_string());
        let mut root = pivot("ROOT", u32::MAX, 0.0);
        root.translation = [99.0, 0.0, 0.0];
        let mut parent = pivot("PARENT", 0, 2.0);
        parent.rotation = [
            0.0,
            0.0,
            std::f32::consts::FRAC_1_SQRT_2,
            std::f32::consts::FRAC_1_SQRT_2,
        ];
        let child = pivot("CHILD", 1, 3.0);
        model.hierarchy = Some(W3dHierarchy {
            name: "NESTED".to_string(),
            pivots: vec![root, parent, child],
            pivot_fixups: Vec::new(),
        });

        let palette = sample_resolved_hierarchy_bind_pose_palette(&model)
            .expect("valid hierarchy produces bind-pose palette");
        assert_eq!(palette.len(), 3);
        assert_eq!(palette[0], Mat4::IDENTITY);
        assert!((palette[1].w_axis.x - 2.0).abs() < 1e-5);
        assert!((palette[2].w_axis.x - 2.0).abs() < 1e-5);
        assert!((palette[2].w_axis.z - 3.0).abs() < 1e-5);
        assert!(palette[2].w_axis.y.abs() < 1e-5);
    }

    #[test]
    fn frame_palette_cache_distinguishes_companion_identity_and_controls() {
        let anim = Arc::new(crate::assets::models::test_animation::raw_animation(
            "IDLE",
            "TREE",
            2,
            30,
            Vec::new(),
            Vec::new(),
        ));
        let mut model = W3DModel::new("CACHE_MODEL".to_string());
        let hierarchy = W3dHierarchy {
            name: "TREE".to_string(),
            pivots: vec![pivot("ROOT", u32::MAX, 0.0), pivot("TURRET", 0, 4.0)],
            pivot_fixups: Vec::new(),
        };
        model.hierarchies.push(hierarchy.clone());
        model.hierarchy = Some(hierarchy.clone());
        model.hlods.push(crate::assets::W3dHlod {
            version: 0x0001_0000,
            name: "CACHE_MODEL".to_string(),
            hierarchy_name: hierarchy.name,
            lods: vec![crate::assets::W3dHlodLod {
                max_screen_size: f32::MAX,
                subobjects: Vec::new(),
            }],
            aggregates: None,
            proxies: None,
            has_unrendered_aggregates: false,
            has_invalid_trailing_records: false,
        });

        let models = HashMap::from([("CACHE_MODEL".to_string(), model)]);
        let lookups = std::cell::Cell::new(0usize);
        let mut resolve = |key: &str| {
            lookups.set(lookups.get() + 1);
            models.get(key)
        };
        let material = W3DMaterial::default();
        let make_item = |binding, controls| {
            let mut item = RenderItem::new(
                ObjectId(1),
                "CACHE_MODEL".to_string(),
                0,
                Vec3::ZERO,
                Mat4::IDENTITY,
                &material,
                RenderPass::ForwardOpaque,
            );
            item.animation_binding = binding;
            item.capture_bone_controls = controls;
            item
        };

        let matching = make_item(
            Some(crate::assets::W3dAnimationBinding::companion(
                "TREE.IDLE",
                Arc::clone(&anim),
            )),
            Vec::new(),
        );
        let wrong_identity = make_item(
            Some(crate::assets::W3dAnimationBinding::companion(
                "TREE.OTHER",
                Arc::clone(&anim),
            )),
            Vec::new(),
        );
        let controlled_a = make_item(None, vec![(1, Mat4::from_translation(Vec3::X))]);
        let controlled_b = make_item(None, vec![(1, Mat4::from_translation(Vec3::Y))]);
        let empty = make_item(None, Vec::new());

        let mut cache = FramePaletteCache::default();
        assert!(cache.resolve(&empty, &mut resolve).is_none());
        assert_eq!(lookups.get(), 0);
        let first = cache
            .resolve(&matching, &mut resolve)
            .expect("matching companion");
        let after_first = lookups.get();
        let second = cache
            .resolve(&matching, &mut resolve)
            .expect("cached companion");
        assert_eq!(lookups.get(), after_first);
        assert_eq!(first, second);
        assert!(cache.resolve(&wrong_identity, &mut resolve).is_none());
        let ctrl_a = cache
            .resolve(&controlled_a, &mut resolve)
            .expect("controlled A");
        let ctrl_b = cache
            .resolve(&controlled_b, &mut resolve)
            .expect("controlled B");
        let after_ctrl = lookups.get();
        assert_ne!(ctrl_a[1], ctrl_b[1]);
        assert_eq!(
            ctrl_a,
            cache
                .resolve(&controlled_a, &mut resolve)
                .expect("cached controlled A")
        );
        assert_eq!(lookups.get(), after_ctrl);
    }

    #[test]
    fn rigid_bounds_keep_every_transformed_corner_including_mirrored_children() {
        let local = Vec3::new(22., 3., -5.);
        let half = Vec3::new(3., 7., 2.);
        let transform = Mat4::from_translation(Vec3::new(700., 30., -800.))
            * Mat4::from_scale(Vec3::new(-1., 2., 0.5))
            * Mat4::from_rotation_z(0.9);
        let (center, radius) = world_sphere(transform, (local, half));
        assert_eq!(center, transform.transform_point3(local));
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                for z in [-1., 1.] {
                    let corner = local + half * Vec3::new(x, y, z);
                    assert!(center.distance(transform.transform_point3(corner)) <= radius + 0.001);
                }
            }
        }
    }

    use crate::assets::{W3DMaterial, W3DModel, W3dHierarchy, W3dHmodel, W3dPivot};
    use crate::game_logic::ObjectId;
    use crate::graphics::render_item::{RenderItem, RenderItemBonePaletteSource};
    use std::collections::HashMap;

    fn pivot(name: &str, parent_idx: u32, translation_x: f32) -> W3dPivot {
        W3dPivot {
            name: name.to_string(),
            parent_idx,
            translation: [translation_x, 0.0, 0.0],
            euler_angles: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        }
    }

    fn hmodel_palette_source(model_name: &str, tree_name: &str, child_x: f32) -> W3DModel {
        let mut model = W3DModel::new(model_name.to_string());
        let hierarchy = W3dHierarchy {
            name: tree_name.to_string(),
            pivots: vec![pivot("ROOT", u32::MAX, 0.0), pivot("CHILD", 0, child_x)],
            pivot_fixups: Vec::new(),
        };
        model.hierarchies.push(hierarchy.clone());
        model.hierarchy = Some(hierarchy.clone());
        model.hmodels.push(W3dHmodel {
            version: 0x0004_0002,
            name: format!("{model_name}_HMODEL"),
            hierarchy_name: hierarchy.name,
            nodes: Vec::new(),
            source_snap_points: Vec::new(),
            has_invalid_records: false,
        });
        model
    }

    #[test]
    fn hmodel_skin_palette_resolves_only_explicit_source_and_fails_closed() {
        let hmodel_source = hmodel_palette_source("HMODEL_SOURCE", "HMODEL_TREE", 2.0);
        // This is the child mesh model and deliberately carries a different
        // hierarchy value. The palette source enum must prevent it from ever
        // being sampled for the HMODEL skin.
        let mesh_source = hmodel_palette_source("MESH_SOURCE", "WRONG_TREE", 99.0);
        let material = W3DMaterial::default();
        let mut item = RenderItem::new(
            ObjectId(41),
            "__strict_w3d_render_object_source__::skin_mesh".to_string(),
            0,
            Vec3::ZERO,
            Mat4::IDENTITY,
            &material,
            RenderPass::ForwardOpaque,
        );
        item.bone_palette_source = RenderItemBonePaletteSource::HmodelBindPose {
            source_model_cache_key: "__strict_w3d_render_object_source__::skin_hmodel".to_string(),
            hmodel_index: 0,
        };

        assert!(
            ForwardPass::sample_bone_palette_for_item(&mesh_source, &item).is_none(),
            "the single-model helper must not substitute the child mesh or parent model"
        );

        let models = HashMap::from([
            (
                "__strict_w3d_render_object_source__::skin_hmodel".to_string(),
                hmodel_source,
            ),
            (
                "__strict_w3d_render_object_source__::skin_mesh".to_string(),
                mesh_source,
            ),
        ]);
        let palette = ForwardPass::sample_bone_palette_for_item_with_model_resolver(&item, |key| {
            models.get(key)
        })
        .expect("the exact HMODEL source owns a bind-pose palette");
        assert_eq!(palette[0], Mat4::IDENTITY);
        assert_eq!(palette[1].w_axis.x, 2.0);
        assert_ne!(palette[1].w_axis.x, 99.0);

        item.bone_palette_source = RenderItemBonePaletteSource::HmodelBindPose {
            source_model_cache_key: "__strict_w3d_render_object_source__::missing".to_string(),
            hmodel_index: 0,
        };
        assert!(
            ForwardPass::sample_bone_palette_for_item_with_model_resolver(&item, |key| {
                models.get(key)
            })
            .is_none(),
            "a missing explicit palette source must not fall through to the mesh model"
        );

        item.bone_palette_source = RenderItemBonePaletteSource::HmodelBindPose {
            source_model_cache_key: "__strict_w3d_render_object_source__::skin_hmodel".to_string(),
            hmodel_index: 1,
        };
        assert!(
            ForwardPass::sample_bone_palette_for_item_with_model_resolver(&item, |key| {
                models.get(key)
            })
            .is_none(),
            "an out-of-range HMODEL definition must fail closed"
        );
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn mesh_zoom_lighting_preserves_scene_pulse_brightness_and_falloff() {
        let mut scene = game_client::fx_list::DisplayLightScene::default();
        assert!(scene.create_pulse(game_client::fx_list::DisplayLightPulse {
            pos: [1., 2., 3.],
            color: [0.5, 0.25, 0.125],
            inner_radius: 10.,
            outer_radius: 30.,
            increase_frames: 0,
            decay_frames: 3,
        }));
        let lighting = CachedLighting {
            dynamic_lights: scene.lights().to_vec(),
            ..Default::default()
        };
        let light = ForwardPass::dynamic_scene_lights(Some(&lighting))
            .next()
            .unwrap();
        assert_eq!(light.position, Vec3::new(1., 3., 2.));
        assert_eq!(light.color * light.intensity, Vec3::new(0.5, 0.25, 0.125));
        assert_eq!(light.far_atten_start, 10.);
        assert_eq!(light.attenuation.linear, 0.01);
        assert_eq!(light.attenuation.quadratic, 0.005);
    }

    #[test]
    fn ghost_light_environment_scales_frozen_ambient_and_directional_light() {
        let lighting = CachedLighting {
            #[cfg(feature = "game_client")]
            dynamic_lights: Vec::new(),
            sun_direction: Some([0.0, -1.0, 0.0]),
            sun_color: Some([0.8, 0.6, 0.4]),
            ambient_color: Some([0.4, 0.3, 0.2]),
            fog_color: None,
            fog_range: None,
            fogged_light_fraction: Some(0.25),
        };

        let ordinary = ForwardPass::build_light_environment(
            Some(&lighting),
            &ww3d_renderer_3d::Renderer3dState::new(),
        )
        .expect("frozen lighting metadata builds an ordinary environment");
        let fogged = ForwardPass::build_always_fogged_light_environment(
            Some(&lighting),
            &ww3d_renderer_3d::Renderer3dState::new(),
        )
        .expect("the same frozen metadata builds the dedicated ghost environment");

        assert_eq!(fogged.ambient, ordinary.ambient * 0.25);
        let ordinary_color = ordinary.lights[0].color;
        let fogged_color = fogged.lights[0].color;
        assert_eq!(fogged_color, ordinary_color * 0.25);
    }
}
