// Live GPU overlays: shoreline, water grid, rivers, bibs, tank tracks,
// custom edging, snow flakes, heat-haze smudge, FOW shroud, flat LOD.

use super::IRegion2D as BgRegion;
use super::water_tracks::{decode_wak_records, water_track_wak_path};
use super::*;

use crate::system::smudge::get_smudge_manager;
use game_engine::map_object::MAP_XY_FACTOR as MAP_XY;
use ww3d_core::trig::fast_sin;

const NUM_BUMP_FRAMES: i32 = 32;
const WATER_GRID_DAMP: f32 = 0.93;
const FEATHER_THICKNESS: f32 = 4.0;

impl TerrainVisualImpl {
    fn apply_tree_world_bounds(&mut self) {
        let (w, h) = self.config.world_size;
        self.tree_buffer.set_bounds(TreeRegion2D::new(
            Vec2::ZERO,
            Vec2::new(w.max(1.0), h.max(1.0)),
        ));
    }

    /// C++ `W3DTerrainVisual::setShoreLineDetail` / `updateShorelineTiles`.
    pub fn rebuild_shoreline(&mut self) {
        let Some(height_map) = self.height_map.as_ref() else {
            self.overlay.shoreline_tiles.clear();
            self.shoreline_meshes.clear();
            return;
        };
        let show_soft = self.water_rules.show_soft_water_edge;
        let transparent = self.water_presentation.transparent_water_depth.max(0.0)
            * self.water_presentation.min_water_opacity.max(0.01);
        if !show_soft || transparent <= f32::EPSILON || self.overlay.shoreline_water_areas.is_empty() {
            self.overlay.shoreline_tiles.clear();
            self.shoreline_meshes.clear();
            return;
        }

        // W3DWater::getWaterHeight rounds world coordinates and chooses the
        // highest admitted PolygonTrigger elevation at each corner.
        use game_engine::base_type::real_to_int_floor;
        use glam::IVec3 as ICoord3D;
        let areas = &self.overlay.shoreline_water_areas;
        let mut min = [i32::MAX; 2];
        let mut max = [i32::MIN; 2];
        for area in areas.iter().filter(|area| area.get_point(0).is_some_and(|p| p.z > 0)) {
            let bounds = area.get_bounds();
            min[0] = min[0].min(bounds.lo.x);
            min[1] = min[1].min(bounds.lo.y);
            max[0] = max[0].max(bounds.hi.x);
            max[1] = max[1].max(bounds.hi.y);
        }
        let [columns, rows] = shoreline_cell_window(height_map, min, max);
        let tiles = height_map.rebuild_shoreline_cells(
            |x, z| {
                let query = ICoord3D::new(real_to_int_floor(x + 0.5), real_to_int_floor(z + 0.5), 0);
                areas.iter()
                    .filter(|area| area.point_in_trigger_int(&query))
                    .filter_map(|area| area.get_point(0).map(|point| point.z as f32))
                    .fold(0.0, f32::max)
            },
            transparent,
            show_soft,
            columns,
            rows,
        );
        self.overlay.shoreline_tiles = tiles;
        self.upload_shoreline_meshes();
        self.overlay.overlays_dirty = true;
    }

    /// C++ `setTerrainTracksDetail` + HeightMap flush of tread strips.
    pub fn rebuild_tank_tracks(&mut self) {
        self.set_terrain_tracks_detail();
        self.tank_track_draws.bands.clear();
    }

    /// C++ `BaseHeightMapRenderObjClass::unitMoved`.
    pub fn unit_moved(&mut self, unit: TreeCollisionUnit, frame: u32) {
        self.tree_buffer.unit_moved(unit, frame);
        self.tree_buffer.force_vertex_rebuild();
    }

    pub fn add_tree(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        data: crate::terrain::TreeModuleData,
        bounds: crate::terrain::TreeSphere,
    ) {
        self.tree_buffer.add_tree(
            drawable_id,
            location,
            scale,
            angle,
            random_scale_amount,
            data,
            bounds,
        );
    }

    /// Ordered source records, including deleted entries, for v1 TREE Xfer.
    pub fn capture_tree_records(&self) -> Vec<crate::terrain::TreeSaveRecord> {
        self.tree_buffer.save_records()
    }

    /// Admit one native W3DTreeDraw instance into the receiving terrain.
    pub fn admit_authored_tree(
        &mut self,
        request: generals_presentation::draw::TerrainTreeAddRequest,
        load_model: impl FnOnce(&str) -> Option<(crate::terrain::TreeTypeMesh, Vec3, Option<f32>)>,
        rng: &mut impl crate::terrain::TreeRandom,
    ) {
        let position = Vec3::new(request.position.x, request.position.y, request.position.z);
        self.tree_buffer.add_tree_from_model(
            request.drawable_id, position, request.scale, request.angle, request.parameters, load_model, rng,
        );
    }

    /// Terrain presentation only. The projected visibility mask remains unchanged.
    pub fn set_unexplored_ground_relief(&mut self, enabled: bool) {
        if self.overlay.chart_unexplored_ground != enabled {
            self.overlay.chart_unexplored_ground = enabled;
            self.shroud_gpu.dirty = true;
        }
    }

    /// C++ `W3DShroud::setShroudLevel` updates the projected texture.
    pub fn set_shroud_level(&mut self, cell_x: i32, cell_y: i32, alpha: u8) {
        if self.overlay.shroud_width <= 0 || self.overlay.shroud_height <= 0 {
            return;
        }
        if cell_x < 0
            || cell_y < 0
            || cell_x >= self.overlay.shroud_width
            || cell_y >= self.overlay.shroud_height
        {
            return;
        }
        let idx = (cell_y * self.overlay.shroud_width + cell_x) as usize;
        if let Some(&current) = self.overlay.shroud_cells.get(idx) {
            if current != alpha {
                Arc::make_mut(&mut self.overlay.shroud_cells)[idx] = alpha;
                self.shroud_gpu.mark_cells(ShroudRect {
                    min: [cell_x as u32, cell_y as u32],
                    end: [cell_x as u32 + 1, cell_y as u32 + 1],
                });
            }
            self.overlay.overlays_dirty = true;
        }
    }

    pub fn init_shroud_overlay(
        &mut self,
        width: i32,
        height: i32,
        cell_size: f32,
        origin: [f32; 2],
    ) {
        let width = width.max(0);
        let height = height.max(0);
        self.overlay.shroud_width = width;
        self.overlay.shroud_height = height;
        self.overlay.shroud_cell_size = cell_size.max(1.0);
        self.overlay.shroud_origin = origin;
        self.overlay.shroud_tint = None;
        self.overlay.shroud_cells =
            vec![255u8; (width as usize).saturating_mul(height as usize)].into();
        self.shroud_gpu.dirty = true;
        self.shroud_gpu.changed_cells = Some(ShroudRect {
            min: [0, 0],
            end: if width == 0 || height == 0 { [1, 1] } else { [width as u32, height as u32] },
        });
    }

    /// Remove the previous world's projected shroud. An inactive presentation
    /// snapshot has no shroud pass and must not reuse a prior map's texture.
    pub fn clear_shroud_overlay(&mut self) {
        self.set_unexplored_ground_relief(false);
        self.shroud_gpu.dirty |= self.overlay.shroud_width != 0
            || self.overlay.shroud_height != 0
            || self.overlay.shroud_cell_size != 0.0
            || self.overlay.shroud_origin != [0.0; 2]
            || self.overlay.shroud_tint.is_some();
        if !self.overlay.shroud_cells.is_empty() {
            self.overlay.shroud_cells = Arc::default();
            self.shroud_gpu.changed_cells = Some(ShroudRect { min: [0, 0], end: [1, 1] });
        }
        self.overlay.shroud_width = 0;
        self.overlay.shroud_height = 0;
        self.overlay.shroud_cell_size = 0.0;
        self.overlay.shroud_origin = [0.0; 2];
        self.overlay.shroud_tint = None;
    }

    /// Bulk-replace the shroud overlay from a presentation R8 payload.
    ///
    /// An identical payload leaves the destination texture unchanged. A
    /// changed mask uploads on the next terrain update, preserving static
    /// chunk meshes as C++ `W3DShroud` replays the terrain geometry.
    /// Oversized payloads are truncated; undersized payloads are
    /// rejected (fail-open: previous overlay state retained).
    pub fn set_shroud_overlay_r8(
        &mut self,
        width: i32,
        height: i32,
        cell_size: f32,
        origin: [f32; 2],
        data: &[u8],
    ) {
        self.set_projected_shroud_overlay_r8(width, height, cell_size, origin, [255; 3], data);
    }

    /// Receive W3D's frozen R8 levels and the map's authored shroud color.
    pub fn set_projected_shroud_overlay_r8(
        &mut self,
        width: i32,
        height: i32,
        cell_size: f32,
        origin: [f32; 2],
        tint: [u8; 3],
        data: &[u8],
    ) {
        self.set_projected_shroud_cells([width, height], cell_size, origin, tint, data, None);
    }

    /// Retain the frozen mask shared by terrain and Draw during presentation.
    pub fn set_shared_projected_shroud_overlay_r8(
        &mut self,
        width: i32,
        height: i32,
        cell_size: f32,
        origin: [f32; 2],
        tint: [u8; 3],
        data: &Arc<[u8]>,
    ) {
        self.set_projected_shroud_cells([width, height], cell_size, origin, tint, data, Some(data));
    }

    fn set_projected_shroud_cells(
        &mut self,
        [width, height]: [i32; 2],
        cell_size: f32,
        origin: [f32; 2],
        tint: [u8; 3],
        data: &[u8],
        shared: Option<&Arc<[u8]>>,
    ) {
        if width <= 0 || height <= 0 {
            return;
        }
        let expected = (width as usize).saturating_mul(height as usize);
        let Some(cells) = data.get(..expected) else {
            return;
        };
        let current = self.overlay.shroud_cells.as_ref();
        let same_allocation = std::ptr::eq(current, cells);
        let same_cells = same_allocation || current == cells;
        let resized = self.overlay.shroud_width != width || self.overlay.shroud_height != height;
        if resized || current.len() != expected {
            self.shroud_gpu.changed_cells = Some(ShroudRect {
                min: [0, 0],
                end: [width as u32, height as u32],
            });
        } else if !same_cells {
            self.shroud_gpu.mark_cells(changed_shroud_rectangle(current, cells, width as usize));
        }
        let cell_size = cell_size.max(1.0);
        let tint = (tint != [255; 3]).then_some(tint);
        self.shroud_gpu.dirty |= !same_cells
            || resized
            || self.overlay.shroud_cell_size != cell_size
            || self.overlay.shroud_origin != origin
            || self.overlay.shroud_tint != tint;
        if !same_allocation {
            if let Some(shared) = shared.filter(|shared| shared.len() == expected) {
                self.overlay.shroud_cells = Arc::clone(shared);
            } else if !same_cells {
                if let Some(writable) = Arc::get_mut(&mut self.overlay.shroud_cells)
                    .filter(|writable| writable.len() == expected)
                {
                    writable.copy_from_slice(cells);
                } else {
                    self.overlay.shroud_cells = Arc::from(cells);
                }
            }
        }
        self.overlay.shroud_width = width;
        self.overlay.shroud_height = height;
        self.overlay.shroud_cell_size = cell_size;
        self.overlay.shroud_origin = origin;
        self.overlay.shroud_tint = tint;
    }

    pub fn shroud_alpha_at_world(&self, world_x: f32, world_z: f32) -> f32 {
        if self.overlay.shroud_cells.is_empty()
            || self.overlay.shroud_width <= 0
            || self.overlay.shroud_cell_size <= f32::EPSILON
        {
            return 1.0;
        }
        let x = ((world_x - self.overlay.shroud_origin[0]) / self.overlay.shroud_cell_size).floor()
            as i32;
        let y = ((world_z - self.overlay.shroud_origin[1]) / self.overlay.shroud_cell_size).floor()
            as i32;
        let x = x.clamp(0, self.overlay.shroud_width - 1);
        let y = y.clamp(0, self.overlay.shroud_height - 1);
        let idx = (y * self.overlay.shroud_width + x) as usize;
        self.overlay.shroud_cells.get(idx).copied().unwrap_or(255) as f32 / 255.0
    }

    pub fn set_map_water_areas(&mut self, areas: Vec<TerrainWaterArea>) {
        if self.overlay.water_areas != areas {
            use glam::IVec3 as ICoord3D;
            use game_engine::polygon_trigger::PolygonTrigger;
            // Both forms belong to this map. The integer query reuses the
            // original PolygonTrigger containment and precomputed bounds.
            self.overlay.shoreline_water_areas = areas.iter().map(|area| {
                let points = area.points.iter()
                    .map(|[x, height, z]| ICoord3D::new(*x as i32, *z as i32, *height as i32))
                    .collect();
                PolygonTrigger::new(0, AsciiString::new(), points)
            }).collect();
            self.overlay.water_areas = areas;
            if self.height_map.is_some() {
                self.rebuild_shoreline();
            }
        }
        self.overlay.polygon_water_mesh_stamp = None;
        self.overlay.polygon_water_alpha_stamp = None;
        self.overlay.polygon_water_cached_alphas.clear();
        self.overlay.polygon_water_indices.clear();
        self.overlay.overlays_dirty = true;
        if let Some(device) = self.device.clone() {
            let _ = self.sync_polygon_water_meshes(device.as_ref());
        }
    }

    /// Count GPU polygon-water meshes after a map handoff (not per-frame telemetry).
    pub fn polygon_water_mesh_count(&self) -> usize {
        self.polygon_water_meshes.len()
    }

    pub fn add_heat_smudge(&mut self, smudge: TerrainSmudge) {
        self.overlay.smudges.push(smudge);
        self.overlay.overlays_dirty = true;
    }

    pub fn clear_heat_smudges(&mut self) {
        self.overlay.smudges.clear();
        self.smudge_mesh = None;
    }

    fn load_water_tracks_from_map(&mut self) {
        if self.filename.is_empty() {
            return;
        }
        let wak = water_track_wak_path(&self.filename);
        let Ok(bytes) = std::fs::read(&wak) else {
            return;
        };
        if let Ok(records) = decode_wak_records(&bytes) {
            self.water_tracks.load_records(&records);
            self.flush_water_tracks();
        }
    }

    fn drain_leftover_water_velocity(&mut self) {
        let Some(logic) = gamelogic::helpers::TheTerrainVisual::get() else {
            return;
        };
        for (x, y, velocity, preferred) in logic.take_water_velocity_impulses() {
            self.add_water_velocity(x, y, velocity, preferred);
        }
    }

    /// C++ `WaterRenderObjClass::update` water-grid field step
    /// (W3DWater.cpp:1220-1289): damped velocity, constant gravity*3 force
    /// toward the preferred side, and a 1.0/1.0 at-rest snap. Height clamps
    /// are NOT applied here (C++ clamps only in `changeGridHeight`).
    fn simulate_water_grid(&mut self, _dt: f32) {
        self.drain_leftover_water_velocity();
        self.simulate_water_grid_observed(None);
    }
    fn simulate_water_grid_with_gravity(&mut self, gravity: f32) {
        self.simulate_water_grid_observed(Some(gravity));
    }
    fn simulate_water_grid_observed(&mut self, gravity: Option<f32>) {
        if !self.water_grid_enabled {
            return;
        }
        let (cells_x, cells_y, _) = self.water_grid.resolution;
        if cells_x < 1.0 || cells_y < 1.0 {
            return;
        }
        const PREFERRED_HEIGHT_FUDGE: f32 = 1.0;
        const AT_REST_VELOCITY_FUDGE: f32 = 1.0;
        let gravity =
            gravity.unwrap_or_else(|| get_global_data().map(|g| g.read().gravity).unwrap_or(-1.0));
        let max_x = cells_x as i32;
        let max_y = cells_y as i32;
        let keys: Vec<(i32, i32)> = self.water_grid.point_motions.keys().copied().collect();
        let mut any_motion = false;
        for key in keys {
            let (x, y) = key;
            if x < 0 || y < 0 || x > max_x || y > max_y {
                continue;
            }
            let Some(motion) = self.water_grid.point_motions.get(&key).copied() else {
                continue;
            };
            if motion.status & 0x01 == 0 {
                continue;
            }
            let height = self
                .water_grid
                .height_deltas
                .get(&key)
                .copied()
                .unwrap_or(0.0);
            // C++ W3DWater.cpp:1248-1254: damp, then a constant sign force.
            let mut velocity = motion.velocity * WATER_GRID_DAMP;
            if height < motion.preferred_height {
                velocity -= gravity * 3.0;
            } else {
                velocity += gravity * 3.0;
            }
            let new_height = height + velocity;
            if (new_height - motion.preferred_height).abs() < PREFERRED_HEIGHT_FUDGE
                && velocity.abs() < AT_REST_VELOCITY_FUDGE
            {
                // C++ W3DWater.cpp:1263-1271: settle onto the preferred height.
                self.water_grid
                    .height_deltas
                    .insert(key, motion.preferred_height);
                if let Some(m) = self.water_grid.point_motions.get_mut(&key) {
                    m.velocity = 0.0;
                    m.status &= !0x01;
                }
            } else {
                self.water_grid.height_deltas.insert(key, new_height);
                if let Some(m) = self.water_grid.point_motions.get_mut(&key) {
                    m.velocity = velocity;
                }
                any_motion = true;
            }
        }
        if any_motion {
            self.overlay.water_grid_dirty = true;
        }
        // C++ W3DWater.cpp:1208-1211 advances m_iBumpFrame per client frame in
        // WaterRenderObjClass::update, not inside the logic-frame grid step;
        // the advance lives in update_with_motion.
    }

    fn upload_shoreline_meshes(&mut self) {
        let Some(device) = self.device.as_ref() else {
            self.shoreline_meshes.clear();
            return;
        };
        if self.overlay.shoreline_tiles.is_empty() {
            self.shoreline_meshes.clear();
            return;
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for tile in &self.overlay.shoreline_tiles {
            let base = vertices.len() as u32;
            for (i, corner) in tile.verts.iter().enumerate() {
                // C++ BaseHeightMap.cpp:1150: t = depth / transparentWaterDepth
                // (0.0 at dry beach, 1.0 at full transparent depth).
                let a = tile.t[i].clamp(0.0, 1.0);
                vertices.push(WaterGpuVertex {
                    position: *corner,
                    color: [1.0, 1.0, 1.0],
                    tex_coords: [
                        if i == 1 || i == 2 { 1.0 } else { 0.0 },
                        if i >= 2 { 1.0 } else { 0.0 },
                    ],
                    alpha: a,
                    packed_c: ((a * 255.0) as u32) << 24 | 0x00ff_ffff,
                });
            }
            // C++ BaseHeightMap.cpp:2542-2559 — the feather quad follows the
            // cell's quick-flip diagonal so the blend hugs the terrain surface.
            if tile.flip {
                indices.extend_from_slice(&[
                    base + 1,
                    base + 3,
                    base,
                    base + 1,
                    base + 2,
                    base + 3,
                ]);
            } else {
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        if vertices.is_empty() {
            self.shoreline_meshes.clear();
            return;
        }
        self.shoreline_meshes = vec![GpuWaterPlane {
            vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Shoreline Feather"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            vertex_byte_range: None,
            index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Shoreline Feather Indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            index_count: indices.len() as u32,
            texture_name: String::new(),
            jba: false,
            river: false,
        }];
    }

    /// C++ `WaterRenderObjClass` creates its wave grid only for actual water
    /// tables (W3DWater.cpp:2242-2343): a grid cell is wet when the water
    /// plane stands above the terrain at any corner (shoreline cells keep
    /// their sheet; dry land gets none). Without a height map the grid stays
    /// enabled — there is no terrain to occlude it.
    fn water_grid_cell_is_wet(&self, corners: &[[f32; 2]; 4], water_y: f32) -> bool {
        match self.height_map.as_ref() {
            None => true,
            Some(height_map) => corners
                .iter()
                .any(|[x, z]| water_y > height_map.get_height_at(*x, *z)),
        }
    }

    fn upload_water_grid_mesh(&mut self, device: &wgpu::Device) {
        if !self.water_grid_enabled {
            self.water_grid_mesh = None;
            self.overlay.water_grid_dirty = false;
            return;
        }
        let (cells_x, cells_y, cell_size) = self.water_grid.resolution;
        if cells_x < 1.0 || cells_y < 1.0 || cell_size <= 0.0 {
            self.water_grid_mesh = None;
            self.overlay.water_grid_dirty = false;
            return;
        }
        let nx = cells_x as usize + 1;
        let ny = cells_y as usize + 1;
        let base_y = self.water_grid.transform.w_axis.z;
        let origin = self.water_grid.transform.transform_point3(Vec3::ZERO);
        // C++ renderWaterMesh (W3DWater.cpp:2242-2343): repeat-scaled UVs,
        // sine-wobbled V scrolled by riverVOrigin, waterDiffuse color with
        // alpha reduced by 0x20 for the wave mesh.
        let setting = self
            .water_presentation
            .setting_at(self.water_rules.time_of_day);
        let water_diffuse = pack_water_setting_diffuse(setting.surface_color);
        let repeat = setting.water_repeat_count.max(0) as f32;
        let grid_diffuse = {
            let rgb = water_diffuse & 0x00ff_ffff;
            let alpha = (water_diffuse >> 24).wrapping_sub(0x20) & 0xff;
            rgb | (alpha << 24)
        };
        let u_scale = repeat / 128.0 * cell_size / 10.0 * 0.2;
        let v_scale = u_scale;
        let rv = self.overlay.river_v_origin;
        let uv_cos_scale = 0.02 * (3.0 * rv).cos();
        let sin_offset = 25.0 * rv;
        let map_coeff = std::f32::consts::PI / (8.0 * MAP_XY);
        let mut patch = Vec::with_capacity(nx * ny);
        for j in 0..ny {
            let y = j as f32 * cell_size;
            let v1_offset =
                rv + j as f32 * v_scale + uv_cos_scale * (sin_offset + y * map_coeff).sin();
            for i in 0..nx {
                let h = self
                    .water_grid
                    .height_deltas
                    .get(&(i as i32, j as i32))
                    .copied()
                    .unwrap_or(0.0);
                let wx = origin.x + i as f32 * cell_size;
                let wz = origin.z + j as f32 * cell_size;
                patch.push(crate::terrain::SeaPatchVertex {
                    x: wx,
                    y: base_y + h,
                    z: wz,
                    c: grid_diffuse,
                    tu: i as f32 * u_scale,
                    tv: v1_offset,
                });
            }
        }
        let mut indices = Vec::new();
        for j in 0..ny.saturating_sub(1) {
            for i in 0..nx.saturating_sub(1) {
                // C++ W3DWater.cpp:2242-2343: the wave grid only exists over
                // actual water tables — a dry cell gets no geometry instead
                // of drawing a water sheet over land.
                let corners = [
                    [
                        origin.x + i as f32 * cell_size,
                        origin.z + j as f32 * cell_size,
                    ],
                    [
                        origin.x + (i + 1) as f32 * cell_size,
                        origin.z + j as f32 * cell_size,
                    ],
                    [
                        origin.x + (i + 1) as f32 * cell_size,
                        origin.z + (j + 1) as f32 * cell_size,
                    ],
                    [
                        origin.x + i as f32 * cell_size,
                        origin.z + (j + 1) as f32 * cell_size,
                    ],
                ];
                if !self.water_grid_cell_is_wet(&corners, base_y) {
                    continue;
                }
                let i0 = (j * nx + i) as u32;
                let i1 = i0 + 1;
                let i2 = i0 + nx as u32 + 1;
                let i3 = i0 + nx as u32;
                indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
            }
        }
        if patch.is_empty() || indices.is_empty() {
            self.water_grid_mesh = None;
            self.overlay.water_grid_dirty = false;
            return;
        }
        let vertices = fill_water_gpu_upload_vertices(&patch);
        self.water_grid_mesh = Some(GpuWaterPlane {
            vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Water Grid Mesh"),
                contents: cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            vertex_byte_range: None,
            index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Water Grid Indices"),
                contents: cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            index_count: indices.len() as u32,
            texture_name: String::new(),
            jba: false,
            river: false,
        });
        self.overlay.water_grid_dirty = false;
    }

    fn standing_water_diffuse_packed(&self) -> u32 {
        let (r, g, b) = self.water_presentation.standing_water_color;
        let water_diffuse = pack_water_setting_diffuse(
            self.water_presentation
                .setting_at(self.water_rules.time_of_day)
                .surface_color,
        );
        if self.has_admitted_static_lighting {
            // W3DWater.cpp sums all admitted terrain lights. C++ Z-up maps
            // to renderer Y-up, with lights pointing down contributing.
            let lighting = self.chunk_manager.static_lighting();
            compute_standing_water_diffuse_from_lights(
                [r, g, b],
                water_diffuse,
                lighting.ambient,
                lighting
                    .lights
                    .iter()
                    .map(|(position, color)| (position.y, *color)),
            )
        } else {
            compute_standing_water_diffuse_from_lights(
                [r, g, b],
                water_diffuse,
                self.ambient_color,
                std::iter::once((self.sun_direction.y, self.sun_color)),
            )
        }
    }

    fn sync_polygon_water_meshes(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        self.sync_polygon_water_meshes_with_queue(device, None)
    }

    pub(super) fn sync_polygon_water_meshes_with_queue(
        &mut self,
        device: &wgpu::Device,
        queue: Option<&wgpu::Queue>,
    ) -> TerrainResult<()> {
        if self.overlay.water_areas.is_empty() {
            self.polygon_water_meshes.clear();
            self.overlay.polygon_water_mesh_stamp = None;
            self.overlay.polygon_water_alpha_stamp = None;
            self.overlay.polygon_water_cached_alphas.clear();
            self.overlay.polygon_water_indices.clear();
            return Ok(());
        }
        let feather = self.water_rules.feather_water.max(0);
        let diffuse = self.standing_water_diffuse_packed();
        let river_v = self.overlay.river_v_origin;
        let stamp = PolygonWaterMeshStamp {
            river_phase: river_v.to_bits(),
            diffuse,
            feather,
        };
        if self.overlay.polygon_water_mesh_stamp == Some(stamp) {
            return Ok(());
        }
        let transparent_depth = if self.water_rules.show_soft_water_edge
            && self.water_presentation.transparent_water_depth > 0.0
        {
            self.water_presentation.transparent_water_depth
        } else {
            0.0
        };
        let alpha_stamp = (diffuse, feather, transparent_depth.to_bits());
        let alpha_cache_hit = self.overlay.polygon_water_alpha_stamp == Some(alpha_stamp);
        if !alpha_cache_hit {
            self.overlay.polygon_water_cached_alphas.clear();
        }
        let mut alpha_cursor = 0usize;
        let mut packed_vertices = Vec::new();
        let mut vertex_ranges = Vec::new();
        let stride = std::mem::size_of::<WaterGpuVertex>() as u64;
        let max_vertices = usize::try_from(device.limits().max_buffer_size / stride)
            .unwrap_or(usize::MAX);
        let mut spilled = false;
        let mut pending_chunks: Vec<(Vec<WaterGpuVertex>, Vec<(std::ops::Range<wgpu::BufferAddress>, PolygonWaterTopology)>)> = Vec::new();
        let mut append_shape = |vertices: &[crate::terrain::SeaPatchVertex], topology| {
            if !packed_vertices.is_empty()
                && vertices.len() > max_vertices.saturating_sub(packed_vertices.len())
            {
                spilled = true;
                pending_chunks.push((
                    std::mem::take(&mut packed_vertices),
                    std::mem::take(&mut vertex_ranges),
                ));
            }
            let start = packed_vertices.len() as u64 * stride;
            packed_vertices.extend(vertices.iter().map(WaterGpuVertex::from_sea_patch));
            let end = packed_vertices.len() as u64 * stride;
            vertex_ranges.push((start..end, topology));
        };
        // Retail C++ W3DWater.cpp:3270-3288 comments out FEATHER_WATER and draws
        // a single flat water surface feathered smoothly at the shoreline via
        // transparent water depth (no 5-layer vertical ghost stack).
        let height_map = self.height_map.as_ref();
        for area in &self.overlay.water_areas {
            if area.points.len() < 3 {
                continue;
            }
            if area.is_river {
                let Some((vertices, topology)) =
                    bake_river_strip(&area.points, area.river_start, river_v, diffuse)
                else {
                    continue;
                };
                append_shape(&vertices, topology);
                continue;
            }
            let n = area.points.len();
            let mut k = 1usize;
            while k + 1 < n {
                let pt3 = area.points[0];
                let pt2 = area.points[k];
                let pt1 = area.points[k + 1];
                let pt0 = if k + 2 < n {
                    area.points[k + 2]
                } else {
                    area.points[k + 1]
                };
                let quad = [pt0, pt1, pt2, pt3];
                let (mut vertices, topology) =
                    bake_trapezoid_water(&quad, 0.0, river_v, diffuse, 0);
                if transparent_depth > 0.0
                    && let Some(hm) = height_map
                {
                    if alpha_cache_hit
                        && alpha_cursor + vertices.len()
                            <= self.overlay.polygon_water_cached_alphas.len()
                    {
                        for v in &mut vertices {
                            let a_byte =
                                u32::from(self.overlay.polygon_water_cached_alphas[alpha_cursor]);
                            alpha_cursor += 1;
                            v.c = (v.c & 0x00ff_ffff) | (a_byte << 24);
                        }
                    } else {
                        let base_alpha = ((diffuse >> 24) & 0xff) as f32 / 255.0;
                        self.overlay
                            .polygon_water_cached_alphas
                            .reserve(vertices.len());
                        for v in &mut vertices {
                            let depth = (v.y - hm.get_height_at(v.x, v.z)).max(0.0);
                            let t = (depth / transparent_depth).clamp(0.0, 1.0);
                            let smooth = t * t * (3.0 - 2.0 * t);
                            let feather_alpha = smooth * base_alpha;
                            let a_byte = (feather_alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
                            self.overlay.polygon_water_cached_alphas.push(a_byte as u8);
                            v.c = (v.c & 0x00ff_ffff) | (a_byte << 24);
                        }
                        alpha_cursor += vertices.len();
                    }
                }
                append_shape(&vertices, topology);
                k += 2;
            }
        }
        if !alpha_cache_hit && transparent_depth > 0.0 && height_map.is_some() {
            self.overlay.polygon_water_alpha_stamp = Some(alpha_stamp);
        }

        // Fast path during live rendering: update the existing GPU vertex buffer
        // in-place via queue.write_buffer instead of allocating/destroying a
        // fresh Metal buffer every frame.
        let required_bytes = (packed_vertices.len() as u64) * stride;
        if let Some(q) = queue
            && !spilled
            && !packed_vertices.is_empty()
            && self.polygon_water_meshes.len() == vertex_ranges.len()
            && let Some(first_buf) = self.polygon_water_meshes.first().map(|m| &m.vertex_buffer)
            && first_buf.size() == required_bytes
            && self
                .polygon_water_meshes
                .iter()
                .zip(vertex_ranges.iter())
                .all(|(mesh, (range, topo))| {
                    mesh.vertex_buffer == *first_buf
                        && mesh.vertex_byte_range.as_ref() == Some(range)
                        && mesh.index_count == topo.index_count()
                })
        {
            q.write_buffer(first_buf, 0, cast_slice(&packed_vertices));
            self.overlay.polygon_water_mesh_stamp = Some(stamp);
            return Ok(());
        }

        let meshes = &mut self.polygon_water_meshes;
        meshes.clear();
        let cached_indices = &mut self.overlay.polygon_water_indices;
        for (verts, mut ranges) in pending_chunks {
            Self::upload_polygon_water_phase(
                device,
                cached_indices,
                meshes,
                &verts,
                &mut ranges,
            );
        }
        Self::upload_polygon_water_phase(
            device,
            cached_indices,
            meshes,
            &packed_vertices,
            &mut vertex_ranges,
        );
        self.overlay.polygon_water_mesh_stamp = Some(stamp);
        Ok(())
    }

    fn upload_polygon_water_phase(
        device: &wgpu::Device,
        cached_indices: &mut HashMap<PolygonWaterTopology, wgpu::Buffer>,
        meshes: &mut Vec<GpuWaterPlane>,
        vertices: &[WaterGpuVertex],
        ranges: &mut Vec<(std::ops::Range<wgpu::BufferAddress>, PolygonWaterTopology)>,
    ) {
        if ranges.is_empty() {
            return;
        }
        // Each phase owns its upload. Shapes address the shared buffer with
        // local indices and exact byte ranges, including in the shroud pass.
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Polygon water phase vertices"),
            contents: cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        meshes.extend(ranges.drain(..).map(|(range, topology)| {
            let index_buffer = cached_indices.entry(topology).or_insert_with(|| {
                let indices = topology.indices();
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Polygon water indices"),
                    contents: cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                })
            });
            GpuWaterPlane {
                vertex_buffer: vertex_buffer.clone(),
                vertex_byte_range: Some(range),
                index_buffer: index_buffer.clone(),
                index_count: topology.index_count(),
                texture_name: String::new(),
                jba: true,
                river: matches!(topology, PolygonWaterTopology::River { .. }),
            }
        }));
    }

    fn upload_bib_meshes(&mut self) {
        let Some(device) = self.device.clone() else {
            self.bib_meshes.clear();
            return;
        };
        if self.terrain_bibs.is_empty() {
            self.bib_meshes.clear();
            return;
        }
        // C++ W3DBibBuffer::renderBibs (W3DBibBuffer.cpp:392-413): bibs draw
        // alpha-blended through `detailAlphaShader` with TBBib.tga for normal
        // bibs and TBRedBib.tga for highlight bibs (CLAMP addressing,
        // :208-213). Resolve both before baking so the vertex tint/alpha can
        // stand in for the missing art (this install ships neither TGA).
        self.ensure_bib_texture_bind_groups();
        let art_bound = self.bib_art_bound();
        let height_at = |x: f32, z: f32| {
            self.height_map
                .as_ref()
                .map(|hm| hm.get_height_at(x, z))
                .unwrap_or(0.0)
                + ROAD_FLOAT_AMOUNT
        };
        // C++ loadBibsInVertexAndIndexBuffers (W3DBibBuffer.cpp:126-156):
        // per-bib UVs are (0,1) (1,1) (1,0) (0,0) in corner order.
        const BIB_UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let mut normal_vertices = Vec::new();
        let mut normal_indices = Vec::new();
        let mut highlight_vertices = Vec::new();
        let mut highlight_indices = Vec::new();
        for bib in &self.terrain_bibs {
            let (vertices, indices) = if bib.highlight {
                (&mut highlight_vertices, &mut highlight_indices)
            } else {
                (&mut normal_vertices, &mut normal_indices)
            };
            let base = vertices.len() as u32;
            let (color, alpha) = bib_stand_in_appearance(bib.highlight, art_bound);
            for (i, corner) in bib.corners.iter().enumerate() {
                let y = height_at(corner[0], corner[2]);
                vertices.push(OverlayGpuVertex {
                    position: [corner[0], y, corner[2]],
                    color,
                    tex_coords: BIB_UVS[i],
                    road_width: alpha,
                    diffuse: 0xffff_ffff,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let mut meshes = Vec::new();
        if let Some(mut mesh) =
            Self::upload_overlay_mesh(&device, "Faction Bibs", &normal_vertices, &normal_indices)
        {
            mesh.bib_highlight = false;
            meshes.push(mesh);
        }
        if let Some(mut mesh) = Self::upload_overlay_mesh(
            &device,
            "Faction Bibs Highlight",
            &highlight_vertices,
            &highlight_indices,
        ) {
            mesh.bib_highlight = true;
            meshes.push(mesh);
        }
        self.bib_meshes = meshes;
    }

    /// Compatibility renderer for terrain visuals without an attached W3D
    /// model renderer. Native Main disables these crossed-card stand-ins.
    fn upload_prop_meshes(&mut self) {
        if self.native_prop_models {
            self.prop_meshes.clear();
            return;
        }
        const PROP_CARD_UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let Some(device) = self.device.as_ref() else {
            self.prop_meshes.clear();
            return;
        };
        if self.terrain_props.is_empty() {
            self.prop_meshes.clear();
            return;
        }
        let height_at = |x: f32, z: f32| {
            self.height_map
                .as_ref()
                .map(|hm| hm.get_height_at(x, z))
                .unwrap_or(0.0)
        };
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for prop in &self.terrain_props {
            let [px, _, pz] = prop.position;
            let y = height_at(px, pz);
            // C++ W3DPropBuffer scales each prop about its model size; the
            // stand-in card derives its footprint from the same scale field.
            let size = (prop.scale.max(0.1) * 10.0).min(40.0);
            let half = size * 0.5;
            let (sin, cos) = prop.angle.sin_cos();
            // Deterministic tint: hash the model name into a green-brown band
            // (rocks vs bushes) the way the tree buffer tints stand-ins.
            let mut hash: u32 = 0x811c_9dc5;
            for byte in prop.model_name.bytes() {
                hash = hash.wrapping_mul(0x0100_0193).wrapping_add(byte as u32);
            }
            let t = (hash & 0xff) as f32 / 255.0;
            let tint = [0.30 + 0.20 * t, 0.34 + 0.16 * t, 0.22 + 0.10 * (1.0 - t)];
            for axis in 0..2 {
                let (dx, dz) = if axis == 0 {
                    (cos * half, sin * half)
                } else {
                    (-sin * half, cos * half)
                };
                let corners = [
                    [px - dx, y, pz - dz],
                    [px + dx, y, pz + dz],
                    [px + dx, y + size, pz + dz],
                    [px - dx, y + size, pz - dz],
                ];
                let base = vertices.len() as u32;
                for (i, corner) in corners.iter().enumerate() {
                    vertices.push(OverlayGpuVertex {
                        position: *corner,
                        color: tint,
                        tex_coords: PROP_CARD_UVS[i],
                        road_width: 0.9,
                        diffuse: 0xffff_ffff,
                    });
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
        self.prop_meshes = Self::upload_overlay_mesh(device, "Terrain Props", &vertices, &indices)
            .into_iter()
            .collect();
    }

    /// True when at least one real bib TGA resolved (bind groups keyed
    /// `bib_normal` / `bib_highlight` in `water_named_bind_groups`).
    fn bib_art_bound(&self) -> bool {
        self.water_named_bind_groups.contains_key("bib_highlight")
            || self.water_named_bind_groups.contains_key("bib_normal")
    }

    /// C++ W3DBibBuffer constructor (W3DBibBuffer.cpp:208-213): TBBib.tga +
    /// TBRedBib.tga with CLAMP addressing. Cached by name; retried only when
    /// the bind groups are missing (map/device reset clears the cache).
    fn ensure_bib_texture_bind_groups(&mut self) {
        const BIB_TEXTURES: [(&str, &str); 2] = [
            ("bib_normal", "TBBib.tga"),
            ("bib_highlight", "TBRedBib.tga"),
        ];
        if BIB_TEXTURES
            .iter()
            .all(|(key, _)| self.water_named_bind_groups.contains_key(*key))
        {
            return;
        }
        let Some(device) = self.device.clone() else {
            return;
        };
        let Some(layout) = self.road_texture_bind_group_layout.clone() else {
            return;
        };
        let device = device.as_ref();
        for (key, file) in BIB_TEXTURES {
            if self.water_named_bind_groups.contains_key(key) {
                continue;
            }
            let Some((texture, source)) =
                self.load_first_available_named_overlay_texture(device, file)
            else {
                // Asset gap (documented): TBBib.tga / TBRedBib.tga are absent
                // from this install. Without the real art the bib reads as
                // the translucent stand-in tint baked into vertex color.
                log::debug!("bib texture {file} not found ({key}); vertex-color fallback");
                continue;
            };
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            // C++ sets CLAMP addressing on both bib textures (:210-213).
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("Faction Bib Sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&format!("Faction Bib {file} Bind Group")),
                layout: layout.as_ref(),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            });
            self.water_named_bind_groups.insert(
                key.to_string(),
                NamedWaterBind {
                    _texture: texture,
                    bind_group,
                },
            );
            let _ = source;
        }
    }

    fn upload_snow_mesh(
        &mut self,
        camera: impl FnOnce() -> Option<snow_camera::SnowCamera>,
        snow: Option<&crate::snow::SnowRenderState>,
    ) {
        self.snow_mesh.index_count = 0;
        let Some(device) = self.device.as_ref() else {
            return;
        };
        let Some(snow) = snow.filter(|snow| snow.definition.snow_enabled) else {
            self.snow_mesh = SnowMesh::default();
            return;
        };
        // C++ W3DSnowManager::render rejects invisible weather before clipping.
        if !snow.manager.is_visible() {
            return;
        }
        let Some(camera) = camera() else {
            return;
        };
        let flakes = snow
            .manager
            .flake_positions_y_up_clipped(camera.position_y_up, Some(camera.visible_xy));
        if flakes.is_empty() {
            return;
        }
        let quad = snow.manager.quad_size();
        let vertices = &mut self.snow_mesh.staging;
        vertices.clear();
        vertices.reserve(flakes.len() * 4);
        for flake in flakes {
            for (pos, uv) in camera.quad(flake, quad) {
                vertices.push(OverlayGpuVertex {
                    position: pos,
                    color: [1.0, 1.0, 1.0],
                    tex_coords: uv,
                    road_width: 1.0,
                    diffuse: 0xc0ff_ffff,
                });
            }
        }
        self.snow_mesh.upload(device, self.queue.as_deref());
    }

    fn upload_smudge_mesh(&mut self) {
        let Some(device) = self.device.as_ref() else {
            self.smudge_mesh = None;
            return;
        };
        let mut smudges = self.overlay.smudges.clone();
        let __smudge = get_smudge_manager();
        if let Ok(mgr) = __smudge.lock() {
            for s in mgr.collect_used_smudges() {
                if s.size > 0.0 && s.opacity > 0.0 {
                    smudges.push(TerrainSmudge {
                        position: [s.pos.x, s.pos.y, s.pos.z],
                        offset: [s.offset.x, s.offset.y],
                        size: s.size,
                        opacity: s.opacity,
                    });
                }
            }
        }
        if smudges.is_empty() {
            self.smudge_mesh = None;
            return;
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for smudge in &smudges {
            let half = smudge.size.max(0.1) * 0.5;
            let y = smudge.position[1] + 0.05;
            let ox = smudge.offset[0];
            let oz = smudge.offset[1];
            // C++ 5-vertex quad: 4 corners + center UV offset.
            let cx = smudge.position[0];
            let cz = smudge.position[2];
            let corners = [
                [cx - half, y, cz - half],
                [cx + half, y, cz - half],
                [cx + half, y, cz + half],
                [cx - half, y, cz + half],
                [cx + ox, y, cz + oz],
            ];
            let uvs = [
                [0.0, 0.0],
                [1.0, 0.0],
                [1.0, 1.0],
                [0.0, 1.0],
                [0.5 + ox * 0.15, 0.5 + oz * 0.15],
            ];
            let base = vertices.len() as u32;
            for i in 0..5 {
                vertices.push(OverlayGpuVertex {
                    position: corners[i],
                    color: [1.0, 0.85, 0.7],
                    tex_coords: uvs[i],
                    road_width: smudge.opacity,
                    diffuse: ((smudge.opacity * 180.0) as u32) << 24 | 0x00c0_a080,
                });
            }
            // Two triangles per corner pair through the warped center.
            indices.extend_from_slice(&[
                base,
                base + 1,
                base + 4,
                base + 1,
                base + 2,
                base + 4,
                base + 2,
                base + 3,
                base + 4,
                base + 3,
                base,
                base + 4,
            ]);
        }
        self.smudge_mesh = Self::upload_overlay_mesh(device, "Heat Smudge", &vertices, &indices);
    }

    fn upload_flat_lod_meshes(&mut self) {
        let Some(device) = self.device.as_ref() else {
            self.flat_lod_meshes.clear();
            return;
        };
        let use_flat = matches!(
            self.lod_setting,
            TerrainVisualLOD::Min | TerrainVisualLOD::Disable | TerrainVisualLOD::StretchNoClouds
        );
        if !use_flat {
            self.flat_lod_meshes.clear();
            return;
        }
        let Some(height_map) = self.height_map.as_ref() else {
            self.flat_lod_meshes.clear();
            return;
        };
        struct MapRef<'a>(&'a HeightMap);
        impl TerrainBackgroundHeightMap for MapRef<'_> {
            fn x_extent(&self) -> i32 {
                self.0.width as i32
            }
            fn y_extent(&self) -> i32 {
                self.0.height as i32
            }
            fn height(&self, x: i32, y: i32) -> i32 {
                self.0.get_raw_height(x, y) as i32
            }
            fn static_diffuse(&self, _x: i32, _y: i32) -> u32 {
                0xffff_ffff
            }
            fn border_size_inline(&self) -> i32 {
                self.0.border_size
            }
        }
        let mut bg = W3DTerrainBackground::default();
        let w = height_map.width.min(17) as i32;
        bg.allocate_terrain_buffers(&MapRef(height_map), 0, 0, w);
        let buffers = bg.do_tessellated_update(
            BgRegion::new(0, 0, height_map.width as i32, height_map.height as i32),
            &MapRef(height_map),
            true,
        );
        if buffers.vertices.is_empty() || buffers.indices.is_empty() {
            self.flat_lod_meshes.clear();
            return;
        }
        let gpu: Vec<OverlayGpuVertex> = buffers
            .vertices
            .iter()
            .map(|v| OverlayGpuVertex::from_cpp_xyzduv(v.x, v.y, v.z, v.diffuse, v.u1, v.v1))
            .collect();
        let indices: Vec<u32> = buffers.indices.iter().map(|i| *i as u32).collect();
        self.flat_lod_meshes = Self::upload_overlay_mesh(device, "Flat LOD Tiles", &gpu, &indices)
            .into_iter()
            .collect();
    }

    fn record_overlay_draws(&self, pass: &mut RenderPass<'_>, inline_bibs: bool) {
        let (Some(road_pipeline), Some(camera_bg)) = (
            self.road_pipeline.as_ref(),
            self.terrain_camera_bind_group.as_ref(),
        ) else {
            return;
        };
        if let Some(road_bg) = self.road_texture_bind_group.as_ref() {
            let mut extra = self.prop_meshes.iter()
                .chain(self.flat_lod_meshes.iter())
                .chain(self.smudge_mesh.iter())
                .peekable();
            if extra.peek().is_some() {
                pass.set_pipeline(road_pipeline);
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, road_bg, &[]);
                for mesh in extra {
                    pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                    pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                }
            }
        }
        if inline_bibs {
            self.record_bib_draws(pass);
        }
        if let (Some(vertices), Some(indices), Some(snow_bg), Some(snow_pipeline)) = (
            self.snow_mesh.vertex_buffer.as_ref(),
            self.snow_mesh.index_buffer.as_ref(),
            self.snow_texture_bind_group.as_ref(),
            self.snow_pipeline.as_ref(),
        )
            && self.snow_mesh.index_count != 0
        {
            pass.set_pipeline(snow_pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, snow_bg, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.snow_mesh.index_count, 0, 0..1);
        }
    }

    pub fn record_bib_draws(&self, pass: &mut RenderPass<'_>) {
        if !self.enabled || self.bib_meshes.is_empty() {
            return;
        }
        let (Some(terrain_alpha_pipeline), Some(camera_bg)) = (
            self.terrain_alpha_pipeline.as_ref(),
            self.terrain_camera_bind_group.as_ref(),
        ) else {
            return;
        };
        // C++ W3DBibBuffer::renderBibs (W3DBibBuffer.cpp:404-412): normal
        // bibs draw under TBBib.tga, then highlight bibs under TBRedBib.tga.
        // Without resolved bib art the meshes fall back to the road bind
        // group and the baked stand-in tint/alpha.
        pass.set_pipeline(terrain_alpha_pipeline);
        pass.set_bind_group(0, camera_bg, &[]);
        for mesh in &self.bib_meshes {
            let bib_bg = if mesh.bib_highlight {
                self.water_named_bind_groups
                    .get("bib_highlight")
                    .or_else(|| self.water_named_bind_groups.get("bib_normal"))
            } else {
                self.water_named_bind_groups.get("bib_normal")
            }
            .map(|named| &named.bind_group)
            .or(self.road_texture_bind_group.as_ref());
            let Some(bg) = bib_bg else {
                continue;
            };
            pass.set_bind_group(1, bg, &[]);
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }
    fn rebuild_all_overlays(&mut self) {
        // The shoreline height/rules producers upload their new tiles directly.
        // Only cold or recreated GPU resources need a deferred upload here.
        if self.shoreline_meshes.is_empty() && !self.overlay.shoreline_tiles.is_empty() {
            self.upload_shoreline_meshes();
        }
        if let Some(device) = self.device.clone() {
            self.upload_water_grid_mesh(device.as_ref());
            let _ = self.sync_polygon_water_meshes(device.as_ref());
        }
        self.upload_bib_meshes();
        self.upload_prop_meshes();
        self.upload_smudge_mesh();
        self.upload_flat_lod_meshes();
        self.overlay.overlays_dirty = false;
    }
    /// C++ sort-order parity: shoreline feathering is already computed smoothly
    /// from `height_map` inside `water_river.wgsl` / `water_sea.wgsl`. Writing
    /// destination alpha < 1.0 onto the `Bgra8Unorm` main render target punches
    /// black sawtooth triangles along the dry beach under Metal compositing and
    /// PNG readback, so keep the terrain's opaque destination alpha intact.
    pub fn record_shoreline_draws(&self, _pass: &mut RenderPass<'_>) {}

    /// C++ `WaterRenderObjClass::renderWater` + `renderWaterMesh`: river strips
    /// (drawRiverWater), standing-water trapezoids (drawTrapezoidWater) and the
    /// animated water grid mesh. Rivers use the JBA river pixel shader with the
    /// alpha-edge stage; trapezoids use the flat-water trapezoid shader.
    pub fn record_extra_water_draws(&self, pass: &mut RenderPass<'_>) {
        let Some(camera_bg) = self.terrain_camera_bind_group.as_ref() else {
            return;
        };

        let river_pipeline = if self.water_additive_blend {
            self.river_gpu
                .river_additive_pipeline
                .as_ref()
                .or(self.river_gpu.pipeline.as_ref())
        } else {
            self.river_gpu.pipeline.as_ref()
        };
        let trapezoid_pipeline = if self.water_additive_blend {
            self.river_gpu
                .trapezoid_additive_pipeline
                .as_ref()
                .or(self.river_gpu.trapezoid_pipeline.as_ref())
        } else {
            self.river_gpu.trapezoid_pipeline.as_ref()
        };
        if let (Some(river_pipeline), Some(river_bg)) =
            (river_pipeline, self.river_gpu.bind_group.as_ref())
        {
            let mut started = false;
            for mesh in self.polygon_water_meshes.iter().filter(|m| m.river) {
                if !started {
                    pass.set_pipeline(river_pipeline);
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, river_bg, &[]);
                    started = true;
                }
                pass.set_vertex_buffer(0, mesh.vertex_slice());
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }
        let shroud = if self.overlay.shroud_cells.is_empty() {
            self.shroud_gpu.neutral_bind_group.as_ref()
        } else {
            self.shroud_gpu
                .bind_group
                .as_ref()
                .or(self.shroud_gpu.neutral_bind_group.as_ref())
        };
        if let (Some(trapezoid_pipeline), Some(trapezoid_bg), Some(shroud)) = (
            trapezoid_pipeline,
            self.river_gpu.trapezoid_bind_group.as_ref(),
            shroud,
        ) {
            // C++ renderWaterMesh draws with setupFlatWaterShader (trapezoid
            // shader); the trapezoid bind group carries `is_trapezoid = 1`
            // (no river alpha-edge stage).
            let mut started = false;
            for mesh in self
                .polygon_water_meshes
                .iter()
                .filter(|m| m.jba && !m.river)
                .chain(self.water_grid_mesh.iter())
            {
                if !started {
                    pass.set_pipeline(trapezoid_pipeline);
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, trapezoid_bg, &[]);
                    pass.set_bind_group(2, shroud, &[]);
                    started = true;
                }
                pass.set_vertex_buffer(0, mesh.vertex_slice());
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }
    }
}

/// Vertex tint + alpha for a faction bib. With the C++ art (TBBib.tga /
/// TBRedBib.tga, W3DBibBuffer.cpp:208-209) the texture carries everything and
/// the tint stays white; without it the bib reads as a translucent stand-in —
/// red for the placement highlight, pale for a normal bib — through the
/// `detailAlphaShader`-style blend.
fn bib_stand_in_appearance(highlight: bool, art_bound: bool) -> ([f32; 3], f32) {
    match (highlight, art_bound) {
        (true, false) => ([1.0, 0.2, 0.2], 0.45),
        (true, true) => ([1.0, 1.0, 1.0], 1.0),
        (false, false) => ([0.95, 0.93, 0.9], 0.45),
        (false, true) => ([1.0, 1.0, 1.0], 1.0),
    }
}

const WATER_UV_FACTOR: f32 = 150.0;
const HEIGHT_TO_USE: f32 = 0.5;

/// C++ `loadSetting` packs `RGBAColorInt` as A<<24 | R<<16 | G<<8 | B with
/// raw 0-255 channels. The parsed Water.ini value keeps the raw scale, but
/// the not-yet-loaded INI default is a 0-1 float tuple — packing that raw
/// produced (0,0,1,1) near-black water. Detect the 0-1 scale and rescale.
/// Pathological 0-255 colors with every channel <= 1 do not occur in
/// retail Water.ini (minimum channel is 32).
fn pack_water_setting_diffuse(color: (f32, f32, f32, f32)) -> u32 {
    let scaled = if color.0 <= 1.0 && color.1 <= 1.0 && color.2 <= 1.0 && color.3 <= 1.0 {
        (
            color.0 * 255.0,
            color.1 * 255.0,
            color.2 * 255.0,
            color.3 * 255.0,
        )
    } else {
        color
    };
    let r = scaled.0.round().clamp(0.0, 255.0) as u32;
    let g = scaled.1.round().clamp(0.0, 255.0) as u32;
    let b = scaled.2.round().clamp(0.0, 255.0) as u32;
    let a = scaled.3.round().clamp(0.0, 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// C++ `WaterRenderObjClass::drawTrapezoidWater` — authored Z + world UVs.
/// With `feather > 0` this is the C++ "WAVY_WATER" feather branch: per-layer
/// alpha table (W3DWater.cpp:3152-3156), `z += (sin(phase)-1)*0.5` wave and
/// wave-perturbed UVs (W3DWater.cpp:3178-3184); otherwise the flat branch
/// (W3DWater.cpp:3230-3235).
fn bake_trapezoid_water(
    points: &[[f32; 3]; 4],
    z_off: f32,
    v_origin: f32,
    diffuse: u32,
    feather: i32,
) -> (Vec<crate::terrain::SeaPatchVertex>, PolygonWaterTopology) {
    let origin = Vec3::new(points[0][0], points[0][1] + z_off, points[0][2]);
    let p1 = Vec3::new(points[1][0], points[1][1] + z_off, points[1][2]);
    let p2 = Vec3::new(points[2][0], points[2][1] + z_off, points[2][2]);
    let p3 = Vec3::new(points[3][0], points[3][1] + z_off, points[3][2]);
    let u_vec1 = p1 - origin;
    let v_vec1 = p3 - origin;
    let u_vec2 = p2 - p3;
    let v_vec2 = p2 - p1;
    let mut u_count = ((u_vec1.length() + u_vec2.length()) / (8.0 * MAP_XY)).floor() as i32;
    let mut v_count = ((v_vec1.length() + v_vec2.length()) / (8.0 * MAP_XY)).floor() as i32;
    if u_count < 1 {
        u_count = 1;
    }
    if v_count < 1 {
        v_count = 1;
    }
    u_count = u_count.min(50);
    v_count = v_count.min(50);
    u_count += 1;
    v_count += 1;
    // Feather layers swap the vertex alpha for the layer-count table and add
    // the traveling wave to Z and UVs; flat water keeps the ini diffuse alpha.
    let (vert_diffuse, feather_wave) = if feather > 0 {
        let alpha: i32 = match feather {
            5 => 80,
            4 => 110,
            3 => 140,
            2 => 200,
            _ => 255,
        };
        ((diffuse & 0x00ff_ffff) | ((alpha as u32) << 24), true)
    } else {
        (diffuse, false)
    };
    let const_a = 0.02 * (11.0 * v_origin).cos();
    let const_b = 0.02 * (5.0 * v_origin).cos();
    let const_c = 25.0 * v_origin;
    let const_d = std::f32::consts::PI / (4.0 * MAP_XY);
    let oo_water = 1.0 / WATER_UV_FACTOR;
    let du_step = 1.0 / (u_count - 1) as f32;
    let dv_step = 1.0 / (v_count - 1) as f32;
    let mut verts = Vec::with_capacity((u_count * v_count) as usize);
    for j in 0..v_count {
        let dv = j as f32 * dv_step;
        for i in 0..u_count {
            let du = i as f32 * du_step;
            let vertex = origin + u_vec1 * du + v_vec1 * dv + (v_vec2 - v_vec1) * (dv * du);
            // C++ feather branch: wave displaces Z and the wave height feeds
            // back into U/V. The flat branch uses the original sine lookup.
            let (tu, tv, y) = if feather_wave {
                let wave = ((const_c + vertex.x * const_d).sin() - 1.0) * 0.5;
                (
                    vertex.x * oo_water + const_a * wave,
                    vertex.z * oo_water + const_b * wave,
                    vertex.y + wave,
                )
            } else {
                (
                    vertex.x * oo_water + const_a * fast_sin(const_c + vertex.x * const_d),
                    vertex.z * oo_water + const_b * fast_sin(const_c + vertex.z * const_d),
                    vertex.y,
                )
            };
            verts.push(crate::terrain::SeaPatchVertex {
                x: vertex.x,
                y,
                z: vertex.z,
                c: vert_diffuse,
                tu,
                tv,
            });
        }
    }
    (
        verts,
        PolygonWaterTopology::Trapezoid {
            columns: u_count as u32,
            rows: v_count as u32,
        },
    )
}

/// C++ `WaterRenderObjClass::drawRiverWater` — bank pairs from `riverStart`.
fn bake_river_strip(
    points: &[[f32; 3]],
    river_start: i32,
    v_origin: f32,
    diffuse: u32,
) -> Option<(Vec<crate::terrain::SeaPatchVertex>, PolygonWaterTopology)> {
    let n = points.len();
    if n < 4 {
        return None;
    }
    if river_start < 0 || river_start as usize >= n.saturating_sub(1) {
        return None;
    }
    let pair_count = n / 2;
    let rectangle_count = pair_count.saturating_sub(1);
    if rectangle_count == 0 {
        return None;
    }
    let mut total_len = 0.0f32;
    let mut end_len = 0.0f32;
    for i in 0..n - 1 {
        let a = points[i];
        let b = points[i + 1];
        let dx = a[0] - b[0];
        let dz = a[2] - b[2];
        let cur = (dx * dx + dz * dz).sqrt();
        total_len += cur;
        if i == river_start as usize {
            end_len = cur;
        }
    }
    if end_len <= f32::EPSILON {
        end_len = 1.0;
    }
    let length_of_river = (total_len * 0.5) - end_len;
    let repeat_count = length_of_river / end_len;
    let v_scale = repeat_count / rectangle_count as f32;
    let mut inner = river_start;
    let mut outer = river_start + 1;
    let mut verts = Vec::with_capacity(pair_count * 2);
    let const_a = 3.0 * v_origin;
    for i in 0..pair_count {
        let inner_pt = points[outer as usize];
        let outer_pt = points[inner as usize];
        outer += 1;
        inner -= 1;
        if inner < 0 {
            inner = (n - 1) as i32;
        }
        if outer >= n as i32 {
            outer = 0;
        }
        let v = v_scale * i as f32;
        let wobble = -v_origin + v + fast_sin(2.0 * std::f32::consts::PI * v - const_a) / 22.0;
        verts.push(crate::terrain::SeaPatchVertex {
            x: inner_pt[0],
            y: inner_pt[1],
            z: inner_pt[2],
            c: diffuse,
            tu: HEIGHT_TO_USE,
            tv: wobble,
        });
        verts.push(crate::terrain::SeaPatchVertex {
            x: outer_pt[0],
            y: outer_pt[1],
            z: outer_pt[2],
            c: diffuse,
            tu: 0.0,
            tv: wobble,
        });
    }
    Some((
        verts,
        PolygonWaterTopology::River {
            rectangles: rectangle_count as u32,
        },
    ))
}

#[cfg(test)]
mod overlay_gpu_tests {
    use super::{TerrainVisualImpl, WATER_UV_FACTOR, bake_river_strip, bake_trapezoid_water};

    #[test]
    fn trapezoid_bake_uses_authored_z_and_world_uvs() {
        crate::test_support::ensure_ambient_host();
        let points = [
            [0.0, 10.0, 0.0],
            [80.0, 12.0, 0.0],
            [80.0, 14.0, 80.0],
            [0.0, 16.0, 80.0],
        ];
        let (verts, topology) = bake_trapezoid_water(&points, 0.0, 0.0, 0xffff_ffff, 0);
        assert!(!verts.is_empty());
        assert_eq!(
            topology.indices(),
            [0, 4, 3, 0, 1, 4, 1, 5, 4, 1, 2, 5, 3, 7, 6, 3, 4, 7, 4, 8, 7, 4, 5, 8],
        );
        assert!(
            (verts[0].y - 10.0).abs() < 1.0e-3,
            "lake verts must keep authored Z, not flatten to water_position_z; y={}",
            verts[0].y
        );
        assert!(
            verts[0].tu.abs() < 0.05,
            "world UV at origin x=0 must be ~0, not grid tx*4; tu={}",
            verts[0].tu
        );
        let last = verts.last().copied().unwrap();
        assert!(
            (last.y - 14.0).abs() < 1.0e-2,
            "far corner interpolates authored Z; y={}",
            last.y
        );
        assert!(
            (last.tu - 80.0 / WATER_UV_FACTOR).abs() < 0.05,
            "world UV uses vertex.x/150; tu={}",
            last.tu
        );
    }

    #[test]
    fn river_bake_uses_bank_pairs_not_centerline_offset() {
        crate::test_support::ensure_ambient_host();
        let points = [
            [0.0, 5.0, 0.0],
            [0.0, 5.0, 20.0],
            [40.0, 6.0, 20.0],
            [40.0, 6.0, 0.0],
        ];
        let (verts, topology) = bake_river_strip(&points, 0, 0.0, 0xffff_ffff).unwrap();
        assert_eq!(verts.len(), 4);
        assert_eq!(topology.indices(), [0, 1, 3, 0, 3, 2]);
        assert!(
            verts
                .iter()
                .all(|v| v.x.abs() < 1.0 || (v.x - 40.0).abs() < 1.0),
            "bank pairs use authored XY, not ±12 centerline zigzag: {:?}",
            verts.iter().map(|v| v.x).collect::<Vec<_>>()
        );
        assert!(verts.iter().any(|v| (v.y - 5.0).abs() < 1.0e-3));
        assert!(verts.iter().any(|v| (v.y - 6.0).abs() < 1.0e-3));
    }

    #[test]
    fn animated_water_uvs_use_the_original_lookup_table() {
        // First signed bank value on Lone Eagle at the first water update,
        // from the original drawRiverWater + WWMath::Fast_Sin source.
        let banks = [
            [0.0, 5.0, 0.0],
            [0.0, 5.0, 20.0],
            [40.0, 6.0, 20.0],
            [40.0, 6.0, 0.0],
        ];
        let (river, _) = bake_river_strip(&banks, 0, 0.002, 0xffff_ffff).unwrap();
        // Lone Eagle's 8×4 pond control with the original flat-water setting.
        let pond = [
            [798.0, 7.0, 3216.0],
            [1058.0, 7.0, 3016.0],
            [924.0, 7.0, 2917.0],
            [753.0, 7.0, 3082.0],
        ];
        let (flat, _) = bake_trapezoid_water(&pond, 0.0, 0.0, 0xffff_ffff, 0);
        let max_ulps = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            0
        } else {
            2
        };
        for (actual, expected) in [
            (river[0].tv.to_bits(), 0xbb14_f1e4),
            (river[1].tv.to_bits(), 0xbb14_f1e4),
            (flat[7].tu.to_bits(), 0x40e2_56ba),
            (flat[7].tv.to_bits(), 0x41a0_b37f),
        ] {
            assert!(
                actual.abs_diff(expected) <= max_ulps,
                "got {actual:08x}, expected {expected:08x}"
            );
        }
    }

    #[test]
    fn leftover_add_water_velocity_drains_into_live_grid() {
        crate::test_support::ensure_ambient_host();
        let Some(tv) = gamelogic::helpers::TheTerrainVisual::get() else {
            return;
        };
        let _ = tv.take_water_velocity_impulses();
        tv.add_water_velocity(10.0, 10.0, 1.5, 7.0);
        let mut visual = TerrainVisualImpl::new();
        visual.set_water_grid_resolution(4.0, 4.0, 10.0);
        visual.set_water_transform(0.0, 0.0, 0.0, 5.0);
        visual.set_water_attenuation_factors(1.0, 0.0, 0.0, 10.0);
        visual.enable_water_grid(true);
        visual.drain_leftover_water_velocity();
        assert!(
            !visual.water_grid_state().velocity_events.is_empty(),
            "leftover addWaterVelocity must drain onto the live water grid"
        );
    }

    /// The presentation R8 feed must land the payload in the shroud cells
    /// (replacing the empty/1x1-fallback state), honour the projected origin
    /// in world sampling, and treat an identical re-feed as a no-op state.
    #[test]
    fn shroud_overlay_r8_feed_replaces_fallback_state() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        assert!(
            visual.shroud_alpha_at_world(0.0, 0.0) == 1.0,
            "uninitialized overlay must fail open (fully visible)"
        );

        let (w, h) = (4i32, 3i32);
        let mut payload = vec![255u8; (w * h) as usize];
        payload[0] = 0; // shrouded
        payload[1] = 128; // fogged
        visual.set_shroud_overlay_r8(w, h, 40.0, [80.0, 40.0], &payload);

        assert_eq!(visual.shroud_alpha_at_world(80.0, 40.0), 0.0);
        assert_eq!(visual.shroud_alpha_at_world(120.0, 40.0), 128.0 / 255.0);
        assert_eq!(visual.shroud_alpha_at_world(160.0, 80.0), 1.0);
        // OOB clamps to the nearest cell instead of panicking.
        assert_eq!(visual.shroud_alpha_at_world(-1000.0, -1000.0), 0.0);

        // Identical re-feed: allowed and state-preserving (no panic, same
        // sampling), which keeps the per-frame presentation feed cheap.
        visual.set_shroud_overlay_r8(w, h, 40.0, [80.0, 40.0], &payload);
        assert_eq!(visual.shroud_alpha_at_world(80.0, 40.0), 0.0);

        // A real change flows through, including a resize.
        let small = vec![64u8; 4];
        visual.set_shroud_overlay_r8(2, 2, 40.0, [0.0, 0.0], &small);
        assert_eq!(visual.shroud_alpha_at_world(0.0, 0.0), 64.0 / 255.0);
        assert_eq!(visual.shroud_alpha_at_world(80.0, 40.0), 64.0 / 255.0);

        // Undersized payload is rejected: previous overlay state retained.
        visual.set_shroud_overlay_r8(4, 4, 40.0, [0.0, 0.0], &[0u8; 3]);
        assert_eq!(visual.shroud_alpha_at_world(0.0, 0.0), 64.0 / 255.0);

        // Identical pixels can represent a different world projection.
        visual.set_shroud_overlay_r8(2, 2, 20.0, [100.0, 0.0], &[0, 255, 0, 255]);
        visual.set_shroud_overlay_r8(2, 2, 20.0, [80.0, 0.0], &[0, 255, 0, 255]);
        assert_eq!(visual.shroud_alpha_at_world(100.0, 0.0), 1.0);
        visual.clear_shroud_overlay();
        assert_eq!(visual.shroud_alpha_at_world(80.0, 0.0), 1.0);
        visual.set_shroud_overlay_r8(2, 2, 20.0, [80.0, 0.0], &[0, 255, 0, 255]);
        assert_eq!(visual.shroud_alpha_at_world(80.0, 0.0), 0.0);
    }
}

/// Each drawable shoreline cell needs four positive water samples. Bound the
/// corner queries using the same integer rounding as the water lookup.
fn shoreline_cell_window(
    map: &HeightMap,
    min: [i32; 2],
    max: [i32; 2],
) -> [std::ops::Range<i32>; 2] {
    use game_engine::base_type::real_to_int_floor;
    if min[0] > max[0] || min[1] > max[1] {
        return [0..0, 0..0];
    }
    let scale = if map.scale.abs() > f32::EPSILON { map.scale } else {
        generals_sim::terrain::MAP_XY_FACTOR
    };
    std::array::from_fn(|axis| {
        let samples = [map.width, map.height][axis] as i32;
        let full = 0..samples.saturating_sub(1).max(0);
        if samples < 2 || scale <= 0.0 || !scale.is_finite() {
            return full;
        }
        // The C++ conversion returns a sentinel on overflow. Only binary
        // search when all inputs stay in its monotone integer range.
        let max_distance = i64::from(map.border_size)
            .abs()
            .max((i64::from(samples - 1) - i64::from(map.border_size)).abs());
        if max_distance > i64::from(i32::MAX) || max_distance as f32 * scale >= 1_073_741_824.0 {
            return full;
        }
        let boundary = |bound, inclusive| {
            let mut start = 0;
            let mut end = samples;
            while start < end {
                let mid = start + (end - start) / 2;
                let world = (mid - map.border_size) as f32 * scale;
                let sample = real_to_int_floor(world + 0.5);
                if sample < bound || (inclusive && sample == bound) {
                    start = mid + 1;
                } else {
                    end = mid;
                }
            }
            start
        };
        boundary(min[axis], false)..boundary(max[axis], true).saturating_sub(1)
    })
}


impl SnowMesh {
    fn upload(&mut self, device: &wgpu::Device, queue: Option<&wgpu::Queue>) {
        let vertices = cast_slice(&self.staging);
        let quads = self.staging.len() / 4;
        self.index_count = (quads * 6) as u32;
        if quads == 0 {
            return;
        }
        let vertex_bytes = vertices.len() as u64;
        let max_bytes = device.limits().max_buffer_size;
        if let Some(queue) = queue {
            if self.vertex_buffer.as_ref().is_none_or(|buffer| buffer.size() < vertex_bytes) {
                self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Snow vertices"),
                    size: vertex_bytes.next_power_of_two().min(max_bytes),
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            queue.write_buffer(self.vertex_buffer.as_ref().unwrap(), 0, vertices);
        } else {
            self.vertex_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Snow vertices"),
                contents: vertices,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            }));
        }

        let index_bytes_per_quad = (6 * std::mem::size_of::<u32>()) as u64;
        let index_bytes = quads as u64 * index_bytes_per_quad;
        if self.index_buffer.as_ref().is_none_or(|buffer| buffer.size() < index_bytes) {
            // Quad topology only grows. Repeat draws only update the vertex stream.
            let capacity = quads.next_power_of_two()
                .min((max_bytes / index_bytes_per_quad) as usize)
                .max(quads);
            let indices = (0..capacity as u32).flat_map(|quad| {
                let base = quad * 4;
                [base, base + 1, base + 2, base, base + 2, base + 3]
            }).collect::<Vec<_>>();
            self.index_buffer = Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Snow quad indices"),
                contents: cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            }));
        }
    }
}
