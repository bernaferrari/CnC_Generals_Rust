/// Horizontal deflection (in fractions of the authored sway) or a hinge impulse.
pub enum CrownLoad {
    Bend(Vec2),
    Topple { direction: Vec3, speed: f32 },
}

impl CrownLoad {
    pub fn from_pressure(direction: Vec3, load: f32) -> Option<Self> {
        if load < 0.01 {
            return None;
        }
        Some(
            match generals_sim::environment::landscape::hinge_speed(load) {
                Some(speed) => Self::Topple { direction, speed },
                None => Self::Bend(direction.truncate() * load.sqrt()),
            },
        )
    }
}

impl W3DTreeBuffer {
    pub fn clear_all_trees(&mut self) {
        self.stand.casters.changed();
        self.native_view = None;
        self.cpu_draw_generation = self.cpu_draw_generation.wrapping_add(1);
        self.stand.last_motion_frame = None;
        self.stand.simulation_frame = None;
        self.stand.active_falls.clear();
        self.stand.heated_trees.clear();
        self.stand.max_crown = 0.;
        self.stand.pending_poses.clear();
        self.stand.motion_trees.clear();
        self.visible_trees.get_or_insert_with(Vec::new).clear();
        self.stand.trees.clear();
        self.stand.bounds = TreeRegion2D::default();
        self.cur_num_tree_indices[0] = 0;
        self.cpu_vertices.clear();
        self.cpu_indices.clear();
        self.stand.anything_changed = true;
        self.stand.area_partition.fill(END_OF_PARTITION);
        self.stand.tree_types.clear();
        self.geometry.clear();
        self.pending_vertex_update_trees.clear();
        self.stand.any_push_changed = false;
        self.num_tiles = 0;
        self.tile_locations.clear();
        self.source_tiles.clear();
        self.atlas_mips.clear();
        self.atlas_lod = 0;
        self.need_to_update_texture = false;
        self.stand.pending_fx_events.clear();
    }

    pub fn add_tree_type(&mut self, data: TreeModuleData, bounds: TreeSphere) -> Option<usize> {
        if self.stand.tree_types.len() >= MAX_TYPES {
            return Some(0);
        }
        self.need_to_update_texture = true;
        let species = super::grove::species(&data.model_name);
        self.geometry.push(TreeGeometry { species, ..Default::default() });
        self.stand.tree_types
            .push(TreeTypeInfo::from_module(data, bounds));
        Some(self.stand.tree_types.len() - 1)
    }

    pub fn add_tree(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        data: TreeModuleData,
        base_bounds: TreeSphere,
    ) -> Option<usize> {
        let mut rng = DeterministicTreeRandom;
        self.add_tree_randomized(
            drawable_id,
            location,
            scale,
            angle,
            random_scale_amount,
            data,
            base_bounds,
            &mut rng,
        )
    }

    pub fn add_tree_randomized(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        data: TreeModuleData,
        base_bounds: TreeSphere,
        rng: &mut impl TreeRandom,
    ) -> Option<usize> {
        if self.stand.trees.len() >= MAX_TREES || !self.initialized {
            return None;
        }

        let tree_type = self.tree_type_for(&data)
            .or_else(|| self.add_tree_type(data, base_bounds))?;
        self.add_tree_instance(
            drawable_id,
            location,
            scale,
            angle,
            random_scale_amount,
            tree_type,
            rng,
        )
    }

    /// C++ addTreeType resolves the exact model before publishing a type.
    /// A model failure can use the first existing type. An empty buffer has
    /// no source mesh to draw.
    pub fn add_tree_from_model(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        data: TreeModuleData,
        load_model: impl FnOnce(&str) -> Option<(TreeTypeMesh, Vec3, Option<f32>)>,
        rng: &mut impl TreeRandom,
    ) -> Option<usize> {
        if self.stand.trees.len() >= MAX_TREES || !self.initialized {
            return None;
        }
        let tree_type = if let Some(index) = self.tree_type_for(&data) {
            index
        } else if self.stand.tree_types.len() >= MAX_TYPES {
            0
        } else if let Some((mesh, offset, shadow_size)) = load_model(&data.model_name) {
            let sphere = ww3d_core::BoundingSphere::from_ordered_points(
                mesh.positions.iter().copied().map(Vec3::from_array),
            );
            let bounds = TreeSphere {
                center: offset + sphere.center,
                radius: sphere.radius,
            };
            let index = self.add_tree_type(data, bounds)?;
            let tree_type = &mut self.stand.tree_types[index];
            self.geometry[index].install_mesh(mesh);
            tree_type.offset = offset;
            if let Some(shadow_size) = shadow_size {
                tree_type.shadow_size = shadow_size;
            }
            index
        } else {
            log::warn!("Unable to resolve tree model '{}'", data.model_name);
            self.tree_type_mesh(0)?;
            0
        };
        self.add_tree_instance(drawable_id, location, scale, angle, 0.0, tree_type, rng)
    }

    fn tree_type_for(&self, data: &TreeModuleData) -> Option<usize> {
        self.stand
            .tree_types
            .iter()
            .position(|existing| {
                existing
                    .data
                    .model_name
                    .eq_ignore_ascii_case(&data.model_name)
                    && existing
                        .data
                        .texture_name
                        .eq_ignore_ascii_case(&data.texture_name)
            })
    }

    fn add_tree_instance(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        tree_type: usize,
        rng: &mut impl TreeRandom,
    ) -> Option<usize> {
        let random_scale = rng.real_range(1.0 - random_scale_amount, 1.0 + random_scale_amount);
        let final_scale = if random_scale_amount > 0.0 {
            scale * random_scale
        } else {
            scale
        };
        let mut entry = TreeEntry {
            location,
            scale: final_scale,
            sin: angle.sin(),
            cos: angle.cos(),
            tree_type: tree_type as i32,
            visible: false,
            drawable_id,
            first_index: 0,
            buffer_ndx: -1,
            sway_type: rng.int_range(0, MAX_SWAY_TYPES as i32 - 1),
            push_aside: 0.0,
            last_frame_updated: 0,
            push_aside_source: u32::MAX,
            push_aside_delta: 0.0,
            push_aside_cos: 1.0,
            push_aside_sin: 1.0,
            topple_state: W3DToppleState::Upright,
            ..TreeEntry::default()
        };
        entry.bounds = self.scaled_bounds(tree_type, location, entry.scale);
        self.stand.max_crown = self.stand.max_crown.max(entry.bounds.radius);

        // Rooted brush also receives wind. Keep the original unit-collision
        // filter at the point where a moving vehicle visits this bucket.
        let bucket = self.stand.get_partition_bucket(location) as usize;
        entry.next_in_partition = self.stand.area_partition[bucket];
        self.stand.area_partition[bucket] = self.stand.trees.len() as i16;
        self.stand.trees.push(entry);
        self.stand.anything_changed = true;
        Some(self.stand.trees.len() - 1)
    }

    pub fn update_tree_position(&mut self, drawable_id: u32, location: Vec3, angle: f32) -> bool {
        for i in 0..self.stand.trees.len() {
            if self.stand.trees[i].drawable_id == drawable_id {
                if self.stand.trees[i].tree_type < 0 {
                    // A retired entry must never index the tree type array.
                    continue;
                }
                // Registration may repeat after a camera or scene refresh.
                // Once a fall starts the physics pose owns the root, including
                // its saved sink depth. Never replant it at the map height.
                if (self.stand.simulation_frame.is_some() || self.stand.last_motion_frame.is_some())
                    && self.stand.trees[i].topple_state != W3DToppleState::Upright
                {
                    return true;
                }
                if self.stand.trees[i].location == location
                    && self.stand.trees[i].sin == angle.sin() && self.stand.trees[i].cos == angle.cos()
                {
                    return true;
                }
                self.stand.casters.changed();
                self.sampled_relief = None;
                self.stand.trees[i].location = location;
                self.stand.trees[i].sin = angle.sin();
                self.stand.trees[i].cos = angle.cos();
                let tree_type = self.stand.trees[i].tree_type as usize;
                self.stand.trees[i].bounds = self.scaled_bounds(tree_type, location, self.stand.trees[i].scale);
                self.stand.anything_changed = true;
                return true;
            }
        }
        false
    }

    pub fn remove_tree(&mut self, drawable_id: u32) {
        let stand = &mut *self.stand;
        for tree in &mut stand.trees {
            if tree.drawable_id == drawable_id {
                tree.location = Vec3::ZERO;
                stand.casters.changed();
                tree.tree_type = DELETED_TREE_TYPE;
                tree.bounds = TreeSphere::default();
                stand.anything_changed = true;
            }
        }
    }
}

impl TreeStand {
    pub fn remove_trees_for_construction(&mut self, geom: TreeConstructionGeometry) {
        for tree in &mut self.trees {
            if tree.tree_type < 0 {
                continue;
            }
            if geom.collides_with_tree_cylinder(tree.location) {
                self.casters.changed();
                tree.tree_type = DELETED_TREE_TYPE;
                self.anything_changed = true;
            }
        }
    }

    pub fn get_partition_bucket(&self, pos: Vec3) -> i32 {
        let mut x = pos.x;
        let mut y = pos.y;
        if x < self.bounds.lo.x {
            x = self.bounds.lo.x;
        }
        if y < self.bounds.lo.y {
            y = self.bounds.lo.y;
        }
        if x > self.bounds.hi.x {
            x = self.bounds.hi.x;
        }
        if y > self.bounds.hi.y {
            y = self.bounds.hi.y;
        }
        let x_index = ((x / (self.bounds.hi.x - self.bounds.lo.x))
            * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
            .floor() as i32;
        let y_index = ((y / (self.bounds.hi.y - self.bounds.lo.y))
            * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
            .floor() as i32;
        y_index * PARTITION_WIDTH_HEIGHT as i32 + x_index
    }

    /// Every force on a standing tree arrives here.
    /// Whatever touches an ash tree carries it off.
    pub(super) fn scatter_ash(&mut self, index: usize, away: Vec2) {
        use generals_sim::environment::landscape::ASH_STANDS;
        let foliage = &mut self.trees[index].foliage;
        if foliage.ash < ASH_STANDS {
            foliage.ash = ASH_STANDS;
            if away != Vec2::ZERO {
                foliage.scorch_from = -away.normalize();
            }
            foliage.burning = false;
            let away = -foliage.scorch_from;
            let tree = &self.trees[index];
            if self.scattered.len() < 24 {
                self.scattered.push((tree.location + Vec3::Z * tree.bounds.radius, away, tree.bounds.radius));
            }
        }
        self.motion_trees.insert(index);
        self.any_push_changed = true;
    }

    /// The light of a nuclear flash. `dose_at` answers for a crown center.
    pub fn flash_foliage(&mut self, origin: Vec3, reach: f32, mut dose_at: impl FnMut(Vec3) -> (f32, f32)) {
        self.visit_tree_buckets(origin, reach, |this, index| {
            let tree = &mut this.trees[index];
            if tree.tree_type < 0 {
                return;
            }
            let (dose, wet) = dose_at(tree.location + Vec3::Z * tree.bounds.radius);
            let before = tree.foliage;
            let toward = (origin - tree.location).truncate();
            generals_sim::environment::landscape::flash_foliage(&mut tree.foliage, dose, wet, toward);
            if tree.foliage != before {
                tree.mark_pose(index, &mut this.pending_poses);
                this.any_push_changed = true;
                this.heated_trees.insert(index);
                if tree.foliage.ash > 0. {
                    this.motion_trees.insert(index);
                }
            }
        });
    }

    fn load_column(&mut self, index: usize, strain: Vec2) {
        let tree = &mut self.trees[index];
        let height = tree.height();
        generals_sim::body::column::load(tree.bend, &mut tree.bend_rate, strain, height);
        self.motion_trees.insert(index);
        self.any_push_changed = true;
    }

    pub fn push_aside_tree(
        &mut self,
        drawable_id: u32,
        pusher_pos: Vec3,
        pusher_direction: Vec2,
        pusher_id: u32,
        frame: u32,
    ) {
        for (index, tree) in self.trees.iter_mut().enumerate() {
            if tree.tree_type < 0 || tree.drawable_id != drawable_id {
                continue;
            }
            let last_frame = tree.last_frame_updated;
            tree.last_frame_updated = frame;
            if tree.push_aside_source == pusher_id && tree.last_frame_updated - last_frame < 3 {
                return;
            }
            if tree.push_aside != 0.0 {
                return;
            }
            tree.push_aside_source = pusher_id;
            let delta = tree.location - pusher_pos;
            if pusher_direction.x * delta.y - pusher_direction.y * delta.x > 0.0 {
                tree.push_aside_cos = -pusher_direction.y;
                tree.push_aside_sin = pusher_direction.x;
            } else {
                tree.push_aside_cos = pusher_direction.y;
                tree.push_aside_sin = -pusher_direction.x;
            }
            self.any_push_changed = true;
            if self.simulation_frame.is_some() {
                // The hull parts the branches. They swing back behind it.
                let aside = Vec2::new(tree.push_aside_cos, tree.push_aside_sin);
                self.load_column(index, aside * 0.95);
                return;
            }
            let tree_type = tree.tree_type as usize;
            let outward = self.tree_types[tree_type]
                .data
                .frames_to_move_outward
                .max(1);
            tree.push_aside_delta = 1.0 / outward as f32;
            self.motion_trees.insert(index);
        }
    }

    pub fn begin_unit_move(&self, unit: TreeCollisionUnit, frame: u32) -> Option<TreeMoveCursor> {
        self.begin_unit_travel(unit, unit.position, frame)
    }

    /// A continuous move visits each tree bucket once, even when the
    /// entire trunk lies between two logic ticks. Pose placement remains
    /// a point query. Coordinates here are C++ XY with Z as height.
    pub fn begin_unit_travel(
        &self,
        unit: TreeCollisionUnit,
        start: Vec3,
        frame: u32,
    ) -> Option<TreeMoveCursor> {
        if unit.immobile {
            return None;
        }
        let mut radius = unit.major_radius;
        if unit.geometry_type == TreeGeometryType::Box && radius > unit.minor_radius {
            radius = unit.minor_radius;
        }
        radius += TREE_RADIUS_APPROX;
        let travel = unit.position - start;
        if !travel.is_finite() {
            return None;
        }
        let (x, y) = self.partition_min_indices(start.min(unit.position), radius);
        let (x_max, y_max) = self.partition_max_indices(start.max(unit.position), radius);
        if x >= x_max || y >= y_max {
            return None;
        }
        Some(TreeMoveCursor {
            start,
            travel,
            inverse_length_sq: travel.length_squared().max(f32::EPSILON).recip(),
            radius,
            x,
            y,
            y_min: y,
            x_max,
            y_max,
            next: END_OF_PARTITION,
            bucket_started: false,
            tail: None,
            frame,
        })
    }

    /// Resume only the post-FX source tail; also used when the driving actor
    /// was retired during FX and no further candidate may read that actor.
    pub fn finish_unit_move_fx(&mut self, cursor: &mut TreeMoveCursor) {
        if let Some((index, drawable)) = cursor.tail.take() {
            if let Some(tree) = self
                .trees
                .get_mut(index)
                .filter(|tree| tree.drawable_id == drawable)
            {
                self.any_push_changed = true;
                tree.matrix = Mat4::from_translation(tree.location);
                cursor.next = tree.next_in_partition;
            } else {
                cursor.next = END_OF_PARTITION;
            }
        }
    }

    /// Stops precisely at FXList::doFXPos, before the matrix/change tail and
    /// before reading the next tree. Caller must execute FX then reborrow.
    pub fn advance_unit_move(
        &mut self,
        cursor: &mut TreeMoveCursor,
        unit: TreeCollisionUnit,
    ) -> Option<TreeFxEvent> {
        self.finish_unit_move_fx(cursor);
        loop {
            if cursor.x >= cursor.x_max {
                return None;
            }
            if !cursor.bucket_started {
                let bucket = cursor.x + PARTITION_WIDTH_HEIGHT as i32 * cursor.y;
                cursor.next = usize::try_from(bucket)
                    .ok()
                    .and_then(|i| self.area_partition.get(i))
                    .copied()
                    .unwrap_or(END_OF_PARTITION);
                cursor.bucket_started = true;
            }
            if cursor.next == END_OF_PARTITION {
                cursor.y += 1;
                if cursor.y >= cursor.y_max {
                    cursor.y = cursor.y_min;
                    cursor.x += 1;
                }
                cursor.bucket_started = false;
                continue;
            }
            let index = cursor.next as usize;
            let Some(tree) = self.trees.get(index) else {
                cursor.next = END_OF_PARTITION;
                continue;
            };
            cursor.next = tree.next_in_partition;
            if tree.tree_type < 0 || tree.topple_state != W3DToppleState::Upright {
                continue;
            }
            let data = &self.tree_types[tree.tree_type as usize].data;
            if data.frames_to_move_outward <= 2 && !data.do_topple {
                continue;
            }
            let offset = tree.location - cursor.start;
            let t = (offset.dot(cursor.travel) * cursor.inverse_length_sq).clamp(0.0, 1.0);
            let closest = cursor.start + cursor.travel * t;
            let side = tree.location - closest;
            let radius_sq = cursor.radius * cursor.radius;
            if side.length_squared() >= radius_sq {
                continue;
            }
            let tree_type = tree.tree_type as usize;
            if unit.crusher_level > 1 && self.tree_types[tree_type].data.do_topple {
                // Use the approach side of the trunk. The final vehicle
                // position can be well beyond it and reverse the fall.
                let direction = if cursor.travel == Vec3::ZERO {
                    (tree.location - unit.position).with_z(0.0)
                } else {
                    let lead = ((radius_sq - side.length_squared()) * cursor.inverse_length_sq).sqrt();
                    (side + cursor.travel * lead).with_z(0.0)
                };
                if let Some(event) = self.prepare_toppling_force_by_index(
                    index,
                    direction,
                    0.0,
                    W3D_TOPPLE_OPTIONS_NONE,
                ) {
                    cursor.tail = Some((index, self.trees[index].drawable_id));
                    return Some(event);
                }
            } else if self.tree_types[tree_type].data.frames_to_move_outward > 1 {
                self.push_aside_tree(
                    tree.drawable_id,
                    closest,
                    unit.direction_2d,
                    unit.object_id,
                    cursor.frame,
                );
            }
        }
    }

    pub fn unit_moved(&mut self, unit: TreeCollisionUnit, frame: u32) {
        let Some(mut cursor) = self.begin_unit_move(unit, frame) else {
            return;
        };
        while let Some(event) = self.advance_unit_move(&mut cursor, unit) {
            self.pending_fx_events.push(event);
        }
    }

    /// Optimized trees have no gameplay Object. Visit only occupied tree links
    /// in the blast rectangle. The caller owns the force and cover policy.
    pub fn apply_radial_load(
        &mut self,
        origin: Vec3,
        radius: f32,
        mut speed_at: impl FnMut(Vec3, f32) -> Option<f32>,
    ) -> Vec<(Vec3, Vec2, f32)> {
        self.apply_crown_load(origin, radius, |location, crown, can_topple| {
            if !can_topple {
                return None;
            }
            let speed = speed_at(location, crown)?;
            let away = (location - origin).with_z(0.);
            let direction = if away.length_squared() > 1e-6 {
                away
            } else {
                Vec3::X
            };
            Some(CrownLoad::Topple { direction, speed })
        })
    }

    pub fn apply_crown_load(
        &mut self,
        origin: Vec3,
        radius: f32,
        mut load_at: impl FnMut(Vec3, f32, bool) -> Option<CrownLoad>,
    ) -> Vec<(Vec3, Vec2, f32)> {
        let mut branches = Vec::new();
        self.visit_tree_buckets(origin, radius, |this, index| {
            let tree = &this.trees[index];
            let away = (tree.location - origin).with_z(0.);
            if tree.tree_type < 0
                || tree.topple_state != W3DToppleState::Upright
                || away.length_squared() >= radius * radius
            {
                return;
            }
            let data = &this.tree_types[tree.tree_type as usize].data;
            let Some(load) = load_at(tree.location, tree.bounds.radius, data.do_topple) else {
                return;
            };
            // Branches fail before the trunk hinge. Record only new loss,
            // and only on rigid trees (grass and reeds flex instead).
            if tree.foliage.ash > 0. {
                this.scatter_ash(index, away.truncate());
                return;
            }
            let (away, strain) = match &load {
                CrownLoad::Bend(v) => (v.normalize_or_zero(), v.length()),
                CrownLoad::Topple { direction, speed } => (
                    direction.truncate().normalize_or_zero(),
                    speed / generals_sim::environment::landscape::ROOT_FAILURE_SPEED,
                ),
            };
            let severity = ((strain - 0.62) * 1.45).clamp(0., 1.);
            let loss = severity - tree.foliage.stripped.length();
            if data.do_topple && loss > 0.08 && away != Vec2::ZERO {
                let tree = &mut this.trees[index];
                tree.foliage.stripped = -away * severity;
                if tree.visible && tree.buffer_ndx >= 0 {
                    tree.mark_pose(index, &mut this.pending_poses);
                    this.any_push_changed = true;
                }
                if branches.len() < 32 && tree.foliage.charred < 1. {
                    let at =
                        tree.location + (Vec3::Z - away.extend(0.) * 0.35) * tree.bounds.radius;
                    branches.push((
                        at,
                        away * (4. + severity * 4.),
                        loss * (1. - tree.foliage.charred),
                    ));
                }
            }
            let tree = &this.trees[index];
            let bend = match load {
                CrownLoad::Topple { direction, speed } => {
                    let options = if data.do_topple {
                        W3D_TOPPLE_OPTIONS_NONE
                    } else {
                        W3D_TOPPLE_OPTIONS_NO_BOUNCE | W3D_TOPPLE_OPTIONS_NO_FX
                    };
                    this.apply_toppling_force_by_index(index, direction, speed, options);
                    return;
                }
                CrownLoad::Bend(bend) => bend,
            };
            this.load_column(index, bend);
        });
        branches
    }

    fn visit_tree_buckets(
        &mut self,
        origin: Vec3,
        radius: f32,
        mut visit: impl FnMut(&mut Self, usize),
    ) {
        if self.trees.is_empty() || !origin.is_finite() || !radius.is_finite() || radius <= 0. {
            return;
        }
        let (x0, y0) = self.partition_min_indices(origin, radius);
        let (x1, y1) = self.partition_max_indices(origin, radius);
        for y in y0..y1 {
            for x in x0..x1 {
                let bucket = x + y * PARTITION_WIDTH_HEIGHT as i32;
                let Some(&head) = self.area_partition.get(bucket as usize) else { continue };
                let mut link = head;
                while link != END_OF_PARTITION {
                    let index = link as usize;
                    let Some(tree) = self.trees.get(index) else { break };
                    link = tree.next_in_partition;
                    visit(self, index);
                }
            }
        }
    }
}

impl TreeStand {
    /// All patches that could reach a crown share the motion partition.
    /// Include the horizontal reach of a downed trunk. Overlap never heats
    /// a receiver twice, and only warm trees need visits between sources.
    pub fn exchange_foliage_heat(
        &mut self,
        sources: impl Iterator<Item = (Vec2, f32)>,
        mut exchange: impl FnMut(usize, Vec3, Vec3, f32, &mut generals_game_domain::terrain::FoliageHeat),
    ) {
        let mut active = std::mem::take(&mut self.heated_trees);
        for (center, radius) in sources {
            self.visit_tree_buckets(center.extend(0.), radius + self.max_crown, |this, index| {
                let tree = &this.trees[index];
                if tree.tree_type >= 0
                    && tree.foliage.charred < 1.
                    && tree.location.truncate().distance_squared(center)
                        <= (radius + tree.bounds.radius).powi(2)
                {
                    active.insert(index);
                }
            });
        }
        active.retain(|&index| {
            let tree = &mut self.trees[index];
            if tree.tree_type < 0 {
                return false;
            }
            let radius = tree.bounds.radius;
            let crown = if tree.topple_state == W3DToppleState::Upright {
                tree.location + Vec3::Z * radius
            } else {
                let tip = tree.matrix.transform_point3(Vec3::Z * radius);
                tip.with_z(tip.z.max(tree.location.z + radius * 0.13))
            };
            let previous = tree.foliage;
            exchange(index, tree.location, crown, radius, &mut tree.foliage);
            let hot = tree.foliage.heat > 0.;
            // Rain can extinguish a crown without changing its scorch.
            if (previous.charred != tree.foliage.charred || previous.burning != tree.foliage.burning)
                && tree.visible && tree.buffer_ndx >= 0
            {
                tree.mark_pose(index, &mut self.pending_poses);
                self.any_push_changed = true;
            }
            hot
        });
        self.heated_trees = active;
    }

    /// The trunk and the flame sample the same hinge, wall limits and relief.
    /// Return the center and the vector from the root in source Z-up.
    pub fn crown_fire_pose(&self, index: usize) -> Option<(Vec3, Vec3)> {
        let tree = self.trees.get(index)?;
        let info = self.tree_types.get(tree.tree_type as usize)?;
        if !tree.foliage.burning || tree.scale <= 0. { return None; }
        let z = (tree.bounds.radius - info.offset.z) / tree.scale;
        let loss = generals_sim::environment::landscape::foliage_loss(tree.foliage.charred);
        let offset = Vec2::new(tree.cos, -tree.sin).rotate(tree.foliage.scorch_from)
            * (tree.bounds.radius / tree.scale * 0.29 * (1. - loss));
        let stem = [offset.x - info.offset.x, offset.y - info.offset.y, z];
        let center = tree_vertex_pose(tree, info, stem, true).0;
        let root = tree.location + Vec3::Z * tree.relief_sink;
        Some((center, center - root))
    }
}
