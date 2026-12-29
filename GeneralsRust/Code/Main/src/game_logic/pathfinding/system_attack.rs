use super::*;

const ATTACK_SLOT_PRESENT: u8 = 1;
const ATTACK_SLOT_CLOSED: u8 = 2;
const ATTACK_SLOT_HAS_PARENT: u8 = 4;

/// Flat generation-stamped per-cell record for one attack-path search.
/// Coordinates fit i32 exactly; grids stay far below 32k cells per axis.
#[derive(Clone, Copy, Debug, Default)]
struct AttackPathSlot {
    gen_stamp: u32,
    g_score: i32,
    parent_x: i32,
    parent_y: i32,
    flags: u8,
}

/// Instance-owned reusable scratch for `find_attack_firing_position_for_target`
/// (C++ `Pathfinder::cleanOpenAndClosedLists` buffer reuse), replacing the
/// per-call SipHash `HashMap`/`HashSet` allocations. `allocated` counts
/// distinct cells opened during one search — the C++ open+closed list size
/// charged to the per-frame pathfind cell budget.
#[derive(Debug)]
pub(super) struct AttackPathScratch {
    open: BinaryHeap<std::cmp::Reverse<(i32, i32, i32, i32)>>,
    slots: Vec<AttackPathSlot>,
    stamp: u32,
    width: i32,
    height: i32,
    allocated: usize,
}

impl Default for AttackPathScratch {
    fn default() -> Self {
        Self {
            open: BinaryHeap::new(),
            slots: Vec::new(),
            stamp: 0,
            width: 0,
            height: 0,
            allocated: 0,
        }
    }
}

impl AttackPathScratch {
    fn begin(&mut self, width: i32, height: i32) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            for slot in &mut self.slots {
                slot.gen_stamp = 0;
                slot.flags = 0;
            }
            self.stamp = 1;
        }
        if self.width != width || self.height != height {
            self.width = width;
            self.height = height;
            self.slots.clear();
            self.slots.resize(
                (width.max(0) as usize) * (height.max(0) as usize),
                AttackPathSlot::default(),
            );
            if self.stamp == 0 {
                self.stamp = 1;
            }
        }
        self.open.clear();
        self.allocated = 0;
    }

    #[inline]
    fn idx(&self, x: i32, y: i32) -> usize {
        (y as usize) * (self.width as usize) + x as usize
    }

    #[inline]
    fn present(&self, x: i32, y: i32) -> bool {
        let slot = &self.slots[self.idx(x, y)];
        slot.gen_stamp == self.stamp && slot.flags & ATTACK_SLOT_PRESENT != 0
    }

    #[inline]
    fn g(&self, x: i32, y: i32) -> Option<i32> {
        self.present(x, y).then(|| self.slots[self.idx(x, y)].g_score)
    }

    /// Insert or relax the cell's g-score. Returns true when this insertion
    /// wins (the caller pushes the open entry), mirroring the HashMap write.
    #[inline]
    fn insert_g(&mut self, x: i32, y: i32, g: i32) {
        let idx = self.idx(x, y);
        let slot = &mut self.slots[idx];
        if slot.gen_stamp != self.stamp {
            // First touch this generation: every stale flag (CLOSED,
            // HAS_PARENT) belongs to the previous search and must reset.
            slot.gen_stamp = self.stamp;
            slot.flags = ATTACK_SLOT_PRESENT;
            slot.g_score = g;
            self.allocated += 1;
        } else {
            slot.flags |= ATTACK_SLOT_PRESENT;
            slot.g_score = g;
        }
    }

    #[inline]
    fn closed(&self, x: i32, y: i32) -> bool {
        let slot = &self.slots[self.idx(x, y)];
        slot.gen_stamp == self.stamp && slot.flags & ATTACK_SLOT_CLOSED != 0
    }

    #[inline]
    fn close(&mut self, x: i32, y: i32) {
        let idx = self.idx(x, y);
        let slot = &mut self.slots[idx];
        slot.gen_stamp = self.stamp;
        slot.flags |= ATTACK_SLOT_CLOSED;
    }

    #[inline]
    fn set_parent(&mut self, x: i32, y: i32, px: i32, py: i32) {
        let idx = self.idx(x, y);
        let slot = &mut self.slots[idx];
        slot.gen_stamp = self.stamp;
        slot.flags |= ATTACK_SLOT_HAS_PARENT;
        slot.parent_x = px;
        slot.parent_y = py;
    }

    #[inline]
    fn parent(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let slot = &self.slots[self.idx(x, y)];
        (slot.gen_stamp == self.stamp && slot.flags & ATTACK_SLOT_HAS_PARENT != 0)
            .then_some((slot.parent_x, slot.parent_y))
    }
}

impl PathfindingSystem {
    /// C++ `Pathfinder::findAttackPath` (AIPathfind.cpp:10530+).
    ///
    /// Quick steps toward the victim, then A* whose goal is any in-range
    /// `checkDestination` cell with LOS. Start cell is never accepted.
    /// Closest valid movement cell is the leftover fallback.
    pub fn find_attack_firing_position(
        &mut self,
        from: Vec3,
        victim: Vec3,
        weapon_range: f32,
        objects: HostObjectRead<'_>,
        is_crusher: bool,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        self.find_attack_firing_position_for_target(
            from, victim, None, weapon_range, objects, is_crusher, mover, ground_source,
        )
    }

    pub(in crate::game_logic) fn find_attack_firing_position_for_target(
        &mut self,
        from: Vec3,
        victim: Vec3,
        victim_id: Option<ObjectId>,
        weapon_range: f32,
        objects: HostObjectRead<'_>,
        is_crusher: bool,
        mover: Option<ObjectId>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        // Leftover find_attack_path(obj_id, surfaces, is_human): bind seeker from the attacker.
        self.bind_seeker_from_mover(objects, mover);
        self.apply_seeker_human_flag(objects);
        let is_crusher = is_crusher || self.seeker_crusher_level > 0;
        if is_crusher && self.seeker_crusher_level == 0 {
            self.seeker_crusher_level = 1;
        }
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);
        self.grid.query_seeker_id = self.seeker_id.map(|id| id.0).unwrap_or(0);
        let range = weapon_range.max(self.grid.grid_size());
        let cell_size = self.grid.grid_size();
        let center_in_cell = self.seeker_center_in_cell;
        let attacker = mover.and_then(|id| objects.lookup(&id));
        let destination_radius = attacker.map(|obj| {
            PathfindingGrid::radius_and_center(
                obj.geometry_info().bounding_circle_radius(),
                cell_size,
            ).0
        });
        // AIPathfind.cpp:10569. The caller passes the spot he would like to fire
        // from. Range counts from the target itself, or he stops far too early.
        let victim = victim_id
            .and_then(|id| objects.lookup(&id))
            .filter(|target| !target.is_kind_of(KindOf::Bridge))
            .map_or(victim, |target| target.get_position());
        let start = self.grid.cell_for_unit_position(from, center_in_cell);
        let victim_cell = self.grid.world_to_grid(victim);
        let surfaces = mover
            .and_then(|id| objects.lookup(&id))
            .map(|o| o.motion.locomotor.locomotor_surfaces)
            .filter(|&s| s != 0)
            .unwrap_or(SURFACE_GROUND);
        let crusher_level = if is_crusher {
            self.seeker_crusher_level.max(1)
        } else {
            0
        };
        let seeker_player = self.seeker_player;
        let is_human = self.seeker_is_human;
        let layer = PathfindLayerEnum::Ground;
        let attacker_id = self.seeker_id;
        // AIPathfind.cpp:10530-10765 checks the same goal window during
        // quick steps and A*. A max-only check sends minimum-range vehicles
        // toward a nearby target, reversing course on the next path request.
        let target = victim_id.and_then(|id| objects.lookup(&id));
        let goal_window = attacker.and_then(|unit| {
            let weapon = unit.armament.slot(unit.armament.selected_slot()?)?;
            Some((
                weapon.min_range,
                unit.geometry_info().bounding_circle_radius(),
                target.map_or(0.0, |obj| obj.geometry_info().bounding_circle_radius()),
            ))
        });
        let in_range = |point: Vec3| {
            if let Some((minimum, source_radius, target_radius)) = goal_window {
                crate::game_logic::weapon_bootstrap::is_goal_pos_within_attack_range(
                    point,
                    victim,
                    weapon_range,
                    minimum,
                    source_radius,
                    target_radius,
                )
            } else {
                let dx = point.x - victim.x;
                let dz = point.z - victim.z;
                dx * dx + dz * dz <= range * range
            }
        };
        let is_vehicle = attacker_id
            .and_then(|id| objects.lookup(&id))
            .is_some_and(|o| o.is_kind_of(KindOf::Vehicle));
        let seeker_inf = self.seeker_is_infantry;
        let ignore_owner = self.ignore_obstacle_id.map(|id| id.0);

        // Quick check: step toward victim (C++ i=1..10, delta * i * 0.5 * cell).
        {
            let mut delta = Vec3::new(victim.x - from.x, 0.0, victim.z - from.z);
            let len = (delta.x * delta.x + delta.z * delta.z).sqrt();
            if len > f32::EPSILON {
                delta = delta / len * cell_size;
                // Half a cell is where he already stands: he would arrive before
                // setting off and ask again. AIPathfind.cpp:10573 starts at one.
                for i in 2..10 {
                    let test = from + delta * (i as f32 * 0.5);
                    let cell = self.grid.world_to_grid(test);
                    if !self.grid.is_valid_pos(cell)
                        || !self.grid.cell_passable_for_ignoring(
                            cell,
                            surfaces,
                            is_crusher,
                            ignore_owner,
                        )
                    {
                        break;
                    }
                    let ignored_cell = ignore_owner.is_some_and(|id| {
                        self.grid.cell_type(cell) == PathfindCellType::Obstacle
                            && self
                                .grid
                                .obstacle_owner(cell)
                                .is_some_and(|(owner, _, _)| owner == id)
                    });
                    let destination_ok = if let (Some(obj), Some(radius)) = (attacker, destination_radius) {
                        self.grid.check_destination_for_object(
                            cell, layer, radius, center_in_cell, obj, objects,
                        )
                    } else {
                        ignored_cell || self.grid.destination_cell_ok(
                            cell,
                            surfaces,
                            is_crusher,
                            seeker_player,
                            crusher_level,
                            layer,
                            ground_source,
                        )
                    };
                    if !destination_ok {
                        break;
                    }
                    if !self.grid.human_extent_allows(cell, is_human) {
                        break;
                    }
                    if in_range(test)
                        && !self.is_attack_view_blocked_for(
                            test,
                            victim,
                            attacker,
                            target,
                            ground_source,
                        )
                    {
                        let path = self.find_path_ex_surfaces(
                            from,
                            test,
                            objects,
                            false,
                            surfaces,
                            is_crusher,
                            attacker_id,
                            ground_source,
                        );
                        self.grid.set_query_is_human(false);
                        return path;
                    }
                }
            }
        }

        // Hierarchical connectivity probe (C++ findClosestHierarchicalPath).
        self.sync_crate_astar();
        let attack_jumps = self.hierarchical_bridge_jumps();
        let attack_start = self.host_to_crate_coord(start);
        let attack_victim = self.host_to_crate_coord(victim_cell);
        if let Some(crate_pf) = self.crate_astar.as_mut() {
            crate_pf.finder.apply_hierarchical_zone_prune(
                attack_start,
                attack_victim,
                surfaces,
                is_crusher,
                &attack_jumps,
            );
        }

        const ATTACK_CELL_LIMIT: i32 = 2500;
        const COST_ORTHO: i32 = 10;
        const COST_DIAG: i32 = 14;
        let attack_dist_cells = ((range / cell_size).round() as i32) + 3;
        let attack_dist_cost_units = attack_dist_cells.max(0) * COST_ORTHO;
        if !self.grid.is_valid_pos(start) {
            self.grid.set_query_is_human(false);
            return None;
        }

        let deltas: [(i32, i32); 8] = [
            (1, 0),
            (0, 1),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, 1),
            (-1, -1),
            (1, -1),
        ];
        let mut scratch = std::mem::take(&mut self.attack_path_scratch);
        scratch.begin(self.grid.width, self.grid.height);
        scratch.open.push(std::cmp::Reverse((0, 0, start.x, start.y)));
        scratch.insert_g(start.x, start.y, 0);

        let mut cell_count = 0i32;
        let mut found_cell: Option<GridPos> = None;
        let mut closest_cell: Option<GridPos> = None;
        let mut closest_dist_sqr = f32::MAX;
        let half_cell_sqr = (cell_size * 0.5).powi(2);

        while let Some(std::cmp::Reverse((_f, g, cx, cy))) = scratch.open.pop() {
            if scratch.closed(cx, cy) {
                continue;
            }
            scratch.close(cx, cy);
            let cell = GridPos::new(cx, cy);
            let world =
                self.grid
                    .adjust_coord_to_cell_on_layer(cell, center_in_cell, layer, ground_source);
            let dest_ok = if let (Some(obj), Some(radius)) = (attacker, destination_radius) {
                self.grid.check_destination_for_object(
                    cell, layer, radius, center_in_cell, obj, objects,
                )
            } else {
                self.grid.destination_cell_ok(
                    cell,
                    surfaces,
                    is_crusher,
                    seeker_player,
                    crusher_level,
                    layer,
                    ground_source,
                )
            };
            if dest_ok {
                if in_range(world) {
                    let mut blocked = cell == start;
                    if !blocked {
                        let sdx = world.x - from.x;
                        let sdz = world.z - from.z;
                        if sdx * sdx + sdz * sdz < half_cell_sqr {
                            blocked = true;
                        }
                    }
                    if !blocked
                        && self.is_attack_view_blocked_for(
                            world,
                            victim,
                            attacker,
                            target,
                            ground_source,
                        )
                    {
                        blocked = true;
                    }
                    if !blocked {
                        found_cell = Some(cell);
                        break;
                    }
                }
                if self
                    .grid
                    .cell_passable_for_ignoring(cell, surfaces, is_crusher, ignore_owner)
                {
                    let ddx = (victim_cell.x - cx).abs() as f32;
                    let ddy = (victim_cell.y - cy).abs() as f32;
                    let d2 = ddx * ddx + ddy * ddy;
                    if d2 < closest_dist_sqr {
                        closest_dist_sqr = d2;
                        closest_cell = Some(cell);
                    }
                }
            }

            if cell_count >= ATTACK_CELL_LIMIT {
                continue;
            }
            cell_count += 1;
            // C++ checkChangeLayers: enqueue connect-layer same-xy at parent cost.
            if let Some(_link) = self.grid.connect_layer_of(cell, layer) {
                if !scratch.closed(cx, cy) && !scratch.g(cx, cy).is_some_and(|og| g >= og) {
                    scratch.insert_g(cx, cy, g);
                    if cx != start.x || cy != start.y {
                        scratch.set_parent(cx, cy, cx, cy);
                    }
                    scratch.open.push(std::cmp::Reverse((g, g, cx, cy)));
                }
            }
            let mut neighbor_flags = [false; 8];
            for (i, &(dx, dy)) in deltas.iter().enumerate() {
                let nx = cx + dx;
                let ny = cy + dy;
                let nc = GridPos::new(nx, ny);
                if !self.grid.is_valid_pos(nc) || scratch.closed(nx, ny) {
                    continue;
                }
                if !self.grid.human_extent_allows(nc, is_human) {
                    continue;
                }
                if PathfindingGrid::skip_diagonal_if_squeezed(i, &neighbor_flags) {
                    continue;
                }
                if !self
                    .grid
                    .cell_passable_for_ignoring(nc, surfaces, is_crusher, ignore_owner)
                    && !(self.grid.is_obstacle_fence(nc) && is_crusher)
                {
                    continue;
                }
                neighbor_flags[i] = true;
                let mut step = if i >= 4 { COST_DIAG } else { COST_ORTHO };
                match self
                    .grid
                    .attack_step_occupancy(nc, start, seeker_inf, is_vehicle, layer)
                {
                    None => continue,
                    Some(extra) => step += extra,
                }
                if self.grid.is_pinched(nc) {
                    step += COST_ORTHO + COST_DIAG;
                }
                if let Some(crate_pf) = self.crate_astar.as_ref() {
                    if !crate_pf.finder.is_zone_passable(GridCoord::new(nx, ny)) {
                        step += 100 * COST_ORTHO;
                    }
                }
                if !is_human {
                    step = (step + self.grid.tactical_cost(nc, layer, seeker_inf)).max(1);
                }
                let ng = g + step;
                if scratch.g(nx, ny).is_some_and(|og| ng >= og) {
                    continue;
                }
                scratch.insert_g(nx, ny, ng);
                scratch.set_parent(nx, ny, cx, cy);
                let hdx = (nx - victim_cell.x) as f32;
                let hdy = (ny - victim_cell.y) as f32;
                let heu = (COST_ORTHO as f32) * (hdx * hdx + hdy * hdy).sqrt();
                let h_rem = (heu - (attack_dist_cost_units as f32) / 2.0).max(0.0);
                let f_cost = ng + h_rem as i32;
                scratch.open.push(std::cmp::Reverse((f_cost, ng, nx, ny)));
            }
        }

        let allocated_cells = scratch.allocated;
        let Some(mut goal_cell) = found_cell.or(closest_cell) else {
            self.note_cells_allocated(allocated_cells);
            self.attack_path_scratch = scratch;
            self.grid.set_query_is_human(false);
            return None;
        };
        // C++ vehicle strip-back: walk parent chain ≤12; last blocked → parent.
        if is_vehicle {
            let mut chain: Vec<GridPos> = Vec::new();
            let mut cur = (goal_cell.x, goal_cell.y);
            chain.push(GridPos::new(cur.0, cur.1));
            while let Some(p) = scratch.parent(cur.0, cur.1) {
                chain.push(GridPos::new(p.0, p.1));
                cur = p;
                if chain.len() > 64 {
                    break;
                }
            }
            let mut last_blocked: Option<GridPos> = None;
            let mut use_large = false;
            let large_r = (self.seeker_path_diameter.max(1) / 2).max(1);
            for (idx, c) in chain.iter().enumerate() {
                if idx >= 12 {
                    break;
                }
                let r = if use_large { large_r } else { 0 };
                let mut fixed = 0u16;
                let mut goal_m = 0u16;
                let mut crush = 0u8;
                for dx in -r..=r {
                    for dy in -r..=r {
                        let n = GridPos::new(c.x + dx, c.y + dy);
                        if !self.grid.is_valid_pos(n) {
                            continue;
                        }
                        let b = self.grid.occupancy_bits(n, layer);
                        fixed |= b.fixed;
                        goal_m |= b.goal;
                        crush = crush.max(b.crushable);
                    }
                }
                // Relations are resolved for the bound seeker (OCC_ALLY).
                let friend = if seeker_player.is_some() { OCC_ALLY } else { 0 };
                let enemy_fixed = seeker_player.is_some()
                    && (fixed & !friend) != 0
                    && (crusher_level == 0 || crusher_level <= crush);
                let mut blocked_by_allies = (fixed & friend) != 0 || (goal_m & friend) != 0;
                let occupant = objects.registered_values().find(|o| {
                    let gp = self.grid.world_to_grid(o.get_position());
                    (gp.x - c.x).abs() <= r && (gp.y - c.y).abs() <= r
                });
                let unit_idle = occupant
                    .is_some_and(|o| matches!(o.ai_state(), crate::game_logic::AIState::Idle));
                if unit_idle {
                    blocked_by_allies = false;
                }
                let move_ok =
                    self.grid
                        .cell_passable_for_ignoring(*c, surfaces, is_crusher, ignore_owner)
                        || (self.grid.is_obstacle_fence(*c) && is_crusher);
                if !move_ok || enemy_fixed || blocked_by_allies {
                    last_blocked = Some(*c);
                    use_large = true;
                } else {
                    use_large = false;
                }
            }
            if let Some(lb) = last_blocked {
                if let Some((px, py)) = scratch.parent(lb.x, lb.y) {
                    goal_cell = GridPos::new(px, py);
                } else {
                    goal_cell = lb;
                }
            }
        }
        let goal = self.grid.adjust_coord_to_cell_on_layer(
            goal_cell,
            center_in_cell,
            layer,
            ground_source,
        );
        self.note_cells_allocated(allocated_cells);
        self.attack_path_scratch = scratch;
        let path = self.find_path_ex_surfaces(
            from,
            goal,
            objects,
            false,
            surfaces,
            is_crusher,
            attacker_id,
            ground_source,
        );
        self.grid.set_query_is_human(false);
        path
    }

    /// C++ `computeNormalRadialOffset` residual (AIPathfind.cpp) on host XZ ground plane.
    pub fn compute_normal_radial_offset_xz(
        from: Vec3,
        to: Vec3,
        obj_pos: Vec3,
        radius: f32,
    ) -> Vec3 {
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let obj_dx = obj_pos.x - from.x;
        let obj_dz = obj_pos.z - from.z;
        let cross = dx * obj_dz - dz * obj_dx;
        let (mut nx, mut nz) = if cross > 0.0 { (dz, -dx) } else { (-dz, dx) };
        let len = (nx * nx + nz * nz).sqrt();
        if len > 0.0001 {
            nx /= len;
            nz /= len;
        } else {
            nx = 1.0;
            nz = 0.0;
        }
        Vec3::new(obj_pos.x + nx * radius, obj_pos.y, obj_pos.z + nz * radius)
    }

    /// Leftover `tall_buildings.rs`: bounding circle + 2 pathfind cells.
    pub(super) fn aircraft_path_around_radius(obj: &Object) -> Option<f32> {
        if !obj.is_alive() || !obj.is_kind_of(crate::game_logic::KindOf::AircraftPathAround) {
            return None;
        }
        let geom = (*obj.geometry_info());
        let r = if geom.authored {
            geom.bounding_circle_radius()
        } else {
            obj.display.selection_radius.max(0.0)
        };
        Some(r + 2.0 * 10.0)
    }

    /// Leftover `find_tall_building_along_segment`: AIRCRAFT_PATH_AROUND only.
    pub(super) fn find_tall_building_along_segment(
        from: Vec3,
        to: Vec3,
        objects: HostObjectRead<'_>,
        ignore: Option<ObjectId>,
    ) -> Option<(ObjectId, Vec3, f32)> {
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let len = (dx * dx + dz * dz).sqrt();
        if len < 0.01 {
            return None;
        }
        let steps = ((len / 5.0).ceil() as i32).clamp(1, 256);
        let mut best: Option<(ObjectId, Vec3, f32, f32)> = None;
        for obj in objects.registered_values() {
            if ignore == Some(obj.id) {
                continue;
            }
            let Some(radius) = Self::aircraft_path_around_radius(obj) else {
                continue;
            };
            let p = obj.get_position();
            let t = (((p.x - from.x) * dx + (p.z - from.z) * dz) / (len * len)).clamp(0.0, 1.0);
            let cx = from.x + dx * t;
            let cz = from.z + dz * t;
            let dist = ((p.x - cx) * (p.x - cx) + (p.z - cz) * (p.z - cz)).sqrt();
            if dist > radius {
                continue;
            }
            match best {
                Some((_, _, _, bt)) if t >= bt => {}
                _ => best = Some((obj.id, p, radius, t)),
            }
        }
        if let Some((id, p, r, _)) = best {
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let sx = from.x + dx * t;
                let sz = from.z + dz * t;
                let d = ((p.x - sx) * (p.x - sx) + (p.z - sz) * (p.z - sz)).sqrt();
                if d <= r {
                    return Some((id, p, r));
                }
            }
        }
        None
    }

    /// C++ `Pathfinder::segmentIntersectsTallBuilding` residual (host XZ).
    /// Returns optional nudged `to` plus three insert waypoints.
    pub fn segment_intersects_tall_building(
        from: Vec3,
        mut to: Vec3,
        objects: HostObjectRead<'_>,
        ignore: Option<ObjectId>,
    ) -> Option<(Vec3, Vec3, Vec3, Vec3)> {
        let mut from_pos = from;
        let mut to_pos = to;
        for _ in 0..2 {
            let Some((_id, bldg_pos, radius)) =
                Self::find_tall_building_along_segment(from_pos, to_pos, objects, ignore)
            else {
                return None;
            };

            // If to inside radius, push out and retry.
            let mut delta_x = to_pos.x - bldg_pos.x;
            let mut delta_z = to_pos.z - bldg_pos.z;
            let mut len = (delta_x * delta_x + delta_z * delta_z).sqrt();
            if len <= radius * 0.98 {
                if len < 0.1 {
                    delta_x = 1.0;
                    delta_z = 0.0;
                    len = 1.0;
                }
                delta_x = delta_x / len * radius;
                delta_z = delta_z / len * radius;
                to_pos.x = bldg_pos.x + delta_x;
                to_pos.z = bldg_pos.z + delta_z;
                to = to_pos;
                continue;
            }

            // If from inside radius, push from out.
            delta_x = from_pos.x - bldg_pos.x;
            delta_z = from_pos.z - bldg_pos.z;
            len = (delta_x * delta_x + delta_z * delta_z).sqrt();
            if len <= radius * 0.98 {
                if len < 0.1 {
                    delta_x = 1.0;
                    delta_z = 0.0;
                    len = 1.0;
                }
                delta_x = delta_x / len * radius;
                delta_z = delta_z / len * radius;
                from_pos.x = bldg_pos.x + delta_x;
                from_pos.z = bldg_pos.z + delta_z;
            }

            let insert2 = Self::compute_normal_radial_offset_xz(from_pos, to_pos, bldg_pos, radius);
            let insert1 =
                Self::compute_normal_radial_offset_xz(from_pos, insert2, bldg_pos, radius);
            let insert3 = Self::compute_normal_radial_offset_xz(insert2, to_pos, bldg_pos, radius);
            return Some((to, insert1, insert2, insert3));
        }
        None
    }

    /// C++ `AIUpdateInterface::getBuildingToNotPathAround` (Chinook combat-drop).
    pub(super) fn building_to_not_path_around(
        objects: HostObjectRead<'_>,
        seeker: Option<ObjectId>,
    ) -> Option<ObjectId> {
        let obj = seeker.and_then(|id| objects.lookup(&id))?;
        let ai = obj.aircraft.chinook_ai.as_ref()?;
        use generals_sim::chinook::ChinookAiState;
        if matches!(
            ai.state,
            ChinookAiState::MoveToCombatDrop | ChinookAiState::DoCombatDrop
        ) {
            ai.combat_drop_target.map(ObjectId)
        } else {
            None
        }
    }

    /// C++ aircraft tall-building path detour residual: walk path segments and
    /// insert radial offsets when AIRCRAFT_PATH_AROUND / tall structures clip.
    pub fn detour_path_around_tall_buildings(
        path: &[Vec3],
        objects: HostObjectRead<'_>,
    ) -> Vec<Vec3> {
        Self::detour_path_around_tall_buildings_ignoring(path, objects, None)
    }

    /// Leftover `get_aircraft_path` segment walk (`limit=20`, insert n1,n2,n3).
    pub fn detour_path_around_tall_buildings_ignoring(
        path: &[Vec3],
        objects: HostObjectRead<'_>,
        ignore: Option<ObjectId>,
    ) -> Vec<Vec3> {
        if path.len() < 2 {
            return path.to_vec();
        }
        let mut waypoints = path.to_vec();
        let mut limit = 20i32;
        let mut idx = 0usize;
        while idx + 1 < waypoints.len() && limit >= 0 {
            let cur = waypoints[idx];
            let next = waypoints[idx + 1];
            if let Some((nudged_to, n1, n2, n3)) =
                Self::segment_intersects_tall_building(cur, next, objects, ignore)
            {
                waypoints[idx + 1] = nudged_to;
                waypoints.insert(idx + 1, n3);
                waypoints.insert(idx + 1, n2);
                waypoints.insert(idx + 1, n1);
                idx += 2;
            } else {
                idx += 1;
            }
            limit -= 1;
        }
        waypoints
    }

    pub fn find_path(
        &mut self,
        start: Vec3,
        goal: Vec3,
        objects: HostObjectRead<'_>,
        ground_source: &PathfindingGround<'_>,
    ) -> Option<PathRoute> {
        self.find_path_ex(start, goal, objects, false, None, ground_source)
    }
    /// Leftover C++ `circleClipsTallBuilding` / `circle_clips_tall_building`:
    /// AIRCRAFT_PATH_AROUND + normal offset.
    pub fn circle_clips_tall_building(
        from: Vec3,
        to: Vec3,
        circle_radius: f32,
        objects: HostObjectRead<'_>,
        ignore: Option<ObjectId>,
    ) -> Option<Vec3> {
        let mut best: Option<(ObjectId, Vec3, f32, f32)> = None;
        for obj in objects.registered_values() {
            if ignore == Some(obj.id) {
                continue;
            }
            let Some(bldg_r) = Self::aircraft_path_around_radius(obj) else {
                continue;
            };
            let p = obj.get_position();
            let dx = p.x - to.x;
            let dz = p.z - to.z;
            let d = (dx * dx + dz * dz).sqrt();
            if d > circle_radius {
                continue;
            }
            match best {
                Some((_, _, _, bd)) if d >= bd => {}
                _ => best = Some((obj.id, p, bldg_r, d)),
            }
        }
        let Some((tall_id, bldg_pos, bldg_r, _)) = best else {
            return None;
        };
        let mut adjust =
            Self::compute_normal_radial_offset_xz(from, to, bldg_pos, circle_radius + bldg_r);
        adjust.y = to.y;
        // Leftover second AIRCRAFT_PATH_AROUND near adjust_to.
        let mut other: Option<(Vec3, f32, f32)> = None;
        for obj in objects.registered_values() {
            if ignore == Some(obj.id) || obj.id == tall_id {
                continue;
            }
            let Some(bldg_r) = Self::aircraft_path_around_radius(obj) else {
                continue;
            };
            let p = obj.get_position();
            let dx = p.x - adjust.x;
            let dz = p.z - adjust.z;
            let d = (dx * dx + dz * dz).sqrt();
            if d > circle_radius {
                continue;
            }
            match other {
                Some((_, _, bd)) if d >= bd => {}
                _ => other = Some((p, bldg_r, d)),
            }
        }
        if let Some((op, or, _)) = other {
            let tmp = adjust;
            adjust = Self::compute_normal_radial_offset_xz(from, tmp, op, circle_radius + or);
            adjust.y = to.y;
        }
        Some(adjust)
    }

    /// Leftover XY + Z-up from host XZ + Y-up.
    pub(super) fn leftover_coord_from_host(v: Vec3) -> glam::Vec3 {
        glam::Vec3::new(v.x, v.z, v.y)
    }

    pub(super) fn leftover_host_from_coord(c: glam::Vec3) -> Vec3 {
        Vec3::new(c.x, c.z, c.y)
    }

    /// C++ AIUpdate.cpp:1663–1671 observes the receiving maximum boundary.
    /// Keep the existing adapter's readiness gate; an explicit mapless profile
    /// uses this grid's declared bounds rather than discovering another world.
    pub fn leftover_should_force_direct_path_for_off_map_start(
        &self,
        start: Vec3,
        dest: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let extent = ground_source
            .maximum_pathfind_extent()
            .filter(|extent| extent.hi.x > extent.lo.x && extent.hi.y > extent.lo.y)
            .unwrap_or_else(|| {
                let lo = Vec3::new(self.grid.origin.x, self.grid.origin.z, 0.0);
                let hi = lo + Vec3::new(self.grid.world_extent_w, self.grid.world_extent_h, 0.0);
                generals_game_domain::primitives::Region3D::new(lo, hi)
            });
        generals_sim::pathfinding::off_map_quick_path(
            &extent,
            Self::leftover_coord_from_host(start),
            Self::leftover_coord_from_host(dest),
        )
    }

    /// Leftover `should_use_direct_path_for_line_passable_non_final_goal` leftover-installed
    /// onto live terrain (pinched + passable, no occupancy). Does not consult leftover
    /// `the_ai` pathfinder — that grid is not the live map.
    pub fn leftover_should_use_direct_path_for_line_passable_non_final_goal(
        &self,
        is_final_goal: bool,
        start: Vec3,
        dest: Vec3,
        surfaces: u32,
        _ignore_obstacle: Option<ObjectId>,
    ) -> bool {
        if is_final_goal || surfaces == 0 {
            return false;
        }
        let from = self.grid.world_to_grid(start);
        let to = self.grid.world_to_grid(dest);
        // C++ computePath (AIUpdate.cpp:1692) calls isLinePassable
        // with allowPinched true.
        self.grid
            .leftover_is_line_passable_for_surfaces(from, to, surfaces, true)
    }

    /// C++ group infantry `isLinePassable` (`AIGroup.cpp:603-605`).
    /// Surfaces come from that unit. Pinched cells are allowed. This does
    /// not apply `getLayer()`.
    pub fn line_passable_for_surfaces(&self, from: Vec3, to: Vec3, surfaces: u32) -> bool {
        let mask = if surfaces != 0 {
            surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let a = self.grid.world_to_grid(from);
        let b = self.grid.world_to_grid(to);
        self.grid
            .leftover_is_line_passable_for_surfaces(a, b, mask, true)
    }
    /// C++ `computeQuickPath` two-node start+dest leftover-installed on host Y-up.
    pub fn leftover_compute_quick_path_nodes(start: Vec3, dest: Vec3) -> Vec<Vec3> {
        let points = generals_sim::pathfinding::quick_path_points(
            Self::leftover_coord_from_host(start),
            Self::leftover_coord_from_host(dest),
        );
        points.map(Self::leftover_host_from_coord).to_vec()
    }
}
