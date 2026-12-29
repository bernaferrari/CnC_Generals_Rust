// Included by `terrain_visual/impl_gpu.rs`: GPU init, chunk/road/scorch mesh updates, and draw recording.

const CHUNK_COPY_ALIGNMENT: usize = wgpu::COPY_BUFFER_ALIGNMENT as usize;

/// Byte range `[start, end)` within a persistent GPU buffer pending upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirtyByteSpan {
    start: usize,
    end: usize,
}

#[inline]
const fn align_down_usize(value: usize, align: usize) -> usize {
    value & !(align - 1)
}

#[inline]
const fn align_up_usize(value: usize, align: usize) -> usize {
    value.saturating_add(align - 1) & !(align - 1)
}

#[inline]
const fn align_down_u64(value: u64, align: u64) -> u64 {
    value & !(align - 1)
}

#[inline]
const fn align_up_u64(value: u64, align: u64) -> u64 {
    value.saturating_add(align - 1) & !(align - 1)
}

/// Align `span` to `wgpu::COPY_BUFFER_ALIGNMENT` (4 bytes) and clamp to `buffer_len`.
fn align_dirty_span(span: DirtyByteSpan, buffer_len: usize) -> Option<DirtyByteSpan> {
    if span.start >= span.end || span.start >= buffer_len {
        return None;
    }
    let start = align_down_usize(span.start, CHUNK_COPY_ALIGNMENT);
    let end = align_up_usize(span.end.min(buffer_len), CHUNK_COPY_ALIGNMENT).min(buffer_len);
    (start < end).then_some(DirtyByteSpan { start, end })
}

/// Deterministically align, sort, and coalesce overlapping or adjacent byte spans.
fn coalesce_dirty_spans(spans: &mut Vec<DirtyByteSpan>, buffer_len: usize) {
    spans.retain_mut(|span| {
        let Some(aligned) = align_dirty_span(*span, buffer_len) else {
            return false;
        };
        *span = aligned;
        true
    });
    spans.sort_unstable_by_key(|span| span.start);
    merge_upload_ranges(spans, 0);
}

/// Sorted ranges refer to the same complete CPU snapshot. Re-uploading a
/// short unchanged gap avoids a staging allocation and GPU copy per island.
fn merge_upload_ranges(spans: &mut Vec<DirtyByteSpan>, gap: usize) {
    spans.dedup_by(|next, current| {
        if next.start > current.end.saturating_add(gap) {
            return false;
        }
        current.end = current.end.max(next.end);
        true
    });
}

/// Compute coalesced, 4-byte-aligned changed byte spans between two vertex snapshots.
fn diff_vertex_dirty_spans(previous: &[TerrainVertex], next: &[TerrainVertex]) -> Vec<DirtyByteSpan> {
    let stride = std::mem::size_of::<TerrainVertex>();
    let total_bytes = next.len() * stride;
    let common = previous.len().min(next.len());
    let mut spans = Vec::new();
    let mut run_start: Option<usize> = None;

    for i in 0..common {
        let changed = bytemuck::bytes_of(&previous[i]) != bytemuck::bytes_of(&next[i]);
        match (run_start, changed) {
            (None, true) => run_start = Some(i),
            (Some(start), false) => {
                spans.push(DirtyByteSpan {
                    start: start * stride,
                    end: i * stride,
                });
                run_start = None;
            }
            _ => {}
        }
    }
    if let Some(start) = run_start {
        spans.push(DirtyByteSpan {
            start: start * stride,
            end: common * stride,
        });
    }
    if next.len() > previous.len() {
        spans.push(DirtyByteSpan {
            start: previous.len() * stride,
            end: total_bytes,
        });
    }
    coalesce_dirty_spans(&mut spans, total_bytes);
    spans
}

#[inline]
const fn needs_buffer_resize(current_capacity: u64, needed_bytes: u64) -> bool {
    current_capacity < needed_bytes
}

/// Compute a 4-byte-aligned persistent buffer capacity with power-of-two growth headroom.
fn chunk_buffer_capacity(needed_bytes: u64, max_buffer_size: u64) -> u64 {
    let aligned = align_up_u64(
        needed_bytes.max(wgpu::COPY_BUFFER_ALIGNMENT),
        wgpu::COPY_BUFFER_ALIGNMENT,
    );
    let grown = aligned.checked_next_power_of_two().unwrap_or(aligned);
    if aligned <= max_buffer_size {
        let limit = align_down_u64(max_buffer_size, wgpu::COPY_BUFFER_ALIGNMENT).max(aligned);
        grown.min(limit)
    } else {
        aligned
    }
}

fn flush_dirty_byte_spans(
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    data: &[u8],
    spans: &[DirtyByteSpan],
) -> usize {
    let mut bytes_written = 0usize;
    for span in spans {
        if span.start < span.end && span.end <= data.len() {
            queue.write_buffer(buffer, span.start as u64, &data[span.start..span.end]);
            bytes_written += span.end - span.start;
        }
    }
    bytes_written
}

/// Run the exact same per-run dynamic lighting logic as `LightRun::update`,
/// returning coalesced dirty byte spans instead of one chunk-wide range.
fn update_light_runs_dirty_spans(
    runs: &mut [LightRun],
    vertices: &mut [TerrainVertex],
    bases: &[[f32; 4]],
    lights: &[DisplayDynamicLight],
) -> Vec<DirtyByteSpan> {
    let stride = std::mem::size_of::<TerrainVertex>();
    let total_bytes = vertices.len() * stride;
    let mut spans = Vec::new();
    let mut local = Vec::new();
    let mut run_start: Option<usize> = None;

    for (index, (run, block)) in runs
        .iter_mut()
        .zip(vertices.chunks_mut(LightRun::LEN))
        .enumerate()
    {
        let mode = ChunkLightMode::for_scene(run.bounds.as_ref(), lights);
        if mode == run.mode && mode != ChunkLightMode::PossiblyLit {
            if let Some(start) = run_start.take() {
                spans.push(DirtyByteSpan {
                    start: start * stride,
                    end: (index * LightRun::LEN) * stride,
                });
            }
            continue;
        }
        run.mode = mode;
        let relevant = if mode == ChunkLightMode::PossiblyLit
            && lights.len() > 1
            && let Some(bounds) = &run.bounds
        {
            local.clear();
            local.extend(lights.iter().filter(|l| bounds.can_be_lit_by(l)).cloned());
            &local[..]
        } else {
            lights
        };
        for (offset, vertex) in block.iter_mut().enumerate() {
            let i = index * LightRun::LEN + offset;
            let color = mode.bake(vertex, bases[i], relevant);
            let changed = vertex.color.map(f32::to_bits) != color.map(f32::to_bits);
            if changed {
                vertex.color = color;
            }
            match (run_start, changed) {
                (None, true) => run_start = Some(i),
                (Some(start), false) => {
                    spans.push(DirtyByteSpan {
                        start: start * stride,
                        end: i * stride,
                    });
                    run_start = None;
                }
                _ => {}
            }
        }
    }
    if let Some(start) = run_start {
        spans.push(DirtyByteSpan {
            start: start * stride,
            end: total_bytes,
        });
    }
    coalesce_dirty_spans(&mut spans, total_bytes);
    spans
}

fn rebake_chunk_lights_localized(
    mesh: &mut GpuChunkMesh,
    queue: &wgpu::Queue,
    lights: &[DisplayDynamicLight],
    lights_active: bool,
    dynamic_light_revision: u64,
) -> usize {
    let mode = ChunkLightMode::for_scene(mesh.light_bounds.as_ref(), lights);
    let mut bytes_written = 0usize;
    if mode != mesh.light_mode || mode == ChunkLightMode::PossiblyLit {
        let mut spans = update_light_runs_dirty_spans(
            &mut mesh.light_runs,
            &mut mesh.vertices,
            &mesh.static_colors,
            lights,
        );
        if !spans.is_empty() && mesh.vertex_buffer.usage().contains(wgpu::BufferUsages::COPY_DST) {
            // A moving light often touches alternating triangle corners.
            // Keep widely separated patches independent of one another.
            merge_upload_ranges(&mut spans, 2048);
            bytes_written = flush_dirty_byte_spans(
                queue,
                &mesh.vertex_buffer,
                cast_slice(&mesh.vertices),
                &spans,
            );
        }
    }
    mesh.light_mode = mode;
    mesh.uploaded_with_dynamic_lights = lights_active;
    mesh.dynamic_light_revision = dynamic_light_revision;
    bytes_written
}

fn upload_chunk_vertex_buffer_localized(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    existing: Option<(Buffer, &[TerrainVertex])>,
    label: &str,
    next_vertices: &[TerrainVertex],
) -> (Buffer, usize) {
    let next_bytes = cast_slice(next_vertices);
    let needed_bytes = next_bytes.len() as u64;
    if let Some((buffer, previous)) = existing
        && !needs_buffer_resize(buffer.size(), needed_bytes)
        && buffer.usage().contains(wgpu::BufferUsages::COPY_DST)
    {
        let spans = diff_vertex_dirty_spans(previous, next_vertices);
        let written = flush_dirty_byte_spans(queue, &buffer, next_bytes, &spans);
        return (buffer, written);
    }
    let capacity = chunk_buffer_capacity(needed_bytes, device.limits().max_buffer_size);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: capacity,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !next_bytes.is_empty() {
        queue.write_buffer(&buffer, 0, next_bytes);
    }
    (buffer, next_bytes.len())
}

/// One contiguous transfer for a changed region. The previous slices are
/// already retained for CPU terrain edits or shadow tessellation. Compare
/// cache-sized blocks so static tails cost no staging allocation or GPU copy.
fn changed_geometry(previous: &[u8], next: &[u8]) -> std::ops::Range<usize> {
    const BLOCK: usize = 1024;
    let common = previous.len().min(next.len());
    let mut start = 0;
    while start < common {
        let end = (start + BLOCK).min(common);
        if previous[start..end] != next[start..end] { break; }
        start = end;
    }
    let mut end = next.len();
    if end <= previous.len() {
        while end > start + BLOCK && previous[end - BLOCK..end] == next[end - BLOCK..end] {
            end -= BLOCK;
        }
    }
    start..end
}

fn upload_geometry(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut Option<Buffer>,
    usage: wgpu::BufferUsages,
    previous: &[u8],
    next: &[u8],
    limit: u64,
) -> usize {
    let size = next.len() as u64;
    let range = if buffer.as_ref().is_none_or(|b| b.size() < size) {
        *buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Terrain and shadow geometry"),
            size: chunk_buffer_capacity(size, limit),
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
        0..next.len()
    } else {
        changed_geometry(previous, next)
    };
    if let Some(buffer) = buffer.as_ref().filter(|_| !range.is_empty()) {
        queue.write_buffer(buffer, range.start as u64, &next[range.clone()]);
    }
    range.len()
}

struct IndexedGround {
    vertices: Vec<TerrainVertex>,
    indices: Vec<u32>,
    static_colors: Vec<[f32; 4]>,
}

impl TerrainVisualImpl {
    /// The terrain shader samples the quilt in world space. Neighbouring
    /// cells share all corner attributes, but choose their own diagonal.
    fn indexed_ground(&self, chunk: &crate::terrain::chunk::TerrainChunk) -> IndexedGround {
        let ground = self.sources.height_map.as_ref().map(|map| TerrainReceiverHeight {
            map,
            classes: &self.sources.source_tile_classes,
            surfaces: &self.sources.source_surfaces,
        });
        let mut vertices = Vec::with_capacity(chunk.vertices.len());
        let mut static_colors = Vec::with_capacity(chunk.vertices.len());
        let mut indices = Vec::with_capacity(chunk.indices.len());
        let mut add_vertex = |i: usize| {
            let mut v = chunk.vertices[i];
            if let Some(ground) = &ground {
                (v.meadow_edge, v.surface_cover) =
                    surface_corner(ground.map, ground.surfaces, &self.sources.source_tiles, v.position);
            }
            // A live remesh may already carry pulse lighting. Restore static
            // diffuse before baking the current scene lights exactly once.
            v.color = chunk.base_colors.get(i).copied().unwrap_or(v.color);
            let index = vertices.len() as u32;
            vertices.push(v);
            static_colors.push(v.color);
            index
        };

        let cells = chunk.indices.chunks_exact(6);
        if cells.remainder().is_empty() && cells.clone().all(|q| q[3] == q[0] && q[4] == q[2]) {
            // Keep only referenced vertices, in first-use order. Missing cells
            // must not enlarge the bounds used for lighting and grass culling.
            let mut remap = vec![u32::MAX; chunk.vertices.len()];
            for q in cells {
                let corners = [q[0], q[1], q[2], q[5]].map(|i| i as usize);
                if corners.iter().any(|&i| i >= chunk.vertices.len()) {
                    continue;
                }
                let [a, b, c, d] = corners.map(|i| {
                    if remap[i] == u32::MAX {
                        remap[i] = add_vertex(i);
                    }
                    remap[i]
                });
                let flip = ground.as_ref().is_some_and(|ground| {
                    let [x, z] = corners.iter().fold([0.0f32; 2], |[x, z], &i| {
                        let p = chunk.vertices[i].position;
                        [x + p[0] * 0.25, z + p[2] * 0.25]
                    });
                    let (x, y) = height_map_cell_at_world(ground.map, x, z);
                    ground.flip_state(x, y)
                });
                let triangles = if flip {
                    [a, b, d, b, c, d]
                } else {
                    [a, b, c, a, c, d]
                };
                indices.extend_from_slice(&triangles);
            }
        } else {
            // Non-grid inputs retain their original vertex order and the
            // legacy diagonal lookup for any complete cells in the stream.
            for i in 0..chunk.vertices.len() {
                add_vertex(i);
            }
            indices.extend_from_slice(&chunk.indices);
            if let Some(ground) = &ground {
                for (q, v) in indices
                    .chunks_exact_mut(6)
                    .zip(chunk.vertices.iter().step_by(4))
                {
                    let (x, y) = height_map_cell_at_world(ground.map, v.position[0], v.position[2]);
                    if q[3] == q[0] && q[4] == q[2] && ground.flip_state(x, y) {
                        let a = q[0];
                        q.copy_from_slice(&[a, a + 1, a + 3, a + 1, a + 2, a + 3]);
                    }
                }
            }
        }
        IndexedGround {
            vertices,
            indices,
            static_colors,
        }
    }

    pub fn impact_surface_at(&self, x: f32, y: f32) -> crate::terrain::scorch_mesh::ImpactSurface {
        if let Some(surface) = self.roads.road_impact_surfaces.at(x, y) {
            return surface;
        }
        let Some(map) = &self.sources.height_map else { return Default::default() };
        surface_at(map, &self.sources.source_surfaces, x, y)
    }

    /// Initialize WGPU resources
    pub fn init_gpu_resources(
        &mut self,
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
    ) -> TerrainResult<()> {
        let device_changed = self
            .gpu.device
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(current, &device));
        if device_changed {
            self.vegetation.tree_buffer.force_vertex_rebuild();
            self.water.water_plane_inputs = None;
            self.snow.mesh = SnowMesh::default();
        }
        if device_changed && self.gpu.device.is_some() {
            self.gpu.terrain_sampler = None;
            self.gpu.terrain_sampler_mode = None;
            self.ground.ground_resources = None;
            self.water_gpu.water_sampler = None;
            self.water_gpu.water_texture = None;
            self.water_gpu.water_texture_bind_group = None;
            self.water_gpu.water_texture_search_exhausted = false;
            self.water_gpu.water_named_bind_groups.clear();
            self.water_gpu.river_gpu = RiverGpuState::default();
            self.vegetation.tree_meshes.clear();
            self.vegetation.tree_atlas_sampler = None;
            self.vegetation.tree_atlas_texture = None;
            self.vegetation.tree_atlas_bind_group = None;
            self.vegetation.tree_sway_uniform_buffer = None;
            self.vegetation.tree_sway_bind_group = None;
            self.overlays.ground_memory_gpu = GroundMemoryGpuState::default();
        }
        self.gpu.device = Some(Arc::clone(&device));
        self.gpu.queue = Some(Arc::clone(&queue));
        self.water.shoreline_meshes.clear();
        self.water.polygon_water_meshes.clear();
        self.overlays.overlay.polygon_water_mesh_stamp = None;
        self.overlays.overlay.polygon_water_depths.clear();
        self.overlays.overlay.polygon_water_indices.clear();
        self.overlays.overlay.overlays_dirty = true;
        self.ground.quilt_stale = true;
        self.chunk_meshes.clear();
        self.water_fx.water_track_meshes.clear();
        self.water_fx.water_track_index_buffer = None;
        // Skybox face textures (incl. the synthetic horizon gradient) and
        // their bind group belong to the previous device after a re-init;
        // drop them so the next refresh rebuilds against this device instead
        // of binding stale textures (wgpu cross-device bind is invalid).
        self.skybox.skybox_textures = [None, None, None, None, None];
        self.skybox.skybox_face_bind_groups = [None, None, None, None, None];
        self.roads.road_named_bind_groups.clear();
        self.overlays.overlay_gpu_meshes_dirty = true;
        self.overlays.projected_shadow_gpu = None;
        self.vegetation.tree_decal_texture_requested = false;
        self.tracks.tank_track_draws = TankTrackDraws::default();
        self.roads.road_texture = None;
        self.roads.road_sampler = None;
        self.roads.road_texture_bind_group = None;
        self.roads.road_texture_search_exhausted = false;
        self.skybox.skybox_background_bind_group = None;
        self.skybox.skybox_background_view = None;
        self.skybox.last_skybox_face_bind = None;

        // Create terrain render pipeline
        self.create_terrain_pipeline(device.as_ref())?;

        // Create skybox background pipeline before terrain/water draws.
        self.create_skybox_background_pipeline(device.as_ref())?;

        // Create water render pipeline
        self.create_water_pipeline(device.as_ref())?;
        self.create_shroud_overlay_pipelines(device.as_ref())?;
        self.create_river_pipeline(device.as_ref())?;
        self.sync_water_plane(device.as_ref())?;
        self.ensure_water_materials(device.as_ref());
        self.sync_shroud_dest_texture();

        // Create road render pipeline
        self.create_road_pipeline(device.as_ref())?;
        self.ensure_road_texture_bind_group(device.as_ref());
        self.ensure_snow_texture_bind_group(device.as_ref());
        self.create_tree_pipeline(device.as_ref())?;
        self.bind_tree_atlas_group();

        // Create uniform buffer
        self.gpu.terrain_uniforms_uploaded = None;
        self.gpu.uniform_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Terrain Uniform Buffer"),
            size: std::mem::size_of::<TerrainUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));

        if let (Some(layout), Some(buffer)) =
            (&self.gpu.terrain_camera_bind_group_layout, &self.gpu.uniform_buffer)
        {
            self.gpu.terrain_camera_bind_group =
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Terrain Camera Bind Group"),
                    layout: layout.as_ref(),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    }],
                }));
        }

        Ok(())
    }

    fn chunk_ids_for_gpu_draw(&self) -> Vec<ChunkId> {
        let draw_bounds = self.draw_area_bounds_world();
        let scale = self.map_scale().max(f32::EPSILON);
        let half_x = (self.viewport.draw_width.max(1) as f32) * scale * 0.5;
        let half_z = (self.viewport.draw_height.max(1) as f32) * scale * 0.5;
        let (look_x, look_z) = crate::display::view::with_tactical_view_ref(|view| {
            let look = view.position();
            // Terrain GPU is Y-up (x,z). Tactical View may still store C++ XY ground.
            if look.z.abs() > look.y.abs() {
                (look.x, look.z)
            } else {
                (look.x, look.y)
            }
        });
        let camera_bounds = (look_x - half_x, look_z - half_z, look_x + half_x, look_z + half_z);
        // HeightMap.cpp::updateCenter uses calcVis for cinematic views. A
        // horizon-facing camera can see ground well beyond the normal draw
        // window. Keep every chunk admitted by the current view, using the
        // two windows only as extra coverage during camera transitions.
        let mut ids: Vec<_> = self
            .sources.chunk_manager
            .iter_chunks()
            .filter(|chunk| {
                chunk.visible
                    || Self::chunk_intersects_xz(chunk, draw_bounds)
                    || Self::chunk_intersects_xz(chunk, camera_bounds)
            })
            .map(|chunk| chunk.id)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn update_chunk_meshes(&mut self) -> TerrainResult<()> {
        let started = crate::ClientInstant::now();
        let device = match &self.gpu.device {
            Some(device) => Arc::clone(device),
            None => return Ok(()),
        };

        let queue = match &self.gpu.queue {
            Some(queue) => Arc::clone(queue),
            None => return Ok(()),
        };

        let visible_chunk_ids = self.chunk_ids_for_gpu_draw();
        let quilt_started = self.metrics.terrain_metrics_enabled.then(crate::ClientInstant::now);
        let reused = self.refresh_quilt(&device, &queue);
        let quilt_elapsed = quilt_started.map(|t| t.elapsed()).unwrap_or_default();
        let scene_lights = Arc::clone(&self.lighting.dynamic_lights);
        let dynamic_light_revision = self.lighting.dynamic_light_revision;
        let lights_active = scene_lights.iter().any(|light| light.enabled);
        // As in C++ HeightMap::doTheDynamicLight, changed lighting is
        // applied to the static colors. Repeated presentations can share
        // the uploaded bytes of the same lighting observation.
        let needs_light_rebake = lights_active || self.lighting.had_dynamic_lights;

        let mut mesh_uploads = 0usize;
        let mut vertices_uploaded = 0usize;
        let mut indices_uploaded = 0usize;
        let mut mesh_upload_elapsed = std::time::Duration::ZERO;
        for &chunk_id in &visible_chunk_ids {
            let Some(chunk) = self.sources.chunk_manager.get_chunk(chunk_id) else {
                continue;
            };
            let chunk_revision = chunk.geometry_revision;

            // A revision can remove the last triangle. Do not draw the
            // previous mesh or its meadow over a newly opened gap.
            if chunk.vertices.is_empty() || chunk.indices.is_empty() {
                self.chunk_meshes.remove(&chunk_id);
                continue;
            }
            let needs_mesh_upload = match self.chunk_meshes.get_mut(&chunk_id) {
                Some(mesh) if mesh.revision == chunk_revision => {
                    // Only the lighting changed: refill the existing vertex
                    // buffer like C++ doTheDynamicLight refills its VB.
                    if mesh.dynamic_light_revision != dynamic_light_revision
                        && (needs_light_rebake
                            || (mesh.uploaded_with_dynamic_lights && !lights_active))
                    {
                        rebake_chunk_lights_localized(
                            mesh,
                            queue.as_ref(),
                            &scene_lights,
                            lights_active,
                            dynamic_light_revision,
                        );
                    }
                    false
                }
                _ => true,
            };

            if needs_mesh_upload {
                let upload_started = crate::ClientInstant::now();

                let IndexedGround {
                    vertices: mut gpu_vertices,
                    indices: mut chunk_indices,
                    static_colors,
                } = self.indexed_ground(chunk);
                let light_bounds = ChunkLightBounds::new(&gpu_vertices);
                let light_mode = ChunkLightMode::for_scene(light_bounds.as_ref(), &scene_lights);
                let mut light_runs = LightRun::build(&gpu_vertices);
                LightRun::update(&mut light_runs, &mut gpu_vertices, &static_colors, &scene_lights);

                // Keep patch seeds in map order. Only the opaque ground index
                // buffer is partitioned, once on mesh creation or revision.
                let meadow = meadow_buffer(&device, &gpu_vertices, &chunk_indices, &static_colors, &self.roads.impact_road_segments);
                // Level cells first: they never need the side projections.
                let level = partition_top_cells(&gpu_vertices, &mut chunk_indices);
                let batches = [(true, 0..level), (false, level..chunk_indices.len() as u32)]
                    .into_iter().filter(|(_, indices)| !indices.is_empty())
                    .map(|(single_top, indices)| GpuTerrainBatch { indices, single_top }).collect();
                let (prev_vb, mut prev_ib, prev_vertices, prev_indices) = match self.chunk_meshes.remove(&chunk_id) {
                    Some(existing) => (
                        Some(existing.vertex_buffer),
                        Some(existing.index_buffer),
                        existing.vertices,
                        existing.indices,
                    ),
                    None => (None, None, Vec::new(), Vec::new()),
                };
                let (vertex_buffer, vertex_bytes_written) = upload_chunk_vertex_buffer_localized(
                    device.as_ref(),
                    queue.as_ref(),
                    prev_vb.map(|vb| (vb, prev_vertices.as_slice())),
                    &format!("Terrain Chunk {} Vertex Buffer", chunk_id),
                    &gpu_vertices,
                );
                let index_bytes_written = upload_geometry(
                    &device, &queue, &mut prev_ib, wgpu::BufferUsages::INDEX,
                    cast_slice(&prev_indices), cast_slice(&chunk_indices), device.limits().max_buffer_size,
                );
                let index_buffer = prev_ib.expect("uploaded terrain indices");
                vertices_uploaded += vertex_bytes_written / std::mem::size_of::<TerrainVertex>();

                self.chunk_meshes.insert(
                    chunk_id,
                    GpuChunkMesh {
                        meadow,
                        vertex_buffer,
                        index_buffer,
                        index_count: chunk_indices.len() as u32,
                        indices: chunk_indices,
                        batches,
                        revision: chunk_revision,
                        uploaded_with_dynamic_lights: lights_active,
                        dynamic_light_revision,
                        light_bounds,
                        light_runs,
                        light_mode,
                        vertices: gpu_vertices,
                        static_colors,
                    },
                );
                mesh_upload_elapsed += upload_started.elapsed();
                mesh_uploads += 1;
                indices_uploaded += index_bytes_written / std::mem::size_of::<u32>();
            }
        }

        self.chunk_meshes
            .retain(|id, _| self.sources.chunk_manager.has_chunk(*id));

        self.lighting.had_dynamic_lights = lights_active;

        self.metrics.stats.rendered_chunks = visible_chunk_ids.len();
        self.metrics.stats.triangles_rendered = visible_chunk_ids
            .iter()
            .filter_map(|chunk_id| self.sources.chunk_manager.get_chunk(*chunk_id))
            .map(|chunk| chunk.stats.triangle_count as usize)
            .sum();

        let elapsed = started.elapsed();
        if self.metrics.terrain_metrics_enabled {
            self.metrics.terrain_metrics_frame = self.metrics.terrain_metrics_frame.wrapping_add(1);
            if self.metrics.terrain_metrics_frame % 60 == 1 {
                let mut lod_chunks = [0usize; 5];
                let mut visible_vertices = 0usize;
                let mut visible_indices = 0usize;
                let mut draw_calls = 0usize;
                let mut shrouded_chunk_centers = 0usize;
                for &chunk_id in &visible_chunk_ids {
                    let Some(chunk) = self.sources.chunk_manager.get_chunk(chunk_id) else {
                        continue;
                    };
                    lod_chunks[usize::from(chunk.lod_level).min(4)] += 1;
                    if self.chunk_meshes.contains_key(&chunk_id) {
                        visible_vertices += chunk.vertices.len();
                        visible_indices += chunk.indices.len();
                        draw_calls += 1;
                        let center_x = (chunk.bounds.min.x + chunk.bounds.max.x) * 0.5;
                        let center_z = (chunk.bounds.min.z + chunk.bounds.max.z) * 0.5;
                        shrouded_chunk_centers +=
                            usize::from(self.shroud_alpha_at_world(center_x, center_z) < 0.01);
                    }
                }
                let shroud_zero_cells = self
                    .overlays.overlay
                    .shroud_cells
                    .iter()
                    .filter(|&&alpha| alpha == 0)
                    .count();
                let mut shroud_seen_bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                if self.overlays.overlay.shroud_width > 0 {
                    for (index, &alpha) in self.overlays.overlay.shroud_cells.iter().enumerate() {
                        if alpha == 0 {
                            continue;
                        }
                        let x = index as i32 % self.overlays.overlay.shroud_width;
                        let y = index as i32 / self.overlays.overlay.shroud_width;
                        shroud_seen_bounds[0] = shroud_seen_bounds[0].min(x);
                        shroud_seen_bounds[1] = shroud_seen_bounds[1].min(y);
                        shroud_seen_bounds[2] = shroud_seen_bounds[2].max(x);
                        shroud_seen_bounds[3] = shroud_seen_bounds[3].max(y);
                    }
                }
                let shroud_center_x = (self.viewport.draw_origin_x + self.viewport.draw_width / 2
                    - self.sources.height_map.as_ref().map_or(0, |hm| hm.border_size))
                    as f32
                    * self.map_scale();
                let shroud_center_z = (self.viewport.draw_origin_y + self.viewport.draw_height / 2
                    - self.sources.height_map.as_ref().map_or(0, |hm| hm.border_size))
                    as f32
                    * self.map_scale();
                info!(
                    "terrain_metrics frame={} origin=({}, {}) draw_samples={}x{} lod_chunks={:?} draw_calls={} visible_vertices={} visible_triangles={} uploaded_vertices={} uploaded_indices={} mesh_uploads={} shroud_grid={}x{} shroud_zero_cells={} shroud_seen_bounds={:?} shrouded_chunk_centers={} shroud_center_alpha={:.3} update_ms={:.3} upload_ms={:.3} quilt_ms={:.3} material_reused={} corners_reused={}",
                    self.metrics.terrain_metrics_frame,
                    self.viewport.draw_origin_x,
                    self.viewport.draw_origin_y,
                    self.viewport.draw_width,
                    self.viewport.draw_height,
                    lod_chunks,
                    draw_calls,
                    visible_vertices,
                    visible_indices / 3,
                    vertices_uploaded,
                    indices_uploaded,
                    mesh_uploads,
                    self.overlays.overlay.shroud_width,
                    self.overlays.overlay.shroud_height,
                    shroud_zero_cells,
                    shroud_seen_bounds,
                    shrouded_chunk_centers,
                    self.shroud_alpha_at_world(shroud_center_x, shroud_center_z),
                    elapsed.as_secs_f64() * 1000.0,
                    mesh_upload_elapsed.as_secs_f64() * 1000.0,
                    quilt_elapsed.as_secs_f64() * 1000.0,
                    reused.materials,
                    reused.corners,
                );
            }
        }
        if elapsed >= std::time::Duration::from_millis(200) {
            warn!(
                "TerrainVisual::update_chunk_meshes breakdown: total={:?} visible={} mesh_uploads={} uploaded_vertices={} uploaded_indices={} mesh_upload={:?} pending_visible={}",
                elapsed,
                visible_chunk_ids.len(),
                mesh_uploads,
                vertices_uploaded,
                indices_uploaded,
                mesh_upload_elapsed,
                self.sources.chunk_manager.pending_visible_chunk_count()
            );
        }

        Ok(())
    }

    fn texture_id_for_class_name(&self, class_name: &str) -> Option<TextureId> {
        if let Some(id) = self.sources.texture_system.registered_textures()
            .filter(|texture| texture.name.eq_ignore_ascii_case(class_name.trim()))
            .map(|texture| texture.id)
            .min()
        {
            return Some(id);
        }
        for rule in &self.sources.texture_rules {
            if let Some(texture) = self.sources.texture_system.get_texture(rule.texture_id) {
                if texture_matches_class_name(texture, class_name) {
                    return Some(rule.texture_id);
                }
            }
        }
        self.sources.texture_system
            .registered_textures()
            .filter(|texture| texture_matches_class_name(texture, class_name))
            .map(|texture| texture.id)
            .min()
    }

    fn refresh_source_class_texture_ids(&mut self) {
        let revision = self.sources.texture_system.lookup_revision();
        if self
            .sources.source_class_texture_revision
            .as_ref()
            .is_some_and(|cached| Arc::ptr_eq(cached, revision))
        {
            return;
        }
        let ids = self
            .sources.source_tile_classes
            .iter()
            .map(|class| self.texture_id_for_class_name(&class.name))
            .collect::<Vec<_>>();
        if ids != self.sources.source_class_texture_ids {
            self.sources.source_class_texture_ids = ids;
            self.chunk_meshes.clear();
        }
        // Replacing decoded pixels or the fallback can leave every ID intact.
        self.ground.quilt_stale = true;
        self.sources.source_class_texture_revision = Some(Arc::clone(revision));
    }

    fn update_road_meshes(&mut self) -> TerrainResult<()> {
        let light_changed = self.roads.road_light_revision != self.lighting.dynamic_light_revision;
        // Keep the existing asset retry occasions for fallback or late art.
        let retry_road_texture = self.roads.road_texture_bind_group.is_none()
            || self.overlays.overlay_gpu_meshes_dirty
            || light_changed;
        if retry_road_texture {
            if let Some(device) = self.gpu.device.clone() {
                self.ensure_road_texture_bind_group(device.as_ref());
            }
        }
        if !self.overlays.overlay_gpu_meshes_dirty && !light_changed {
            return Ok(());
        }

        let Some(device) = self.gpu.device.as_ref().cloned() else {
            self.roads.road_meshes.clear();
            self.bridges.bridge_meshes.clear();
            self.scorch.meshes.clear();
            self.overlays.overlay_gpu_meshes_dirty = true;
            return Ok(());
        };

        if !self.overlays.overlay_gpu_meshes_dirty {
            let queue = self.gpu.queue.clone();
            for mesh in &mut self.roads.road_meshes {
                if mesh.lighting.relight(&self.lighting.dynamic_lights) {
                    // Earlier encoded passes can still reference the previous
                    // vertex buffer, so relights alternate between two
                    // persistent slots and refill in place: after the first
                    // relight this allocates nothing, however often combat
                    // lighting changes. Both passes continue to share the indices.
                    mesh.relight_slot = (mesh.relight_slot + 1) % 2;
                    let bytes: &[u8] = cast_slice(&mesh.lighting.vertices);
                    let slot = &mut mesh.relight_slots[mesh.relight_slot];
                    if slot.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
                        *slot = Some(device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("Road Mesh Relight"),
                            size: bytes.len() as u64,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        }));
                    }
                    let buffer = slot.as_ref().expect("relight slot");
                    if let Some(queue) = &queue {
                        queue.write_buffer(buffer, 0, bytes);
                    }
                    mesh.draw.vertex_buffer = buffer.clone();
                }
            }
            self.retry_pending_road_textures(&device);
            self.roads.road_light_revision = self.lighting.dynamic_light_revision;
            return Ok(());
        }

        self.roads.road_system.validate_generated_geometry()?;
        let mut road_batches = RoadMeshBatches::new(&device, &self.lighting.dynamic_lights);
        let mut bridge_meshes = Vec::new();
        let authored_roads = &self.roads.road_presentation;
        let height_map = self.sources.height_map.as_ref();
        let height_at = |x: f32, y: f32| {
            height_map
                .map(|height_map| height_map.get_max_cell_height(x, y))
                .unwrap_or(0.0)
        };
        // C++ updateSegLighting shades with all lights admitted by this world.
        let lighting = self.sources.chunk_manager.static_lighting();
        let global_lights = &lighting.lights;
        let ambient_color = lighting.ambient;

        self.roads.road_system
            .for_each_visible_overlay_source(|road, segment| {
                // Bridge UVs, per-face normals and heights come from the W3D
                // bind pose. Road draping would collapse the deck into the river.
                if let Some(texture) = self.bridges.bridge_decks.texture(segment.id) {
                    let Some(geometry) = segment.geometry.as_ref() else { return };
                    let vertices: Vec<_> = geometry.vertices.iter().map(|vertex| {
                        let [r, g, b, _] = Self::terrain_static_diffuse_from_normal(
                            Vec3::from_array(vertex.normal), global_lights, ambient_color,
                        );
                        OverlayGpuVertex {
                            position: vertex.position,
                            color: [r, g, b],
                            tex_coords: vertex.tex_coords,
                            road_width: 1.0,
                            diffuse: 0xffff_ffff,
                        }
                    }).collect();
                    if let Some(mut mesh) = Self::upload_overlay_mesh(
                        &device, "Authored bridge", &vertices, &geometry.indices,
                    ) {
                        mesh.set_texture_name(texture.to_owned());
                        bridge_meshes.push(mesh);
                    }
                    return;
                }
                let texture_name = authored_road_texture_name(
                    road.name.as_str(),
                    segment.properties.texture_override.as_deref(),
                    authored_roads,
                );
                if matches!(road.road_type, RoadType::StoneBridge { .. }) {
                    let width = segment.width.max(0.1);
                    let scale = (width / 10.0).max(0.01);
                    let (left, section, right) = default_sectional_bridge_model(scale);
                    let from = [
                        segment.start.x,
                        segment.start.z,
                        segment.start.y + BRIDGE_FLOAT_AMT,
                    ];
                    let to = [
                        segment.end.x,
                        segment.end.z,
                        segment.end.y + BRIDGE_FLOAT_AMT,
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
                    if baked.vertices.is_empty() || baked.indices.is_empty() {
                        return;
                    }
                    let gpu_vertices = fill_bridge_gpu_upload_vertices(&baked.vertices);
                    let gpu_indices: Vec<u32> =
                        baked.indices.iter().map(|index| *index as u32).collect();
                    if let Some(mut mesh) = Self::upload_overlay_mesh(
                        &device,
                        "Bridge Mesh",
                        &gpu_vertices,
                        &gpu_indices,
                    ) {
                        mesh.set_texture_name(texture_name.to_owned());
                        bridge_meshes.push(mesh);
                    }
                    return;
                }

                let diffuse_mode = if texture_name.is_empty()
                    || matches!(road.road_type, RoadType::WoodenBridge { .. })
                {
                    RoadDiffuseMode::Compatibility
                } else {
                    RoadDiffuseMode::AuthoredRoad
                };
                let mut upload = |mut vertices: Vec<RoadVertex>, mut indices: Vec<u32>| {
                    if let Some(map) = height_map
                        && !matches!(road.road_type, RoadType::WoodenBridge { .. })
                    {
                        let ground = TerrainReceiverHeight { map, classes: &self.sources.source_tile_classes, surfaces: &self.sources.source_surfaces };
                        road_surface::conform(&ground, &mut vertices, &mut indices);
                    }
                    Self::apply_road_vertex_static_diffuse(
                        &mut vertices,
                        height_map,
                        global_lights,
                        ambient_color,
                        diffuse_mode,
                    );
                    road_batches.append(texture_name, diffuse_mode, &vertices, indices.into_iter());
                };
                let kind = segment
                    .properties
                    .texture_override
                    .as_deref()
                    .unwrap_or("Kind=SEGMENT");
                let use_cpp_float4 = !kind.contains("TEE")
                    && !kind.contains("FOUR_WAY")
                    && !kind.contains("CURVE")
                    && !kind.contains("ALPHA_JOIN")
                    && !kind.contains("SyntheticIntersection");

                if use_cpp_float4 {
                    let width_in_texture = segment
                        .runtime_texture_override_f32("WidthInTexture")
                        .unwrap_or(1.0);
                    if let Some((verts, indices)) = bake_straight_road_section(
                        [segment.start.x, segment.start.z],
                        [segment.end.x, segment.end.z],
                        segment.width,
                        width_in_texture,
                        0.0,
                        85.0 / 512.0,
                        segment.width,
                        segment.properties.w3d_miters,
                        height_at,
                        &[],
                    ) {
                        if !verts.is_empty() && !indices.is_empty() {
                            upload(
                                fill_road_gpu_upload_vertices(&verts),
                                indices.into_iter().map(u32::from).collect(),
                            );
                            return;
                        }
                    }
                }

                let Some(geometry) = segment.geometry.as_ref() else {
                    return;
                };
                if geometry.vertices.is_empty() || geometry.indices.is_empty() {
                    return;
                }
                let projected = height_map
                    .and_then(|_| segment.project_overlay_strip(|pos| height_at(pos.x, pos.z)));
                let (vertices, indices) = projected.as_ref().map_or(
                    (geometry.vertices.as_slice(), geometry.indices.as_slice()),
                    |(vertices, indices)| (vertices.as_slice(), indices.as_slice()),
                );
                let mut gpu_vertices: Vec<RoadVertex> = vertices
                    .iter()
                    .map(|vertex| OverlayGpuVertex {
                        position: vertex.position,
                        color: [vertex.color[0], vertex.color[1], vertex.color[2]],
                        tex_coords: vertex.tex_coords,
                        road_width: 1.0,
                        diffuse: 0xFFFF_FFFF,
                    })
                    .collect();
                if height_map.is_none() {
                    for vertex in &mut gpu_vertices {
                        vertex.position[1] = ROAD_FLOAT_AMOUNT;
                    }
                }

                upload(gpu_vertices, indices.to_vec());
            });

        self.roads.road_meshes = road_batches.finish();
        self.roads.road_light_revision = self.lighting.dynamic_light_revision;
        self.bridges.bridge_meshes = bridge_meshes;
        let mut road_texture_names = Vec::new();
        for mesh in self
            .roads.road_meshes
            .iter()
            .map(|mesh| &mesh.draw)
            .chain(&self.bridges.bridge_meshes) {
            if !mesh.texture_name.is_empty()
                && !road_texture_names
                    .iter()
                    .any(|name: &String| name.eq_ignore_ascii_case(&mesh.texture_name))
            {
                road_texture_names.push(mesh.texture_name.clone());
            }
        }
        self.roads.pending_road_textures = road_texture_names;
        self.retry_pending_road_textures(&device);
        self.update_scorch_meshes(&device);
        // The receiving visual already owns the authored road art.
        self.overlays.overlay_gpu_meshes_dirty = false;
        Ok(())
    }

    fn update_scorch_meshes(&mut self, device: &wgpu::Device) {
        self.ensure_scorch_texture_bind_group(device);
        // BaseHeightMap::updateScorches reuses the baked vertices during road
        // rebuilds. Scorch vertices use static terrain height and diffuse.
        let replaced_art = self.tracks.imprints.first().is_some_and(|imprint| {
            Some(&imprint.source) != self.scorch.texture_bind_group.as_ref()
        });
        if !replaced_art && !self.scorches_need_gpu_rebuild() {
            return;
        }
        let Some(height_map) = self.sources.height_map.as_ref() else {
            self.tracks.imprints.clear();
            self.scorch.meshes.clear();
            return;
        };
        let lighting = self.sources.chunk_manager.static_lighting();
        let diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            lighting.ambient,
            lighting.scorch_diffuse,
        );
        let ground = TerrainScorchHeight {
            ground: TerrainReceiverHeight {
                map: height_map,
                classes: &self.sources.source_tile_classes,
                surfaces: &self.sources.source_surfaces,
            },
            road_surfaces: &self.roads.road_impact_surfaces,
        };
        let baked = self.scorch.scorches.update_scorches(&ground, diffuse);
        if baked.vertices.is_empty() || baked.indices.is_empty() {
            self.tracks.imprints.clear();
            self.scorch.meshes.clear();
            return;
        }
        let gpu_vertices: Vec<RoadVertex> = baked
            .vertices
            .iter()
            .map(|vertex| {
                let mut overlay = OverlayGpuVertex::from_cpp_xyzduv(
                    vertex.x,
                    vertex.y,
                    vertex.z,
                    vertex.diffuse,
                    vertex.u1,
                    vertex.v1,
                );
                // RGB is already unpacked into overlay.color. Reuse the spare
                // packed lane without changing the overlay vertex stride.
                overlay.diffuse = vertex.variation;
                overlay
            })
            .collect();
        let gpu_indices: Vec<u32> = baked.indices.iter().map(|index| *index as u32).collect();
        self.scorch.meshes =
            Self::upload_overlay_mesh(device, "Scorch Mesh", &gpu_vertices, &gpu_indices)
                .into_iter()
                .collect();
        self.refresh_imprints(device, baked.large_marks);
    }

    // Keep at most four 1024-square BGRA surfaces (16 MiB). A blast often
    // covers millions of pixels for the rest of the match. Bake the static
    // soil once, then apply live light at the original draped geometry.
    fn refresh_imprints(
        &mut self,
        device: &wgpu::Device,
        mut marks: Vec<crate::terrain::scorch_mesh::ImpactFootprint>,
    ) {
        let mut old = std::mem::take(&mut self.tracks.imprints);
        if marks.is_empty() { return; }
        let (Some(mesh), Some([bake, _]), Some(layout), Some(camera), Some(source),
             Some(sampler), Some(queue)) = (
            self.scorch.meshes.first(), &self.tracks.imprint_pipelines, &self.roads.road_texture_bind_group_layout,
            &self.gpu.terrain_camera_bind_group, &self.scorch.texture_bind_group,
            &self.scorch.sampler, &self.gpu.queue,
        ) else { return; };

        // Positive radius bits sort in size order. Restore the authored blend
        // order after selecting the costliest stamps. Smaller hits stay batched.
        marks.sort_by_key(|mark| std::cmp::Reverse(mark.key[2]));
        marks.truncate(4);
        marks.sort_by_key(|mark| mark.indices.start);
        let mut commands = None;
        for mark in marks {
            if let Some(i) = old.iter().position(|x| x.mark.key == mark.key && x.source == *source) {
                let mut imprint = old.swap_remove(i);
                imprint.mark = mark;
                self.tracks.imprints.push(imprint);
                continue;
            }
            let extent = (mark.indices.len() as f32 / 6.).sqrt();
            let side = if extent < 14. { 512 } else { 1024 };
            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Persistent impact material"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Bgra8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = target.create_view(&Default::default());
            let encoder = commands.get_or_insert_with(|| device.create_command_encoder(&Default::default()));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("New impact materials"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(bake);
            pass.set_bind_group(0, camera, &[]);
            pass.set_bind_group(1, source, &[]);
            pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(mark.indices.clone(), 0, 0..1);
            drop(pass);
            let material = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Draped impact material"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                ],
            });
            self.tracks.imprints.push(ScorchImprint { mark, source: source.clone(), material });
        }
        if let Some(encoder) = commands { queue.submit([encoder.finish()]); }
    }

    fn upload_overlay_mesh(
        device: &wgpu::Device,
        label: &str,
        vertices: &[RoadVertex],
        indices: &[u32],
    ) -> Option<GpuRoadMesh> {
        if vertices.is_empty() || indices.is_empty() {
            return None;
        }
        Some(GpuRoadMesh {
            vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: cast_slice(vertices),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: cast_slice(indices),
                usage: wgpu::BufferUsages::INDEX,
            }),
            index_count: indices.len() as u32,
            texture_name: String::new(),
            texture_key: Box::default(),
            diffuse_mode: RoadDiffuseMode::Compatibility,
            bib_highlight: false,
        })
    }

    /// C++ RoadSegment::updateSegLighting writes getStaticDiffuse into vertex color.
    fn apply_road_vertex_static_diffuse(
        vertices: &mut [OverlayGpuVertex],
        height_map: Option<&HeightMap>,
        global_lights: &[(Vec3, [f32; 3])],
        ambient_color: [f32; 3],
        diffuse_mode: RoadDiffuseMode,
    ) {
        let minimum_diffuse = match diffuse_mode {
            RoadDiffuseMode::Compatibility => 0.35,
            RoadDiffuseMode::AuthoredRoad => 0.0,
        };
        for vertex in vertices {
            let normal = height_map.map_or(Vec3::Y, |height_map| {
                // W3DRoadBuffer.cpp updateSegLighting rounds each coordinate
                // by adding 0.5 before truncating, then adds the map border.
                let sample = |value: f32| {
                    let index = (value / height_map.scale + 0.5) as i32;
                    index.saturating_add(height_map.border_size).max(0) as u32
                };
                height_map.render_normal_at_sample(
                    sample(vertex.position[0]),
                    sample(vertex.position[2]),
                )
            });
            let lit =
                Self::terrain_static_diffuse_from_normal(normal, global_lights, ambient_color);
            vertex.color = [
                lit[0].max(minimum_diffuse),
                lit[1].max(minimum_diffuse),
                lit[2].max(minimum_diffuse),
            ];
            let r = (vertex.color[0] * 255.0).round() as u32;
            let g = (vertex.color[1] * 255.0).round() as u32;
            let b = (vertex.color[2] * 255.0).round() as u32;
            vertex.diffuse = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            vertex.color = super::w3d_overlay_mesh::unpack_bgra_rgb(vertex.diffuse);
        }
    }

    pub fn record_chunk_draws(&self, pass: &mut RenderPass<'_>) {
        self.record_chunk_draws_impl(pass, true, true, self.visible_ground());
    }

    pub fn record_native_terrain_ground(&self, pass: &mut RenderPass<'_>, inline_bibs: bool, ground: PreparedGround) {
        self.record_chunk_draws_impl(pass, inline_bibs, false, ground);
    }

    fn record_chunk_draws_impl(
        &self,
        pass: &mut RenderPass<'_>,
        inline_bibs: bool,
        inline_trees: bool,
        ground: PreparedGround,
    ) {
        if !self.enabled {
            return;
        }

        self.record_skybox_background_draw(pass);

        if let Some(pipelines) = &self.gpu.terrain_pipeline {
            if let Some(camera_bg) = &self.gpu.terrain_camera_bind_group {
                pass.set_bind_group(0, camera_bg, &[]);
            }
            if let Some(memory) = self.ground_memory_binding() {
                pass.set_bind_group(2, memory, &[]);
            }

            let draw_ids = &ground.visible;
            let Some(quilt) = self.ground.quilt.as_ref().and_then(|q| q.bind_group.as_ref()) else { return };
            pass.set_bind_group(1, quilt, &[]);
            let mut current = None;
            for chunk_id in draw_ids {
                let mesh = &self.chunk_meshes[chunk_id];
                let activity = self.ground_activity(mesh.light_bounds.as_ref());
                let general = pipelines.for_activity(activity);
                let single = self.gpu.single_top_pipelines.as_ref()
                    .map_or(general, |set| set.for_activity(activity));
                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                for batch in &mesh.batches {
                    let next = if batch.single_top { single } else { general };
                    if Some(next) != current {
                        pass.set_pipeline(next);
                        current = Some(next);
                    }
                    pass.draw_indexed(batch.indices.clone(), 0, 0..1);
                }
            }
        }
        // HeightMap.cpp draws feathered shorelines before the 3-way overlay.
        self.record_shoreline_draws(pass);
        self.record_road_draws(pass);
        self.record_overlay_draws(pass, inline_bibs);
        self.record_tank_track_draws(pass);
        // C++ HeightMap.cpp:2138-2144 replays terrain after roads and tracks
        // with W3DShroud's projected destination texture.
        self.record_shroud_ground_pass(pass, &ground.visible);
        if ground.grown { self.record_meadow(pass); }
        if inline_trees {
            self.record_tree_draws(pass);
        }
    }

    /// C++ static sort level 2: the whole water scene renders after opaque
    /// objects and shadows (W3DScene.cpp:833 Render_And_Clear_Static_Sort_Lists).
    /// GlobalData sea plane (drawSea) + water tracks + polygon rivers/trapezoids
    /// (renderWater) + water grid mesh (renderWaterMesh), and the separate
    /// shroud passes for water that uses them.
    pub fn record_water_scene_draws(&self, pass: &mut RenderPass<'_>) {
        self.record_water_plane(pass);
        self.record_extra_water_draws(pass);
        self.record_shroud_water_pass(pass);
        self.record_water_tracks(pass, true);
    }

    fn record_skybox_background_draw<'pass>(&self, pass: &mut RenderPass<'pass>) {
        // C++ WaterRenderObjClass::draw (W3DWater.cpp:1702-1708) renders the
        // skybox only while TheGlobalData->m_drawSkyBox stands (GameData.ini
        // `DrawSkyBox`; script DRAW_SKYBOX_BEGIN/END -> doSkyBoxSet,
        // W3DWater.cpp:150-154).
        if !self.skybox.skybox_enabled {
            return;
        }
        let (Some(pipeline), Some(bind_group)) = (
            self.skybox.skybox_background_pipeline.as_ref(),
            self.skybox.skybox_background_bind_group.as_ref(),
        ) else {
            return;
        };

        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group.as_ref(), &[]);
        pass.draw(0..3, 0..1);
    }

    /// Ensure the GlobalData water mesh exists (honors `water_position_z` / extents).
    pub fn ensure_water_plane(&mut self, device: &wgpu::Device) -> TerrainResult<()> {
        self.sync_water_plane(device)
    }

    fn record_water_plane(&self, pass: &mut RenderPass<'_>) {
        let Some(camera_bg) = self.gpu.terrain_camera_bind_group.as_ref() else {
            return;
        };

        if let Some(water_plane) = self.water.water_plane.as_ref() {
            // C++ W3DWater.cpp:1799-1844 (`drawSea`): prefer the 32-frame
            // animated bump + reflection pipeline when initialized, falling back
            // to the plain water texture pipeline for minimal test harnesses.
            let sea_pipeline = if self.water_gpu.water_additive_blend {
                self.water_gpu.river_gpu
                    .sea_additive_pipeline
                    .as_ref()
                    .or(self.water_gpu.river_gpu.sea_pipeline.as_ref())
            } else {
                self.water_gpu.river_gpu.sea_pipeline.as_ref()
            };
            if let (Some(sea_pipeline), Some(sea_bg)) =
                (sea_pipeline, self.water_gpu.river_gpu.sea_bind_group.as_ref())
            {
                pass.set_pipeline(sea_pipeline);
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, sea_bg, &[]);
                if let Some(memory) = self.ground_memory_binding() {
                    pass.set_bind_group(2, memory, &[]);
                }
                pass.set_vertex_buffer(0, water_plane.vertex_slice());
                pass.set_index_buffer(
                    water_plane.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..water_plane.index_count, 0, 0..1);
            } else if let (Some(water_pipeline), Some(water_bg)) = (
                if self.water_gpu.water_additive_blend {
                    self.water_gpu.water_additive_pipeline
                        .as_ref()
                        .or(self.water_gpu.water_pipeline.as_ref())
                } else {
                    self.water_gpu.water_pipeline.as_ref()
                },
                self.water_gpu.water_texture_bind_group.as_ref(),
            ) {
                pass.set_pipeline(water_pipeline);
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, water_bg, &[]);
                if let Some(memory) = self.ground_memory_binding() {
                    pass.set_bind_group(2, memory, &[]);
                }
                pass.set_vertex_buffer(0, water_plane.vertex_slice());
                pass.set_index_buffer(
                    water_plane.index_buffer.slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                pass.draw_indexed(0..water_plane.index_count, 0, 0..1);
            }
        }
    }

    fn record_water_tracks(&self, pass: &mut RenderPass<'_>, with_shroud: bool) {
        if self.water_fx.water_track_meshes.is_empty() {
            return;
        }
        let Some(camera) = self.gpu.terrain_camera_bind_group.as_ref() else { return };
        let shroud = &self.overlays.shroud_gpu;
        if with_shroud && !self.overlays.overlay.shroud_cells.is_empty()
            && let (Some(pipeline), Some(mask)) = (&shroud.wake_pipeline, &shroud.bind_group)
        {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, mask, &[]);
        } else if let Some(pipeline) = &self.water_gpu.wake_pipeline {
            // The plane's additive mode must never override wake opacity.
            pass.set_pipeline(pipeline);
        } else {
            return;
        }
        pass.set_bind_group(0, camera, &[]);
        // Meshes are consecutive runs of the same stage-zero texture. Never
        // reuse the preceding run's texture if the next one is unavailable.
        for mesh in &self.water_fx.water_track_meshes {
            let Some(material) = self.water_gpu.water_named_bind_groups.get(&mesh.texture_name) else {
                continue;
            };
            pass.set_bind_group(1, &material.bind_group, &[]);
            pass.set_vertex_buffer(0, mesh.vertex_slice());
            pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.index_count, 0, 0..1);
        }
    }

    fn record_road_draws(&self, pass: &mut RenderPass<'_>) {
        let (Some(road_pipeline), Some(camera_bg)) = (
            self.roads.road_pipeline.as_ref(),
            self.gpu.terrain_camera_bind_group.as_ref(),
        ) else {
            return;
        };

        if (!self.roads.road_meshes.is_empty() || !self.bridges.bridge_meshes.is_empty())
            && let Some(road_bg) = self.roads.road_texture_bind_group.as_ref()
        {
            pass.set_bind_group(0, camera_bg, &[]);
            let (fallback, authored) = match &self.roads.placement_road_pipelines {
                Some([fallback, authored]) => (fallback, authored),
                _ => (road_pipeline, self.gpu.terrain_alpha_pipeline.as_ref().unwrap_or(road_pipeline)),
            };
            let mut current_pipeline: Option<&wgpu::RenderPipeline> = None;
            let mut current_texture = None;
            // A bridge deck cannot inherit a river's foam or a bank's fire scar.
            let mut bound_deck = None;
            for (mesh, deck) in self
                .roads.road_meshes
                .iter()
                .map(|mesh| (&mesh.draw, false))
                .chain(self.bridges.bridge_meshes.iter().map(|mesh| (mesh, true)))
            {
                if bound_deck != Some(deck) {
                    let memory = if deck {
                        self.deck_memory_binding()
                    } else {
                        self.ground_memory_binding()
                    };
                    if let Some(memory) = memory {
                        pass.set_bind_group(2, memory, &[]);
                    }
                    bound_deck = Some(deck);
                }
                let texture = self
                    .roads.road_named_bind_groups
                    .get(mesh.texture_key.as_ref());
                let pipeline = match (deck, mesh.diffuse_mode, texture) {
                    (true, _, Some(_)) => self.bridges.bridge_pipeline.as_ref().unwrap_or(fallback),
                    (false, RoadDiffuseMode::AuthoredRoad, Some(_)) => authored,
                    _ => fallback,
                };
                if current_pipeline.is_none_or(|current| !std::ptr::eq(current, pipeline)) {
                    pass.set_pipeline(pipeline);
                    current_pipeline = Some(pipeline);
                    current_texture = None;
                }
                let texture_bg = texture.map_or(road_bg, |named| &named.bind_group);
                if current_texture != Some(texture_bg) {
                    pass.set_bind_group(1, texture_bg, &[]);
                    current_texture = Some(texture_bg);
                }
                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }

        // BaseHeightMap.cpp drawScorches uses _PresetAlphaShader (SC_ALPHA).
        // Even transparent atlas margins cover entire cells. Writing biased
        // depth there would cut the later projected shadow at a cell boundary.
        if !self.scorch.meshes.is_empty()
            && let Some(scorch_bg) = self.scorch.texture_bind_group.as_ref()
            && let Some(pipeline) = self.scorch.pipeline.as_ref()
        {
            for mesh in &self.scorch.meshes {
                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                let mut start = 0;
                let mut draw = |pipe: &wgpu::RenderPipeline, art: &BindGroup, end: u32| {
                    if end > start {
                        pass.set_pipeline(pipe);
                        pass.set_bind_group(0, camera_bg, &[]);
                        pass.set_bind_group(1, art, &[]);
                        pass.draw_indexed(start..end, 0, 0..1);
                        start = end;
                    }
                };
                if let Some([_, lit]) = &self.tracks.imprint_pipelines {
                    for imprint in &self.tracks.imprints {
                        draw(pipeline, scorch_bg, imprint.mark.indices.start);
                        draw(lit, &imprint.material, imprint.mark.indices.end);
                    }
                }
                draw(pipeline, scorch_bg, mesh.index_count);
            }
        }
    }
}

#[cfg(test)]
mod chunk_buffer_update_tests {
    use super::*;
    use crate::terrain::chunk::TerrainChunk;

    fn sample_vertex(x: f32, z: f32, y: f32) -> TerrainVertex {
        TerrainVertex::from_components(
            Vec3::new(x, y, z),
            Vec3::Y,
            (x * 0.1, z * 0.1),
            [0, 0, 0, 0],
            [1.0, 0.0, 0.0, 0.0],
            [0.5, 0.5, 0.5, 1.0],
        )
    }

    fn point_light(x: f32, y: f32, z: f32, color: [f32; 3], end: f32) -> DisplayDynamicLight {
        DisplayDynamicLight {
            pos: [x, y, z],
            color,
            far_atten_start: 1.0,
            far_atten_end: end,
            increase_frames: 0,
            decay_frames: 0,
            cur_increase_frames: 0,
            cur_decay_frames: 0,
            target_color: color,
            target_far_atten_end: end,
            decay_range: false,
            decay_color: false,
            far_attenuation: true,
            enabled: true,
        }
    }

    fn expanded_ground(visual: &TerrainVisualImpl, chunk: &TerrainChunk) -> IndexedGround {
        let (mut vertices, mut indices, bases, centers) =
            expand_cells_to_unique_vertices(&chunk.vertices, &chunk.indices, &chunk.base_colors);
        if let Some(map) = &visual.sources.height_map {
            let ground = TerrainReceiverHeight {
                map,
                classes: &visual.sources.source_tile_classes,
                surfaces: &visual.sources.source_surfaces,
            };
            for (q, center) in indices.chunks_exact_mut(6).zip(centers.iter().step_by(4)) {
                let (x, y) = height_map_cell_at_world(map, center[0], center[1]);
                if q[3] == q[0] && q[4] == q[2] && ground.flip_state(x, y) {
                    let a = q[0];
                    q.copy_from_slice(&[a, a + 1, a + 3, a + 1, a + 2, a + 3]);
                }
            }
            for v in &mut vertices {
                (v.meadow_edge, v.surface_cover) = surface_corner(
                    map,
                    &visual.sources.source_surfaces,
                    &visual.sources.source_tiles,
                    v.position,
                );
            }
        }
        for (i, v) in vertices.iter_mut().enumerate() {
            v.color = bases.get(i).copied().unwrap_or(v.color);
        }
        let static_colors = vertices.iter().map(|v| v.color).collect();
        IndexedGround {
            vertices,
            indices,
            static_colors,
        }
    }

    fn assert_same_triangles(mesh: &IndexedGround, reference: &IndexedGround) {
        assert_eq!(mesh.indices.len(), reference.indices.len());
        for (corner, (&i, &j)) in mesh.indices.iter().zip(&reference.indices).enumerate() {
            assert_eq!(
                bytemuck::bytes_of(&mesh.vertices[i as usize]),
                bytemuck::bytes_of(&reference.vertices[j as usize]),
                "triangle corner {corner}"
            );
            assert_eq!(
                bytemuck::bytes_of(&mesh.static_colors[i as usize]),
                bytemuck::bytes_of(&reference.static_colors[j as usize]),
                "meadow lighting at corner {corner}"
            );
        }
    }

    #[test]
    fn indexed_ground_matches_expanded_triangles_through_relighting_and_partition() {
        use crate::terrain::{scorch_mesh::ImpactSurface, textures::BlendTileInfo};

        let mut visual = TerrainVisualImpl::new();
        let mut map = HeightMap::new(33, 33, 255., 10.);
        map.blended_tiles = vec![
            BlendTileInfo::default(),
            BlendTileInfo {
                blend_ndx: 4,
                right_diagonal: 1,
                ..Default::default()
            },
        ];
        for layer in map.blend_tile_ndxes.iter_mut().step_by(3) {
            *layer = 1;
        }
        map.tile_ndxes[40] = 4;
        visual.sources.height_map = Some(map);
        visual.sources.source_surfaces = vec![ImpactSurface::Turf, ImpactSurface::Sand];
        for (i, bgra) in [[40, 160, 50, 255], [50, 100, 150, 255]].iter().enumerate() {
            let mut tile = TileData::new();
            for pixel in tile.data.chunks_exact_mut(4) {
                pixel.copy_from_slice(bgra);
            }
            tile.update_mips();
            visual.sources.source_tiles[i] = Some(tile);
        }
        let mut chunk = TerrainChunk::new(0, Vec3::new(160., 0., 160.), 320.);
        chunk.heights = vec![vec![0.; 33]; 33];
        chunk.heights[8][10] = 25.;
        chunk.generate_geometry(33).unwrap();
        for (i, v) in chunk.vertices.iter_mut().enumerate() {
            v.color = [1., 0., 0., 0.25];
            v.blend_weights[1] = (i % 7) as f32 / 7.;
            v.blend_texture_slot = (i % 3) as u32;
            chunk.base_colors[i] = [0.23, 0.41, (i % 9) as f32 / 9., 0.87];
        }
        chunk.base_colors.pop(); // The last vertex falls back to its own color.
        let mut mesh = visual.indexed_ground(&chunk);
        let mut reference = expanded_ground(&visual, &chunk);
        assert_eq!(mesh.vertices.len(), 33 * 33);
        assert_eq!(reference.vertices.len(), 32 * 32 * 4);
        assert_eq!(mesh.indices.len(), 32 * 32 * 6);
        assert_eq!(mesh.indices[3], mesh.indices[1]); // Authored diagonal.
        assert_eq!(mesh.indices[9], mesh.indices[6]); // Default diagonal.
        assert!(mesh.vertices.iter().any(|v| v.meadow_edge[1] > 0));
        assert!(mesh.vertices.iter().any(|v| v.surface_cover[0] > 0));
        assert_same_triangles(&mesh, &reference);

        let mut runs = LightRun::build(&mesh.vertices);
        let mut original_runs = LightRun::build(&reference.vertices);
        let lights = [
            point_light(7., 11., 5., [1., 0.4, 0.2], 50.),
            point_light(260., 290., 12., [0.2, 0.4, 1.], 60.),
            point_light(900., 20., 4., [1.; 3], 20.),
        ];
        for scene in [&lights[..], &lights[1..], &lights[2..], &lights[3..]] {
            LightRun::update(
                &mut original_runs,
                &mut reference.vertices,
                &reference.static_colors,
                scene,
            );
            if scene.len() == lights.len() {
                LightRun::update(&mut runs, &mut mesh.vertices, &mesh.static_colors, scene);
                assert!(mesh.vertices[0].color[0] > mesh.static_colors[0][0]);
            } else {
                update_light_runs_dirty_spans(
                    &mut runs,
                    &mut mesh.vertices,
                    &mesh.static_colors,
                    scene,
                );
            }
            assert_same_triangles(&mesh, &reference);
        }
        assert!(
            mesh.vertices
                .iter()
                .zip(&mesh.static_colors)
                .all(|(v, &base)| v.color == base)
        );

        // The meadow sees map order. Opaque terrain and shroud replay see
        // the same triangles after level and sloped cells are separated.
        let level = partition_top_cells(&mesh.vertices, &mut mesh.indices);
        assert!(level > 0 && (level as usize) < mesh.indices.len());
        assert_eq!(
            level,
            partition_top_cells(&reference.vertices, &mut reference.indices)
        );
        assert_same_triangles(&mesh, &reference);
    }

    #[test]
    fn indexed_ground_preserves_sparse_cells_and_triangle_fallback() {
        let mut visual = TerrainVisualImpl::new();
        let mut chunk = TerrainChunk::new(0, Vec3::ZERO, 10.);
        chunk.vertices = (0..6).map(|i| sample_vertex(i as f32, 1., 2.)).collect();
        chunk.indices = vec![4, 1, 3, 4, 3, 2, 0, 2, 4, 0, 4, 9];
        let mesh = visual.indexed_ground(&chunk);
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.indices.len(), 6);
        assert_same_triangles(&mesh, &expanded_ground(&visual, &chunk));

        visual.sources.height_map = Some(HeightMap::new(3, 3, 0., 10.));
        chunk.indices = vec![0, 1, 2, 0, 2, 3, 3, 4, 5];
        let mut mesh = visual.indexed_ground(&chunk);
        assert_eq!(mesh.indices, chunk.indices);
        assert_same_triangles(&mesh, &expanded_ground(&visual, &chunk));
        assert_eq!(partition_top_cells(&mesh.vertices, &mut mesh.indices), 6);
        assert_eq!(&mesh.indices[6..], &[3, 4, 5]);
    }

    #[test]
    fn align_dirty_span_rounds_to_copy_buffer_alignment_and_clamps() {
        assert_eq!(wgpu::COPY_BUFFER_ALIGNMENT, 4);
        assert_eq!(
            align_dirty_span(DirtyByteSpan { start: 5, end: 11 }, 64),
            Some(DirtyByteSpan { start: 4, end: 12 })
        );
        assert_eq!(
            align_dirty_span(DirtyByteSpan { start: 8, end: 16 }, 64),
            Some(DirtyByteSpan { start: 8, end: 16 })
        );
        assert_eq!(
            align_dirty_span(DirtyByteSpan { start: 61, end: 100 }, 64),
            Some(DirtyByteSpan { start: 60, end: 64 })
        );
        assert_eq!(
            align_dirty_span(DirtyByteSpan { start: 12, end: 12 }, 64),
            None
        );
        assert_eq!(
            align_dirty_span(DirtyByteSpan { start: 64, end: 80 }, 64),
            None
        );
    }

    #[test]
    fn coalesce_dirty_spans_sorts_aligns_and_merges_deterministically() {
        let mut a = vec![
            DirtyByteSpan { start: 40, end: 46 },
            DirtyByteSpan { start: 5, end: 9 },
            DirtyByteSpan { start: 12, end: 18 },
            DirtyByteSpan { start: 17, end: 24 },
            DirtyByteSpan { start: 200, end: 204 },
            DirtyByteSpan { start: 10, end: 10 },
        ];
        let mut b = a.clone();
        b.reverse();
        coalesce_dirty_spans(&mut a, 128);
        coalesce_dirty_spans(&mut b, 128);
        let expected = vec![
            DirtyByteSpan { start: 4, end: 24 },
            DirtyByteSpan { start: 40, end: 48 },
        ];
        assert_eq!(a, expected);
        assert_eq!(b, expected);
        for span in &a {
            assert_eq!(span.start % CHUNK_COPY_ALIGNMENT, 0);
            assert_eq!(span.end % CHUNK_COPY_ALIGNMENT, 0);
        }
    }

    #[test]
    fn light_upload_batches_copy_the_same_bytes_and_skip_distant_gaps() {
        let mut spans = vec![
            DirtyByteSpan { start: 0, end: 4 },
            DirtyByteSpan { start: 12, end: 20 },
            DirtyByteSpan { start: 28, end: 32 },
            DirtyByteSpan { start: 44, end: 48 },
        ];
        let mut snapshot = [0u8; 48];
        for range in &spans {
            snapshot[range.start..range.end].fill(1);
        }
        merge_upload_ranges(&mut spans, 8);
        assert_eq!(spans, [
            DirtyByteSpan { start: 0, end: 32 },
            DirtyByteSpan { start: 44, end: 48 },
        ]);
        let mut uploaded = [0u8; 48];
        for range in spans {
            uploaded[range.start..range.end].copy_from_slice(&snapshot[range.start..range.end]);
        }
        assert_eq!(uploaded, snapshot);
    }

    #[test]
    fn buffer_capacity_reuses_until_needed_bytes_exceed_capacity() {
        let initial = chunk_buffer_capacity(1000, 1 << 20);
        assert_eq!(initial, 1024);
        assert_eq!(initial % wgpu::COPY_BUFFER_ALIGNMENT, 0);
        assert!(!needs_buffer_resize(initial, 1000));
        assert!(!needs_buffer_resize(initial, 1024));
        assert!(needs_buffer_resize(initial, 1025));

        assert_eq!(chunk_buffer_capacity(1025, 1 << 20), 2048);
        assert_eq!(
            chunk_buffer_capacity(0, 1 << 20),
            wgpu::COPY_BUFFER_ALIGNMENT
        );
        assert_eq!(chunk_buffer_capacity(900, 1000), 1000);
        assert_eq!(chunk_buffer_capacity(900, 999), 996);
    }

    #[test]
    fn diff_vertex_dirty_spans_isolates_localized_edits_and_tail_growth() {
        let stride = std::mem::size_of::<TerrainVertex>();
        let prev: Vec<TerrainVertex> = (0..16)
            .map(|i| sample_vertex(i as f32, 0.0, 0.0))
            .collect();
        assert!(diff_vertex_dirty_spans(&prev, &prev).is_empty());

        let mut next = prev.clone();
        next[2].position[1] = -3.0;
        next[13].color = [1.0, 0.2, 0.1, 1.0];
        let spans = diff_vertex_dirty_spans(&prev, &next);
        assert_eq!(
            spans,
            vec![
                DirtyByteSpan {
                    start: 2 * stride,
                    end: 3 * stride,
                },
                DirtyByteSpan {
                    start: 13 * stride,
                    end: 14 * stride,
                },
            ]
        );

        let mut grown = prev.clone();
        grown[1].position[1] = 2.0;
        grown.push(sample_vertex(16.0, 0.0, 0.0));
        grown.push(sample_vertex(17.0, 0.0, 0.0));
        assert_eq!(
            diff_vertex_dirty_spans(&prev, &grown),
            vec![
                DirtyByteSpan {
                    start: stride,
                    end: 2 * stride,
                },
                DirtyByteSpan {
                    start: 16 * stride,
                    end: 18 * stride,
                },
            ]
        );
    }

    #[test]
    fn localized_light_runs_match_full_update_and_skip_unchanged_interior() {
        let stride = std::mem::size_of::<TerrainVertex>();
        let base_color = bgra_u32_to_rgba_f32(rgba_f32_to_bgra_u32([0.5, 0.5, 0.5, 1.0]));
        let make_vertices = || -> Vec<TerrainVertex> {
            (0..(LightRun::LEN * 3))
                .map(|i| {
                    let x = if i < LightRun::LEN {
                        0.0
                    } else if i < LightRun::LEN * 2 {
                        500.0
                    } else {
                        1000.0
                    };
                    let mut v = sample_vertex(x, 0.0, 0.0);
                    v.color = base_color;
                    v
                })
                .collect()
        };
        let bases = vec![base_color; LightRun::LEN * 3];
        let lights = vec![
            point_light(0.0, 0.0, 5.0, [1.0, 0.6, 0.2], 40.0),
            point_light(1000.0, 0.0, 5.0, [0.2, 0.6, 1.0], 40.0),
        ];

        let mut ref_verts = make_vertices();
        let mut ref_runs = LightRun::build(&ref_verts);
        let full_range = LightRun::update(&mut ref_runs, &mut ref_verts, &bases, &lights);
        assert_eq!(full_range, 0..(LightRun::LEN * 3));

        let mut loc_verts = make_vertices();
        let mut loc_runs = LightRun::build(&loc_verts);
        let spans = update_light_runs_dirty_spans(&mut loc_runs, &mut loc_verts, &bases, &lights);

        assert_eq!(loc_verts, ref_verts);
        assert_eq!(
            spans,
            vec![
                DirtyByteSpan {
                    start: 0,
                    end: LightRun::LEN * stride,
                },
                DirtyByteSpan {
                    start: (LightRun::LEN * 2) * stride,
                    end: (LightRun::LEN * 3) * stride,
                },
            ]
        );
    }
}
