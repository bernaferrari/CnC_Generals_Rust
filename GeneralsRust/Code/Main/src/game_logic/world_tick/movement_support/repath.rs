use super::*;

impl GameLogic {
    // AIUpdate.cpp:1731-1748. Plan against the same pre-movement world
    // for the whole group, then apply retries and concessions in order.
    pub(super) fn refresh_movement_routes(&mut self, object_ids: &[ObjectId]) {
        // C++ m_isBlockedAndStuck → patchPath; requestSafePath → findSafePath Dijkstra.
        let mut repaths: Vec<(ObjectId, crate::game_logic::pathfinding::PathRoute, bool)> =
            Vec::new();
        let mut concessions: Vec<(ObjectId, bool, u32, bool, f32)> = Vec::new();
        let mut yield_stuck: Vec<ObjectId> = Vec::new();
        let mut drop_paths: Vec<ObjectId> = Vec::new();
        let mut quick_miss: Vec<ObjectId> = Vec::new();
        let mut quick_retry: Vec<(ObjectId, bool)> = Vec::new();
        let mut closest_paths: Vec<ObjectId> = Vec::new();
        for &id in object_ids {
            let Some(obj) = self.objects.get(&id) else {
                continue;
            };
            if obj.is_kind_of(KindOf::Immobile)
                || obj.is_disabled()
                || obj.host_skip_dead_locomotor()
                || obj
                    .artillery_barrage_transport
                    .as_ref()
                    .is_some_and(HostArtilleryBarrageFlightData::uses_wing_physics)
                || self.authored_paradrop_owns_motion(id, obj)
            {
                continue;
            }
            let surfaces = if obj.locomotor_surfaces != 0 {
                obj.locomotor_surfaces
            } else {
                generals_sim::pathfinding::SURFACE_GROUND
            };
            let is_crusher = obj.crusher_level > 0;
            if obj.is_safe_path {
                if let Some(rep) = obj.requested_victim_id {
                    let from = obj.get_position();
                    let vision = obj.vision_range.max(50.0);
                    let rep2 = obj.safe_path_repulsor2;
                    let fallback = obj.movement_yield.move_away_destination.unwrap_or(from);
                    let is_human = obj
                        .owner_player_id
                        .and_then(|pid| self.get_player(pid))
                        .map(|player| player.is_human)
                        .unwrap_or(true);
                    let rep_pos = self
                        .objects
                        .get(&rep)
                        .map(|r| r.get_position())
                        .unwrap_or(fallback);
                    let rep2_pos = rep2
                        .and_then(|rid| self.objects.get(&rid).map(|r| r.get_position()))
                        .unwrap_or(rep_pos);
                    if let Some(path) = ({
                        let ground_owner = self.world_services.terrain();
                        let ground_loan = ground_owner
                            .read()
                            .unwrap_or_else(|error| error.into_inner());
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.map_loaded,
                                self.terrain.as_ref(),
                                &self.pathfinding_system.grid,
                            );
                        self.pathfinding_system.find_safe_path_from(
                            from,
                            rep_pos,
                            rep2_pos,
                            vision,
                            surfaces,
                            is_crusher,
                            is_human,
                            &ground_source,
                            self.objects
                                .read()
                                .with_players(&self.players)
                                .with_team_factory(&self.team_factory),
                            id,
                        )
                    }) {
                        repaths.push((id, path, false));
                    }
                }
            } else if obj.movement_yield.move_away_frames > 0 {
                if obj.is_blocked_and_stuck {
                    yield_stuck.push(id);
                }
            } else if obj.queue_for_path_frame == 0
                && !obj.waiting_for_path
                && ((obj.movement.path.is_empty()
                    && obj.requested_destination.is_some()
                    && obj.status.moving)
                    || ((obj.is_blocked_and_stuck || obj.num_frames_blocked > 60)
                        && obj.movement.path.len() >= 2))
            {
                let from = obj.get_position();
                let original = obj.movement.path.clone();
                let ignore = obj.ignored_obstacle_id;
                let stuck = obj.is_blocked_and_stuck;
                let aircraft = obj.is_kind_of(KindOf::Aircraft)
                    || obj.object_type == crate::game_logic::ObjectType::Aircraft;
                let goal = obj
                    .requested_destination
                    .unwrap_or_else(|| *original.last().unwrap());
                self.pathfinding_system.set_ignore_obstacle(ignore);
                if (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                    && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                {
                    let already_there = stuck
                        && obj.movement.path.last().is_some_and(|last| {
                            let dx = goal.x - last.x;
                            let dy = goal.y - last.y;
                            let dz = goal.z - last.z;
                            dx * dx + dy * dy + dz * dz < 0.25
                        });
                    if !already_there {
                        let projectile = obj.is_kind_of(KindOf::Projectile);
                        if aircraft && !projectile {
                            match ({
                                let ground_owner = self.world_services.terrain();
                                let ground_loan = ground_owner
                                    .read()
                                    .unwrap_or_else(|error| error.into_inner());
                                let ground_source = if self.map_loaded
                                    || ground_loan.has_height_map()
                                {
                                    crate::game_logic::pathfinding::PathfindingGround::receiving(
                                        ground_loan.geometry(),
                                    )
                                } else {
                                    crate::game_logic::pathfinding::PathfindingGround::mapless(
                                        self.terrain.as_ref(),
                                        &self.pathfinding_system.grid,
                                    )
                                };
                                self.pathfinding_system.find_path_ex_surfaces(
                                    from,
                                    goal,
                                    self.objects
                                        .read()
                                        .with_players(&self.players)
                                        .with_team_factory(&self.team_factory),
                                    true,
                                    surfaces,
                                    is_crusher,
                                    Some(id),
                                    &ground_source,
                                )
                            }) {
                                Some(path) if path.len() >= 2 => {
                                    repaths.push((id, path, false));
                                    quick_retry.push((id, obj.retry_path));
                                }
                                _ => quick_miss.push(id),
                            }
                        } else {
                            let path = crate::game_logic::pathfinding::PathfindingSystem::leftover_compute_quick_path_nodes(
                            from,
                            goal,
                        );
                            let path = self.route_for_points(path);
                            repaths.push((id, path, false));
                            quick_retry.push((id, obj.retry_path));
                        }
                    }
                } else if ({
                    let ground_owner = self.world_services.terrain();
                    let ground_loan = ground_owner
                        .read()
                        .unwrap_or_else(|error| error.into_inner());
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.map_loaded,
                            self.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system
                        .leftover_should_force_direct_path_for_off_map_start(
                            from,
                            goal,
                            &ground_source,
                        )
                }) {
                    let path = crate::game_logic::pathfinding::PathfindingSystem::leftover_compute_quick_path_nodes(
                        from,
                        goal,
                    );
                    let path = self.route_for_points(path);
                    repaths.push((id, path, false));
                } else if self
                    .pathfinding_system
                    .leftover_should_use_direct_path_for_line_passable_non_final_goal(
                        obj.is_final_goal,
                        from,
                        goal,
                        surfaces,
                        ignore,
                    )
                {
                    let path = crate::game_logic::pathfinding::PathfindingSystem::leftover_compute_quick_path_nodes(
                        from,
                        goal,
                    );
                    let path = self.route_for_points(path);
                    repaths.push((id, path, false));
                } else if stuck
                    && !self.pathfinding_system.grid.valid_movement_position(
                        self.pathfinding_system.grid.world_to_grid(goal),
                        ({
                            let ground_owner = self.world_services.terrain();
                            let ground_loan = ground_owner
                                .read()
                                .unwrap_or_else(|error| error.into_inner());
                            let ground_source =
                                crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                    ground_loan.geometry(),
                                    self.map_loaded,
                                    self.terrain.as_ref(),
                                    &self.pathfinding_system.grid,
                                );
                            self.pathfinding_system
                                .grid
                                .layer_for_destination(goal, &ground_source)
                        }),
                        surfaces,
                        is_crusher,
                        ignore.map(|oid| oid.0).unwrap_or(0),
                    )
                {
                    if original.is_empty() {
                        let is_human = obj
                            .owner_player_id
                            .and_then(|pid| self.get_player(pid))
                            .map(|player| player.is_human)
                            .unwrap_or(true);
                        if let Some(path) = ({
                            let ground_owner = self.world_services.terrain();
                            let ground_loan = ground_owner
                                .read()
                                .unwrap_or_else(|error| error.into_inner());
                            let ground_source =
                                crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                    ground_loan.geometry(),
                                    self.map_loaded,
                                    self.terrain.as_ref(),
                                    &self.pathfinding_system.grid,
                                );
                            self.pathfinding_system.find_closest_path(
                                from,
                                goal,
                                surfaces,
                                is_crusher,
                                is_human,
                                0.0,
                                &ground_source,
                                self.objects
                                    .read()
                                    .with_players(&self.players)
                                    .with_team_factory(&self.team_factory),
                                id,
                            )
                        }) {
                            repaths.push((id, path, false));
                            closest_paths.push(id);
                        } else {
                            drop_paths.push(id);
                        }
                    } else {
                        concessions.push((id, true, surfaces, is_crusher, obj.selection_radius));
                    }
                } else if stuck {
                    // Enhanced mode: patch ONLY the obstructed portion first
                    // — rejoin the original tail at the earliest reachable
                    // waypoint (up to 6 nodes ahead) and splice the untouched
                    // remainder. Full patch_path remains the fallback.
                    let local_patch = if self.motion_rules.enhanced() {
                        self.try_local_segment_patch(id, from, &original, surfaces)
                    } else {
                        None
                    };
                    match local_patch.or_else(|| {
                        let ground_owner = self.world_services.terrain();
                        let ground_loan = ground_owner
                            .read()
                            .unwrap_or_else(|error| error.into_inner());
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.map_loaded,
                                self.terrain.as_ref(),
                                &self.pathfinding_system.grid,
                            );
                        self.pathfinding_system.patch_path(
                            from,
                            &original,
                            surfaces,
                            is_crusher,
                            self.objects
                                .read()
                                .with_players(&self.players)
                                .with_team_factory(&self.team_factory),
                            Some(id),
                            &ground_source,
                        )
                    }) {
                        Some(path) => repaths.push((id, path, true)),
                        None if original.is_empty() => {
                            let is_human = obj
                                .owner_player_id
                                .and_then(|pid| self.get_player(pid))
                                .map(|player| player.is_human)
                                .unwrap_or(true);
                            if let Some(path) = ({
                                let ground_owner = self.world_services.terrain();
                                let ground_loan = ground_owner
                                    .read()
                                    .unwrap_or_else(|error| error.into_inner());
                                let ground_source = if self.map_loaded
                                    || ground_loan.has_height_map()
                                {
                                    crate::game_logic::pathfinding::PathfindingGround::receiving(
                                        ground_loan.geometry(),
                                    )
                                } else {
                                    crate::game_logic::pathfinding::PathfindingGround::mapless(
                                        self.terrain.as_ref(),
                                        &self.pathfinding_system.grid,
                                    )
                                };
                                self.pathfinding_system.find_closest_path(
                                    from,
                                    goal,
                                    surfaces,
                                    is_crusher,
                                    is_human,
                                    0.0,
                                    &ground_source,
                                    self.objects
                                        .read()
                                        .with_players(&self.players)
                                        .with_team_factory(&self.team_factory),
                                    id,
                                )
                            }) {
                                repaths.push((id, path, false));
                                closest_paths.push(id);
                            } else {
                                drop_paths.push(id);
                            }
                        }
                        None => {
                            concessions.push((id, true, surfaces, is_crusher, obj.selection_radius))
                        }
                    }
                } else {
                    let cell = self.pathfinding_system.grid.world_to_grid(goal);
                    let ignore_id = ignore.map(|oid| oid.0).unwrap_or(0);
                    let dest_ok = self.pathfinding_system.grid.valid_movement_position(
                        cell,
                        ({
                            let ground_owner = self.world_services.terrain();
                            let ground_loan = ground_owner
                                .read()
                                .unwrap_or_else(|error| error.into_inner());
                            let ground_source =
                                crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                    ground_loan.geometry(),
                                    self.map_loaded,
                                    self.terrain.as_ref(),
                                    &self.pathfinding_system.grid,
                                );
                            self.pathfinding_system
                                .grid
                                .layer_for_destination(goal, &ground_source)
                        }),
                        surfaces,
                        is_crusher,
                        ignore_id,
                    );
                    let found = if dest_ok {
                        ({
                            let ground_owner = self.world_services.terrain();
                            let ground_loan = ground_owner
                                .read()
                                .unwrap_or_else(|error| error.into_inner());
                            let ground_source =
                                crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                    ground_loan.geometry(),
                                    self.map_loaded,
                                    self.terrain.as_ref(),
                                    &self.pathfinding_system.grid,
                                );
                            self.pathfinding_system.find_path_ex_surfaces(
                                from,
                                goal,
                                self.objects
                                    .read()
                                    .with_players(&self.players)
                                    .with_team_factory(&self.team_factory),
                                aircraft,
                                surfaces,
                                is_crusher,
                                Some(id),
                                &ground_source,
                            )
                        })
                    } else {
                        None
                    };
                    match found {
                        Some(path) => {
                            repaths.push((id, path, false));
                        }
                        None => {
                            let is_human = obj
                                .owner_player_id
                                .and_then(|pid| self.get_player(pid))
                                .map(|player| player.is_human)
                                .unwrap_or(true);
                            if let Some(path) = ({
                                let ground_owner = self.world_services.terrain();
                                let ground_loan = ground_owner
                                    .read()
                                    .unwrap_or_else(|error| error.into_inner());
                                let ground_source = if self.map_loaded
                                    || ground_loan.has_height_map()
                                {
                                    crate::game_logic::pathfinding::PathfindingGround::receiving(
                                        ground_loan.geometry(),
                                    )
                                } else {
                                    crate::game_logic::pathfinding::PathfindingGround::mapless(
                                        self.terrain.as_ref(),
                                        &self.pathfinding_system.grid,
                                    )
                                };
                                self.pathfinding_system.find_closest_path(
                                    from,
                                    goal,
                                    surfaces,
                                    is_crusher,
                                    is_human,
                                    0.0,
                                    &ground_source,
                                    self.objects
                                        .read()
                                        .with_players(&self.players)
                                        .with_team_factory(&self.team_factory),
                                    id,
                                )
                            }) {
                                repaths.push((id, path, false));
                                closest_paths.push(id);
                            } else {
                                drop_paths.push(id);
                            }
                        }
                    }
                }
                self.pathfinding_system.set_ignore_obstacle(None);
            }
        }
        for id in yield_stuck {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.set_can_path_through_units(true);
            }
        }
        for id in quick_miss {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.movement.clear_path();
                obj.movement.target_position = None;
                obj.waiting_for_path = false;
                obj.is_attack_path = false;
                obj.set_locomotor_goal_none();
                obj.num_frames_blocked = 0;
                obj.is_blocked_and_stuck = false;
                obj.path_timestamp = self.frame;
            }
        }
        for id in drop_paths {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.movement.clear_path();
                obj.movement.target_position = None;
                obj.waiting_for_path = false;
                obj.is_attack_path = false;
                obj.set_locomotor_goal_none();
                obj.num_frames_blocked = 0;
                obj.is_blocked_and_stuck = false;
                obj.path_timestamp = self.frame;
                obj.retry_path = true;
                obj.set_status_moving(false);
            }
        }
        for (id, mut path, _was_stuck) in repaths {
            if path.len() >= 3 && let Some(obj) = self.objects.get(&id) {
                let surfaces = if obj.locomotor_surfaces == 0 {
                    generals_sim::pathfinding::SURFACE_GROUND
                } else {
                    obj.locomotor_surfaces
                };
                self.plan_departure(id, &mut path, surfaces);
            }
            let has_route = path.len() >= 2;
            let adjusted_layer = self.objects.get(&id).and_then(|obj| {
                if has_route && obj.ultra_accurate {
                    obj.requested_destination
                        .map(|dest| self.path_layer_for_point(dest))
                } else {
                    None
                }
            });
            if let Some(obj) = self.objects.get_mut(&id) {
                if has_route {
                    if obj.ultra_accurate {
                        if let Some(dest) = obj.requested_destination {
                            let last = path.nodes().len() - 1;
                            path.set_node_position(last, dest);
                            if let Some(layer) = adjusted_layer {
                                path.set_node_layer(last, Some(layer));
                            }
                        }
                    }
                    obj.movement.path = path;
                    obj.set_locomotor_goal_position_on_path();
                    obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
                    obj.movement.target_position = Some(obj.movement.path[1]);
                    obj.is_attack_path = false;
                    obj.is_exact_path = false;
                    obj.can_path_through_units = false;
                    obj.waiting_for_path = false;
                    obj.queue_for_path_frame = 0;
                    obj.refresh_follow_path_extra_distance();
                    obj.is_blocked_and_stuck = false;
                    // C++ computePath always clears these after patchPath
                    // (AIUpdate.cpp:1753-1754), including a successful patch.
                    obj.num_frames_blocked = 0;
                    obj.retry_path = false;
                    obj.path_timestamp = self.frame;
                    obj.set_status_moving(true);
                }
            }
            if has_route {
                let stamp = self.objects.get(&id).is_some_and(|obj| {
                    obj.is_final_goal
                        && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                });
                if stamp {
                    if let Some(last) = self
                        .objects
                        .get(&id)
                        .and_then(|obj| obj.movement.path.last().copied())
                    {
                        self.register_path_goal(id, last);
                    }
                }
            }
            if has_route
                && self.objects.get(&id).is_some_and(|obj| {
                    crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                })
            {
                self.scoot_allies_off_mover_path(id);
            }
        }
        for id in closest_paths {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.retry_path = true;
            }
        }
        for (id, kept) in quick_retry {
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.retry_path = kept;
            }
        }
        for (id, was_jammed, surfaces, is_crusher, radius) in concessions {
            if !was_jammed {
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.num_frames_blocked = 0;
                    obj.is_blocked_and_stuck = false;
                    obj.path_timestamp = self.frame;
                }
                continue;
            }
            let keep_path = self.objects.get(&id).is_some_and(|obj| {
                obj.movement.path.is_empty() || obj.movement_yield.move_away_frames > 0
            });
            if keep_path {
                continue;
            }
            // C++ AIUpdate.cpp:1731-1748 concede: patchPath failed while
            // blocked-and-stuck → destroyPath, snap the final position,
            // locomotor goal none, queue for path in 1s, reset blocked flags.
            let (pos, center) = self
                .objects
                .get(&id)
                .map(|o| {
                    let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(
                        o.selection_radius,
                        self.pathfinding_system.grid.grid_size(),
                    );
                    (o.get_position(), center)
                })
                .unwrap_or((Vec3::ZERO, true));
            let goal_pos = ({
                let ground_owner = self.world_services.terrain();
                let ground_loan = ground_owner
                    .read()
                    .unwrap_or_else(|error| error.into_inner());
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.map_loaded,
                    self.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system
                    .grid
                    .snap_position(pos, center, &ground_source)
            });
            let Some(mut obj) = self.objects.get_mut(&id) else {
                continue;
            };
            obj.movement.clear_path();
            obj.movement.target_position = None;
            obj.waiting_for_path = true;
            obj.is_attack_path = false;
            obj.final_position = FinalPosition::new(goal_pos, false);
            obj.set_locomotor_goal_none();
            obj.queue_for_path_frame = self.frame.wrapping_add(generals_sim::time::LOGIC_HZ);
            obj.num_frames_blocked = 0;
            obj.path_timestamp = self.frame;
            obj.is_blocked = false;
            obj.is_blocked_and_stuck = false;
            obj.retry_path = false;
            obj.set_status_moving(false);
        }
    }
}

impl GameLogic {
    /// Enhanced-mode obstructed-portion patch: scan up to 6 original nodes
    /// ahead for the earliest waypoint reachable from `from` — directly when
    /// line-of-sight is clear, or through one perpendicular detour midpoint
    /// around the obstruction — and splice the untouched tail of the
    /// original path behind it. Returns `None` when no clean rejoin exists,
    /// leaving the full `patch_path` fallback in charge.
    fn try_local_segment_patch(
        &self,
        id: ObjectId,
        from: Vec3,
        original: &crate::game_logic::pathfinding::PathRoute,
        surfaces: u32,
    ) -> Option<crate::game_logic::pathfinding::PathRoute> {
        let grid = &self.pathfinding_system.grid;
        let nodes: Vec<Vec3> = original.nodes().iter().map(|node| node.position).collect();
        if nodes.len() < 2 {
            return None;
        }
        let is_crusher = self
            .objects
            .get(&id)
            .is_some_and(|o| o.crusher_level > 0);
        let passable = |point: Vec3| {
            let cell = grid.world_to_grid(point);
            grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces, is_crusher)
        };
        let los_clear = |a: Vec3, b: Vec3| grid.solid_contact(a, b, false).is_none();
        let cell = grid.grid_size();
        let scan = nodes.len().min(7); // current + up to 6 ahead
        for end in 1..scan {
            let rejoin = nodes[end];
            if !passable(rejoin) {
                continue;
            }
            if los_clear(from, rejoin) {
                let mut points = vec![from];
                points.extend_from_slice(&nodes[end..]);
                return Some(self.route_for_points(points));
            }
            // One perpendicular detour midpoint around the obstruction.
            let mid = (from + rejoin) * 0.5;
            let dir = (rejoin - from).with_y(0.0);
            if dir.length_squared() < 1e-4 {
                continue;
            }
            let perp = Vec3::new(-dir.z, 0.0, dir.x).normalize() * 2.0 * cell;
            for sign in [1.0f32, -1.0] {
                let detour = mid + perp * sign;
                if passable(detour) && los_clear(from, detour) && los_clear(detour, rejoin) {
                    let mut points = vec![from, detour];
                    points.extend_from_slice(&nodes[end..]);
                    return Some(self.route_for_points(points));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod local_patch_tests {
    use super::*;
    use generals_sim::pathfinding::{PathfindCellType, SURFACE_GROUND};

    #[test]
    fn local_patch_rejoins_tail_preserving_far_waypoints() {
        let mut logic = GameLogic::new();
        // Four-leg route along +x at z=100; a small wall blocks leg 1 only.
        let nodes = vec![
            Vec3::new(0.0, 0.0, 100.0),
            Vec3::new(40.0, 0.0, 100.0),
            Vec3::new(80.0, 0.0, 100.0),
            Vec3::new(120.0, 0.0, 100.0),
        ];
        {
            let grid = &mut logic.pathfinding_system.grid;
            for wx in [15.0, 25.0] {
                for wz in [95.0, 105.0] {
                    let cell = grid.world_to_grid(Vec3::new(wx, 0.0, wz));
                    grid.set_cell_type(cell, PathfindCellType::Impassable);
                }
            }
        }
        let original = logic.route_for_points(nodes.clone());
        let patched = logic
            .try_local_segment_patch(
                ObjectId(1),
                Vec3::new(0.0, 0.0, 100.0),
                &original,
                SURFACE_GROUND,
            )
            .expect("local patch must rejoin around the small wall");
        let patched_nodes: Vec<Vec3> =
            patched.nodes().iter().map(|node| node.position).collect();
        // The untouched tail waypoints survive verbatim.
        assert!(
            patched_nodes.iter().any(|p| (p.x - 80.0).abs() < 1.0 && (p.z - 100.0).abs() < 1.0),
            "leg-3 waypoint preserved: {patched_nodes:?}"
        );
        assert!(
            patched_nodes.iter().any(|p| (p.x - 120.0).abs() < 1.0 && (p.z - 100.0).abs() < 1.0),
            "final waypoint preserved: {patched_nodes:?}"
        );
        // The patch itself never crosses the wall.
        for pair in patched_nodes.windows(2) {
            assert!(
                logic
                    .pathfinding_system
                    .grid
                    .solid_contact(pair[0], pair[1], false)
                    .is_none(),
                "patched leg {:?} stays clear of the obstruction",
                pair
            );
        }
    }

    #[test]
    fn local_patch_returns_none_when_no_rejoin_is_clear() {
        let mut logic = GameLogic::new();
        // Same route, but a huge wall blocks everything: no clean rejoin.
        let nodes = vec![
            Vec3::new(0.0, 0.0, 100.0),
            Vec3::new(40.0, 0.0, 100.0),
            Vec3::new(80.0, 0.0, 100.0),
        ];
        {
            let grid = &mut logic.pathfinding_system.grid;
            for wx in (10..=110).step_by(10) {
                for wz in (60..=140).step_by(10) {
                    let cell = grid.world_to_grid(Vec3::new(wx as f32, 0.0, wz as f32));
                    grid.set_cell_type(cell, PathfindCellType::Impassable);
                }
            }
        }
        let original = logic.route_for_points(nodes);
        assert!(
            logic
                .try_local_segment_patch(
                    ObjectId(1),
                    Vec3::new(0.0, 0.0, 100.0),
                    &original,
                    SURFACE_GROUND,
                )
                .is_none(),
            "full patch_path fallback takes over when no local rejoin exists"
        );
    }
}
