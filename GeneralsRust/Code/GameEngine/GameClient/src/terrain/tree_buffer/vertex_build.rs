impl W3DTreeBuffer {
    /// C++ `W3DTreeBuffer::loadTreesInVertexAndIndexBuffers`.
    ///
    /// Fills the CPU VB/IB with `doLighting` on every vertex when `doVertexLighting`
    /// is true (live C++ path; POINT dynamic lights stay `#if 0`).
    pub fn load_trees_in_vertex_and_index_buffers(&mut self, object_lighting: &[TreeObjectLight]) {
        let stand = &mut *self.stand;
        if !self.initialized {
            return;
        }
        if !stand.anything_changed {
            return;
        }
        stand.anything_changed = false;

        self.cpu_vertices.clear();
        self.cpu_indices.clear();
        self.cur_num_tree_vertices = [0; MAX_BUFFERS];
        self.cur_num_tree_indices = [0; MAX_BUFFERS];

        let tex_w = self.texture_width.max(1) as f32;
        let tex_h = self.texture_height.max(1) as f32;
        let visible = self.visible_trees.as_deref();
        let num_trees = visible.map_or(stand.trees.len(), <[usize]>::len);
        let mut slot = 0usize;
        let enhanced = stand.last_motion_frame.is_some();
        // Reserve all authored meshes first. In a dense stand, detail may
        // consume spare capacity but can never evict a later tree.
        let mut spare_vertices = MAX_TREE_VERTEX - 3;
        let mut spare_indices = MAX_TREE_INDEX - 7;
        if enhanced {
            for i in 0..num_trees {
                let tree = &mut stand.trees[visible.map_or(i, |indices| indices[i])];
                tree.buffer_ndx = -1;
                if tree.visible
                    && let Some(src) = self.geometry.get(tree.tree_type as usize)
                        .filter(|info| !(self.grown && info.species.is_some()))
                        .and_then(|info| info.mesh.as_ref())
                {
                    spare_vertices = spare_vertices.saturating_sub(src.positions.len());
                    spare_indices = spare_indices.saturating_sub(3 * src.polygons.len());
                }
            }
        }

        for b_ndx in 0..MAX_BUFFERS {
            self.cur_num_tree_vertices[b_ndx] = 0;
            self.cur_num_tree_indices[b_ndx] = 0;
            if slot >= num_trees {
                break;
            }

            while slot < num_trees {
                let cur_tree = visible.map_or(slot, |indices| indices[slot]);
                let type_idx = stand.trees[cur_tree].tree_type;
                if type_idx < 0 {
                    slot += 1;
                    continue;
                }
                if !stand.trees[cur_tree].visible {
                    slot += 1;
                    continue;
                }
                let type_idx = type_idx as usize;
                let Some(tree_type) = stand.tree_types.get(type_idx) else {
                    slot += 1;
                    continue;
                };
                let geometry = &self.geometry[type_idx];
                if self.grown && geometry.species.is_some() {
                    slot += 1;
                    continue;
                }
                let detailed = enhanced && geometry.crown.as_ref().is_some_and(|crown| {
                    let Some(base) = &geometry.mesh else { return false };
                    let extra_v = crown.mesh.positions.len() - base.positions.len();
                    let extra_i = 3 * (crown.mesh.polygons.len() - base.polygons.len());
                    if extra_v > spare_vertices || extra_i > spare_indices { return false; }
                    spare_vertices -= extra_v;
                    spare_indices -= extra_i;
                    true
                });
                stand.trees[cur_tree].detailed = detailed;
                let Some((mesh, tips)) = geometry.draw_mesh(detailed) else {
                    slot += 1;
                    continue;
                };

                let the_sin = stand.trees[cur_tree].sin;
                let the_cos = stand.trees[cur_tree].cos;
                let tile_width = tree_type.tile_width;
                let half_tile = tree_type.half_tile;
                let texture_origin = tree_type.texture_origin;
                let darkening = tree_type.data.darkening;
                let emissive = mesh.emissive;
                let num_vertex = mesh.positions.len();
                let num_index = mesh.polygons.len();

                if self.cur_num_tree_vertices[b_ndx] as usize + num_vertex + 2 >= MAX_TREE_VERTEX {
                    break;
                }
                if self.cur_num_tree_indices[b_ndx] as usize + 3 * num_index + 6 >= MAX_TREE_INDEX {
                    break;
                }

                let mut do_vertex_lighting = true;
                let mut shared_diffuse = 0u32;
                let root = stand.trees[cur_tree].location;
                let tint = if enhanced {
                    // Stable per stand and per tree. Never consume simulation RNG.
                    (root.x * 0.071 + root.y * 0.053).sin() * 0.045
                        + (root.x * 1.731 - root.y * 2.173).sin() * 0.032
                } else { 0. };
                if mesh.normals.is_none() && !enhanced {
                    do_vertex_lighting = false;
                    shared_diffuse =
                        do_lighting([0.0, 0.0, 1.0], object_lighting, emissive, 0xFFFF_FFFF, 1.0);
                }

                let start_vertex = self.cur_num_tree_vertices[b_ndx];
                stand.trees[cur_tree].first_index = start_vertex;
                stand.trees[cur_tree].buffer_ndx = b_ndx as i32;

                let mut u_scale = tile_width as f32 * TILE_PIXEL_EXTENT as f32 / tex_w;
                let mut v_scale = tile_width as f32 * TILE_PIXEL_EXTENT as f32 / tex_h;
                let u_offset = texture_origin.0 as f32 / tex_w;
                let mut v_offset = texture_origin.1 as f32 / tex_h;
                if half_tile {
                    u_scale *= 0.5;
                    v_scale *= 0.5;
                    v_offset += (TILE_PIXEL_EXTENT as f32 / 2.0) / tex_h;
                }

                let shape = crown_shape(&stand.trees[cur_tree]);
                let push_aside = stand.trees[cur_tree].parted();
                let sway_type = stand.trees[cur_tree].sway_type as f32;

                for i in 0..num_vertex {
                    if self.cur_num_tree_vertices[b_ndx] as usize >= MAX_TREE_VERTEX {
                        break;
                    }
                    let uv = mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                    let mut u = uv[0];
                    let mut v = uv[1];
                    if u > 1.0 {
                        u = 1.0;
                    }
                    if u < 0.0 {
                        u = 0.0;
                    }
                    if v > 1.0 {
                        v = 1.0;
                    }
                    if v < 0.0 {
                        v = 0.0;
                    }

                    let p = mesh.positions[i];
                    let (v_loc, fall, scorch) = posed_branch(
                        &stand.trees[cur_tree], tree_type, p, tips.get(i).copied().unwrap_or(0.), shape, enhanced,
                    );

                    let diffuse = if do_vertex_lighting {
                        let mut normal = [0.0, 0.0, 1.0];
                        if let Some(normals) = mesh.normals.as_ref() {
                            if let Some(n) = normals.get(i) {
                                normal = [
                                    n[0] * the_cos - n[1] * the_sin,
                                    n[1] * the_cos + n[0] * the_sin,
                                    n[2],
                                ];
                            }
                        }
                        if enhanced {
                            // Light the crown as a volume. Flat crossed leaf cards
                            // otherwise alternate between dark and bright planes.
                            let extent = tree_type.bounds.radius.max(0.01);
                            let offset = (Vec3::from_array(p) - tree_type.bounds.center) / extent;
                            let outward = Vec3::new(
                                offset.x * the_cos - offset.y * the_sin,
                                offset.y * the_cos + offset.x * the_sin,
                                0.45 + offset.z * 0.75,
                            ).normalize_or_zero();
                            let weight = ((fall[1] - 0.12) * 3.0).clamp(0., 1.) * 0.81;
                            normal = Vec3::from_array(normal).lerp(outward, weight)
                                .normalize_or_zero().to_array();
                        }
                        let vertex_diffuse = mesh
                            .colors
                            .as_ref()
                            .and_then(|colors| colors.get(i).copied())
                            .unwrap_or(0xFFFF_FFFF);
                        let color = do_lighting(normal, object_lighting, emissive, vertex_diffuse, 1.0);
                        if enhanced {
                            let [b, g, r, a] = color.to_le_bytes();
                            let warmth = tint * fall[1];
                            u32::from_le_bytes([
                                (b as f32 * (1. - warmth)) as u8, g,
                                (r as f32 * (1. + warmth)) as u8, a,
                            ])
                        } else { color }
                    } else {
                        shared_diffuse
                    };

                    self.cpu_vertices.push(TreeVertexXyznduv1 {
                        fall,
                        scorch,
                        x: v_loc.x,
                        y: v_loc.y,
                        z: v_loc.z,
                        nx: sway_type,
                        ny: 1.0 - darkening * push_aside,
                        nz: stand.trees[cur_tree].location.z,
                        diffuse,
                        u1: u * u_scale + u_offset,
                        v1: v * v_scale + v_offset,
                    });
                    self.cur_num_tree_vertices[b_ndx] += 1;
                }

                for poly in &mesh.polygons {
                    if self.cur_num_tree_indices[b_ndx] + 4 > MAX_TREE_INDEX as i32 {
                        break;
                    }
                    self.cpu_indices.push(start_vertex as u16 + poly[0]);
                    self.cpu_indices.push(start_vertex as u16 + poly[1]);
                    self.cpu_indices.push(start_vertex as u16 + poly[2]);
                    self.cur_num_tree_indices[b_ndx] += 3;
                }

                slot += 1;
            }
        }
    }

    fn refresh_tree_texture_sources(
        &mut self,
        read_virtual_file: &mut impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let mut textures = HashMap::new();
        let mut images = Vec::new();
        for tree in &self.stand.tree_types {
            let name = tree.data.texture_name.as_str();
            if name.is_empty() {
                continue;
            }
            // An absent texture is shared by all tree types using its name
            // just like a successfully decoded texture.
            if let std::collections::hash_map::Entry::Vacant(entry) =
                textures.entry(name.to_ascii_lowercase())
            {
                let source = load_tree_texture_source(name, read_virtual_file);
                if let Some((header, _)) = &source {
                    images.push(TreeTileImageSpec {
                        texture_name: name.to_owned(),
                        header: *header,
                    });
                } else {
                    log::warn!("Tree texture '{name}' is missing or invalid");
                }
                entry.insert(source);
            }
        }
        self.update_texture(&images);
        for tree in &self.stand.tree_types {
            if tree.num_tiles == 0 {
                continue;
            }
            let Some(Some((_, tiles))) = textures.remove(&tree.data.texture_name.to_ascii_lowercase())
            else {
                continue;
            };
            let start = tree.first_tile as usize;
            let end = start + tree.num_tiles as usize;
            for (destination, tile) in self.source_tiles[start..end].iter_mut().zip(tiles) {
                *destination = tile;
            }
        }
    }

    /// Update the admitted mover ranges using C++ `updateVertexBuffer`.
    pub(super) fn update_moving_tree_vertex_ranges(&mut self) -> Vec<TreeVertexRangeUpdate> {
        // Draw preparation may run repeatedly or be abandoned. Only consume
        // the stand's dirty poses when building the actual GPU update.
        let pending = &mut self.pending_vertex_update_trees;
        pending.extend_from_slice(&self.stand.pending_poses);
        if !pending.is_sorted() {
            pending.sort_unstable();
        }
        pending.dedup();
        let mut updates = Vec::with_capacity(pending.len());
        for pending_index in 0..self.pending_vertex_update_trees.len() {
            let tree_index = self.pending_vertex_update_trees[pending_index];
            let Some(tree) = self.stand.trees.get(tree_index) else {
                continue;
            };
            if tree.tree_type < 0 || !tree.visible || tree.buffer_ndx < 0 {
                continue;
            }
            let Some(tree_type) = self.stand.tree_types.get(tree.tree_type as usize) else {
                continue;
            };
            let Some((mesh, tips)) = self.geometry[tree.tree_type as usize].draw_mesh(tree.detailed) else {
                continue;
            };
            let first_vertex = tree.first_index as usize;
            let Some(end_vertex) = first_vertex.checked_add(mesh.positions.len()) else {
                continue;
            };
            if end_vertex > self.cpu_vertices.len() {
                continue;
            }
            // A queued branch can reach rest during the last pass. Enhanced
            // must upload that last pose or it snaps back on the next recull.
            if self.stand.last_motion_frame.is_none()
                && tree.topple_state == W3DToppleState::Upright && tree.push_aside_delta == 0.0
            {
                continue;
            }
            // Uploading an observed pose does not dirty the following draw.
            let darkening = 1.0 - tree_type.data.darkening * tree.parted();
            let shape = crown_shape(tree);
            let dynamic_vertices = self.cpu_vertices[first_vertex..end_vertex]
                .iter_mut()
                .zip(&mesh.positions)
                .enumerate()
                .map(|(i, (vertex, &position))| {
                    let (position, fall, scorch) = posed_branch(
                        tree, tree_type, position, tips.get(i).copied().unwrap_or(0.), shape,
                        self.stand.last_motion_frame.is_some(),
                    );
                    vertex.fall = fall;
                    vertex.scorch = scorch;
                    vertex.x = position.x;
                    vertex.y = position.y;
                    vertex.z = position.z;
                    vertex.ny = darkening;
                    TreeGpuVertexDynamic {
                        fall,
                        scorch: vertex.scorch,
                        position: [position.x, position.z, position.y],
                        darkening,
                    }
                })
                .collect();
            updates.push(TreeVertexRangeUpdate { first_vertex, dynamic_vertices });
        }
        self.discard_pending_vertex_updates();
        updates
    }

    /// C++ `drawTrees` VB fill: cull then `loadTreesInVertexAndIndexBuffers`.
    /// Called on every TerrainVisual draw/update so the wgpu upload sees lit verts.
    pub fn draw_trees_fill_vertex_buffer(
        &mut self,
        object_lighting: &[TreeObjectLight],
        camera_look_at: Vec3,
        is_visible: impl FnMut(&TreeSphere) -> bool,
    ) -> (&[TreeVertexXyznduv1], &[u16]) {
        self.cull_trees(camera_look_at, is_visible);
        if self.cpu_vertices.is_empty() && self.stand.trees.iter().any(|tree| tree.tree_type >= 0) {
            self.stand.anything_changed = true;
        }
        self.load_trees_in_vertex_and_index_buffers(object_lighting);
        (&self.cpu_vertices, &self.cpu_indices)
    }

    fn scaled_bounds(&self, tree_type: usize, location: Vec3, scale: f32) -> TreeSphere {
        let base = self.stand.tree_types[tree_type].bounds;
        TreeSphere {
            center: base.center * scale + location,
            radius: base.radius * scale,
        }
    }
}

impl TreeStand {
    fn apply_toppling_force_by_index(
        &mut self,
        index: usize,
        direction: Vec3,
        speed: f32,
        options: u32,
    ) -> bool {
        if self.trees[index].topple_state != W3DToppleState::Upright {
            return false;
        }
        if let Some(event) = self.prepare_toppling_force_by_index(index, direction, speed, options)
        {
            self.pending_fx_events.push(event);
            self.any_push_changed = true;
            self.trees[index].matrix = Mat4::from_translation(self.trees[index].location);
        }
        true
    }
    fn prepare_toppling_force_by_index(
        &mut self,
        index: usize,
        topple_direction: Vec3,
        mut topple_speed: f32,
        options: u32,
    ) -> Option<TreeFxEvent> {
        if self.trees[index].topple_state != W3DToppleState::Upright {
            return None;
        }
        // Burnt right through, there is no trunk left to swing on a hinge.
        if self.trees[index].foliage.charred >= 1. {
            self.scatter_ash(index, topple_direction.truncate());
            return None;
        }
        let tree_type = self.trees[index].tree_type as usize;
        let data = &self.tree_types[tree_type].data;
        if topple_speed < data.minimum_topple_speed {
            topple_speed = data.minimum_topple_speed;
        }
        let mut direction = topple_direction.normalize_or_zero();
        let enhanced = self.simulation_frame.is_some();
        if enhanced {
            // No two root plates are alike. Neighbours never fall in step.
            let at = self.trees[index].location;
            let lean = (at.x * 0.731 + at.y * 1.913).sin();
            direction = Vec2::from_angle(0.21 * lean).rotate(direction.truncate()).extend(direction.z);
        }
        self.trees[index].topple_direction = direction;
        self.trees[index].angular_accumulation = 0.0;
        self.trees[index].angular_velocity = topple_speed * data.initial_velocity_percent;
        self.trees[index].angular_acceleration = topple_speed * data.initial_accel_percent;
        if enhanced && data.do_topple {
            self.trees[index].angular_velocity = generals_sim::body::column::sever(topple_speed);
        }
        self.casters.pose_changed(self.trees[index].visible);
        self.trees[index].topple_state = W3DToppleState::Falling;
        self.motion_trees.insert(index);
        self.active_falls.push(index);
        self.trees[index].options = options;
        if let Some(fx_name) = data.topple_fx.clone() {
            return Some(TreeFxEvent {
                kind: TreeFxKind::Topple,
                fx_name,
                position: self.trees[index].location,
            });
        }
        self.any_push_changed = true;
        self.trees[index].matrix = Mat4::from_translation(self.trees[index].location);
        None
    }

    fn partition_min_indices(&self, pos: Vec3, radius: f32) -> (i32, i32) {
        let mut x = (pos.x - radius).clamp(self.bounds.lo.x, self.bounds.hi.x);
        let mut y = (pos.y - radius).clamp(self.bounds.lo.y, self.bounds.hi.y);
        if x.is_nan() {
            x = self.bounds.lo.x;
        }
        if y.is_nan() {
            y = self.bounds.lo.y;
        }
        (
            ((x / (self.bounds.hi.x - self.bounds.lo.x)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .floor() as i32,
            ((y / (self.bounds.hi.y - self.bounds.lo.y)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .floor() as i32,
        )
    }

    fn partition_max_indices(&self, pos: Vec3, radius: f32) -> (i32, i32) {
        let mut x = (pos.x + radius).clamp(self.bounds.lo.x, self.bounds.hi.x);
        let mut y = (pos.y + radius).clamp(self.bounds.lo.y, self.bounds.hi.y);
        if x.is_nan() {
            x = self.bounds.hi.x;
        }
        if y.is_nan() {
            y = self.bounds.hi.y;
        }
        (
            ((x / (self.bounds.hi.x - self.bounds.lo.x)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .ceil() as i32,
            ((y / (self.bounds.hi.y - self.bounds.lo.y)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .ceil() as i32,
        )
    }
}

impl W3DTreeBuffer {
    /// Leave known species to the grove. Their motion still lives here.
    pub(super) fn set_grown(&mut self, grown: bool) {
        if self.grown != grown {
            self.grown = grown;
            self.stand.anything_changed = true;
        }
    }

    pub(super) fn grown_trees(
        &self,
    ) -> impl Iterator<Item = (u32, super::grove::Species, super::grove::Stem)> + '_ {
        let visible = self.visible_trees.as_deref();
        let count = visible.map_or(self.stand.trees.len(), <[usize]>::len);
        (0..count).filter_map(move |i| {
            let tree = &self.stand.trees[visible.map_or(i, |indices| indices[i])];
            let kind = usize::try_from(tree.tree_type).ok().filter(|_| tree.visible)?;
            let geometry = self.geometry.get(kind)?;
            let species = geometry.species?;
            let size = geometry.extent * tree.scale;
            let mut stem = super::grove::Stem::new(
                &species,
                tree.location + Vec3::Z * tree.relief_sink,
                tree.sin.atan2(tree.cos),
                size.x,
                size.y,
            );
            let heat = &tree.foliage;
            stem.bend = tree.bend.to_array();
            stem.torn = heat.stripped.to_array();
            stem.scorch_from = heat.scorch_from.to_array();
            stem.charred = stem.charred.max(heat.charred);
            stem.lost = stem.lost.max(generals_sim::environment::landscape::foliage_loss(heat.charred));
            stem.burning = f32::from(heat.burning);
            stem.turn_to_ash(-heat.scorch_from, heat.ash);
            stem.sway = tree.sway_type as f32;
            if tree.topple_state != W3DToppleState::Upright {
                stem.lean = glam::Quat::from_mat4(&tree.matrix).normalize().to_array();
            }
            stem.down = f32::from(tree.topple_state == W3DToppleState::Down);
            Some((tree.drawable_id, species, stem))
        })
    }
}
