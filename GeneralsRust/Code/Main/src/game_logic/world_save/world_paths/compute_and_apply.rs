//! Flying/aircraft quick paths, route computation, and computed-path installation.
use super::*;

impl GameLogic {
    /// C++ `canComputeQuickPath` + non-aircraft `computeQuickPath`.
    pub(in super::super::super) fn try_install_flying_quick_path(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
    ) -> bool {
        let Some(unit) = self.objects.lookup(&unit_id) else {
            return false;
        };
        let air_surface =
            (unit.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0;
        if !air_surface || crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit) {
            return false;
        }
        if let Some(last) = unit.movement.path.last() {
            let d = *last - destination;
            if d.length_squared() < 0.25 {
                let _ = unit;
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    // An accepted new quick path exits the outgoing Follow
                    // before it can erase Exact's mode or reuse its geometry.
                    unit.clear_pending_waypoint_labels();
                    // C++ AIUpdate::requestPath stores this before computeQuickPath.
                    unit.requested_destination = Some(destination);
                    unit.path_goal_position = Some(destination);
                    unit.waiting_for_path = false;
                    unit.queue_for_path_frame = 0;
                    unit.pending_quick_path_goal = true;
                    unit.set_status_moving(true);
                }
                return true;
            }
        }
        if unit.is_kind_of(crate::game_logic::KindOf::Aircraft)
            && !unit.is_kind_of(crate::game_logic::KindOf::Projectile)
        {
            let Some(path) = self.aircraft_quick_route(unit_id, destination) else {
                return false;
            };
            let Some(unit) = self.objects.get_mut(&unit_id) else {
                return false;
            };
            unit.clear_pending_waypoint_labels();
            unit.can_path_through_units = false;
            unit.is_attack_path = false;
            unit.is_exact_path = false;
            unit.set_locomotor_goal_position_on_path();
            unit.movement.path = path;
            if unit.movement.path.len() >= 2 {
                unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
                unit.movement.target_position = Some(unit.movement.path[1]);
            } else {
                unit.movement.path_cursor = unit.movement.path.cursor_start();
                unit.movement.target_position = Some(destination);
            }
            unit.refresh_follow_path_extra_distance();
            // C++ AIUpdate::requestPath stores this before computeQuickPath.
            unit.requested_destination = Some(destination);
            unit.path_goal_position = Some(destination);
            unit.path_timestamp = self.frame;
            unit.waiting_for_path = false;
            unit.queue_for_path_frame = 0;
            unit.pending_quick_path_goal = true;
            unit.num_frames_blocked = 0;
            unit.is_blocked_and_stuck = false;
            unit.set_status_moving(true);
            return true;
        }
        let mut start = unit.get_position();
        start.y = destination.y;
        let route = self.route_for_points(vec![start, destination]);
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        unit.clear_pending_waypoint_labels();
        unit.can_path_through_units = false;
        unit.is_attack_path = false;
        unit.is_exact_path = false;
        unit.set_locomotor_goal_position_on_path();
        unit.movement.path = route;
        unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
        unit.movement.target_position = Some(destination);
        unit.refresh_follow_path_extra_distance();
        // C++ AIUpdate::requestPath stores this before computeQuickPath.
        unit.requested_destination = Some(destination);
        unit.path_goal_position = Some(destination);
        unit.path_timestamp = self.frame;
        unit.waiting_for_path = false;
        unit.queue_for_path_frame = 0;
        unit.pending_quick_path_goal = true;
        unit.num_frames_blocked = 0;
        unit.is_blocked_and_stuck = false;
        unit.set_status_moving(true);
        true
    }

    /// The MoveTo entry reserves its adjusted destination before the quick route.
    /// The first MoveTo update will then register the route's actual last node.
    pub(in crate::game_logic) fn prepare_aircraft_move_destination(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
    ) -> Vec3 {
        let adjusts = self.note_move_to_request_path(unit_id);
        if !self.map_loaded || !adjusts {
            return destination;
        }
        let unit = &self.objects[&unit_id];
        if unit.has_object_status_bit("STATUS_RIDER8") {
            return destination;
        }
        let goal = {
            let terrain = read_or_recover(self.world_services.terrain());
            let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                terrain.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            let objects = self
                .objects
                .read()
                .with_players(&self.players)
                .with_team_factory(&self.team_factory);
            self.pathfinding_system.resolve_aircraft_move_destination(
                unit,
                objects,
                destination,
                &ground,
            )
        };
        self.register_path_goal(unit_id, goal);
        goal
    }

    /// C++ Pathfinder::getAircraftPath builds the direct flight leg with
    /// authored tall-building detours for both ordinary and delivery orders.
    pub(in crate::game_logic) fn aircraft_quick_route(
        &mut self,
        unit_id: ObjectId,
        destination: Vec3,
    ) -> Option<crate::game_logic::pathfinding::PathRoute> {
        let unit = self.objects.lookup(&unit_id)?;
        let start = unit.get_position();
        let surfaces = unit.locomotor_surfaces;
        let crusher = unit.crusher_level > 0;
        let saved_adjust = self.pathfinding_system.adjusts_goal();
        self.pathfinding_system.set_adjust_goal(false);
        let path = ({
            let ground_owner = self.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.find_path_ex_surfaces(
                start,
                destination,
                self.objects
                    .read()
                    .with_players(&self.players)
                    .with_team_factory(&self.team_factory),
                true,
                surfaces,
                crusher,
                Some(unit_id),
                &ground_source,
            )
        })
        .unwrap_or_else(|| {
            let mut lifted = start;
            lifted.y = destination.y;
            self.route_for_points(vec![lifted, destination])
        });
        self.pathfinding_system.set_adjust_goal(saved_adjust);
        Some(path)
    }

    pub(in super::super::super) fn compute_assigned_unit_path(
        &mut self,
        unit_id: ObjectId,
        start: Vec3,
        destination: Vec3,
        waypoints: &[Vec3],
        is_aircraft: bool,
        surfaces: u32,
        is_crusher: bool,
        adjust_snapshot: Option<bool>,
    ) -> Option<(crate::game_logic::pathfinding::PathRoute, bool)> {
        let horiz = |a: Vec3, b: Vec3| {
            let dx = a.x - b.x;
            let dz = a.z - b.z;
            (dx * dx + dz * dz).sqrt()
        };

        if !self
            .objects
            .lookup(&unit_id)
            .is_some_and(|unit| unit.is_blocked_and_stuck)
        {
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.movement.path.clear();
                unit.movement.path_cursor = unit.movement.path.cursor_start();
                unit.movement.target_position = None;
                unit.is_attack_path = false;
                unit.set_locomotor_goal_none();
                unit.waiting_for_path = false;
            }
        }

        let mut goals: Vec<Vec3> = waypoints.to_vec();
        goals.push(destination);

        let mut full_path = crate::game_logic::pathfinding::PathRoute::default();
        let mut ground_search = false;
        let mut segment_start = start;
        let loco = if surfaces != 0 {
            surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let request_is_final = self
            .objects
            .lookup(&unit_id)
            .is_some_and(|u| u.is_final_goal);
        let ignore = self.pathfinding_system.ignore_obstacle();
        let saved_adjust = self.pathfinding_system.adjusts_goal();
        let goal_count = goals.len();
        for (hop_i, goal) in goals.into_iter().enumerate() {
            if horiz(segment_start, goal) < 0.1 {
                // C++ Path always terminates at its goal: an aircraft hop
                // that only changes altitude (dest XY equals start XY, e.g.
                // groupEvacuate descending to terrain height) still lands as
                // a real final waypoint. Dropping it left the path empty, so
                // arrival-gated states (AI_MOVE_AND_EVACUATE) saw a refused
                // move instead of the descent node.
                if is_aircraft && hop_i + 1 == goal_count && full_path.is_empty() {
                    let mut start_at_dest = segment_start;
                    start_at_dest.y = goal.y;
                    full_path.append_route(self.route_for_points(vec![start_at_dest]));
                }
                segment_start = goal;
                continue;
            }

            // C++ computePath leftover-install: dest-off+start-off or
            // !isFinalGoal && isLinePassable → computeQuickPath two-node.
            let flying = is_aircraft && (loco & generals_sim::pathfinding::SURFACE_AIR) != 0;
            let hop_is_final = request_is_final && hop_i + 1 == goal_count;
            let ground_owner = self.world_services.terrain().clone();
            let ground_loan = read_or_recover(&ground_owner);
            let leftover_quick = !flying
                && (({
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.map_loaded,
                            self.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system
                        .leftover_should_force_direct_path_for_off_map_start(
                            segment_start,
                            goal,
                            &ground_source,
                        )
                }) || self
                    .pathfinding_system
                    .leftover_should_use_direct_path_for_line_passable_non_final_goal(
                        hop_is_final,
                        segment_start,
                        goal,
                        loco,
                        ignore,
                    ));
            let straight = horiz(segment_start, goal);
            let (live_adjust, projectile) = self
                .objects
                .lookup(&unit_id)
                .map(|unit| {
                    (
                        unit.adjust_destinations(),
                        unit.is_kind_of(crate::game_logic::KindOf::Projectile),
                    )
                })
                .unwrap_or((false, false));
            let adjusts = adjust_snapshot.unwrap_or(live_adjust);
            self.pathfinding_system
                .set_adjust_goal(hop_is_final && adjusts && !projectile);
            let stuck_path = if flying {
                None
            } else {
                self.objects.lookup(&unit_id).and_then(|unit| {
                    if unit.is_blocked_and_stuck && unit.movement.path.len() >= 2 {
                        Some(unit.movement.path.clone())
                    } else {
                        None
                    }
                })
            };
            let dest_cell = self.pathfinding_system.grid.world_to_grid(goal);
            let dest_layer = ({
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.map_loaded,
                    self.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system
                    .grid
                    .layer_for_destination(goal, &ground_source)
            });
            let ignore_id = self
                .pathfinding_system
                .ignore_obstacle()
                .map(|id| id.0)
                .unwrap_or(0);

            let dest_ok = flying
                || self
                    .pathfinding_system
                    .grid
                    .valid_movement_position(dest_cell, dest_layer, loco, is_crusher, ignore_id);
            let segment = if leftover_quick {
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.map_loaded,
                    self.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                Some(
                    crate::game_logic::pathfinding::PathRoute::from_points_with_layer(
                        super::super::pathfinding::PathfindingSystem::leftover_compute_quick_path_nodes(
                            segment_start,
                            goal,
                        ),
                        |point| {
                            self.pathfinding_system
                                .grid
                                .layer_for_destination(point, &ground_source) as u8
                        },
                    ),
                )
            } else if !dest_ok {
                None
            } else if let Some(original) = stuck_path {
                ({
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.map_loaded,
                            self.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system.patch_path(
                        segment_start,
                        &original,
                        loco,
                        is_crusher,
                        self.objects
                            .read()
                            .with_players(&self.players)
                            .with_team_factory(&self.team_factory),
                        Some(unit_id),
                        &ground_source,
                    )
                })
            } else {
                ({
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.map_loaded,
                            self.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system.find_path_ex_surfaces(
                        segment_start,
                        goal,
                        self.objects
                            .read()
                            .with_players(&self.players)
                            .with_team_factory(&self.team_factory),
                        flying,
                        loco,
                        is_crusher,
                        Some(unit_id),
                        &ground_source,
                    )
                })
            };
            drop(ground_loan);

            match segment.filter(|path| !path.is_empty()) {
                Some(mut segment) => {
                    if !flying && !leftover_quick && goal_count == 1 {
                        self.plan_departure(unit_id, &mut segment, loco);
                    }
                    ground_search |= !leftover_quick && !flying;
                    let path_len: f32 = segment
                        .iter()
                        .zip(segment.iter().skip(1))
                        .map(|(a, b)| horiz(*a, *b))
                        .sum();
                    if straight > 1.0 && path_len > straight * 3.5 {
                        log::debug!(
                            "Path detour {:.0} vs straight {:.0} for {:?}",
                            path_len,
                            straight,
                            unit_id
                        );
                    }
                    {
                        segment.set_node_position(0, segment_start);
                        full_path.append_route(segment);
                    }
                }
                None => {
                    log::debug!(
                        "No path found for unit {:?} from {:?} to {:?}; refuse fail-open march",
                        unit_id,
                        segment_start,
                        goal
                    );
                    // C++ accepts a direct movement request before a map has
                    // installed its terrain/path graph. Preserve the normal
                    // fail-closed path policy for loaded maps, but keep the
                    // mapless host-authority path usable during startup and
                    // command validation.
                    if !self.map_loaded {
                        if full_path.is_empty() {
                            full_path.append_route(self.route_for_points(vec![segment_start]));
                        }
                        full_path.append_route(self.route_for_points(vec![goal]));
                    } else {
                        self.pathfinding_system.set_adjust_goal(saved_adjust);
                        return None;
                    }
                }
            }

            segment_start = goal;
        }

        if full_path.is_empty() {
            // Already at goal (all segments < 0.1) is not a fail-open march.
            self.pathfinding_system.set_adjust_goal(saved_adjust);
            return None;
        }
        // Snapped A* cell stays last so apply can updateLastNode when
        // ultra-accurate. Append the click only for a skipped or quick hop
        // (evacuate / RTB), which never ran findPath.
        if !ground_search {
            let last = full_path.last().copied().unwrap_or(segment_start);
            if horiz(last, destination) >= 0.01 {
                full_path.append_route(self.route_for_points(vec![destination]));
            }
        }
        // Everybody has a spot of his own, not a grid cell shared with others.
        if ground_search && self.motion_rules.enhanced() {
            if let Some(last) = full_path.nodes().len().checked_sub(1) {
                if horiz(full_path.nodes()[last].position, destination) < 1.5 * generals_sim::pathfinding::PATHFIND_CELL_SIZE_F {
                    full_path.set_node_position(last, destination);
                }
            }
        }
        self.pathfinding_system.set_adjust_goal(saved_adjust);
        Some((full_path, ground_search))
    }

    pub(in super::super::super) fn apply_computed_unit_path(
        &mut self,
        unit_id: ObjectId,
        _start: Vec3,
        destination: Vec3,
        route: crate::game_logic::pathfinding::PathRoute,
        after_ground_search: bool,
    ) -> bool {
        let updated_layer = self.objects.lookup(&unit_id).and_then(|unit| {
            let has_locomotor = unit
                .cur_locomotor_name
                .as_ref()
                .is_some_and(|name| !name.is_empty())
                || unit.locomotor_set_names.iter().any(|name| !name.is_empty());
            (after_ground_search && unit.ultra_accurate && has_locomotor)
                .then(|| self.path_layer_for_point(destination))
        });
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        let no_collide = unit.is_kind_of(crate::game_logic::KindOf::NoCollide);
        let mut full_path = route;
        if let Some(layer) = updated_layer {
            if let Some(index) = full_path.nodes().len().checked_sub(1) {
                full_path.set_node_position(index, destination);
                full_path.set_node_layer(index, Some(layer));
            }
        }
        unit.waiting_for_path = false;
        unit.queue_for_path_frame = 0;
        if unit.is_safe_path {
            unit.set_adjust_destinations(false);
        }
        unit.is_exact_path = false;
        // path[0] is the current cell (segment_start). Match the other
        // installer: skip it and aim at the first corner, or the final
        // destination when the path is a single node.
        if full_path.len() >= 2 {
            unit.movement.path_cursor = full_path.cursor_at_ordinal(1);
            unit.movement.target_position = Some(full_path[1]);
        } else {
            unit.movement.path_cursor = full_path.cursor_start();
            unit.movement.target_position = Some(destination);
        }
        unit.movement.path = full_path;
        unit.is_attack_path = false;
        unit.num_frames_blocked = 0;
        unit.is_blocked_and_stuck = false;
        // C++ safe doPathfind assigns the path and returns before setting a goal.
        if !unit.is_safe_path {
            unit.set_locomotor_goal_position_on_path();
        }
        unit.path_timestamp = self.frame;
        unit.refresh_follow_path_extra_distance();

        unit.start_move_at_frame(self.frame);
        self.movement_events.record(
            self.frame,
            unit_id,
            Some([destination.x, destination.y, destination.z]),
        );
        // C++ locoUpdate accelerates from the current velocity toward the
        // path lead. Do not stamp max speed at the raw click: a detour
        // would spend the first frames driving into the obstacle.
        let entered_move = !matches!(
            unit.ai_state(),
            AIState::Constructing
                | AIState::Gathering
                | AIState::ReturningResources
                | AIState::Attacking
                | AIState::AttackMoving
                | AIState::Capturing
                | AIState::Repairing
                | AIState::SpecialAbility
                | AIState::GuardingObject
                | AIState::GuardingArea
                | AIState::Entering
                | AIState::SeekingRepair
                | AIState::SeekingHealing
                | AIState::Docking
                | AIState::Docked
                | AIState::Moving
                | AIState::Panic
        );
        if entered_move {
            unit.set_ai_state(
                AIState::Moving,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        {}
        unit.set_status_moving(true);
        unit.path_goal_position = Some(destination);
        let last_node = unit.movement.path.last().copied();
        let stamp = unit.is_final_goal;
        let _ = unit;
        if stamp {
            if let Some(last) = last_node {
                self.register_path_goal(unit_id, last);
            }
        }
        if after_ground_search && !no_collide {
            self.scoot_allies_off_mover_path(unit_id);
        }
        return true;
    }
}
