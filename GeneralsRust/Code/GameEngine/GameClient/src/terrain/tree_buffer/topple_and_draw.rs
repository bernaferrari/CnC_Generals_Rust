impl TreeEntry {
    /// Root to tip. The bounds are centred on the middle of the crown.
    pub fn height(&self) -> f32 {
        2. * self.bounds.radius
    }

    /// How far the branches are held open, for shading the gap.
    fn parted(&self) -> f32 {
        self.push_aside.max((self.bend.length() * 3.).min(1.))
    }

    /// One dirty index per tree until the renderer consumes the latest pose.
    fn mark_pose(&mut self, index: usize, pending: &mut Vec<usize>) {
        if !self.pose_pending {
            self.pose_pending = true;
            pending.push(index);
        }
    }
}

impl TreeStand {
    pub fn apply_toppling_force(
        &mut self,
        drawable_id: u32,
        topple_direction: Vec3,
        topple_speed: f32,
        options: u32,
    ) -> bool {
        let Some(index) = self
            .trees
            .iter()
            .position(|tree| tree.drawable_id == drawable_id)
        else {
            return false;
        };
        self.apply_toppling_force_by_index(index, topple_direction, topple_speed, options)
    }

    /// Advance the stand once per completed Enhanced tick, even off camera.
    /// Only the first downward sweep strikes other bodies. Saved options
    /// keep a bounce from striking them again.
    pub fn step_motion(
        &mut self,
        frame: u32,
        mut sweep: impl FnMut(&TreeEntry) -> Option<f32>,
    ) {
        const LANDED: u32 = 1 << 31;
        let first = self.simulation_frame.is_none();
        if self.simulation_frame.replace(frame) == Some(frame) {
            return;
        }
        let mut active = std::mem::take(&mut self.active_falls);
        active.retain(|&index| {
            let tree = &mut self.trees[index];
            if tree.tree_type < 0 || tree.topple_state == W3DToppleState::Down {
                return false;
            }
            // Enhanced saves carry the hinge pose but no accumulated angle.
            if first && tree.angular_accumulation == 0. {
                tree.angular_accumulation = tree.matrix.z_axis.z.clamp(-1., 1.).acos();
            }
            if tree.topple_state == W3DToppleState::Fogged {
                tree.topple_state = W3DToppleState::Falling;
            }
            let braced = tree.options & TREE_BRACED != 0;
            if braced {
                if (frame ^ index as u32) & 7 != 0 { return true; }
                tree.angular_velocity = tree.angular_acceleration.max(0.002);
            }
            // Flexible brush folds without becoming a rigid striking log.
            if tree.options & LANDED == 0
                && tree.angular_velocity > 0.
                && self.tree_types[tree.tree_type as usize].data.do_topple
            {
                if let Some(angle) = sweep(tree) {
                    let delta = angle - tree.angular_accumulation;
                    if !braced || delta.abs() > 1e-5 {
                        self.casters.pose_changed(tree.visible);
                        pre_rotate_topple_matrix(tree, delta, true);
                        tree.angular_accumulation = angle;
                        self.any_push_changed = true;
                        tree.mark_pose(index, &mut self.pending_poses);
                    }
                    tree.options |= TREE_BRACED;
                    tree.angular_velocity = 0.;
                    return true;
                }
                tree.options &= !TREE_BRACED;
                if tree.angular_accumulation + tree.angular_velocity >= ANGULAR_LIMIT {
                    tree.options |= LANDED;
                }
            }
            self.any_push_changed = true;
            self.update_toppling_tree(index, TreeShroudStatus::Clear);
            let tree = &mut self.trees[index];
            let height = tree.height();
            generals_sim::body::column::swing(&mut tree.bend, &mut tree.bend_rate, height);
            if self.trees[index].topple_state == W3DToppleState::Down || self.trees[index].visible {
                self.trees[index].mark_pose(index, &mut self.pending_poses);
            }
            self.trees[index].topple_state == W3DToppleState::Falling
        });
        self.active_falls = active;

        // Recover bent branches and settle fallen trunks even if no display
        // frame will see this tick. Never step a hinge a second time.
        let mut next = 0;
        while let Some(&index) = self.motion_trees.range(next..).next() {
            next = index + 1;
            if self.settle(index, 0) {
                self.any_push_changed = true;
                if self.trees[index].visible && self.trees[index].buffer_ndx >= 0 {
                    self.trees[index].mark_pose(index, &mut self.pending_poses);
                }
            }
        }
    }

    /// One step shared by the logic clock and standalone/Classic draws.
    /// Return whether the renderer needs new vertices for this entry.
    fn settle(&mut self, index: usize, remaining_passes: u32) -> bool {
        let tree = &mut self.trees[index];
        if tree.tree_type < 0 {
            self.motion_trees.remove(&index);
            return false;
        }
        if tree.foliage.ash > 0. {
            tree.foliage.ash = generals_sim::environment::landscape::crumble(tree.foliage.ash);
            tree.bend *= 0.8;
            self.casters.pose_changed(tree.visible);
            if tree.foliage.ash >= 1. {
                self.motion_trees.remove(&index);
            }
            return true;
        }
        let data = &self.tree_types[tree.tree_type as usize].data;
        match tree.topple_state {
            W3DToppleState::Falling | W3DToppleState::Fogged => return false,
            W3DToppleState::Down => {
                let enhanced = self.simulation_frame.is_some() || self.last_motion_frame.is_some();
                // The boughs go on shaking after the trunk has come to rest.
                if enhanced && (tree.bend != Vec2::ZERO || tree.bend_rate != Vec2::ZERO) {
                    let height = tree.height();
                    generals_sim::body::column::swing(&mut tree.bend, &mut tree.bend_rate, height);
                    return true;
                }
                if !data.kill_when_toppled
                    || (enhanced && tree.foliage.charred > generals_sim::environment::landscape::MAX_SINGE)
                {
                    self.motion_trees.remove(&index);
                    return false;
                }
                if enhanced && tree.sink_frames_left > data.sink_frames {
                    tree.sink_frames_left -= 1;
                    return tree.sink_frames_left < data.sink_frames.saturating_add(remaining_passes);
                }
                self.casters.pose_changed(tree.visible);
                if tree.sink_frames_left == 0 {
                    self.motion_trees.remove(&index);
                    tree.tree_type = DELETED_TREE_TYPE;
                    self.anything_changed = true;
                    if enhanced {
                        return true;
                    }
                }
                tree.sink_frames_left = tree.sink_frames_left.wrapping_sub(1);
                tree.location.z -= data.sink_distance / data.sink_frames.max(1) as f32;
                set_matrix_translation(tree);
            }
            W3DToppleState::Upright | W3DToppleState::Shrouded => {
                if self.simulation_frame.is_some() {
                    let height = tree.height();
                    let moving = generals_sim::body::column::swing(
                        &mut tree.bend, &mut tree.bend_rate, height,
                    );
                    if !moving {
                        self.motion_trees.remove(&index);
                    }
                    self.casters.pose_changed(tree.visible);
                    return true;
                }
                if tree.push_aside_delta == 0. {
                    self.motion_trees.remove(&index);
                    return false;
                }
                tree.push_aside += tree.push_aside_delta;
                if tree.push_aside >= 1. {
                    let min_frames = if tree.push_aside_source == u32::MAX { 6 } else { 1 };
                    tree.push_aside_delta = -1. / data.frames_to_move_inward.max(min_frames) as f32;
                } else if tree.push_aside <= 0. {
                    self.motion_trees.remove(&index);
                    tree.push_aside_delta = 0.;
                    tree.push_aside = 0.;
                }
            }
        }
        true
    }

    pub fn update_toppling_tree(&mut self, index: usize, shroud: TreeShroudStatus) {
        if let Some(event) = self.prepare_toppling_tree(index, shroud) {
            self.pending_fx_events.push(event);
        }
    }
    fn prepare_toppling_tree(
        &mut self,
        index: usize,
        shroud: TreeShroudStatus,
    ) -> Option<TreeFxEvent> {
        if index >= self.trees.len()
            || self.trees[index].topple_state == W3DToppleState::Upright
            || self.trees[index].topple_state == W3DToppleState::Down
        {
            return None;
        }

        let data = &self.tree_types[self.trees[index].tree_type as usize].data;
        self.casters.pose_changed(self.trees[index].visible);
        if shroud == TreeShroudStatus::Fogged {
            self.trees[index].topple_state = W3DToppleState::Fogged;
            return None;
        }
        // A fall already observed by the player keeps its last visible pose
        // under fog. Resume it on reveal without a snap or premature deletion.
        if self.last_motion_frame.is_some()
            && self.trees[index].topple_state == W3DToppleState::Fogged
            && self.trees[index].angular_accumulation > 0.0
        {
            self.trees[index].topple_state = W3DToppleState::Falling;
        }
        if self.trees[index].topple_state == W3DToppleState::Fogged {
            self.trees[index].angular_velocity = 0.0;
            self.trees[index].topple_state = W3DToppleState::Down;
            let remaining = ANGULAR_LIMIT - self.trees[index].angular_accumulation;
            pre_rotate_topple_matrix(&mut self.trees[index], remaining, self.last_motion_frame.is_some());
            self.trees[index].angular_accumulation = ANGULAR_LIMIT;
            if data.kill_when_toppled {
                self.trees[index].sink_frames_left = 0;
            }
            return None;
        }

        const VELOCITY_BOUNCE_LIMIT: f32 = 0.01;
        const VELOCITY_BOUNCE_SOUND_LIMIT: f32 = 0.03;
        let mut cur_vel_to_use = self.trees[index].angular_velocity;
        if self.trees[index].angular_accumulation + cur_vel_to_use > ANGULAR_LIMIT {
            cur_vel_to_use = ANGULAR_LIMIT - self.trees[index].angular_accumulation;
        }
        let enhanced = self.simulation_frame.is_some() || self.last_motion_frame.is_some();
        if enhanced {
            cur_vel_to_use = cur_vel_to_use.max(-self.trees[index].angular_accumulation);
        }
        pre_rotate_topple_matrix(&mut self.trees[index], cur_vel_to_use, enhanced);
        self.trees[index].angular_accumulation += cur_vel_to_use;
        let landing = self.trees[index].angular_velocity;
        if self.trees[index].angular_accumulation >= ANGULAR_LIMIT && landing > 0.0 {
            if enhanced {
                let tree = &mut self.trees[index];
                tree.angular_velocity = generals_sim::body::column::land(landing).unwrap_or(0.);
                let along = tree.topple_direction.truncate();
                generals_sim::body::column::whip(&mut tree.bend_rate, along, tree.angular_velocity - landing);
            } else {
                self.trees[index].angular_velocity *= -data.bounce_velocity_percent;
            }
            if self.trees[index].options & W3D_TOPPLE_OPTIONS_NO_BOUNCE != 0
                || self.trees[index].angular_velocity == 0.
                || (!enhanced && self.trees[index].angular_velocity.abs() < VELOCITY_BOUNCE_LIMIT)
            {
                self.trees[index].angular_velocity = 0.0;
                self.trees[index].topple_state = W3DToppleState::Down;
                if data.kill_when_toppled {
                    // Count the rest in the saved countdown so a reload cannot
                    // restart it. Enhanced keeps offscreen falls in sync.
                    let rest = if enhanced { FALLEN_REST_TICKS } else { 0 };
                    self.trees[index].sink_frames_left = data.sink_frames.saturating_add(rest);
                }
            } else if landing * data.bounce_velocity_percent >= VELOCITY_BOUNCE_SOUND_LIMIT * if enhanced { 0.4 } else { 1. }
                && self.trees[index].options & W3D_TOPPLE_OPTIONS_NO_FX == 0
            {
                if let Some(fx_name) = data.bounce_fx.clone() {
                    let position = self.trees[index].matrix.transform_point3(Vec3::new(
                        0.0,
                        0.0,
                        3.0 * TREE_RADIUS_APPROX,
                    ));
                    return Some(TreeFxEvent {
                        kind: TreeFxKind::Bounce,
                        fx_name,
                        position,
                    });
                }
            }
        } else if enhanced {
            let tree = &mut self.trees[index];
            let next = generals_sim::body::column::fall(tree.angular_accumulation, landing, tree.height());
            let along = tree.topple_direction.truncate();
            generals_sim::body::column::whip(&mut tree.bend_rate, along, next - landing);
            tree.angular_velocity = next;
        } else {
            self.trees[index].angular_velocity += self.trees[index].angular_acceleration;
        }
        None
    }
}

impl W3DTreeBuffer {
    /// Match the logic clock in enhanced views. Bound catch-up after discontinuities.
    /// A repeat still needs a valid draw receipt, but must not advance a fall twice.
    pub(super) fn begin_timed_cpu_draw(&mut self, frame: u32, pause: bool) -> TreeCpuDrawCursor {
        if self.stand.last_motion_frame.is_none() && !self.cpu_vertices.is_empty() {
            self.stand.anything_changed = true;
        }
        let elapsed = self.stand.last_motion_frame.replace(frame)
            .and_then(|old| frame.checked_sub(old)).unwrap_or(1).min(generals_sim::time::LOGIC_HZ);
        self.begin_motion_passes(if pause { 0 } else { elapsed })
    }

    pub fn begin_cpu_draw(&mut self, pause: bool) -> TreeCpuDrawCursor {
        if self.stand.last_motion_frame.take().is_some() && !self.cpu_vertices.is_empty() {
            self.stand.anything_changed = true;
        }
        self.begin_motion_passes(u32::from(!pause))
    }

    fn begin_motion_passes(&mut self, passes: u32) -> TreeCpuDrawCursor {
        // The surface-detail option controls presentation only. A live
        // simulation remains the sole time source at every graphics setting.
        let simulated = self.stand.simulation_frame.is_some();
        let pause = simulated || passes == 0;
        self.is_terrain_pass = false;
        self.cpu_draw_generation = self.cpu_draw_generation.wrapping_add(1);
        // A fresh cursor supersedes any abandoned callback walk; keep the
        // allocation while dropping its stale pending ranges.
        self.pending_vertex_update_trees.clear();
        // A repeated draw can observe a newly installed pose, but it never
        // needs to stream an entire forest because one branch moved.
        if pause && !simulated && self.stand.any_push_changed {
            self.pending_vertex_update_trees.extend(self.stand.motion_trees.iter().copied().filter(|&i| {
                let tree = &self.stand.trees[i];
                tree.tree_type >= 0 && tree.visible && tree.buffer_ndx >= 0
            }));
        }
        TreeCpuDrawCursor {
            next: 0,
            remaining_passes: passes.saturating_sub(1),
            first_pass: true,
            paused: pause,
            owner_address: self as *const Self as usize,
            generation: self.cpu_draw_generation,
            complete: pause,
            birth: std::sync::Arc::downgrade(&self.birth.0),
        }
    }
    pub fn finish_cpu_draw(
        &self,
        cursor: TreeCpuDrawCursor,
    ) -> Result<TreeCpuDrawReceipt, &'static str> {
        if !cursor
            .birth
            .ptr_eq(&std::sync::Arc::downgrade(&self.birth.0))
            || cursor.owner_address != self as *const Self as usize
            || cursor.generation != self.cpu_draw_generation
            || !cursor.complete
        {
            return Err("CPU tree draw completion is absent, stale or belongs to another buffer");
        }
        Ok(TreeCpuDrawReceipt {
            owner_address: cursor.owner_address,
            generation: cursor.generation,
            birth: cursor.birth,
        })
    }
    pub fn validate_cpu_draw_receipt(
        &self,
        receipt: &TreeCpuDrawReceipt,
    ) -> Result<(), &'static str> {
        if !receipt
            .birth
            .ptr_eq(&std::sync::Arc::downgrade(&self.birth.0))
            || receipt.owner_address != self as *const Self as usize
            || receipt.generation != self.cpu_draw_generation
        {
            return Err("CPU tree draw receipt belongs to another buffer or draw");
        }
        Ok(())
    }
    pub fn advance_cpu_draw(
        &mut self,
        cursor: &mut TreeCpuDrawCursor,
        shroud: impl Fn(&TreeEntry) -> TreeShroudStatus,
    ) -> Option<TreeFxEvent> {
        match self.try_advance_cpu_draw(cursor, |tree| {
            Ok::<_, std::convert::Infallible>(shroud(tree))
        }) {
            Ok(value) => value,
            Err(never) => match never {},
        }
    }
    pub fn try_advance_cpu_draw<E>(
        &mut self,
        cursor: &mut TreeCpuDrawCursor,
        shroud: impl Fn(&TreeEntry) -> Result<TreeShroudStatus, E>,
    ) -> Result<Option<TreeFxEvent>, E> {
        assert!(
            cursor
                .birth
                .ptr_eq(&std::sync::Arc::downgrade(&self.birth.0)),
            "tree draw requires the same receiving buffer birth"
        );
        assert_eq!(
            cursor.owner_address, self as *const Self as usize,
            "tree draw requires its receiving buffer"
        );
        assert_eq!(
            cursor.generation, self.cpu_draw_generation,
            "tree draw was reset or superseded during callback"
        );
        if cursor.paused {
            return Ok(None);
        }
        loop {
            // Resume in admission order even if a callback started a new fall.
            let Some(index) = self.stand.motion_trees.range(cursor.next..).next().copied() else {
                if cursor.remaining_passes == 0 {
                    break;
                }
                cursor.remaining_passes -= 1;
                cursor.first_pass = false;
                cursor.next = 0;
                continue;
            };
            cursor.next = index + 1;
            let tree = &self.stand.trees[index];
            let falling = tree.tree_type >= 0
                && matches!(tree.topple_state, W3DToppleState::Falling | W3DToppleState::Fogged);
            let visible = tree.visible && tree.buffer_ndx >= 0;
            if !falling && !self.stand.settle(index, cursor.remaining_passes) {
                continue;
            }
            self.stand.any_push_changed = true;
            if cursor.first_pass && visible {
                self.queue_tree_vertex_update(index);
            }
            if falling {
                let status = shroud(&self.stand.trees[index])?;
                if let Some(event) = self.stand.prepare_toppling_tree(index, status) {
                    return Ok(Some(event));
                }
            }
        }
        cursor.complete = true;
        Ok(None)
    }
    pub fn tick_cpu(&mut self, pause: bool, shroud: impl Fn(&TreeEntry) -> TreeShroudStatus) {
        let mut cursor = self.begin_cpu_draw(pause);
        while let Some(event) = self.advance_cpu_draw(&mut cursor, &shroud) {
            self.stand.pending_fx_events.push(event);
        }
    }

    pub fn update_sway(&mut self, info: BreezeInfo, rng: &mut impl TreeRandom) {
        for i in 0..NUM_SWAY_ENTRIES {
            let factor =
                (i as f32 * 2.0 * std::f32::consts::PI / (NUM_SWAY_ENTRIES as f32 + 1.0)).cos();
            let angle = info.lean + info.intensity * factor;
            let s = angle.sin();
            let c = angle.cos();
            self.sway_offsets[i] =
                Vec3::new(info.direction_vec.x * s, info.direction_vec.y * s, c - 1.0);
        }

        let delta = info.randomness * 0.5;
        for tree in &mut self.stand.trees {
            tree.sway_type = 1 + rng.int_range(0, MAX_SWAY_TYPES as i32 - 1);
        }
        for i in 0..MAX_SWAY_TYPES {
            self.cur_sway_step[i] = NUM_SWAY_ENTRIES as f32 / info.breeze_period.max(1) as f32;
            self.cur_sway_step[i] *= rng.real_range(1.0 - delta, 1.0 + delta);
            if self.cur_sway_step[i] < 0.0 {
                self.cur_sway_step[i] = 0.0;
            }
            self.cur_sway_offset[i] = 0.0;
            self.cur_sway_factor[i] = rng.real_range(1.0 - delta, 1.0 + delta);
        }
        self.cur_sway_version = info.breeze_version;
        self.last_sway_frame = None;
    }

    /// Enhanced views share one logic clock across repeated draws. An
    /// observation after a rewind starts a new interval, never a huge jump.
    pub(super) fn sway_at_frame(&mut self, frame: u32, paused: bool) -> Option<TreeSwayGpuUniform> {
        let previous = self.last_sway_frame.replace(frame);
        if paused || previous == Some(frame) {
            return None;
        }
        let elapsed = previous.and_then(|last| frame.checked_sub(last)).unwrap_or(1);
        let period = (NUM_SWAY_ENTRIES - 1) as f32;
        for (offset, step) in self.cur_sway_offset.iter_mut().zip(self.cur_sway_step) {
            *offset = (*offset + elapsed as f32 * step).rem_euclid(period);
        }
        Some(self.sway_uniform())
    }

    /// Advance the C++ `drawTrees` phase once and return its ten interpolated
    /// sway vectors for the receiving tree shader's compact uniform.
    pub(super) fn advance_classic_sway(&mut self) -> TreeSwayGpuUniform {
        self.last_sway_frame = None;
        let period = (NUM_SWAY_ENTRIES - 1) as f32;
        for (offset, step) in self.cur_sway_offset.iter_mut().zip(self.cur_sway_step) {
            *offset += step;
            if *offset > period {
                *offset -= period;
            }
        }
        self.sway_uniform()
    }

    pub(super) fn sway_uniform(&self) -> TreeSwayGpuUniform {
        let mut factors = [[0.0; 4]; MAX_SWAY_TYPES];
        for (index, factor) in factors.iter_mut().enumerate() {
            let base = self.cur_sway_offset[index].floor();
            if !(0.0..(NUM_SWAY_ENTRIES - 1) as f32).contains(&base) {
                continue;
            }
            let fraction = self.cur_sway_offset[index] - base;
            let base = base as usize;
            let wave = (self.sway_offsets[base] * (1.0 - fraction)
                + self.sway_offsets[base + 1] * fraction)
                * self.cur_sway_factor[index];
            *factor = [wave.x, wave.y, wave.z, 0.0];
        }
        TreeSwayGpuUniform { factors }
    }

    pub fn save_records(&self) -> Vec<TreeSaveRecord> {
        self.stand.trees
            .iter()
            .map(|tree| {
                let (model_name, model_texture) = if tree.tree_type != DELETED_TREE_TYPE {
                    let tree_type = &self.stand.tree_types[tree.tree_type as usize];
                    (
                        tree_type.data.model_name.clone(),
                        tree_type.data.texture_name.clone(),
                    )
                } else {
                    (String::new(), String::new())
                };
                TreeSaveRecord {
                    model_name,
                    model_texture,
                    location: tree.location,
                    scale: tree.scale,
                    sin: tree.sin,
                    cos: tree.cos,
                    drawable_id: tree.drawable_id,
                    angular_velocity: tree.angular_velocity,
                    angular_acceleration: tree.angular_acceleration,
                    topple_direction: tree.topple_direction,
                    topple_state: tree.topple_state,
                    angular_accumulation: tree.angular_accumulation,
                    options: tree.options,
                    matrix: tree.matrix,
                    sink_frames_left: tree.sink_frames_left,
                    foliage: tree.foliage,
                }
            })
            .collect()
    }

    pub fn load_records(&mut self, records: &[TreeSaveRecord]) {
        self.load_records_with_rng(records, &mut DeterministicTreeRandom);
    }

    /// Restore the source records over the receiving map's authored tree types.
    pub fn load_records_with_rng(&mut self, records: &[TreeSaveRecord], rng: &mut impl TreeRandom) {
        self.do_full_update();
        self.cpu_draw_generation = self.cpu_draw_generation.wrapping_add(1);
        self.stand.last_motion_frame = None;
        self.stand.simulation_frame = None;
        self.stand.active_falls.clear();
        self.stand.heated_trees.clear();
        self.stand.max_crown = 0.;
        self.discard_pending_vertex_updates();
        self.stand.casters.changed();
        self.stand.motion_trees.clear();
        self.visible_trees.get_or_insert_with(Vec::new).clear();
        self.stand.trees.clear();
        self.stand.area_partition.fill(END_OF_PARTITION);
        self.cur_num_tree_vertices = [0; MAX_BUFFERS];
        self.cur_num_tree_indices = [0; MAX_BUFFERS];

        for record in records {
            if !self.initialized || self.stand.trees.len() >= MAX_TREES {
                break;
            }
            let Some(tree_type) = self.stand.tree_types.iter().position(|existing| {
                existing
                    .data
                    .model_name
                    .eq_ignore_ascii_case(&record.model_name)
                    && existing
                        .data
                        .texture_name
                        .eq_ignore_ascii_case(&record.model_texture)
            }) else {
                continue;
            };
            // C++ xfer reads the saved sine/cosine but calls addTree with
            // yaw and random scale fixed at zero. Both client RNG calls remain.
            let Some(index) = self.add_tree_instance(
                record.drawable_id,
                record.location,
                record.scale,
                0.0,
                0.0,
                tree_type,
                rng,
            ) else {
                continue;
            };
            let stand = &mut *self.stand;
            let tree = &mut stand.trees[index];
            tree.angular_acceleration = record.angular_acceleration;
            tree.angular_velocity = record.angular_velocity;
            tree.topple_direction = record.topple_direction;
            tree.topple_state = record.topple_state;
            if tree.topple_state != W3DToppleState::Upright || (0.001..1.).contains(&record.foliage.ash) {
                stand.motion_trees.insert(index);
            }
            tree.options = record.options;
            tree.matrix = record.matrix;
            if matches!(tree.topple_state, W3DToppleState::Falling | W3DToppleState::Fogged) {
                stand.active_falls.push(index);
            }
            tree.sink_frames_left = record.sink_frames_left;
            tree.foliage = record.foliage;
            if tree.foliage.heat > 0. {
                stand.heated_trees.insert(index);
            }
        }
        self.stand.anything_changed = true;
    }
}
