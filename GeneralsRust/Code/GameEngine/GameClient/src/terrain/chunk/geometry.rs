use super::*;

fn falloff_weight(distance: f32, radius: f32, falloff: f32) -> f32 {
    if radius <= 0.0 {
        return 0.0;
    }

    let normalized = 1.0 - (distance / radius).clamp(0.0, 1.0);
    if normalized <= 0.0 {
        return 0.0;
    }

    if falloff <= 0.0 {
        normalized
    } else {
        normalized.powf(falloff.max(1.0))
    }
}

impl TerrainChunk {
    /// Create a new terrain chunk
    pub fn new(id: ChunkId, position: Vec3, size: f32) -> Self {
        let bounds = ChunkBounds {
            min: Vec3::new(
                position.x - size / 2.0,
                0.0, // Will be updated based on heightmap
                position.z - size / 2.0,
            ),
            max: Vec3::new(
                position.x + size / 2.0,
                0.0, // Will be updated based on heightmap
                position.z + size / 2.0,
            ),
        };

        Self {
            id,
            position,
            lod_level: 0,
            size,
            heights: Vec::new(),
            sample_normals: Vec::new(),
            vertices: Vec::new(),
            base_colors: Vec::new(),
            dynamic_lit: false,
            baked_light_revision: None,
            light_bounds: None,
            light_mode: None,
            view_dirty: true,
            indices: Vec::new(),
            texture_weights: Vec::new(),
            dirty: true,
            visible: false,
            camera_distance: 0.0,
            bounds,
            stats: ChunkStats::default(),
            geometry_revision: 0,
        }
    }

    /// Generate geometry for this chunk based on heightmap
    pub fn generate_geometry(&mut self, resolution: u32) -> TerrainResult<()> {
        self.generate_geometry_with_static_lighting(resolution, &TerrainStaticLighting::default())
    }

    /// Bake this chunk using the definitions admitted by its terrain owner.
    pub fn generate_geometry_with_static_lighting(
        &mut self,
        resolution: u32,
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        self.generate_geometry_with_lights(resolution, &[], static_lighting)
    }

    fn generate_geometry_with_lights(
        &mut self,
        resolution: u32,
        lights: &[DisplayDynamicLight],
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        self.build_geometry(resolution, resolution, lights, static_lighting)
    }

    /// C++ `HeightMapRenderObjClass` mesh: one quad per map cell, vertices at
    /// the cell corners with the exact sample heights. The chunk grid is
    /// cell-aligned (`CHUNK_CELLS`), so neighbouring chunks share their edge
    /// vertices exactly and there is no LOD, as in C++.
    pub fn generate_cell_geometry_with_lights(
        &mut self,
        lights: &[DisplayDynamicLight],
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        let rows = self.heights.len() as u32;
        let cols = self.heights.first().map_or(0, Vec::len) as u32;
        if rows < 2 || cols < 2 {
            return Err(TerrainError::InvalidData(
                "No heightmap data available".to_string(),
            ));
        }
        self.build_geometry(cols, rows, lights, static_lighting)
    }

    fn build_geometry(
        &mut self,
        resolution_x: u32,
        resolution_z: u32,
        lights: &[DisplayDynamicLight],
        static_lighting: &TerrainStaticLighting,
    ) -> TerrainResult<()> {
        if self.heights.is_empty() || resolution_x < 2 || resolution_z < 2 {
            return Err(TerrainError::InvalidData(
                "No heightmap data available".to_string(),
            ));
        }

        self.vertices.clear();
        self.base_colors.clear();
        self.indices.clear();

        let step_x = (self.bounds.max.x - self.bounds.min.x) / (resolution_x as f32 - 1.0);
        let step_z = (self.bounds.max.z - self.bounds.min.z) / (resolution_z as f32 - 1.0);
        // The mesh lands exactly on the height samples: read them directly.
        let on_samples = self.heights.len() == resolution_z as usize
            && self.heights.iter().all(|row| row.len() == resolution_x as usize);
        let map_normals = on_samples
            && self.sample_normals.len() == (resolution_x * resolution_z) as usize;

        // Generate vertices
        for z in 0..resolution_z {
            for x in 0..resolution_x {
                let tex_u = x as f32 / (resolution_x - 1) as f32;
                let tex_v = z as f32 / (resolution_z - 1) as f32;
                let world_x = self.bounds.min.x + (x as f32 * step_x);
                let world_z = self.bounds.min.z + (z as f32 * step_z);

                // Sample the chunk-local height field continuously. The populated height grid
                // matches the source terrain sample density, not the requested mesh resolution.
                let height = if on_samples {
                    self.heights[z as usize][x as usize]
                } else {
                    self.sample_height_bilinear(tex_u, tex_v)
                };

                // Calculate normal using central differences so lighting matches the legacy renderer.
                let normal = if map_normals {
                    self.sample_normals[(z * resolution_x + x) as usize]
                } else {
                    self.compute_normal(tex_u, tex_v)
                };

                // C++ HeightMap.cpp: vb->diffuse = getStaticDiffuse(x,y) then doTheDynamicLight.
                let base_color = super::lighting::static_diffuse_from_normal(normal, static_lighting);
                self.base_colors.push(base_color);
                self.vertices.push(TerrainVertex::from_components(
                    Vec3::new(world_x, height, world_z),
                    normal,
                    (tex_u, tex_v),
                    [0; 4],
                    [0.0; 4],
                    base_color,
                ));
            }
        }

        // C++ cell split p0→p2 (BaseHeightMap.cpp):
        //   p3 ----- p2
        //    |    /  |
        //    |  /    |
        //   p0 ----- p1
        for z in 0..(resolution_z - 1) {
            for x in 0..(resolution_x - 1) {
                let i = z * resolution_x + x;
                let p0 = i;
                let p1 = i + 1;
                let p3 = i + resolution_x;
                let p2 = i + resolution_x + 1;
                self.indices.push(p0);
                self.indices.push(p1);
                self.indices.push(p2);
                self.indices.push(p0);
                self.indices.push(p2);
                self.indices.push(p3);
            }
        }

        // Update bounding box
        self.update_bounds();

        // C++ HeightMap::doTheDynamicLight bakes pulse lights into VB diffuse.
        self.apply_dynamic_lights(lights);

        // Update statistics
        self.stats.vertex_count = self.vertices.len() as u32;
        self.stats.triangle_count = self.indices.len() as u32 / 3;
        self.geometry_revision = self.geometry_revision.wrapping_add(1);

        self.dirty = false;
        Ok(())
    }

    fn sample_height_grid(&self, x: usize, z: usize) -> f32 {
        if self.heights.is_empty() {
            return 0.0;
        }

        let z_idx = z.min(self.heights.len() - 1);
        let x_idx = x.min(self.heights[z_idx].len() - 1);
        self.heights[z_idx][x_idx]
    }

    pub(super) fn sample_height_bilinear(&self, u: f32, v: f32) -> f32 {
        if self.heights.is_empty() {
            return 0.0;
        }

        let max_z = self.heights.len().saturating_sub(1);
        let max_x = self.heights[0].len().saturating_sub(1);
        let sample_x = u.clamp(0.0, 1.0) * max_x as f32;
        let sample_z = v.clamp(0.0, 1.0) * max_z as f32;
        let x0 = sample_x.floor() as usize;
        let z0 = sample_z.floor() as usize;
        let x1 = (x0 + 1).min(max_x);
        let z1 = (z0 + 1).min(max_z);
        let tx = sample_x - x0 as f32;
        let tz = sample_z - z0 as f32;

        let h00 = self.sample_height_grid(x0, z0); // p0
        let h10 = self.sample_height_grid(x1, z0); // p1
        let h01 = self.sample_height_grid(x0, z1); // p3
        let h11 = self.sample_height_grid(x1, z1); // p2
        // Same plane split as HeightMap::get_height_at / C++ fy > fx upper triangle.
        if tz > tx {
            h01 + (1.0 - tz) * (h00 - h01) + tx * (h11 - h01)
        } else {
            h10 + tz * (h11 - h10) + (1.0 - tx) * (h00 - h10)
        }
    }

    fn compute_normal(&self, u: f32, v: f32) -> Vec3 {
        let texel_x = if self.heights.first().map_or(0, Vec::len) > 1 {
            1.0 / (self.heights[0].len() as f32 - 1.0)
        } else {
            1.0
        };
        let texel_z = if self.heights.len() > 1 {
            1.0 / (self.heights.len() as f32 - 1.0)
        } else {
            1.0
        };

        let h_l = self.sample_height_bilinear(u - texel_x, v);
        let h_r = self.sample_height_bilinear(u + texel_x, v);
        let h_u = self.sample_height_bilinear(u, v - texel_z);
        let h_d = self.sample_height_bilinear(u, v + texel_z);

        // Approximate the partial derivatives using central differences.
        // h_l/h_r and h_u/h_d are one source-height sample apart. C++
        // HeightMap.cpp uses a 2 * MAP_XY_FACTOR vector for those samples;
        // dividing by mesh LOD spacing makes the same slope change brightness
        // as the camera zooms between 65/33/17-vertex chunk meshes.
        let sample_step_x = (self.bounds.max.x - self.bounds.min.x)
            / self.heights[0].len().saturating_sub(1).max(1) as f32;
        let sample_step_z = (self.bounds.max.z - self.bounds.min.z)
            / self.heights.len().saturating_sub(1).max(1) as f32;
        let dx = (h_r - h_l) / (2.0 * sample_step_x.max(f32::EPSILON));
        let dz = (h_d - h_u) / (2.0 * sample_step_z.max(f32::EPSILON));

        Vec3::new(-dx, 1.0, -dz).normalize()
    }

    /// Update LOD level based on camera distance
    pub fn update_lod(&mut self, camera_position: &Vec3, config: &TerrainConfig) {
        self.camera_distance = self.position.distance(*camera_position);

        // Keep chunk mesh density aligned with the terrain system's configured LOD bands
        // instead of using a second unrelated hardcoded policy.
        let new_lod = match calculate_terrain_lod(self.camera_distance, config) {
            TerrainLOD::High => 0,
            TerrainLOD::Medium => 1,
            TerrainLOD::Low => 2,
            TerrainLOD::None => {
                if self.camera_distance <= config.lod_far_distance * 2.0 {
                    3
                } else {
                    4
                }
            }
        };

        // The game mesh is one quad per map cell at every distance (C++ has
        // no terrain LOD), so a band change does not dirty the geometry.
        self.lod_level = new_lod;
    }

    /// Update bounding box based on current vertices
    fn update_bounds(&mut self) {
        if self.vertices.is_empty() {
            return;
        }

        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for vertex in &self.vertices {
            let position = vertex.position();
            min_y = min_y.min(position.y);
            max_y = max_y.max(position.y);
        }

        self.view_dirty |= (self.bounds.min.y.to_bits(), self.bounds.max.y.to_bits())
            != (min_y.to_bits(), max_y.to_bits());
        self.bounds.min.y = min_y;
        self.bounds.max.y = max_y;
    }

    /// Check if chunk is visible in view frustum
    pub fn is_visible(&self, frustum: &ViewFrustum) -> bool {
        self.is_visible_in(frustum.projection_matrix * frustum.view_matrix, || {
            frustum.view_matrix.inverse().transform_point3(Vec3::ZERO)
        })
    }

    pub(super) fn is_visible_in(&self, view_proj: Mat4, camera: impl FnOnce() -> Vec3) -> bool {
        let min = self.bounds.min;
        let max = self.bounds.max;
        // Degenerate Y=0 slabs (pre-geometry) sit on the ground plane and
        // must still pass; inflate so a flat AABB is not a zero-thickness test.
        let min_y = min.y.min(0.0);
        let max_y = max.y.max(min_y + 64.0);

        let corners = [
            Vec3::new(min.x, min_y, min.z),
            Vec3::new(max.x, min_y, min.z),
            Vec3::new(min.x, max_y, min.z),
            Vec3::new(max.x, max_y, min.z),
            Vec3::new(min.x, min_y, max.z),
            Vec3::new(max.x, min_y, max.z),
            Vec3::new(min.x, max_y, max.z),
            Vec3::new(max.x, max_y, max.z),
        ];

        // A box is outside only when the same plane rejects all eight
        // corners. Once the intersection is empty, more corners cannot
        // change the result.
        let mut common_outside_planes = 0b11_1111;
        for corner in corners {
            let clip = view_proj * corner.extend(1.0);
            let outside_planes = u8::from(clip.x < -clip.w)
                | (u8::from(clip.x > clip.w) << 1)
                | (u8::from(clip.y < -clip.w) << 2)
                | (u8::from(clip.y > clip.w) << 3)
                | (u8::from(clip.z < 0.0) << 4)
                | (u8::from(clip.z > clip.w) << 5);
            common_outside_planes &= outside_planes;
            if common_outside_planes == 0 {
                return true;
            }
        }

        // C++ HeightMap draws a window around the camera. If the clip test
        // rejects everything (identity/wrong clip space), keep chunks under
        // the look-at so Alpine is not a blue void.
        let camera = camera();
        let pad = (max.x - min.x).abs().max((max.z - min.z).abs()).max(512.0);
        camera.x + pad >= min.x
            && camera.x - pad <= max.x
            && camera.z + pad >= min.z
            && camera.z - pad <= max.z
    }

    /// Apply terrain modification to this chunk
    pub fn apply_modification(&mut self, modification: &TerrainModification) -> TerrainResult<()> {
        // Local edits invalidate the map-wide normals until the next populate.
        self.sample_normals.clear();
        match modification {
            TerrainModification::Raise {
                position,
                radius,
                strength,
                falloff,
            } => {
                self.apply_height_modification(position, *radius, *strength, *falloff)?;
            }
            TerrainModification::Lower {
                position,
                radius,
                strength,
                falloff,
            } => {
                self.apply_height_modification(position, *radius, -*strength, *falloff)?;
            }
            TerrainModification::Flatten {
                position,
                radius,
                target_height,
                falloff,
            } => {
                self.apply_flatten_modification(position, *radius, *target_height, *falloff)?;
            }
            TerrainModification::CreateCrater {
                position,
                radius,
                depth,
            } => {
                self.apply_crater_modification(position, *radius, *depth)?;
            }
            TerrainModification::Smooth {
                position,
                radius,
                strength,
            } => {
                self.apply_smooth_modification(position, *radius, *strength)?;
            }
        }

        self.dirty = true;
        Ok(())
    }

    /// Apply height modification (raise/lower)
    fn apply_height_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        strength: f32,
        falloff: f32,
    ) -> TerrainResult<()> {
        if radius <= 0.0 || self.heights.is_empty() || self.heights[0].is_empty() {
            return Ok(());
        }

        let radius_sq = radius * radius;
        let (rows, cols, step_x, step_z) = self.grid_metrics();

        let mut affected = false;
        for row in 0..rows {
            let world_z = self.bounds.min.z + step_z * row as f32;

            for col in 0..cols {
                let world_x = self.bounds.min.x + step_x * col as f32;

                let dx = world_x - position.x;
                let dz = world_z - position.z;
                let distance_sq = dx * dx + dz * dz;

                if distance_sq > radius_sq {
                    continue;
                }

                let distance = distance_sq.sqrt();
                let weight = falloff_weight(distance, radius, falloff);
                if weight <= 0.0 {
                    continue;
                }

                self.heights[row][col] += strength * weight;
                affected = true;
            }
        }

        if affected {
            self.recompute_vertical_bounds();
            self.dirty = true;
        }

        Ok(())
    }

    /// Apply flatten modification
    fn apply_flatten_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        target_height: f32,
        falloff: f32,
    ) -> TerrainResult<()> {
        if radius <= 0.0 || self.heights.is_empty() || self.heights[0].is_empty() {
            return Ok(());
        }

        let radius_sq = radius * radius;
        let (rows, cols, step_x, step_z) = self.grid_metrics();
        let mut affected = false;

        for row in 0..rows {
            let world_z = self.bounds.min.z + step_z * row as f32;

            for col in 0..cols {
                let world_x = self.bounds.min.x + step_x * col as f32;

                let dx = world_x - position.x;
                let dz = world_z - position.z;
                let distance_sq = dx * dx + dz * dz;

                if distance_sq > radius_sq {
                    continue;
                }

                let distance = distance_sq.sqrt();
                let weight = falloff_weight(distance, radius, falloff);
                if weight <= 0.0 {
                    continue;
                }

                let current = self.heights[row][col];
                self.heights[row][col] = current + (target_height - current) * weight;
                affected = true;
            }
        }

        if affected {
            self.recompute_vertical_bounds();
            self.dirty = true;
        }

        Ok(())
    }

    /// Apply crater modification
    fn apply_crater_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        depth: f32,
    ) -> TerrainResult<()> {
        let depth = depth.abs();
        self.apply_height_modification(position, radius, -depth, 2.0)
    }

    /// Apply smooth modification
    fn apply_smooth_modification(
        &mut self,
        position: &Vec3,
        radius: f32,
        strength: f32,
    ) -> TerrainResult<()> {
        if radius <= 0.0 || self.heights.is_empty() || self.heights[0].is_empty() {
            return Ok(());
        }

        let radius_sq = radius * radius;
        let (rows, cols, step_x, step_z) = self.grid_metrics();
        let mut new_heights = self.heights.clone();
        let mut affected = false;

        let strength = strength.clamp(0.0, 1.0);

        for row in 0..rows {
            let world_z = self.bounds.min.z + step_z * row as f32;

            for col in 0..cols {
                let world_x = self.bounds.min.x + step_x * col as f32;

                let dx = world_x - position.x;
                let dz = world_z - position.z;
                let distance_sq = dx * dx + dz * dz;

                if distance_sq > radius_sq {
                    continue;
                }

                let distance = distance_sq.sqrt();
                let influence = falloff_weight(distance, radius, 1.0);
                if influence <= 0.0 {
                    continue;
                }

                let mut total = 0.0;
                let mut count = 0.0;
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        let nz = (row as isize + dz).clamp(0, rows as isize - 1) as usize;
                        let nx = (col as isize + dx).clamp(0, cols as isize - 1) as usize;
                        total += self.heights[nz][nx];
                        count += 1.0;
                    }
                }

                if count > 0.0 {
                    let average = total / count;
                    let weight = (strength * influence).clamp(0.0, 1.0);
                    new_heights[row][col] =
                        self.heights[row][col] + (average - self.heights[row][col]) * weight;
                    affected = true;
                }
            }
        }

        if affected {
            self.heights = new_heights;
            self.recompute_vertical_bounds();
            self.dirty = true;
        }

        Ok(())
    }

    fn grid_metrics(&self) -> (usize, usize, f32, f32) {
        let rows = self.heights.len();
        let cols = self.heights[0].len();

        let extent_x = (self.bounds.max.x - self.bounds.min.x).max(0.0);
        let extent_z = (self.bounds.max.z - self.bounds.min.z).max(0.0);

        let step_x = if cols > 1 {
            extent_x / (cols as f32 - 1.0)
        } else {
            0.0
        };

        let step_z = if rows > 1 {
            extent_z / (rows as f32 - 1.0)
        } else {
            0.0
        };

        (rows, cols, step_x, step_z)
    }

    fn recompute_vertical_bounds(&mut self) {
        self.view_dirty = true;
        let mut min_height = f32::INFINITY;
        let mut max_height = f32::NEG_INFINITY;

        for row in &self.heights {
            for &sample in row {
                min_height = min_height.min(sample);
                max_height = max_height.max(sample);
            }
        }

        if !min_height.is_finite() || !max_height.is_finite() {
            min_height = 0.0;
            max_height = 0.0;
        }

        self.bounds.min.y = min_height;
        self.bounds.max.y = max_height;
    }
}
