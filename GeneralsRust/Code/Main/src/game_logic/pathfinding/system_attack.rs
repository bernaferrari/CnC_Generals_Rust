use super::closest_cost::{COST_DIAG, COST_ORTHO};
use super::*;
use std::cmp::Reverse;

const GROUND: PathfindLayerEnum = PathfindLayerEnum::Ground;

/// The stamp alone identifies discovered cells. Only a successful relaxation
/// can publish a cell, and every published cell except the start has a parent.
#[derive(Clone, Copy, Debug)]
struct AttackPathSlot {
    stamp: u32,
    cost: i32,
    parent: GridPos,
    closed: bool,
}

/// Each newly discovered cell counts once against the frame budget, even if
/// the open list later gets a cheaper route to it.
#[derive(Debug, Default)]
pub(super) struct AttackPathScratch {
    open: BinaryHeap<Reverse<(i32, i32, i32, i32)>>,
    slots: Vec<AttackPathSlot>,
    stamp: u32,
    width: usize,
    allocated: usize,
}

impl AttackPathScratch {
    fn begin(&mut self, grid: &PathfindingGrid, start: GridPos) {
        self.stamp = self.stamp.wrapping_add(1);
        if self.stamp == 0 {
            self.slots.clear();
            self.stamp = 1;
        }
        self.width = grid.width as usize;
        self.slots.resize(
            self.width * grid.height as usize,
            AttackPathSlot {
                stamp: 0,
                cost: 0,
                parent: start,
                closed: false,
            },
        );
        self.open.clear();
        self.allocated = 0;
        self.relax(start, start, 0, || 0);
    }

    #[inline]
    fn idx(&self, cell: GridPos) -> usize {
        cell.y as usize * self.width + cell.x as usize
    }

    #[inline]
    fn closed(&self, cell: GridPos) -> bool {
        let slot = &self.slots[self.idx(cell)];
        slot.stamp == self.stamp && slot.closed
    }

    /// Preserve the original (total, cost, x, y) tie order.
    #[inline]
    fn relax(
        &mut self,
        cell: GridPos,
        parent: GridPos,
        cost: i32,
        heuristic: impl FnOnce() -> i32,
    ) {
        let index = self.idx(cell);
        let slot = &mut self.slots[index];
        if slot.stamp != self.stamp {
            self.allocated += 1;
        } else if cost >= slot.cost {
            return;
        }
        *slot = AttackPathSlot {
            stamp: self.stamp,
            cost,
            parent,
            closed: false,
        };
        self.open
            .push(Reverse((cost + heuristic(), cost, cell.x, cell.y)));
    }

    fn next_cell(&mut self) -> Option<(GridPos, i32)> {
        while let Some(Reverse((_, cost, x, y))) = self.open.pop() {
            let cell = GridPos::new(x, y);
            let idx = self.idx(cell);
            let slot = &mut self.slots[idx];
            if !slot.closed {
                slot.closed = true;
                return Some((cell, cost));
            }
        }
        None
    }

    fn parent(&self, cell: GridPos) -> Option<GridPos> {
        let parent = self.slots[self.idx(cell)].parent;
        (parent != cell).then_some(parent)
    }
}

/// Both the direct approach and A* must use the same attacker footprint,
/// weapon window, and target. A bridge retains its caller-supplied aim point.
struct AttackQuery<'a> {
    objects: HostObjectRead<'a>,
    ground: &'a PathfindingGround<'a>,
    attacker: Option<&'a Object>,
    target: Option<&'a Object>,
    from: Vec3,
    victim: Vec3,
    start: GridPos,
    victim_cell: GridPos,
    surfaces: u32,
    is_crusher: bool,
    is_vehicle: bool,
    weapon_range: f32,
    search_range: f32,
    destination_radius: i32,
    goal_window: Option<(f32, f32, f32)>,
}

impl AttackQuery<'_> {
    fn in_range(&self, point: Vec3) -> bool {
        if let Some((minimum, source_radius, target_radius)) = self.goal_window {
            crate::game_logic::weapon_bootstrap::is_goal_pos_within_attack_range(
                point,
                self.victim,
                self.weapon_range,
                minimum,
                source_radius,
                target_radius,
            )
        } else {
            let dx = point.x - self.victim.x;
            let dz = point.z - self.victim.z;
            dx * dx + dz * dz <= self.search_range * self.search_range
        }
    }

    fn visible(&self, system: &PathfindingSystem, point: Vec3) -> bool {
        !system.is_attack_view_blocked_for(
            point,
            self.victim,
            self.attacker,
            self.target,
            self.ground,
        )
    }

    fn position(&self, system: &PathfindingSystem, cell: GridPos) -> Vec3 {
        system.grid.adjust_coord_to_cell_on_layer(
            cell,
            system.seeker_center_in_cell,
            GROUND,
            self.ground,
        )
    }

    fn passable(&self, system: &PathfindingSystem, cell: GridPos) -> bool {
        system.grid.cell_passable_for_ignoring(
            cell,
            self.surfaces,
            self.is_crusher,
            system.ignore_obstacle_id.map(|id| id.0),
        )
    }

    fn can_step(&self, system: &PathfindingSystem, cell: GridPos) -> bool {
        self.passable(system, cell) || (self.is_crusher && system.grid.is_obstacle_fence(cell))
    }

    fn destination_ok(&self, system: &PathfindingSystem, cell: GridPos, direct: bool) -> bool {
        let grid = &system.grid;
        if let Some(attacker) = self.attacker {
            return grid.check_destination_for_object(
                cell,
                GROUND,
                self.destination_radius,
                system.seeker_center_in_cell,
                attacker,
                self.objects,
            );
        }
        // Only the direct probe without an actor accepts an ignored obstacle.
        if direct
            && let Some(ignored) = system.ignore_obstacle_id
            && grid.cell_type(cell) == PathfindCellType::Obstacle
            && grid
                .obstacle_owner(cell)
                .is_some_and(|(owner, _, _)| owner == ignored.0)
        {
            return true;
        }
        grid.destination_cell_ok(
            cell,
            self.surfaces,
            self.is_crusher,
            system.seeker_player,
            system.seeker_crusher_level,
            GROUND,
            self.ground,
        )
    }

    fn direct_goal(&self, system: &PathfindingSystem) -> Option<Vec3> {
        let grid = &system.grid;
        let delta = Vec3::new(
            self.victim.x - self.from.x,
            0.0,
            self.victim.z - self.from.z,
        );
        let len = (delta.x * delta.x + delta.z * delta.z).sqrt();
        if len > f32::EPSILON {
            let step = delta / len * grid.grid_size();
            // Half a cell counts as already arrived. Start a full cell away.
            for i in 2..10 {
                let test = self.from + step * (i as f32 * 0.5);
                let cell = grid.world_to_grid(test);
                if !grid.is_valid_pos(cell)
                    || !self.passable(system, cell)
                    || !self.destination_ok(system, cell, true)
                    || !grid.human_extent_allows(cell, system.seeker_is_human)
                {
                    break;
                }
                if self.in_range(test) && self.visible(system, test) {
                    return Some(test);
                }
            }
        }
        None
    }

    fn search_goal(&self, system: &mut PathfindingSystem) -> Option<Vec3> {
        system.sync_crate_astar();
        let jumps = system.hierarchical_bridge_jumps();
        let start = system.host_to_crate_coord(self.start);
        let victim = system.host_to_crate_coord(self.victim_cell);
        if let Some(pf) = system.crate_astar.as_mut() {
            pf.finder.apply_hierarchical_zone_prune(
                start,
                victim,
                self.surfaces,
                self.is_crusher,
                &jumps,
            );
        }
        if !system.grid.is_valid_pos(self.start) {
            return None;
        }

        let mut scratch = std::mem::take(&mut system.attack_path_scratch);
        scratch.begin(&system.grid, self.start);
        let goal = self.search(system, &mut scratch).map(|mut cell| {
            if self.is_vehicle {
                cell = self.strip_back(system, &scratch, cell);
            }
            self.position(system, cell)
        });
        system.note_cells_allocated(scratch.allocated);
        system.attack_path_scratch = scratch;
        goal
    }

    fn search(
        &self,
        system: &PathfindingSystem,
        scratch: &mut AttackPathScratch,
    ) -> Option<GridPos> {
        const ATTACK_CELL_LIMIT: usize = 2500;
        let size = system.grid.grid_size();
        let half_cell_sqr = (size * 0.5).powi(2);
        let attack_dist = ((self.search_range / size).round() as i32 + 3).max(0) * COST_ORTHO;
        let mut closest = None;
        let mut closest_dist_sqr = f32::MAX;
        let mut expanded = 0;
        while let Some((cell, cost)) = scratch.next_cell() {
            let world = self.position(system, cell);
            if self.destination_ok(system, cell, false) {
                let dx = world.x - self.from.x;
                let dz = world.z - self.from.z;
                let too_close = dx * dx + dz * dz < half_cell_sqr;
                if self.in_range(world)
                    && cell != self.start
                    && !too_close
                    && self.visible(system, world)
                {
                    return Some(cell);
                }
                if self.passable(system, cell) {
                    let dist_sqr = self.distance_squared(cell);
                    if dist_sqr < closest_dist_sqr {
                        closest_dist_sqr = dist_sqr;
                        closest = Some(cell);
                    }
                }
            }
            // After 2500 expansions still examine the open list for destinations.
            if expanded < ATTACK_CELL_LIMIT {
                expanded += 1;
                self.expand(system, scratch, cell, cost, attack_dist);
            }
        }
        closest
    }

    fn distance_squared(&self, cell: GridPos) -> f32 {
        let dx = (cell.x - self.victim_cell.x) as f32;
        let dy = (cell.y - self.victim_cell.y) as f32;
        dx * dx + dy * dy
    }

    fn expand(
        &self,
        system: &PathfindingSystem,
        scratch: &mut AttackPathScratch,
        cell: GridPos,
        cost: i32,
        attack_dist: i32,
    ) {
        let grid = &system.grid;
        let mut neighbor_flags = [false; 8];
        for (i, (dx, dy)) in NEIGHBOR_STEPS.into_iter().enumerate() {
            let next = GridPos::new(cell.x + dx, cell.y + dy);
            if !grid.is_valid_pos(next)
                || scratch.closed(next)
                || !grid.human_extent_allows(next, system.seeker_is_human)
                || PathfindingGrid::skip_diagonal_if_squeezed(i, &neighbor_flags)
                || !self.can_step(system, next)
            {
                continue;
            }
            neighbor_flags[i] = true;
            let Some(extra) = grid.attack_step_occupancy(
                next,
                self.start,
                system.seeker_is_infantry,
                self.is_vehicle,
                GROUND,
            ) else {
                continue;
            };
            let mut step = if i >= 4 { COST_DIAG } else { COST_ORTHO };
            step += extra;
            if grid.is_pinched(next) {
                step += COST_ORTHO + COST_DIAG;
            }
            if system
                .crate_astar
                .as_ref()
                .is_some_and(|pf| !pf.finder.is_zone_passable(GridCoord::new(next.x, next.y)))
            {
                step += 100 * COST_ORTHO;
            }
            if !system.seeker_is_human {
                step = (step + grid.tactical_cost(next, GROUND, system.seeker_is_infantry)).max(1);
            }
            scratch.relax(next, cell, cost + step, || {
                let estimate = COST_ORTHO as f32 * self.distance_squared(next).sqrt();
                (estimate - attack_dist as f32 / 2.0).max(0.0) as i32
            });
        }
    }

    /// Check at most twelve cells back from the goal, widening the check
    /// immediately after a blockage. Stop one parent before the last blockage.
    fn strip_back(
        &self,
        system: &PathfindingSystem,
        scratch: &AttackPathScratch,
        goal: GridPos,
    ) -> GridPos {
        let large = (system.seeker_path_diameter / 2).max(1);
        let mut radius = 0;
        let mut result = goal;
        for cell in std::iter::successors(Some(goal), |&c| scratch.parent(c)).take(12) {
            if !self.can_step(system, cell) || self.occupied(system, cell, radius) {
                result = scratch.parent(cell).unwrap_or(cell);
                radius = large;
            } else {
                radius = 0;
            }
        }
        result
    }

    fn occupied(&self, system: &PathfindingSystem, cell: GridPos, radius: i32) -> bool {
        if system.seeker_player.is_none() {
            return false;
        }
        let grid = &system.grid;
        let mut fixed = 0u16;
        let mut goals = 0u16;
        let mut crush = 0u8;
        for dx in -radius..=radius {
            for dy in -radius..=radius {
                let n = GridPos::new(cell.x + dx, cell.y + dy);
                if grid.is_valid_pos(n) {
                    let bits = grid.occupancy_bits(n, GROUND);
                    fixed |= bits.fixed;
                    goals |= bits.goal;
                    crush = crush.max(bits.crushable);
                }
            }
        }
        if fixed & !OCC_ALLY != 0 && system.seeker_crusher_level <= crush {
            return true;
        }
        // Only an ally blockage can be waived by an idle occupant. Preserve
        // the registered order when checking the first overlapping actor.
        (fixed | goals) & OCC_ALLY != 0
            && !self
                .objects
                .registered_values()
                .find(|o| {
                    let p = grid.world_to_grid(o.get_position());
                    (p.x - cell.x).abs() <= radius && (p.y - cell.y).abs() <= radius
                })
                .is_some_and(|o| matches!(o.ai_state(), crate::game_logic::AIState::Idle))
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
            from,
            victim,
            None,
            weapon_range,
            objects,
            is_crusher,
            mover,
            ground_source,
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
        self.bind_seeker_from_mover(objects, mover);
        self.apply_seeker_human_flag(objects);
        self.seeker_crusher_level = self.seeker_crusher_level.max(u8::from(is_crusher));
        let is_crusher = self.seeker_crusher_level > 0;
        self.grid
            .set_query_footprint(self.seeker_path_diameter, is_crusher);
        self.grid.query_seeker_id = self.seeker_id.map(|id| id.0).unwrap_or(0);

        let attacker = mover.and_then(|id| objects.lookup(&id));
        let target = victim_id.and_then(|id| objects.lookup(&id));
        let victim = target
            .filter(|o| !o.is_kind_of(KindOf::Bridge))
            .map_or(victim, |o| o.get_position());
        let cell_size = self.grid.grid_size();
        let source_radius = attacker.map_or(0.0, |o| o.geometry_info().bounding_circle_radius());
        let goal_window = attacker.and_then(|unit| {
            let weapon = unit.armament.slot(unit.armament.selected_slot()?)?;
            Some((
                weapon.min_range,
                source_radius,
                target.map_or(0.0, |obj| obj.geometry_info().bounding_circle_radius()),
            ))
        });
        let query = AttackQuery {
            objects,
            ground: ground_source,
            attacker,
            target,
            from,
            victim,
            start: self
                .grid
                .cell_for_unit_position(from, self.seeker_center_in_cell),
            victim_cell: self.grid.world_to_grid(victim),
            surfaces: attacker
                .map(|o| o.motion.locomotor.locomotor_surfaces)
                .filter(|&s| s != 0)
                .unwrap_or(SURFACE_GROUND),
            is_crusher,
            is_vehicle: self.seeker_id.is_some()
                && attacker.is_some_and(|o| o.is_kind_of(KindOf::Vehicle)),
            weapon_range,
            search_range: weapon_range.max(cell_size),
            destination_radius: PathfindingGrid::radius_and_center(source_radius, cell_size).0,
            goal_window,
        };
        let goal = query.direct_goal(self).or_else(|| query.search_goal(self));
        let path = goal.and_then(|point| {
            self.find_path_ex_surfaces(
                from,
                point,
                objects,
                false,
                query.surfaces,
                is_crusher,
                self.seeker_id,
                ground_source,
            )
        });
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
