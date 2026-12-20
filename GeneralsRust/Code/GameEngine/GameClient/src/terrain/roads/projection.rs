use super::*;

impl RoadManager {
    fn sanitize_sampled_normal(sampled: Vec3, fallback: [f32; 3]) -> [f32; 3] {
        let mut n = if sampled.length_squared() > 1.0e-8 && sampled.is_finite() {
            sampled.normalize()
        } else {
            Vec3::from_array(fallback)
        };

        if !n.is_finite() || n.length_squared() <= 1.0e-8 {
            n = Vec3::new(0.0, 1.0, 0.0);
        }
        if n.y < 0.0 {
            n = -n;
        }
        n.to_array()
    }

    fn sanitize_sampled_height(sampled: f32, fallback: f32) -> f32 {
        if sampled.is_finite() {
            sampled
        } else {
            fallback
        }
    }

    pub(super) fn project_vertices_to_terrain<F>(
        vertices: &mut [RoadVertex],
        overlay_height: f32,
        clamp_rows: bool,
        row_height_samples: Option<&[Vec<Vec3>]>,
        sample_height: &mut F,
    ) where
        F: FnMut(Vec3) -> f32,
    {
        if clamp_rows {
            let mut pairs = vertices.chunks_exact_mut(2);
            for (row, pair) in (&mut pairs).enumerate() {
                let pos_a = Vec3::new(
                    pair[0].position[0],
                    pair[0].position[1],
                    pair[0].position[2],
                );
                let pos_b = Vec3::new(
                    pair[1].position[0],
                    pair[1].position[1],
                    pair[1].position[2],
                );
                let max_height = row_height_samples
                    .and_then(|samples| samples.get(row))
                    .filter(|samples| !samples.is_empty())
                    .map(|samples| {
                        samples.iter().fold(f32::NEG_INFINITY, |max_height, pos| {
                            let sampled = Self::sanitize_sampled_height(sample_height(*pos), pos.y);
                            max_height.max(sampled)
                        })
                    })
                    .filter(|height| height.is_finite())
                    .unwrap_or_else(|| {
                        let h_a = Self::sanitize_sampled_height(sample_height(pos_a), pos_a.y);
                        let h_b = Self::sanitize_sampled_height(sample_height(pos_b), pos_b.y);
                        h_a.max(h_b)
                    });
                let projected = max_height + RoadSegment::ROAD_FLOAT_HEIGHT_BIAS + overlay_height;
                pair[0].position[1] = projected;
                pair[1].position[1] = projected;
            }

            for vertex in pairs.into_remainder().iter_mut() {
                let pos = Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
                let sampled = Self::sanitize_sampled_height(sample_height(pos), pos.y);
                vertex.position[1] = sampled + RoadSegment::ROAD_FLOAT_HEIGHT_BIAS + overlay_height;
            }
        } else {
            for vertex in vertices.iter_mut() {
                let pos = Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
                let sampled = Self::sanitize_sampled_height(sample_height(pos), pos.y);
                vertex.position[1] = sampled + RoadSegment::ROAD_FLOAT_HEIGHT_BIAS + overlay_height;
            }
        }
    }

    fn reproject_vertex_normals<F>(vertices: &mut [RoadVertex], sample_normal: &mut F)
    where
        F: FnMut(Vec3) -> Vec3,
    {
        for vertex in vertices {
            let pos = Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
            let sampled = sample_normal(pos);
            vertex.normal = Self::sanitize_sampled_normal(sampled, vertex.normal);
        }
    }

    fn apply_vertex_diffuse<F>(vertices: &mut [RoadVertex], sample_diffuse: &mut F)
    where
        F: FnMut(Vec3) -> [f32; 4],
    {
        for vertex in vertices {
            let pos = Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
            let mut color = sample_diffuse(pos);
            for channel in &mut color {
                if !channel.is_finite() {
                    *channel = 1.0;
                } else {
                    *channel = channel.clamp(0.0, 1.0);
                }
            }
            color[3] = 1.0;
            vertex.color = color;
        }
    }

    fn refresh_geometry_colors(geometry: &mut RoadGeometry) {
        geometry.colors = geometry
            .vertices
            .iter()
            .map(|vertex| vertex.color)
            .collect();
    }

    fn rebuild_strip_indices(indices: &mut Vec<u32>, row_count: u32) {
        indices.clear();
        if row_count < 2 {
            return;
        }
        indices.reserve(((row_count - 1) * 6) as usize);
        for i in 0..(row_count - 1) {
            let base = i * 2;
            indices.extend_from_slice(&[base, base + 2, base + 1, base + 1, base + 2, base + 3]);
        }
    }

    pub(super) fn collapse_strip_rows(vertices: &mut Vec<RoadVertex>, indices: &mut Vec<u32>) {
        if vertices.len() < 6 || !vertices.len().is_multiple_of(2) {
            return;
        }

        let row_count = vertices.len() / 2;
        let max_error = MAP_HEIGHT_SCALE * 1.1;
        let mut keep = vec![true; row_count];
        let mut prev_kept = 0usize;

        for cur in 1..(row_count - 1) {
            if !keep[cur] {
                continue;
            }
            let mut next = cur + 1;
            while next < row_count && !keep[next] {
                next += 1;
            }
            if next >= row_count {
                break;
            }

            let prev_u = prev_kept as f32;
            let cur_u = cur as f32;
            let next_u = next as f32;
            let denom = (next_u - prev_u).max(1.0e-6);

            let prev_top = vertices[prev_kept * 2].position[1];
            let cur_top = vertices[cur * 2].position[1];
            let next_top = vertices[next * 2].position[1];
            let interp_top = (prev_top * (cur_u - prev_u) + next_top * (next_u - cur_u)) / denom;

            let prev_bottom = vertices[prev_kept * 2 + 1].position[1];
            let cur_bottom = vertices[cur * 2 + 1].position[1];
            let next_bottom = vertices[next * 2 + 1].position[1];
            let interp_bottom =
                (prev_bottom * (cur_u - prev_u) + next_bottom * (next_u - cur_u)) / denom;

            let top_ok = interp_top >= cur_top && interp_top < (cur_top + max_error);
            let bottom_ok = interp_bottom >= cur_bottom && interp_bottom < (cur_bottom + max_error);
            if top_ok && bottom_ok {
                keep[cur] = false;
                continue;
            }

            prev_kept = cur;
        }

        let kept_rows = keep.iter().filter(|&&k| k).count();
        if kept_rows == row_count {
            Self::rebuild_strip_indices(indices, row_count as u32);
            return;
        }

        let mut compacted = Vec::with_capacity(kept_rows * 2);
        for (row, keep_row) in keep.into_iter().enumerate() {
            if !keep_row {
                continue;
            }
            compacted.push(vertices[row * 2].clone());
            compacted.push(vertices[row * 2 + 1].clone());
        }
        *vertices = compacted;
        Self::rebuild_strip_indices(indices, (vertices.len() / 2) as u32);
    }

    /// Reproject generated road normals against terrain normals sampled in world space.
    ///
    /// This closes the tangent-only fallback and lets roads follow live terrain lighting.
    pub fn apply_terrain_normals<F>(&mut self, mut sample_normal: F)
    where
        F: FnMut(Vec3) -> Vec3,
    {
        if !self.terrain_normals_dirty {
            return;
        }

        for segment in self.segments.values_mut() {
            let Some(geometry) = segment.geometry.as_mut() else {
                continue;
            };

            Self::reproject_vertex_normals(&mut geometry.vertices, &mut sample_normal);

            if let Some(edge) = geometry.edge_geometry.as_mut() {
                Self::reproject_vertex_normals(&mut edge.vertices, &mut sample_normal);
            }

            if let Some(marking) = geometry.marking_geometry.as_mut() {
                Self::reproject_vertex_normals(&mut marking.vertices, &mut sample_normal);
            }
        }

        self.terrain_normals_dirty = false;
    }

    /// Reproject road vertices onto terrain heights and refresh normals.
    ///
    /// This mirrors C++ `loadFloat4PtSection` behavior where road meshes float slightly above
    /// terrain and each strip row is clamped to the maximum sampled height to avoid clipping.
    pub fn apply_terrain_heights_and_normals<FH, FN>(
        &mut self,
        mut sample_height: FH,
        mut sample_normal: FN,
    ) where
        FH: FnMut(Vec3) -> f32,
        FN: FnMut(Vec3) -> Vec3,
    {
        if !self.terrain_normals_dirty {
            return;
        }

        for segment in self.segments.values_mut() {
            let Some(geometry) = segment.geometry.as_mut() else {
                continue;
            };
            // C++ `loadFloat4PtSection` collapses projected rows for all road strips,
            // including synthetic tee/four-way joins and alpha caps.
            let clamp_surface_rows = true;

            Self::project_vertices_to_terrain(
                &mut geometry.vertices,
                segment.properties.elevation,
                clamp_surface_rows,
                Some(&geometry.row_height_samples),
                &mut sample_height,
            );
            if clamp_surface_rows {
                Self::collapse_strip_rows(&mut geometry.vertices, &mut geometry.indices);
            }
            Self::reproject_vertex_normals(&mut geometry.vertices, &mut sample_normal);

            if let Some(edge) = geometry.edge_geometry.as_mut() {
                Self::project_vertices_to_terrain(
                    &mut edge.vertices,
                    segment.properties.elevation,
                    true,
                    None,
                    &mut sample_height,
                );
                Self::reproject_vertex_normals(&mut edge.vertices, &mut sample_normal);
            }

            if let Some(marking) = geometry.marking_geometry.as_mut() {
                Self::project_vertices_to_terrain(
                    &mut marking.vertices,
                    segment.properties.elevation + 0.02,
                    true,
                    None,
                    &mut sample_height,
                );
                Self::reproject_vertex_normals(&mut marking.vertices, &mut sample_normal);
            }
        }

        self.terrain_normals_dirty = false;
    }

    /// Reproject road vertices and refresh C++-style static diffuse lighting.
    ///
    /// C++ `RoadSegment::updateSegLighting` samples `getStaticDiffuse` for each road
    /// vertex after terrain projection and stores an opaque diffuse color in the vertex
    /// buffer. This variant lets terrain callers provide that same world-space diffuse
    /// sample while keeping the existing height/normal-only API intact.
    pub fn apply_terrain_heights_normals_and_diffuse<FH, FN, FD>(
        &mut self,
        mut sample_height: FH,
        mut sample_normal: FN,
        mut sample_diffuse: FD,
    ) where
        FH: FnMut(Vec3) -> f32,
        FN: FnMut(Vec3) -> Vec3,
        FD: FnMut(Vec3) -> [f32; 4],
    {
        if !self.terrain_normals_dirty {
            return;
        }

        for segment in self.segments.values_mut() {
            let Some(geometry) = segment.geometry.as_mut() else {
                continue;
            };

            Self::project_vertices_to_terrain(
                &mut geometry.vertices,
                segment.properties.elevation,
                true,
                Some(&geometry.row_height_samples),
                &mut sample_height,
            );
            Self::collapse_strip_rows(&mut geometry.vertices, &mut geometry.indices);
            Self::reproject_vertex_normals(&mut geometry.vertices, &mut sample_normal);
            Self::apply_vertex_diffuse(&mut geometry.vertices, &mut sample_diffuse);
            Self::refresh_geometry_colors(geometry);

            if let Some(edge) = geometry.edge_geometry.as_mut() {
                Self::project_vertices_to_terrain(
                    &mut edge.vertices,
                    segment.properties.elevation,
                    true,
                    None,
                    &mut sample_height,
                );
                Self::reproject_vertex_normals(&mut edge.vertices, &mut sample_normal);
                Self::apply_vertex_diffuse(&mut edge.vertices, &mut sample_diffuse);
            }

            if let Some(marking) = geometry.marking_geometry.as_mut() {
                Self::project_vertices_to_terrain(
                    &mut marking.vertices,
                    segment.properties.elevation + 0.02,
                    true,
                    None,
                    &mut sample_height,
                );
                Self::reproject_vertex_normals(&mut marking.vertices, &mut sample_normal);
                Self::apply_vertex_diffuse(&mut marking.vertices, &mut sample_diffuse);
            }
        }

        self.terrain_normals_dirty = false;
    }

    pub fn needs_terrain_normal_reprojection(&self) -> bool {
        self.terrain_normals_dirty
    }

    pub(in super::super) fn take_terrain_lighting_invalidation(&mut self) -> bool {
        std::mem::take(&mut self.terrain_normals_dirty)
    }

    pub fn invalidate_terrain_lighting(&mut self) {
        self.terrain_normals_dirty = true;
    }

    /// Check generated segment geometry before rebuilding resident meshes.
    pub(in super::super) fn validate_generated_geometry(&self) -> TerrainResult<()> {
        for segment in self.segments.values() {
            let Some(geometry) = segment.geometry.as_ref() else {
                continue;
            };

            Self::validate_geometry(segment.id, "surface", &geometry.vertices, &geometry.indices)?;

            if let Some(edge) = geometry.edge_geometry.as_ref() {
                Self::validate_geometry(segment.id, "edge", &edge.vertices, &edge.indices)?;
            }
            if let Some(marking) = geometry.marking_geometry.as_ref() {
                Self::validate_geometry(
                    segment.id,
                    "marking",
                    &marking.vertices,
                    &marking.indices,
                )?;
            }
        }
        Ok(())
    }

    fn validate_geometry(
        segment_id: RoadSegmentId,
        label: &str,
        vertices: &[RoadVertex],
        indices: &[u32],
    ) -> TerrainResult<()> {
        if !indices.len().is_multiple_of(3) {
            return Err(TerrainError::InvalidData(format!(
                "Road segment {} {} geometry has non-triangle index count {}",
                segment_id,
                label,
                indices.len()
            )));
        }

        let vertex_count = vertices.len();
        for index in indices {
            if (*index as usize) >= vertex_count {
                return Err(TerrainError::InvalidData(format!(
                    "Road segment {} {} geometry index {} out of bounds {}",
                    segment_id, label, index, vertex_count
                )));
            }
        }

        Ok(())
    }
}
