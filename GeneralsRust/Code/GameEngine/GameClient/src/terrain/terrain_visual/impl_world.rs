// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

impl TerrainVisualImpl {
    /// Admit the receiving world's GameData before installing its map.
    pub fn set_use_3way_terrain_blends(&mut self, value: i32) {
        self.use_3way_terrain_blends = value;
    }

    /// Load terrain heightmap from file
    pub fn load_heightmap(&mut self, path: &str) -> TerrainResult<()> {
        self.load_heightmap_with_world_size(path, None)
    }

    /// Load a standalone heightmap and its loose water-track companion.
    pub fn load_heightmap_from_data(
        &mut self,
        heightmap: HeightMap,
        source_hint: Option<&Path>,
        world_size: Option<(f32, f32)>,
    ) -> TerrainResult<()> {
        self.load_heightmap_from_data_inner(heightmap, source_hint, world_size, true)
    }

    /// Install the receiving map geometry. The map loader supplies water tracks
    /// from the selected map file through its own filesystem.
    pub fn load_receiving_map_heightmap(
        &mut self,
        heightmap: HeightMap,
        source_hint: Option<&Path>,
        world_size: Option<(f32, f32)>,
    ) -> TerrainResult<()> {
        self.load_heightmap_from_data_inner(heightmap, source_hint, world_size, false)
    }

    fn load_heightmap_from_data_inner(
        &mut self,
        mut heightmap: HeightMap,
        source_hint: Option<&Path>,
        world_size: Option<(f32, f32)>,
        load_loose_water_tracks: bool,
    ) -> TerrainResult<()> {
        if heightmap.width == 0 || heightmap.height == 0 {
            return Err(TerrainError::HeightmapError(
                "Runtime heightmap has invalid dimensions".to_string(),
            ));
        }
        if heightmap.heights.len()
            != (heightmap.width as usize).saturating_mul(heightmap.height as usize)
        {
            return Err(TerrainError::HeightmapError(
                "Runtime heightmap sample count does not match dimensions".to_string(),
            ));
        }
        if self.use_3way_terrain_blends == 0 {
            heightmap.extra_blend_tile_ndxes.fill(0);
            for tile in heightmap.blended_tiles.iter_mut().skip(1) {
                tile.inverted &= !crate::terrain::textures::FLIPPED_MASK;
            }
        }


        self.filename = source_hint
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<runtime_heightmap>".to_string());
        self.ensure_terrain_definitions(source_hint)?;
        if self.texture_rules.is_empty() {
            self.ensure_default_textures();
        }

        // C++ MapObject.h: MAP_XY_FACTOR = 10 is the cell size.
        // Playable world_size / (full_grid-1) is not that scale — Alpine
        // playable 1750 / 314 ≈ 5.6–6.4 and left border_size at 0.
        // Live pipeline always passes world_size; tests pass None and keep
        // the caller's HeightMap::new scale/border.
        if world_size.is_some() {
            apply_cpp_visual_heightmap_scale(&mut heightmap);
        }

        self.install_heightmap(heightmap, world_size, load_loose_water_tracks)
    }

    /// Only completed map and save transitions invalidate presentation inputs.
    /// The next observation may have the same tick and entirely different actors.
    pub(super) fn clear_surface_inputs(&mut self) {
        self.clear_surface_motion();
        if let Some(gpu) = &mut self.projected_shadow_gpu {
            gpu.footprints = Footprints::default();
            gpu.geometry_draw_window = None;
        }
        self.admit_coastal_rocks([]);
        self.admit_dynamic_lights(&[]);
    }

    fn install_heightmap(
        &mut self,
        heightmap: HeightMap,
        world_size: Option<(f32, f32)>,
        load_loose_water_tracks: bool,
    ) -> TerrainResult<()> {
        self.config.heightmap_resolution = (heightmap.width, heightmap.height);
        self.config.world_size = world_size.unwrap_or((
            heightmap.width as f32 * heightmap.scale,
            heightmap.height as f32 * heightmap.scale,
        ));
        self.chunk_manager.set_config(self.config.clone());
        self.chunk_manager
            .load_heightmap(&heightmap, &self.config)?;
        self.clear_surface_inputs();
        self.clear_shroud_overlay();
        self.height_map = Some(heightmap);
        self.refresh_road_impact_surfaces();
        self.invalidate_water_bed();
        self.rebuild_extra_blend_gpu_state();
        self.scorches.scorches_in_buffer = 0;
        self.overlay_gpu_meshes_dirty = true;
        self.ranked_source_tile_classes = None;
        self.reset_draw_area_state();
        self.upload_extra_blend_overlay();
        self.apply_tree_world_bounds();
        if load_loose_water_tracks {
            self.load_water_tracks_from_map();
        }
        self.rebuild_shoreline();
        self.overlay.overlays_dirty = true;
        self.overlay.water_grid_dirty = true;
        Ok(())
    }

    pub fn load_heightmap_with_world_size(
        &mut self,
        path: &str,
        world_size: Option<(f32, f32)>,
    ) -> TerrainResult<()> {
        log::info!("Loading terrain heightmap: {}", path);
        self.filename = path.to_string();
        self.ensure_terrain_definitions(Some(Path::new(path)))?;
        if self.texture_rules.is_empty() {
            self.ensure_default_textures();
        }

        // Load heightmap using the appropriate loader based on file extension
        let mut heightmap = if path.ends_with(".hmp") {
            HeightMap::load_hmp(path)?
        } else if path.ends_with(".tga") {
            HeightMap::load_tga(path)?
        } else if path.ends_with(".raw") {
            HeightMap::load_raw(path)?
        } else {
            return Err(TerrainError::HeightmapError(format!(
                "Unsupported heightmap format: {}",
                path
            )));
        };

        // C++ MapObject.h MAP_XY_FACTOR=10. File loaders leave scale=1 /
        // border=0; never derive playable_world/(full_grid-1) (~6.4).
        apply_cpp_visual_heightmap_scale(&mut heightmap);

        self.install_heightmap(heightmap, world_size, true)?;
        log::info!("Terrain heightmap loaded successfully");
        Ok(())
    }

    /// Load terrain textures
    pub fn load_textures(&mut self, texture_paths: &[&str]) -> TerrainResult<()> {
        self.ensure_terrain_definitions(None)?;
        let normalized_paths: Vec<String> = texture_paths
            .iter()
            .filter_map(|path| Self::normalize_terrain_texture_path(path))
            .collect();
        let normalized_refs: Vec<&str> = normalized_paths.iter().map(String::as_str).collect();
        let ids = self.texture_system.load_textures(&normalized_refs)?;

        if ids.is_empty() {
            if self.texture_rules.is_empty() {
                self.ensure_default_textures();
            }
            return Ok(());
        }

        self.build_rules_from_textures(&ids);
        Ok(())
    }

    /// Update seismic simulations
    pub fn update_seismic_simulations(&mut self) {
        let mut active_simulations = Vec::new();
        let simulations = std::mem::take(&mut self.seismic_simulations);
        if !simulations.is_empty() {
            self.invalidate_water_bed();
        }
        for mut simulation in simulations {
            simulation.life += 1;

            // Apply seismic effects to terrain
            if let Some(heightmap) = self.height_map.as_mut() {
                self.draw_area_minimum = None;
                let chunk_manager = &mut self.chunk_manager;
                Self::apply_seismic_effect(chunk_manager, &simulation, heightmap);
            }

            // Keep simulation if it's still active
            if simulation.life < 15 {
                active_simulations.push(simulation);
            }
        }

        self.seismic_simulations = active_simulations;
        if !self.seismic_simulations.is_empty() {
            self.invalidate_projected_unit_shadow_meshes();
            self.scorches.scorches_in_buffer = 0;
            self.overlay_gpu_meshes_dirty = true;
        }
    }

    /// Apply seismic effect to heightmap
    fn apply_seismic_effect(
        chunk_manager: &mut ChunkManager,
        simulation: &SeismicSimulationNode,
        heightmap: &mut HeightMap,
    ) {
        let center_x = simulation.center.x;
        let center_z = simulation.center.z;
        let radius = simulation.radius;
        let magnitude = simulation.magnitude;

        if simulation.life == 0 || simulation.life >= 15 {
            return;
        }

        let effect_magnitude = magnitude / simulation.life as f32;

        // A sample rejected on either axis cannot enter the dome.
        let columns = seismic_sample_range(heightmap.width as i32, heightmap.scale, center_x, radius);
        let rows = seismic_sample_range(heightmap.height as i32, heightmap.scale, center_z, radius);
        for y in rows {
            let dz = y as f32 * heightmap.scale - center_z;
            let dz_squared = dz * dz;
            for x in columns.clone() {
                let dx = x as f32 * heightmap.scale - center_x;
                let distance = (dx * dx + dz_squared).sqrt();

                if distance < radius {
                    let distance_factor = (1.0 - distance / radius).max(0.0);
                    let height_offset = effect_magnitude
                        * distance_factor
                        * (std::f32::consts::PI * distance / radius / 2.0).cos();

                    // Modify heightmap
                    let index = (y as u32 * heightmap.width + x as u32) as usize;
                    if index < heightmap.heights.len() {
                        heightmap.heights[index] += height_offset;
                        heightmap.heights[index] =
                            heightmap.heights[index].clamp(0.0, heightmap.max_height);
                    }
                }
            }
        }

        // Mark affected chunks as dirty
        chunk_manager.mark_region_dirty(
            simulation.region.0.x,
            simulation.region.0.z,
            simulation.region.1.x,
            simulation.region.1.z,
        );
        chunk_manager.refresh_dirty_chunks(heightmap);
    }

    /// Add seismic simulation
    pub fn add_seismic_simulation(&mut self, simulation: SeismicSimulationNode) {
        self.seismic_simulations.push(simulation);
    }

    /// Get terrain color at position
    pub fn get_terrain_color_at(&self, x: f32, y: f32) -> Result<[f32; 3], TerrainError> {
        if let Some(height_map) = self.height_map.as_ref() {
            return Ok(height_map.get_terrain_color_at_world(x, y, &self.source_tiles));
        }

        self.texture_system.sample_color_at(x, y)
    }

    /// `TheTerrainVisual->getTerrainColorAt` restricted to REAL tile art
    /// (C++ `W3DRadar::buildTerrainTexture` → `WorldHeightMap::
    /// getTerrainColorAt`, WorldHeightMap.cpp:2347-2356: a null
    /// `getSourceTile` leaves the color unset). Stand-in (missing-art)
    /// tiles report `None` so the radar software path shades its fallback
    /// base color instead of sampling the hash placeholder as terrain.
    pub fn radar_terrain_color_at(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        let height_map = self.height_map.as_ref()?;
        let tile_ndx = height_map.tile_ndx_at_world(x, y)?;
        if self
            .stand_in_source_tiles
            .get(tile_ndx)
            .copied()
            .unwrap_or(true)
        {
            return None;
        }
        let tile = self.source_tiles.get(tile_ndx)?.as_ref()?;
        let pixel = tile.get_rgb_data_for_width(1);
        if pixel.len() < 3 {
            return None;
        }
        Some([
            pixel[2] as f32 / 255.0,
            pixel[1] as f32 / 255.0,
            pixel[0] as f32 / 255.0,
        ])
    }

    /// Get terrain tile type at position
    pub fn get_terrain_tile(&self, x: f32, y: f32) -> Result<u32, TerrainError> {
        if let Some(height_map) = self.height_map.as_ref() {
            Ok(height_map.get_packed_terrain_tile_at_world(x, y))
        } else {
            self.texture_system.get_terrain_type_at(x, y)
        }
    }

    /// Ray-terrain intersection
    pub fn intersect_terrain(&self, ray_start: Vec3, ray_end: Vec3) -> Option<Vec3> {
        if let Some(ref heightmap) = self.height_map {
            heightmap.intersect_ray(ray_start, ray_end)
        } else {
            None
        }
    }

    /// Enable/disable water grid
    pub fn enable_water_grid(&mut self, enable: bool) {
        self.water_grid_enabled = enable;
        self.water_system.set_enabled(enable);
        self.overlay.water_grid_dirty = true;
        self.overlay.overlays_dirty = true;
    }

    /// Current C++ water-grid enabled flag.
    pub fn water_grid_enabled(&self) -> bool {
        self.water_grid_enabled
    }

    /// CPU water-grid state.
    pub fn water_grid_state(&self) -> &WaterGridCpuState {
        &self.water_grid
    }

    /// C++ `setWaterGridHeightClamps`.
    pub fn set_water_grid_height_clamps(&mut self, low: f32, high: f32) {
        self.water_grid.height_clamps = (low, high);
    }

    /// C++ `setWaterAttenuationFactors`.
    pub fn set_water_attenuation_factors(&mut self, a: f32, b: f32, c: f32, range: f32) {
        self.water_grid.attenuation = (a, b, c, range);
    }

    /// C++ `setWaterTransform(angle, x, y, z)`.
    pub fn set_water_transform(&mut self, angle: f32, x: f32, y: f32, z: f32) {
        let transform = Mat4::from_translation(Vec3::new(x, y, z)) * Mat4::from_rotation_z(angle);
        self.water_grid.transform = transform;
        self.water_grid.lookup_basis = Some(WaterGridLookupBasis::from_configured_transform(transform));
    }

    /// C++ `setWaterTransform(Matrix3D*)` changes the render transform alone.
    pub fn set_water_transform_matrix(&mut self, transform: Mat4) {
        self.water_grid.transform = transform;
    }

    /// C++ `getWaterTransform`.
    pub fn water_transform(&self) -> Mat4 {
        self.water_grid.transform
    }

    /// C++ `setWaterGridResolution`.
    pub fn set_water_grid_resolution(
        &mut self,
        grid_cells_x: f32,
        grid_cells_y: f32,
        cell_size: f32,
    ) {
        let old_resolution = self.water_grid.resolution;
        let cell_size = cell_size.max(f32::EPSILON);
        self.water_grid.resolution.2 = cell_size;
        // C++ W3DWater.cpp compares `m_gridCellsY != m_gridCellsY`, so y-only
        // resolution changes do not reallocate or update the stored y count.
        if old_resolution.0 != grid_cells_x {
            self.water_grid.resolution.0 = grid_cells_x;
            self.water_grid.resolution.1 = grid_cells_y;
            self.water_grid.height_deltas.clear();
            self.water_grid.point_motions.clear();
            self.water_grid.velocity_events.clear();
        }
    }

    /// C++ `getWaterGridResolution`.
    pub fn water_grid_resolution(&self) -> (f32, f32, f32) {
        self.water_grid.resolution
    }

    /// C++ `changeWaterHeight`.
    pub fn change_water_height(&mut self, world_x: f32, world_y: f32, delta: f32) -> bool {
        let Some((grid_x, grid_y)) = self.water_grid_space(world_x, world_y) else {
            return false;
        };
        let (grid_cells_x, grid_cells_y, cell_size) = self.water_grid.resolution;
        let (att0, att1, att2, range) = self.water_grid.attenuation;
        let range = range / cell_size;
        let min_x = (grid_x - range).floor().max(0.0) as i32;
        let max_x = (grid_x + range).ceil().min(grid_cells_x) as i32;
        let min_y = (grid_y - range).floor().max(0.0) as i32;
        let max_y = (grid_y + range).ceil().min(grid_cells_y) as i32;
        let (min_height, max_height) = self.water_grid.height_clamps;

        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let distance = ((grid_x - x as f32).powi(2) + (grid_y - y as f32).powi(2)).sqrt();
                let denominator = att0 + att1 * distance + distance * distance * att2;
                if denominator == 0.0 {
                    continue;
                }
                let old_height = self
                    .water_grid
                    .height_deltas
                    .get(&(x, y))
                    .copied()
                    .unwrap_or(0.0);
                let new_height = (old_height + delta / denominator).clamp(min_height, max_height);
                self.water_grid.height_deltas.insert((x, y), new_height);
            }
        }
        true
    }

    /// C++ `addWaterVelocity`.
    pub fn add_water_velocity(
        &mut self,
        world_x: f32,
        world_y: f32,
        velocity: f32,
        preferred_height: f32,
    ) {
        if !self.water_grid_enabled {
            return;
        }
        let Some((grid_x, grid_y)) = self.water_grid_space(world_x, world_y) else {
            return;
        };
        let (grid_cells_x, grid_cells_y, cell_size) = self.water_grid.resolution;
        let range = self.water_grid.attenuation.3 / cell_size;
        let min_x = (grid_x - range).floor().max(0.0) as i32;
        let max_x = (grid_x + range).ceil().min(grid_cells_x) as i32;
        let min_y = (grid_y - range).floor().max(0.0) as i32;
        let max_y = (grid_y + range).ceil().min(grid_cells_y) as i32;

        // C++ stores preferredHeight in an UnsignedByte field
        // (W3DWater.h:164 WaterMeshData), so the Real argument truncates.
        let preferred_height = preferred_height.trunc().clamp(0.0, 255.0);
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let motion =
                    self.water_grid
                        .point_motions
                        .entry((x, y))
                        .or_insert(WaterGridPointMotion {
                            velocity: 0.0,
                            preferred_height,
                            status: 0,
                        });
                motion.preferred_height = preferred_height;
                motion.velocity += velocity;
                motion.status |= 0x01;
            }
        }

        self.water_grid
            .velocity_events
            .push(WaterGridVelocityEvent {
                world_x,
                world_y,
                velocity,
                preferred_height,
            });
    }

    /// C++ `getWaterGridHeight`.
    pub fn get_water_grid_height(&self, world_x: f32, world_y: f32) -> Option<f32> {
        if !self.water_grid_enabled {
            return None;
        }
        let (grid_x, grid_y) = self.water_grid_indices(world_x, world_y)?;
        let base_height = self.water_grid.transform.w_axis.z;
        Some(
            base_height
                + self
                    .water_grid
                    .height_deltas
                    .get(&(grid_x, grid_y))
                    .copied()
                    .unwrap_or(0.0),
        )
    }

    fn water_grid_space(&self, world_x: f32, world_y: f32) -> Option<(f32, f32)> {
        let (grid_cells_x, grid_cells_y, cell_size) = self.water_grid.resolution;
        if grid_cells_x < 1.0 || grid_cells_y < 1.0 || cell_size <= 0.0 {
            return None;
        }
        let local = self
            .water_grid
            .transform
            .inverse()
            .transform_point3(Vec3::new(world_x, world_y, 0.0));
        let grid_x = local.x / cell_size;
        let grid_y = local.y / cell_size;
        if grid_x < 0.0
            || grid_y < 0.0
            || grid_x > grid_cells_x - 1.0
            || grid_y > grid_cells_y - 1.0
        {
            return None;
        }
        Some((grid_x, grid_y))
    }

    fn water_grid_indices(&self, world_x: f32, world_y: f32) -> Option<(i32, i32)> {
        let (grid_x, grid_y) = self.water_grid_space(world_x, world_y)?;
        Some((grid_x as i32, grid_y as i32))
    }

    /// Current C++ terrain bib records.
    pub fn terrain_bibs(&self) -> &[TerrainBibRecord] {
        &self.terrain_bibs
    }

    /// Current C++ terrain prop records.
    pub fn terrain_props(&self) -> &[TerrainPropRecord] {
        &self.terrain_props
    }

    /// Current C++ construction tree/prop removal requests.
    pub fn construction_removals(&self) -> &[TerrainConstructionRemoval] {
        &self.construction_removals
    }

    /// C++ terrain-track render object system owned by `W3DTerrainVisual`.
    pub fn terrain_tracks(&self) -> &TerrainTracksRenderObjClassSystem {
        &self.terrain_tracks
    }

    /// Mutable access for callers that bind and append track marks.
    pub fn terrain_tracks_mut(&mut self) -> &mut TerrainTracksRenderObjClassSystem {
        &mut self.terrain_tracks
    }

    pub fn receives_terrain_track(
        &self,
        binding: &generals_presentation::draw::NativeTerrainTrackBinding,
    ) -> bool {
        self.terrain_tracks.receives_track(binding)
    }

    pub fn has_receiving_tracks(&self) -> bool {
        self.terrain_tracks.has_receiving_tracks()
    }

    pub fn track_mark_admission_enabled(&self) -> bool {
        self.height_map.is_some() && self.terrain_tracks.config().make_track_marks
    }

    pub fn retire_terrain_track(
        &mut self,
        binding: &generals_presentation::draw::NativeTerrainTrackBinding,
    ) -> bool {
        self.terrain_tracks.retire_receiving_track(binding)
    }

    pub fn retire_terrain_tracks_after_drawable_reset(&mut self) {
        self.terrain_tracks.retire_receiving_tracks_after_drawable_reset();
    }

    pub(crate) fn apply_receiving_track_motion(
        &mut self,
        binding: &generals_presentation::draw::NativeTerrainTrackBinding,
        logic: &gamelogic::terrain::TerrainLogic,
        position: Vec3,
        layer: generals_sim::pathfinding::PathfindLayerEnum,
        stamp: i32,
        cap: bool,
        gravity: f32,
        weight: f32,
    ) {
        use crate::terrain::terrain_tracks::TerrainTrackLayer;
        if !self.terrain_tracks.receives_track(binding) {
            return;
        }
        let x = position.x;
        let y = position.y;
        let Some(start) = self.terrain_tracks.track_mut(binding.slot()) else {
            return;
        };
        start.set_weight(weight);
        start.set_owner_layer(if layer == generals_sim::pathfinding::PathfindLayerEnum::Ground {
            TerrainTrackLayer::Ground
        } else {
            TerrainTrackLayer::Other
        });
        let ground = LogicalTrackGround { logic, layer };
        if cap {
            self.terrain_tracks.add_cap_edge_to_track(binding.slot(), &ground, x, y, stamp);
        } else {
            // Thing::isSignificantlyAboveTerrain samples ground even on a bridge.
            if position.z - logic.get_ground_height(x, y, None) > -9.0 * gravity {
                start.set_airborne();
            }
            self.terrain_tracks.add_edge_to_track(binding.slot(), &ground, x, y, stamp);
        }
    }

    /// Append a tread mark with height sampling borrowed from this terrain.
    /// C++ W3DTerrainTracks::addEdgeToTrack samples TerrainLogic directly; the
    /// adapter must not reacquire the terrain owner while mutating its tracks.
    pub(crate) fn add_track_edge(&mut self, handle: usize, x: f32, y: f32, sync_time: i32) {
        let ground = TrackGround(self.height_map.as_ref());
        self.terrain_tracks
            .add_edge_to_track(handle, &ground, x, y, sync_time);
    }

    /// Feather the last tread edge, using the same borrowed ground provider.
    pub(crate) fn add_track_cap(&mut self, handle: usize, x: f32, y: f32, sync_time: i32) {
        let ground = TrackGround(self.height_map.as_ref());
        self.terrain_tracks
            .add_cap_edge_to_track(handle, &ground, x, y, sync_time);
    }

    /// C++ `setTerrainTracksDetail`.
    pub fn set_terrain_tracks_detail(&mut self) {
        self.set_terrain_tracks_detail_with_config(self.terrain_tracks.config());
    }

    /// Forward a concrete config into the terrain-track system.
    pub fn set_terrain_tracks_detail_with_config(&mut self, config: TerrainTracksConfig) {
        self.terrain_tracks.set_detail(config);
    }

    /// C++ `addFactionBib`/`addFactionBibDrawable` geometry wrapper.
    pub fn add_faction_bib(
        &mut self,
        owner_id: u32,
        owner_kind: TerrainBibOwnerKind,
        transform: Mat4,
        major_radius: f32,
        minor_radius: f32,
        geometry_is_box: bool,
        factory_exit_width: f32,
        factory_extra_bib_width: f32,
        highlight: bool,
        extra: f32,
    ) -> bool {
        if self.height_map.is_none() {
            return false;
        }

        let size_x = major_radius;
        let size_y = if geometry_is_box {
            minor_radius
        } else {
            major_radius
        };
        let extra_width = factory_extra_bib_width + extra;
        let corners = [
            Vec3::new(-size_x - extra_width, -size_y - extra_width, 0.0),
            Vec3::new(
                size_x + factory_exit_width + extra_width,
                -size_y - extra_width,
                0.0,
            ),
            Vec3::new(
                size_x + factory_exit_width + extra_width,
                size_y + extra_width,
                0.0,
            ),
            Vec3::new(-size_x - extra_width, size_y + extra_width, 0.0),
        ]
        .map(|corner| transform.transform_point3(corner).to_array());

        if let Some(existing) = self
            .terrain_bibs
            .iter_mut()
            .find(|bib| bib.owner_id == owner_id && bib.owner_kind == owner_kind)
        {
            existing.corners = corners;
            existing.highlight = highlight;
        } else {
            self.terrain_bibs.push(TerrainBibRecord {
                owner_id,
                owner_kind,
                corners,
                highlight,
            });
        }
        self.overlay.overlays_dirty = true;
        true
    }

    /// C++ `removeFactionBib`/`removeFactionBibDrawable`.
    pub fn remove_faction_bib(&mut self, owner_id: u32, owner_kind: TerrainBibOwnerKind) {
        self.terrain_bibs
            .retain(|bib| bib.owner_id != owner_id || bib.owner_kind != owner_kind);
        self.overlay.overlays_dirty = true;
    }

    /// C++ `removeAllBibs`.
    pub fn remove_all_bibs(&mut self) {
        self.terrain_bibs.clear();
        self.overlay.overlays_dirty = true;
    }

    /// C++ `removeBibHighlighting`.
    pub fn remove_bib_highlighting(&mut self) {
        for bib in &mut self.terrain_bibs {
            bib.highlight = false;
        }
        self.overlay.overlays_dirty = true;
    }

    /// C++ `W3DBibBuffer::addBib` dedupe plus a bounded placement-preview
    /// session: the Object-kind bib set is exactly `owner_ids` (the current
    /// blockers). Bibs added by earlier preview frames whose owners no longer
    /// block are pruned, so re-adding per drag frame cannot grow the set
    /// unboundedly (audit: accumulated stale bibs).
    pub fn retain_placement_highlight_bibs(&mut self, owner_ids: &[u32]) {
        let before = self.terrain_bibs.len();
        self.terrain_bibs.retain(|bib| {
            bib.owner_kind != TerrainBibOwnerKind::Object || owner_ids.contains(&bib.owner_id)
        });
        if self.terrain_bibs.len() != before {
            self.overlay.overlays_dirty = true;
        }
    }

    /// C++ `InGameUI::destroyPlacementIcons` (InGameUI.cpp:2933-2948) ends a
    /// placement with `removeAllBibs`, and `W3DBibBuffer::removeHighlighting`
    /// (W3DBibBuffer.cpp:266-272) clears highlight flags. Drawable-kind bibs
    /// belong to the client place icons (which remove themselves), so this
    /// clears the host-side Object-kind preview bibs and un-highlights the
    /// rest — the live placement-end hook for commit/cancel.
    pub fn clear_placement_highlight_bibs(&mut self) {
        let before = self.terrain_bibs.len();
        self.terrain_bibs
            .retain(|bib| bib.owner_kind != TerrainBibOwnerKind::Object);
        for bib in &mut self.terrain_bibs {
            bib.highlight = false;
        }
        if self.terrain_bibs.len() != before {
            self.overlay.overlays_dirty = true;
        }
    }

    /// C++ `removeTreesAndPropsForConstruction`.
    pub fn remove_trees_and_props_for_construction(
        &mut self,
        position: [f32; 3],
        major_radius: f32,
        minor_radius: f32,
        geometry_is_box: bool,
        angle: f32,
    ) {
        Self::clear_construction_trees(&mut self.tree_buffer, position, major_radius, minor_radius, geometry_is_box, angle);
        self.clear_construction_props(position, major_radius, minor_radius, geometry_is_box, angle);
    }

    pub fn clear_construction_trees(
        trees: &mut crate::terrain::W3DTreeBuffer,
        position: [f32; 3],
        major_radius: f32,
        minor_radius: f32,
        geometry_is_box: bool,
        angle: f32,
    ) {
        trees
            .remove_trees_for_construction(crate::terrain::TreeConstructionGeometry {
                position: Vec3::from_array(position),
                major_radius,
                minor_radius,
                geometry_type: if geometry_is_box {
                    crate::terrain::TreeGeometryType::Box
                } else {
                    crate::terrain::TreeGeometryType::Cylinder
                },
                angle,
            });
        trees.force_vertex_rebuild();
    }

    pub fn clear_construction_props(
        &mut self,
        position: [f32; 3],
        major_radius: f32,
        minor_radius: f32,
        geometry_is_box: bool,
        angle: f32,
    ) {
        self.construction_removals.push(TerrainConstructionRemoval {
            position,
            major_radius,
            minor_radius,
            geometry_is_box,
            angle,
        });
        let old_prop_count = self.terrain_props.len();
        self.terrain_props.retain(|prop| {
            !Self::point_inside_construction_footprint(
                prop.position,
                position,
                major_radius,
                minor_radius,
                geometry_is_box,
                angle,
            )
        });
        if self.terrain_props.len() != old_prop_count {
            self.overlay.overlays_dirty = true;
        }
    }

    /// C++ `addProp` terminal terrain-render-object call.
    pub fn add_prop(
        &mut self,
        drawable_id: u32,
        position: [f32; 3],
        angle: f32,
        scale: f32,
        model_name: &str,
    ) -> bool {
        if model_name.is_empty() {
            return false;
        }
        self.terrain_props.push(TerrainPropRecord {
            drawable_id,
            position,
            angle,
            scale,
            model_name: model_name.to_string(),
        });
        self.overlay.overlays_dirty = true;
        true
    }

    fn point_inside_construction_footprint(
        point: [f32; 3],
        center: [f32; 3],
        major_radius: f32,
        minor_radius: f32,
        geometry_is_box: bool,
        angle: f32,
    ) -> bool {
        let dx = point[0] - center[0];
        let dy = point[1] - center[1];
        let (sin, cos) = angle.sin_cos();
        let local_x = dx * cos + dy * sin;
        let local_y = -dx * sin + dy * cos;
        let size_y = if geometry_is_box {
            minor_radius
        } else {
            major_radius
        };

        local_x.abs() <= major_radius && local_y.abs() <= size_y
    }

    /// Replace skybox textures
    pub fn replace_skybox_textures(
        &mut self,
        old_names: &[&str; 5],
        new_names: &[&str; 5],
    ) -> TerrainResult<()> {
        for (i, old_name) in old_names.iter().enumerate() {
            if self.initial_skybox_texture_names[i].is_none() {
                let old_name = (*old_name).to_string();
                self.initial_skybox_texture_names[i] = Some(old_name.clone());
                self.current_skybox_texture_names[i] = Some(old_name);
            }
        }

        let mut replacements = Vec::new();
        for (i, new_name) in new_names.iter().enumerate() {
            let should_replace = self.current_skybox_texture_names[i].as_deref() != Some(*new_name);
            if should_replace {
                replacements.push((i, (*new_name).to_string()));
            }
        }

        if replacements.is_empty() {
            // C++ `W3DTerrainVisual::replaceSkyboxTextures` still keeps the
            // already-bound skybox; refresh so a later GPU init cannot leave peach.
            return self.refresh_skybox_background_binding_if_ready();
        }

        let loaded_textures = self.load_skybox_replacement_textures(&replacements);

        for (i, new_name) in replacements {
            self.current_skybox_texture_names[i] = Some(new_name);
        }
        self.install_loaded_skybox_faces(loaded_textures);

        self.refresh_skybox_background_binding_if_ready()?;
        Ok(())
    }

    /// Initial/default skybox names captured by C++ `replaceSkyboxTextures`.
    pub fn initial_skybox_texture_names(&self) -> &[Option<String>; 5] {
        &self.initial_skybox_texture_names
    }

    pub fn current_skybox_texture_names(&self) -> &[Option<String>; 5] {
        &self.current_skybox_texture_names
    }

    /// Last face name that produced a GPU bind, or the horizon-gradient tag.
    pub fn last_skybox_face_bind(&self) -> Option<&str> {
        self.last_skybox_face_bind.as_deref()
    }

    /// C++ `new_skybox` has five faces (N/E/S/W/T). The live wgpu path is a
    /// fullscreen triangle, so pick the face the camera is looking at.
    ///
    /// Yaw sectors match `View` / `W3DView` Z-up: angle 0 looks +Y (north).
    /// Top (`T`, index 4) only when the look vector points upward — a high
    /// RTS pitch looks *down* at the map and must keep the side faces.
    pub fn skybox_face_from_yaw_pitch(yaw: f32, look_pitch: f32) -> usize {
        const TOP_LOOK_PITCH: f32 = 0.55;
        if look_pitch > TOP_LOOK_PITCH {
            return 4;
        }
        let two_pi = 2.0 * PI;
        let yaw = yaw.rem_euclid(two_pi);
        let sector = ((yaw + PI * 0.25) / (PI * 0.5)).floor() as i32;
        match sector.rem_euclid(4) {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 3,
        }
    }

    /// Pick N/E/S/W/T from a native Y-up view matrix.
    pub fn skybox_face_from_view_matrix(view: &Mat4) -> usize {
        Self::skybox_faces_from_view_matrix(view, Vec3::Y).0
    }

    fn skybox_faces_from_view_matrix(view: &Mat4, up: Vec3) -> (usize, usize) {
        let inv = view.inverse();
        if !inv.is_finite() {
            return (0, 0);
        }
        let forward = inv.transform_vector3(-Vec3::Z);
        let fwd = if forward.length_squared() < 1.0e-8 {
            if up == Vec3::Z { Vec3::Y } else { Vec3::Z }
        } else {
            forward.normalize()
        };
        let look_pitch = fwd.dot(up).clamp(-1.0, 1.0).asin();
        let north = if up == Vec3::Z { Vec3::Y } else { Vec3::Z };
        let east = up.cross(north);
        let horiz = fwd - up * fwd.dot(up);
        let yaw = if horiz.length_squared() < 1.0e-8 {
            // At a vertical look angle the camera right vector retains the
            // horizontal orientation needed if the top face is unavailable.
            let right = inv.transform_vector3(Vec3::X);
            right.dot(north).atan2(-right.dot(east))
        } else {
            let h = horiz.normalize();
            h.dot(east).atan2(h.dot(north))
        };
        (
            Self::skybox_face_from_yaw_pitch(yaw, look_pitch),
            Self::skybox_face_from_yaw_pitch(yaw, 0.0),
        )
    }

    /// Admit the view that will actually draw this visual.
    pub fn set_skybox_view(&mut self, view: &Mat4) {
        self.skybox_view_faces = Self::skybox_faces_from_view_matrix(view, Vec3::Y);
    }

    fn set_client_skybox_view(&mut self, view: &Mat4) {
        let y_as_up = view.transform_vector3(Vec3::Y).y.abs();
        let z_as_up = view.transform_vector3(Vec3::Z).y.abs();
        let up = if z_as_up > y_as_up { Vec3::Z } else { Vec3::Y };
        self.skybox_view_faces = Self::skybox_faces_from_view_matrix(view, up);
    }

    /// Preferred face before unavailable-face fallback.
    pub fn skybox_view_face(&self) -> usize {
        self.skybox_view_faces.0
    }

    /// Rebind the visible skybox face from the live camera. Called every
    /// `TerrainVisual::render` / `update` (via `update_tree_meshes`).
    pub fn rebind_skybox_background_for_camera(&mut self) {
        let _ = self.refresh_skybox_background_binding_if_ready();
    }

    fn is_loaded_skybox_face(&self, index: usize) -> bool {
        let Some(name) = self
            .current_skybox_texture_names
            .get(index)
            .and_then(|name| name.as_deref())
        else {
            return false;
        };
        if is_synthetic_skybox_bind(name) {
            return false;
        }
        if self.skybox_textures.get(index).is_none_or(Option::is_none) {
            return false;
        }
        // Synthetic 1×N gradient lives in slot 0 only when no real face loaded.
        if index == 0
            && is_synthetic_skybox_bind(self.last_skybox_face_bind.as_deref().unwrap_or(""))
        {
            return false;
        }
        true
    }

    fn resolve_skybox_face_index(&self, preferred: usize) -> Option<usize> {
        if self.is_loaded_skybox_face(preferred) {
            return Some(preferred);
        }
        if preferred == 4 {
            let side = self.skybox_view_faces.1;
            if self.is_loaded_skybox_face(side) {
                return Some(side);
            }
        }
        [0usize, 1, 2, 3, 4]
            .into_iter()
            .find(|&idx| self.is_loaded_skybox_face(idx))
    }

    pub fn has_skybox_background_bind_group(&self) -> bool {
        self.skybox_background_bind_group.is_some()
    }

    /// C++ `W3DFileSystem` + `DDSFileClass` search list (tga↔dds, Art/Textures, map dir).
    pub fn skybox_texture_search_candidates(&self, path: &str) -> Vec<PathBuf> {
        self.runtime_texture_candidates(path)
    }

    fn load_skybox_replacement_textures(
        &mut self,
        replacements: &[(usize, String)],
    ) -> Vec<(usize, Texture)> {
        let Some(device) = self.device.as_ref().cloned() else {
            return Vec::new();
        };

        let mut loaded = Vec::new();
        for (i, texture_path) in replacements {
            // Failed lookups are scoped to this visual's asset context.
            let cache_key = texture_path.to_ascii_lowercase();
            if texture_path.is_empty() || self.missing_skybox_textures.contains(&cache_key) {
                continue;
            }
            match self.load_texture_from_path(device.as_ref(), texture_path) {
                Ok(texture) => {
                    info!("Skybox face {} bound from '{}'", i, texture_path);
                    loaded.push((*i, texture));
                }
                Err(err) => {
                    self.missing_skybox_textures.insert(cache_key);
                    info!(
                        "Skybox face {} '{}' not in mounted assets; C++ MissingTexture parity keeps gradient fallback (dx8wrapper.cpp:2870): {}",
                        i, texture_path, err
                    );
                }
            }
        }
        loaded
    }

    fn refresh_skybox_background_binding_if_ready(&mut self) -> TerrainResult<()> {
        if let Some(device) = self.device.as_ref().cloned() {
            self.refresh_skybox_background_binding(device.as_ref())?;
        }
        Ok(())
    }

    fn restore_initial_skybox_textures(&mut self) -> TerrainResult<()> {
        let mut replacements = Vec::new();
        for i in 0..5 {
            let Some(initial_name) = self.initial_skybox_texture_names[i].clone() else {
                continue;
            };
            if self.current_skybox_texture_names[i].as_deref() != Some(initial_name.as_str()) {
                replacements.push((i, initial_name));
            }
        }

        if replacements.is_empty() {
            return Ok(());
        }

        let loaded_textures = self.load_skybox_replacement_textures(&replacements);

        for (i, initial_name) in replacements {
            self.current_skybox_texture_names[i] = Some(initial_name);
        }
        self.install_loaded_skybox_faces(loaded_textures);

        self.refresh_skybox_background_binding_if_ready()
    }

    fn refresh_skybox_background_binding(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        let Some(layout) = self.skybox_background_bind_group_layout.clone() else {
            return Ok(());
        };

        if self.skybox_sampler.is_none() {
            self.skybox_sampler = Some(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Terrain Skybox Sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }));
        }

        self.ensure_water_ini_skybox_faces_loaded();

        let preferred = self.skybox_view_faces.0;
        let mut used_gradient = false;
        let selected_index = match self.resolve_skybox_face_index(preferred) {
            Some(index) => index,
            None => {
                // Live path is a fullscreen triangle (no `new_skybox` W3D mesh).
                // Horizon gradient when no N/E/S/W/T face loaded — never a fog card.
                if !self.ensure_skybox_horizon_gradient_texture(device) {
                    self.skybox_background_view = None;
                    self.skybox_background_bind_group = None;
                    self.last_skybox_face_bind = None;
                    return Ok(());
                }
                used_gradient = true;
                0
            }
        };

        if is_synthetic_skybox_bind(self.last_skybox_face_bind.as_deref().unwrap_or(""))
            && selected_index != 0
        {
            self.skybox_textures[0] = None;
            self.skybox_face_bind_groups[0] = None;
        }

        let face_name = if used_gradient {
            HORIZON_GRADIENT_BIND.to_string()
        } else {
            self.current_skybox_texture_names[selected_index]
                .clone()
                .unwrap_or_else(|| format!("face-{selected_index}"))
        };
        if self.skybox_background_bind_group.is_some()
            && self.last_skybox_face_bind.as_deref() == Some(face_name.as_str())
        {
            return Ok(());
        }

        // Reuse the cached bind group for this face if already built.
        if let Some((cached_name, cached_bg)) = &self.skybox_face_bind_groups[selected_index] {
            if cached_name == &face_name {
                self.last_skybox_face_bind = Some(face_name);
                self.skybox_background_bind_group = Some(Arc::clone(cached_bg));
                return Ok(());
            }
        }

        let view = self.skybox_textures[selected_index]
            .as_ref()
            .expect("selected skybox texture must exist")
            .create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self
            .skybox_sampler
            .as_ref()
            .expect("skybox sampler should be initialised");

        let bind_group = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Terrain Skybox Background Bind Group"),
            layout: layout.as_ref(),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        }));

        info!("Skybox background bind group ready using {}", face_name);
        self.skybox_face_bind_groups[selected_index] =
            Some((face_name.clone(), Arc::clone(&bind_group)));
        self.last_skybox_face_bind = Some(face_name);
        self.skybox_background_view = Some(view);
        self.skybox_background_bind_group = Some(bind_group);
        Ok(())
    }

    fn install_loaded_skybox_faces(&mut self, loaded_textures: Vec<(usize, Texture)>) {
        if loaded_textures.is_empty() {
            return;
        }
        if is_synthetic_skybox_bind(self.last_skybox_face_bind.as_deref().unwrap_or("")) {
            self.last_skybox_face_bind = None;
            self.skybox_background_bind_group = None;
            self.skybox_background_view = None;
            self.skybox_face_bind_groups[0] = None;
        }
        for (i, texture) in loaded_textures {
            self.skybox_textures[i] = Some(texture);
            self.skybox_face_bind_groups[i] = None;
        }
    }

    fn ensure_water_ini_skybox_faces_loaded(&mut self) {
        if (0..5).any(|i| self.is_loaded_skybox_face(i)) {
            return;
        }
        if is_synthetic_skybox_bind(self.last_skybox_face_bind.as_deref().unwrap_or("")) {
            return;
        }

        let water_names = self.water_presentation.skybox_textures.clone();
        let mut replacements = Vec::new();
        for i in 0..5 {
            let name = self
                .current_skybox_texture_names
                .get(i)
                .and_then(|name| name.as_deref())
                .filter(|name| !name.is_empty() && !is_synthetic_skybox_bind(name))
                .map(str::to_string)
                .unwrap_or_else(|| water_names[i].clone());
            if name.is_empty() {
                continue;
            }
            if self.initial_skybox_texture_names[i].is_none() {
                self.initial_skybox_texture_names[i] = Some(name.clone());
            }
            self.current_skybox_texture_names[i] = Some(name.clone());
            replacements.push((i, name));
        }
        if replacements.is_empty() {
            return;
        }
        let loaded = self.load_skybox_replacement_textures(&replacements);
        self.install_loaded_skybox_faces(loaded);

        if (0..5).any(|i| self.is_loaded_skybox_face(i)) {
            return;
        }

        let mut extra = Vec::new();
        for i in 0..5 {
            let water_name = &water_names[i];
            if water_name.is_empty() {
                continue;
            }
            if self.current_skybox_texture_names[i].as_deref() == Some(water_name.as_str()) {
                continue;
            }
            extra.push((i, water_name.clone()));
        }
        if extra.is_empty() {
            return;
        }
        let loaded = self.load_skybox_replacement_textures(&extra);
        for (i, name) in &extra {
            if loaded.iter().any(|(li, _)| li == i) {
                self.current_skybox_texture_names[*i] = Some(name.clone());
            }
        }
        self.install_loaded_skybox_faces(loaded);
    }
    fn ensure_skybox_horizon_gradient_texture(&mut self, device: &wgpu::Device) -> bool {
        if (0..5).any(|i| self.is_loaded_skybox_face(i)) {
            return false;
        }
        // Already uploaded this session. `rebind_skybox_background_for_camera`
        // refreshes every frame, so rebuilding the 64x128 texture here would
        // re-create and re-upload it each frame for the same pixels.
        if self.skybox_textures[0].is_some()
            && self.last_skybox_face_bind.as_deref() == Some(HORIZON_GRADIENT_BIND)
        {
            return true;
        }
        let Some(queue) = self.queue.as_ref() else {
            return false;
        };
        const WIDTH: u32 = 64;
        const HEIGHT: u32 = 128;
        let mut rgba = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
        for y in 0..HEIGHT {
            let t = y as f32 / (HEIGHT - 1) as f32;
            let base = horizon_sky_color(t);
            for x in 0..WIDTH {
                let sun = (x as f32 / (WIDTH - 1) as f32 - 0.5) * 0.08;
                let r = (base[0] + sun * 0.85).clamp(0.0, 1.0);
                let g = (base[1] + sun * 0.35).clamp(0.0, 1.0);
                let b = (base[2] - sun * 0.12).clamp(0.0, 1.0);
                let i = ((y * WIDTH + x) * 4) as usize;
                rgba[i] = (r * 255.0) as u8;
                rgba[i + 1] = (g * 255.0) as u8;
                rgba[i + 2] = (b * 255.0) as u8;
                rgba[i + 3] = 255;
            }
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Skybox Horizon Gradient"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(WIDTH * 4),
                rows_per_image: Some(HEIGHT),
            },
            wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        );
        self.skybox_textures[0] = Some(texture);
        self.last_skybox_face_bind = Some(HORIZON_GRADIENT_BIND.to_string());
        true
    }

    /// Load texture from path
    fn load_texture_from_path(
        &self,
        device: &wgpu::Device,
        path: &str,
    ) -> TerrainResult<wgpu::Texture> {
        self.load_texture_from_path_with_mips(device, path, 1)
    }

    fn load_texture_from_path_with_mips(
        &self,
        device: &wgpu::Device,
        path: &str,
        requested_levels: u32,
    ) -> TerrainResult<wgpu::Texture> {
        let queue = self.queue.as_ref().ok_or_else(|| {
            TerrainError::GPUError("TerrainVisual queue not initialised for texture upload".into())
        })?;

        for candidate in self.runtime_texture_candidates(path) {
            let loaded = Self::read_runtime_texture_bytes(&candidate).and_then(|bytes| {
                bytes
                    .map(|bytes| {
                        Self::upload_runtime_texture(
                            device,
                            queue,
                            &candidate,
                            &bytes,
                            requested_levels,
                        )
                    })
                    .transpose()
            });
            match loaded {
                Ok(Some(texture)) => return Ok(texture),
                Ok(None) => {}
                Err(err) => warn!(
                    "Skipping unreadable runtime texture '{}': {}",
                    candidate.display(),
                    err
                ),
            }
        }
        Err(TerrainError::TextureError(GameImageError::LoadError {
            path: path.to_string(),
            source: Box::new(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("runtime texture '{}' not found", path),
            )),
        }))
    }

    fn upload_runtime_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: &Path,
        bytes: &[u8],
        requested_levels: u32,
    ) -> TerrainResult<wgpu::Texture> {
        use ww3d_assets::image::{DdsTextureType, load_dds_from_memory};
        let label = path.to_string_lossy();
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        // WW3D TextureLoadTaskClass::Load_Compressed_Mipmap copies the
        // source levels selected by RoadType::loadTexture (MIP_LEVELS_3).
        if requested_levels > 1
            && extension.as_deref() == Some("dds")
            && let Ok(dds) = load_dds_from_memory(bytes)
            && dds.texture_type == DdsTextureType::Texture2D
            && let Some(compression) = dds.compression
        {
            return ww3d_renderer_3d::texture_system::upload_dds_levels(
                device,
                queue,
                &label,
                dds.width,
                dds.height,
                dds.mip_levels.min(requested_levels),
                compression,
                |level| dds.get_level_data(level),
            )
            .map_err(|err| TerrainError::GPUError(format!("upload DDS {label}: {err}")));
        }

        let decoded = match extension.as_deref() {
            Some("tga") => image::load_from_memory_with_format(bytes, ImageFormat::Tga),
            Some("dds") => image::load_from_memory_with_format(bytes, ImageFormat::Dds),
            Some("png") => image::load_from_memory_with_format(bytes, ImageFormat::Png),
            Some("jpg") | Some("jpeg") => {
                image::load_from_memory_with_format(bytes, ImageFormat::Jpeg)
            }
            Some("bmp") => image::load_from_memory_with_format(bytes, ImageFormat::Bmp),
            _ => image::load_from_memory(bytes),
        }
        .map_err(|err| {
            TerrainError::TextureError(GameImageError::LoadError {
                path: label.to_string(),
                source: Box::new(err),
            })
        })?;
        let mut rgba = decoded.into_rgba8();
        let (width, height) = rgba.dimensions();
        let mip_level_count = requested_levels.min(width.max(height).ilog2() + 1);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        for mip_level in 0..mip_level_count {
            let (width, height) = rgba.dimensions();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * width),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            if mip_level + 1 < mip_level_count {
                // WW3D BitmapHandlerClass::Combine_A8R8G8B8 reduces each
                // sample's RGBA channels before summing, including road alpha.
                rgba = image::RgbaImage::from_fn((width / 2).max(1), (height / 2).max(1), |x, y| {
                    let x0 = x * 2;
                    let y0 = y * 2;
                    let x1 = (x0 + 1).min(width - 1);
                    let y1 = (y0 + 1).min(height - 1);
                    let samples = [
                        rgba.get_pixel(x0, y0),
                        rgba.get_pixel(x1, y0),
                        rgba.get_pixel(x0, y1),
                        rgba.get_pixel(x1, y1),
                    ];
                    image::Rgba(std::array::from_fn(|channel| {
                        samples.iter().map(|pixel| pixel[channel] >> 2).sum()
                    }))
                });
            }
        }

        Ok(texture)
    }

    fn read_runtime_texture_bytes(candidate: &Path) -> TerrainResult<Option<Vec<u8>>> {
        let resource_name = candidate.to_string_lossy().replace('\\', "/");
        let fs = get_file_system();
        let Ok(mut guard) = fs.lock() else {
            return Ok(None);
        };
        let access = FileAccess::READ.combine(FileAccess::BINARY);
        let Some(mut file) = guard.open_file(resource_name.as_str(), access) else {
            return Ok(None);
        };
        file.read_entire_and_close().map(Some).map_err(|err| {
            TerrainError::TextureError(GameImageError::LoadError {
                path: resource_name,
                source: Box::new(err),
            })
        })
    }

    fn runtime_texture_candidates(&self, path: &str) -> Vec<PathBuf> {
        let normalized = path.replace('\\', "/");
        let bare = normalized.trim_start_matches("./").to_string();
        if bare.is_empty() {
            return Vec::new();
        }

        let mut candidates = Vec::<PathBuf>::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut push_unique = |candidate: PathBuf| {
            if seen.insert(candidate.clone()) {
                candidates.push(candidate);
            }
        };

        let basename = Path::new(&bare)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(bare.as_str())
            .to_string();
        let names = if basename != bare {
            vec![bare.clone(), basename.clone()]
        } else {
            vec![bare.clone()]
        };

        let language = get_registry_language().as_str().to_string();
        for name in &names {
            if !language.is_empty() {
                push_unique(PathBuf::from(format!(
                    "Data/{language}/{TGA_DIR_PATH}{name}"
                )));
            }
            // C++ W3DFileSystem.cpp:197-201 — TGA_DIR_PATH ("Art/Textures/").
            push_unique(PathBuf::from(format!("{TGA_DIR_PATH}{name}")));
            push_unique(PathBuf::from(format!("art/textures/{name}")));
            push_unique(PathBuf::from(format!("Data/Art/Textures/{name}")));
            push_unique(PathBuf::from(name.clone()));
        }

        // Custom-map directory next to the loaded .map (C++ AssetManager local lookup).
        if let Some(map_dir) = Path::new(&self.filename).parent() {
            if !map_dir.as_os_str().is_empty() {
                for name in &names {
                    push_unique(map_dir.join(name));
                }
            }
        }

        let global_data = global_data::read();
        let user_data = global_data.get_user_data_dir();
        if !user_data.is_empty() {
            for name in &names {
                let user_textures = Path::new(&user_data)
                    .join(USER_TGA_DIR_PATH.replace("%s", ""))
                    .join(name);
                push_unique(user_textures);

                let extension = Path::new(name)
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.to_ascii_lowercase());
                if matches!(extension.as_deref(), Some("tga") | Some("dds")) {
                    let user_previews = Path::new(&user_data)
                        .join(MAP_PREVIEW_DIR_PATH.replace("%s", ""))
                        .join(name);
                    push_unique(user_previews);
                }
            }
        }
        drop(push_unique);

        // WW3D asks DDSFileClass for the .dds sibling before it opens the
        // named .tga (ddsfile.cpp:33-37). Keep each lookup directory's
        // precedence as well: a localized DDS beats the base TGA.
        let mut ordered = Vec::with_capacity(candidates.len() * 2);
        seen.clear();
        for candidate in candidates {
            let is_tga = candidate
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tga"));
            let swapped = swapped_skybox_texture_extension(&candidate);
            if is_tga {
                if let Some(ref dds) = swapped {
                    if seen.insert(dds.clone()) {
                        ordered.push(dds.clone());
                    }
                }
            }
            if seen.insert(candidate.clone()) {
                ordered.push(candidate);
            }
            if !is_tga {
                if let Some(tga) = swapped {
                    if seen.insert(tga.clone()) {
                        ordered.push(tga);
                    }
                }
            }
        }

        ordered
    }
}

fn swapped_skybox_texture_extension(path: &Path) -> Option<PathBuf> {
    let ext = path.extension()?.to_str()?;
    let stem = path.file_stem()?.to_str().filter(|stem| !stem.is_empty())?;
    let swapped = if ext.eq_ignore_ascii_case("tga") {
        "dds"
    } else if ext.eq_ignore_ascii_case("dds") {
        "tga"
    } else {
        return None;
    };
    Some(match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(format!("{stem}.{swapped}")),
        _ => PathBuf::from(format!("{stem}.{swapped}")),
    })
}

const HORIZON_GRADIENT_BIND: &str = "horizon-gradient";
const FOG_FALLBACK_BIND: &str = "fog-fallback";

fn is_synthetic_skybox_bind(name: &str) -> bool {
    name.eq_ignore_ascii_case(HORIZON_GRADIENT_BIND) || name.eq_ignore_ascii_case(FOG_FALLBACK_BIND)
}

fn horizon_sky_color(t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    let zenith = [0.18, 0.38, 0.78];
    let mid = [0.45, 0.66, 0.92];
    let horizon = [0.93, 0.84, 0.68];
    let haze = [0.62, 0.68, 0.74];
    if t < 0.52 {
        let u = t / 0.52;
        [
            zenith[0] + (mid[0] - zenith[0]) * u,
            zenith[1] + (mid[1] - zenith[1]) * u,
            zenith[2] + (mid[2] - zenith[2]) * u,
        ]
    } else if t < 0.78 {
        let u = (t - 0.52) / 0.26;
        [
            mid[0] + (horizon[0] - mid[0]) * u,
            mid[1] + (horizon[1] - mid[1]) * u,
            mid[2] + (horizon[2] - mid[2]) * u,
        ]
    } else {
        let u = (t - 0.78) / 0.22;
        [
            horizon[0] + (haze[0] - horizon[0]) * u,
            horizon[1] + (haze[1] - horizon[1]) * u,
            horizon[2] + (haze[2] - horizon[2]) * u,
        ]
    }
}

/// C++ `MapObject.h` `MAP_XY_FACTOR` (10) is the cell size.
/// `WorldHeightMap::m_borderSize` is map-authored (`K_HEIGHT_MAP_VERSION_3+`);
/// Preserve the decoded border, including authored zero and pre-v3 zero.
/// Find the samples whose one-axis distance can pass the original cutoff.
fn seismic_sample_range(samples: i32, scale: f32, center: f32, radius: f32) -> std::ops::Range<i32> {
    let full = 0..samples;
    if samples <= 0 || !scale.is_finite() || scale <= 0.0
        || !center.is_finite() || !radius.is_finite() || radius <= 0.0
    {
        return full;
    }
    let boundary = |on_left: bool| {
        let (mut start, mut end) = (0, samples);
        while start < end {
            let mid = start + (end - start) / 2;
            let delta = mid as f32 * scale - center;
            let outside = (delta * delta).sqrt() >= radius;
            let before = if on_left {
                delta < 0.0 && outside
            } else {
                delta <= 0.0 || !outside
            };
            if before {
                start = mid + 1;
            } else {
                end = mid;
            }
        }
        start
    };
    boundary(true)..boundary(false)
}

fn apply_cpp_visual_heightmap_scale(heightmap: &mut HeightMap) {
    heightmap.scale = game_engine::map_object::MAP_XY_FACTOR;
}

/// Only the height map is borrowed, so track mutation and sampling are disjoint.
struct TrackGround<'a>(Option<&'a HeightMap>);
impl TerrainTrackHeightProvider for TrackGround<'_> {
    fn ground_height_and_normal(&self, x: f32, y: f32) -> (f32, Vec3) {
        self.0.map_or((0.0, Vec3::Z), |map| {
            (map.get_height_at(x, y), map.get_normal_at(x, y))
        })
    }
}

struct LogicalTrackGround<'a> {
    logic: &'a gamelogic::terrain::TerrainLogic,
    layer: generals_sim::pathfinding::PathfindLayerEnum,
}

impl TerrainTrackHeightProvider for LogicalTrackGround<'_> {
    fn ground_height_and_normal(&self, x: f32, y: f32) -> (f32, Vec3) {
        let mut normal = glam::Vec3::new(0.0, 0.0, 1.0);
        let height = self.logic.get_ground_height(x, y, Some(&mut normal));
        (height, Vec3::new(normal.x, normal.y, normal.z))
    }

    fn layer_height_and_normal(&self, x: f32, y: f32) -> (f32, Vec3) {
        let mut normal = glam::Vec3::new(0.0, 0.0, 1.0);
        let height = self.logic.get_layer_height(x, y, self.layer, Some(&mut normal), true);
        (height, Vec3::new(normal.x, normal.y, normal.z))
    }
}

#[cfg(test)]
mod track_ground_ownership_tests {
    use super::*;
    use crate::terrain::terrain_tracks::MAX_TRACK_EDGE_COUNT;

    fn terrain(height: f32) -> TerrainVisualImpl {
        let mut terrain = TerrainVisualImpl::new();
        let mut map = HeightMap::new(16, 16, 100.0, 10.0);
        map.heights.fill(height / 100.0);
        terrain.height_map = Some(map);
        terrain.set_terrain_tracks_detail_with_config(TerrainTracksConfig::default());
        terrain
    }

    #[test]
    fn identical_track_handles_sample_their_own_terrain_without_publication() {
        crate::test_support::ensure_ambient_host();
        let mut first = terrain(10.0);
        let mut second = terrain(40.0);
        let a = first
            .terrain_tracks_mut()
            .bind_track(4.0, 4.0, "a")
            .unwrap();
        let b = second
            .terrain_tracks_mut()
            .bind_track(4.0, 4.0, "b")
            .unwrap();
        assert_eq!(a, b);
        for (x, time) in [(0.0, 10), (20.0, 20), (40.0, 30)] {
            first.add_track_edge(a, x, 0.0, time);
            second.add_track_edge(b, x, 0.0, time);
        }
        first.add_track_cap(a, 60.0, 0.0, 40);
        for (visual, handle, z, count) in [(&first, a, 10.0, 3), (&second, b, 40.0, 2)] {
            let track = visual.terrain_tracks().track(handle).unwrap();
            let edges = track.active_edges(MAX_TRACK_EDGE_COUNT);
            assert_eq!(edges.len(), count);
            for edge in edges {
                for endpoint in edge.endpoint_pos {
                    // W3DTerrainTracks raises marks by 0.2 * MAP_XY_FACTOR.
                    let expected = z + 0.2 * game_engine::map_object::MAP_XY_FACTOR;
                    assert!((endpoint.z - expected).abs() < 0.001);
                }
            }
        }
        assert!(first.terrain_tracks().track(a).unwrap().have_cap());
        assert!(!second.terrain_tracks().track(b).unwrap().have_cap());
    }

    #[test]
    fn sloped_track_edges_and_caps_keep_the_cpp_cross_product_width() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        let mut map = HeightMap::new(16, 16, 200.0, 10.0);
        for row in map.heights.chunks_exact_mut(16) {
            for (x, height) in row.iter_mut().enumerate() {
                *height = x as f32 * 7.5 / 200.0;
            }
        }
        visual.load_heightmap_from_data(map, None, None).unwrap();
        let handle = visual
            .terrain_tracks_mut()
            .bind_track(4.0, 10.0, "extnktrack.tga")
            .unwrap();
        for (x, time) in [(20.0, 100), (40.0, 133), (60.0, 166)] {
            visual.add_track_edge(handle, x, 40.0, time);
        }
        visual.add_track_cap(handle, 80.0, 40.0, 199);

        let track = visual.terrain_tracks().track(handle).unwrap();
        let edges = track.active_edges(MAX_TRACK_EDGE_COUNT);
        assert_eq!(edges.len(), 3);
        for (edge, (x, stamp)) in edges.iter().zip([(40.0, 133), (60.0, 166), (80.0, 199)]) {
            // Grade 0.75 gives normal (-0.6, 0, 0.8), so the C++ cross
            // product with the unit heading is (0, -0.8, 0).
            let z = x * 0.75 + 2.0;
            let expected = [Vec3::new(x, 41.6, z), Vec3::new(x, 38.4, z)];
            for (actual, expected) in edge.endpoint_pos.into_iter().zip(expected) {
                assert!(
                    actual.abs_diff_eq(expected, 0.0001),
                    "track endpoint {actual:?} should be {expected:?}",
                );
            }
            assert_eq!(edge.time_added, stamp);
        }
        assert_eq!(edges.last().unwrap().alpha, 0.0);
        assert!(track.have_cap());
    }
}

#[cfg(test)]
mod visual_heightmap_scale_tests {
    use super::*;

    #[test]
    fn live_world_size_uses_map_xy_factor_not_playable_over_grid() {
        crate::test_support::ensure_ambient_host();
        // C++ MapObject.h MAP_XY_FACTOR=10; WorldHeightMap.cpp m_borderSize.
        // Alpine-shaped 32 samples + playable 200 would derive 200/31 ≈ 6.45.
        let mut heightmap = HeightMap::new(148, 148, 255.0, 1.0);
        heightmap.heights.fill(40.0 / 255.0);
        heightmap.border_size = 70;
        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(heightmap, None, Some((200.0, 200.0)))
            .expect("runtime heightmap should load");
        let loaded = visual.height_map.as_ref().expect("loaded");
        assert_eq!(loaded.scale, game_engine::map_object::MAP_XY_FACTOR);
        assert_eq!(loaded.border_size, 70);
        assert!(
            (loaded.scale - 200.0 / 31.0).abs() > 1.0,
            "must not use playable_world/(full_grid-1)"
        );
        visual.apply_accepted_height(71, 71, 255);
        assert_eq!(visual.get_raw_map_height(1, 1), 255);
        assert_eq!(visual.get_raw_map_height(0, 0), 40);
    }

    #[test]
    fn live_world_size_preserves_authored_zero_border() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(32, 32, 255.0, 1.0);
        heightmap.heights.fill(40.0 / 255.0);
        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(heightmap, None, Some((200.0, 200.0)))
            .expect("runtime heightmap should load");
        let loaded = visual.height_map.as_ref().expect("loaded");
        assert_eq!(loaded.scale, 10.0);
        assert_eq!(loaded.border_size, 0);
        visual.apply_accepted_height(1, 1, 255);
        assert_eq!(visual.get_raw_map_height(1, 1), 255);
        assert_eq!(visual.get_raw_map_height(0, 0), 40);
    }

    #[test]
    fn file_world_size_uses_map_xy_factor_not_derived_scale() {
        crate::test_support::ensure_ambient_host();
        let width: u32 = 32;
        let height: u32 = 32;
        let mut bytes = Vec::with_capacity(8 + (width * height * 2) as usize);
        bytes.extend_from_slice(&width.to_le_bytes());
        bytes.extend_from_slice(&height.to_le_bytes());
        bytes.extend(std::iter::repeat_n(0u8, (width * height * 2) as usize));
        let path = std::env::temp_dir().join("hq_zxgm_visual_heightmap.hmp");
        std::fs::write(&path, bytes).expect("write temp hmp");
        let mut visual = TerrainVisualImpl::new();
        let load = visual.load_heightmap_with_world_size(
            path.to_str().expect("utf8 path"),
            Some((200.0, 200.0)),
        );
        let _ = std::fs::remove_file(&path);
        load.expect("file heightmap should load");
        let loaded = visual.height_map.as_ref().expect("loaded");
        assert_eq!(loaded.scale, game_engine::map_object::MAP_XY_FACTOR);
        assert_eq!(loaded.border_size, 0);
    }
}

/// Immutable tile art and indexing captured while this map is being hydrated.
/// Missing/stand-in art remains None, matching WorldHeightMap::getTerrainColorAt.
#[derive(Debug, Clone)]
pub struct FrozenRadarTerrainColors {
    heightmap: HeightMap,
    tile_colors: Vec<Option<[f32; 3]>>,
}
impl FrozenRadarTerrainColors {
    pub fn color_at(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        let index = self.heightmap.tile_ndx_at_world(x, y)?;
        self.tile_colors.get(index).copied().flatten()
    }
}
impl TerrainVisualImpl {
    pub fn freeze_radar_terrain_colors(&self) -> Option<FrozenRadarTerrainColors> {
        let heightmap = self.height_map.as_ref()?.clone();
        let tile_colors = self
            .source_tiles
            .iter()
            .enumerate()
            .map(|(index, tile)| {
                if self
                    .stand_in_source_tiles
                    .get(index)
                    .copied()
                    .unwrap_or(true)
                {
                    return None;
                }
                let pixel = tile.as_ref()?.get_rgb_data_for_width(1);
                if pixel.len() < 3 {
                    return None;
                }
                Some([
                    pixel[2] as f32 / 255.0,
                    pixel[1] as f32 / 255.0,
                    pixel[0] as f32 / 255.0,
                ])
            })
            .collect();
        Some(FrozenRadarTerrainColors {
            heightmap,
            tile_colors,
        })
    }
}

#[cfg(test)]
mod frozen_radar_color_tests {
    use super::*;

    #[test]
    fn frozen_radar_colors_keep_tile_indexing_and_missing_art_explicit() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(2, 2, 100.0, 10.0);
        heightmap.tile_ndxes = vec![0, 4, 0, 4];
        let frozen = FrozenRadarTerrainColors {
            heightmap: heightmap.clone(),
            tile_colors: vec![Some([0.25, 0.5, 0.75]), None],
        };
        assert_eq!(frozen.color_at(0.0, 0.0), Some([0.25, 0.5, 0.75]));
        assert_eq!(frozen.color_at(10.0, 0.0), None);
        heightmap.tile_ndxes[0] = 4;
        assert_eq!(frozen.color_at(0.0, 0.0), Some([0.25, 0.5, 0.75]));
    }
}
