// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

impl Default for TerrainVisualImpl {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemInterface for TerrainVisualImpl {
    fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Initializing TerrainVisual subsystem");

        self.ensure_default_textures();

        // Initialize subsystems
        self.sources.texture_system.init()?;
        self.water.water_system.init()?;
        self.roads.road_system.init()?;
        self.sources.chunk_manager.init()?;
        self.set_terrain_tracks_detail();

        Ok(())
    }

    fn reset(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        log::info!("Resetting TerrainVisual subsystem");

        self.clock.time = 0.;
        self.clock.display_tick = None;
        self.clock.animation_clock = None;
        self.water.last_water_frame = None;
        self.sources.filename.clear();
        self.skybox.skybox_enabled = false;
        self.skybox.missing_skybox_textures.clear();
        self.skybox.skybox_view_faces = (0, 0);
        self.clear_surface_inputs();
        self.sources.loaded_terrain_sources.clear();
        self.sources.height_map = None;
        self.rebuild_extra_blend_gpu_state();
        self.sources.source_tile_classes.clear();
        self.sources.source_surfaces.clear();
        self.roads.impact_road_segments.clear();
        self.roads.road_impact_surfaces = RoadImpactSurfaces::default();
        self.sources.source_class_texture_revision = None;
        self.ground.stable_texture_ids_cache = None;
        self.sources.ranked_source_tile_classes = None;

        self.reset_draw_area_state();
        self.objects.seismic_simulations.clear();

        // Reset subsystems
        self.sources.texture_system.reset()?;
        self.water.water_system.reset()?;
        self.roads.road_system.reset()?;
        self.sources.chunk_manager.reset()?;
        self.tracks.terrain_tracks.reset();
        self.chunk_meshes.clear();
        self.sources.texture_rules.clear();
        self.ground.ground_resources = None;
        if let Some(quilt) = &mut self.ground.quilt {
            quilt.bind_group = None;
        }
        self.ground.quilt_stale = true;
        self.gpu.terrain_sampler = None;
        self.gpu.terrain_sampler_mode = None;
        self.water.water_plane = None;
        self.water_fx.water_track_meshes.clear();
        self.water_fx.water_track_index_buffer = None;
        self.water_fx.last_water_tracks_flush = crate::terrain::WaterTracksFlush::default();
        self.water_fx.water_tracks = crate::terrain::WaterTracksRenderSystem::new(
            crate::terrain::DEFAULT_WATER_TRACK_MODULES,
        );
        self.water_gpu.water_named_bind_groups.clear();
        self.roads.road_named_bind_groups.clear();
        self.water_gpu.water_texture = None;
        self.water_gpu.water_texture_bind_group = None;
        self.water_gpu.water_texture_search_exhausted = false;
        self.water_gpu.river_gpu.river_tex = None;
        self.water_gpu.river_gpu.bind_group = None;
        self.water_gpu.river_gpu.trapezoid_bind_group = None;
        self.water_gpu.river_gpu.detail_views = None;
        self.overlays.shroud_gpu.bind_group = None;
        self.overlays.shroud_gpu.dest_texture = None;
        self.overlays.shroud_gpu.dest_view = None;
        self.overlays.shroud_gpu.fade_texture = None;
        self.overlays.shroud_gpu.fade_view = None;
        self.overlays.shroud_gpu.field = Default::default();

        self.objects.terrain_props.clear();
        self.placement.construction_removals.clear();
        self.roads.road_meshes.clear();
        self.roads.pending_road_textures.clear();
        self.overlays.projected_shadow_gpu = None;
        self.vegetation.tree_decal_texture_requested = false;
        self.bridges.bridge_meshes.clear();
        self.bridges.bridge_decks = bridge_model::BridgeDecks::default();
        self.scorch.meshes.clear();
        // C++ BaseHeightMap.cpp:618 reset → clearAllScorches.
        self.scorch.scorches.clear();
        self.overlays.overlay_gpu_meshes_dirty = true;

        self.overlays.overlay = OverlayGpuState::default();
        self.water.shoreline_meshes.clear();
        self.water.water_grid_mesh = None;
        self.water.polygon_water_meshes.clear();
        self.placement.bib_meshes.clear();
        self.tracks.tank_track_draws = TankTrackDraws::default();
        self.snow.mesh = SnowMesh::default();
        self.tracks.smudge_mesh = None;
        self.viewport.flat_lod_meshes.clear();
        self.vegetation.tree_meshes.clear();
        self.vegetation.last_tree_gpu_vertices.clear();
        self.vegetation.tree_atlas_texture = None;
        self.vegetation.tree_atlas_bind_group = None;
        self.vegetation.tree_buffer.clear_all_trees();
        self.skybox.skybox_background_view = None;
        self.skybox.skybox_background_bind_group = None;
        self.skybox.skybox_face_bind_groups = [None, None, None, None, None];
        self.restore_initial_skybox_textures()?;
        self.ensure_default_textures();

        self.metrics.stats = TerrainStats::default();

        Ok(())
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.update_with_motion(None, false, None, None)
    }
}

impl TerrainTrackHeightProvider for TerrainVisualImpl {
    fn ground_height_and_normal(&self, x: f32, y: f32) -> (f32, Vec3) {
        if let Some(heightmap) = self.sources.height_map.as_ref() {
            (heightmap.get_height_at(x, y), heightmap.get_normal_at(x, y))
        } else {
            (0.0, Vec3::Z)
        }
    }
}

impl TerrainVisualImpl {
    /// Native Main submits Y-up matrices explicitly, including steep FX pitch.
    pub fn render_native_y_up(
        &mut self,
        view: &Mat4,
        projection: &Mat4,
        min_height: f32,
        snow: &crate::snow::SnowRenderState,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) -> Result<(), TerrainError> {
        self.set_skybox_view(view);
        let camera = || snow_camera::SnowCamera::native_y_up(*view, *projection, min_height);
        self.render_with_snow_camera(view, projection, camera, Some(snow), None, false, client_random)
    }

    /// Actual Main frame supplies its receiving script and physics observations.
    pub fn render_native_y_up_with_motion(
        &mut self,
        view: &Mat4,
        projection: &Mat4,
        min_height: f32,
        snow: &crate::snow::SnowRenderState,
        motion: TerrainVisualMotion,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) -> Result<(), TerrainError> {
        self.set_skybox_view(view);
        let camera = || snow_camera::SnowCamera::native_y_up(*view, *projection, min_height);
        self.render_with_snow_camera(view, projection, camera, Some(snow), Some(motion), false, client_random)
    }

    /// The native render driver has completed each original tree callback.
    /// Consume the same render algorithms without advancing tree CPU again.
    pub fn render_native_y_up_after_tree_cpu(
        &mut self,
        view: &Mat4,
        projection: &Mat4,
        min_height: f32,
        snow: &crate::snow::SnowRenderState,
        motion: TerrainVisualMotion,
        receipt: Option<&crate::terrain::TreeCpuDrawReceipt>,
    ) -> Result<(), TerrainError> {
        self.validate_owned_tree_draw(receipt)
            .map_err(|error| TerrainError::InvalidData(error.into()))?;
        self.set_skybox_view(view);
        let camera = || snow_camera::SnowCamera::native_y_up(*view, *projection, min_height);
        self.render_with_snow_camera(view, projection, camera, Some(snow), Some(motion), true, None)
    }

    pub fn update_native_after_tree_cpu_with_water_tracks(
        &mut self,
        motion: TerrainVisualMotion,
        receipt: Option<&crate::terrain::TreeCpuDrawReceipt>,
        flush_water_tracks: Option<&mut dyn FnMut(&mut Self) -> TerrainResult<()>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.validate_owned_tree_draw(receipt)
            .map_err(|error| Box::<dyn std::error::Error>::from(error))?;
        self.update_with_motion(Some(motion), true, None, flush_water_tracks)
    }
    fn validate_owned_tree_draw(
        &self,
        receipt: Option<&crate::terrain::TreeCpuDrawReceipt>,
    ) -> Result<(), &'static str> {
        if !self.enabled {
            return Ok(());
        }
        self.vegetation.tree_buffer.validate_cpu_draw_receipt(
            receipt.ok_or("enabled native tree draw requires its completion receipt")?,
        )
    }
    /// Observes the effective native Y-up camera before its terrain draw.
    pub fn observe_native_tree_view(&mut self, view: &Mat4, projection: &Mat4) {
        self.vegetation.tree_buffer.observe_native_view(*view, *projection);
    }

    pub fn uses_explored_relief(&self) -> bool {
        self.overlays.overlay.chart_unexplored_ground
            && self.overlays.overlay.shroud_tint.unwrap_or([255; 3]) == [255; 3]
    }

    pub fn begin_owned_tree_cpu_draw(
        &mut self,
        motion: TerrainVisualMotion,
        rng: &mut impl crate::terrain::TreeRandom,
    ) -> Option<crate::terrain::TreeCpuDrawCursor> {
        if !self.enabled {
            return None;
        }
        self.rebind_skybox_background_for_camera();
        // Original drawTrees updates breeze before any toppling/bounce callback.
        if !motion.paused && self.vegetation.tree_buffer.cur_sway_version() != motion.breeze.breeze_version {
            self.vegetation.tree_buffer.update_sway(motion.breeze, rng);
            self.overlays.overlay.last_sway_version = motion.breeze.breeze_version;
        }
        self.advance_tree_sway_uniform_for_draw(motion);
        self.vegetation.tree_buffer.cull_pending_native_view();
        Some(self.vegetation.tree_buffer.begin_timed_cpu_draw(motion.frame, motion.paused))
    }

    /// Receiving standalone Client keeps its historical source-axis inference.
    pub fn render_client_view(
        &mut self,
        view: &Mat4,
        projection: &Mat4,
        snow: &crate::snow::SnowRenderState,
    ) -> Result<(), TerrainError> {
        self.set_client_skybox_view(view);
        let min_height = self.snow_min_height();
        let camera = || snow_camera::SnowCamera::from_client_view(*view, *projection, min_height);
        self.render_with_snow_camera(view, projection, camera, Some(snow), None, false, None)
    }

    fn snow_min_height(&self) -> f32 {
        self.sources.height_map
            .as_ref()
            .map(|map| map.lowest_ground)
            .unwrap_or(0.)
    }

    fn render_with_snow_camera(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        snow_camera: impl FnOnce() -> Option<snow_camera::SnowCamera>,
        snow: Option<&crate::snow::SnowRenderState>,
        motion: Option<TerrainVisualMotion>,
        tree_cpu_completed: bool,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) -> Result<(), TerrainError> {
        if !self.enabled {
            return Ok(());
        }

        if let Some(device) = self.gpu.device.as_ref().cloned() {
            self.sync_water_plane(device.as_ref())?;
            self.ensure_water_materials(device.as_ref());
        }
        if tree_cpu_completed {
            self.update_tree_meshes_after_cpu(motion, None);
        } else {
            match motion {
                Some(motion) => self.update_tree_meshes_for_motion(motion, client_random),
                None => self.update_tree_meshes(client_random),
            }
        }
        self.advance_terrain_clock(motion);
        self.refresh_terrain_view(view_matrix, projection_matrix, snow_camera, snow, motion)
            .map(|_| ())
    }

    /// Use the same interpolation sample as object roots, including draws
    /// between worker publications. Standalone callers use the logic frame.
    pub fn set_display_tick(&mut self, tick: f64) {
        self.clock.display_tick = tick.is_finite().then_some(tick);
    }

    fn advance_terrain_clock(&mut self, motion: Option<TerrainVisualMotion>) {
        let sample = self.clock.display_tick.take();
        let Some(motion) = motion else {
            self.clock.time += 1. / 30.;
            self.clock.animation_clock = None;
            return;
        };
        let tick = sample.unwrap_or(f64::from(motion.frame));
        let (last, elapsed) = self.clock.animation_clock.get_or_insert((tick, f64::from(self.clock.time) * 30.));
        if !motion.paused {
            *elapsed += (tick - *last).max(0.);
        }
        *last = tick;
        self.clock.time = (*elapsed / 30.) as f32;
    }

    /// Present an already admitted draw with a new camera. The worker may
    /// own the simulation trees. Keep the resident tree vertices, decals and
    /// track geometry until the next real CPU draw supplies its own receipt.
    pub fn render_retained_native_view(
        &mut self,
        view: &Mat4,
        projection: &Mat4,
        min_height: f32,
        snow: &crate::snow::SnowRenderState,
        motion: TerrainVisualMotion,
    ) -> Result<(), TerrainError> {
        if !self.enabled {
            return Ok(());
        }
        self.set_skybox_view(view);
        // W3DWater.cpp:1702–1708 draws the sky with the current camera.
        // Retained draws skip the tree pass that normally binds its face.
        self.refresh_skybox_background_binding_if_ready()?;
        self.advance_terrain_clock(Some(motion));
        // Unit poses move on retained draws even when the simulation owns
        // the trees. Upload only the changed receiver geometry and joints.
        self.update_projected_unit_shadow_meshes();
        let camera = || snow_camera::SnowCamera::native_y_up(*view, *projection, min_height);
        if self.refresh_terrain_view(view, projection, camera, Some(snow), Some(motion))? || self.ground.quilt_stale {
            // Moving the camera can reveal chunks before the next full draw.
            self.update_chunk_meshes()?;
        }
        Ok(())
    }

    fn refresh_terrain_view(
        &mut self,
        view_matrix: &Mat4,
        projection_matrix: &Mat4,
        snow_camera: impl FnOnce() -> Option<snow_camera::SnowCamera>,
        snow: Option<&crate::snow::SnowRenderState>,
        motion: Option<TerrainVisualMotion>,
    ) -> Result<bool, TerrainError> {
        // The visibility target belongs to the tick, but its transition
        // runs on every draw, including retained views between ticks.
        self.advance_shroud_fade();
        let view_proj = *projection_matrix * *view_matrix;
        let camera_inverse = view_matrix.inverse();
        let camera_position = camera_inverse.transform_point3(Vec3::ZERO);
        if let Some(device) = self.gpu.device.clone() {
            if let Some(snow) = snow {
                self.ensure_snow_texture_bind_group_owned(
                    device.as_ref(),
                    &snow.definition.snow_texture,
                );
            }
        }
        self.upload_snow_mesh(snow_camera, snow);
        if self.overlays.overlay.overlays_dirty {
            self.rebuild_all_overlays();
        }
        self.recenter_draw_area_for_view(*view_matrix, *projection_matrix, camera_position);
        self.sources.chunk_manager.set_camera(camera_position);
        self.sources.chunk_manager.set_view_frustum(ViewFrustum {
            planes: [Vec3::ZERO; 6],
            view_matrix: *view_matrix,
            projection_matrix: *projection_matrix,
        });
        // Visibility must see this frame's view/proj. Subsystem update() ran
        // earlier with a stale/identity frustum and left visible_chunks=0.
        let changed = self.sources.chunk_manager.refresh_with_dynamic_lights(&self.lighting.dynamic_lights)?;

        // Update uniforms
        if let (Some(queue), Some(uniform_buffer)) = (self.gpu.queue.as_ref(), &self.gpu.uniform_buffer) {
            let (fog_color, mut fog_range) = self.terrain_fog_uniforms();
            fog_range[2] = self.placement.build_grid[3];
            fog_range[3] = self.placement.build_grid[8];
            let uniforms = TerrainUniforms {
                view_proj: matrix4_to_array(&view_proj),
                view_matrix: matrix4_to_array(view_matrix),
                projection_matrix: matrix4_to_array(projection_matrix),
                camera_position: {
                    let global = game_engine::common::global_data::read();
                    let do_cloud = global.terrain.use_cloud_map
                        && global.lighting.time_of_day != game_engine::common::global_data::TimeOfDay::Night;
                    let do_noise = global.terrain.use_light_map;
                    let mode =
                        (if do_cloud { 1.0 } else { 0.0 }) + (if do_noise { 2.0 } else { 0.0 })
                        + self.terrain_detail_mode()
                        + if snow.is_some_and(|s| s.manager.is_visible() && s.definition.snow_enabled
                            && s.definition.snow_texture.as_bytes().windows(4)
                                .any(|part| part.eq_ignore_ascii_case(b"rain"))) { 64.0 } else { 0.0 };
                    [
                        camera_position.x,
                        camera_position.y,
                        camera_position.z,
                        mode,
                    ]
                },
                time: self.clock.time,
                grid_center_step: [self.placement.build_grid[0], self.placement.build_grid[1], self.placement.build_grid[2]],
                fog_color,
                fog_range,
                grid_tiles: self.placement.grid_tiles,
                grid_row: self.placement.grid_row,
                pulses: self.surface_pulses(camera_position),
                wakes: self.water_fx.surface_wakes,
                coastal_rocks: self.reef_waterlines(),
                wash: self.water_fx.surface_history.samples,
                sink_rings: self.sink_ring_uniforms(),
                water_bursts: self.water_fx.water_bursts,
                sun_meadow: self.sun_meadow(),
                foliage_wind: motion.map_or([0.; 4], TerrainVisualMotion::foliage_wind),
                grid_footprint: [self.placement.build_grid[4], self.placement.build_grid[5], self.placement.build_grid[6], self.placement.build_grid[7]],
            };

            if self.gpu.terrain_uniforms_uploaded.as_ref().is_none_or(|previous| {
                bytemuck::bytes_of(previous) != bytemuck::bytes_of(&uniforms)
            }) {
                queue.write_buffer(uniform_buffer, 0, bytemuck::bytes_of(&uniforms));
                self.gpu.terrain_uniforms_uploaded = Some(uniforms);
            }
        }

        // Render water
        self.water.water_system.render(view_matrix, projection_matrix)?;

        Ok(changed)
    }
}

impl TerrainVisual for TerrainVisualImpl {
    fn render(&mut self, view_matrix: &Mat4, projection_matrix: &Mat4) -> Result<(), TerrainError> {
        self.set_client_skybox_view(view_matrix);
        let min_height = self.snow_min_height();
        let camera = || snow_camera::SnowCamera::from_client_view(*view_matrix, *projection_matrix, min_height);
        let snow = crate::snow::SnowRenderState::from_standalone();
        self.render_with_snow_camera(
            view_matrix,
            projection_matrix,
            camera,
            snow.as_ref(),
            None,
            false,
            None,
        )
    }

    fn get_height_at(&self, x: f32, y: f32) -> Result<f32, TerrainError> {
        if let Some(ref heightmap) = self.sources.height_map {
            Ok(heightmap.get_height_at(x, y))
        } else {
            Ok(0.0)
        }
    }

    fn get_normal_at(&self, x: f32, y: f32) -> Result<Vec3, TerrainError> {
        if let Some(ref heightmap) = self.sources.height_map {
            Ok(heightmap.get_normal_at(x, y))
        } else {
            Ok(Vec3::new(0.0, 0.0, 1.0))
        }
    }

    fn is_valid_position(&self, x: f32, y: f32) -> bool {
        x >= 0.0 && y >= 0.0 && x < self.config.world_size.0 && y < self.config.world_size.1
    }

    fn chunk_manager(&self) -> &ChunkManager {
        &self.sources.chunk_manager
    }

    fn chunk_draw_count(&self) -> usize {
        self.chunk_draw_count()
    }

    fn oversize_terrain(&mut self, amount: i32) {
        TerrainVisualImpl::oversize_terrain(self, amount);
    }

    fn set_terrain_tracks_detail(&mut self) {
        TerrainVisualImpl::set_terrain_tracks_detail(self);
    }
}

/// Terrain uniform data for shaders
#[repr(C)]
#[derive(Debug, Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct TerrainUniforms {
    view_proj: [[f32; 4]; 4],
    view_matrix: [[f32; 4]; 4],
    projection_matrix: [[f32; 4]; 4],
    camera_position: [f32; 4],
    time: f32,
    grid_center_step: [f32; 3],
    fog_color: [f32; 4],
    fog_range: [f32; 4],
    grid_footprint: [f32; 4],
    grid_tiles: [u32; 16],
    grid_row: [f32; 4],
    pulses: SurfacePulses,
    wakes: flow_grid::Sources,
    coastal_rocks: [[f32; 4]; 8],
    wash: WashSamples,
    sink_rings: [[f32; 4]; 16],
    water_bursts: [[f32; 4]; 8],
    foliage_wind: [f32; 4],
    sun_meadow: [f32; 4],
}

impl TerrainVisualImpl {
    /// XZ center, spacing and visual state (guide, legal snap, blocked snap).
    /// The remaining lanes carry half-extents, facing basis and signed row length.
    pub fn set_build_grid(&mut self, grid: Option<[f32; 9]>, tiles: [u32; 16], row: [f32; 4]) {
        self.placement.grid_tiles = tiles;
        self.placement.grid_row = row;
        self.placement.build_grid = grid.unwrap_or_default();
    }

    /// Immutable receiving inputs for the actual GPU Camera block.
    /// Other lighting is already baked into terrain vertex diffuse.
    fn terrain_fog_uniforms(&self) -> ([f32; 4], [f32; 4]) {
        (
            [self.lighting.fog_color[0], self.lighting.fog_color[1], self.lighting.fog_color[2], 1.0],
            [self.lighting.fog_start, self.lighting.fog_end, 0.0, 0.0],
        )
    }
}

#[cfg(test)]
#[path = "terrain_fog_uniform_tests.rs"]
mod terrain_fog_uniform_tests;

#[cfg(test)]
#[path = "terrain_blend_pixel_tests.rs"]
mod terrain_blend_pixel_tests;

/// Shipped wgpu water overlay vertex. `packed_c` is C++ `SEA_PATCH_VERTEX.c`.
pub type WaterVertex = WaterGpuVertex;

/// Shipped wgpu overlay vertex (roads/bridges/scorch). Packed `diffuse` is C++ BGRA.
pub type RoadVertex = OverlayGpuVertex;

impl TreeGpuVertexStatic {
    pub fn desc<'a>() -> wgpu::VertexBufferLayout<'a> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TreeGpuVertexStatic>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(TreeGpuVertexStatic, tex_coords)
                        as wgpu::BufferAddress,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(TreeGpuVertexStatic, sway_index)
                        as wgpu::BufferAddress,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(TreeGpuVertexStatic, base_z) as wgpu::BufferAddress,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Float32,
                },
            ],
        }
    }
}

impl TreeGpuVertexDynamic {
    pub fn desc<'a>() -> wgpu::VertexBufferLayout<'a> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TreeGpuVertexDynamic>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(TreeGpuVertexDynamic, darkening)
                        as wgpu::BufferAddress,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(TreeGpuVertexDynamic, scorch)
                        as wgpu::BufferAddress,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: std::mem::offset_of!(TreeGpuVertexDynamic, fall) as wgpu::BufferAddress,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        }
    }
}

/// Immutable observations from the session driving this native frame.
#[derive(Debug, Clone, Copy)]
pub struct TerrainVisualMotion {
    pub paused: bool,
    /// Logic frame of the observation (see `TerrainVisualImpl::time`).
    pub frame: u32,
    pub breeze: crate::terrain::BreezeInfo,
    pub gravity: f32,
    pub sky: generals_sim::sky::Sky,
    /// Where the latest lightning touched, and its brightness.
    pub bolt: [f32; 4],
}

impl TerrainVisualMotion {
    /// Same instantaneous breeze for airborne effects and rooted vegetation.
    pub fn wind(self) -> glam::Vec2 {
        let b = self.breeze;
        generals_sim::environment::atmosphere::breeze(
            self.frame, b.direction_vec, b.lean, b.intensity, b.breeze_period.max(1) as u32,
        )
    }

    /// What the same breeze does to anything loose in the air.
    pub fn air(self) -> glam::Vec2 {
        let b = self.breeze;
        generals_sim::environment::atmosphere::prevailing(
            self.frame, b.direction_vec, b.lean, b.intensity, b.breeze_period.max(1) as u32,
        )
    }

    fn foliage_wind(self) -> [f32; 4] {
        // Keep the phase axis stable when the instantaneous wind reverses.
        let axis = self.breeze.direction_vec.normalize_or_zero();
        let amplitude = (self.breeze.lean.abs() + self.breeze.intensity.abs()).min(1.);
        [axis.x, axis.y, self.wind().dot(axis), amplitude]
    }
}

impl TerrainVisualImpl {
    pub fn update_native(
        &mut self,
        motion: TerrainVisualMotion,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.update_with_motion(Some(motion), false, client_random, None)
    }
    fn update_with_motion(
        &mut self,
        motion: Option<TerrainVisualMotion>,
        tree_cpu_completed: bool,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        flush_water_tracks: Option<&mut dyn FnMut(&mut Self) -> TerrainResult<()>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if !self.enabled {
            return Ok(());
        }

        let update_started = crate::ClientInstant::now();
        if let Some(motion) = motion {
            self.skybox.sky = motion.sky;
            self.skybox.bolt = motion.bolt;
        }

        // Update seismic simulations
        self.update_seismic_simulations();

        // Update subsystems
        let texture_started = crate::ClientInstant::now();
        self.sources.texture_system.update()?;
        let texture_elapsed = texture_started.elapsed();

        let water_started = crate::ClientInstant::now();
        self.water.water_system.update()?;
        // C++ runs W3DTerrainVisual::update once per GameClient::update (one
        // client frame, which keeps running while the game is paused), and
        // WaterRenderObjClass::update advances the river scroll and bump frame
        // on EVERY client frame regardless of the logic rate
        // (W3DWater.cpp:1201-1211). The water grid itself only steps when the
        // logic frame changed (W3DWater.cpp lastLogicFrame check).
        let new_logic_frame = match motion {
            Some(motion) => {
                let new_frame = self.water.last_water_frame != Some(motion.frame);
                self.water.last_water_frame = Some(motion.frame);
                new_frame
            }
            None => true,
        };
        if new_logic_frame {
            match motion {
                Some(motion) => self.simulate_water_grid_with_gravity(motion.gravity),
                None => self.simulate_water_grid(1.0 / 30.0),
            }
        }
        // C++ WaterRenderObjClass::update (W3DWater.cpp:1201) accumulates
        // m_riverVOrigin without wrapping; the wave phases (sin(25v + x),
        // cos(11v)) would visibly pop on every wrap. Per client frame, not
        // per logic frame.
        self.overlays.overlay.river_v_origin += 0.002;
        // C++ W3DWater.cpp:1208-1211: m_iBumpFrame cycles 0..NUM_BUMP_FRAMES
        // every update, outside the logic-frame gate.
        self.overlays.overlay.bump_frame = (self.overlays.overlay.bump_frame + 1) % NUM_BUMP_FRAMES;
        // C++ rebuilds the trapezoid/river vertex buffers every draw with
        // the current phase; rebake so polygon water scrolls/wobbles.
        if let Some(device) = self.gpu.device.clone() {
            let queue = self.gpu.queue.clone();
            let _ = self.sync_polygon_water_meshes_with_queue(device.as_ref(), queue.as_deref());
        }
        self.overlays.overlay.cloud_map.update(1000.0 / 30.0);
        // C++ GameClient.cpp:560 is the only SnowManager::UPDATE; TerrainVisual
        // does not tick snow (GameClient.cpp:719-722).
        if let Some(flush) = flush_water_tracks {
            flush(self)?;
        } else {
            self.flush_water_tracks();
        }
        if self.overlays.overlay.overlays_dirty || self.overlays.overlay.water_grid_dirty {
            self.rebuild_all_overlays();
        }
        if let Some(device) = self.gpu.device.clone() {
            if self.water.water_grid_enabled && self.overlays.overlay.water_grid_dirty {
                self.upload_water_grid_mesh(device.as_ref());
            }
            self.ensure_water_materials(device.as_ref());
        }
        self.sync_river_params();
        self.sync_sea_params();
        self.sync_shroud_dest_texture();
        let water_elapsed = water_started.elapsed();

        let road_started = crate::ClientInstant::now();
        self.roads.road_system.update()?;
        self.overlays.overlay_gpu_meshes_dirty |=
            self.sources.height_map.is_some() && self.roads.road_system.take_terrain_lighting_invalidation();
        let road_elapsed = road_started.elapsed();

        let road_meshes_started = crate::ClientInstant::now();
        self.update_road_meshes()
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
        self.update_projected_unit_shadow_meshes();
        self.update_projected_tree_decal_mesh();
        // C++ drawScorches calls updateScorches every frame; addScorch only
        // zeros m_scorchesInBuffer. Do not wait for overlay_gpu_meshes_dirty
        // (that rebuilds all roads).
        if self.scorches_need_gpu_rebuild() {
            if let Some(device) = self.gpu.device.clone() {
                self.update_scorch_meshes(&device);
            }
        }
        if tree_cpu_completed {
            self.update_tree_meshes_after_cpu(motion, None);
        } else {
            match motion {
                Some(motion) => self.update_tree_meshes_for_motion(motion, client_random),
                None => self.update_tree_meshes(client_random),
            }
        }
        let road_meshes_elapsed = road_meshes_started.elapsed();

        let chunk_manager_started = crate::ClientInstant::now();
        self.sources.chunk_manager
            .update_with_dynamic_lights(&self.lighting.dynamic_lights)?;
        let chunk_manager_elapsed = chunk_manager_started.elapsed();

        let chunk_meshes_started = crate::ClientInstant::now();
        self.update_chunk_meshes()
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)?;
        let chunk_meshes_elapsed = chunk_meshes_started.elapsed();

        self.metrics.stats.update_time_ms =
            self.sources.chunk_manager.get_stats().update_time.as_secs_f64() * 1000.0;

        let update_elapsed = update_started.elapsed();
        if update_elapsed >= std::time::Duration::from_millis(200) {
            warn!(
                "TerrainVisual::update breakdown: total={:?} texture={:?} water={:?} roads={:?} road_meshes={:?} chunk_manager={:?} chunk_meshes={:?} visible={} pending_visible={} total_chunks={}",
                update_elapsed,
                texture_elapsed,
                water_elapsed,
                road_elapsed,
                road_meshes_elapsed,
                chunk_manager_elapsed,
                chunk_meshes_elapsed,
                self.sources.chunk_manager.get_visible_chunks().len(),
                self.sources.chunk_manager.pending_visible_chunk_count(),
                self.sources.chunk_manager.total_chunk_count()
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod native_motion_owner_tests {
    use super::*;
    fn water_owner() -> TerrainVisualImpl {
        let mut visual = TerrainVisualImpl::new();
        visual.set_water_grid_resolution(2.0, 2.0, 1.0);
        visual.set_water_transform(0.0, 0.0, 0.0, 0.0);
        visual.set_water_attenuation_factors(1.0, 0.0, 0.0, 10.0);
        visual.enable_water_grid(true);
        visual.add_water_velocity(0.0, 0.0, 4.0, 0.0);
        visual
    }
    #[test]
    fn river_scroll_and_bump_frame_advance_per_client_frame_not_logic_frame() {
        crate::test_support::ensure_ambient_host();
        // C++ WaterRenderObjClass::update (W3DWater.cpp:1201-1211) runs once
        // per client frame regardless of the 30 Hz logic rate: at 60 fps the
        // same logic frame is observed twice and the scroll still advances.
        let mut visual = water_owner();
        let motion = TerrainVisualMotion {
            sky: Default::default(),
            bolt: [0.; 4],
            frame: 7,
            paused: false,
            gravity: 0.0,
            breeze: Default::default(),
        };
        visual.update_native(motion, None).unwrap();
        visual.update_native(motion, None).unwrap();
        assert!(
            (visual.overlays.overlay.river_v_origin - 0.004).abs() < 1e-9,
            "two client frames at one logic frame: {}",
            visual.overlays.overlay.river_v_origin
        );
        assert_eq!(visual.overlays.overlay.bump_frame, 2);
    }
}
