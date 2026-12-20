use super::*;

impl RoadSegment {
    fn runtime_linear_resolution_for_length(length: f32) -> u32 {
        (((length.max(0.0) / MAP_XY_FACTOR) as u32).saturating_add(1)).max(2)
    }

    fn runtime_surface_resolution(
        &self,
        config: &RoadGenerationConfig,
        segment_length: f32,
    ) -> u32 {
        let linear = Self::runtime_linear_resolution_for_length(segment_length);
        if self.control_points.is_empty() {
            linear
        } else {
            config.curve_resolution.max(linear)
        }
    }

    fn runtime_aux_resolution(&self, segment_length: f32) -> u32 {
        let linear = Self::runtime_linear_resolution_for_length(segment_length);
        if self.control_points.is_empty() {
            linear
        } else {
            16u32.max(linear)
        }
    }

    fn horizontal_direction(&self) -> Vec3 {
        let mut direction = self.end - self.start;
        direction.y = 0.0;
        if direction.length_squared() <= 1.0e-6 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            direction.normalize()
        }
    }

    /// Create new road segment
    pub fn new(id: RoadSegmentId, road_id: RoadId, start: Vec3, end: Vec3, width: f32) -> Self {
        Self {
            id,
            road_id,
            start,
            end,
            control_points: Vec::new(),
            width,
            properties: RoadSegmentProperties::default(),
            geometry: None,
            dirty: true,
        }
    }

    /// Add control point for curved segment
    pub fn add_control_point(&mut self, point: Vec3) {
        self.control_points.push(point);
        self.dirty = true;
    }

    /// Get segment length
    pub fn get_length(&self) -> f32 {
        if self.control_points.is_empty() {
            // Straight line distance
            (self.end - self.start).length()
        } else {
            // Approximate curve length using control points
            let mut length = 0.0;
            let mut prev_point = self.start;

            // Sample points along curve
            for i in 1..=20 {
                let t = i as f32 / 20.0;
                let point = self.sample_curve(t);
                length += (point - prev_point).length();
                prev_point = point;
            }

            length
        }
    }

    /// Sample point along curve at parameter t [0,1]
    pub fn sample_curve(&self, t: f32) -> Vec3 {
        if self.control_points.is_empty() {
            // Linear interpolation for straight segment
            self.start + t * (self.end - self.start)
        } else if self.control_points.len() == 1 {
            // Quadratic Bezier curve
            let p0 = self.start;
            let p1 = self.control_points[0];
            let p2 = self.end;

            let inv_t = 1.0 - t;
            p0 * (inv_t * inv_t) + p1 * (2.0 * inv_t * t) + p2 * (t * t)
        } else {
            // Cubic Bezier curve (using first two control points)
            let p0 = self.start;
            let p1 = self.control_points[0];
            let p2 = self.control_points[1];
            let p3 = self.end;

            let inv_t = 1.0 - t;
            let inv_t2 = inv_t * inv_t;
            let inv_t3 = inv_t2 * inv_t;
            let t2 = t * t;
            let t3 = t2 * t;

            p0 * inv_t3 + p1 * (3.0 * inv_t2 * t) + p2 * (3.0 * inv_t * t2) + p3 * t3
        }
    }

    fn sample_tangent_for_resolution(&self, i: u32, resolution: u32) -> Vec3 {
        let tangent = if i < resolution.saturating_sub(1) {
            let next_t = if resolution == 2 {
                1.0
            } else {
                (i + 1) as f32 / (resolution - 1) as f32
            };
            let center_t = if resolution == 2 {
                i as f32
            } else {
                i as f32 / (resolution - 1) as f32
            };
            let center_point = self.sample_curve(center_t);
            let next_point = self.sample_curve(next_t);
            next_point - center_point
        } else {
            let prev_t = if resolution > 1 {
                (i.saturating_sub(1)) as f32 / (resolution - 1) as f32
            } else {
                0.0
            };
            let center_t = if resolution == 2 {
                i as f32
            } else {
                i as f32 / (resolution - 1) as f32
            };
            let center_point = self.sample_curve(center_t);
            let prev_point = self.sample_curve(prev_t);
            center_point - prev_point
        };

        if tangent.length_squared() > 1.0e-8 {
            tangent.normalize()
        } else {
            Vec3::new(1.0, 0.0, 0.0)
        }
    }

    /// Build a stable right/normal basis from a tangent.
    /// Keeps the resulting normal oriented upward when possible for consistent lighting.
    fn build_frame_from_tangent(tangent: Vec3) -> (Vec3, Vec3) {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let mut right = tangent.cross(up);
        if right.length_squared() <= 1.0e-8 {
            right = tangent.cross(Vec3::new(1.0, 0.0, 0.0));
        }
        if right.length_squared() <= 1.0e-8 {
            right = Vec3::new(0.0, 0.0, 1.0);
        } else {
            right = right.normalize();
        }

        let mut normal = right.cross(tangent);
        if normal.length_squared() <= 1.0e-8 {
            normal = up;
        } else {
            normal = normal.normalize();
        }

        if normal.y < 0.0 {
            normal = -normal;
            right = -right;
        }

        (right, normal)
    }

    /// W3DRoadBuffer::loadFloat4PtSection projects all authored columns
    /// before deleting redundant ones. Keep those columns for later bakes.
    pub(in super::super) fn project_overlay_strip(
        &self,
        mut sample_height: impl FnMut(Vec3) -> f32,
    ) -> Option<(Vec<RoadVertex>, Vec<u32>)> {
        let geometry = self.geometry.as_ref()?;
        if geometry.row_height_samples.is_empty() {
            return None;
        }
        let mut vertices = geometry.vertices.clone();
        let mut indices = geometry.indices.clone();
        RoadManager::project_vertices_to_terrain(
            &mut vertices,
            self.properties.elevation,
            true,
            Some(&geometry.row_height_samples),
            &mut sample_height,
        );
        RoadManager::collapse_strip_rows(&mut vertices, &mut indices);
        Some((vertices, indices))
    }

    /// Generate geometry for this segment
    pub fn generate_geometry(&mut self, config: &RoadGenerationConfig) -> TerrainResult<()> {
        if self.runtime_kind_is("ALPHA_JOIN") {
            self.geometry = Some(self.generate_alpha_join_geometry()?);
            self.dirty = false;
            return Ok(());
        }
        if self.runtime_kind_is("SEGMENT") {
            self.geometry = Some(self.generate_w3d_segment_geometry()?);
            self.dirty = false;
            return Ok(());
        }
        if self.runtime_kind_is("CURVE") {
            self.geometry = Some(self.generate_curve_geometry()?);
            self.dirty = false;
            return Ok(());
        }
        if let Some(kind) = self.properties.synthetic_intersection {
            self.geometry = Some(self.generate_synthetic_intersection_geometry(kind)?);
            self.dirty = false;
            return Ok(());
        }

        let segment_length = self.get_length();
        let resolution = self.runtime_surface_resolution(config, segment_length);

        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut uvs = Vec::new();
        let mut colors = Vec::new();
        let mut row_height_samples = Vec::new();

        let half_width = self.width / 2.0;
        let v_count = (((self.width.max(0.0) / MAP_XY_FACTOR) as u32).saturating_add(1))
            .max(2)
            .min(100);

        // Generate vertices along the segment
        for i in 0..resolution {
            let t = if resolution == 2 {
                i as f32
            } else {
                i as f32 / (resolution - 1) as f32
            };
            let center_point = self.sample_curve(t);
            let tangent = self.sample_tangent_for_resolution(i, resolution);
            let (right, normal) = Self::build_frame_from_tangent(tangent);

            // Create vertices for left and right edges
            let left_point = center_point + right * half_width;
            let right_point = center_point - right * half_width;
            let distance_along_road = (t * segment_length) / self.width; // For texture tiling
            let mut row_samples = Vec::with_capacity(v_count as usize);
            for j in 0..v_count {
                let j_factor = if v_count > 1 {
                    j as f32 / (v_count - 1) as f32
                } else {
                    0.0
                };
                row_samples.push(left_point.lerp(right_point, j_factor));
            }

            // Left vertex
            vertices.push(RoadVertex {
                position: [
                    left_point.x,
                    left_point.y + self.properties.elevation,
                    left_point.z,
                ],
                normal: normal.into(),
                tex_coords: [0.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });

            // Right vertex
            vertices.push(RoadVertex {
                position: [
                    right_point.x,
                    right_point.y + self.properties.elevation,
                    right_point.z,
                ],
                normal: normal.into(),
                tex_coords: [1.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });
            row_height_samples.push(row_samples);
        }

        // Generate indices for triangle strips
        for i in 0..(resolution - 1) {
            let base = i * 2;

            // First triangle
            indices.push(base);
            indices.push(base + 2);
            indices.push(base + 1);

            // Second triangle
            indices.push(base + 1);
            indices.push(base + 2);
            indices.push(base + 3);
        }

        // Create geometry
        self.geometry = Some(RoadGeometry {
            vertices,
            indices,
            uvs,
            colors,
            row_height_samples,
            edge_geometry: if config.generate_edges {
                Some(self.generate_edge_geometry()?)
            } else {
                None
            },
            marking_geometry: if config.generate_markings && self.properties.has_markings {
                Some(self.generate_marking_geometry()?)
            } else {
                None
            },
        });

        self.dirty = false;
        Ok(())
    }

    /// Generate edge geometry (shoulders, guardrails)
    fn generate_edge_geometry(&self) -> TerrainResult<EdgeGeometry> {
        let segment_length = self.get_length();
        let resolution = self.runtime_aux_resolution(segment_length);
        let edge_width = (self.width * 0.2).max(1.0);

        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        for i in 0..resolution {
            let t = if resolution == 2 {
                i as f32
            } else {
                i as f32 / (resolution - 1) as f32
            };

            let center_point = self.sample_curve(t);
            let tangent = self.sample_tangent_for_resolution(i, resolution);
            let (right, normal) = Self::build_frame_from_tangent(tangent);

            let half_width = self.width / 2.0;
            let inner_left = center_point + right * half_width;
            let inner_right = center_point - right * half_width;
            let outer_left = inner_left + right * edge_width;
            let outer_right = inner_right - right * edge_width;

            let distance_along_road = (t * segment_length) / self.width;

            // Left edge strip (inner -> outer)
            vertices.push(RoadVertex {
                position: [
                    inner_left.x,
                    inner_left.y + self.properties.elevation,
                    inner_left.z,
                ],
                normal: normal.into(),
                tex_coords: [0.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });
            vertices.push(RoadVertex {
                position: [
                    outer_left.x,
                    outer_left.y + self.properties.elevation,
                    outer_left.z,
                ],
                normal: normal.into(),
                tex_coords: [1.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });

            // Right edge strip (outer -> inner)
            vertices.push(RoadVertex {
                position: [
                    outer_right.x,
                    outer_right.y + self.properties.elevation,
                    outer_right.z,
                ],
                normal: normal.into(),
                tex_coords: [0.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });
            vertices.push(RoadVertex {
                position: [
                    inner_right.x,
                    inner_right.y + self.properties.elevation,
                    inner_right.z,
                ],
                normal: normal.into(),
                tex_coords: [1.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });
        }

        for i in 0..(resolution - 1) {
            let base = i * 4;

            // Left strip
            indices.push(base);
            indices.push(base + 2);
            indices.push(base + 1);
            indices.push(base + 1);
            indices.push(base + 2);
            indices.push(base + 3);

            // Right strip
            let right_base = base + 2;
            indices.push(right_base);
            indices.push(right_base + 2);
            indices.push(right_base + 1);
            indices.push(right_base + 1);
            indices.push(right_base + 2);
            indices.push(right_base + 3);
        }

        Ok(EdgeGeometry {
            vertices,
            indices,
            width: edge_width,
        })
    }

    /// Generate marking geometry (lines, arrows)
    fn generate_marking_geometry(&self) -> TerrainResult<MarkingGeometry> {
        let segment_length = self.get_length();
        let resolution = self.runtime_aux_resolution(segment_length);
        let mark_width = (self.width * 0.05).max(0.1);

        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        for i in 0..resolution {
            let t = if resolution == 2 {
                i as f32
            } else {
                i as f32 / (resolution - 1) as f32
            };

            let center_point = self.sample_curve(t);
            let tangent = self.sample_tangent_for_resolution(i, resolution);
            let (right, normal) = Self::build_frame_from_tangent(tangent);

            let left = center_point + right * (mark_width * 0.5);
            let right_pt = center_point - right * (mark_width * 0.5);
            let distance_along_road = (t * segment_length) / self.width;

            vertices.push(RoadVertex {
                position: [left.x, left.y + self.properties.elevation + 0.02, left.z],
                normal: normal.into(),
                tex_coords: [0.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });
            vertices.push(RoadVertex {
                position: [
                    right_pt.x,
                    right_pt.y + self.properties.elevation + 0.02,
                    right_pt.z,
                ],
                normal: normal.into(),
                tex_coords: [1.0, distance_along_road],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: t * segment_length,
            });
        }

        for i in 0..(resolution - 1) {
            let base = i * 2;
            indices.push(base);
            indices.push(base + 2);
            indices.push(base + 1);

            indices.push(base + 1);
            indices.push(base + 2);
            indices.push(base + 3);
        }

        Ok(MarkingGeometry {
            vertices,
            indices,
            marking_type: MarkingType::CenterLine,
        })
    }
}
