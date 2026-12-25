use super::*;

use crate::read_or_recover;

impl GameLogic {
    /// Move an object to a target position using pathfinding.
    ///
    /// C++ `AIInternalMoveToState::computePath` never installs a straight-line
    /// fallback through blocked cells (AIStates.cpp:1577-1585). A null path
    /// leaves the unit halted (`update` returns `STATE_FAILURE` at
    /// AIStates.cpp:1771-1778).
    /// If `ai_state_override` is provided, sets that AI state after a real path.
    pub(in super::super::super) fn move_object_with_pathfinding(
        &mut self,
        object_id: ObjectId,
        target_position: Vec3,
        ai_state_override: Option<AIState>,
    ) -> bool {
        let (start_pos, is_aircraft, quick, surfaces, is_crusher) =
            match self.objects.get(&object_id) {
                Some(obj) => {
                    let surfaces = if obj.locomotor_surfaces != 0 {
                        obj.locomotor_surfaces
                    } else {
                        Object::default_locomotor_surfaces_for_template(&obj.thing().template)
                    };
                    let quick = (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                        && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj);
                    let aircraft = quick
                        && (obj.is_kind_of(KindOf::Aircraft)
                            || obj.object_type == crate::game_logic::ObjectType::Aircraft)
                        && !obj.is_kind_of(KindOf::Projectile);
                    (
                        obj.get_position(),
                        aircraft,
                        quick,
                        surfaces,
                        obj.crusher_level > 0,
                    )
                }
                None => return false,
            };

        let apply_state = |logic: &mut Self, state: AIState| {
            let already = logic
                .objects
                .get(&object_id)
                .is_some_and(|obj| obj.ai_state() == state);
            if already {
                return;
            }
            {}
            if let Some(obj) = logic.objects.get_mut(&object_id) {
                obj.set_ai_state(
                    state,
                    logic.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut logic.queued_audio_events),
                );
            }
        };

        if quick && self.try_install_flying_quick_path(object_id, target_position) {
            apply_state(self, ai_state_override.unwrap_or(AIState::Moving));
            return true;
        }
        let loco = if surfaces != 0 {
            surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let saved_adjust = self.pathfinding_system.adjusts_goal();
        if let Some(unit) = self.objects.get(&object_id) {
            let projectile = unit.is_kind_of(KindOf::Projectile);
            self.pathfinding_system
                .set_adjust_goal(unit.is_final_goal && unit.adjust_destinations() && !projectile);
        }
        let mut path = ({
            let ground_owner = self.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.find_path_ex_surfaces(
                start_pos,
                target_position,
                self.objects
                    .read()
                    .with_players(&self.players)
                    .with_team_factory(&self.team_factory),
                is_aircraft,
                loco,
                is_crusher,
                Some(object_id),
                &ground_source,
            )
        });
        self.pathfinding_system.set_adjust_goal(saved_adjust);

        if let Some(route) = &mut path {
            self.plan_departure(object_id, route, loco);
        }
        let mut need_closest = path.is_none();
        let mut state_to_apply: Option<AIState> = None;
        let fallback_state = ai_state_override.unwrap_or(AIState::Moving);
        let mut accepted_goal: Option<Vec3> = None;
        if let Some(obj) = self.objects.get_mut(&object_id) {
            // C++ FollowPath onExit clears canPathThroughUnits. A new
            // computePath replaces the factory-exit tunnel. A failed search
            // does not.
            if let Some(route) = path {
                if route.len() >= 2 {
                    obj.can_path_through_units = false;
                    obj.movement.path = route;
                    accepted_goal = obj.movement.path.last().copied();

                    obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1); // skip start node
                    obj.movement.target_position = Some(obj.movement.path[1]);
                    obj.is_attack_path = false;
                    obj.is_exact_path = false;
                    obj.waiting_for_path = false;
                    obj.num_frames_blocked = 0;
                    obj.is_blocked_and_stuck = false;
                    obj.path_timestamp = self.frame;
                    obj.refresh_follow_path_extra_distance();
                    obj.start_move_at_frame(self.frame);
                    obj.set_status_moving(true);
                    self.movement_events.record(
                        self.frame,
                        object_id,
                        Some([target_position.x, target_position.y, target_position.z]),
                    );
                    state_to_apply = Some(fallback_state.clone());
                } else {
                    obj.can_path_through_units = false;
                    // A* found the goal cell (often start==goal after snap).
                    let dest = route.last().copied().unwrap_or(target_position);
                    let layer = route.optimized_layer(0);
                    obj.movement.path =
                        crate::game_logic::pathfinding::PathRoute::from_coords(vec![
                            start_pos, dest,
                        ]);
                    obj.movement.path.set_node_layer(1, layer);
                    accepted_goal = Some(dest);

                    obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
                    obj.movement.target_position = Some(dest);
                    obj.is_attack_path = false;
                    obj.is_exact_path = false;
                    obj.waiting_for_path = false;
                    obj.num_frames_blocked = 0;
                    obj.is_blocked_and_stuck = false;
                    obj.path_timestamp = self.frame;
                    obj.refresh_follow_path_extra_distance();
                    obj.start_move_at_frame(self.frame);
                    obj.set_status_moving(true);
                    self.movement_events.record(
                        self.frame,
                        object_id,
                        Some([dest.x, dest.y, dest.z]),
                    );
                    state_to_apply = Some(fallback_state.clone());
                }
            } else {
                need_closest = true;
            }
        }
        self.resolve_installed_path_layers(object_id);
        let closest_installed = need_closest
            && self.try_closest_path_when_none(
                object_id,
                start_pos,
                target_position,
                loco,
                is_crusher,
            );
        if closest_installed {
            state_to_apply = Some(fallback_state);
        } else if need_closest {
            self.note_compute_path_failed(object_id);
            log::debug!(
                "No path found for {:?} to {:?}; refuse fail-open march",
                object_id,
                target_position
            );
        }
        if let Some(last) = accepted_goal {
            self.register_path_goal(object_id, last);
        }
        let installed = state_to_apply.is_some();
        if let Some(state) = state_to_apply {
            // A committed route supersedes a temporary sidestep. Leave
            // pending collision requests intact for the next contact pass.
            if self.motion_rules.enhanced() {
                if let Some(o) = self.objects.get_mut(&object_id) {
                    o.movement_yield.finish_move_away();
                }
            }
            apply_state(self, state);
            if !closest_installed {
                self.scoot_allies_off_mover_path(object_id);
            }
        }
        installed
    }

    /// C++ AIUpdateInterface::privateMoveAwayFromUnit retries with the
    /// receiving unit's path-through-units flag set before the second search.
    pub(in super::super::super) fn find_move_away_path_with_retry(
        &mut self,
        mover: ObjectId,
        other: ObjectId,
        path: &[Vec3],
        previous_path: Option<&[Vec3]>,
    ) -> Option<crate::game_logic::pathfinding::PathRoute> {
        let already_allowed = self.objects.get(&mover)?.can_path_through_units;
        let ground_owner = self.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.map_loaded,
            self.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        let first = self.pathfinding_system.get_move_away_from_path(
            path,
            previous_path,
            &ground_source,
            self.objects
                .read()
                .with_players(&self.players)
                .with_team_factory(&self.team_factory),
            mover,
            other,
        );
        if first.is_some() || already_allowed {
            return first;
        }
        self.objects
            .get_mut(&mover)?
            .set_can_path_through_units(true);
        self.pathfinding_system.get_move_away_from_path(
            path,
            previous_path,
            &ground_source,
            self.objects
                .read()
                .with_players(&self.players)
                .with_team_factory(&self.team_factory),
            mover,
            other,
        )
    }

    /// C++ `Pathfinder::moveAllies` after `computePath` installs a route.
    pub(in super::super::super) fn scoot_allies_off_mover_path(&mut self, object_id: ObjectId) {
        // Under enhanced rules they step aside when he gets there.
        if self.motion_rules.enhanced() { return; }
        let Some(path) = self.objects.get(&object_id).and_then(|obj| {
            if obj.is_kind_of(KindOf::NoCollide) {
                None
            } else {
                Some(obj.movement.path.coords())
            }
        }) else {
            return;
        };
        let nudge_allies =
            self.pathfinding_system
                .allies_to_nudge_off_path(object_id, &path, self.objects.read());
        let mover_path = path;
        for ally in nudge_allies {
            let prev_path = self
                .objects
                .get(&ally)
                .and_then(|o| o.movement_yield.move_away_from)
                .and_then(|id| {
                    self.objects.get(&id).and_then(|prev| {
                        (prev.movement.path.len() >= 2).then(|| prev.movement.path.coords())
                    })
                });
            let yield_path = self.find_move_away_path_with_retry(
                ally,
                object_id,
                &mover_path,
                prev_path.as_deref(),
            );
            if let Some(path) = yield_path {
                if let Some(obj) = self.objects.get_mut(&ally) {
                    let _installed = obj.apply_move_away_path(object_id, &path, self.frame);
                    if obj.ignore_collisions_until_frame > 0
                        && obj.ignore_collisions_until_frame < 100_000
                    {
                        obj.ignore_collisions_until_frame = self.frame.saturating_add(60);
                    }
                }
            }
        }
    }

    /// C++ `AIInternalMoveToState::update` projectile cheap repath (AIStates.cpp:1845-1849).
    /// Airborne projectiles only. A rebuild stamps the frame; a goal already
    /// within 0.25 keeps the existing clock.
    pub(in super::super::super) fn repath_airborne_projectiles(&mut self, object_ids: &[ObjectId]) {
        let goals: Vec<(ObjectId, Vec3)> = object_ids
            .iter()
            .filter_map(|&id| {
                let obj = self.objects.get(&id)?;
                if !obj.is_kind_of(crate::game_logic::KindOf::Projectile)
                    || !matches!(obj.ai_state(), crate::game_logic::AIState::Moving)
                {
                    return None;
                }
                if obj.is_disabled() || obj.host_skip_dead_locomotor() {
                    return None;
                }
                let surfaces = if obj.locomotor_surfaces != 0 {
                    obj.locomotor_surfaces
                } else {
                    generals_sim::pathfinding::SURFACE_GROUND
                };
                if (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) == 0
                    || crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                {
                    return None;
                }
                obj.requested_destination.map(|goal| (id, goal))
            })
            .collect();
        for (id, goal) in goals {
            if self.try_install_flying_quick_path(id, goal) {
                if let Some(obj) = self.objects.get_mut(&id) {
                    if !obj.movement.path.is_empty() {
                        obj.set_locomotor_goal_position_on_path();
                    }
                }
            }
        }
    }

    /// C++ `AIInternalMoveToState::update` goal-moved repath. `MIN_REPATH_TIME` is 10.
    /// Selection never owns a route. Look at one ninth of moving bodies each
    /// tick and spend at most two spare searches. Rotate first consideration
    /// so a long convoy doesn't starve behind an unavoidable crossing.
    pub(in crate::game_logic) fn reconsider_exposed_moves(&mut self, ids: &[ObjectId]) {
        use generals_sim::pathfinding::{PathRoute, PathfindLayerEnum, SURFACE_GROUND};
        if ids.is_empty() || !self.pathfinding_system.grid.has_hazards() {
            return;
        }
        // Vary the starting offset even for convoy sizes divisible by 17.
        let round = self.frame as usize / 9;
        let first = (round * 17 + round / ids.len()) % ids.len();
        let mut searches = 0;
        for &id in ids[first..].iter().chain(&ids[..first]) {
            if id.0 % 9 != self.frame % 9 {
                continue;
            }
            if searches == 2 || !self.pathfinding_system.pathfind_budget_remaining() {
                break;
            }
            let Some(o) = self.objects.get(&id) else {
                continue;
            };
            if !matches!(o.ai_state(), AIState::Moving)
                || !o.is_alive()
                || o.is_disabled()
                || o.waiting_for_path
                || o.queue_for_path_frame > 0
                || o.is_exact_path
                || o.is_attack_path
                || o.is_safe_path
                || o.can_path_through_units
                || o.contained_by.is_some()
                || o.status.airborne_target
                || o.pathfind_layer != PathfindLayerEnum::Ground as u8
                || o.is_kind_of(KindOf::Projectile)
                || o.is_kind_of(KindOf::Aircraft)
                || self.frame.saturating_sub(o.path_timestamp) < 9
            {
                continue;
            }
            let path = &o.movement.path;
            let Some(idx) = o.movement.path_cursor.current() else {
                continue;
            };
            // Follow the installed turns for at most the same 120 world units.
            // A short approach must not hide a hazard just around the corner.
            // Bound work even for densely sampled steering curves.
            let foot = o.is_kind_of(KindOf::Infantry);
            let grid = &self.pathfinding_system.grid;
            let mut from = o.get_position();
            let mut remaining = 120.;
            let mut threatened = None;
            let mut turn = None;
            for (end, node) in path.iter_from_raw(Some(idx)).take(4) {
                if node.layer.is_some_and(|l| l != PathfindLayerEnum::Ground as u8) {
                    break;
                }
                let delta = (node.position - from).with_y(0.);
                let ahead = from + delta.clamp_length_max(remaining);
                let near_risk = grid.segment_risk(from, ahead, foot);
                let length = delta.length();
                if near_risk >= 18 {
                    let risk = if length <= remaining {
                        near_risk
                    } else {
                        grid.segment_risk(from, node.position, foot)
                    };
                    threatened = Some((end, node, length, risk));
                    break;
                }
                remaining -= length;
                if remaining <= 0. {
                    break;
                }
                turn = Some(end);
                from = node.position;
            }
            let Some((end, node, length, old_risk)) = threatened else { continue };
            let goal = node.position;
            let surfaces = if o.locomotor_surfaces == 0 {
                SURFACE_GROUND
            } else {
                o.locomotor_surfaces
            };
            let saved = self.pathfinding_system.adjusts_goal();
            self.pathfinding_system.set_adjust_goal(false);
            searches += 1;
            let candidate = {
                let terrain = read_or_recover(self.world_services.terrain());
                let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    terrain.geometry(),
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
                    false,
                    surfaces,
                    o.crusher_level > 0,
                    Some(id),
                    &ground,
                )
            };
            self.pathfinding_system.set_adjust_goal(saved);
            let Some(mut route) = candidate else { continue };
            // A* centers the goal according to the footprint. Retain the
            // order's sub-cell point, but never accept a neighboring cell or
            // a different floor as a substitute for the waypoint.
            let grid = &self.pathfinding_system.grid;
            if route.len() < 3
                || route.last().is_none_or(|p| grid.world_to_grid(*p) != grid.world_to_grid(goal))
                || route.nodes().last().and_then(|n| n.layer)
                    .is_some_and(|layer| layer != PathfindLayerEnum::Ground as u8)
            {
                continue;
            }
            route.set_node_position(route.nodes().len() - 1, goal);
            if turn.is_some() {
                route.set_node_position(0, from);
            }
            let mut risk = 0;
            let mut distance = 0.;
            let mut prev = from;
            for p in route.iter().skip(1) {
                distance += p.distance(prev);
                risk += self.pathfinding_system.grid.segment_risk(prev, *p, foot);
                prev = *p;
            }
            if risk + 12 >= old_risk || distance > length * 1.55 + 12. {
                continue;
            }
            // Replace just the threatened leg. Keep subsequent waypoints,
            // destination reservations and the existing movement/audio state.
            if node.next_optimized.is_some() {
                let mut tail = path.nodes()[end..].to_vec();
                for n in &mut tail {
                    n.next_optimized = n.next_optimized.map(|i| i - end);
                }
                let Some(tail) = PathRoute::from_nodes(tail, path.blocked_by_ally) else {
                    continue;
                };
                route.append_route(tail);
            }
            if let Some(turn) = turn {
                // Retain the approaching turn and its raw steering samples.
                // The current cursor stays valid and no order is restarted.
                let mut prefix = path.nodes()[..=turn].to_vec();
                prefix[turn].next_optimized = None;
                let Some(mut approach) = PathRoute::from_nodes(prefix, path.blocked_by_ally) else {
                    continue;
                };
                approach.append_route(route);
                route = approach;
            }
            let Some(unit) = self.objects.get_mut(&id) else {
                continue;
            };
            if turn.is_none() {
                unit.movement.path_cursor = route.cursor_at_ordinal(1);
                unit.movement.target_position = Some(route[1]);
            }
            unit.movement.path = route;
            unit.path_timestamp = self.frame;
            unit.refresh_follow_path_extra_distance();
            unit.set_locomotor_goal_position_on_path();
        }
    }

    pub(in super::super::super) fn repath_if_move_goal_moved(&mut self, object_ids: &[ObjectId]) {
        const MIN_REPATH_TIME: u32 = 10;
        let due: Vec<(ObjectId, Vec3)> = object_ids
            .iter()
            .filter_map(|&id| {
                let obj = self.objects.get(&id)?;
                let cur = obj.requested_destination?;
                let prev = obj.path_goal_position?;
                if self.frame.saturating_sub(obj.path_timestamp) <= MIN_REPATH_TIME {
                    return None;
                }
                if obj.waiting_for_path || obj.queue_for_path_frame > 0 {
                    return None;
                }
                if !matches!(obj.ai_state(), crate::game_logic::AIState::Moving)
                    && !obj.has_temporary_ai_move()
                {
                    return None;
                }
                if obj.is_disabled() || obj.host_skip_dead_locomotor() {
                    return None;
                }
                let surfaces = if obj.locomotor_surfaces != 0 {
                    obj.locomotor_surfaces
                } else {
                    generals_sim::pathfinding::SURFACE_GROUND
                };
                if obj.is_kind_of(crate::game_logic::KindOf::Projectile)
                    && (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                    && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                {
                    return None;
                }
                if crate::game_logic::is_same_position_residual(obj.get_position(), prev, cur) {
                    return None;
                }
                Some((id, cur))
            })
            .collect();
        for (id, goal) in due {
            if self.assign_unit_path(id, goal, &[]) {
                if let Some(obj) = self.objects.get_mut(&id) {
                    if !obj.movement.path.is_empty() {
                        obj.set_locomotor_goal_position_on_path();
                    }
                }
            }
        }
    }

    /// C++ `Pathfinder::updateGoal` on path acceptance. Last node, not the click.
    /// Prefer the installed PathNode layer (AIStates.cpp:1783 getLastNode()->getLayer).
    pub(crate) fn register_path_goal(&mut self, unit_id: ObjectId, last: Vec3) {
        let Some(unit) = self.objects.get(&unit_id) else {
            return;
        };
        if unit.is_safe_path {
            return;
        }
        if !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit) {
            let layer = unit.pathfind_goal_layer;
            self.register_path_goal_on_layer(unit_id, last, layer);
            return;
        }
        let layer = unit.movement.last_path_layer().unwrap_or_else(|| {
            let terrain = self.world_services.terrain();
            let terrain = read_or_recover(terrain);
            let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                terrain.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system
                .grid
                .layer_for_destination(last, &source) as u8
        });
        self.register_path_goal_on_layer(unit_id, last, layer);
    }

    /// Register a goal whose original caller already chose the path layer.
    pub(crate) fn register_path_goal_on_layer(&mut self, unit_id: ObjectId, last: Vec3, layer: u8) {
        let Some((
            radius,
            minor_radius,
            old,
            old_layer,
            old_ground,
            position,
            ground,
            aircraft_adjusts,
        )) = self.objects.get(&unit_id).and_then(|unit| {
            if unit.is_kind_of(KindOf::Immobile) {
                return None;
            }
            Some((
                unit.geometry_info().bounding_circle_radius(),
                unit.geometry_info().minor_radius,
                unit.pathfind_goal_cell,
                unit.pathfind_goal_layer,
                unit.pathfind_goal_on_ground,
                unit.get_position(),
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit),
                crate::game_logic::PathfindingGrid::is_aircraft_that_adjusts_destination(unit),
            ))
        })
        else {
            return;
        };
        let grid = &mut self.pathfinding_system.grid;
        let (new_cell, on_ground) = if ground {
            let target_layer = generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32);
            if target_layer == generals_sim::pathfinding::PathfindLayerEnum::Invalid {
                return;
            }
            let (_, center) =
                crate::game_logic::PathfindingGrid::radius_and_center(radius, grid.grid_size());
            let target_cell = grid.cell_for_unit_position(last, center);
            let unchanged = old == (target_cell.x, target_cell.y) && old_layer == layer;
            let on_ground = if unchanged {
                old_ground
            } else {
                target_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground
                    || grid.object_interacts_with_bridge_end(position, minor_radius, target_layer)
            };
            let cell = grid.update_path_goal_cell(crate::game_logic::pathfinding::PathGoalUpdate {
                unit_id: unit_id.0,
                radius,
                old_cell: old,
                old_layer,
                new_layer: layer,
                new_on_ground: on_ground,
                goal: last,
            });
            (cell, on_ground)
        } else {
            (
                grid.update_aircraft_goal_cell(
                    unit_id.0,
                    radius,
                    old,
                    old_layer,
                    last,
                    aircraft_adjusts,
                ),
                old_ground,
            )
        };
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.pathfind_goal_cell = new_cell;
            if ground {
                unit.pathfind_goal_layer = layer;
                unit.pathfind_goal_on_ground = on_ground;
            }
        }
    }

    /// C++ `requestPath(&goal, getAdjustsDestination())` (AIUpdate.cpp:470-475,
    /// AIStates.cpp:1560-1583). Not the aircraft hover/wings adjust.
    pub(crate) fn note_move_to_request_path(&mut self, unit_id: ObjectId) -> bool {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        unit.is_attack_path = false;
        unit.is_approach_path = false;
        unit.is_safe_path = false;
        unit.requested_victim_id = None;
        let landed_chinook = unit.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landed
        });
        unit.set_adjust_destinations(!unit.ultra_accurate);
        let adjusts = !unit.is_parachuting()
            && !landed_chinook
            && !(unit.chinook_ai.is_some() && unit.allow_invalid_position)
            && unit.adjust_destinations();
        unit.is_final_goal = adjusts;
        unit.num_frames_blocked = 0;
        unit.is_blocked_and_stuck = false;
        unit.set_status_moving(true);
        adjusts
    }

    pub(crate) fn apply_arrival_goal_snap(&mut self, id: ObjectId, goal: Option<Vec3>) {
        let _ = goal;
        let Some(obj) = self.objects.get(&id) else {
            return;
        };
        if obj.holds_air_position_when_idle() {
            return;
        }
        if !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj) {
            return;
        }
        // C++ goalPosition reads m_pathfindGoalCell. No registered cell skips
        // setFinalPosition. It does not world_to_grid the raw waypoint.
        let stored = obj.pathfind_goal_cell;
        if stored.0 < 0 || stored.1 < 0 {
            return;
        }
        let pos = obj.get_position();
        let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
        let selection_radius = obj.selection_radius;
        let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(
            selection_radius,
            self.pathfinding_system.grid.grid_size(),
        );
        let goal_cell = crate::game_logic::pathfinding::GridPos::new(stored.0, stored.1);
        let adjusted = ({
            let ground_owner = self.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.map_loaded,
                self.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.grid.adjust_coord_to_ground_cell(
                goal_cell,
                center,
                &ground_source,
            )
        });
        let dx = pos.x - adjusted.x;
        let dz = pos.z - adjusted.z;
        let beyond_one_cell = dx * dx + dz * dz >= cell * cell;
        // Nobody is pulled onto the grid: he stands where he was sent.
        let final_pos = if self.motion_rules.enhanced() {
            pos
        } else if beyond_one_cell {
            ({
                let ground_owner = self.world_services.terrain();
                let ground_loan = read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.map_loaded,
                    self.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system
                    .grid
                    .snap_position(pos, center, &ground_source)
            })
        } else {
            adjusted
        };
        let layer = obj.pathfind_layer;
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.final_position = FinalPosition::new(final_pos, false);
        }
        self.register_path_goal_on_layer(id, final_pos, layer);
    }
}
