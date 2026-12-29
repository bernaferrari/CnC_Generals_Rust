use super::*;
use crate::game_logic::pathfinding::{LineProbe, PathQuery, Traversal};

use crate::read_or_recover;

/// One projection supplies both the steering target and the cursor that
/// arrival consumes. Taking them from different legs causes U-turns.
pub(super) struct GroundLead {
    pub(super) point: Vec3,
    pub(super) layer: Option<u8>,
    pub(super) progress: Option<crate::game_logic::pathfinding::PathCursor>,
}

impl GameLogic {
    pub(super) fn ground_path_lead(&self, id: ObjectId) -> Option<GroundLead> {
        use crate::game_logic::pathfinding::{LineReceiver, PathfindingSystem};
        let objects = self.objects.read()
            .with_players(&self.roster.players)
            .with_team_factory(&self.team_factory);
        let mover = objects.lookup(&id)?;
        let motion = &mover.movement;
        let position = mover.get_position();
        // The first projection establishes the incoming leg before a
        // forward-only cursor can advance it around a bend.
        let progress = (self.rules.motion_rules.enhanced() && motion.path_cursor.previous().is_some())
            .then(|| generals_sim::object::path_progression::ground_progress(
                &motion.path, motion.path_cursor, position,
            ));
        let start = progress.map_or(0, |cursor| motion.path.cursor_ordinal(&cursor).saturating_sub(1));
        let grid = &self.pathfinding_system.grid;
        let (point, _, requested) = PathfindingSystem::compute_point_on_route_for(
            position,
            &motion.path,
            start,
            Some(grid),
            LineProbe {
                surfaces: mover.ground_surfaces(),
                is_crusher: mover.motion.collision.crusher_level > 0,
                ignore_obstacle: self.walls_to_ignore(mover),
                receiver: Some(LineReceiver { mover, objects }),
            },
            self.rules.motion_rules,
        );
        let ground = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        let layer = requested.map(|next| {
            if next == ground || grid.object_interacts_with_bridge_layer(
                position, mover.geometry_info().minor_radius, mover.motion.pathfind_layer, next,
            ) { next } else { ground }
        });
        Some(GroundLead { point, layer, progress })
    }
}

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
                    let surfaces = if obj.motion.locomotor.locomotor_surfaces != 0 {
                        obj.motion.locomotor.locomotor_surfaces
                    } else {
                        Object::default_locomotor_surfaces_for_template(&obj.thing().template)
                    };
                    let quick = (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                        && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj);
                    let aircraft = quick
                        && (obj.is_kind_of(KindOf::Aircraft)
                            || obj.identity.object_type == crate::game_logic::ObjectType::Aircraft)
                        && !obj.is_kind_of(KindOf::Projectile);
                    (
                        obj.get_position(),
                        aircraft,
                        quick,
                        surfaces,
                        obj.motion.collision.crusher_level > 0,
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
            if let Some(obj) = logic.objects.get_mut(&object_id) {
                obj.set_ai_state(
                    state,
                    logic.timing.frame,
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
                .set_adjust_goal(unit.motion.navigation.is_final_goal && unit.adjust_destinations() && !projectile);
        }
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
                start_pos,
                target_position,
                PathQuery::new(self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory), Some(object_id), &ground_source),
                is_aircraft,
                Traversal::new(loco, is_crusher),
            )
        });
        self.pathfinding_system.set_adjust_goal(saved_adjust);

        let need_closest = path.is_none();
        let fallback_state = ai_state_override.unwrap_or(AIState::Moving);
        let mut state_to_apply = None;
        let mut accepted_goal = None;
        if let Some(mut route) = path {
            // A successful same-cell search may return just one point.
            // Normalize it once so both cases use the same movement state.
            let same_cell = route.len() < 2;
            if same_cell {
                let end = route.last().copied().unwrap_or(target_position);
                let layer = route.optimized_layer(0);
                route = crate::game_logic::pathfinding::PathRoute::from_coords(vec![start_pos, end]);
                route.set_node_layer(1, layer);
            }
            self.plan_departure(object_id, &mut route, loco);
            self.refine_ground_goal(object_id, &mut route, target_position, loco);
            if let Some(obj) = self.objects.get_mut(&object_id) {
                let end = route[route.len() - 1];
                accepted_goal = Some(end);
                obj.motion.collision.can_path_through_units = false;
                obj.movement.path_cursor = route.cursor_at_ordinal(1);
                obj.movement.target_position = Some(route[1]);
                obj.movement.path = route;
                obj.motion.navigation.is_attack_path = false;
                obj.motion.navigation.is_exact_path = false;
                obj.motion.navigation.waiting_for_path = false;
                obj.motion.blocking.num_frames_blocked = 0;
                obj.motion.blocking.is_blocked_and_stuck = false;
                obj.motion.navigation.path_timestamp = self.timing.frame;
                obj.refresh_follow_path_extra_distance();
                obj.start_move_at_frame(self.timing.frame);
                obj.set_status_moving(true);
                let event_goal = if same_cell { end } else { target_position };
                self.feedback.movement_events.record(
                    self.timing.frame,
                    object_id,
                    Some(event_goal.to_array()),
                );
                state_to_apply = Some(fallback_state);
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
            if self.rules.motion_rules.enhanced()
                && let Some(o) = self.objects.get_mut(&object_id)
            {
                o.motion.movement_yield.finish_move_away();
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
        let already_allowed = self.objects.get(&mover)?.motion.collision.can_path_through_units;
        let ground_owner = self.services.world_services.terrain();
        let ground_loan = read_or_recover(ground_owner);
        let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
            ground_loan.geometry(),
            self.scenario.map_load.map_loaded,
            self.battle.terrain.as_ref(),
            &self.pathfinding_system.grid,
        );
        let first = self.pathfinding_system.get_move_away_from_path(
            path,
            previous_path,
            &ground_source,
            self.objects
                .read()
                .with_players(&self.roster.players)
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
                .with_players(&self.roster.players)
                .with_team_factory(&self.team_factory),
            mover,
            other,
        )
    }

    /// C++ `Pathfinder::moveAllies` after `computePath` installs a route.
    pub(in super::super::super) fn scoot_allies_off_mover_path(&mut self, object_id: ObjectId) {
        // Under enhanced rules they step aside when he gets there.
        if self.rules.motion_rules.enhanced() { return; }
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
                .and_then(|o| o.motion.movement_yield.move_away_from)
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
            if let Some(path) = yield_path
                && let Some(obj) = self.objects.get_mut(&ally)
            {
                let _installed = obj.apply_move_away_path(object_id, &path, self.timing.frame);
                if obj.motion.collision.ignore_collisions_until_frame > 0
                    && obj.motion.collision.ignore_collisions_until_frame < 100_000
                {
                    obj.motion.collision.ignore_collisions_until_frame =
                        self.timing.frame.saturating_add(60);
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
                let surfaces = obj.ground_surfaces();
                if (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) == 0
                    || crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                {
                    return None;
                }
                obj.motion.navigation.requested_destination.map(|goal| (id, goal))
            })
            .collect();
        for (id, goal) in goals {
            if self.try_install_flying_quick_path(id, goal)
                && let Some(obj) = self.objects.get_mut(&id)
                && !obj.movement.path.is_empty()
            {
                obj.set_locomotor_goal_position_on_path();
            }
        }
    }

    /// C++ `AIInternalMoveToState::update` goal-moved repath. `MIN_REPATH_TIME` is 10.
    /// Selection never owns a route. Look at one ninth of moving bodies each
    /// tick and spend at most two spare searches. Rotate first consideration
    /// so a long convoy doesn't starve behind an unavoidable crossing.
    pub(in crate::game_logic) fn reconsider_exposed_moves(&mut self, ids: &[ObjectId]) {
        use generals_sim::pathfinding::{PathRoute, PathfindLayerEnum};
        if ids.is_empty() || !self.pathfinding_system.grid.has_hazards() {
            return;
        }
        // Vary the starting offset even for convoy sizes divisible by 17.
        let round = self.timing.frame as usize / 9;
        let first = (round * 17 + round / ids.len()) % ids.len();
        let mut searches = 0;
        for &id in ids[first..].iter().chain(&ids[..first]) {
            if id.0 % 9 != self.timing.frame % 9 {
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
                || o.motion.navigation.waiting_for_path
                || o.motion.navigation.queue_for_path_frame > 0
                || o.motion.navigation.is_exact_path
                || o.motion.navigation.is_attack_path
                || o.motion.navigation.is_safe_path
                || o.motion.collision.can_path_through_units
                || o.transit.contained_by.is_some()
                || o.status.airborne_target
                || o.motion.pathfind_layer != PathfindLayerEnum::Ground as u8
                || o.is_kind_of(KindOf::Projectile)
                || o.is_kind_of(KindOf::Aircraft)
                || self.timing.frame.saturating_sub(o.motion.navigation.path_timestamp) < 9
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
            let surfaces = o.ground_surfaces();
            let saved = self.pathfinding_system.adjusts_goal();
            self.pathfinding_system.set_adjust_goal(false);
            searches += 1;
            let candidate = {
                let terrain = read_or_recover(self.services.world_services.terrain());
                let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    terrain.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system.find_path_ex_surfaces(
                    from,
                    goal,
                    PathQuery::new(self.objects
                        .read()
                        .with_players(&self.roster.players)
                        .with_team_factory(&self.team_factory), Some(id), &ground),
                    false,
                    Traversal::new(surfaces, o.motion.collision.crusher_level > 0),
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
            unit.motion.navigation.path_timestamp = self.timing.frame;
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
                let cur = obj.motion.navigation.requested_destination?;
                let prev = obj.motion.navigation.path_goal_position?;
                if self.timing.frame.saturating_sub(obj.motion.navigation.path_timestamp) <= MIN_REPATH_TIME {
                    return None;
                }
                if obj.motion.navigation.waiting_for_path || obj.motion.navigation.queue_for_path_frame > 0 {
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
                let surfaces = obj.ground_surfaces();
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
            if self.assign_unit_path(id, goal, &[])
                && let Some(obj) = self.objects.get_mut(&id)
                && !obj.movement.path.is_empty()
            {
                obj.set_locomotor_goal_position_on_path();
            }
        }
    }

    /// C++ `Pathfinder::updateGoal` on path acceptance. Last node, not the click.
    /// Prefer the installed PathNode layer (AIStates.cpp:1783 getLastNode()->getLayer).
    pub(crate) fn register_path_goal(&mut self, unit_id: ObjectId, last: Vec3) {
        let Some(unit) = self.objects.get(&unit_id) else {
            return;
        };
        if unit.motion.navigation.is_safe_path {
            return;
        }
        if !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit) {
            let layer = unit.motion.navigation.pathfind_goal_layer;
            self.register_path_goal_on_layer(unit_id, last, layer);
            return;
        }
        let layer = unit.movement.last_path_layer().unwrap_or_else(|| {
            let terrain = self.services.world_services.terrain();
            let terrain = read_or_recover(terrain);
            let source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                terrain.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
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
                unit.motion.navigation.pathfind_goal_cell,
                unit.motion.navigation.pathfind_goal_layer,
                unit.motion.navigation.pathfind_goal_on_ground,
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
            unit.motion.navigation.pathfind_goal_cell = new_cell;
            if ground {
                unit.motion.navigation.pathfind_goal_layer = layer;
                unit.motion.navigation.pathfind_goal_on_ground = on_ground;
            }
        }
    }

    /// C++ `requestPath(&goal, getAdjustsDestination())` (AIUpdate.cpp:470-475,
    /// AIStates.cpp:1560-1583). Not the aircraft hover/wings adjust.
    pub(crate) fn note_move_to_request_path(&mut self, unit_id: ObjectId) -> bool {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        unit.motion.navigation.is_attack_path = false;
        unit.motion.navigation.is_approach_path = false;
        unit.motion.navigation.is_safe_path = false;
        unit.motion.navigation.requested_victim_id = None;
        let landed_chinook = unit.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landed
        });
        unit.set_adjust_destinations(!unit.motion.locomotor.ultra_accurate);
        let adjusts = !unit.is_parachuting()
            && !landed_chinook
            && !(unit.aircraft.chinook_ai.is_some() && unit.motion.navigation.allow_invalid_position)
            && unit.adjust_destinations();
        unit.motion.navigation.is_final_goal = adjusts;
        unit.motion.blocking.num_frames_blocked = 0;
        unit.motion.blocking.is_blocked_and_stuck = false;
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
        let stored = obj.motion.navigation.pathfind_goal_cell;
        if stored.0 < 0 || stored.1 < 0 {
            return;
        }
        let pos = obj.get_position();
        // The swept position is already authoritative in interactive play.
        // Only comparison runs need terrain and the legacy cell adjustment.
        let final_pos = if self.rules.motion_rules.enhanced() {
            pos
        } else {
            let grid = &self.pathfinding_system.grid;
            let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(
                obj.display.selection_radius, grid.grid_size(),
            );
            let terrain = read_or_recover(self.services.world_services.terrain());
            let ground = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                terrain.geometry(), self.scenario.map_load.map_loaded, self.battle.terrain.as_ref(), grid,
            );
            let goal_cell = crate::game_logic::pathfinding::GridPos::new(stored.0, stored.1);
            let adjusted = grid.adjust_coord_to_ground_cell(goal_cell, center, &ground);
            let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
            if (pos - adjusted).with_y(0.).length_squared() >= cell * cell {
                grid.snap_position(pos, center, &ground)
            } else {
                adjusted
            }
        };
        let layer = obj.motion.pathfind_layer;
        if let Some(obj) = self.objects.get_mut(&id) {
            obj.motion.navigation.final_position = FinalPosition::new(final_pos, false);
        }
        self.register_path_goal_on_layer(id, final_pos, layer);
    }
}
