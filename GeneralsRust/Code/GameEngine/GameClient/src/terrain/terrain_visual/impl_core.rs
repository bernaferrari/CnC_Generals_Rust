use rayon::prelude::*;
// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

/// C++ HeightMapRenderObjClass::updateCenter projects the four view corners
/// onto the lowest height in its current draw window, then centers the draw
/// window on that visible ground footprint (HeightMap.cpp:1709-1794).
fn frustum_ground_footprint_center(view: Mat4, projection: Mat4, ground_y: f32) -> Option<Vec2> {
    let eye = view.inverse().transform_point3(Vec3::ZERO);
    let inverse_view_projection = (projection * view).inverse();
    if !eye.is_finite() || !inverse_view_projection.is_finite() {
        return None;
    }

    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for x in [-1.0, 1.0] {
        for y in [-1.0, 1.0] {
            let far = inverse_view_projection.project_point3(Vec3::new(x, y, 1.0));
            let direction = far - eye;
            if !far.is_finite() || direction.y.abs() <= f32::EPSILON {
                return None;
            }
            let t = (ground_y - eye.y) / direction.y;
            if !t.is_finite() || t <= 0.0 {
                return None;
            }
            let hit = eye + direction * t;
            let ground = Vec2::new(hit.x, hit.z);
            min = min.min(ground);
            max = max.max(ground);
        }
    }
    Some((min + max) * 0.5)
}

/// One unique tile class's hydration inputs, planned on the driving thread so
/// the byte reads themselves can fan out. Candidates keep their authored
/// order; `decoded` holds every cache key already present in the texture
/// system's decoded-image cache; `resolved_path` is the loop-invariant
/// game-fs resolution for the class (probed once, not once per candidate).
struct TileClassReadPlan {
    candidates: Vec<(String, String)>,
    decoded: std::collections::HashSet<String>,
    resolved_path: Option<(PathBuf, String)>,
}

/// Per-class hydration result. `AlreadyResolved` carries no bytes because the
/// decoded cache already owns the image; `Unresolved` defers to the exact
/// serial fallback the pre-parallel loop ran inline.
enum TileClassReadOutcome {
    Bytes(String, Vec<u8>),
    AlreadyResolved,
    Unresolved,
}

/// Execute one class's ordered fallback chain exactly as the serial loop did:
/// per candidate — decoded-cache hit, loose file read, invariant resolved-path
/// hit/file read, then game-fs archive read. Pure IO into owned values; the
/// only service dependency is the game-fs read, republished by the caller on
/// worker threads (the shell-worker publishing pattern).
fn execute_tile_class_read_plan(plan: &TileClassReadPlan) -> TileClassReadOutcome {
    for (candidate, key) in &plan.candidates {
        if plan.decoded.contains(key) {
            return TileClassReadOutcome::AlreadyResolved;
        }
        if let Ok(bytes) = std::fs::read(candidate) {
            return TileClassReadOutcome::Bytes(key.clone(), bytes);
        }
        if let Some((path, path_key)) = &plan.resolved_path {
            if plan.decoded.contains(path_key) {
                return TileClassReadOutcome::AlreadyResolved;
            }
            if path.is_file() {
                if let Ok(bytes) = std::fs::read(path) {
                    return TileClassReadOutcome::Bytes(path_key.clone(), bytes);
                }
            }
        }
        if let Some(bytes) = crate::asset_file_system::read_game_fs_bytes(candidate) {
            return TileClassReadOutcome::Bytes(key.clone(), bytes);
        }
    }
    TileClassReadOutcome::Unresolved
}

impl TerrainVisualImpl {
    /// Select the renderer-owned W3D model path instead of compatibility cards.
    pub fn set_native_prop_models(&mut self, enabled: bool) {
        if self.native_prop_models != enabled {
            self.native_prop_models = enabled;
            self.overlay_gpu_meshes_dirty = true;
        }
    }
    /// Admit water GameData from the world that owns this presentation.
    pub fn admit_water_rules(
        &mut self,
        rules: game_engine::common::ini::ini_game_data::TerrainWaterRules,
    ) {
        if self.water_rules == rules {
            return;
        }
        let time_changed = self.water_rules.time_of_day != rules.time_of_day;
        self.water_rules = rules;
        self.water_plane = None;
        self.overlay.water_grid_dirty = true;
        self.overlay.overlays_dirty = true;
        if time_changed {
            self.water_texture_bind_group = None;
            self.water_texture_is_fallback = true;
            self.water_texture_search_exhausted = false;
        }
        if self.height_map.is_some() {
            self.rebuild_shoreline();
        }
    }

    pub fn water_rules(&self) -> game_engine::common::ini::ini_game_data::TerrainWaterRules {
        self.water_rules
    }

    /// Apply this world's effective Water.ini without selecting a global owner.
    pub fn admit_water_presentation(
        &mut self,
        water: &game_engine::common::ini::ini_water::WaterPresentation,
    ) -> TerrainResult<()> {
        if &self.water_presentation == water {
            return Ok(());
        }
        if self.water_presentation.skybox_textures != water.skybox_textures
            || self.water_presentation.original_skybox_textures != water.original_skybox_textures
        {
            let original = water
                .original_skybox_textures
                .each_ref()
                .map(String::as_str);
            let effective = water.skybox_textures.each_ref().map(String::as_str);
            self.replace_skybox_textures(&original, &effective)?;
        }
        self.water_presentation = water.clone();
        self.water_plane = None;
        self.overlay.water_grid_dirty = true;
        self.overlay.overlays_dirty = true;
        self.water_texture_bind_group = None;
        self.water_texture_is_fallback = true;
        self.water_texture_search_exhausted = false;
        if self.height_map.is_some() {
            self.rebuild_shoreline();
        }
        Ok(())
    }

    pub fn water_presentation(&self) -> &game_engine::common::ini::ini_water::WaterPresentation {
        &self.water_presentation
    }

    pub fn new() -> Self {
        Self::new_with_track_rules(
            &game_engine::common::ini::ini_game_data::TerrainTrackRules::default(),
        )
    }

    /// Construct with the receiving world's definitions, before track pools exist.
    pub fn new_with_track_rules(
        rules: &game_engine::common::ini::ini_game_data::TerrainTrackRules,
    ) -> Self {
        Self {
            config: TerrainConfig::default(),
            stats: TerrainStats::default(),
            enabled: true,
            skybox_enabled: false,
            missing_skybox_textures: HashSet::new(),
            skybox_view_faces: (0, 0),
            lod_setting: TerrainVisualLOD::default(),
            filename: String::new(),
            loaded_terrain_sources: Vec::new(),
            terrain_definitions: TerrainDefinitionOwner::Standalone(Arc::new(
                ini_terrain::TerrainTypes::new(),
            )),
            height_map: None,
            chunk_manager: ChunkManager::new(),
            texture_system: TerrainTextures::new(),
            source_tiles: vec![None; NUM_SOURCE_TILES],
            stand_in_source_tiles: vec![false; NUM_SOURCE_TILES],
            source_tile_classes: Vec::new(),
            source_surfaces: Vec::new(),
            impact_road_segments: Vec::new(),
            road_impact_surfaces: RoadImpactSurfaces::default(),
            ranked_source_tile_classes: None,
            #[cfg(test)]
            texture_class_rank_builds: 0,

            water_system: WaterSystem::new(),
            water_rules: Default::default(),
            water_presentation: Default::default(),
            road_system: RoadSystem::new(),
            road_presentation: Default::default(),
            terrain_tracks: TerrainTracksRenderObjClassSystem::new(
                TerrainTracksConfig::from_rules(rules),
            ),
            water_tracks: crate::terrain::WaterTracksRenderSystem::new(
                crate::terrain::DEFAULT_WATER_TRACK_MODULES,
            ),
            last_water_tracks_flush: crate::terrain::WaterTracksFlush::default(),

            device: None,
            queue: None,
            uniform_buffer: None,
            terrain_uniforms_uploaded: None,
            meadow_pipeline: None,
            meadow_compute: None,
            terrain_pipeline: None,
            undisturbed_pipeline: None,
            single_top_pipelines: None,
            terrain_depth_pipeline: None,
            water_pipeline: None,
            wake_pipeline: None,
            water_additive_pipeline: None,
            shoreline_alpha_pipeline: None,
            water_texture_bind_group_layout: None,
            water_texture: None,
            water_sampler: None,
            water_texture_bind_group: None,
            water_texture_is_fallback: false,
            bound_standing_water_texture: String::new(),
            water_texture_search_exhausted: false,
            water_additive_blend: false,
            river_gpu: RiverGpuState::default(),
            shroud_gpu: ShroudGpuState::default(),
            ground_memory_gpu: GroundMemoryGpuState::default(),
            water_named_bind_groups: HashMap::new(),
            road_pipeline: None,
            placement_road_pipelines: None,
            terrain_alpha_pipeline: None,
            scorch_pipeline: None,
            surface_detail_flags: 0,
            snow_pipeline: None,
            road_texture_bind_group_layout: None,
            road_texture: None,
            road_sampler: None,
            road_texture_bind_group: None,
            road_named_bind_groups: HashMap::new(),
            road_texture_is_fallback: false,
            road_texture_search_exhausted: false,
            snow_texture_search_exhausted: false,
            scorch_texture_search_exhausted: false,
            tree_pipeline: None,
            heightmap_texture: None,
            blend_texture: None,
            detail_textures: Vec::new(),
            skybox_textures: [None, None, None, None, None],
            skybox_face_bind_groups: [None, None, None, None, None],
            initial_skybox_texture_names: [None, None, None, None, None],
            current_skybox_texture_names: [None, None, None, None, None],
            skybox_background_view: None,
            skybox_background_bind_group: None,
            skybox_background_pipeline: None,
            skybox_background_bind_group_layout: None,
            skybox_sampler: None,
            last_skybox_face_bind: None,
            seismic_simulations: Vec::new(),
            water_grid_enabled: false,
            grid_water_handle: WaterHandle(0),
            water_grid: WaterGridCpuState::default(),
            terrain_bibs: Vec::new(),
            prop_meshes: Vec::new(),
            native_prop_models: false,
            terrain_props: Vec::new(),
            construction_removals: Vec::new(),
            chunk_meshes: HashMap::new(),
            texture_rules: Vec::new(),
            water_plane: None,
            water_plane_inputs: None,
            water_track_meshes: Vec::new(),
            water_track_index_buffer: None,
            road_meshes: Vec::new(),
            road_light_revision: 0,
            pending_road_textures: Vec::new(),
            projected_shadow_gpu: None,
            tree_decal_texture_requested: false,
            bridge_meshes: Vec::new(),
            scorch_meshes: Vec::new(),
            scorches: TerrainScorchBuffer::new(),
            scorch_texture: None,
            scorch_sampler: None,
            scorch_texture_bind_group: None,
            scorch_texture_name: String::new(),
            scorch_texture_is_fallback: false,
            had_dynamic_lights: false,
            overlay_gpu_meshes_dirty: true,

            tree_buffer: W3DTreeBuffer::new(),
            last_tree_gpu_vertices: Vec::new(),
            tree_meshes: Vec::new(),
            tree_atlas_texture: None,
            tree_atlas_bind_group_layout: None,
            tree_atlas_sampler: None,
            tree_atlas_bind_group: None,
            tree_sway_uniform_buffer: None,
            tree_sway_bind_group: None,
            terrain_camera_bind_group_layout: None,
            terrain_texture_bind_group_layout: None,
            terrain_camera_bind_group: None,
            terrain_sampler: None,
            terrain_sampler_mode: None,
            chunk_texture_bindings: HashMap::new(),
            terrain_material_bind_groups: HashMap::new(),
            active_chunk_texture_ids: None,
            terrain_metrics_enabled: std::env::var_os("GENERALS_TERRAIN_METRICS").is_some(),
            terrain_metrics_frame: 0,
            sun_direction: Vec3::new(0.0, -1.0, 0.0),
            sun_color: [1.0, 0.9, 0.8],
            ambient_color: [0.2, 0.2, 0.2],
            has_admitted_static_lighting: false,
            surface_wakes: Default::default(),
            surface_history: Default::default(),
            coastal_rocks: [[0.; 4]; 8],
            sink_rings: [[0.; 4]; 16],
            water_bursts: Default::default(),
            dynamic_lights: Arc::default(),
            dynamic_light_revision: 0,
            build_grid: [0.; 9],
            grid_tiles: [0; 16],
            grid_row: [0.; 4],
            fog_color: [0.5, 0.6, 0.7],
            // C++ SceneClass: FogEnabled(false), FogStart(0), FogEnd(1000).
            // A degenerate span (end <= start) keeps the shader from
            // distance-fogging every fragment when live lighting has
            // fog_range=None.
            fog_start: 0.0,
            fog_end: 0.0,
            time: 0.0,
            last_animation_frame: None,
            last_water_frame: None,
            oversize_amount: 0,
            draw_width: NORMAL_DRAW_WIDTH,
            draw_area_minimum: None,
            draw_height: NORMAL_DRAW_HEIGHT,
            draw_origin_x: 0,
            draw_origin_y: 0,
            use_3way_terrain_blends: 1,
            extra_blend_tile_positions: Vec::new(),
            source_class_texture_ids: Vec::new(),
            source_class_texture_revision: None,
            stable_texture_ids_cache: None,
            extra_blend_gpu_upload: ExtraBlendGpuUpload::default(),
            extra_blend_draw_mesh: ExtraBlendDrawMesh::default(),
            extra_blend_vertex_buffer: None,
            extra_blend_index_buffer: None,
            extra_blend_index_count: 0,
            extra_blend_batches: Vec::new(),
            extra_blend_upload_key: None,
            extra_blend_vertex_count: 0,
            extra_blend_pipeline: None,
            extra_blend_draw_count: AtomicU32::new(0),
            overlay: OverlayGpuState::default(),
            shoreline_meshes: Vec::new(),
            water_grid_mesh: None,
            polygon_water_meshes: Vec::new(),
            bib_meshes: Vec::new(),
            tank_track_pipeline: None,
            tank_track_draws: TankTrackDraws::default(),
            snow_mesh: SnowMesh::default(),
            snow_texture: None,
            snow_sampler: None,
            snow_texture_bind_group: None,
            snow_texture_name: String::new(),
            snow_texture_is_fallback: false,
            smudge_mesh: None,
            flat_lod_meshes: Vec::new(),
        }
    }

    /// Expose chunk manager for renderer passes.
    pub fn chunk_manager(&self) -> &ChunkManager {
        &self.chunk_manager
    }

    pub fn set_skybox_enabled(&mut self, enabled: bool) {
        self.skybox_enabled = enabled;
    }

    pub fn skybox_enabled(&self) -> bool {
        self.skybox_enabled
    }

    /// Number of visible chunks; used to accumulate draw-call stats.
    pub fn chunk_draw_count(&self) -> usize {
        self.chunk_ids_for_gpu_draw().len()
    }

    /// Apply texture-LOD side effects immediately after a runtime LOD adjustment.
    ///
    /// Matches the intent of C++ `TheTerrainRenderObject->setTextureLOD(...)` called from
    /// `W3DGameClient::adjustLOD`.
    pub fn apply_texture_lod_reduction(&mut self, _reduction: i32) {
        self.terrain_sampler = None;
        self.terrain_sampler_mode = None;
        self.chunk_texture_bindings.clear();
        self.terrain_material_bind_groups.clear();
        self.chunk_meshes.clear();
    }

    fn map_sample_dimensions(&self) -> Option<(i32, i32)> {
        self.height_map
            .as_ref()
            .map(|height_map| (height_map.width as i32, height_map.height as i32))
    }

    fn map_scale(&self) -> f32 {
        self.height_map
            .as_ref()
            .map(|height_map| height_map.scale)
            .filter(|scale| scale.is_finite() && *scale > f32::EPSILON)
            .unwrap_or(1.0)
    }

    fn reset_draw_area_state(&mut self) {
        self.draw_area_minimum = None;
        self.invalidate_projected_unit_shadow_meshes();
        self.tree_buffer.do_full_update();
        self.oversize_amount = 0;

        if let Some((map_width, map_height)) = self.map_sample_dimensions() {
            self.draw_width = NORMAL_DRAW_WIDTH.min(map_width).max(1);
            self.draw_height = NORMAL_DRAW_HEIGHT.min(map_height).max(1);
            self.draw_origin_x = ((map_width - self.draw_width) / 2).max(0);
            self.draw_origin_y = ((map_height - self.draw_height) / 2).max(0);
        } else {
            self.draw_width = NORMAL_DRAW_WIDTH;
            self.draw_height = NORMAL_DRAW_HEIGHT;
            self.draw_origin_x = 0;
            self.draw_origin_y = 0;
        }

        self.clamp_draw_area_to_map();
    }

    fn recenter_draw_area_on_world_position(&mut self, world_x: f32, world_z: f32) {
        let Some(height_map) = self.height_map.as_ref() else {
            return;
        };

        let scale = self.map_scale();
        // C++ updateCenter keeps the projected coordinate fractional through
        // border addition and half-width subtraction, then assigns to Int.
        // Casting earlier shifts the window by one cell for many camera pans.
        self.draw_origin_x =
            (world_x / scale + height_map.border_size as f32 - self.draw_width as f32 / 2.0) as i32;
        self.draw_origin_y = (world_z / scale + height_map.border_size as f32
            - self.draw_height as f32 / 2.0) as i32;
        self.clamp_draw_area_to_map();
    }

    fn draw_area_ground_height(&mut self) -> Option<f32> {
        let map = self.height_map.as_ref()?;
        let bounds = [
            self.draw_origin_x.max(0),
            self.draw_origin_y.max(0),
            (self.draw_origin_x + self.draw_width).min(map.width as i32),
            (self.draw_origin_y + self.draw_height).min(map.height as i32),
        ];
        if let Some(cached) = &self.draw_area_minimum
            && cached.bounds == bounds
        {
            return Some(cached.height);
        }

        let [x_start, z_start, x_end, z_end] = bounds;
        let mut minimum = f32::INFINITY;
        if x_start < x_end {
            for z in z_start..z_end {
                let row = z as usize * map.width as usize;
                let start = row + x_start as usize;
                let end = row + x_end as usize;
                if let Some(samples) = map.heights.get(start..end) {
                    for &height in samples {
                        minimum = minimum.min(map.min_height + height * map.height_range);
                    }
                } else {
                    // The indexed reader supplies zero for missing samples.
                    for x in x_start..x_end {
                        minimum = minimum.min(map.world_height_at_index(x as u32, z as u32));
                    }
                }
            }
        }
        let height = if minimum.is_finite() { minimum } else { map.min_height };
        self.draw_area_minimum = Some(DrawAreaMinimum { bounds, height });
        Some(height)
    }

    fn recenter_draw_area_for_view(&mut self, view: Mat4, projection: Mat4, eye: Vec3) {
        let center = self.draw_area_ground_height()
            .and_then(|height| frustum_ground_footprint_center(view, projection, height))
            // An above-horizon camera has no four-corner ground footprint.
            .unwrap_or_else(|| Vec2::new(eye.x, eye.z));
        self.recenter_draw_area_on_world_position(center.x, center.y);
    }

    fn clamp_draw_area_to_map(&mut self) {
        if let Some((map_width, map_height)) = self.map_sample_dimensions() {
            if map_width > 0 && map_height > 0 {
                self.draw_width = self
                    .draw_width
                    .clamp(0, map_width)
                    .max(1)
                    .min(map_width.max(1));
                self.draw_height = self
                    .draw_height
                    .clamp(0, map_height)
                    .max(1)
                    .min(map_height.max(1));

                let max_origin_x = (map_width - self.draw_width).max(0);
                let max_origin_y = (map_height - self.draw_height).max(0);
                if self.draw_origin_x < 0 {
                    self.draw_origin_x = 0;
                }
                if self.draw_origin_y < 0 {
                    self.draw_origin_y = 0;
                }
                if self.draw_origin_x > max_origin_x {
                    self.draw_origin_x = max_origin_x;
                }
                if self.draw_origin_y > max_origin_y {
                    self.draw_origin_y = max_origin_y;
                }
            }
        }
    }

    fn draw_area_bounds_world(&self) -> (f32, f32, f32, f32) {
        let Some((map_width, map_height)) = self.map_sample_dimensions() else {
            return (0.0, 0.0, self.config.world_size.0, self.config.world_size.1);
        };

        let scale = self.map_scale();
        let border = self.height_map.as_ref().map_or(0, |map| map.border_size);
        let origin_x = (self.draw_origin_x.clamp(0, map_width - 1) - border) as f32 * scale;
        let origin_y = (self.draw_origin_y.clamp(0, map_height - 1) - border) as f32 * scale;
        // C++ updateBlock(0, 0, m_x - 1, m_y - 1) draws `m_x` samples,
        // hence only `m_x - 1` terrain cells from the origin.
        let max_sample_x = (self.draw_origin_x + self.draw_width - 1).clamp(0, map_width - 1);
        let max_sample_y = (self.draw_origin_y + self.draw_height - 1).clamp(0, map_height - 1);
        let max_x = (max_sample_x - border) as f32 * scale;
        let max_y = (max_sample_y - border) as f32 * scale;
        (origin_x, origin_y, max_x, max_y)
    }

    fn chunk_intersects_xz(
        chunk: &crate::terrain::chunk::TerrainChunk,
        (min_x, min_z, max_x, max_z): (f32, f32, f32, f32),
    ) -> bool {
        chunk.bounds.max.x > min_x
            && chunk.bounds.min.x < max_x
            && chunk.bounds.max.z > min_z
            && chunk.bounds.min.z < max_z
    }

    /// Current world size in world units.
    pub fn world_size(&self) -> (f32, f32) {
        self.config.world_size
    }

    pub fn set_world_size(&mut self, width: f32, height: f32) {
        self.config.world_size = (width.max(1.0), height.max(1.0));
        self.chunk_manager.set_config(self.config.clone());
        self.reset_draw_area_state();
    }

    pub fn debug_gpu_resources_ready(&self) -> bool {
        self.device.is_some()
            && self.queue.is_some()
            && self.terrain_pipeline.is_some()
            && self.terrain_camera_bind_group.is_some()
    }

    pub fn debug_heightmap_loaded(&self) -> bool {
        self.height_map.is_some()
    }

    /// C++ `W3DTerrainVisual::getRawMapHeight`.
    pub fn get_raw_map_height(&self, grid_x: i32, grid_y: i32) -> i32 {
        let Some(height_map) = self.height_map.as_ref() else {
            return 0;
        };
        let x = grid_x + height_map.border_size;
        let y = grid_y + height_map.border_size;
        height_map.get_raw_height(x, y) as i32
    }

    /// C++ `W3DTerrainVisual::setRawMapHeight`.
    pub fn set_raw_map_height(&mut self, grid_x: i32, grid_y: i32, height: i32) {
        let Some(height_map) = self.height_map.as_mut() else {
            return;
        };
        let x = grid_x + height_map.border_size;
        let y = grid_y + height_map.border_size;
        if height_map.get_raw_height(x, y) as i32 > height {
            height_map.set_raw_height(x, y, height.clamp(0, u8::MAX as i32) as u8);
            self.invalidate_water_bed();
            self.static_lighting_changed();
        }
    }

    /// Admit the byte already accepted by the receiving canonical terrain.
    /// Sample coordinates include the canonical flattened-index alias resolution.
    pub fn apply_accepted_height(&mut self, sample_x: i32, sample_y: i32, raw_height: u8) {
        let Some(height_map) = self.height_map.as_mut() else {
            return;
        };
        height_map.set_raw_height(sample_x, sample_y, raw_height);
        self.invalidate_water_bed();
        self.static_lighting_changed();
    }

    /// Resample only affected chunks, including the border used by normals.
    /// A crater is one terrain edit, regardless of its number of vertices.
    pub fn apply_height_patch(&mut self, changes: &[generals_sim::terrain::TerrainHeightChange]) {
        if changes.is_empty() { return; }
        let Some(map) = self.height_map.as_mut() else { return };
        let mut lo = glam::Vec2::splat(f32::INFINITY);
        let mut hi = -lo;
        for c in changes {
            map.set_raw_height(c.sample_x, c.sample_y, c.raw_height);
            let p = glam::Vec2::new(c.playable_x as f32, c.playable_y as f32) * map.scale;
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let pad = glam::Vec2::splat(2. * map.scale);
        lo -= pad;
        hi += pad;
        self.chunk_manager.mark_region_dirty(lo.x, lo.y, hi.x, hi.y);
        self.chunk_manager.refresh_dirty_chunks(map);
        self.chunk_meshes.retain(|id, _| self.chunk_manager.get_chunk(*id)
            .is_some_and(|chunk| !Self::chunk_intersects_xz(chunk, (lo.x, lo.y, hi.x, hi.y))));
        self.draw_area_minimum = None;
        self.invalidate_water_bed();
        self.invalidate_projected_unit_shadow_meshes();
        self.scorches.scorches_in_buffer = 0;
        self.scorch_meshes.clear();
        self.road_system.invalidate_terrain_lighting();
    }

    /// Finish a detached saved-world admission using the canonical restored
    /// grid, without replacing this owner or its authored/factory effects.
    pub fn admit_canonical_height_grid(
        &mut self,
        canonical: &generals_sim::terrain::TerrainHeightMap,
    ) -> Result<(), String> {
        canonical.validate()?;
        let map = self
            .height_map
            .as_mut()
            .ok_or("receiving native terrain is absent")?;
        let (width, height) = canonical.extents();
        let samples = canonical.samples();
        if !canonical.has_height_map()
            || i32::try_from(map.width).ok() != Some(width)
            || i32::try_from(map.height).ok() != Some(height)
            || map.border_size != canonical.border_size()
            || map.heights.len() != samples.len()
        {
            return Err("restored canonical grid differs from receiving native map shape".into());
        }
        for (height, &sample) in map.heights.iter_mut().zip(samples) {
            *height = sample as f32 / crate::terrain::height_map::K_MAX_HEIGHT as f32;
        }
        self.invalidate_water_bed();
        self.static_lighting_changed();
        Ok(())
    }

    /// Observe the actual receiving water-render owner at the save boundary.
    /// W3DTerrainVisual::xfer snapshots m_waterRenderObject, including motion
    /// admitted by native WaveGuide callbacks after logical map configuration.
    pub fn capture_water_state(&self) -> generals_sim::terrain::WaterGridState {
        generals_sim::terrain::WaterGridState {
            enabled: self.water_grid_enabled,
            transform: self.water_grid.transform,
            resolution: self.water_grid.resolution,
            height_clamps: self.water_grid.height_clamps,
            attenuation: self.water_grid.attenuation,
            height_deltas: self
                .water_grid
                .height_deltas
                .iter()
                .map(|(k, v)| (*k, *v))
                .collect(),
            mesh_motion: self
                .water_grid
                .point_motions
                .iter()
                .map(|(k, v)| {
                    (
                        *k,
                        generals_sim::terrain::WaterGridMeshMotion {
                            velocity: v.velocity,
                            status: v.status,
                            // The native producer already stores source UnsignedByte values.
                            preferred_height: v.preferred_height as u8,
                        },
                    )
                })
                .collect(),
        }
    }

    /// Receive a completed logical water value synchronously, in source order.
    pub fn admit_water_state(&mut self, state: &generals_sim::terrain::WaterGridState) {
        self.set_water_grid_height_clamps(state.height_clamps.0, state.height_clamps.1);
        self.set_water_transform_matrix(state.transform);
        self.set_water_grid_resolution(state.resolution.0, state.resolution.1, state.resolution.2);
        self.set_water_attenuation_factors(
            state.attenuation.0,
            state.attenuation.1,
            state.attenuation.2,
            state.attenuation.3,
        );
        self.enable_water_grid(state.enabled);
        self.admit_water_mesh(state);
    }

    /// Map disable changes only enablement, unlike a completed saved water mesh.
    pub fn admit_map_water_configuration(
        &mut self,
        state: &generals_sim::terrain::WaterGridState,
    ) {
        if state.enabled {
            // Original TerrainLogic::enableWaterGrid admits the authored angle and origin.
            self.water_grid.lookup_basis = Some(WaterGridLookupBasis::from_configured_transform(
                state.transform,
            ));
            self.admit_water_state(state);
        } else {
            self.enable_water_grid(false);
        }
    }

    fn admit_water_mesh(&mut self, state: &generals_sim::terrain::WaterGridState) {
        // Presentation receives owned copies of the completed
        // logical mesh. It cannot write the terrain owner back.
        self.water_grid.height_deltas = state
            .height_deltas
            .iter()
            .map(|(key, height)| (*key, *height))
            .collect();
        self.water_grid.point_motions = state
            .mesh_motion
            .iter()
            .map(|(key, motion)| {
                (
                    *key,
                    WaterGridPointMotion {
                        velocity: motion.velocity,
                        preferred_height: motion.preferred_height as f32,
                        status: motion.status,
                    },
                )
            })
            .collect();
        self.overlay.water_grid_dirty = true;
    }

    pub fn scorch_marks(&self) -> &[ScorchMark] {
        self.scorches.marks()
    }

    pub fn scorches_mut(&mut self) -> &mut crate::terrain::scorch_mesh::TerrainScorchBuffer {
        &mut self.scorches
    }

    pub fn add_scorch(&mut self, location: [f32; 3], radius: f32, scorch_type: i32) -> bool {
        self.scorches.add_scorch(location, radius, scorch_type)
    }

    pub fn clear_scorches(&mut self) {
        self.scorches.clear();
        self.scorch_meshes.clear();
    }

    /// C++ `HeightMapRenderObjClass::staticLightingChanged`.
    pub fn static_lighting_changed(&mut self) {
        self.draw_area_minimum = None;
        self.invalidate_projected_unit_shadow_meshes();
        // BaseHeightMap invalidates GPU scorch geometry, retaining logical marks.
        self.scorches.scorches_in_buffer = 0;
        self.scorch_meshes.clear();
        let Some(height_map) = self.height_map.as_ref() else {
            return;
        };
        // W3DView::update forwards a pending full heightmap update to trees.
        self.tree_buffer.do_full_update();
        self.chunk_manager.mark_region_dirty(
            0.0,
            0.0,
            self.config.world_size.0,
            self.config.world_size.1,
        );
        self.chunk_manager.refresh_dirty_chunks(height_map);
        self.chunk_meshes.clear();
        self.road_system.invalidate_terrain_lighting();
    }

    /// C++ `WaterTracksRenderSystem::flush` from the live water record.
    pub fn flush_water_tracks(&mut self) {
        self.flush_water_tracks_inner(None);
    }

    /// The receiving terrain logic selects the original polygon or visual grid.
    pub fn flush_water_tracks_with_regions(&mut self, regions: &generals_sim::terrain::TerrainRegions) {
        self.flush_water_tracks_with_polygons(&regions.water_polygons());
    }

    pub fn flush_water_tracks_with_polygons(&mut self, polygons: &generals_sim::terrain::WaterPolygons) {
        self.flush_water_tracks_inner(Some(polygons));
    }

    pub fn has_water_tracks_to_draw(&self) -> bool {
        self.water_rules.show_soft_water_edge
            && self.water_presentation.transparent_water_depth != 0.0
            && !self.water_tracks.used_handles().is_empty()
    }

    fn flush_water_tracks_inner(&mut self, regions: Option<&generals_sim::terrain::WaterPolygons>) {
        struct SampledWaterHeight<'a> {
            regions: Option<&'a generals_sim::terrain::WaterPolygons>,
            water_y: f32,
            grid: Option<&'a WaterGridCpuState>,
            world_to_grid: std::cell::OnceCell<Mat4>,
        }
        impl crate::terrain::WaterTrackHeightProvider for SampledWaterHeight<'_> {
            fn water_height(&self, x: f32, y: f32) -> f32 {
                let sample_grid = || {
                    let grid = self.grid?;
                    let (cells_x, cells_y, cell_size) = grid.resolution;
                    let require_mesh_bounds = self.regions.is_some();
                    let (gx, gy) = match (require_mesh_bounds, grid.lookup_basis) {
                        (true, Some(basis)) => basis.grid_coordinates(x, y, cell_size),
                        _ => {
                            let local = self
                                .world_to_grid
                                .get_or_init(|| grid.transform.inverse())
                                .transform_point3(Vec3::new(x, y, 0.0));
                            (local.x / cell_size, local.y / cell_size)
                        }
                    };
                    if require_mesh_bounds
                        && (!(0.0..=cells_x - 1.0).contains(&gx)
                            || !(0.0..=cells_y - 1.0).contains(&gy))
                    {
                        return None;
                    }
                    let delta = grid.height_deltas.get(&(gx as i32, gy as i32)).copied();
                    let delta = if require_mesh_bounds {
                        delta.unwrap_or(0.0)
                    } else {
                        delta?
                    };
                    Some(grid.transform.w_axis.z + delta)
                };
                let height = match self.regions {
                    Some(regions) => regions.water_surface_height_with_visual_grid(x, y, sample_grid),
                    None => sample_grid(),
                };
                height.unwrap_or(self.water_y)
            }
        }
        let show_soft = self.water_rules.show_soft_water_edge;
        let transparent_depth = self.water_presentation.transparent_water_depth;
        self.water_tracks
            .set_render_enabled(show_soft, transparent_depth);
        let (cells_x, cells_y, cell_size) = self.water_grid.resolution;
        let use_grid =
            self.water_grid_enabled && cells_x >= 1.0 && cells_y >= 1.0 && cell_size > 0.0;
        let flush = self.water_tracks.flush(&SampledWaterHeight {
            regions,
            water_y: self.water_rules.position[2],
            grid: use_grid.then_some(&self.water_grid),
            world_to_grid: std::cell::OnceCell::new(),
        });
        self.receive_water_track_flush(flush);
    }

    fn receive_water_track_flush(&mut self, flush: crate::terrain::WaterTracksFlush) {
        let previous = &self.last_water_tracks_flush;
        if !self.water_track_meshes.is_empty()
            && bytemuck::cast_slice::<_, u8>(&previous.vertices)
                == bytemuck::cast_slice::<_, u8>(&flush.vertices)
            && previous.indices == flush.indices
            && previous.ranges == flush.ranges
            && self.water_track_meshes.iter().all(|mesh| {
                self.water_named_bind_groups.contains_key(&mesh.texture_name)
            })
        {
            return;
        }
        self.upload_water_track_meshes(&flush);
        self.last_water_tracks_flush = flush;
    }

    fn upload_water_track_meshes(&mut self, flush: &crate::terrain::WaterTracksFlush) {
        let Some(device) = self.device.as_ref().cloned() else {
            self.water_track_meshes.clear();
            self.water_track_index_buffer = None;
            return;
        };
        if flush.vertices.is_empty() || flush.indices.is_empty() {
            self.water_track_meshes.clear();
            self.water_track_index_buffer = None;
            return;
        }
        use crate::terrain::water_tracks::resolved_water_track_texture_name;

        fn gpu_vertex(v: &crate::terrain::water_tracks::WaterTrackVertex) -> WaterGpuVertex {
            let rgba = crate::terrain::unpack_bgra_rgba(v.diffuse);
            WaterGpuVertex {
                position: [v.x, v.z, v.y],
                color: [rgba[0], rgba[1], rgba[2]],
                tex_coords: [v.u1, v.v1],
                alpha: rgba[3],
                packed_c: v.diffuse,
                depth: -1.0,
            }
        }

        let mut meshes = Vec::new();
        let mut gpu_vertices = Vec::with_capacity(flush.vertices.len());
        if flush.ranges.is_empty() {
            gpu_vertices.extend(flush.vertices.iter().map(gpu_vertex));
            let gpu_indices = crate::terrain::triangle_list_from_strip(&flush.indices);
            if !gpu_indices.is_empty() {
                meshes.push(self.upload_water_track_run(
                    &device,
                    resolved_water_track_texture_name(""),
                    &gpu_vertices,
                    &gpu_indices,
                ));
            }
        } else {
            let mut gpu_indices = Vec::with_capacity(flush.indices.len());
            let mut strip = Vec::new();
            // Group consecutive draws of the same resolved texture. Expand
            // each strip independently so neither its winding nor the order of
            // overlapping color and shroud primitives changes.
            for run in flush.ranges.chunk_by(|a, b| {
                resolved_water_track_texture_name(&a.texture_name)
                    == resolved_water_track_texture_name(&b.texture_name)
            }) {
                gpu_vertices.clear();
                gpu_indices.clear();
                for range in run {
                    let end_v = (range.first_vertex + range.vertex_count).min(flush.vertices.len());
                    let end_i = (range.first_index + range.index_count).min(flush.indices.len());
                    if range.first_vertex >= end_v || range.first_index >= end_i {
                        continue;
                    }
                    strip.clear();
                    strip.extend(
                        flush.indices[range.first_index..end_i]
                            .iter()
                            .map(|i| i.saturating_sub(range.first_vertex as u16)),
                    );
                    let base = gpu_vertices.len() as u32;
                    if !crate::terrain::w3d_overlay_mesh::append_triangle_list_from_strip(
                        &mut gpu_indices,
                        &strip,
                        base,
                    ) {
                        continue;
                    }
                    gpu_vertices.extend(
                        flush.vertices[range.first_vertex..end_v]
                            .iter()
                            .map(gpu_vertex),
                    );
                }
                if !gpu_indices.is_empty() {
                    meshes.push(self.upload_water_track_run(
                        &device,
                        resolved_water_track_texture_name(&run[0].texture_name),
                        &gpu_vertices,
                        &gpu_indices,
                    ));
                }
            }
        }
        self.water_track_meshes = meshes;
    }

    fn upload_water_track_run(
        &mut self,
        device: &wgpu::Device,
        texture_name: &str,
        vertices: &[WaterGpuVertex],
        indices: &[u32],
    ) -> GpuWaterPlane {
        self.ensure_named_water_bind_group(device, texture_name);
        // C++ WaterTracksRenderSystem::ReAcquireResources creates one static
        // index buffer. Every wake run starts at local vertex zero, so an
        // exact prefix can share this allocation while vertices animate.
        // Never write an existing index buffer: earlier draws may retain it.
        let index_buffer = if let Some(cached) = self
            .water_track_index_buffer
            .as_ref()
            .filter(|cached| cached.indices.starts_with(indices))
        {
            cached.buffer.clone()
        } else {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Water Tracks Index Buffer"),
                contents: bytemuck::cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            self.water_track_index_buffer = Some(WaterTrackIndexBuffer {
                indices: indices.into(),
                buffer: buffer.clone(),
            });
            buffer
        };
        GpuWaterPlane {
            vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Water Tracks Vertex Buffer"),
                contents: bytemuck::cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            vertex_byte_range: None,
            index_buffer,
            index_count: indices.len() as u32,
            texture_name: texture_name.to_owned(),
            jba: false,
            river: false,
        }
    }

    pub fn water_tracks_mut(&mut self) -> &mut crate::terrain::WaterTracksRenderSystem {
        &mut self.water_tracks
    }

    pub fn last_water_tracks_flush(&self) -> &crate::terrain::WaterTracksFlush {
        &self.last_water_tracks_flush
    }

    pub fn debug_total_chunk_count(&self) -> usize {
        self.chunk_manager.total_chunk_count()
    }

    pub fn debug_pending_visible_chunk_count(&self) -> usize {
        self.chunk_manager.pending_visible_chunk_count()
    }

    pub fn debug_visible_chunk_count(&self) -> usize {
        self.chunk_manager.get_visible_chunks().len()
    }

    pub fn debug_renderable_visible_chunk_count(&self) -> usize {
        self.chunk_manager.renderable_chunk_count()
    }

    /// Any source tile pixel data hydrated? C++ `WorldHeightMap` always has
    /// resident tile textures before `TheRadar->newMap` builds the radar
    /// terrain texture (W3DRadar.cpp:991); the windowed pipeline hydrates them
    /// asynchronously, so the radar paint source must distinguish
    /// not-yet-hydrated (None → radar fallback color) from sampled pixels.
    pub fn has_terrain_source_tiles(&self) -> bool {
        self.source_tiles.iter().any(Option::is_some)
    }

    /// True when at least one source tile is a real Art/Terrain sample (not a stand-in).
    pub fn has_real_source_tiles(&self) -> bool {
        self.source_tiles.iter().enumerate().any(|(index, tile)| {
            tile.is_some()
                && !self
                    .stand_in_source_tiles
                    .get(index)
                    .copied()
                    .unwrap_or(true)
        })
    }

    pub fn load_source_tiles_from_texture_classes(
        &mut self,
        classes: &[TerrainSourceTileClass],
    ) -> TerrainResult<usize> {
        self.load_source_tiles_with_image_source(classes, |visual, class| {
            visual
                .resolve_source_tile_texture_path(&class.name)
                .and_then(|path| visual.open_source_tile_image_cached(&path))
        })
    }

    /// Load source tiles through the receiving content owner's mounted file
    /// reader. Candidate selection and archive precedence stay in the caller's
    /// mount; this method never selects the process-global game filesystem.
    pub fn load_source_tiles_from_texture_classes_with_reader(
        &mut self,
        classes: &[TerrainSourceTileClass],
        read_virtual_file: impl Fn(&str) -> Option<Vec<u8>> + Sync,
    ) -> TerrainResult<usize> {
        self.admit_source_tile_classes(classes);

        type DecodedTerrainImage = (std::sync::Arc<image::DynamicImage>, image::RgbaImage);
        type ClassDecode = (usize, String, DecodedTerrainImage);

        let decode_image = |path: &str, bytes: &[u8]| {
            TerrainTextures::decode_image_from_bytes(path, bytes).map(|image| {
                let rgba = image.to_rgba8();
                (std::sync::Arc::new(image), rgba)
            })
        };
        // Candidate chains are ordered only within one class: a later fallback
        // may be read solely after every earlier candidate is absent or fails
        // decode. Independent class chains carry no cross-class ordering, so
        // their reads and CPU decodes fan out. The reader is `Sync` and must
        // preserve the owning mount's precedence under concurrent calls.
        let candidate_plans: Vec<Vec<String>> = classes
            .iter()
            .map(|class| self.source_tile_texture_candidates(&class.name))
            .collect();
        let read_decode = |(index, candidates): (usize, &Vec<String>)| -> Option<ClassDecode> {
            for path in candidates {
                let Some(bytes) = read_virtual_file(path) else {
                    continue;
                };
                if let Some(image) = decode_image(path, &bytes) {
                    return Some((index, path.clone(), image));
                }
            }
            None
        };

        #[cfg(not(target_arch = "wasm32"))]
        let decoded: Vec<Option<ClassDecode>> = candidate_plans
            .par_iter()
            .enumerate()
            .map(|plan| read_decode(plan))
            .collect();

        #[cfg(target_arch = "wasm32")]
        let decoded: Vec<Option<ClassDecode>> = candidate_plans
            .iter()
            .enumerate()
            .map(|plan| read_decode(plan))
            .collect();

        let mut resolved: Vec<Option<(String, std::sync::Arc<image::DynamicImage>, image::RgbaImage)>>
            = Vec::new();
        resolved.resize_with(classes.len(), || None);
        for outcome in decoded {
            if let Some((class_index, candidate, image)) = outcome {
                resolved[class_index] = Some((candidate, image.0, image.1));
            }
        }

        let mut loaded = 0;
        let mut ids = Vec::new();
        for (class_index, class) in classes.iter().enumerate() {
            if let Some((path, image, rgba)) = resolved[class_index].take() {
                loaded += self.load_source_tiles_for_class_with_image(class, Some(rgba))?;
                ids.push(self.texture_system.register_decoded_texture(&class.name, &path, image));
            } else {
                loaded += self.load_source_tiles_for_class_with_image(class, None)?;
            }
        }
        if !ids.is_empty() {
            self.build_rules_from_textures(&ids);
        }
        Ok(loaded)
    }

    fn admit_source_tile_classes(&mut self, classes: &[TerrainSourceTileClass]) {
        self.ranked_source_tile_classes = None;
        if self.source_tile_classes == classes {
            return;
        }
        self.source_tile_classes = classes.to_vec();
        // Each signed tile index reserves two low orientation bits. Build the
        // bounded material table once, preserving C++ first matching class.
        use crate::terrain::scorch_mesh::ImpactSurface;
        const TILES: usize = (i16::MAX as usize >> 2) + 1;
        self.source_surfaces.clear();
        for class in classes.iter().rev() {
            let Ok(first) = usize::try_from(class.first_tile) else { continue };
            if first >= TILES || class.num_tiles <= 0 { continue; }
            let end = (first + class.num_tiles as usize).min(TILES);
            if self.source_surfaces.len() < end {
                self.source_surfaces.resize(end, ImpactSurface::Soil);
            }
            self.source_surfaces[first..end].fill(ImpactSurface::from_tile(&class.name));
        }
        self.source_class_texture_revision = None;
        self.stable_texture_ids_cache = None;
        self.extra_blend_upload_key = None;
        // A new class mapping can change which cliff controls a cell's
        // diagonal even when all height samples and caster poses are unchanged.
        self.chunk_meshes.clear();
        self.chunk_texture_bindings.clear();
        self.terrain_material_bind_groups.clear();
        self.scorches.scorches_in_buffer = 0;
        self.scorch_meshes.clear();
        self.invalidate_projected_unit_shadow_meshes();
    }

    fn load_source_tiles_with_image_source(
        &mut self,
        classes: &[TerrainSourceTileClass],
        mut resolve_image: impl FnMut(&mut Self, &TerrainSourceTileClass) -> Option<image::DynamicImage>,
    ) -> TerrainResult<usize> {
        self.admit_source_tile_classes(classes);

        // Unique class art only. Resolution planning stays on this thread
        // (decoded-cache peeks borrow `self`, path probes hit the
        // application-scoped resolution cache); the byte reads then fan out
        // per class — each class's ordered fallback chain is independent —
        // and CPU TGA decode fans out after (C++ loads lazily and caches
        // TextureClass by name).
        let mut seen = std::collections::HashSet::new();
        let mut unique_classes: Vec<&TerrainSourceTileClass> = Vec::new();
        for class in classes {
            if seen.insert(class.name.to_ascii_lowercase()) {
                unique_classes.push(class);
            }
        }
        let plans: Vec<TileClassReadPlan> = unique_classes
            .iter()
            .map(|class| {
                let mut decoded = std::collections::HashSet::new();
                let mut candidates = Vec::new();
                for candidate in self.source_tile_texture_candidates(&class.name) {
                    let key = candidate.replace('\\', "/");
                    if self.texture_system.peek_decoded_image(&key).is_some() {
                        decoded.insert(key.clone());
                    }
                    candidates.push((candidate, key));
                }
                // The resolved path is invariant across the candidate loop;
                // hoisting it preserves the exact per-candidate priority order
                // while probing once per class instead of once per candidate.
                let resolved_path = self
                    .resolve_source_tile_texture_path(&class.name)
                    .map(|path| {
                        let path_key = path.to_string_lossy().replace('\\', "/");
                        if self.texture_system.peek_decoded_image(&path_key).is_some() {
                            decoded.insert(path_key.clone());
                        }
                        (path, path_key)
                    });
                TileClassReadPlan {
                    candidates,
                    decoded,
                    resolved_path,
                }
            })
            .collect();

        let services = game_engine::common::common_services::try_common_services();
        let outcomes: Vec<TileClassReadOutcome> = plans
            .par_iter()
            .map(|plan| match &services {
                Some(services) => game_engine::common::common_services::with_common_services(
                    services,
                    || execute_tile_class_read_plan(plan),
                ),
                None => execute_tile_class_read_plan(plan),
            })
            .collect();

        let mut pending_bytes: Vec<(String, Vec<u8>)> = Vec::new();
        for (&class, outcome) in unique_classes.iter().zip(outcomes) {
            match outcome {
                TileClassReadOutcome::Bytes(key, bytes) => pending_bytes.push((key, bytes)),
                TileClassReadOutcome::AlreadyResolved => {}
                TileClassReadOutcome::Unresolved => {
                    let _ = resolve_image(self, class);
                }
            }
        }
        if !pending_bytes.is_empty() {
            let decoded: Vec<(String, Option<std::sync::Arc<image::DynamicImage>>)> = pending_bytes
                .into_par_iter()
                .map(|(key, bytes)| {
                    let image = TerrainTextures::decode_image_from_bytes(&key, &bytes)
                        .map(std::sync::Arc::new);
                    (key, image)
                })
                .collect();
            for (key, image) in decoded {
                if let Some(image) = image {
                    self.texture_system.insert_decoded_image(&key, image);
                }
            }
        }

        let mut loaded = 0usize;
        for class in classes {
            let image = resolve_image(self, class).map(|image| image.to_rgba8());
            loaded += self.load_source_tiles_for_class_with_image(class, image)?;
        }
        self.bind_source_tile_classes_as_slots();
        Ok(loaded)
    }

    fn bind_source_tile_classes_as_slots(&mut self) {
        let classes = self.source_tile_classes.clone();
        let mut ids = Vec::new();
        for class in &classes {
            let Some(path) = self.resolve_source_tile_texture_path(&class.name) else {
                continue;
            };
            let Some(path_str) = path.to_str() else {
                continue;
            };
            if let Ok(new_ids) = self.texture_system.load_textures(&[path_str]) {
                ids.extend(new_ids);
            }
        }
        if !ids.is_empty() {
            self.build_rules_from_textures(&ids);
        }
    }
    pub fn debug_dirty_chunk_count(&self) -> usize {
        self.chunk_manager.dirty_chunk_count()
    }

    pub fn debug_clear_dirty_chunks(&mut self) {
        self.chunk_manager.clear_dirty_flags_for_diagnostics();
    }

    pub fn debug_roads_need_terrain_normal_reprojection(&self) -> bool {
        self.road_system.needs_terrain_normal_reprojection()
    }

    pub fn debug_set_source_tile(&mut self, index: usize, tile: TileData) {
        if index >= self.source_tiles.len() {
            self.source_tiles.resize_with(index + 1, || None);
        }
        self.source_tiles[index] = Some(tile);
    }

    fn load_source_tiles_for_class_with_image(
        &mut self,
        class: &TerrainSourceTileClass,
        resolved_image: Option<image::RgbaImage>,
    ) -> TerrainResult<usize> {
        let first_tile = match usize::try_from(class.first_tile) {
            Ok(value) => value,
            Err(_) => return Ok(0),
        };
        let num_tiles = match usize::try_from(class.num_tiles) {
            Ok(value) if value > 0 => value,
            _ => return Ok(0),
        };
        // C++ reads tile textures from the mounted art archives; this install
        // may not carry every Art/Terrain TGA. The terrain renderer uses a
        // deterministic stand-in color for a missing material slot.
        let (image_width, image_height, available_tiles) = match resolved_image.as_ref() {
            Some(image) => {
                let w = image.width() as usize;
                let h = image.height() as usize;
                if w < 64 || h < 64 {
                    return Ok(0);
                }
                (w, h, (w / 64).saturating_mul(h / 64))
            }
            None => (64, 64, num_tiles),
        };
        let read_tiles = num_tiles.min(available_tiles);
        let rows = Self::source_tile_square_width(read_tiles, class.width);
        if rows == 0 {
            return Ok(0);
        }

        let needed_len = first_tile.saturating_add(rows.saturating_mul(rows));
        if needed_len > self.source_tiles.len() {
            self.source_tiles.resize_with(needed_len, || None);
        }

        if self.stand_in_source_tiles.len() < self.source_tiles.len() {
            self.stand_in_source_tiles
                .resize(self.source_tiles.len(), false);
        }

        // Tile extraction and mip generation are independent per 64x64 tile.
        // Build them in parallel but commit them serially in the original
        // row-major order, preserving exact source_tiles indices and the C++
        // tile_location_in_texture lattice.
        let tile_count = rows.saturating_mul(rows);
        let tiles: Vec<TileData> = (0..tile_count)
            .into_par_iter()
            .map(|ordinal| {
                let tile_row = ordinal / rows;
                let tile_col = ordinal % rows;
                let mut tile = TileData::new();
                if let Some(image) = resolved_image.as_ref() {
                    let image_width = image.width() as usize;
                    let pixels = image.as_raw();
                    for y in 0..64usize {
                        let src_row = (tile_row * 64 + y) * image_width + tile_col * 64;
                        let src_start = src_row * 4;
                        let src_end = src_start + 64 * 4;
                        let dst_start = y * 64 * 4;
                        for (src, dst) in pixels[src_start..src_end]
                            .chunks_exact(4)
                            .zip(tile.data[dst_start..dst_start + 64 * 4].chunks_exact_mut(4))
                        {
                            dst[0] = src[2];
                            dst[1] = src[1];
                            dst[2] = src[0];
                            dst[3] = src[3];
                        }
                    }
                } else {
                    // Flagged so the radar paint source reports "no art"
                    // (C++ getSourceTile null path) instead of sampling the
                    // hash placeholder as a terrain color.
                    let mut hash = 2166136261u32 ^ ordinal as u32;
                    for byte in class.name.bytes() {
                        hash = hash.wrapping_mul(16777619) ^ u32::from(byte);
                    }
                    let [blue, green, red, _] = hash.to_le_bytes();
                    for pixel in tile.data.chunks_exact_mut(4) {
                        pixel.copy_from_slice(&[blue, green, red, u8::MAX]);
                    }
                }
                tile.tile_location_in_texture = ((tile_col * 64) as i32, (tile_row * 64) as i32);
                tile.update_mips();
                tile
            })
            .collect();

        let count = tiles.len();
        let has_real_image = resolved_image.is_some();
        for (ordinal, tile) in tiles.into_iter().enumerate() {
            self.stand_in_source_tiles[first_tile + ordinal] = !has_real_image;
            self.source_tiles[first_tile + ordinal] = Some(tile);
        }

        Ok(count)
    }

    fn source_tile_square_width(num_tiles: usize, class_width: i32) -> usize {
        if let Ok(width) = usize::try_from(class_width) {
            if width > 0 && width <= 10 && num_tiles >= width.saturating_mul(width) {
                return width;
            }
        }
        for width in (1usize..=10).rev() {
            if num_tiles >= width.saturating_mul(width) {
                return width;
            }
        }
        0
    }

    fn source_tile_texture_candidates(&self, class_name: &str) -> Vec<String> {
        // Map tile-texture class names are extension-less (e.g.
        // "GrassMediumType22"); the on-disk / BIG-archive assets are
        // `Art/Terrain/<name>.tga`. C++ WorldHeightMap loads tile textures
        // with the explicit `.tga` name (WorldHeightMap.cpp
        // `m_tileSourceTextures` ← `name + ".tga"`), so candidates must carry
        // the extension or the game-FS resolver returns no candidate at all.
        let with_ext = |name: &str| {
            let name = name.trim();
            if name.is_empty() {
                return name.to_string();
            }
            if Path::new(name).extension().is_some() {
                name.to_string()
            } else {
                format!("{name}.tga")
            }
        };

        let mut candidates = Vec::new();
        {
            let guard = self.terrain_definitions.catalog();
            let key = AsciiString::from(class_name);
            if let Some(terrain) = guard.find_terrain(&key) {
                let texture = terrain.texture_name.as_str().trim();
                if !texture.is_empty() {
                    candidates.push(format!("{TERRAIN_TGA_DIR_PATH}{}", with_ext(texture)));
                    candidates.push(with_ext(texture));
                }
            }
        }
        // C++ WorldHeightMap::readTexClass always opens under
        // TERRAIN_TGA_DIR_PATH even when TheTerrainTypes has no match
        // (#ifdef LOAD_TEST_ASSETS opens the bare class name as a fallback).
        // ZH-only TerrainZH.big lacks ground tiles; base Generals Terrain.big
        // holds TMSnow/TLCliff/TXRock — those paths must be tried every time.
        let class_file = with_ext(class_name);
        candidates.push(format!("{TERRAIN_TGA_DIR_PATH}{class_file}"));
        candidates.push(class_file);
        candidates
    }

    fn resolve_source_tile_texture_path(&self, class_name: &str) -> Option<PathBuf> {
        for candidate in self.source_tile_texture_candidates(class_name) {
            let path = Path::new(&candidate);
            if path.is_file() {
                return Some(path.to_path_buf());
            }
            if let Some(path) = TerrainTextures::resolve_texture_path(&candidate) {
                return Some(path);
            }
        }
        None
    }

    /// Open a tile texture by disk path, falling back to the game file
    /// system: `resolve_texture_path` hands back a *virtual* path for
    /// BIG-backed art (`Art/Terrain/*.tga` inside `TerrainZH.big`), which
    /// `image::open` cannot read on its own. Cached on `texture_system`.
    fn open_source_tile_image_cached(&mut self, path: &Path) -> Option<image::DynamicImage> {
        let key = path.to_string_lossy().replace('\\', "/");
        if path.is_file() {
            let bytes = std::fs::read(path).ok()?;
            return self
                .texture_system
                .get_or_decode_image_bytes(key.as_ref(), &bytes)
                .map(|image| (*image).clone());
        }
        self.texture_system
            .get_or_decode_image(key.as_ref())
            .map(|image| (*image).clone())
    }
}
