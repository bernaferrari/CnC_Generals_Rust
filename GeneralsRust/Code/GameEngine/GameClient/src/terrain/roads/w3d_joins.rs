use super::*;

impl RoadSegment {
    pub(super) const ROAD_FLOAT_HEIGHT_BIAS: f32 = MAP_HEIGHT_SCALE / 8.0;
    const TEE_WIDTH_ADJUSTMENT: f32 = 1.03;
    const CORNER_RADIUS: f32 = 1.5;
    const TIGHT_CORNER_RADIUS: f32 = 0.5;

    fn runtime_texture_override_value(&self, key: &str) -> Option<&str> {
        let metadata = self.properties.texture_override.as_deref()?;
        metadata.split_whitespace().find_map(|token| {
            let (k, v) = token.split_once('=')?;
            if k == key { Some(v) } else { None }
        })
    }

    pub(crate) fn runtime_texture_override_f32(&self, key: &str) -> Option<f32> {
        self.runtime_texture_override_value(key)
            .and_then(|value| value.parse::<f32>().ok())
            .filter(|value| value.is_finite())
    }

    pub(super) fn runtime_kind_is(&self, expected: &str) -> bool {
        self.runtime_texture_override_value("Kind")
            .map(|kind| kind.eq_ignore_ascii_case(expected))
            .unwrap_or(false)
    }

    /// C++ parity: W3DRoadBuffer::loadFloat4PtSection
    ///
    /// Tessellates a quadrilateral into a strip mesh using bilinear interpolation,
    /// matching the C++ algorithm exactly.  Produces a uCount×2 collapsed grid
    /// (bottom row + top row per column) ready for terrain projection and
    /// strip-row collapse in the follow-up `apply_terrain_heights_and_normals`
    /// pass.
    ///
    /// The bilinear formula mirrors C++:
    /// ```text
    ///   P(i,j) = origin
    ///          + uVector1 * iFactor * (1-jFactor)
    ///          + uVector2 * iFactor * jFactor
    ///          + vVector1 * (1-iFactor) * jFactor
    ///          + vVector2 * iFactor * jFactor
    /// ```
    /// with `uVector2 += (vVector1 - vVector2)` perspective correction.
    ///
    /// UV coordinates are computed via dot-product mapping against the
    /// normalised road direction and road normal, exactly as C++ does.
    fn generate_float4pt_strip_geometry(
        &self,
        loc: Vec3,
        road_normal: Vec3,
        road_vector: Vec3,
        corners: [Vec3; 4], // [bottomLeft, bottomRight, topLeft, topRight]
        u_offset: f32,
        v_offset: f32,
        u_scale: f32,
        v_scale: f32,
    ) -> TerrainResult<RoadGeometry> {
        const MAX_SEG_VERTEX: usize = 500;
        const MAX_SEG_INDEX: usize = 2000;
        const MAX_ROWS: u32 = 100;

        let road_len = road_vector.length().max(1.0e-6);
        let half_height = road_normal.length().max(1.0e-6);

        let mut road_vector_dir = road_vector / road_len;
        road_vector_dir.y = 0.0;
        if road_vector_dir.length_squared() > 1.0e-6 {
            road_vector_dir = road_vector_dir.normalize();
        } else {
            road_vector_dir = Vec3::new(1.0, 0.0, 0.0);
        }

        let mut road_normal_dir = road_normal / half_height;
        road_normal_dir.y = 0.0;
        if road_normal_dir.length_squared() > 1.0e-6 {
            road_normal_dir = road_normal_dir.normalize();
        } else {
            road_normal_dir = Vec3::new(-road_vector_dir.z, 0.0, road_vector_dir.x);
            if road_normal_dir.length_squared() > 1.0e-6 {
                road_normal_dir = road_normal_dir.normalize();
            } else {
                road_normal_dir = Vec3::new(0.0, 0.0, 1.0);
            }
        }

        let u_count = (((road_len / MAP_XY_FACTOR) as u32).saturating_add(1)).max(2);
        let _v_count = (((2.0 * half_height) / MAP_XY_FACTOR) as u32)
            .saturating_add(1)
            .max(2)
            .min(MAX_ROWS);

        let elevation = self.properties.elevation;
        let u_scale = u_scale.max(1.0e-6);
        let v_scale = v_scale.max(1.0e-6);

        let origin = corners[0];
        let u_vector1 = corners[1] - corners[0];
        let mut u_vector2 = corners[3] - corners[2];
        let v_vector1 = corners[2] - corners[0];
        let v_vector2 = corners[3] - corners[1];
        u_vector2 += v_vector1 - v_vector2;

        let mut vertices = Vec::with_capacity((u_count as usize * 2).min(MAX_SEG_VERTEX));
        let mut row_height_samples = Vec::with_capacity(u_count as usize);
        let mut indices =
            Vec::with_capacity(((u_count.saturating_sub(1)) as usize * 6).min(MAX_SEG_INDEX));

        for i in 0..u_count {
            let i_factor = if u_count > 1 {
                i as f32 / (u_count - 1) as f32
            } else {
                0.0
            };
            let i_bar = 1.0 - i_factor;

            let bottom_pos = origin + u_vector1 * i_factor;

            let top_pos = origin + u_vector2 * i_factor + v_vector1 * i_bar + v_vector2 * i_factor;

            let mut row_samples = Vec::with_capacity(_v_count as usize);
            for j in 0.._v_count {
                let j_factor = if _v_count > 1 {
                    j as f32 / (_v_count - 1) as f32
                } else {
                    0.0
                };
                let j_bar = 1.0 - j_factor;
                row_samples.push(
                    origin
                        + u_vector1 * j_bar * i_factor
                        + u_vector2 * j_factor * i_factor
                        + v_vector1 * i_bar * j_factor
                        + v_vector2 * i_factor * j_factor,
                );
            }

            if vertices.len() + 2 > MAX_SEG_VERTEX {
                break;
            }

            let bottom_cur = Vec3::new(bottom_pos.x - loc.x, 0.0, bottom_pos.z - loc.z);
            let top_cur = Vec3::new(top_pos.x - loc.x, 0.0, top_pos.z - loc.z);
            let bottom_u = road_vector_dir.dot(bottom_cur);
            let bottom_v = road_normal_dir.dot(bottom_cur);
            let top_u = road_vector_dir.dot(top_cur);
            let top_v = road_normal_dir.dot(top_cur);

            vertices.push(RoadVertex {
                position: [bottom_pos.x, bottom_pos.y + elevation, bottom_pos.z],
                normal: [0.0, 1.0, 0.0],
                tex_coords: [
                    u_offset + bottom_u / (u_scale * 4.0),
                    v_offset - bottom_v / (v_scale * 4.0),
                ],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: road_len * i_factor,
            });
            vertices.push(RoadVertex {
                position: [top_pos.x, top_pos.y + elevation, top_pos.z],
                normal: [0.0, 1.0, 0.0],
                tex_coords: [
                    u_offset + top_u / (u_scale * 4.0),
                    v_offset - top_v / (v_scale * 4.0),
                ],
                color: [1.0, 1.0, 1.0, 1.0],
                road_distance: road_len * i_factor,
            });
            row_height_samples.push(row_samples);

            if i > 0 && indices.len() + 6 <= MAX_SEG_INDEX {
                let base = i * 2;
                indices.extend_from_slice(&[base - 2, base - 1, base, base - 1, base + 1, base]);
            }
        }

        let uvs = vertices
            .iter()
            .map(|vertex| Vec2::new(vertex.tex_coords[0], vertex.tex_coords[1]))
            .collect();
        let colors = vertices.iter().map(|vertex| vertex.color).collect();
        Ok(RoadGeometry {
            vertices,
            indices,
            uvs,
            colors,
            row_height_samples,
            edge_geometry: None,
            marking_geometry: None,
        })
    }

    fn generate_float_section(
        &self,
        loc: Vec3,
        road_vector_in: Vec3,
        half_height: f32,
        left: f32,
        right: f32,
        u_offset: f32,
        v_offset: f32,
        scale: f32,
    ) -> TerrainResult<RoadGeometry> {
        let mut road_vector = Vec3::new(road_vector_in.x, 0.0, road_vector_in.z);
        if road_vector.length_squared() <= 1.0e-6 {
            road_vector = Vec3::new(1.0, 0.0, 0.0);
        } else {
            road_vector = road_vector.normalize();
        }
        let mut road_normal = Vec3::new(-road_vector.z, 0.0, road_vector.x);
        if road_normal.length_squared() <= 1.0e-6 {
            road_normal = Vec3::new(0.0, 0.0, 1.0);
        } else {
            road_normal = road_normal.normalize();
        }

        road_vector *= right;
        road_normal *= half_height.abs();
        let mut road_left = road_vector;
        road_left = road_left.normalize_or_zero() * left;
        road_vector += road_left;
        let left_center = loc - road_left;

        let bottom_left = left_center - road_normal;
        let bottom_right = bottom_left + road_vector;
        let top_right = bottom_right + road_normal * 2.0;
        let top_left = bottom_left + road_normal * 2.0;

        self.generate_float4pt_strip_geometry(
            loc,
            road_normal,
            road_vector,
            [bottom_left, bottom_right, top_left, top_right],
            u_offset,
            v_offset,
            scale,
            scale,
        )
    }

    pub(super) fn generate_synthetic_intersection_geometry(
        &self,
        kind: RoadSyntheticIntersectionKind,
    ) -> TerrainResult<RoadGeometry> {
        match kind {
            RoadSyntheticIntersectionKind::Tee | RoadSyntheticIntersectionKind::FourWay => {}
            RoadSyntheticIntersectionKind::ThreeWayY => {
                return self.generate_three_way_y_geometry();
            }
            RoadSyntheticIntersectionKind::ThreeWayH => {
                return self.generate_three_way_h_geometry(false);
            }
            RoadSyntheticIntersectionKind::ThreeWayHFlip => {
                return self.generate_three_way_h_geometry(true);
            }
        }

        let loc1 = self.start;
        let loc2 = self.end;
        let road_vector = loc2 - loc1;
        let scale = self.width.max(0.1);
        let width_in_texture = self
            .runtime_texture_override_f32("WidthInTexture")
            .unwrap_or(1.0)
            .max(0.1);
        let tee_factor = scale * Self::TEE_WIDTH_ADJUSTMENT / 2.0;
        let left = width_in_texture * scale / 2.0;
        let right = tee_factor;
        let u_offset = 425.0 / 512.0;
        let v_offset = match kind {
            RoadSyntheticIntersectionKind::Tee => 255.0 / 512.0,
            RoadSyntheticIntersectionKind::FourWay => 425.0 / 512.0,
            RoadSyntheticIntersectionKind::ThreeWayY
            | RoadSyntheticIntersectionKind::ThreeWayH
            | RoadSyntheticIntersectionKind::ThreeWayHFlip => unreachable!(),
        };

        self.generate_float_section(
            loc1,
            road_vector,
            tee_factor,
            left,
            right,
            u_offset,
            v_offset,
            scale,
        )
    }

    fn road_frame_for_w3d_join(&self) -> (Vec3, Vec3, f32) {
        let mut road_vector = self.end - self.start;
        road_vector.y = 0.0;
        let mut road_normal = Vec3::new(-road_vector.z, 0.0, road_vector.x);
        if road_vector.x.abs() < 1.0e-6 && road_vector.z.abs() < 1.0e-6 {
            road_vector = Vec3::new(1.0, 0.0, 0.0);
            road_normal = Vec3::new(0.0, 0.0, 1.0);
        } else {
            road_vector = road_vector.normalize();
            road_normal = road_normal.normalize_or_zero();
        }

        (road_vector, road_normal, self.width.max(0.1))
    }

    fn generate_three_way_y_geometry(&self) -> TerrainResult<RoadGeometry> {
        const U_OFFSET: f32 = 255.0 / 512.0;
        const V_OFFSET: f32 = 226.0 / 512.0;

        let (mut road_vector, mut road_normal, scale) = self.road_frame_for_w3d_join();
        road_vector *= scale;
        road_normal *= scale;
        road_vector *= 1.59;

        let loc = self.start;
        let top_left = loc + road_normal * 0.29 - road_vector * 0.5;
        let bottom_left = top_left - road_normal * 1.08;
        let bottom_right = bottom_left + road_vector;
        let top_right = top_left + road_vector;

        self.generate_float4pt_strip_geometry(
            loc,
            road_normal,
            road_vector,
            [bottom_left, bottom_right, top_left, top_right],
            U_OFFSET,
            V_OFFSET,
            scale,
            scale,
        )
    }

    fn generate_three_way_h_geometry(&self, flip: bool) -> TerrainResult<RoadGeometry> {
        const U_OFFSET: f32 = 202.0 / 512.0;
        const V_OFFSET: f32 = 364.0 / 512.0;

        let (mut road_vector, mut road_normal, scale) = self.road_frame_for_w3d_join();
        let width_in_texture = self
            .runtime_texture_override_f32("WidthInTexture")
            .unwrap_or(1.0)
            .max(0.1);

        road_vector *= scale;
        road_normal *= scale;
        road_normal *= 1.35;

        let loc = self.start;
        let bottom_left = if flip {
            loc - road_normal * 0.20 - road_vector * width_in_texture / 2.0
        } else {
            loc - road_normal * 0.8 - road_vector * width_in_texture / 2.0
        };
        let width = road_vector * width_in_texture / 2.0 + road_vector * 1.2;
        let bottom_right = bottom_left + width;
        let top_right = bottom_right + road_normal;
        let top_left = bottom_left + road_normal;
        if flip {
            road_normal = -road_normal;
        }

        self.generate_float4pt_strip_geometry(
            loc,
            road_normal,
            road_vector,
            [bottom_left, bottom_right, top_left, top_right],
            U_OFFSET,
            V_OFFSET,
            scale,
            scale,
        )
    }

    pub(super) fn generate_alpha_join_geometry(&self) -> TerrainResult<RoadGeometry> {
        const U_OFFSET: f32 = 106.0 / 512.0;
        const V_OFFSET: f32 = 425.0 / 512.0;
        const ALONG_SPAN: f32 = 48.0 / 128.0;
        const EXTRA_NORMAL_SCALE: f32 = 1.0 + (8.0 / 128.0);

        let mut road_dir = self.end - self.start;
        road_dir.y = 0.0;
        if road_dir.length_squared() <= 1.0e-6 {
            road_dir = Vec3::new(1.0, 0.0, 0.0);
        } else {
            road_dir = road_dir.normalize();
        }
        let mut road_normal = Vec3::new(-road_dir.z, 0.0, road_dir.x);
        if road_normal.length_squared() <= 1.0e-6 {
            road_normal = Vec3::new(0.0, 0.0, 1.0);
        } else {
            road_normal = road_normal.normalize();
        }

        let scale = self.width.max(0.1);
        let width_in_texture = self
            .runtime_texture_override_f32("WidthInTexture")
            .unwrap_or(1.0)
            .max(0.1);

        let road_vec = road_dir * (scale * ALONG_SPAN);
        let normal_vec = road_normal * (width_in_texture * EXTRA_NORMAL_SCALE);

        let anchor = self.start;
        let top_left = anchor + normal_vec * 0.5 - road_vec * 0.65;
        let bottom_left = top_left - normal_vec;
        let top_right = top_left + road_vec;
        let bottom_right = bottom_left + road_vec;
        let up_normal = [0.0, 1.0, 0.0];
        let y_bias = self.properties.elevation;

        let _ = up_normal;
        let _ = y_bias;
        self.generate_float4pt_strip_geometry(
            anchor,
            normal_vec,
            road_vec,
            [bottom_left, bottom_right, top_left, top_right],
            U_OFFSET,
            V_OFFSET,
            scale,
            width_in_texture,
        )
    }

    pub(super) fn generate_w3d_segment_geometry(&self) -> TerrainResult<RoadGeometry> {
        const U_OFFSET: f32 = 0.0;
        const V_OFFSET: f32 = 85.0 / 512.0;

        let road_vector = self.end - self.start;
        let mut road_normal = Vec3::new(-road_vector.z, 0.0, road_vector.x);
        if road_normal.length_squared() <= 1.0e-6 {
            road_normal = Vec3::new(0.0, 0.0, 1.0);
        } else {
            road_normal = road_normal.normalize();
        }

        let scale = self.width.max(0.1);
        let width_in_texture = self
            .runtime_texture_override_f32("WidthInTexture")
            .unwrap_or(1.0)
            .max(0.1);
        road_normal *= width_in_texture * scale / 2.0;

        let bottom_left = self.start - road_normal;
        let top_left = self.start + road_normal;
        let bottom_right = self.end - road_normal;
        let top_right = self.end + road_normal;

        self.generate_float4pt_strip_geometry(
            self.start,
            road_normal,
            road_vector,
            [bottom_left, bottom_right, top_left, top_right],
            U_OFFSET,
            V_OFFSET,
            scale,
            scale,
        )
    }

    pub(super) fn generate_curve_geometry(&self) -> TerrainResult<RoadGeometry> {
        let mut road_vector = self.end - self.start;
        road_vector.y = 0.0;
        let mut road_normal = Vec3::new(-road_vector.z, 0.0, road_vector.x);
        if road_vector.length_squared() <= 1.0e-6 {
            road_vector = Vec3::new(1.0, 0.0, 0.0);
            road_normal = Vec3::new(0.0, 0.0, 1.0);
        } else {
            road_vector = road_vector.normalize();
            road_normal = road_normal.normalize_or_zero();
        }

        let curve_radius = self
            .runtime_texture_override_f32("CurveRadius")
            .unwrap_or(Self::CORNER_RADIUS);
        let tight_corner = curve_radius == Self::TIGHT_CORNER_RADIUS;
        let v_offset = if tight_corner {
            425.0 / 512.0
        } else {
            255.0 / 512.0
        };
        let u_offset = 4.0 / 512.0;
        let scale = self.width.max(0.1);
        let width_in_texture = self
            .runtime_texture_override_f32("WidthInTexture")
            .unwrap_or(1.0)
            .max(0.1);
        let curve_height = width_in_texture * scale / 2.0;

        road_vector *= scale;
        road_normal *= curve_height.abs();
        let loc1 = self.start;
        let mut bottom_left = loc1 - road_normal;
        let mut bottom_right = bottom_left + road_vector;
        let mut top_right = bottom_right + road_normal * 2.0;
        let mut top_left = bottom_left + road_normal * 2.0;

        if tight_corner {
            bottom_right = bottom_left + road_vector * 0.5;
            top_right = bottom_right + road_normal * 2.0;
            top_left = bottom_left + road_normal * 2.0;
            bottom_right += road_vector * 0.1;
            bottom_right += road_normal * 0.2;
            bottom_left -= road_normal * 0.1;
            bottom_left -= road_vector * 0.02;
            top_left -= road_vector * 0.02;
            top_right -= road_vector * 0.4;
            top_right += road_normal * 0.2;
        } else {
            bottom_right += road_vector * 0.1;
            bottom_right += road_normal * 0.4;
            bottom_left -= road_normal * 0.2;
            bottom_left -= road_vector * 0.02;
            top_left -= road_vector * 0.02;
            top_right -= road_vector * 0.4;
            top_right += road_normal * 0.4;
        }

        self.generate_float4pt_strip_geometry(
            loc1,
            road_normal,
            road_vector,
            [bottom_left, bottom_right, top_left, top_right],
            u_offset,
            v_offset,
            scale,
            scale,
        )
    }
}
