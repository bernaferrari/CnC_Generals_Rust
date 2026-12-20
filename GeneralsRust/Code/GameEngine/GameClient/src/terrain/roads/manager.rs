use super::*;

impl RoadManager {
    fn road_minimap_tint(road_type: &RoadType) -> [u8; 3] {
        match road_type {
            RoadType::DirtPath { .. } => [138, 112, 77],
            RoadType::GravelRoad { .. } => [129, 123, 111],
            RoadType::AsphaltRoad { .. } => [124, 124, 128],
            RoadType::ConcreteHighway { .. } => [148, 146, 140],
            RoadType::WoodenBridge { .. } => [142, 102, 69],
            RoadType::StoneBridge { .. } => [130, 126, 120],
            RoadType::Railroad { .. } => [106, 98, 88],
        }
    }

    /// Initialize road system resources and prebuild geometry.
    pub fn init(&mut self) -> TerrainResult<()> {
        // Match C++ preload-style behavior: rebuild any pending/dirty geometry when the
        // subsystem comes online so first render has deterministic data.
        self.update_geometry()?;
        Ok(())
    }

    /// Reset road data to defaults
    pub fn reset(&mut self) -> TerrainResult<()> {
        self.roads.clear();
        self.segments.clear();
        self.intersections.clear();
        self.next_road_id = 1;
        self.next_segment_id = 1;
        self.next_intersection_id = 1;
        self.stats = RoadStats::default();
        self.terrain_normals_dirty = false;
        Ok(())
    }

    /// Update road system geometry and stats.
    pub fn update(&mut self) -> TerrainResult<()> {
        let start_time = crate::ClientInstant::now();
        let mut total_vertices = 0u32;
        let mut total_triangles = 0u32;
        let mut total_memory = 0u64;
        let mut regenerated_any = false;

        for segment in self.segments.values_mut() {
            if segment.dirty {
                segment.generate_geometry(&self.generation_config)?;
                segment.dirty = false;
                regenerated_any = true;
            }

            if let Some(ref geometry) = segment.geometry {
                total_vertices = total_vertices.saturating_add(geometry.vertices.len() as u32);
                total_triangles =
                    total_triangles.saturating_add((geometry.indices.len() / 3) as u32);
                total_memory = total_memory.saturating_add(
                    (geometry.vertices.len() * std::mem::size_of::<RoadVertex>()) as u64
                        + (geometry.indices.len() * std::mem::size_of::<u32>()) as u64
                        + (geometry.uvs.len() * std::mem::size_of::<Vec2>()) as u64
                        + (geometry.colors.len() * std::mem::size_of::<[f32; 4]>()) as u64,
                );
            }
        }

        self.stats.total_vertices = total_vertices;
        self.stats.total_triangles = total_triangles;
        self.stats.geometry_memory = total_memory;
        self.stats.generation_time = start_time.elapsed();
        if regenerated_any {
            self.terrain_normals_dirty = true;
        }
        Ok(())
    }

    /// Create new road manager
    pub fn new() -> Self {
        Self {
            roads: HashMap::new(),
            segments: HashMap::new(),
            intersections: HashMap::new(),
            next_road_id: 1,
            next_segment_id: 1,
            next_intersection_id: 1,
            generation_config: RoadGenerationConfig::default(),
            stats: RoadStats::default(),
            terrain_normals_dirty: false,
        }
    }

    /// Create new road
    pub fn create_road(&mut self, name: String, road_type: RoadType) -> RoadId {
        let road = Road::new(self.next_road_id, name, road_type);
        let id = road.id;

        self.roads.insert(id, road);
        self.next_road_id += 1;
        self.stats.total_roads += 1;

        id
    }

    /// Create new road segment
    pub fn create_segment(
        &mut self,
        road_id: RoadId,
        start: Vec3,
        end: Vec3,
        width: Option<f32>,
    ) -> TerrainResult<RoadSegmentId> {
        let width = width.unwrap_or(self.generation_config.default_width);
        let segment = RoadSegment::new(self.next_segment_id, road_id, start, end, width);
        let id = segment.id;

        // Add segment to road
        if let Some(road) = self.roads.get_mut(&road_id) {
            road.add_segment(id);
        } else {
            return Err(TerrainError::InvalidData(format!(
                "Road {} not found",
                road_id
            )));
        }

        self.segments.insert(id, segment);
        self.next_segment_id += 1;
        self.stats.total_segments += 1;
        self.terrain_normals_dirty = true;

        Ok(id)
    }

    /// Generate geometry for all dirty segments
    pub fn update_geometry(&mut self) -> TerrainResult<()> {
        let start_time = crate::ClientInstant::now();

        let dirty_segments: Vec<RoadSegmentId> = self
            .segments
            .values()
            .filter(|segment| segment.dirty)
            .map(|segment| segment.id)
            .collect();
        let rebuilt_any = !dirty_segments.is_empty();

        for segment_id in dirty_segments {
            if let Some(segment) = self.segments.get_mut(&segment_id) {
                segment.generate_geometry(&self.generation_config)?;
            }
        }

        self.update_statistics();
        self.stats.generation_time = start_time.elapsed();
        if rebuilt_any {
            self.terrain_normals_dirty = true;
        }

        Ok(())
    }

    /// Get road by ID
    pub fn get_road(&self, road_id: RoadId) -> Option<&Road> {
        self.roads.get(&road_id)
    }

    /// Get mutable road by ID
    pub fn get_road_mut(&mut self, road_id: RoadId) -> Option<&mut Road> {
        self.roads.get_mut(&road_id)
    }

    /// Get segment by ID
    pub fn get_segment(&self, segment_id: RoadSegmentId) -> Option<&RoadSegment> {
        self.segments.get(&segment_id)
    }

    /// Get mutable segment by ID
    pub fn get_segment_mut(&mut self, segment_id: RoadSegmentId) -> Option<&mut RoadSegment> {
        self.segments.get_mut(&segment_id)
    }

    /// Find roads near a world position
    pub fn find_roads_near(&self, position: Vec3, radius: f32) -> Vec<RoadId> {
        self.roads
            .values()
            .filter(|road| {
                road.segments
                    .iter()
                    .filter_map(|&id| self.segments.get(&id))
                    .any(|segment| {
                        let center = (segment.start + segment.end) * 0.5;
                        (center - position).length() <= radius
                    })
            })
            .map(|road| road.id)
            .collect()
    }

    /// Update road system statistics
    fn update_statistics(&mut self) {
        let mut total_vertices = 0;
        let mut total_triangles = 0;
        let mut geometry_memory = 0;

        for segment in self.segments.values() {
            if let Some(geometry) = &segment.geometry {
                total_vertices += geometry.vertices.len() as u32;
                total_triangles += geometry.indices.len() as u32 / 3;
                geometry_memory += std::mem::size_of_val(&*geometry.vertices) as u64;
                geometry_memory += std::mem::size_of_val(&*geometry.indices) as u64;
            }
        }

        self.stats.total_vertices = total_vertices;
        self.stats.total_triangles = total_triangles;
        self.stats.geometry_memory = geometry_memory;
    }

    /// Get performance statistics
    pub fn get_stats(&self) -> &RoadStats {
        &self.stats
    }

    /// Iterate visible road surface geometries for renderer submission.
    pub fn for_each_visible_surface_geometry<F>(&self, mut visitor: F)
    where
        F: FnMut(f32, &[RoadVertex], &[u32]),
    {
        let mut ordered: Vec<(u8, RoadSegmentId)> = Vec::new();
        for segment in self.segments.values() {
            let Some(road) = self.roads.get(&segment.road_id) else {
                continue;
            };
            if !road.visible {
                continue;
            }
            let Some(geometry) = segment.geometry.as_ref() else {
                continue;
            };
            if geometry.vertices.is_empty() || geometry.indices.is_empty() {
                continue;
            }

            ordered.push((road.priority, segment.id));
        }

        ordered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        for (_, segment_id) in ordered {
            let Some(segment) = self.segments.get(&segment_id) else {
                continue;
            };
            let Some(geometry) = segment.geometry.as_ref() else {
                continue;
            };
            if geometry.vertices.is_empty() || geometry.indices.is_empty() {
                continue;
            }
            visitor(segment.width, &geometry.vertices, &geometry.indices);
        }
    }

    /// Iterate visible roads/segments in stacking order for W3D GPU overlay bake.
    pub fn for_each_visible_overlay_source<F>(&self, mut visitor: F)
    where
        F: FnMut(&Road, &RoadSegment),
    {
        let mut ordered: Vec<(u8, RoadSegmentId)> = Vec::new();
        for segment in self.segments.values() {
            let Some(road) = self.roads.get(&segment.road_id) else {
                continue;
            };
            if !road.visible {
                continue;
            }
            ordered.push((road.priority, segment.id));
        }
        ordered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, segment_id) in ordered {
            let Some(segment) = self.segments.get(&segment_id) else {
                continue;
            };
            let Some(road) = self.roads.get(&segment.road_id) else {
                continue;
            };
            visitor(road, segment);
        }
    }

    /// Export sampled road points for minimap/static map overlays.
    pub fn snapshot_minimap_samples(&self, samples_per_segment: u32) -> Vec<RoadMinimapSample> {
        let samples_per_segment = samples_per_segment.max(2);
        let mut samples = Vec::new();

        for segment in self.segments.values() {
            let Some(road) = self.roads.get(&segment.road_id) else {
                continue;
            };
            if !road.visible {
                continue;
            }
            let tint_rgb = Self::road_minimap_tint(&road.road_type);

            for i in 0..=samples_per_segment {
                let t = i as f32 / samples_per_segment as f32;
                let pos = segment.sample_curve(t);
                samples.push(RoadMinimapSample {
                    position: pos,
                    width: segment.width.max(0.1),
                    tint_rgb,
                });
            }
        }

        samples
    }

    /// Clear all roads and segments
    pub fn clear(&mut self) {
        self.roads.clear();
        self.segments.clear();
        self.intersections.clear();
        self.next_road_id = 1;
        self.next_segment_id = 1;
        self.next_intersection_id = 1;
        self.stats = RoadStats::default();
        self.terrain_normals_dirty = false;
    }
}

impl Default for RoadManager {
    fn default() -> Self {
        Self::new()
    }
}
