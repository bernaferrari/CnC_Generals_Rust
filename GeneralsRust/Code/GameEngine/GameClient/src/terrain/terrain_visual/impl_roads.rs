// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

impl TerrainVisualImpl {
    /// Accept immutable road art from this presentation's session.
    pub fn admit_road_presentation(
        &mut self,
        presentation: game_engine::common::ini::ini_road::TerrainRoadPresentation,
    ) {
        if self.road_presentation != presentation {
            self.road_presentation = presentation;
            self.overlay_gpu_meshes_dirty = true;
        }
    }

    /// Export minimap-ready road samples for static map overlays.
    pub fn minimap_road_samples(&self, samples_per_segment: u32) -> Vec<RoadMinimapSample> {
        self.road_system
            .snapshot_minimap_samples(samples_per_segment)
    }

    fn quantize_runtime_road_coord(value: f32) -> i32 {
        (value * 100.0).round() as i32
    }

    fn reverse_road(segment: &mut RuntimeRoadVisualSegment) {
        std::mem::swap(&mut segment.start, &mut segment.end);
        std::mem::swap(&mut segment.start_is_angled, &mut segment.end_is_angled);
        std::mem::swap(&mut segment.start_is_join, &mut segment.end_is_join);
    }

    fn runtime_ground_from_point(point: Vec3) -> Vec2 {
        // Runtime road shaping follows the C++ XY map plane; in Rust terrain space this is XZ.
        Vec2::new(point.x, point.z)
    }

    fn runtime_point_from_ground(ground: Vec2, height: f32) -> [f32; 3] {
        [ground.x, height, ground.y]
    }

    fn runtime_rotate_2d(vector: Vec2, angle: f32) -> Vec2 {
        let sin = angle.sin();
        let cos = angle.cos();
        Vec2::new(
            vector.x * cos - vector.y * sin,
            vector.x * sin + vector.y * cos,
        )
    }

    fn runtime_rotate_about(point: Vec2, center: Vec2, angle: f32) -> Vec2 {
        center + Self::runtime_rotate_2d(point - center, angle)
    }

    fn runtime_line_intersection(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2) -> Option<Vec2> {
        let r = a2 - a1;
        let s = b2 - b1;
        let denom = r.perp_dot(s);
        if denom.abs() <= 1.0e-6 {
            return None;
        }
        let t = (b1 - a1).perp_dot(s) / denom;
        Some(a1 + r * t)
    }

    fn append_runtime_curve_segment(
        curves: &mut Vec<RuntimeRoadVisualSegment>,
        source: &RuntimeRoadVisualSegment,
        start: Vec2,
        end: Vec2,
        height: f32,
    ) {
        if (end - start).length_squared() <= 1.0e-5 {
            return;
        }

        curves.push(RuntimeRoadVisualSegment {
            start: Self::runtime_point_from_ground(start, height),
            end: Self::runtime_point_from_ground(end, height),
            width: source.width.max(0.1),
            template_name: source.template_name.clone(),
            width_in_texture: source.width_in_texture.max(0.0),
            road_type_id: source.road_type_id,
            start_is_angled: false,
            start_is_join: false,
            end_is_angled: false,
            end_is_join: false,
            curve_radius: source.curve_radius,
        });
    }

    fn miter_runtime_road_pair(
        a: &RuntimeRoadVisualSegment,
        b: &RuntimeRoadVisualSegment,
    ) -> Option<super::w3d_overlay_mesh::RoadMiter> {
        let offset_side = |segment: &RuntimeRoadVisualSegment| {
            let start = Vec2::new(segment.start[0], segment.start[2]);
            let end = Vec2::new(segment.end[0], segment.end[2]);
            let delta = end - start;
            let normal = Vec2::new(-delta.y, delta.x).normalize_or_zero()
                * (0.5 * segment.width * segment.width_in_texture);
            (start, end, normal)
        };
        let (a_start, a_end, a_offset) = offset_side(a);
        let (b_start, b_end, b_offset) = offset_side(b);
        let intersection = |side: f32| {
            Self::runtime_line_intersection(
                a_start + a_offset * side,
                a_end + a_offset * side,
                b_start + b_offset * side,
                b_end + b_offset * side,
            )
            .filter(|point| point.is_finite())
            .map(|point| point.to_array())
        };
        Some(super::w3d_overlay_mesh::RoadMiter {
            top: intersection(1.0)?,
            bottom: intersection(-1.0)?,
        })
    }

    fn insert_runtime_curve_segment_at(
        segment_a: &mut RuntimeRoadVisualSegment,
        segment_b: &mut RuntimeRoadVisualSegment,
        miter: &mut Option<super::w3d_overlay_mesh::RoadMiter>,
    ) -> Vec<RuntimeRoadVisualSegment> {
        const DOT_LIMIT: f32 = 0.5;

        if segment_a.road_type_id != segment_b.road_type_id {
            return Vec::new();
        }

        let radius = segment_a.curve_radius.max(0.0) * segment_a.width.max(0.0);
        let source_a = segment_a.clone();
        let shared_height = (segment_a.start[1] + segment_b.end[1]) * 0.5;

        let seg_a_start = Self::runtime_ground_from_point(Vec3::from_array(segment_a.start));
        let seg_a_end = Self::runtime_ground_from_point(Vec3::from_array(segment_a.end));
        let seg_b_start = Self::runtime_ground_from_point(Vec3::from_array(segment_b.start));
        let seg_b_end = Self::runtime_ground_from_point(Vec3::from_array(segment_b.end));

        let original_corner = seg_a_start;

        let mut line1_dir = (seg_a_end - seg_a_start).normalize_or_zero();
        let mut line2_dir = (seg_b_end - seg_b_start).normalize_or_zero();
        if line1_dir.length_squared() <= 1.0e-6 || line2_dir.length_squared() <= 1.0e-6 {
            return Vec::new();
        }

        let turn_cross = line1_dir.perp_dot(line2_dir);
        let turn_right = turn_cross > 0.0;

        let mut pr1;
        let pr2;
        let pr3;
        let mut pr4;
        if turn_right {
            pr1 = seg_a_start;
            pr2 = seg_a_end;
            pr3 = seg_b_start;
            pr4 = seg_b_end;
        } else {
            pr4 = seg_a_start;
            pr3 = seg_a_end;
            pr2 = seg_b_start;
            pr1 = seg_b_end;
            line1_dir = (pr2 - pr1).normalize_or_zero();
            line2_dir = (pr4 - pr3).normalize_or_zero();
        }

        if line1_dir.length_squared() <= 1.0e-6 || line2_dir.length_squared() <= 1.0e-6 {
            return Vec::new();
        }

        let cur_sin = line1_dir.dot(line2_dir).clamp(-1.0, 1.0);
        let angle = cur_sin.acos();
        let count = angle / (PI / 6.0);
        if count < 0.9 || segment_a.start_is_angled || segment_b.end_is_angled || radius <= 1.0e-3 {
            // W3DRoadBuffer::miter shares both offset side intersections
            // without moving either segment's centreline or UV frame.
            *miter = Self::miter_runtime_road_pair(segment_a, segment_b);
            return Vec::new();
        }

        let offset1 = Self::runtime_rotate_2d(line1_dir * radius, -PI / 2.0);
        let offset2 = Self::runtime_rotate_2d(line2_dir * radius, -PI / 2.0);

        let offset_intersection = Self::runtime_line_intersection(
            pr1 + offset1,
            pr2 + offset1,
            pr3 + offset2,
            pr4 + offset2,
        );
        let Some(mut p_int1) = offset_intersection else {
            return Vec::new();
        };

        let cross1_intersection =
            Self::runtime_line_intersection(p_int1, p_int1 - offset2, pr3, pr4);
        let cross2_intersection =
            Self::runtime_line_intersection(p_int1, p_int1 - offset1, pr1, pr2);
        let (Some(cross1), Some(p_int3)) = (cross1_intersection, cross2_intersection) else {
            return Vec::new();
        };
        p_int1 = cross1;

        let dot1 = line2_dir.dot(p_int1 - pr3);
        let dot2 = line1_dir.dot(pr2 - p_int3);
        if dot1 < DOT_LIMIT || dot2 < DOT_LIMIT {
            segment_a.start = Self::runtime_point_from_ground(original_corner, segment_a.start[1]);
            segment_b.end = Self::runtime_point_from_ground(original_corner, segment_b.end[1]);
            *miter = Self::miter_runtime_road_pair(segment_a, segment_b);
            return Vec::new();
        }

        pr4 = p_int1;
        let mut curves = Vec::new();

        let angle_step = -PI / 6.0;
        let mut pt2 = pr4;
        let mut pt1 = pr3;
        let mut direction = pt1 - pt2;
        let mut center_of_curve = Vec2::new(-direction.y, direction.x).normalize_or_zero();
        if center_of_curve.length_squared() <= 1.0e-6 {
            return Vec::new();
        }
        center_of_curve *= radius;
        center_of_curve += pt2;

        pt2 = Self::runtime_rotate_about(pt2, center_of_curve, angle_step);
        direction = Self::runtime_rotate_2d(direction, angle_step);
        pt1 = pt2 + direction;
        Self::append_runtime_curve_segment(&mut curves, &source_a, pt2, pt1, shared_height);

        if count > 2.0 {
            let mut i = 2_i32;
            while (i as f32) < count {
                direction = Self::runtime_rotate_2d(direction, angle_step);
                pt2 = Self::runtime_rotate_about(pt2, center_of_curve, angle_step);
                pt1 = pt2 + direction;
                Self::append_runtime_curve_segment(&mut curves, &source_a, pt2, pt1, shared_height);
                i += 1;
            }
        }

        pr1 = p_int3;
        if count > 1.0 {
            pt2 = pr1;
            pt1 = pr1 + pr1 - pr2;
            direction = pt1 - pt2;
            pt1 = pt2 + direction;
            Self::append_runtime_curve_segment(&mut curves, &source_a, pt2, pt1, shared_height);
        }

        if turn_right {
            segment_a.start = Self::runtime_point_from_ground(pr1, segment_a.start[1]);
            segment_b.end = Self::runtime_point_from_ground(pr4, segment_b.end[1]);
        } else {
            segment_a.start = Self::runtime_point_from_ground(pr4, segment_a.start[1]);
            segment_b.end = Self::runtime_point_from_ground(pr1, segment_b.end[1]);
        }

        curves
    }

    fn insert_runtime_curve_segments(
        ordered_segments: &mut Vec<RuntimeRoadVisualSegment>,
        topology: &[RuntimeRoadEndpointTopology],
    ) -> Vec<[Option<super::w3d_overlay_mesh::RoadMiter>; 2]> {
        let original_segment_count = ordered_segments.len().min(topology.len());
        let mut miters = vec![[None; 2]; original_segment_count];
        if original_segment_count <= 1 {
            return miters;
        }

        // Chains can be authored out of order, with either end first.
        // Match the two incident edges by position, never by list adjacency.
        // Only degree-two corners belong here. Junctions have their own mesh.
        use game_engine::common::fast_hash::FxHashMap;
        let mut pending = FxHashMap::with_capacity_and_hasher(original_segment_count, Default::default());
        for i in 0..original_segment_count {
            for (side, count) in [topology[i].start_count, topology[i].end_count].into_iter().enumerate() {
                if count != 1 { continue; }
                let edge = &ordered_segments[i];
                let point = [edge.start, edge.end][side];
                let key = (edge.road_type_id, point.map(Self::quantize_runtime_road_coord));
                let Some((other, end)) = pending.remove(&key) else {
                    pending.insert(key, (i, side));
                    continue;
                };
                if other == i { continue; }
                let (a, b, a_end, b_end) = if side == 0 && end == 1 {
                    (i, other, side, end)
                } else {
                    (other, i, end, side)
                };
                let mut outgoing = ordered_segments[a].clone();
                let mut incoming = ordered_segments[b].clone();
                if a_end == 1 { Self::reverse_road(&mut outgoing); }
                if b_end == 0 { Self::reverse_road(&mut incoming); }
                let mut miter = None;
                let curves = Self::insert_runtime_curve_segment_at(&mut outgoing, &mut incoming, &mut miter);
                if curves.is_empty() {
                    if let Some(join) = miter.or_else(|| Self::miter_runtime_road_pair(&outgoing, &incoming)) {
                        let flipped = super::w3d_overlay_mesh::RoadMiter { top: join.bottom, bottom: join.top };
                        miters[a][a_end] = Some(if a_end == 1 { flipped } else { join });
                        miters[b][b_end] = Some(if b_end == 0 { flipped } else { join });
                    }
                } else {
                    if a_end == 1 { Self::reverse_road(&mut outgoing); }
                    if b_end == 0 { Self::reverse_road(&mut incoming); }
                    ordered_segments[a] = outgoing;
                    ordered_segments[b] = incoming;
                    ordered_segments.extend(curves);
                }
            }
        }
        miters
    }

    fn runtime_xp_sign(v1: Vec2, v2: Vec2) -> i32 {
        let cross = v1.perp_dot(v2);
        if cross < 0.0 {
            -1
        } else if cross > 0.0 {
            1
        } else {
            0
        }
    }

    fn runtime_closest_point_on_segment(point: Vec2, a: Vec2, b: Vec2) -> Vec2 {
        let ab = b - a;
        let denom = ab.length_squared();
        if denom <= 1.0e-6 {
            return a;
        }
        let t = ((point - a).dot(ab) / denom).clamp(0.0, 1.0);
        a + ab * t
    }

    fn runtime_adjust_stacking(
        stackings: &mut HashMap<u32, i32>,
        top_unique_id: u32,
        bottom_unique_id: u32,
    ) {
        let Some(top_stacking) = stackings.get(&top_unique_id).copied() else {
            return;
        };
        let Some(bottom_stacking) = stackings.get(&bottom_unique_id).copied() else {
            return;
        };
        if top_stacking > bottom_stacking {
            return;
        }

        let new_stacking = bottom_stacking;
        for stacking in stackings.values_mut() {
            if *stacking > new_stacking {
                *stacking += 1;
            }
        }
        if let Some(stacking) = stackings.get_mut(&top_unique_id) {
            *stacking = new_stacking + 1;
        }
    }

    fn runtime_find_cross_type_join_vector(
        loc: Vec2,
        join_vector: Vec2,
        unique_id: u32,
        ordered_segments: &[RuntimeRoadVisualSegment],
        base_segment_count: usize,
    ) -> Option<(u32, Vec2)> {
        let mut new_vector = join_vector;
        for segment in ordered_segments.iter().take(base_segment_count) {
            if segment.road_type_id == unique_id {
                continue;
            }

            let loc1 = Self::runtime_ground_from_point(Vec3::from_array(segment.start));
            let loc2 = Self::runtime_ground_from_point(Vec3::from_array(segment.end));
            let half_width = segment.width.max(0.1) * 0.5;
            let bounds_min = Vec2::new(
                loc1.x.min(loc2.x) - half_width,
                loc1.y.min(loc2.y) - half_width,
            );
            let bounds_max = Vec2::new(
                loc1.x.max(loc2.x) + half_width,
                loc1.y.max(loc2.y) + half_width,
            );
            if loc.x < bounds_min.x
                || loc.y < bounds_min.y
                || loc.x > bounds_max.x
                || loc.y > bounds_max.y
            {
                continue;
            }

            let closest = Self::runtime_closest_point_on_segment(loc, loc1, loc2);
            let dist = (closest - loc).length();
            if dist >= segment.width.max(0.1) * 0.55 {
                continue;
            }

            let mut road_vec = loc2 - loc1;
            if Self::runtime_xp_sign(road_vec, join_vector) == 1 {
                road_vec = Self::runtime_rotate_2d(road_vec, PI / 2.0);
            } else {
                road_vec = Self::runtime_rotate_2d(road_vec, -PI / 2.0);
            }
            new_vector = road_vec;
            return Some((segment.road_type_id, new_vector));
        }
        None
    }

    fn synthesize_runtime_cross_type_join_segments(
        ordered_segments: &[RuntimeRoadVisualSegment],
        topology: &[RuntimeRoadEndpointTopology],
    ) -> (Vec<RuntimeRoadVisualSegment>, HashMap<u32, i32>) {
        let base_segment_count = ordered_segments.len().min(topology.len());
        let mut stackings: HashMap<u32, i32> = HashMap::new();
        let mut next_stacking = 0_i32;
        for segment in ordered_segments.iter() {
            stackings.entry(segment.road_type_id).or_insert_with(|| {
                let stacking = next_stacking;
                next_stacking += 1;
                stacking
            });
        }

        let mut joins = Vec::new();
        for (index, segment) in ordered_segments.iter().take(base_segment_count).enumerate() {
            let Some(endpoint) = topology.get(index).copied() else {
                continue;
            };

            let (is_start_endpoint, loc1, loc2) = if endpoint.end_count == 0 && segment.end_is_join
            {
                (
                    false,
                    Vec3::from_array(segment.end),
                    Vec3::from_array(segment.start),
                )
            } else if endpoint.start_count == 0 && segment.start_is_join {
                (
                    true,
                    Vec3::from_array(segment.start),
                    Vec3::from_array(segment.end),
                )
            } else {
                continue;
            };

            let loc1_2d = Self::runtime_ground_from_point(loc1);
            let loc2_2d = Self::runtime_ground_from_point(loc2);
            let mut road_vector = (loc2_2d - loc1_2d).normalize_or_zero();
            if road_vector.length_squared() <= 1.0e-6 {
                continue;
            }

            let mut join_vector = road_vector;
            let other_id = Self::runtime_find_cross_type_join_vector(
                loc1_2d,
                join_vector,
                segment.road_type_id,
                ordered_segments,
                base_segment_count,
            );
            if let Some((other_unique_id, resolved)) = other_id {
                join_vector = resolved;
                Self::runtime_adjust_stacking(
                    &mut stackings,
                    segment.road_type_id,
                    other_unique_id,
                );
            } else {
                join_vector *= 100.0;
            }

            let road_normal = Vec2::new(-road_vector.y, road_vector.x);
            let join_normal = Vec2::new(-join_vector.y, join_vector.x);
            let half_effective_width =
                (segment.width.max(0.1) * segment.width_in_texture.max(0.1)) * 0.5;

            let upper_start = loc1_2d + road_normal * half_effective_width;
            let upper_end = loc2_2d + road_normal * half_effective_width;
            let lower_start = loc1_2d - road_normal * half_effective_width;
            let lower_end = loc2_2d - road_normal * half_effective_width;

            let join_line_end = loc1_2d + join_normal;
            let top_intersection =
                Self::runtime_line_intersection(loc1_2d, join_line_end, upper_start, upper_end)
                    .unwrap_or(upper_start);
            let bottom_intersection =
                Self::runtime_line_intersection(loc1_2d, join_line_end, lower_start, lower_end)
                    .unwrap_or(lower_start);

            let width_denom = (segment.width.max(0.1) * segment.width_in_texture.max(0.1)).max(0.1);
            let scale_adjustment = (bottom_intersection - top_intersection).length() / width_denom;
            let join_width = segment.width.max(0.1);
            let join_width_in_texture = (segment.width * scale_adjustment.max(0.1)).max(0.1);

            let join_start_height = if is_start_endpoint {
                segment.start[1]
            } else {
                segment.end[1]
            };
            joins.push(RuntimeRoadVisualSegment {
                start: Self::runtime_point_from_ground(loc1_2d, join_start_height),
                end: Self::runtime_point_from_ground(loc1_2d + join_vector, join_start_height),
                width: join_width,
                template_name: "__SYNTH_ALPHA_JOIN__".to_string(),
                width_in_texture: join_width_in_texture,
                road_type_id: segment.road_type_id,
                start_is_angled: false,
                start_is_join: false,
                end_is_angled: false,
                end_is_join: false,
                curve_radius: segment.curve_radius,
            });
        }

        (joins, stackings)
    }

    fn runtime_road_priority_for_type(
        stackings: &HashMap<u32, i32>,
        road_type_id: u32,
        base_priority: u8,
    ) -> u8 {
        let stacking = stackings.get(&road_type_id).copied().unwrap_or_default();
        base_priority.saturating_add(stacking.max(0).min(i32::from(u8::MAX - base_priority)) as u8)
    }

    fn order_runtime_road_segments(
        segments: &[RuntimeRoadVisualSegment],
    ) -> Vec<RuntimeRoadVisualSegment> {
        use game_engine::common::fast_hash::{FxHashMap, FxHashSet};

        // Stable input ids let the endpoint index survive insertions into the
        // ordered list. None denotes an endpoint shared by multiple road ends.
        let mut endpoint_connections =
            FxHashMap::with_capacity_and_hasher(segments.len() * 2, Default::default());
        let mut existing_segments =
            FxHashSet::with_capacity_and_hasher(segments.len(), Default::default());
        let mut ordered = Vec::with_capacity(segments.len());
        for (id, segment) in segments.iter().enumerate() {
            let start = segment.start.map(Self::quantize_runtime_road_coord);
            let end = segment.end.map(Self::quantize_runtime_road_coord);
            let span = (segment.road_type_id, start.min(end), start.max(end));
            if !existing_segments.insert(span) {
                continue;
            }

            let start_key = (segment.road_type_id, start);
            let end_key = (segment.road_type_id, end);
            let start_connection: Option<(usize, bool)> =
                endpoint_connections.get(&start_key).copied().flatten();
            let end_connection: Option<(usize, bool)> =
                endpoint_connections.get(&end_key).copied().flatten();

            let (position, flipped) = if start_connection.is_none() && end_connection.is_none() {
                (ordered.len(), false)
            } else {
                // W3DRoadBuffer::addMapObject takes the earliest matching road.
                // When both endpoints match that road, the second determines
                // the flip and a match at either road's start inserts after it.
                ordered
                    .iter()
                    .enumerate()
                    .find_map(|(position, (existing_id, _))| {
                        let start = start_connection
                            .filter(|(connected, _)| connected == existing_id)
                            .map(|(_, at_start)| at_start);
                        let end = end_connection
                            .filter(|(connected, _)| connected == existing_id)
                            .map(|(_, at_start)| at_start);
                        let flip = end.map(|at_start| !at_start).or(start)?;
                        let insert_after = start == Some(true) || end == Some(true);
                        Some((position + usize::from(insert_after), flip))
                    })
                    .unwrap_or((ordered.len(), false))
            };
            let mut candidate = segment.clone();
            if flipped {
                Self::reverse_road(&mut candidate);
            }
            ordered.insert(position, (id, candidate));

            for (key, at_start) in [(start_key, !flipped), (end_key, flipped)] {
                endpoint_connections
                    .entry(key)
                    .and_modify(|connection| *connection = None)
                    .or_insert(Some((id, at_start)));
            }
        }
        ordered.into_iter().map(|(_, segment)| segment).collect()
    }

    fn compute_runtime_road_topology(
        ordered_segments: &[RuntimeRoadVisualSegment],
    ) -> Vec<RuntimeRoadEndpointTopology> {
        use game_engine::common::fast_hash::FxHashMap;

        if ordered_segments.len() <= 1 {
            return vec![RuntimeRoadEndpointTopology::default(); ordered_segments.len()];
        }

        let mut endpoints = FxHashMap::with_capacity_and_hasher(
            ordered_segments.len() * 2,
            Default::default(),
        );
        let mut segment_endpoints = Vec::with_capacity(ordered_segments.len());
        for (index, segment) in ordered_segments.iter().enumerate() {
            let start = (
                segment.road_type_id,
                segment.start.map(Self::quantize_runtime_road_coord),
            );
            let end = (
                segment.road_type_id,
                segment.end.map(Self::quantize_runtime_road_coord),
            );
            for key in [start, end] {
                let (count, last) = endpoints.entry(key).or_insert((0u32, index));
                *count += 1;
                *last = index;
            }
            segment_endpoints.push((start, end));
        }

        // W3DRoadBuffer::updateCountsAndFlags only compares different segments.
        // Two coincident ends on another segment each count, and only the
        // final segment in the existing road order retains its last flag.
        segment_endpoints
            .into_iter()
            .enumerate()
            .map(|(index, (start, end))| {
                let own_endpoints = 1 + u32::from(start == end);
                let (start_count, start_last) = endpoints[&start];
                let (end_count, end_last) = endpoints[&end];
                RuntimeRoadEndpointTopology {
                    start_count: start_count - own_endpoints,
                    end_count: end_count - own_endpoints,
                    start_last: start_last == index,
                    end_last: end_last == index,
                }
            })
            .collect()
    }

    // W3DRoadBuffer::insertTee, offsetH and offset3Way. Each endpoint
    // points away from the junction regardless of map segment order.
    fn shape_runtime_tee(
        segments: &mut [RuntimeRoadVisualSegment],
        miters: &mut [[Option<super::w3d_overlay_mesh::RoadMiter>; 2]],
        arms: &[(usize, usize, Vec2); 3],
        join: &mut RuntimeRoadVisualSegment,
    ) {
        let [a, b, c] = *arms;
        let mut best = (c, b, a);
        for candidate in [(a, c, b), (a, b, c)] {
            if candidate
                .0
                .2
                .dot(candidate.1.2)
                .total_cmp(&best.0.2.dot(best.1.2))
                .is_lt()
            {
                best = candidate;
            }
        }
        let (a, b, c) = best;
        let Some(up) = (b.2 - a.2).try_normalize() else {
            return;
        };
        let mirror = up.perp_dot(c.2) < 0.0;
        let tee = up.perp() * if mirror { -1.0 } else { 1.0 };
        let (left, right, branch, reach) = if up.dot(c.2).abs() > 0.5 {
            let flip = tee.perp_dot(c.2) > 0.0;
            join.template_name = if flip { "__SYNTH_H_FLIP__" } else { "__SYNTH_H__" }.into();
            let (left, right) = if flip != mirror { (2.05, 0.46) } else { (0.46, 2.05) };
            let arm = if flip { tee + tee.perp() } else { tee - tee.perp() };
            (left, right, arm.normalize(), 2.10)
        } else {
            (1.0, 1.0, tee, 1.0)
        };
        let anchor = (Vec3::from_array(join.start) + Vec3::from_array(join.end)) * 0.5;
        let origin = Self::runtime_ground_from_point(anchor);
        let half = join.width * 0.5;
        join.start = anchor.to_array();
        join.end = Self::runtime_point_from_ground(origin + tee * half, anchor.y);
        for ((index, side, _), axis, distance) in
            [(a, -up, left), (b, up, right), (c, branch, reach)]
        {
            let center = origin + axis * (half * distance);
            let segment = &mut segments[index];
            let point = if side == 0 { &mut segment.start } else { &mut segment.end };
            *point = Self::runtime_point_from_ground(center, point[1]);
            let normal = axis.perp() * (half * join.width_in_texture)
                * if side == 0 { 1.0 } else { -1.0 };
            miters[index][side] = Some(super::w3d_overlay_mesh::RoadMiter {
                top: (center + normal).to_array(),
                bottom: (center - normal).to_array(),
            });
        }
    }

    fn synthesize_runtime_intersection_segments(
        ordered_segments: &mut [RuntimeRoadVisualSegment],
        miters: &mut [[Option<super::w3d_overlay_mesh::RoadMiter>; 2]],
        topology: &[RuntimeRoadEndpointTopology],
    ) -> Vec<RuntimeRoadVisualSegment> {
        let mut candidates = BTreeMap::new();
        for (index, (segment, ends)) in ordered_segments.iter().zip(topology).enumerate() {
            let width = if segment.width.is_finite() && segment.width > 0.1 {
                segment.width
            } else {
                8.0
            };
            let texture_width = segment.width_in_texture.max(0.0);
            for (side, point, other, count) in [
                (0, segment.start, segment.end, ends.start_count),
                (1, segment.end, segment.start, ends.end_count),
            ] {
                let Some(kind) = RuntimeRoadIntersectionKind::from_endpoint_count(count) else {
                    continue;
                };
                let anchor = Vec3::from_array(point);
                let mut direction = Vec3::from_array(other) - anchor;
                direction.y = 0.0;
                if direction.length_squared() <= 1.0e-6 {
                    continue;
                }
                direction = direction.normalize();
                let key = (segment.road_type_id, point.map(Self::quantize_runtime_road_coord));
                let (_, arms) = candidates.entry(key)
                    .and_modify(|(join, _): &mut (RuntimeRoadIntersectionCandidate, _)| {
                        join.add_contribution(anchor, width, texture_width, direction, kind);
                    })
                    .or_insert_with(|| (RuntimeRoadIntersectionCandidate::new(
                        segment.road_type_id, kind, anchor, width, texture_width, direction,
                    ), Vec::new()));
                arms.push((index, side, Self::runtime_ground_from_point(direction)));
            }
        }

        let mut synthesized = Vec::new();
        for (candidate, arms) in candidates.into_values() {
            let Some(mut join) = candidate.into_runtime_segment() else {
                continue;
            };
            if join.template_name.ends_with("_FourWay") {
                join.template_name = "__SYNTH_FOUR_WAY__".into();
            } else {
                join.template_name = "__SYNTH_TEE__".into();
                if let Ok(three) = arms.as_slice().try_into() {
                    Self::shape_runtime_tee(ordered_segments, miters, three, &mut join);
                }
            }
            synthesized.push(join);
        }

        synthesized
    }

    /// Replace runtime road mesh sources with map-bridge spans parsed by TerrainLogic.
    pub fn set_runtime_bridge_segments(
        &mut self,
        bridge_segments: &[([f32; 3], [f32; 3], f32, String)],
    ) -> TerrainResult<()> {
        self.set_runtime_map_road_segments(&[], bridge_segments)
    }

    fn refresh_road_impact_surfaces(&mut self) {
        let surfaces = self.height_map.as_ref().map_or_else(RoadImpactSurfaces::default, |map| {
            RoadImpactSurfaces::rasterize(map, &self.impact_road_segments)
        });
        self.road_impact_surfaces = surfaces;
        self.scorches.scorches_in_buffer = 0;
        self.scorch_meshes.clear();
    }

    /// Replace runtime road mesh sources with map roads and bridges parsed from map objects.
    pub fn set_runtime_map_road_segments(
        &mut self,
        road_segments: &[RuntimeRoadVisualSegment],
        bridge_segments: &[([f32; 3], [f32; 3], f32, String)],
    ) -> TerrainResult<()> {
        self.impact_road_segments = road_segments.to_vec();
        self.refresh_road_impact_surfaces();
        // Grass leaves room for the roads.
        self.chunk_meshes.clear();
        self.road_system.clear();
        self.road_meshes.clear();
        self.bridge_meshes.clear();
        self.scorch_meshes.clear();
        self.overlay_gpu_meshes_dirty = true;

        let mut ordered_road_segments = Self::order_runtime_road_segments(road_segments);
        let endpoint_topology = Self::compute_runtime_road_topology(&ordered_road_segments);
        let mut miters = Self::insert_runtime_curve_segments(&mut ordered_road_segments, &endpoint_topology);
        let synthetic_road_segments = Self::synthesize_runtime_intersection_segments(
            &mut ordered_road_segments,
            &mut miters,
            &endpoint_topology,
        );
        let (alpha_join_segments, road_stackings) =
            Self::synthesize_runtime_cross_type_join_segments(
                &ordered_road_segments,
                &endpoint_topology,
            );

        for (index, road_segment) in ordered_road_segments.iter().enumerate() {
            let start = Vec3::from_array(road_segment.start);
            let end = Vec3::from_array(road_segment.end);
            let span = end - start;
            if !span.is_finite() || span.length_squared() <= 1.0e-4 {
                continue;
            }

            let resolved_width = if road_segment.width.is_finite() && road_segment.width > 0.1 {
                road_segment.width
            } else {
                8.0
            };
            let road_id = self.road_system.create_road(
                format!("TerrainRoad_{index}"),
                RoadType::AsphaltRoad {
                    condition: RoadCondition::Good,
                    lane_markings: !(road_segment.start_is_join || road_segment.end_is_join),
                },
            );
            let segment_id =
                self.road_system
                    .create_segment(road_id, start, end, Some(resolved_width))?;
            if let Some(road) = self.road_system.get_road_mut(road_id) {
                if !road_segment.template_name.is_empty() {
                    road.name = road_segment.template_name.clone();
                }
                road.priority = Self::runtime_road_priority_for_type(
                    &road_stackings,
                    road_segment.road_type_id,
                    20,
                );
            }
            if let Some(segment) = self.road_system.get_segment_mut(segment_id) {
                let topology = endpoint_topology.get(index).copied().unwrap_or_default();
                segment.properties.w3d_miters = miters.get(index).copied().unwrap_or([None; 2]);
                segment.properties.texture_override = Some(format!(
                    "RoadTypeId={} WidthInTexture={:.3} CurveRadius={} Kind={}",
                    road_segment.road_type_id,
                    road_segment.width_in_texture.max(0.0),
                    road_segment.curve_radius,
                    if road_segment.template_name == "__SYNTH_TEE__" {
                        "TEE"
                    } else if road_segment.template_name == "__SYNTH_FOUR_WAY__" {
                        "FOUR_WAY"
                    } else if road_segment.template_name == "__SYNTH_ALPHA_JOIN__" {
                        "ALPHA_JOIN"
                    } else if road_segment.curve_radius > 0.0 && index >= endpoint_topology.len() {
                        "CURVE"
                    } else {
                        "SEGMENT"
                    }
                ));
                segment.properties.endpoint_start_count =
                    topology.start_count.min(u8::MAX as u32) as u8;
                segment.properties.endpoint_end_count =
                    topology.end_count.min(u8::MAX as u32) as u8;
                segment.properties.endpoint_start_last = topology.start_last;
                segment.properties.endpoint_end_last = topology.end_last;
                segment.properties.endpoint_start_multi = topology.start_count > 1;
                segment.properties.endpoint_end_multi = topology.end_count > 1;
            }
        }

        for (index, road_segment) in synthetic_road_segments.iter().enumerate() {
            let start = Vec3::from_array(road_segment.start);
            let end = Vec3::from_array(road_segment.end);
            let span = end - start;
            if !span.is_finite() || span.length_squared() <= 1.0e-4 {
                continue;
            }

            let resolved_width = if road_segment.width.is_finite() && road_segment.width > 0.1 {
                road_segment.width
            } else {
                8.0
            };
            let road_id = self.road_system.create_road(
                format!("SyntheticRoad_{index}"),
                RoadType::AsphaltRoad {
                    condition: RoadCondition::Good,
                    lane_markings: false,
                },
            );
            let segment_id =
                self.road_system
                    .create_segment(road_id, start, end, Some(resolved_width))?;
            if let Some(road) = self.road_system.get_road_mut(road_id) {
                if !road_segment.template_name.is_empty() {
                    road.name = road_segment.template_name.clone();
                }
                road.priority = Self::runtime_road_priority_for_type(
                    &road_stackings,
                    road_segment.road_type_id,
                    20,
                );
            }
            if let Some(segment) = self.road_system.get_segment_mut(segment_id) {
                let synthetic_kind = match road_segment.template_name.as_str() {
                    "__SYNTH_FOUR_WAY__" => RoadSyntheticIntersectionKind::FourWay,
                    "__SYNTH_H__" => RoadSyntheticIntersectionKind::ThreeWayH,
                    "__SYNTH_H_FLIP__" => RoadSyntheticIntersectionKind::ThreeWayHFlip,
                    _ => RoadSyntheticIntersectionKind::Tee,
                };
                segment.properties.texture_override = Some(format!(
                    "RoadTypeId={} WidthInTexture={:.3} SyntheticIntersection={:?}",
                    road_segment.road_type_id,
                    road_segment.width_in_texture.max(0.0),
                    synthetic_kind
                ));
                segment.properties.synthetic_intersection = Some(synthetic_kind);
            }
        }

        for (index, road_segment) in alpha_join_segments.iter().enumerate() {
            let start = Vec3::from_array(road_segment.start);
            let end = Vec3::from_array(road_segment.end);
            let span = end - start;
            if !span.is_finite() || span.length_squared() <= 1.0e-4 {
                continue;
            }

            let resolved_width = if road_segment.width.is_finite() && road_segment.width > 0.1 {
                road_segment.width
            } else {
                8.0
            };
            let road_id = self.road_system.create_road(
                format!("AlphaJoinRoad_{index}"),
                RoadType::AsphaltRoad {
                    condition: RoadCondition::Good,
                    lane_markings: false,
                },
            );
            let segment_id =
                self.road_system
                    .create_segment(road_id, start, end, Some(resolved_width))?;
            if let Some(road) = self.road_system.get_road_mut(road_id) {
                road.name = "__SYNTH_ALPHA_JOIN__".to_string();
                road.priority = Self::runtime_road_priority_for_type(
                    &road_stackings,
                    road_segment.road_type_id,
                    20,
                );
            }
            if let Some(segment) = self.road_system.get_segment_mut(segment_id) {
                segment.properties.texture_override = Some(format!(
                    "RoadTypeId={} WidthInTexture={:.3} Kind=ALPHA_JOIN",
                    road_segment.road_type_id,
                    road_segment.width_in_texture.max(0.0)
                ));
            }
        }

        for (index, (start, end, width, template_name)) in bridge_segments.iter().enumerate() {
            let start = Vec3::from_array(*start);
            let end = Vec3::from_array(*end);
            let span = end - start;
            if !span.is_finite() || span.length_squared() <= 1.0e-4 {
                continue;
            }

            // C++ W3DBridge::load (W3DBridgeBuffer.cpp:182-191) fails closed
            // when TheTerrainRoads->findBridge misses or the W3D model is empty.
            // Do not invent RoadType::StoneBridge granite ribbons.
            let Some(authored) =
                resolve_runtime_bridge_authoring(template_name, &self.road_presentation)
            else {
                continue;
            };

            let resolved_width = if width.is_finite() && *width > 0.1 {
                *width
            } else {
                6.0
            };
            let road_id = self.road_system.create_road(
                authored.template_name.clone(),
                // Overlay marker only. Identity is BridgeModelName + scale + towers.
                RoadType::WoodenBridge {
                    plank_width: authored.scale,
                    support_spacing: 0.0,
                },
            );
            let segment_id =
                self.road_system
                    .create_segment(road_id, start, end, Some(resolved_width))?;
            if let Some(road) = self.road_system.get_road_mut(road_id) {
                road.priority = 40;
            }
            if let Some(segment) = self.road_system.get_segment_mut(segment_id) {
                segment.properties.texture_override = Some(format!(
                    "Kind=AUTHORED_BRIDGE CURVE BridgeModelName={} BridgeScale={:.6} TowerObjectNameFromLeft={} TowerObjectNameFromRight={} TowerObjectNameToLeft={} TowerObjectNameToRight={}",
                    authored.model_name,
                    authored.scale,
                    authored.towers[0],
                    authored.towers[1],
                    authored.towers[2],
                    authored.towers[3],
                ));
                let (left, section, right) = default_sectional_bridge_model(authored.scale);
                let from = [
                    start.x,
                    start.z,
                    start.y + BRIDGE_FLOAT_AMT,
                ];
                let to = [
                    end.x,
                    end.z,
                    end.y + BRIDGE_FLOAT_AMT,
                ];
                let baked = bake_bridge_span(
                    from,
                    to,
                    true,
                    left,
                    Some(section),
                    Some(right),
                    0xffff_ffff,
                );
                if !baked.vertices.is_empty() && !baked.indices.is_empty() {
                    let vertices: Vec<super::roads::RoadVertex> = baked
                        .vertices
                        .iter()
                        .map(|vertex| super::roads::RoadVertex {
                            position: [vertex.x, vertex.z, vertex.y],
                            normal: [vertex.nx, vertex.nz, vertex.ny],
                            tex_coords: [vertex.u1, vertex.v1],
                            color: [1.0, 1.0, 1.0, 1.0],
                            road_distance: 0.0,
                        })
                        .collect();
                    let indices: Vec<u32> =
                        baked.indices.iter().map(|index| *index as u32).collect();
                    segment.geometry = Some(super::roads::RoadGeometry {
                        vertices,
                        indices,
                        uvs: Vec::new(),
                        colors: Vec::new(),
                        row_height_samples: Vec::new(),
                        edge_geometry: None,
                        marking_geometry: None,
                    });
                    segment.dirty = false;
                }
            }
            let _ = index;
        }

        Ok(())
    }
}

struct RuntimeBridgeAuthoring {
    template_name: String,
    model_name: String,
    scale: f32,
    towers: [String; 4],
}

/// C++ `W3DBridge::load` (`W3DBridgeBuffer.cpp:182-191`) identity.
fn resolve_runtime_bridge_authoring(
    raw: &str,
    roads: &game_engine::common::ini::ini_road::TerrainRoadPresentation,
) -> Option<RuntimeBridgeAuthoring> {
    if let Some(authored) = parse_authored_bridge_visual(raw) {
        return Some(authored);
    }
    lookup_runtime_bridge_authoring(raw, roads)
}

fn parse_authored_bridge_visual(raw: &str) -> Option<RuntimeBridgeAuthoring> {
    let mut parts = raw.split('\u{1f}');
    if parts.next()? != "AUTHBR" {
        return None;
    }
    let template_name = parts.next()?.to_string();
    let model_name = parts.next()?.to_string();
    let scale: f32 = parts.next()?.parse().ok()?;
    let towers = [
        parts.next()?.to_string(),
        parts.next()?.to_string(),
        parts.next()?.to_string(),
        parts.next()?.to_string(),
    ];
    authored_bridge_if_valid(template_name, model_name, scale, towers)
}

fn lookup_runtime_bridge_authoring(
    template_name: &str,
    roads: &game_engine::common::ini::ini_road::TerrainRoadPresentation,
) -> Option<RuntimeBridgeAuthoring> {
    if template_name.is_empty() {
        return None;
    }
    let tmpl = roads.bridges.iter().find(|bridge| bridge.name == template_name)?;
    authored_bridge_if_valid(
        template_name.to_string(),
        tmpl.bridge_model_name.clone(),
        tmpl.bridge_scale,
        tmpl.tower_object_names.clone(),
    )
}

fn authored_bridge_if_valid(
    template_name: String,
    model_name: String,
    scale: f32,
    towers: [String; 4],
) -> Option<RuntimeBridgeAuthoring> {
    if template_name.is_empty() || model_name.is_empty() || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    Some(RuntimeBridgeAuthoring {
        template_name,
        model_name,
        scale,
        towers,
    })
}
