// Included by `terrain_visual/impl_gpu.rs`: GPU init, chunk/road/scorch mesh updates, and draw recording.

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
        self.terrain_material_bind_groups.clear();
        self.chunk_texture_bindings.clear();
        self.chunk_meshes.clear();
        self.water_track_meshes.clear();
        self.water_track_index_buffer = None;
        self.extra_blend_batches.clear();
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

        self.upload_extra_blend_overlay();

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
        let select_slots_started = crate::ClientInstant::now();
        // Cached per texture-registry revision: late-loaded source_tile_classes
        // art bumps the registry revision, which refreshes the slot selection.
        let stable_texture_ids = self.select_stable_chunk_texture_ids(&visible_chunk_ids);
        let refresh_texture_slots = self.active_chunk_texture_ids != Some(stable_texture_ids);
        if refresh_texture_slots {
            self.active_chunk_texture_ids = Some(stable_texture_ids);
        }
        let select_slots_elapsed = select_slots_started.elapsed();

        let texture_slots_changed = refresh_texture_slots;
        let scene_lights = Arc::clone(&self.dynamic_lights);
        let dynamic_light_revision = self.dynamic_light_revision;
        let lights_active = scene_lights.iter().any(|light| light.enabled);
        // As in C++ HeightMap::doTheDynamicLight, changed lighting is
        // applied to the static colors. Repeated presentations can share
        // the uploaded bytes of the same lighting observation.
        let needs_light_rebake = lights_active || self.had_dynamic_lights;

        // A steady frame already owns all its material bindings and meshes.
        let shared_slot_map = std::cell::OnceCell::new();
        let shared_slots = || {
            shared_slot_map.get_or_init(|| {
                let mut slots = HashMap::with_capacity(MAX_TEXTURES_PER_CHUNK);
                for (slot, texture_id) in stable_texture_ids.iter().enumerate() {
                    slots.entry(*texture_id).or_insert(slot);
                }
                slots
            })
        };

        let mut binding_updates = 0usize;
        let mut mesh_uploads = 0usize;
        let mut vertices_uploaded = 0usize;
        let mut indices_uploaded = 0usize;
        let mut binding_prep_elapsed = std::time::Duration::ZERO;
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

            let binding_up_to_date = self
                .chunk_texture_bindings
                .get(&chunk_id)
                .map(|binding| binding.texture_ids == stable_texture_ids)
                .unwrap_or(false);
            if !binding_up_to_date {
                let binding_started = crate::ClientInstant::now();
                let binding = self.prepare_chunk_texture_binding(
                    chunk_id,
                    &stable_texture_ids,
                    shared_slots(),
                    device.as_ref(),
                    queue.as_ref(),
                )?;
                self.chunk_texture_bindings.insert(chunk_id, binding);
                binding_prep_elapsed += binding_started.elapsed();
                binding_updates += 1;
            }

            let needs_mesh_upload = match self.chunk_meshes.get_mut(&chunk_id) {
                Some(mesh) if mesh.revision == chunk_revision && !texture_slots_changed => {
                    // Only the lighting changed: refill the existing vertex
                    // buffer like C++ doTheDynamicLight refills its VB.
                    if mesh.dynamic_light_revision != dynamic_light_revision
                        && (needs_light_rebake
                            || (mesh.uploaded_with_dynamic_lights && !lights_active))
                    {
                        mesh.rebake_lights(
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
                let (mut gpu_vertices, chunk_indices, chunk_base_colors, cell_centers) =
                    expand_cells_to_unique_vertices(
                        chunk_vertices,
                        chunk_indices,
                        chunk_base_colors,
                    );
                // Keep whole cells in draw order while admitting all base and
                // first-blend classes needed by each material batch.
                let class_ids = &self.source_class_texture_ids;
                let seed: Vec<TextureId> = self.texture_rules.iter()
                    .map(|rule| rule.texture_id)
                    .filter(|id| *id != 0 && self.texture_system.get_texture(*id).is_some())
                    .collect();
                let cells_expanded = gpu_vertices.len() % 4 == 0
                    && chunk_indices.len() == gpu_vertices.len() / 4 * 6;
                let mut materials: Vec<(usize, usize, [TextureId; MAX_TEXTURES_PER_CHUNK], HashMap<TextureId, usize>)> = Vec::new();
                if cells_expanded {
                    let mut start = 0;
                    let mut ids = seed.clone();
                    if ids.is_empty() { ids.push(stable_texture_ids[0]); }
                    let finish = |start: usize, end: usize, ids: &[TextureId]| {
                        let mut slots = HashMap::new();
                        let mut packed = [ids[0]; MAX_TEXTURES_PER_CHUNK];
                        for (slot, &id) in ids.iter().enumerate() {
                            packed[slot] = id;
                            slots.entry(id).or_insert(slot);
                        }
                        (start, end, packed, slots)
                    };
                    for (cell, center) in cell_centers.chunks_exact(4).map(|v| v[0]).enumerate() {
                        let [base, mut blend] = self.height_map.as_ref().map_or(
                            [None, None],
                            |hm| {
                                let (x, y) = height_map_cell_at_world(hm, center[0], center[1]);
                                let base = hm.get_packed_terrain_tile_at_world(center[0], center[1]);
                                let blend = hm.get_blend_tile_index(x, y);
                                let other = (blend > 0)
                                    .then(|| hm.blended_tiles.get(blend as usize))
                                    .flatten()
                                    .map(|info| (info.blend_ndx >> 2).max(0) as u32);
                                [Some(base), other].map(|tile| {
                                    tile.and_then(|tile| {
                                        texture_class_index_from_ndx(tile, &self.source_tile_classes)
                                    }).and_then(|index| class_ids[index])
                                })
                            },
                        );
                        if base == blend {
                            blend = None;
                        }
                        let needed = [base, blend];
                        let additional = needed.iter().flatten().filter(|id| !ids.contains(id)).count();
                        if ids.len() + additional > MAX_TEXTURES_PER_CHUNK {
                            materials.push(finish(start, cell, &ids));
                            start = cell;
                            ids = seed.clone();
                            if ids.is_empty() { ids.push(stable_texture_ids[0]); }
                        }
                        for id in needed.into_iter().flatten() {
                            if !ids.contains(&id) { ids.push(id); }
                        }
                    }
                    materials.push(finish(start, gpu_vertices.len() / 4, &ids));
                } else {
                    materials.push((0, gpu_vertices.len(), stable_texture_ids, shared_slots().clone()));
                }
                let bound_materials: Vec<_> = materials
                    .iter()
                    .map(|(_, _, ids, slots)| {
                        BoundTerrainTextures::new(
                            &self.source_tile_classes,
                            &self.texture_system,
                            ids,
                            slots,
                        )
                    })
                    .collect();
                let batch_for_vertex: Vec<usize> = materials.iter().enumerate()
                    .flat_map(|(batch, (start, end, _, _))| {
                        let count = if cells_expanded { (end - start) * 4 } else { end - start };
                        std::iter::repeat(batch).take(count)
                    }).collect();
                let mut vertex_weights = Vec::with_capacity(gpu_vertices.len());
                for ((vertex, center), batch) in gpu_vertices.iter().zip(&cell_centers).zip(&batch_for_vertex) {
                    let bound_textures = &bound_materials[*batch];
                    let position =
                        Vec3::new(vertex.position[0], vertex.position[1], vertex.position[2]);
                    // C++ WorldHeightMap::getTextureClassFromNdx maps tileNdx>>2
                    // through m_textureClasses firstTile/numTiles. Weights carry
                    // TextureIds so shared_slot_map (keyed by TextureId, not
                    // tile%4) can place adjacent vertices on different bound
                    // slots. tile 0 is a valid class — do not treat it as empty.
                    // Prefer blend_tile_ndxes when the map wired them.
                    let tile_sample = self.height_map.as_ref().map(|hm| {
                        let packed = hm.get_packed_terrain_tile_at_world(center[0], center[1]);
                        let (ix, iy) = height_map_cell_at_world(hm, center[0], center[1]);
                        let blend_i = hm.get_blend_tile_index(ix, iy);
                        let blend = if blend_i != 0 {
                            hm.blended_tiles.get(blend_i as usize)
                        } else {
                            None
                        };
                        let other_packed = blend.map(|blend| (blend.blend_ndx >> 2).max(0) as u32);
                        // Vertex fraction inside the cell for the C++
                        // per-corner alpha table (cell_uv_at_world math).
                        let scale = if hm.scale.abs() > f32::EPSILON {
                            hm.scale
                        } else {
                            generals_sim::terrain::MAP_XY_FACTOR
                        };
                        let frac_x = (position.x / scale + hm.border_size as f32 - ix as f32)
                            .clamp(0.0, 1.0);
                        let frac_y = (position.z / scale + hm.border_size as f32 - iy as f32)
                            .clamp(0.0, 1.0);
                        (packed, blend, other_packed, frac_x, frac_y)
                    });

                    let authored = tile_sample.and_then(|(packed, blend, other, frac_x, frac_y)| {
                        let base = bound_textures.texture_id(packed);
                        let other = other.and_then(|tile| bound_textures.texture_id(tile));
                        match (base, other) {
                            (Some(a), Some(b)) if a != b => {
                                // C++ getAlphaUVData uses authored per-corner alpha.
                                let alpha = blend.map_or(0.5, |flags| {
                                    cpp_blend_corner_alpha(flags).0[cell_corner(frac_x, frac_y)]
                                });
                                Some(TextureWeights::blend_two(a, b, (1.0 - alpha).clamp(0.0, 1.0)))
                            }
                            (Some(id), _) | (_, Some(id)) => Some(TextureWeights::single(id)),
                            (None, None) => None,
                        }
                    });

                    // The authored result supersedes rule weights. Generate those
                    // only for fallback vertices or when requested by the debug trace.
                    let blended = match authored {
                        Some(weights) if !self.texture_system.blend_debug_enabled() => {
                            self.texture_system.note_blend_operation();
                            weights
                        }
                        authored => {
                            let normal_vec =
                                Vec3::new(vertex.normal[0], vertex.normal[1], vertex.normal[2]);
                            let mut normal = if normal_vec.length_squared() > f32::EPSILON {
                                normal_vec.normalize()
                            } else {
                                Vec3::Y
                            };
                            if !normal.y.is_finite() {
                                normal = Vec3::Y;
                            }

                            let height = position.y;
                            let slope = normal.dot(Vec3::Y).clamp(-1.0, 1.0).acos();
                            let base_weights = self.texture_system.generate_texture_weights(
                                height,
                                slope,
                                vertex.tex_coords,
                                &self.texture_rules,
                            );
                            authored.unwrap_or_else(|| {
                                self.texture_system.blend_textures_at_position(
                                    position,
                                    height,
                                    normal,
                                    vertex.tex_coords,
                                    &base_weights,
                                    &self.texture_rules,
                                )
                            })
                        }
                    };

                    vertex_weights.push(blended);
                }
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

                // Bound slot per weight. The fragment shader reads the slots
                // flat, so every corner of a cell gets the same slot set (the
                // union over the cell, strongest four, sorted by slot) and its
                // own weight for each slot.
                let mut group_start = 0;
                while group_start < gpu_vertices.len() {
                    let batch = batch_for_vertex[group_start];
                    let mut group_end = group_start + 1;
                    while group_end < gpu_vertices.len()
                        && cell_centers[group_end] == cell_centers[group_start]
                        && batch_for_vertex[group_end] == batch
                    {
                        group_end += 1;
                    }
                    pack_terrain_blend_weights(
                        &vertex_weights[group_start..group_end],
                        &materials[batch].3,
                        &mut gpu_vertices[group_start..group_end],
                    );
                    group_start = group_end;
                }

                for (vert_index, vertex) in gpu_vertices.iter_mut().enumerate() {
                    let batch = batch_for_vertex[vert_index];
                    let slots = &materials[batch].3;
                    if let Some(hm) = self.height_map.as_ref() {
                        (vertex.meadow_edge, vertex.surface_cover) = surface_corner(hm, &self.source_surfaces, &self.source_tiles, vertex.position);
                        vertex.tex_coords = cell_class_uv(
                            hm,
                            &self.source_tile_classes,
                            cell_centers[vert_index],
                            [vertex.position[0], vertex.position[2]],
                        );
                        if let Some((base_slot, blend_slot, alpha, blend_uv)) =
                            authored_blend_vertex(
                                hm,
                                &bound_materials[batch],
                                slots,
                                cell_centers[vert_index],
                                [vertex.position[0], vertex.position[2]],
                            )
                        {
                            vertex.blend_indices = [base_slot, blend_slot, 0, 0];
                            vertex.blend_weights = [1.0 - alpha, alpha, 0.0, 0.0];
                            vertex.blend_tex_coords = blend_uv;
                            vertex.blend_texture_slot = 1;
                        }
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

                vertices_uploaded += gpu_vertices.len();
                let vertex_bytes: &[u8] = cast_slice(&gpu_vertices);
                let index_bytes: &[u8] = cast_slice(&chunk_indices);
                // A remesh of the same chunk almost always keeps its exact
                // vertex/index counts (cell expansion is geometry-stable), so
                // the existing GPU buffers are refilled in place like
                // doTheDynamicLight relocks its VB — zero buffer churn.
                let reused = self.chunk_meshes.remove(&chunk_id).and_then(|old| {
                    (old.vertex_buffer.size() >= vertex_bytes.len() as u64
                        && old.index_buffer.size() >= index_bytes.len() as u64)
                        .then_some((old.vertex_buffer, old.index_buffer))
                });
                let (vertex_buffer, index_buffer) = match reused {
                    Some((vertices, indices)) => {
                        queue.write_buffer(&vertices, 0, vertex_bytes);
                        queue.write_buffer(&indices, 0, index_bytes);
                        (vertices, indices)
                    }
                    None => (
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some(&format!("Terrain Chunk {} Vertex Buffer", chunk_id)),
                            contents: vertex_bytes,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        }),
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some(&format!("Terrain Chunk {} Index Buffer", chunk_id)),
                            contents: index_bytes,
                            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                        }),
                    ),
                };
                let mut batches = Vec::with_capacity(materials.len());
                for (start, end, ids, slots) in &materials {
                    let binding = self.prepare_chunk_texture_binding(
                        chunk_id, ids, slots, device.as_ref(), queue.as_ref(),
                    )?;
                    let indices = if cells_expanded {
                        (*start as u32 * 6)..(*end as u32 * 6)
                    } else {
                        0..chunk_indices.len() as u32
                    };
                    batches.push(GpuTerrainBatch { indices, bind_group: binding.bind_group });
                }

                self.chunk_meshes.insert(
                    chunk_id,
                    GpuChunkMesh {
                        meadow: meadow_buffer(&device, &gpu_vertices, &chunk_indices, &static_colors),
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
                indices_uploaded += chunk_indices.len();
            }
        }

        self.chunk_meshes
            .retain(|id, _| self.chunk_manager.has_chunk(*id));

        self.chunk_texture_bindings
            .retain(|id, _| self.chunk_manager.has_chunk(*id));

        // The extra-blend overlay depends on the draw window, the bound
        // classes and cell data (which bumps chunk revisions). Static-light
        // changes explicitly refresh the overlay when admitted.
        if mesh_uploads > 0 || self.extra_blend_upload_key != Some(self.extra_blend_key()) {
            self.upload_extra_blend_overlay();
        }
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
                "TerrainVisual::update_chunk_meshes breakdown: total={:?} visible={} refresh_texture_slots={} select_slots={:?} binding_updates={} binding_prep={:?} mesh_uploads={} uploaded_vertices={} uploaded_indices={} mesh_upload={:?} pending_visible={}",
                elapsed,
                visible_chunk_ids.len(),
                refresh_texture_slots,
                select_slots_elapsed,
                binding_updates,
                binding_prep_elapsed,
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
            self.extra_blend_upload_key = None;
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
        if !self.scorches_need_gpu_rebuild() {
            return;
        }
        let Some(height_map) = self.height_map.as_ref() else {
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
        self.record_chunk_draws_impl(pass, true, true);
    }

    /// Main completes the waypoint overlay after shroud and before the bibs.
    pub fn record_chunk_draws_before_bibs(&self, pass: &mut RenderPass<'_>) {
        self.record_chunk_draws_impl(pass, false, true);
    }

    pub fn record_native_terrain_ground(&self, pass: &mut RenderPass<'_>, inline_bibs: bool) {
        self.record_chunk_draws_impl(pass, inline_bibs, false);
    }

    fn record_chunk_draws_impl(
        &self,
        pass: &mut RenderPass<'_>,
        inline_bibs: bool,
        inline_trees: bool,
    ) {
        if !self.enabled {
            return;
        }

        self.record_skybox_background_draw(pass);

        if let Some(pipeline) = &self.terrain_pipeline {
            pass.set_pipeline(pipeline);
            if let Some(camera_bg) = &self.terrain_camera_bind_group {
                pass.set_bind_group(0, camera_bg, &[]);
            }
            if let Some(memory) = self.ground_memory_binding() {
                pass.set_bind_group(2, memory, &[]);
            }

            // Residency includes the camera fringe for streaming. Submit only
            // meshes that can contribute to this view, including their blades.
            let mut draw_ids = self.chunk_ids_for_gpu_draw();
            let camera = self.terrain_uniforms_uploaded.as_ref()
                .map(|u| Mat4::from_cols_array_2d(&u.view_proj));
            draw_ids.retain(|id| self.chunk_meshes.get(id).is_some_and(|mesh| {
                match (&mesh.light_bounds, &camera) {
                    (Some(bounds), Some(vp)) => bounds.intersects_camera(vp),
                    _ => true,
                }
            }));
            let mut bound = None;
            for chunk_id in &draw_ids {
                let mesh = &self.chunk_meshes[chunk_id];

                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                for batch in &mesh.batches {
                    if bound != Some(&batch.bind_group) {
                        pass.set_bind_group(1, &batch.bind_group, &[]);
                        bound = Some(&batch.bind_group);
                    }
                    pass.draw_indexed(batch.indices.clone(), 0, 0..1);
                }
            }
            if self.surface_detail_enabled() && let Some(pipeline) = &self.meadow_pipeline {
                pass.set_pipeline(pipeline);
                if let Some(memory) = self.ground_memory_binding() {
                    pass.set_bind_group(2, memory, &[]);
                }
                for id in draw_ids {
                    if let Some((buffer, count)) = self.chunk_meshes.get(&id).and_then(|m| m.meadow.as_ref()) {
                        pass.set_vertex_buffer(0, buffer.slice(..));
                        pass.draw(0..36, 0..*count);
                    }
                }
            }
        }
        // HeightMap.cpp draws feathered shorelines before the 3-way overlay.
        self.record_shoreline_draws(pass);
        self.record_extra_blend_pass(pass);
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
            for mesh in self
                .road_meshes
                .iter()
                .map(|mesh| &mesh.draw)
                .chain(&self.bridge_meshes) {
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
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, camera_bg, &[]);
            pass.set_bind_group(1, scorch_bg, &[]);
            for mesh in &self.scorch_meshes {
                pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                pass.set_index_buffer(mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.index_count, 0, 0..1);
            }
        }
    }
}
