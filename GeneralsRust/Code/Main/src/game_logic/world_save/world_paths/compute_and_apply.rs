//! Flying/aircraft quick paths, route computation, and computed-path installation.
use super::*;
use crate::game_logic::pathfinding::{PathGoals, PathQuery, Traversal};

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
            (unit.motion.locomotor.locomotor_surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0;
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
                    unit.motion.navigation.requested_destination = Some(destination);
                    unit.motion.navigation.path_goal_position = Some(destination);
                    unit.motion.navigation.waiting_for_path = false;
                    unit.motion.navigation.queue_for_path_frame = 0;
                    unit.motion.navigation.pending_quick_path_goal = true;
                    unit.set_status_moving(true);
                }
                return true;
            }
        }
        let route = if unit.is_kind_of(crate::game_logic::KindOf::Aircraft)
            && !unit.is_kind_of(crate::game_logic::KindOf::Projectile)
        {
            let Some(path) = self.aircraft_quick_route(unit_id, destination) else {
                return false;
            };
            path
        } else {
            let start = unit.get_position().with_y(destination.y);
            self.route_for_points(vec![start, destination])
        };
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        unit.clear_pending_waypoint_labels();
        unit.follow_replacement_route(route, destination, self.timing.frame);
        unit.motion.navigation.requested_destination = Some(destination);
        unit.motion.navigation.path_goal_position = Some(destination);
        unit.motion.navigation.pending_quick_path_goal = true;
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
        if !self.scenario.map_load.map_loaded || !adjusts {
            return destination;
        }
        let unit = &self.objects[&unit_id];
        if unit.has_object_status_bit("STATUS_RIDER8") {
            return destination;
        }
        let goal = {
            let terrain = read_or_recover(self.services.world_services.terrain());
            let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                terrain.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            let objects = self
                .objects
                .read()
                .with_players(&self.roster.players)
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
        let surfaces = unit.motion.locomotor.locomotor_surfaces;
        let crusher = unit.motion.collision.crusher_level > 0;
        let saved_adjust = self.pathfinding_system.adjusts_goal();
        self.pathfinding_system.set_adjust_goal(false);
        let path = ({
            let ground_owner = self.services.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.find_path_ex_surfaces(
                start,
                destination,
                PathQuery::new(self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory), Some(unit_id), &ground_source),
                true,
                Traversal::new(surfaces, crusher),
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
        goals: PathGoals<'_>,
        is_aircraft: bool,
        surfaces: u32,
        is_crusher: bool,
    ) -> Option<(crate::game_logic::pathfinding::PathRoute, bool)> {
        let PathGoals {
            destination,
            waypoints,
            adjust_snapshot,
        } = goals;
        let horiz = |a: Vec3, b: Vec3| {
            let dx = a.x - b.x;
            let dz = a.z - b.z;
            (dx * dx + dz * dz).sqrt()
        };

        if !self
            .objects
            .lookup(&unit_id)
            .is_some_and(|unit| unit.motion.blocking.is_blocked_and_stuck)
            && let Some(unit) = self.objects.get_mut(&unit_id)
        {
            unit.movement.path.clear();
            unit.movement.path_cursor = unit.movement.path.cursor_start();
            unit.movement.target_position = None;
            unit.motion.navigation.is_attack_path = false;
            unit.set_locomotor_goal_none();
            unit.motion.navigation.waiting_for_path = false;
        }

        let goals = waypoints
            .iter()
            .copied()
            .chain(std::iter::once(destination));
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
            .is_some_and(|u| u.motion.navigation.is_final_goal);
        let ignore = self.pathfinding_system.ignore_obstacle();
        let saved_adjust = self.pathfinding_system.adjusts_goal();
        let goal_count = waypoints.len() + 1;
        for (hop_i, goal) in goals.enumerate() {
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
            let ground_owner = self.services.world_services.terrain().clone();
            let ground_loan = read_or_recover(&ground_owner);
            let leftover_quick = !flying
                && (({
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.scenario.map_load.map_loaded,
                            self.battle.terrain.as_ref(),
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
                    if unit.motion.blocking.is_blocked_and_stuck && unit.movement.path.len() >= 2 {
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
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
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
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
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
                            self.scenario.map_load.map_loaded,
                            self.battle.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system.patch_path(
                        segment_start,
                        &original,
                        Traversal::new(loco, is_crusher),
                        PathQuery::new(self.objects
                            .read()
                            .with_players(&self.roster.players)
                            .with_team_factory(&self.team_factory), Some(unit_id), &ground_source),
                    )
                })
            } else {
                ({
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.scenario.map_load.map_loaded,
                            self.battle.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system.find_path_ex_surfaces(
                        segment_start,
                        goal,
                        PathQuery::new(self.objects
                            .read()
                            .with_players(&self.roster.players)
                            .with_team_factory(&self.team_factory), Some(unit_id), &ground_source),
                        flying,
                        Traversal::new(loco, is_crusher),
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
                    if !self.scenario.map_load.map_loaded {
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
        if ground_search {
            self.refine_ground_goal(unit_id, &mut full_path, destination, loco);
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
                .motion.locomotor.cur_locomotor_name
                .as_ref()
                .is_some_and(|name| !name.is_empty())
                || unit.motion.locomotor.locomotor_set_names.iter().any(|name| !name.is_empty());
            if !after_ground_search || !has_locomotor {
                return None;
            }
            self.precise_endpoint_layer(unit, destination)
        });
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        let no_collide = unit.is_kind_of(crate::game_logic::KindOf::NoCollide);
        let mut full_path = route;
        if let Some(layer) = updated_layer
            && let Some(index) = full_path.nodes().len().checked_sub(1)
        {
            full_path.set_node_position(index, destination);
            full_path.set_node_layer(index, Some(layer));
        }
        // Safe routes intentionally retain the current locomotor goal.
        if unit.motion.navigation.is_safe_path {
            unit.set_adjust_destinations(false);
        } else {
            unit.set_locomotor_goal_position_on_path();
        }
        let fallback = full_path.last().copied().unwrap_or(destination);
        unit.install_travel_route(full_path, fallback, self.timing.frame);
        unit.start_move_at_frame(self.timing.frame);
        self.feedback.movement_events.record(
            self.timing.frame,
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
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        unit.set_status_moving(true);
        unit.motion.navigation.path_goal_position = Some(destination);
        if unit.motion.navigation.is_final_goal && let Some(last) = unit.movement.path.last().copied() {
            self.register_path_goal(unit_id, last);
        }
        if after_ground_search && !no_collide {
            self.scoot_allies_off_mover_path(unit_id);
        }
        true
    }
}
