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

/// Compute the byte span for columns `[start_col, end_col)` within one row.
fn partial_row_byte_span(
    row: usize,
    row_stride_bytes: usize,
    start_col: usize,
    end_col: usize,
    element_bytes: usize,
) -> Option<DirtyByteSpan> {
    if start_col >= end_col || row_stride_bytes == 0 || element_bytes == 0 {
        return None;
    }
    let row_base = row.checked_mul(row_stride_bytes)?;
    let start_off = start_col.checked_mul(element_bytes)?;
    let end_off = end_col.checked_mul(element_bytes)?;
    if end_off > row_stride_bytes {
        return None;
    }
    Some(DirtyByteSpan {
        start: row_base.checked_add(start_off)?,
        end: row_base.checked_add(end_off)?,
    })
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

fn upload_chunk_index_buffer_localized(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    existing: Option<Buffer>,
    label: &str,
    next_indices: &[u32],
) -> (Buffer, usize) {
    let next_bytes = cast_slice(next_indices);
    let needed_bytes = next_bytes.len() as u64;
    if let Some(buffer) = existing
        && !needs_buffer_resize(buffer.size(), needed_bytes)
        && buffer.usage().contains(wgpu::BufferUsages::COPY_DST)
    {
        if !next_bytes.is_empty() {
            queue.write_buffer(&buffer, 0, next_bytes);
        }
        return (buffer, next_bytes.len());
    }
    let capacity = chunk_buffer_capacity(needed_bytes, device.limits().max_buffer_size);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: capacity,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !next_bytes.is_empty() {
        queue.write_buffer(&buffer, 0, next_bytes);
    }
    (buffer, next_bytes.len())
}

impl TerrainVisualImpl {
    pub fn impact_surface_at(&self, x: f32, y: f32) -> crate::terrain::scorch_mesh::ImpactSurface {
        if let Some(surface) = self.road_impact_surfaces.at(x, y) {
            return surface;
        }
        let Some(map) = &self.height_map else { return Default::default() };
        surface_at(map, &self.source_surfaces, x, y)
    }

    /// Initialize WGPU resources
    pub fn init_gpu_resources(
        &mut self,
        device: Arc<wgpu::Device>,
        queue: Arc<wgpu::Queue>,
    ) -> TerrainResult<()> {
        let device_changed = self
            .device
            .as_ref()
            .is_none_or(|current| !Arc::ptr_eq(current, &device));
        if device_changed {
            self.tree_buffer.force_vertex_rebuild();
            self.water_plane_inputs = None;
            self.snow_mesh = SnowMesh::default();
        }
        if device_changed && self.device.is_some() {
            self.water_sampler = None;
            self.water_texture = None;
            self.water_texture_bind_group = None;
            self.water_texture_search_exhausted = false;
            self.water_named_bind_groups.clear();
            self.river_gpu = RiverGpuState::default();
            self.tree_meshes.clear();
            self.tree_atlas_sampler = None;
            self.tree_atlas_texture = None;
            self.tree_atlas_bind_group = None;
            self.tree_sway_uniform_buffer = None;
            self.tree_sway_bind_group = None;
            self.ground_memory_gpu = GroundMemoryGpuState::default();
        }
        self.device = Some(Arc::clone(&device));
        self.queue = Some(Arc::clone(&queue));
        self.shoreline_meshes.clear();
        self.polygon_water_meshes.clear();
        self.overlay.polygon_water_mesh_stamp = None;
        self.overlay.polygon_water_depths.clear();
        self.overlay.polygon_water_indices.clear();
        self.overlay.overlays_dirty = true;
        self.quilt_stale = true;
        self.chunk_meshes.clear();
        self.water_track_meshes.clear();
        self.water_track_index_buffer = None;
        // Skybox face textures (incl. the synthetic horizon gradient) and
        // their bind group belong to the previous device after a re-init;
        // drop them so the next refresh rebuilds against this device instead
        // of binding stale textures (wgpu cross-device bind is invalid).
        self.skybox_textures = [None, None, None, None, None];
        self.skybox_face_bind_groups = [None, None, None, None, None];
        self.road_named_bind_groups.clear();
        self.overlay_gpu_meshes_dirty = true;
        self.projected_shadow_gpu = None;
        self.tree_decal_texture_requested = false;
        self.tank_track_draws = TankTrackDraws::default();
        self.road_texture = None;
        self.road_sampler = None;
        self.road_texture_bind_group = None;
        self.road_texture_search_exhausted = false;
        self.skybox_background_bind_group = None;
        self.skybox_background_view = None;
        self.last_skybox_face_bind = None;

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
        self.terrain_uniforms_uploaded = None;
        self.uniform_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Terrain Uniform Buffer"),
            size: std::mem::size_of::<TerrainUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));

        if let (Some(layout), Some(buffer)) =
            (&self.terrain_camera_bind_group_layout, &self.uniform_buffer)
        {
            self.terrain_camera_bind_group =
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
        let half_x = (self.draw_width.max(1) as f32) * scale * 0.5;
        let half_z = (self.draw_height.max(1) as f32) * scale * 0.5;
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
            .chunk_manager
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
        let device = match &self.device {
            Some(device) => Arc::clone(device),
            None => return Ok(()),
        };

        let queue = match &self.queue {
            Some(queue) => Arc::clone(queue),
            None => return Ok(()),
        };

        let visible_chunk_ids = self.chunk_ids_for_gpu_draw();
        self.refresh_quilt(&device, &queue);
        let scene_lights = Arc::clone(&self.dynamic_lights);
        let dynamic_light_revision = self.dynamic_light_revision;
        let lights_active = scene_lights.iter().any(|light| light.enabled);
        // As in C++ HeightMap::doTheDynamicLight, changed lighting is
        // applied to the static colors. Repeated presentations can share
        // the uploaded bytes of the same lighting observation.
        let needs_light_rebake = lights_active || self.had_dynamic_lights;

        let mut mesh_uploads = 0usize;
        let mut vertices_uploaded = 0usize;
        let mut indices_uploaded = 0usize;
        let mut mesh_upload_elapsed = std::time::Duration::ZERO;
        for &chunk_id in &visible_chunk_ids {
            let (chunk_revision, has_chunk_geometry) = match self.chunk_manager.get_chunk(chunk_id)
            {
                Some(chunk) => (
                    chunk.geometry_revision,
                    !(chunk.vertices.is_empty() || chunk.indices.is_empty()),
                ),
                None => continue,
            };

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
                if !has_chunk_geometry {
                    continue;
                }
                let upload_started = crate::ClientInstant::now();

                let (chunk_vertices, chunk_indices, chunk_base_colors) =
                    match self.chunk_manager.get_chunk(chunk_id) {
                        Some(chunk) => (
                            chunk.vertices.as_slice(),
                            chunk.indices.as_slice(),
                            chunk.base_colors.as_slice(),
                        ),
                        None => continue,
                    };

                // C++ HeightMapRenderObjClass fills four vertices per cell, so
                // each cell carries its own tile UVs and texture class. The
                // shared-vertex grid interpolated UVs across neighbouring
                // cells (mirrored quarters, one tile repeated everywhere).
                // Expansion owns only its four-corner output; do not clone the
                // source shared-vertex mesh merely to read it once.
                let (mut gpu_vertices, mut chunk_indices, chunk_base_colors, cell_centers) =
                    expand_cells_to_unique_vertices(
                        chunk_vertices,
                        chunk_indices,
                        chunk_base_colors,
                    );
                let mut chunk_indices = chunk_indices;
                if let Some(map) = self.height_map.as_ref() {
                    let ground = TerrainReceiverHeight {
                        map,
                        classes: &self.source_tile_classes,
                        surfaces: &self.source_surfaces,
                    };
                    for (quad, center) in chunk_indices.chunks_exact_mut(6)
                        .zip(cell_centers.iter().step_by(4))
                    {
                        let (x, y) = height_map_cell_at_world(map, center[0], center[1]);
                        if quad[3] == quad[0] && quad[4] == quad[2] && ground.flip_state(x, y) {
                            let base = quad[0];
                            quad.copy_from_slice(&[base, base + 1, base + 3, base + 1, base + 2, base + 3]);
                        }
                    }
                }

                for (vert_index, vertex) in gpu_vertices.iter_mut().enumerate() {
                    if let Some(hm) = self.height_map.as_ref() {
                        (vertex.meadow_edge, vertex.surface_cover) = surface_corner(hm, &self.source_surfaces, &self.source_tiles, vertex.position);
                    }
                    // C++ vbMirror / getStaticDiffuse, then doTheDynamicLight.
                    // Leftover chunk.vertices may already be pulse-lit; start
                    // from base_colors so a live remesh does not double-apply.
                    vertex.color = chunk_base_colors
                        .get(vert_index)
                        .copied()
                        .unwrap_or(vertex.color);
                }
                let static_colors: Vec<[f32; 4]> =
                    gpu_vertices.iter().map(|vertex| vertex.color).collect();
                let light_bounds = ChunkLightBounds::new(&gpu_vertices);
                let light_mode = ChunkLightMode::for_scene(light_bounds.as_ref(), &scene_lights);
                let mut light_runs = LightRun::build(&gpu_vertices);
                LightRun::update(&mut light_runs, &mut gpu_vertices, &static_colors, &scene_lights);

                // Keep patch seeds in map order. Only the opaque ground index
                // buffer is partitioned, once on mesh creation or revision.
                let meadow = meadow_buffer(&device, &gpu_vertices, &chunk_indices, &static_colors);
                // Level cells first: they never need the side projections.
                let level = partition_top_cells(&gpu_vertices, &mut chunk_indices);
                let batches = [(true, 0..level), (false, level..chunk_indices.len() as u32)]
                    .into_iter().filter(|(_, indices)| !indices.is_empty())
                    .map(|(single_top, indices)| GpuTerrainBatch { indices, single_top }).collect();
                let (prev_vb, prev_ib, prev_vertices) = match self.chunk_meshes.remove(&chunk_id) {
                    Some(existing) => (
                        Some(existing.vertex_buffer),
                        Some(existing.index_buffer),
                        existing.vertices,
                    ),
                    None => (None, None, Vec::new()),
                };
                let (vertex_buffer, vertex_bytes_written) = upload_chunk_vertex_buffer_localized(
                    device.as_ref(),
                    queue.as_ref(),
                    prev_vb.map(|vb| (vb, prev_vertices.as_slice())),
                    &format!("Terrain Chunk {} Vertex Buffer", chunk_id),
                    &gpu_vertices,
                );
                let (index_buffer, index_bytes_written) = upload_chunk_index_buffer_localized(
                    device.as_ref(),
                    queue.as_ref(),
                    prev_ib,
                    &format!("Terrain Chunk {} Index Buffer", chunk_id),
                    &chunk_indices,
                );
                vertices_uploaded += vertex_bytes_written / std::mem::size_of::<TerrainVertex>();

                self.chunk_meshes.insert(
                    chunk_id,
                    GpuChunkMesh {
                        meadow,
                        vertex_buffer,
                        index_buffer,
                        index_count: chunk_indices.len() as u32,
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
            .retain(|id, _| self.chunk_manager.has_chunk(*id));

        self.had_dynamic_lights = lights_active;

        self.stats.rendered_chunks = visible_chunk_ids.len();
        self.stats.triangles_rendered = visible_chunk_ids
            .iter()
            .filter_map(|chunk_id| self.chunk_manager.get_chunk(*chunk_id))
            .map(|chunk| chunk.stats.triangle_count as usize)
            .sum();

        let elapsed = started.elapsed();
        if self.terrain_metrics_enabled {
            self.terrain_metrics_frame = self.terrain_metrics_frame.wrapping_add(1);
            if self.terrain_metrics_frame % 60 == 1 {
                let mut lod_chunks = [0usize; 5];
                let mut visible_vertices = 0usize;
                let mut visible_indices = 0usize;
                let mut draw_calls = 0usize;
                let mut shrouded_chunk_centers = 0usize;
                for &chunk_id in &visible_chunk_ids {
                    let Some(chunk) = self.chunk_manager.get_chunk(chunk_id) else {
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
                    .overlay
                    .shroud_cells
                    .iter()
                    .filter(|&&alpha| alpha == 0)
                    .count();
                let mut shroud_seen_bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                if self.overlay.shroud_width > 0 {
                    for (index, &alpha) in self.overlay.shroud_cells.iter().enumerate() {
                        if alpha == 0 {
                            continue;
                        }
                        let x = index as i32 % self.overlay.shroud_width;
                        let y = index as i32 / self.overlay.shroud_width;
                        shroud_seen_bounds[0] = shroud_seen_bounds[0].min(x);
                        shroud_seen_bounds[1] = shroud_seen_bounds[1].min(y);
                        shroud_seen_bounds[2] = shroud_seen_bounds[2].max(x);
                        shroud_seen_bounds[3] = shroud_seen_bounds[3].max(y);
                    }
                }
                let shroud_center_x = (self.draw_origin_x + self.draw_width / 2
                    - self.height_map.as_ref().map_or(0, |hm| hm.border_size))
                    as f32
                    * self.map_scale();
                let shroud_center_z = (self.draw_origin_y + self.draw_height / 2
                    - self.height_map.as_ref().map_or(0, |hm| hm.border_size))
                    as f32
                    * self.map_scale();
                info!(
                    "terrain_metrics frame={} origin=({}, {}) draw_samples={}x{} lod_chunks={:?} draw_calls={} visible_vertices={} visible_triangles={} uploaded_vertices={} uploaded_indices={} mesh_uploads={} shroud_grid={}x{} shroud_zero_cells={} shroud_seen_bounds={:?} shrouded_chunk_centers={} shroud_center_alpha={:.3} update_ms={:.3} upload_ms={:.3}",
                    self.terrain_metrics_frame,
                    self.draw_origin_x,
                    self.draw_origin_y,
                    self.draw_width,
                    self.draw_height,
                    lod_chunks,
                    draw_calls,
                    visible_vertices,
                    visible_indices / 3,
                    vertices_uploaded,
                    indices_uploaded,
                    mesh_uploads,
                    self.overlay.shroud_width,
                    self.overlay.shroud_height,
                    shroud_zero_cells,
                    shroud_seen_bounds,
                    shrouded_chunk_centers,
                    self.shroud_alpha_at_world(shroud_center_x, shroud_center_z),
                    elapsed.as_secs_f64() * 1000.0,
                    mesh_upload_elapsed.as_secs_f64() * 1000.0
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
                self.chunk_manager.pending_visible_chunk_count()
            );
        }

        Ok(())
    }

    fn select_stable_chunk_texture_ids(
        &mut self,
        _visible_chunk_ids: &[ChunkId],
    ) -> [TextureId; MAX_TEXTURES_PER_CHUNK] {
        // C++ composes every texture class into one combiner atlas
        // (WorldHeightMap::getTerrainTexture), so all classes stay addressable.
        // The live path binds only MAX_TEXTURES_PER_CHUNK slots per chunk, so
        // rank the map's classes by actual tile usage instead of taking the
        // first four in map order — a >4-class map no longer collapses every
        // under-represented class onto the fallback slot.
        // WorldHeightMap.cpp:2142 builds resident texture data only when absent.
        // Cache map-only ranking. The texture registry version catches late art.
        if self.ranked_source_tile_classes.is_none() {
            #[cfg(test)]
            {
                self.texture_class_rank_builds += 1;
            }
            self.ranked_source_tile_classes = Some(self.rank_source_tile_classes());
        }
        self.refresh_source_class_texture_ids();

        // The selection depends only on the registry-keyed class texture ids
        // (refreshed above) plus the per-map rules and ranking, so a steady
        // frame with an unchanged registry revision reuses the last selection.
        // Rules reloads and full resets clear this cache alongside
        // `source_class_texture_revision`.
        let cache_key = self
            .source_class_texture_revision
            .as_ref()
            .map(|revision| **revision as usize)
            .unwrap_or(0);
        if cache_key != 0 {
            if let Some((key, cached)) = self.stable_texture_ids_cache {
                if key == cache_key {
                    return cached;
                }
            }
        }

        let mut selected_textures = [0; MAX_TEXTURES_PER_CHUNK];
        let mut count = 0;
        for class_idx in self
            .ranked_source_tile_classes
            .as_deref()
            .unwrap_or_default()
        {
            if count == MAX_TEXTURES_PER_CHUNK {
                break;
            }
            if let Some(texture_id) = self.source_class_texture_ids[*class_idx] {
                if !selected_textures[..count].contains(&texture_id) {
                    selected_textures[count] = texture_id;
                    count += 1;
                }
            }
        }

        // Classes the map never places still keep their rule/textures eligible
        // (paint rules, fallback terrain) before the global first-texture sink.
        for rule in &self.texture_rules {
            if count == MAX_TEXTURES_PER_CHUNK {
                break;
            }
            let texture_id = rule.texture_id;
            if texture_id == 0 || self.texture_system.get_texture(texture_id).is_none() {
                continue;
            }
            if !selected_textures[..count].contains(&texture_id) {
                selected_textures[count] = texture_id;
                count += 1;
            }
        }

        if count == 0 {
            let fallback = self.texture_rules.first().map(|rule| rule.texture_id)
                .or_else(|| self.texture_system.first_texture_id())
                .unwrap_or(0);
            let selected = [fallback; MAX_TEXTURES_PER_CHUNK];
            self.stable_texture_ids_cache = Some((cache_key, selected));
            return selected;
        }

        let fallback = selected_textures[0];
        selected_textures[count..].fill(fallback);
        self.stable_texture_ids_cache = Some((cache_key, selected_textures));
        selected_textures
    }

    fn rank_source_tile_classes(&self) -> Vec<usize> {
        let mut class_usage: HashMap<usize, u32> = HashMap::new();
        if let Some(height_map) = self.height_map.as_ref() {
            // TileData packs two orientation bits into each signed tile index.
            // Count repeated indices before walking authored texture classes.
            let mut tile_usage = vec![0u32; (i16::MAX as usize >> 2) + 1];
            for &tile_ndx in &height_map.tile_ndxes {
                tile_usage[(tile_ndx >> 2).max(0) as usize] += 1;
            }
            for &blend_index in height_map.blend_tile_ndxes.iter().chain(&height_map.extra_blend_tile_ndxes) {
                if blend_index <= 0 {
                    continue;
                }
                if let Some(blend) = height_map.blended_tiles.get(blend_index as usize) {
                    let tile = (blend.blend_ndx >> 2).max(0) as u32;
                    if let Some(count) = tile_usage.get_mut(tile as usize) {
                        *count += 1;
                    } else if let Some(class) =
                        texture_class_index_from_ndx(tile, &self.source_tile_classes)
                    {
                        *class_usage.entry(class).or_insert(0) += 1;
                    }
                }
            }
            for (tile, count) in tile_usage.into_iter().enumerate() {
                if count != 0
                    && let Some(class) =
                        texture_class_index_from_ndx(tile as u32, &self.source_tile_classes)
                {
                    *class_usage.entry(class).or_insert(0) += count;
                }
            }
        }
        let mut ranked_classes: Vec<usize> = class_usage.keys().copied().collect();
        ranked_classes.sort_by(|a, b| {
            class_usage[b].cmp(&class_usage[a]).then_with(|| {
                self.source_tile_classes[*a]
                    .first_tile
                    .cmp(&self.source_tile_classes[*b].first_tile)
            })
        });
        ranked_classes
    }

    fn texture_id_for_class_name(&self, class_name: &str) -> Option<TextureId> {
        if let Some(id) = self.texture_system.registered_textures()
            .filter(|texture| texture.name.eq_ignore_ascii_case(class_name.trim()))
            .map(|texture| texture.id)
            .min()
        {
            return Some(id);
        }
        for rule in &self.texture_rules {
            if let Some(texture) = self.texture_system.get_texture(rule.texture_id) {
                if texture_matches_class_name(texture, class_name) {
                    return Some(rule.texture_id);
                }
            }
        }
        self.texture_system
            .registered_textures()
            .filter(|texture| texture_matches_class_name(texture, class_name))
            .map(|texture| texture.id)
            .min()
    }

    fn refresh_source_class_texture_ids(&mut self) {
        let revision = self.texture_system.lookup_revision();
        if self
            .source_class_texture_revision
            .as_ref()
            .is_some_and(|cached| Arc::ptr_eq(cached, revision))
        {
            return;
        }
        let ids = self
            .source_tile_classes
            .iter()
            .map(|class| self.texture_id_for_class_name(&class.name))
            .collect::<Vec<_>>();
        if ids != self.source_class_texture_ids {
            self.source_class_texture_ids = ids;
            self.chunk_meshes.clear();
        }
        self.source_class_texture_revision = Some(Arc::clone(revision));
    }

    fn update_road_meshes(&mut self) -> TerrainResult<()> {
        let light_changed = self.road_light_revision != self.dynamic_light_revision;
        // Keep the existing asset retry occasions for fallback or late art.
        let retry_road_texture = self.road_texture_bind_group.is_none()
            || self.overlay_gpu_meshes_dirty
            || light_changed;
        if retry_road_texture {
            if let Some(device) = self.device.clone() {
                self.ensure_road_texture_bind_group(device.as_ref());
            }
        }
        if !self.overlay_gpu_meshes_dirty && !light_changed {
            return Ok(());
        }

        let Some(device) = self.device.as_ref().cloned() else {
            self.road_meshes.clear();
            self.bridge_meshes.clear();
            self.scorch_meshes.clear();
            self.overlay_gpu_meshes_dirty = true;
            return Ok(());
        };

        if !self.overlay_gpu_meshes_dirty {
            let queue = self.queue.clone();
            for mesh in &mut self.road_meshes {
                if mesh.lighting.relight(&self.dynamic_lights) {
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
            self.road_light_revision = self.dynamic_light_revision;
            return Ok(());
        }

        self.road_system.validate_generated_geometry()?;
        let mut road_batches = RoadMeshBatches::new(&device, &self.dynamic_lights);
        let mut bridge_meshes = Vec::new();
        let authored_roads = &self.road_presentation;
        let height_map = self.height_map.as_ref();
        let height_at = |x: f32, y: f32| {
            height_map
                .map(|height_map| height_map.get_max_cell_height(x, y))
                .unwrap_or(0.0)
        };
        // C++ updateSegLighting shades with all lights admitted by this world.
        let lighting = self.chunk_manager.static_lighting();
        let global_lights = &lighting.lights;
        let ambient_color = lighting.ambient;

        self.road_system
            .for_each_visible_overlay_source(|road, segment| {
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
                        let ground = TerrainReceiverHeight { map, classes: &self.source_tile_classes, surfaces: &self.source_surfaces };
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

        self.road_meshes = road_batches.finish();
        self.road_light_revision = self.dynamic_light_revision;
        self.bridge_meshes = bridge_meshes;
        let mut road_texture_names = Vec::new();
        for mesh in self
            .road_meshes
            .iter()
            .map(|mesh| &mesh.draw)
            .chain(&self.bridge_meshes) {
            if !mesh.texture_name.is_empty()
                && !road_texture_names
                    .iter()
                    .any(|name: &String| name.eq_ignore_ascii_case(&mesh.texture_name))
            {
                road_texture_names.push(mesh.texture_name.clone());
            }
        }
        self.pending_road_textures = road_texture_names;
        self.retry_pending_road_textures(&device);
        self.update_scorch_meshes(&device);
        // The receiving visual already owns the authored road art.
        self.overlay_gpu_meshes_dirty = false;
        Ok(())
    }

    fn update_scorch_meshes(&mut self, device: &wgpu::Device) {
        self.ensure_scorch_texture_bind_group(device);
        // BaseHeightMap::updateScorches reuses the baked vertices during road
        // rebuilds. Scorch vertices use static terrain height and diffuse.
        let replaced_art = self.imprints.first().is_some_and(|imprint| {
            Some(&imprint.source) != self.scorch_texture_bind_group.as_ref()
        });
        if !replaced_art && !self.scorches_need_gpu_rebuild() {
            return;
        }
        let Some(height_map) = self.height_map.as_ref() else {
            self.imprints.clear();
            self.scorch_meshes.clear();
            return;
        };
        let lighting = self.chunk_manager.static_lighting();
        let diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            lighting.ambient,
            lighting.scorch_diffuse,
        );
        let ground = TerrainScorchHeight {
            ground: TerrainReceiverHeight {
                map: height_map,
                classes: &self.source_tile_classes,
                surfaces: &self.source_surfaces,
            },
            road_surfaces: &self.road_impact_surfaces,
        };
        let baked = self.scorches.update_scorches(&ground, diffuse);
        if baked.vertices.is_empty() || baked.indices.is_empty() {
            self.imprints.clear();
            self.scorch_meshes.clear();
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
        self.scorch_meshes =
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
        let mut old = std::mem::take(&mut self.imprints);
        if !self.surface_detail_enabled() || marks.is_empty() { return; }
        let (Some(mesh), Some([bake, _]), Some(layout), Some(camera), Some(source),
             Some(sampler), Some(queue)) = (
            self.scorch_meshes.first(), &self.imprint_pipelines, &self.road_texture_bind_group_layout,
            &self.terrain_camera_bind_group, &self.scorch_texture_bind_group,
            &self.scorch_sampler, &self.queue,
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
                self.imprints.push(imprint);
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
            self.imprints.push(ScorchImprint { mark, source: source.clone(), material });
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

    /// Main completes the waypoint overlay after shroud and before the bibs.
    pub fn record_chunk_draws_before_bibs(&self, pass: &mut RenderPass<'_>) {
        self.record_chunk_draws_impl(pass, false, true, self.visible_ground());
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

        if let Some(pipelines) = &self.terrain_pipeline {
            if let Some(camera_bg) = &self.terrain_camera_bind_group {
                pass.set_bind_group(0, camera_bg, &[]);
            }
            if let Some(memory) = self.ground_memory_binding() {
                pass.set_bind_group(2, memory, &[]);
            }

            let draw_ids = ground.visible;
            let Some(quilt) = self.quilt.as_ref().and_then(|q| q.bind_group.as_ref()) else { return };
            pass.set_bind_group(1, quilt, &[]);
            let mut current = None;
            for chunk_id in &draw_ids {
                let mesh = &self.chunk_meshes[chunk_id];
                let activity = self.ground_activity(mesh.light_bounds.as_ref());
                let general = pipelines.for_activity(activity);
                let single = self.single_top_pipelines.as_ref()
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
            if !ground.meadow.is_empty() && let Some(pipeline) = &self.meadow_pipeline {
                let compute = self.meadow_compute.as_ref().filter(|_| ground.blades);
                pass.set_pipeline(compute.map_or(pipeline, |prepared| &prepared.draw));
                if let Some(memory) = self.ground_memory_binding() {
                    pass.set_bind_group(2, memory, &[]);
                }
                for id in ground.meadow {
                    if let Some(patch) = &self.chunk_meshes[&id].meadow {
                        if compute.is_some() {
                            let work = patch.work.get().expect("prepared visible meadow");
                            pass.set_vertex_buffer(0, work.blades.slice(..));
                            pass.draw(0..3, 0..patch.count * BLADES_PER_PATCH);
                        } else {
                            pass.set_vertex_buffer(0, patch.buffer.slice(..));
                            pass.draw(0..36, 0..patch.count);
                        }
                    }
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
        self.record_shroud_ground_pass(pass);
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

    pub fn record_chunk_depth_draws(&self, pass: &mut RenderPass<'_>) {
        if !self.enabled {
            return;
        }

        if let Some(pipeline) = &self.terrain_depth_pipeline {
            pass.set_pipeline(pipeline);
            if let Some(camera_bg) = &self.terrain_camera_bind_group { pass.set_bind_group(0, camera_bg, &[]); }
            // vs_main sinks Enhanced craters; group 2 carries the relief.
            if let Some(memory) = self.ground_memory_binding() { pass.set_bind_group(2, memory, &[]); }

            let chunk_meshes = &self.chunk_meshes;
            // render_pass_draw already visits only frustum-visible geometry.

            let _ = self.chunk_manager.render_pass_draw(
                pass,
                |_| None,
                |chunk_id| {
                    let mesh = chunk_meshes.get(&chunk_id)?;
                    Some((
                        mesh.vertex_buffer.slice(..),
                        mesh.index_buffer.slice(..),
                        mesh.index_count,
                    ))
                },
            );
        }
    }

    fn record_skybox_background_draw<'pass>(&self, pass: &mut RenderPass<'pass>) {
        // C++ WaterRenderObjClass::draw (W3DWater.cpp:1702-1708) renders the
        // skybox only while TheGlobalData->m_drawSkyBox stands (GameData.ini
        // `DrawSkyBox`; script DRAW_SKYBOX_BEGIN/END -> doSkyBoxSet,
        // W3DWater.cpp:150-154).
        if !self.skybox_enabled {
            return;
        }
        let (Some(pipeline), Some(bind_group)) = (
            self.skybox_background_pipeline.as_ref(),
            self.skybox_background_bind_group.as_ref(),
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

    pub fn record_water_draws(&self, pass: &mut RenderPass<'_>) {
        self.record_water_plane(pass);
        self.record_water_tracks(pass, false);
    }

    fn record_water_plane(&self, pass: &mut RenderPass<'_>) {
        let Some(camera_bg) = self.terrain_camera_bind_group.as_ref() else {
            return;
        };

        if let Some(water_plane) = self.water_plane.as_ref() {
            // C++ W3DWater.cpp:1799-1844 (`drawSea`): prefer the 32-frame
            // animated bump + reflection pipeline when initialized, falling back
            // to the plain water texture pipeline for minimal test harnesses.
            let sea_pipeline = if self.water_additive_blend {
                self.river_gpu
                    .sea_additive_pipeline
                    .as_ref()
                    .or(self.river_gpu.sea_pipeline.as_ref())
            } else {
                self.river_gpu.sea_pipeline.as_ref()
            };
            if let (Some(sea_pipeline), Some(sea_bg)) =
                (sea_pipeline, self.river_gpu.sea_bind_group.as_ref())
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
                if self.water_additive_blend {
                    self.water_additive_pipeline
                        .as_ref()
                        .or(self.water_pipeline.as_ref())
                } else {
                    self.water_pipeline.as_ref()
                },
                self.water_texture_bind_group.as_ref(),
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
        if self.water_track_meshes.is_empty() {
            return;
        }
        let Some(camera) = self.terrain_camera_bind_group.as_ref() else { return };
        let shroud = &self.shroud_gpu;
        if with_shroud && !self.overlay.shroud_cells.is_empty()
            && let (Some(pipeline), Some(mask)) = (&shroud.wake_pipeline, &shroud.bind_group)
        {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, mask, &[]);
        } else if let Some(pipeline) = &self.wake_pipeline {
            // The plane's additive mode must never override wake opacity.
            pass.set_pipeline(pipeline);
        } else {
            return;
        }
        pass.set_bind_group(0, camera, &[]);
        // Meshes are consecutive runs of the same stage-zero texture. Never
        // reuse the preceding run's texture if the next one is unavailable.
        for mesh in &self.water_track_meshes {
            let Some(material) = self.water_named_bind_groups.get(&mesh.texture_name) else {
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
            self.road_pipeline.as_ref(),
            self.terrain_camera_bind_group.as_ref(),
        ) else {
            return;
        };

        if (!self.road_meshes.is_empty() || !self.bridge_meshes.is_empty())
            && let Some(road_bg) = self.road_texture_bind_group.as_ref()
        {
            pass.set_bind_group(0, camera_bg, &[]);
            let (fallback, authored) = match &self.placement_road_pipelines {
                Some([fallback, authored]) if self.build_grid[2] > 0.0 || self.surface_detail_flags != 0 => (fallback, authored),
                _ => (road_pipeline, self.terrain_alpha_pipeline.as_ref().unwrap_or(road_pipeline)),
            };
            let mut current_pipeline: Option<&wgpu::RenderPipeline> = None;
            let mut current_texture = None;
            // A bridge deck cannot inherit a river's foam or a bank's fire scar.
            let mut bound_deck = None;
            for (mesh, deck) in self
                .road_meshes
                .iter()
                .map(|mesh| (&mesh.draw, false))
                .chain(self.bridge_meshes.iter().map(|mesh| (mesh, true)))
            {
                if bound_deck != Some(deck)
                    && (self.build_grid[2] > 0.0 || self.surface_detail_flags != 0)
                {
                    let memory = if deck {
                        self.ground_memory_gpu.neutral.as_ref()
                    } else {
                        self.ground_memory_binding()
                    };
                    if let Some(memory) = memory {
                        pass.set_bind_group(2, memory, &[]);
                    }
                    bound_deck = Some(deck);
                }
                let texture = self
                    .road_named_bind_groups
                    .get(mesh.texture_key.as_ref());
                let pipeline = match (mesh.diffuse_mode, texture) {
                    (RoadDiffuseMode::AuthoredRoad, Some(_)) => authored,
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
        if !self.scorch_meshes.is_empty()
            && let Some(scorch_bg) = self.scorch_texture_bind_group.as_ref()
            && let Some(pipeline) = self.scorch_pipeline.as_ref()
        {
            for mesh in &self.scorch_meshes {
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
                if self.surface_detail_enabled() && let Some([_, lit]) = &self.imprint_pipelines {
                    for imprint in &self.imprints {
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
    fn partial_row_byte_span_computes_exact_offsets_and_rejects_invalid_bounds() {
        assert_eq!(
            partial_row_byte_span(3, 64, 2, 7, 4),
            Some(DirtyByteSpan {
                start: 3 * 64 + 8,
                end: 3 * 64 + 28,
            })
        );
        assert_eq!(partial_row_byte_span(0, 64, 5, 5, 4), None);
        assert_eq!(partial_row_byte_span(0, 64, 6, 4, 4), None);
        assert_eq!(partial_row_byte_span(1, 16, 2, 5, 4), None);
        assert_eq!(partial_row_byte_span(usize::MAX, 16, 0, 1, 4), None);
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
