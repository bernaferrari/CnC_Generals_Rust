impl Default for TreeStand {
    fn default() -> Self {
        Self {
            area_partition: vec![END_OF_PARTITION; PARTITION_WIDTH_HEIGHT * PARTITION_WIDTH_HEIGHT],
            bounds: TreeRegion2D::default(),
            trees: Vec::new(),
            tree_types: Vec::new(),
            anything_changed: false,
            any_push_changed: false,
            last_motion_frame: None,
            simulation_frame: None,
            casters: Default::default(),
            motion_trees: Default::default(),
            active_falls: Vec::new(),
            heated_trees: Default::default(),
            scattered: Vec::new(),
            max_crown: 0.,
            pending_poses: Vec::new(),
            pending_fx_events: Vec::new(),
        }
    }
}

impl TreeStand {
    pub fn trees(&self) -> &[TreeEntry] {
        &self.trees
    }
}

impl Default for W3DTreeBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl W3DTreeBuffer {
    pub fn new() -> Self {
        let mut buffer = Self {
            stand: Default::default(),
            geometry: Vec::new(),
            pending_vertex_update_trees: Vec::new(),
            update_all_keys: false,
            initialized: false,
            is_terrain_pass: false,
            need_to_update_texture: false,
            num_tiles: 0,
            camera_look_at_vector: Vec3::ZERO,
            native_view: None,
            sway_offsets: [Vec3::ZERO; NUM_SWAY_ENTRIES],
            cur_sway_version: -1,
            last_sway_frame: None,
            visible_trees: Some(Vec::new()),
            sampled_relief: None,
            cur_sway_offset: [0.0; MAX_SWAY_TYPES],
            cur_sway_step: [0.0; MAX_SWAY_TYPES],
            cur_sway_factor: [0.0; MAX_SWAY_TYPES],
            cur_num_tree_vertices: [0; MAX_BUFFERS],
            cur_num_tree_indices: [0; MAX_BUFFERS],
            texture_width: TILE_PIXEL_EXTENT,
            texture_height: TILE_PIXEL_EXTENT,
            cpu_vertices: Vec::new(),
            cpu_indices: Vec::new(),
            tile_locations: Vec::new(),
            source_tiles: Vec::new(),
            atlas_mips: Vec::new(),
            atlas_lod: 0,
            cpu_draw_generation: 0,
            grown: false,
            birth: TreeBufferBirth::default(),
        };
        buffer.clear_all_trees();
        buffer.initialized = true;
        buffer.cur_sway_version = -1;
        buffer
    }

    pub fn cur_sway_version(&self) -> i32 {
        self.cur_sway_version
    }

    pub fn trees(&self) -> &[TreeEntry] {
        &self.stand.trees
    }

    pub fn tree_mut(&mut self, index: usize) -> Option<&mut TreeEntry> {
        let stand = &mut *self.stand;
        let tree = stand.trees.get_mut(index)?;
        // A raw edit may change either visibility or motion. Reclassify on
        // the next walk, including externally restored poses.
        stand.casters.changed();
        self.visible_trees = None;
        self.sampled_relief = None;
        stand.motion_trees.insert(index);
        Some(tree)
    }

    pub fn tree_types(&self) -> &[TreeTypeInfo] {
        &self.stand.tree_types
    }

    pub(super) fn caster_stamp(&self) -> (&std::sync::Arc<()>, u64) {
        (&self.birth.0, self.stand.casters.0)
    }

    /// The authored casters in admission order, after view cull and before
    /// toppling/sinking. The caller owns decal readiness and display policy.
    pub fn visible_decal_casters(&self) -> impl Iterator<Item = TreeDecalCaster> + '_ {
        self.posed_decal_casters(false).map(|(caster, _)| caster)
    }

    /// The crown follows the same root-relative basis as the drawn vertices.
    /// Return the local up axis in source (Z-up) coordinates.
    pub(super) fn posed_decal_casters(
        &self,
        enhanced: bool,
    ) -> impl Iterator<Item = (TreeDecalCaster, Vec3)> + '_ {
        let visible = self.visible_trees.as_deref();
        let count = visible.map_or(self.stand.trees.len(), <[usize]>::len);
        (0..count).filter_map(move |i| {
            let tree = &self.stand.trees[visible.map_or(i, |indices| indices[i])];
            if !tree.visible || tree.foliage.ash > 0.6 {
                return None;
            }
            let tree_type = self.stand.tree_types.get(usize::try_from(tree.tree_type).ok()?)?;
            // Many map trees opt out of the old circular blob. Enhanced
            // projects the actual stem, including the resting pose.
            if !tree_type.do_shadow && !(enhanced && tree_type.data.do_topple) {
                return None;
            }
            let tilted = matches!(tree.topple_state, W3DToppleState::Falling | W3DToppleState::Down)
                || (enhanced && tree.topple_state == W3DToppleState::Fogged);
            if tilted && !enhanced {
                return None;
            }
            let mut height = (tree.bounds.center.z - tree.location.z + tree.bounds.radius).max(0.);
            let axis = if tilted {
                let data = &tree_type.data;
                if tree.topple_state == W3DToppleState::Down && data.kill_when_toppled {
                    let remaining = tree.sink_frames_left.min(data.sink_frames) as f32
                        / data.sink_frames.max(1) as f32;
                    height = (height - (1. - remaining) * data.sink_distance) * remaining;
                    if height < 1. {
                        return None;
                    }
                }
                tree.matrix.z_axis.truncate()
            } else {
                Vec3::Z
            };
            Some((TreeDecalCaster {
                drawable_id: tree.drawable_id,
                position: tree.location,
                height,
                signed_size: Vec2::new(tree_type.shadow_size, -tree_type.shadow_size),
            }, axis))
        })
    }

    pub fn area_partition(&self) -> &[i16] {
        &self.stand.area_partition
    }

    pub fn bounds(&self) -> TreeRegion2D {
        self.stand.bounds
    }

    pub fn anything_changed(&self) -> bool {
        self.stand.anything_changed
    }

    /// Force `loadTreesInVertexAndIndexBuffers` to run. Used when the GPU
    /// mesh cache is empty after a prior empty fill consumed `anything_changed`.
    pub fn force_vertex_rebuild(&mut self) {
        self.stand.anything_changed = true;
    }

    pub fn any_push_changed(&self) -> bool {
        self.stand.any_push_changed
    }

    pub fn take_any_push_changed(&mut self) -> bool {
        let changed = self.stand.any_push_changed;
        self.stand.any_push_changed = false;
        changed
    }

    /// A field revision is only unique inside its world. New arrivals in the
    /// camera margin are sampled before their first mesh upload, even if the
    /// crater that affected them has long since stopped changing.
    pub fn sync_visible_relief(
        &mut self,
        field: Option<&generals_sim::environment::EnvironmentField>,
    ) {
        let stand = &mut *self.stand;
        let field = field.filter(|g| !g.relief().is_empty());
        let source = field.map(|g| g.revision_source());
        let revision = field.map_or(0, |g| g.relief().revision());
        if let Some((previous, old)) = &self.sampled_relief {
            let same = match (previous, source) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            if same && *old == revision {
                return;
            }
        }
        let visible = self.visible_trees.as_deref();
        let count = visible.map_or(stand.trees.len(), <[usize]>::len);
        for i in 0..count {
            let index = visible.map_or(i, |list| list[i]);
            let tree = &mut stand.trees[index];
            if tree.visible && tree.tree_type >= 0 {
                let sink = field.map_or(0., |g| g.relief().sink_at(tree.location.truncate()));
                if Self::settle_root(tree, sink) {
                    stand.casters.changed();
                    if stand.last_motion_frame.is_some() && tree.buffer_ndx >= 0 {
                        if stand.simulation_frame.is_some() {
                            tree.mark_pose(index, &mut stand.pending_poses);
                        } else {
                            self.pending_vertex_update_trees.push(index);
                        }
                        stand.any_push_changed = true;
                    } else {
                        stand.anything_changed = true;
                    }
                }
            }
        }
        self.sampled_relief = Some((source.cloned(), revision));
    }

    fn settle_root(tree: &mut TreeEntry, sink: f32) -> bool {
        let next = if sink.is_finite() { sink.min(0.) } else { 0. };
        if (next - tree.relief_sink).abs() > 0.02 || (next == 0.) != (tree.relief_sink == 0.) {
            tree.relief_sink = next;
            return true;
        }
        false
    }

    /// Enhanced: rest each tree on the terrain's relief sink at its root
    /// (`sink` maps the C++ ground plane to the drop; `None` in Classic).
    /// Rebuilds the vertices only when some tree visibly moved.
    pub fn settle_on_relief(&mut self, sink: Option<&dyn Fn(Vec2) -> f32>) {
        let stand = &mut *self.stand;
        self.sampled_relief = None;
        for tree in stand.trees.iter_mut().filter(|t| t.tree_type >= 0) {
            let next = sink.map_or(0., |sink| sink(tree.location.truncate()));
            if Self::settle_root(tree, next) {
                stand.casters.changed();
                stand.anything_changed = true;
            }
        }
    }

    pub(super) fn fit_crowns(&mut self, walls: &[generals_sim::airflow::AirObstacle]) {
        use glam::Vec3Swizzles;
        let mut changed = false;
        for tree in &mut self.stand.trees {
            if tree.tree_type < 0 || tree.topple_state != W3DToppleState::Upright { continue; }
            let mut limits = [Vec4::ZERO; 2];
            let reach = tree.bounds.radius + 1.;
            let root = tree.location;
            for wall in walls {
                let top = wall.center.y + wall.half.y - root.z;
                let delta = wall.center.xz() - root.xy();
                if top <= 0. || delta.abs().max_element() > reach + wall.half.x + wall.half.z
                    || wall.center.y - wall.half.y > tree.bounds.center.z + tree.bounds.radius {
                    continue;
                }
                let nearest = if wall.round {
                    delta - delta.normalize_or_zero() * wall.half.x
                } else {
                    let x = wall.axis;
                    let y = x.perp();
                    delta - x * delta.dot(x).clamp(-wall.half.x, wall.half.x)
                        - y * delta.dot(y).clamp(-wall.half.z, wall.half.z)
                };
                let distance = nearest.length();
                if distance <= 0.01 || distance >= reach { continue; }
                let normal = nearest / distance;
                let plane = Vec4::new(normal.x, normal.y, distance, top);
                if limits[0].z == 0. || distance < limits[0].z {
                    limits[1] = limits[0];
                    limits[0] = plane;
                } else if limits[1].z == 0. || distance < limits[1].z {
                    limits[1] = plane;
                }
            }
            if limits != tree.crown_limits {
                tree.crown_limits = limits;
                changed = true;
            }
        }
        if changed { self.force_vertex_rebuild(); }
    }

    fn queue_tree_vertex_update(&mut self, tree_index: usize) {
        self.pending_vertex_update_trees.push(tree_index);
    }

    pub(super) fn discard_pending_vertex_updates(&mut self) {
        let stand = &mut *self.stand;
        self.pending_vertex_update_trees.clear();
        for index in stand.pending_poses.drain(..) {
            stand.trees[index].pose_pending = false;
        }
    }

    pub fn update_all_keys(&self) -> bool {
        self.update_all_keys
    }

    pub fn camera_look_at_vector(&self) -> Vec3 {
        self.camera_look_at_vector
    }

    pub fn need_to_update_texture(&self) -> bool {
        self.need_to_update_texture
    }

    pub fn pending_fx_events(&self) -> &[TreeFxEvent] {
        &self.stand.pending_fx_events
    }

    pub fn take_pending_fx_events(&mut self) -> Vec<TreeFxEvent> {
        std::mem::take(&mut self.stand.pending_fx_events)
    }

    /// Only events appended by the current bounded terrain operation cross
    /// its callback boundary. Older Draw/Bounce work is never stolen here.
    pub fn take_pending_fx_events_since(&mut self, start: usize) -> Vec<TreeFxEvent> {
        assert!(
            start <= self.stand.pending_fx_events.len(),
            "tree FX receipt belongs to current buffer operation"
        );
        self.stand.pending_fx_events.split_off(start)
    }

    pub fn set_texture_atlas_size(&mut self, width: i32, height: i32) {
        self.texture_width = width.max(1);
        self.texture_height = height.max(1);
        self.stand.anything_changed = true;
    }

    pub fn texture_size(&self) -> (i32, i32) {
        (self.texture_width, self.texture_height)
    }

    pub fn num_tiles(&self) -> i32 {
        self.num_tiles
    }

    pub fn tile_location_in_texture(&self, ndx: usize) -> Option<(i32, i32)> {
        self.tile_locations.get(ndx).copied()
    }

    /// C++ `W3DTreeBuffer::updateTexture` (countTiles + availableGrid pack).
    ///
    /// `images` stand in for TGA open+header; missing names match C++ "file not found".
    pub fn update_texture(&mut self, images: &[TreeTileImageSpec]) {
        let previous_tiles = std::mem::take(&mut self.source_tiles);
        self.tile_locations.clear();
        self.atlas_mips.clear();
        self.num_tiles = 0;

        for i in 0..self.stand.tree_types.len() {
            self.stand.tree_types[i].num_tiles = 0;
            let texture_name = self.stand.tree_types[i].data.texture_name.clone();
            let Some(spec) = images
                .iter()
                .find(|image| image.texture_name.eq_ignore_ascii_case(&texture_name))
            else {
                self.stand.tree_types[i].first_tile = 0;
                self.stand.tree_types[i].tile_width = 0;
                self.stand.tree_types[i].num_tiles = 0;
                self.stand.tree_types[i].half_tile = false;
                continue;
            };

            let (mut num_tiles, half_tile) = count_tree_tiles(spec.header);
            let width = square_width_from_tile_count(num_tiles);
            if width > 0 {
                num_tiles = width * width;
            }

            let mut tex_found = false;
            for j in 0..i {
                if self.stand.tree_types[j]
                    .data
                    .texture_name
                    .eq_ignore_ascii_case(&texture_name)
                {
                    self.stand.tree_types[i].first_tile = 0;
                    self.stand.tree_types[i].tile_width = width;
                    self.stand.tree_types[i].num_tiles = 0;
                    self.stand.tree_types[i].half_tile = half_tile;
                    tex_found = true;
                    break;
                }
            }
            if tex_found {
                continue;
            }

            if self.num_tiles + num_tiles <= MAX_TILES as i32 {
                self.stand.tree_types[i].first_tile = self.num_tiles;
                self.stand.tree_types[i].tile_width = width;
                self.stand.tree_types[i].num_tiles = num_tiles;
                self.stand.tree_types[i].half_tile = half_tile;
                self.num_tiles += num_tiles;
            } else {
                self.stand.tree_types[i].first_tile = 0;
                self.stand.tree_types[i].tile_width = 0;
                self.stand.tree_types[i].num_tiles = 0;
            }
        }

        let (tex_w, tex_h, overflow) = tree_atlas_pixel_size(self.num_tiles);
        self.texture_width = tex_w;
        self.texture_height = tex_h;
        if overflow {
            self.source_tiles = previous_tiles;
            self.need_to_update_texture = false;
            self.stand.anything_changed = true;
            return;
        }

        self.tile_locations = vec![(-1, -1); self.num_tiles.max(0) as usize];
        self.source_tiles = vec![Vec::new(); self.num_tiles.max(0) as usize];
        for (ndx, tile) in previous_tiles.into_iter().enumerate() {
            if ndx < self.source_tiles.len() && tile.len() == TREE_TILE_DATA_LEN {
                self.source_tiles[ndx] = tile;
            }
        }
        pack_tree_atlas(
            &mut self.stand.tree_types,
            &mut self.tile_locations,
            self.num_tiles,
        );
        self.need_to_update_texture = false;
        self.stand.anything_changed = true;
    }

    pub fn set_source_tile_bgra(&mut self, ndx: usize, bgra: &[u8]) -> bool {
        if bgra.len() != TREE_TILE_DATA_LEN {
            return false;
        }
        if ndx >= self.source_tiles.len() {
            self.source_tiles.resize(ndx + 1, Vec::new());
        }
        self.source_tiles[ndx] = bgra.to_vec();
        true
    }

    pub fn source_tile_bgra(&self, ndx: usize) -> Option<&[u8]> {
        self.source_tiles.get(ndx).map(Vec::as_slice)
    }

    /// C++ `W3DTreeTextureClass::update` + `SetLOD(textureReductionFactor)`.
    /// Returns atlas height (C++ `surface_desc.Height`).
    pub fn update_tree_texture_class(&mut self, lod: i32) -> i32 {
        let width = self.texture_width.max(1);
        let height = self.texture_height.max(1);
        let mut level0 = vec![0u8; (width as usize) * (height as usize) * TILE_BYTES_PER_PIXEL];
        for (ndx, loc) in self.tile_locations.iter().enumerate() {
            if loc.0 < 0 {
                continue;
            }
            let Some(tile) = self.source_tiles.get(ndx) else {
                continue;
            };
            if tile.len() != TREE_TILE_DATA_LEN {
                continue;
            }
            blit_tree_tile_into_atlas(&mut level0, width, tile, loc.0, loc.1);
        }
        self.atlas_mips = generate_box_mip_chain(&level0, width, height);
        self.atlas_lod = lod.clamp(0, 4);
        height
    }

    /// C++ `W3DTreeBuffer::setTextureLOD`.
    pub fn set_texture_lod(&mut self, lod: i32) {
        self.atlas_lod = lod.clamp(0, 4);
    }

    /// C++ `drawTrees` texture refresh: dirty `updateTexture` + blit/mip/SetLOD.
    ///
    /// Called from `TerrainVisual::update_tree_meshes`. Rebuilds the atlas when
    /// the pack is dirty or tiles exist with no CPU mips yet.
    pub fn sync_tree_atlas_for_draw(&mut self, lod: i32) -> i32 {
        if self.need_to_update_texture {
            self.refresh_tree_texture_sources(&mut crate::asset_file_system::read_game_fs_bytes);
        }
        let tiles_exist = self.num_tiles > 0 && !self.tile_locations.is_empty();
        if tiles_exist && self.atlas_mips.is_empty() {
            self.update_tree_texture_class(lod)
        } else {
            // C++ `drawTrees` still `SetLOD(textureReductionFactor)` every frame.
            self.set_texture_lod(lod);
            self.texture_height
        }
    }

    /// Resolve this tree buffer's dirty atlas sources with the receiving
    /// application's mounted filesystem.
    pub fn hydrate_tree_texture_sources(
        &mut self,
        mut read_virtual_file: impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        if self.need_to_update_texture {
            self.refresh_tree_texture_sources(&mut read_virtual_file);
        }
    }

    pub fn atlas_mips(&self) -> &[Vec<u8>] {
        &self.atlas_mips
    }

    pub fn atlas_lod(&self) -> i32 {
        self.atlas_lod
    }

    /// C++ `IDirect3DTexture8::SetLOD` — first mip used on GPU upload.
    pub fn atlas_upload_mip_index(&self) -> usize {
        let lod = self.atlas_lod.max(0) as usize;
        lod.min(self.atlas_mips.len().saturating_sub(1))
    }

    pub fn atlas_upload_levels(&self) -> &[Vec<u8>] {
        let start = self.atlas_upload_mip_index();
        &self.atlas_mips[start..]
    }

    pub fn tree_type_mesh(&self, index: usize) -> Option<&TreeTypeMesh> {
        self.geometry.get(index)?.mesh.as_ref()
    }

    pub fn set_tree_type_mesh(&mut self, type_index: usize, mesh: TreeTypeMesh) -> bool {
        let Some(geometry) = self.geometry.get_mut(type_index) else {
            return false;
        };
        geometry.install_mesh(mesh);
        self.stand.anything_changed = true;
        true
    }

    pub fn tree_type_mut(&mut self, type_index: usize) -> Option<&mut TreeTypeInfo> {
        self.stand.tree_types.get_mut(type_index)
    }

    pub fn cpu_vertices(&self) -> &[TreeVertexXyznduv1] {
        &self.cpu_vertices
    }

    pub fn cpu_indices(&self) -> &[u16] {
        &self.cpu_indices
    }

    pub fn cur_num_tree_vertices(&self) -> i32 {
        self.cur_num_tree_vertices[0]
    }

    pub fn cur_num_tree_indices(&self) -> i32 {
        self.cur_num_tree_indices[0]
    }

    pub fn set_bounds(&mut self, bounds: TreeRegion2D) {
        self.stand.bounds = bounds;
    }

    pub fn set_is_terrain(&mut self) {
        self.is_terrain_pass = true;
    }

    pub fn need_to_draw(&self) -> bool {
        self.is_terrain_pass
    }

    pub fn do_full_update(&mut self) {
        self.update_all_keys = true;
    }

    pub(super) fn observe_native_view(&mut self, view: Mat4, projection: Mat4, enhanced: bool) {
        if self.native_view.is_none_or(|old| {
            old.enhanced != enhanced || (enhanced && (old.view != view || old.projection != projection))
        })
            || (enhanced && self.stand.anything_changed)
        {
            self.do_full_update();
        }
        // Classic keeps the original updateCenter refresh schedule.
        self.native_view = Some(NativeTreeView { view, projection, enhanced });
    }

    pub(super) fn has_native_view(&self) -> bool {
        self.native_view.is_some()
    }

    pub(super) fn cull_pending_native_view(&mut self) {
        let Some(camera) = self.native_view else {
            return;
        };
        // C++ drawTrees culls only for a pending full view update. A late
        // registration starts invisible and waits for the next refresh.
        if !self.update_all_keys {
            return;
        }

        let inward_planes = camera.inward_planes();
        let look = -camera.view.inverse().z_axis.truncate();
        // Tree spheres and sort keys stay in source Z-up coordinates.
        self.cull_trees(Vec3::new(look.x, look.z, look.y), |sphere| {
            let center = Vec4::new(sphere.center.x, sphere.center.z, sphere.center.y, 1.0);
            // A fallen crown can be a full trunk length from its root,
            // and low sun projects an upright tree up to 1.6 heights away.
            // Keep the caster while either can still reach the viewport.
            let radius = if camera.enhanced { 3.6 * sphere.radius } else { sphere.radius };
            !inward_planes.iter().any(|plane| plane.dot(center) < -radius)
        });
    }

    pub fn cull_trees(
        &mut self,
        camera_look_at_vector: Vec3,
        mut is_visible: impl FnMut(&TreeSphere) -> bool,
    ) {
        let stand = &mut *self.stand;
        self.camera_look_at_vector = camera_look_at_vector;
        let admitted = self.visible_trees.get_or_insert_with(Vec::new);
        admitted.clear();
        for (index, tree) in stand.trees.iter_mut().enumerate() {
            let mut update_key = false;
            let visible = is_visible(&tree.bounds);
            if visible && tree.tree_type >= 0 {
                admitted.push(index);
            }
            if visible != tree.visible {
                stand.casters.changed();
                tree.visible = visible;
                stand.anything_changed = true;
                if visible {
                    self.sampled_relief = None;
                    update_key = true;
                }
            }
            if update_key || (visible && self.update_all_keys) {
                tree.sort_key = tree.location.dot(self.camera_look_at_vector);
            }
        }
        self.update_all_keys = false;
    }

    pub fn cull_trees_from_camera_transform(
        &mut self,
        camera_transform: Mat4,
        is_visible: impl FnMut(&TreeSphere) -> bool,
    ) {
        self.cull_trees(-camera_transform.z_axis.truncate(), is_visible);
    }
}
