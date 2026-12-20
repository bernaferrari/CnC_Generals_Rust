use super::*;

impl ChunkManager {
    /// Create a new chunk manager with default configuration.
    pub fn new() -> Self {
        Self::with_config(TerrainConfig::default())
    }

    /// Create a new chunk manager using the provided configuration.
    pub fn with_config(config: TerrainConfig) -> Self {
        Self {
            chunks: HashMap::new(),
            spatial_grid: HashMap::new(),
            grid_origin: Vec2::ZERO,
            chunk_world_size: config.chunk_size.max(1) as f32,
            config,
            static_lighting: TerrainStaticLighting::default(),
            dynamic_lights: Vec::new(),
            dynamic_light_revision: 0,
            next_chunk_id: 1,
            camera_position: Vec3::new(0.0, 0.0, 0.0),
            view_frustum: ViewFrustum {
                planes: [Vec3::ZERO; 6],
                view_matrix: Mat4::IDENTITY,
                projection_matrix: Mat4::IDENTITY,
            },
            last_chunk_view: None,
            stats: ChunkManagerStats::default(),
        }
    }

    /// Update the terrain configuration used by the manager.
    pub fn set_config(&mut self, config: TerrainConfig) {
        self.config = config;
        self.last_chunk_view = None;
    }

    /// Access the current configuration.
    pub fn config(&self) -> &TerrainConfig {
        &self.config
    }

    pub(crate) fn static_lighting(&self) -> &TerrainStaticLighting {
        &self.static_lighting
    }

    pub(crate) fn admit_static_lighting(&mut self, lighting: TerrainStaticLighting) -> bool {
        if self.static_lighting == lighting {
            return false;
        }
        self.static_lighting = lighting;
        for chunk in self.chunks.values_mut() {
            chunk.dirty = true;
        }
        true
    }

    /// Initialise the manager. Creates a default chunk grid if none exists.
    pub fn init(&mut self) -> TerrainResult<()> {
        self.stats = ChunkManagerStats::default();
        self.camera_position = Vec3::new(0.0, 0.0, 0.0);
        self.view_frustum = ViewFrustum::default();
        self.last_chunk_view = None;
        Ok(())
    }

    /// Reset the manager, discarding all chunk state.
    pub fn reset(&mut self) -> TerrainResult<()> {
        self.clear();
        Ok(())
    }

    /// Set the camera position used for LOD evaluation.
    pub fn set_camera(&mut self, camera_position: Vec3) {
        self.camera_position = camera_position;
    }

    /// Set the view frustum used for visibility checks.
    pub fn set_view_frustum(&mut self, view_frustum: ViewFrustum) {
        self.view_frustum = view_frustum;
    }

    /// Load the given heightmap into the chunk system, regenerating chunk data.
    pub fn load_heightmap(
        &mut self,
        heightmap: &HeightMap,
        config: &TerrainConfig,
    ) -> TerrainResult<()> {
        self.set_config(config.clone());
        self.clear();

        if !heightmap.scale.is_finite() || heightmap.scale <= f32::EPSILON {
            return Err(TerrainError::InvalidData(
                "Heightmap cell scale must be positive".to_string(),
            ));
        }
        // Chunks are whole 32-cell blocks (C++ VERTEX_BUFFER_TILE_LENGTH) so
        // every chunk edge lies on a cell edge; a world-unit chunk size that
        // is not a multiple of the cell size resampled the height field and
        // left cracks/seams along chunk rows.
        let chunk_size = CHUNK_CELLS as f32 * heightmap.scale;
        self.config.chunk_size = chunk_size.round().max(1.0) as u32;
        // C++ HeightMap.cpp ADJUST_FROM_INDEX_TO_REAL: the authored border is
        // terrain too, although the playable camera bounds begin at world 0.
        let border = heightmap.border_size as f32;
        let min = Vec3::new(-border * heightmap.scale, 0.0, -border * heightmap.scale);
        let max = Vec3::new(
            (heightmap.width.saturating_sub(1) as f32 - border) * heightmap.scale,
            0.0,
            (heightmap.height.saturating_sub(1) as f32 - border) * heightmap.scale,
        );
        self.create_chunks_for_region(min, max, chunk_size)?;

        self.chunks.par_iter_mut().for_each(|(_, chunk)| {
            Self::populate_chunk_from_heightmap(chunk, heightmap);
        });

        self.stats.total_chunks = self.chunks.len() as u32;
        Ok(())
    }

    /// Mark all chunks overlapping the region as dirty so their geometry will be regenerated.
    pub fn mark_region_dirty(&mut self, min_x: f32, min_z: f32, max_x: f32, max_z: f32) {
        for chunk in self.chunks.values_mut() {
            let chunk_min_x = chunk.bounds.min.x;
            let chunk_max_x = chunk.bounds.max.x;
            let chunk_min_z = chunk.bounds.min.z;
            let chunk_max_z = chunk.bounds.max.z;

            let intersects_x = chunk_min_x <= max_x && chunk_max_x >= min_x;
            let intersects_z = chunk_min_z <= max_z && chunk_max_z >= min_z;

            if intersects_x && intersects_z {
                chunk.dirty = true;
            }
        }
    }

    /// Resample all chunks flagged as dirty from the authoritative heightmap data.
    pub fn refresh_dirty_chunks(&mut self, heightmap: &HeightMap) {
        for chunk in self.chunks.values_mut().filter(|chunk| chunk.dirty) {
            Self::populate_chunk_from_heightmap(chunk, heightmap);
        }
    }

    fn populate_chunk_from_heightmap(chunk: &mut TerrainChunk, heightmap: &HeightMap) {
        chunk.view_dirty = true;
        let half_size = chunk.size * 0.5;
        let border = heightmap.border_size as f32;
        let map_min = -border * heightmap.scale;
        let map_max_x = (heightmap.width.saturating_sub(1) as f32 - border) * heightmap.scale;
        let map_max_z = (heightmap.height.saturating_sub(1) as f32 - border) * heightmap.scale;

        let min_world_x = (chunk.position.x - half_size).clamp(map_min, map_max_x);
        let max_world_x = (chunk.position.x + half_size).clamp(map_min, map_max_x);
        let min_world_z = (chunk.position.z - half_size).clamp(map_min, map_max_z);
        let max_world_z = (chunk.position.z + half_size).clamp(map_min, map_max_z);

        let step_x = heightmap.scale;
        let step_z = heightmap.scale;
        let span_x = (max_world_x - min_world_x).max(step_x);
        let span_z = (max_world_z - min_world_z).max(step_z);

        let samples_x = ((span_x / step_x).ceil() as usize).max(1) + 1;
        let samples_z = ((span_z / step_z).ceil() as usize).max(1) + 1;

        chunk.heights = vec![vec![0.0; samples_x]; samples_z];
        // Cell-aligned chunks sample the height map exactly at its grid.
        let to_index = |world: f32| world / heightmap.scale + border;
        let aligned = |world: f32| (to_index(world) - to_index(world).round()).abs() < 1e-3;
        let cell_index = |world_x: f32, world_z: f32| {
            (aligned(world_x) && aligned(world_z)).then(|| {
                (
                    to_index(world_x).round().max(0.0) as u32,
                    to_index(world_z).round().max(0.0) as u32,
                )
            })
        };

        let mut min_height = f32::INFINITY;
        let mut max_height = f32::NEG_INFINITY;

        for (row_index, row) in chunk.heights.iter_mut().enumerate() {
            let t_z = if samples_z <= 1 {
                0.0
            } else {
                row_index as f32 / (samples_z as f32 - 1.0)
            };
            let world_z = min_world_z + t_z * (max_world_z - min_world_z);

            for (col_index, sample) in row.iter_mut().enumerate() {
                let t_x = if samples_x <= 1 {
                    0.0
                } else {
                    col_index as f32 / (samples_x as f32 - 1.0)
                };
                let world_x = min_world_x + t_x * (max_world_x - min_world_x);

                let height = match cell_index(world_x, world_z) {
                    Some((ix, iz)) => heightmap.world_height_at_index(ix, iz),
                    None => heightmap.get_height_at(world_x, world_z),
                };
                *sample = height;
                min_height = min_height.min(height);
                max_height = max_height.max(height);
            }
        }

        if !min_height.is_finite() || !max_height.is_finite() {
            min_height = 0.0;
            max_height = 0.0;
        }

        // C++ HeightMapRenderObjClass normals: central differences over
        // 2 * MAP_XY_FACTOR, neighbours clamped to the map, read across chunk
        // edges so adjacent chunks light their shared vertices identically.
        chunk.sample_normals.clear();
        let corner = cell_index(min_world_x, min_world_z);
        if let Some((ix0, iz0)) = corner {
            let last_x = heightmap.width.saturating_sub(1);
            let last_z = heightmap.height.saturating_sub(1);
            chunk.sample_normals.reserve(samples_x * samples_z);
            for row in 0..samples_z as u32 {
                for col in 0..samples_x as u32 {
                    let (ix, iz) = ((ix0 + col).min(last_x), (iz0 + row).min(last_z));
                    chunk
                        .sample_normals
                        .push(heightmap.render_normal_at_sample(ix, iz));
                }
            }
        }

        chunk.bounds.min.x = min_world_x;
        chunk.bounds.max.x = max_world_x;
        chunk.bounds.min.z = min_world_z;
        chunk.bounds.max.z = max_world_z;
        chunk.bounds.min.y = min_height;
        chunk.bounds.max.y = max_height;
        chunk.dirty = true;
    }

    /// Create chunks for terrain region
    pub fn create_chunks_for_region(
        &mut self,
        min_pos: Vec3,
        max_pos: Vec3,
        chunk_size: f32,
    ) -> TerrainResult<()> {
        self.grid_origin = Vec2::new(min_pos.x, min_pos.z);
        self.chunk_world_size = chunk_size.max(f32::EPSILON);
        let extent_x = (max_pos.x - min_pos.x).max(chunk_size);
        let extent_z = (max_pos.z - min_pos.z).max(chunk_size);
        let chunks_x = (extent_x / chunk_size).ceil() as i32;
        let chunks_z = (extent_z / chunk_size).ceil() as i32;

        for z in 0..chunks_z {
            for x in 0..chunks_x {
                let chunk_pos = Vec3::new(
                    min_pos.x + (x as f32 + 0.5) * chunk_size,
                    0.0,
                    min_pos.z + (z as f32 + 0.5) * chunk_size,
                );

                let chunk = TerrainChunk::new(self.next_chunk_id, chunk_pos, chunk_size);

                self.spatial_grid.insert((x, z), self.next_chunk_id);
                self.chunks.insert(self.next_chunk_id, chunk);
                self.next_chunk_id += 1;
            }
        }

        self.stats.total_chunks = self.chunks.len() as u32;
        Ok(())
    }

    /// Get chunk by world position
    pub fn get_chunk_at_position(&self, position: &Vec3) -> Option<&TerrainChunk> {
        // Convert world position to grid coordinates
        let chunk_size = self.chunk_world_size;
        let grid_x = ((position.x - self.grid_origin.x) / chunk_size).floor() as i32;
        let grid_z = ((position.z - self.grid_origin.y) / chunk_size).floor() as i32;

        if let Some(&chunk_id) = self.spatial_grid.get(&(grid_x, grid_z)) {
            self.chunks.get(&chunk_id).filter(|chunk| {
                (chunk.bounds.min.x..=chunk.bounds.max.x).contains(&position.x)
                    && (chunk.bounds.min.z..=chunk.bounds.max.z).contains(&position.z)
            })
        } else {
            None
        }
    }

    /// Get mutable chunk by world position
    pub fn get_chunk_at_position_mut(&mut self, position: &Vec3) -> Option<&mut TerrainChunk> {
        let chunk_size = self.chunk_world_size;
        let grid_x = ((position.x - self.grid_origin.x) / chunk_size).floor() as i32;
        let grid_z = ((position.z - self.grid_origin.y) / chunk_size).floor() as i32;

        let chunk_id = self.spatial_grid.get(&(grid_x, grid_z))?;
        let chunk = self.chunks.get_mut(chunk_id).filter(|chunk| {
            (chunk.bounds.min.x..=chunk.bounds.max.x).contains(&position.x)
                && (chunk.bounds.min.z..=chunk.bounds.max.z).contains(&position.z)
        })?;
        chunk.baked_light_revision = None;
        chunk.light_bounds = None;
        chunk.light_mode = None;
        chunk.view_dirty = true;
        Some(chunk)
    }

    /// Update all chunks for the current frame using the stored camera state.
    pub fn update(&mut self) -> TerrainResult<()> {
        self.update_with_dynamic_lights(&[])
    }

    /// Update using the light scene of the game driving this terrain.
    pub fn update_with_dynamic_lights(
        &mut self,
        scene_lights: &[DisplayDynamicLight],
    ) -> TerrainResult<()> {
        let start_time = Instant::now();

        let camera_position = self.camera_position;
        let view = self.view_frustum.view_matrix;
        let projection = self.view_frustum.projection_matrix;
        let inputs = ChunkViewInputs {
            camera: camera_position.to_array().map(f32::to_bits),
            view: view.to_cols_array().map(f32::to_bits),
            projection: projection.to_cols_array().map(f32::to_bits),
        };
        let view_changed = self.last_chunk_view.as_ref() != Some(&inputs);
        self.last_chunk_view = Some(inputs);
        // Fade counters and targets are consumed by the light scene. A bake
        // only observes the ordered lights' current values (HeightMap.cpp).
        if !same_terrain_lights(&self.dynamic_lights, scene_lights) {
            self.dynamic_lights.clear();
            self.dynamic_lights.extend_from_slice(scene_lights);
            self.dynamic_light_revision = self.dynamic_light_revision.wrapping_add(1);
        }
        let light_revision = Some(self.dynamic_light_revision);
        let lights_active = scene_lights.iter().any(|light| light.enabled);

        self.stats.visible_chunks = 0;
        self.stats.rendered_chunks = 0;

        let view_projection = projection * view;
        let fallback_camera_position = view.inverse().transform_point3(Vec3::ZERO);
        // Admit work before scheduling. Distant dirty chunks can remain
        // pending indefinitely and must never wake workers on a quiet frame.
        let mut rebuild = Vec::new();
        for chunk in self.chunks.values_mut() {
            if view_changed || chunk.view_dirty {
                let old_lod = chunk.lod_level;
                chunk.update_lod(&camera_position, &self.config);
                if old_lod != chunk.lod_level {
                    self.stats.lod_transitions += 1;
                }
                chunk.visible = chunk.is_visible_in(view_projection, || fallback_camera_position);
                chunk.view_dirty = false;
            }
            self.stats.visible_chunks += u32::from(chunk.visible);
            let lighting_stale = chunk.baked_light_revision != light_revision
                && !chunk.vertices.is_empty()
                && (lights_active || chunk.dynamic_lit);
            if !chunk.dirty && !lighting_stale {
                continue;
            }
            if !chunk.visible {
                let center = (chunk.bounds.min + chunk.bounds.max) * 0.5;
                let delta = center - camera_position;
                if delta.x * delta.x + delta.z * delta.z > 512.0 * 512.0 {
                    continue;
                }
            }
            if chunk.dirty {
                rebuild.push(chunk);
            } else {
                chunk.apply_managed_lights(scene_lights, lights_active);
                chunk.baked_light_revision = light_revision;
            }
        }

        let bake = |chunk: &mut TerrainChunk| {
            let result = chunk.generate_cell_geometry_with_lights(scene_lights, &self.static_lighting);
            if result.is_ok() {
                chunk.light_bounds = ChunkLightBounds::new(&chunk.vertices);
                chunk.light_mode = Some(ChunkLightMode::for_scene(chunk.light_bounds.as_ref(), scene_lights));
                chunk.baked_light_revision = light_revision;
            }
            (chunk.id, result)
        };
        let mut record = |(id, result): (ChunkId, TerrainResult<()>)| match result {
            Ok(()) => self.stats.geometry_updates += 1,
            Err(error) => log::warn!("Failed to generate geometry for chunk {}: {}", id, error),
        };
        rebuild.sort_unstable_by_key(|chunk| chunk.id);
        if rebuild.len() >= 4 {
            // Indexed parallel collection preserves diagnostic order.
            let results: Vec<_> = rebuild.into_par_iter().map(bake).collect();
            results.into_iter().for_each(record);
        } else {
            for chunk in rebuild {
                record(bake(chunk));
            }
        }

        self.stats.rendered_chunks = self.stats.visible_chunks;
        self.stats.update_time = start_time.elapsed();
        Ok(())
    }

    /// Get all visible chunks for rendering
    pub fn get_visible_chunks(&self) -> Vec<&TerrainChunk> {
        self.chunks.values().filter(|chunk| chunk.visible).collect()
    }

    /// Returns true if a chunk with the specified identifier exists.
    pub fn has_chunk(&self, id: ChunkId) -> bool {
        self.chunks.contains_key(&id)
    }

    /// Retrieve a chunk by identifier.
    pub fn get_chunk(&self, id: ChunkId) -> Option<&TerrainChunk> {
        self.chunks.get(&id)
    }

    /// Apply terrain modification to affected chunks
    pub fn apply_modification(&mut self, modification: &TerrainModification) -> TerrainResult<()> {
        let position = match modification {
            TerrainModification::Raise { position, .. }
            | TerrainModification::Lower { position, .. }
            | TerrainModification::Flatten { position, .. }
            | TerrainModification::CreateCrater { position, .. }
            | TerrainModification::Smooth { position, .. } => *position,
        };

        let radius = match modification {
            TerrainModification::Raise { radius, .. }
            | TerrainModification::Lower { radius, .. }
            | TerrainModification::Flatten { radius, .. }
            | TerrainModification::CreateCrater { radius, .. }
            | TerrainModification::Smooth { radius, .. } => *radius,
        };

        // Find all chunks that might be affected
        let affected_chunks: Vec<ChunkId> = self
            .chunks
            .values()
            .filter(|chunk| {
                let distance = chunk.position.distance(position);
                distance <= radius + chunk.size / 2.0
            })
            .map(|chunk| chunk.id)
            .collect();

        // Apply modification to each affected chunk
        for chunk_id in affected_chunks {
            if let Some(chunk) = self.chunks.get_mut(&chunk_id) {
                chunk.apply_modification(modification)?;
            }
        }

        Ok(())
    }

    /// Get performance statistics
    pub fn get_stats(&self) -> &ChunkManagerStats {
        &self.stats
    }

    /// Clear all chunks
    pub fn clear(&mut self) {
        self.chunks.clear();
        self.spatial_grid.clear();
        self.dynamic_lights.clear();
        self.dynamic_light_revision = 0;
        self.grid_origin = Vec2::ZERO;
        self.next_chunk_id = 1;
        self.stats = ChunkManagerStats::default();
    }
}
