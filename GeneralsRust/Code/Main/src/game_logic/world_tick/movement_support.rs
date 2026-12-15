//! Host tick `impl GameLogic` — `movement` locomotor pass and path helpers.
//!
//! The driving GameLogic owns movement and path delivery. Presentation only
//! observes the completed pose; it does not select or step another world.
#![allow(unused_imports, non_snake_case)]
use generals_sim::object::locomotor::FinalPosition;
use super::super::*;
use generals_sim::pathfinding::PathfindLayerEnum;
use crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightData;

/// C++ ANGLE minSpeed delegates to this same position kernel. These are
/// original operation locals, never a temporary canonical AI target/path.
#[derive(Clone, Copy)]
struct AnglePositionGoal {
    position: Vec3,
    speed: f32,
}
impl GameLogic {
    /// Move an object to a target position using pathfinding.
    ///
    /// C++ `AIInternalMoveToState::computePath` never installs a straight-line
    /// fallback through blocked cells (AIStates.cpp:1577-1585). A null path
    /// leaves the unit halted (`update` returns `STATE_FAILURE` at
    /// AIStates.cpp:1771-1778).
    /// If `ai_state_override` is provided, sets that AI state after a real path.
    pub(in super::super) fn move_object_with_pathfinding(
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
        let path = ({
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
            self.pathfinding_system.find_path_ex_surfaces(
                start_pos,
                target_position,
                self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
                is_aircraft,
                loco,
                is_crusher,
                Some(object_id),
                &ground_source,
            )
        });
        self.pathfinding_system.set_adjust_goal(saved_adjust);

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
                    obj.movement.path = crate::game_logic::pathfinding::PathRoute::from_coords(vec![start_pos, dest]);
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
            apply_state(self, state);
            if !closest_installed {
                self.scoot_allies_off_mover_path(object_id);
            }
        }
        installed
    }

    /// C++ AIUpdateInterface::privateMoveAwayFromUnit retries with the
    /// receiving unit's path-through-units flag set before the second search.
    pub(in super::super) fn find_move_away_path_with_retry(
        &mut self,
        mover: ObjectId,
        other: ObjectId,
        path: &[Vec3],
        previous_path: Option<&[Vec3]>,
    ) -> Option<crate::game_logic::pathfinding::PathRoute> {
        let already_allowed = self.objects.get(&mover)?.can_path_through_units;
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
        let first = self.pathfinding_system.get_move_away_from_path(
            path,
            previous_path,
            &ground_source,
            self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
            self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
            mover,
            other,
        )
    }

    /// C++ `Pathfinder::moveAllies` after `computePath` installs a route.
    pub(in super::super) fn scoot_allies_off_mover_path(&mut self, object_id: ObjectId) {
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
    pub(in super::super) fn repath_airborne_projectiles(&mut self, object_ids: &[ObjectId]) {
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
    pub(in super::super) fn repath_if_move_goal_moved(&mut self, object_ids: &[ObjectId]) {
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
    /// C++ doLocomotor pass for every object: repath bookkeeping, then the
    /// per-unit path follow and pose integrate. Body of `update_movement`
    /// after the GameWorld movement-authority early-return (pure code motion;
    /// the authority gate itself lives in `movement.rs`).
    pub(in super::super) fn update_movement_locomotor_pass(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_movement_locomotor_pass_with_effects(object_ids, dt, &mut Default::default())
    }

    pub(in super::super) fn update_movement_locomotor_pass_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut travel_pass = super::motion_sweep::TravelPass::default();
        let pose_frame = self.frame;
        // C++ m_isBlockedAndStuck → patchPath; requestSafePath → findSafePath Dijkstra.
        let mut repaths: Vec<(ObjectId, crate::game_logic::pathfinding::PathRoute, bool)> = Vec::new();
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
                            self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                                    self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                                self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                    match ({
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
                            self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                                    self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                                self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                                    self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
            let has_route = path.len() >= 2;
            let adjusted_layer = self.objects.get(&id).and_then(|obj| {
                if has_route && obj.ultra_accurate {
                    obj.requested_destination.map(|dest| self.path_layer_for_point(dest))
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
            let keep_path = self
                .objects
                .get(&id)
                .is_some_and(|obj| obj.movement.path.is_empty() || obj.movement_yield.move_away_frames > 0);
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
            obj.queue_for_path_frame = self.frame.wrapping_add(
                generals_sim::time::LOGIC_HZ,
            );
            obj.num_frames_blocked = 0;
            obj.path_timestamp = self.frame;
            obj.is_blocked = false;
            obj.is_blocked_and_stuck = false;
            obj.retry_path = false;
            obj.set_status_moving(false);
        }

        for &id in object_ids {
            let needs_transport_return = self
                .objects
                .get(&id)
                .is_some_and(|object| object.transport_movement().state.is_some());
            if needs_transport_return {
                self.prepare_transport_return_path(id);
            }
            let mut idle_after_locomotion = false;
            let (ground_y, surface_y, climber_ahead_y, cell_type, underwater, deck_drop) = {
                let Some(obj) = self.objects.get(&id) else {
                    continue;
                };
                if obj.is_kind_of(KindOf::Immobile)
                    || obj
                        .artillery_barrage_transport
                        .as_ref()
                        .is_some_and(HostArtilleryBarrageFlightData::uses_wing_physics)
                    || self.authored_paradrop_owns_motion(id, obj)
                {
                    continue;
                }
                let pos = obj.get_position();
                let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                    logical: Some(self.world_services.terrain().as_ref()),
                    grid: &self.pathfinding_system.grid,
                    terrain: self.terrain.as_ref(),
                };
                let smooth = matches!(
                    obj.loco_behavior_z,
                    LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                );
                let (gy, sy, underwater) = if smooth {
                    let ground = flight_terrain.raw_ground(pos, obj.ground_height);
                    (ground, ground, self.is_underwater_at(pos))
                } else {
                    let (land, surface, underwater) = self.terrain_surface_and_underwater_at(pos);
                    let ground = land.unwrap_or(obj.ground_height);
                    (ground, surface.unwrap_or(ground), underwater)
                };
                let sy = if matches!(
                    obj.loco_behavior_z,
                    LocomotorBehaviorZ::RelativeToGroundAndBuildings
                ) {
                    self.ground_or_structure_height_at(pos, gy)
                } else if smooth {
                    flight_terrain.highest_surface(obj)
                } else {
                    sy
                };
                let ahead_y = if matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
                    if let Some(tgt) = obj.movement.target_position {
                        let dx = tgt.x - pos.x;
                        let dz = tgt.z - pos.z;
                        let dlen = (dx * dx + dz * dz).sqrt();
                        let ahead = if dlen > 0.001 {
                            Vec3::new(pos.x + dx / dlen, pos.y, pos.z + dz / dlen)
                        } else {
                            pos
                        };
                        self.terrain_height_at(ahead).unwrap_or(pos.y)
                    } else {
                        pos.y
                    }
                } else {
                    pos.y
                };
                let layer = obj.pathfind_layer;
                let cell_type = self.pathfinding_system.grid.locomotor_cell_type(pos, layer);
                // C++ Locomotor.cpp:1000-1003. DECK_HEIGHT_OFFSET lowers the
                // airborne sample by the producer's landing deck before both tests.
                let deck_drop = if obj.core.object_status_bits != 0
                    && obj.producer_id.is_some()
                    && obj.has_object_status_bit("DECK_HEIGHT_OFFSET")
                {
                    obj.producer_id
                        .and_then(|pid| self.objects.get(&pid))
                        .and_then(|producer| {
                            producer
                                .thing()
                                .template
                                .parking_place
                                .as_ref()
                                .map(|pp| pp.landing_deck_height_offset)
                        })
                        .unwrap_or(0.0)
                } else {
                    0.0
                };
                (gy, sy, ahead_y, cell_type, underwater, deck_drop)
            };
            // C++ setFinalPosition(goalPosition): capture the path's last node
            // before stop_moving() clears the path.
            let mut plant_goal: Option<Vec3> = None;
            let mut blocked_out = false;
            let mut restamp_after_move = false;
            let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                logical: Some(self.world_services.terrain().as_ref()),
                grid: &self.pathfinding_system.grid,
                terrain: self.terrain.as_ref(),
            };
            'unit: {
                if let Some(mut obj) = self.objects.get_mut(&id) {
                    obj.physics_motion.clear_frame_landing_splat();
                    if obj.is_disabled() {
                        if obj.status.disabled_freefall {
                            // Release both the object and borrowed terrain view before original Body callbacks.
                            let _ = obj;
                            let _ = flight_terrain;
                            self.drive_owned_contact_with_effects(
                                id,
                                crate::game_logic::object::StampContact::Start(ground_y),
                                Object::step_stamp_contact_with_effects,
                                effects,
                            )?;
                            let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            let Some(mut obj) = self.objects.get_mut(&id) else {
                                break 'unit;
                            };
                        } else {
                            obj.movement.velocity = Vec3::ZERO;
                        }
                        break 'unit;
                    }
                    // C++ Locomotor.cpp:954-958 getIsStunned — no motive walk.
                    // Leave velocity for PhysicsBehavior tumble / shock tick.
                    if obj.is_shock_stunned() {
                        // Release both the object and borrowed terrain view before original Body callbacks.
                        let _ = obj;
                        let _ = flight_terrain;
                        self.drive_owned_contact_with_effects(
                            id,
                            crate::game_logic::object::StampContact::Start(ground_y),
                            Object::step_stamp_contact_with_effects,
                            effects,
                        )?;
                        let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            grid: &self.pathfinding_system.grid,
                            terrain: self.terrain.as_ref(),
                        };
                        let Some(mut obj) = self.objects.get_mut(&id) else {
                            break 'unit;
                        };
                        break 'unit;
                    }
                    // C++ locoUpdate_moveTowardsPosition always applyMotiveForce(0)
                    // so collide/friction treat the unit as driven (Locomotor.cpp:1010-1014).
                    let mut angle_position_goal = None;
                    if obj.locomotor_goal_type == LocoGoalType::Angle {
                        obj.choose_good_locomotor_from_current_set(
                            cell_type,
                            self.locomotor_definitions.receiving(),
                        );
                        obj.tick_do_locomotor_blocked_frames();
                        // C++ doLocomotor still advances blocked bookkeeping
                        // when chooseGoodLocomotorFromCurrentSet leaves no
                        // current member, but member physics and movement are
                        // inside `if (m_curLocomotor)`.
                        if obj.selected_locomotor_definition.is_none() {
                            break 'unit;
                        }
                        obj.set_locomotor_physics_options();
                        obj.final_position.cancel();
                        obj.maintain_pos_valid = false;
                        if obj.min_speed > 0.0 {
                            // getMinSpeed is source dist/frame. Main's admitted
                            // minimum is units/sec; convert only this source local.
                            let distance = 2.0 * (obj.min_speed / 30.0);
                            let angle = obj.locomotor_goal_angle;
                            let position = obj.get_position()
                                + Vec3::new(angle.cos() * distance, 0.0, -angle.sin() * distance);
                            angle_position_goal = Some(AnglePositionGoal {
                                position,
                                speed: obj.min_speed,
                            });
                            obj.set_face_loco_frame(self.frame);
                        } else {
                            let pos = obj.get_position();
                            let angle = obj.locomotor_goal_angle;
                            let goal =
                                pos + Vec3::new(angle.cos() * 1000.0, 0.0, -angle.sin() * 1000.0);
                            // Source rotateTowardsPosition uses full maxTurnRate,
                            // not moveTowardsPositionWheels' speed turn factor.
                            let max_turn = obj.effective_turn_rate() * dt;
                            let _ = obj;
                            let _ = flight_terrain;
                            if self
                                .rotate_owned_pivot_with_effects(
                                    id, goal, max_turn, pose_frame, effects,
                                )
                                .is_none()
                            {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            obj.set_face_loco_frame(self.frame);
                            // Leftover unused `handle_behavior_z_for` via leftover
                            // `get_surface_ht_at_pt`. Single Z — never pose-Y then double.
                            let sy = if matches!(
                                obj.loco_behavior_z,
                                LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                            ) {
                                flight_terrain.highest_surface(obj)
                            } else {
                                surface_y
                            };
                            let face_goal_y = obj.get_position().y;
                            let z_goal = Some(face_goal_y);
                            let _ = obj;
                            let _ = flight_terrain;
                            if !self.apply_owned_locomotor_z_with_effects(
                                id, z_goal, pose_frame, effects,
                            )? {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            obj.stamp_airborne_target_from_locomotor();
                            if obj.num_frames_blocked > 1 {
                                obj.num_frames_blocked = 1;
                            }
                            obj.cur_max_blocked_speed = 999_999.0;
                            break 'unit;
                        }
                    }

                    let has_move_goal = angle_position_goal.is_some()
                        || obj.movement.target_position.is_some()
                        || !obj.movement.path.is_empty();
                    // C++ POSITION/ANGLE goals clear m_doFinalPosition.
                    // NONE is the only case that may keep the slide.
                    if has_move_goal && obj.locomotor_goal_type != LocoGoalType::None {
                        obj.final_position.cancel();
                    }
                    let skip_loco_move = angle_position_goal.is_none()
                        && obj.waiting_for_path
                        && obj.movement.path.is_empty()
                        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath;
                    // C++ Locomotor.cpp:1055 — treatAsAirborne skips appearance
                    // 2D motive only. handleBehaviorZ, IS_BRAKING, braking cheat,
                    // path advance, hover OVER_WATER, and arrival still run
                    // (hq-hq4t8).
                    let allow_2d_motive = obj.allows_airborne_motive_force()
                        || !obj
                            .height_treats_as_airborne(obj.get_position().y - ground_y - deck_drop);
                    if obj.is_rappelling() {
                        // C++ AIRappelState owns Z; handleBehaviorZ must not snap to Y=0.
                        // Release both the object and borrowed terrain view before original Body callbacks.
                        let _ = obj;
                        let _ = flight_terrain;
                        self.drive_owned_contact_with_effects(
                            id,
                            crate::game_logic::object::StampContact::Start(ground_y),
                            Object::step_stamp_contact_with_effects,
                            effects,
                        )?;
                        let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            grid: &self.pathfinding_system.grid,
                            terrain: self.terrain.as_ref(),
                        };
                        let Some(mut obj) = self.objects.get_mut(&id) else {
                            break 'unit;
                        };
                        break 'unit;
                    }

                    // C++ doLocomotor: chooseGoodLocomotorFromCurrentSet then blocked bookkeeping.
                    if angle_position_goal.is_none() {
                        obj.choose_good_locomotor_from_current_set(
                            cell_type,
                            self.locomotor_definitions.receiving(),
                        );
                        obj.tick_do_locomotor_blocked_frames();
                        // Match AIUpdateInterface::doLocomotor: selection and
                        // blocked bookkeeping precede a nullable member gate;
                        // setPhysicsOptions and the remainder require a loco.
                        if obj.selected_locomotor_definition.is_none() {
                            break 'unit;
                        }
                        obj.set_locomotor_physics_options();
                    }
                    obj.is_blocked = false;
                    if obj.waiting_for_path
                        && obj.movement.path.is_empty()
                        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath
                    {
                        // C++ returns UPDATE_SLEEP_FOREVER before the airborne
                        // stamp and the blocked-speed reset (AIUpdate.cpp:2161).
                        break 'unit;
                    }
                    // AIUpdate.cpp:2185-2189 projects the raw/optimized path
                    // once, then updates the layer before the locomotor runs.
                    let mut ground_path_lead = None;
                    if angle_position_goal.is_none()
                        && !obj.host_skip_dead_locomotor()
                        && obj.locomotor_goal_type == LocoGoalType::PositionOnPath
                        && !obj.movement.path.is_empty()
                        && crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
                    {
                        let _ = obj;
                        let _ = flight_terrain;
                        let (lead, layer) = {
                            let objects = self.objects.read().with_players(&self.players)
                                .with_team_factory(&self.team_factory);
                            let Some(mover) = objects.lookup(&id) else { break 'unit };
                            let surfaces = if mover.locomotor_surfaces != 0 {
                                mover.locomotor_surfaces
                            } else {
                                generals_sim::pathfinding::SURFACE_GROUND
                            };
                            let (lead, _, requested) = crate::game_logic::PathfindingSystem::compute_point_on_route_for(
                                mover.get_position(), &mover.movement.path, 0,
                                Some(&self.pathfinding_system.grid), surfaces,
                                mover.crusher_level > 0,
                                mover.ignored_obstacle_id.map(|obstacle| obstacle.0),
                                Some(crate::game_logic::pathfinding::LineReceiver { mover, objects }),
                            );
                            let layer = requested.map(|requested| {
                                if requested == 1 || self.pathfinding_system.grid.object_interacts_with_bridge_layer(
                                    mover.get_position(), mover.geometry_info().minor_radius,
                                    mover.pathfind_layer, requested,
                                ) { requested } else { 1 }
                            });
                            (lead, layer)
                        };
                        ground_path_lead = Some(lead);
                        if let Some(layer) = layer {
                            self.set_owned_pathfinder_layer(id, layer);
                        }
                        flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            grid: &self.pathfinding_system.grid,
                            terrain: self.terrain.as_ref(),
                        };
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                    }
                    blocked_out = angle_position_goal.is_none() && obj.num_frames_blocked > 0;
                    if has_move_goal && !skip_loco_move {
                        obj.apply_motive_force(glam::Vec3::ZERO, self.frame);
                    }
                    let here = obj.get_position();
                    let cell = self.pathfinding_system.grid.world_to_grid(here);
                    let unpinched_cliff = cell_type
                        == generals_sim::pathfinding::PathfindCellType::Cliff
                        && !self.pathfinding_system.grid.is_pinched(cell);
                    let in_move = obj.status.moving || has_move_goal;
                    if in_move && unpinched_cliff {
                        let climb = 1u128
                            << crate::game_logic::host_enum_table_residual::climbing_model_bit();
                        let rappel = 1u128
                            << crate::game_logic::host_enum_table_residual::rappelling_model_bit();
                        if obj.moving_backwards {
                            obj.model_condition_bits &= !climb;
                        } else {
                            obj.model_condition_bits &= !rappel;
                        }
                    }
                    if obj.num_frames_blocked > 7 {
                        // > 1/4 s blocked clears MODELCONDITION_MOVING only.
                        obj.clear_moving_model_bits();
                    } else if in_move {
                        obj.stamp_internal_move_cliff_model(unpinched_cliff);
                    }
                    if in_move
                        && !obj.movement.path.is_empty()
                        && obj.locomotor_goal_type != LocoGoalType::PositionExplicit
                        && obj.locomotor_goal_type != LocoGoalType::Angle
                    {
                        obj.set_locomotor_goal_position_on_path();
                    }
                    obj.apply_hover_over_water(underwater);
                    // C++ locoUpdate_moveTowardsPosition:968-977 — non-air invalid
                    // terrain runs fixInvalidPosition and returns (no 2D motive).
                    if has_move_goal && !skip_loco_move {
                        let surfaces = if obj.locomotor_surfaces != 0 {
                            obj.locomotor_surfaces
                        } else {
                            generals_sim::pathfinding::SURFACE_GROUND
                        };
                        let air = (surfaces & generals_sim::pathfinding::SURFACE_AIR) != 0;
                        if !air && !obj.allow_invalid_position {
                            let pos = obj.get_position();
                            if !valid_movement_terrain_at(
                                &self.pathfinding_system.grid,
                                surfaces,
                                pos,
                                obj.pathfind_layer,
                            ) && try_fix_invalid_position_3x3(
                                obj,
                                &self.pathfinding_system.grid,
                                surfaces,
                                self.frame,
                            ) {
                                let z_goal = None;
                                let _ = obj;
                                let _ = flight_terrain;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Release both the object and borrowed terrain view before original Body callbacks.
                                let _ = obj;
                                let _ = flight_terrain;
                                self.drive_owned_contact_with_effects(
                                    id,
                                    crate::game_logic::object::StampContact::Start(ground_y),
                                    Object::step_stamp_contact_with_effects,
                                    effects,
                                )?;
                                let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                let Some(mut obj) = self.objects.get_mut(&id) else {
                                    break 'unit;
                                };
                                if !blocked_out && obj.num_frames_blocked > 1 {
                                    obj.num_frames_blocked = 1;
                                }
                                obj.cur_max_blocked_speed = 999_999.0;
                                break 'unit;
                            }
                        }
                    }
                    if obj.host_skip_dead_locomotor() {
                        if !blocked_out && obj.num_frames_blocked > 1 {
                            obj.num_frames_blocked = 1;
                        }
                        obj.cur_max_blocked_speed = 999_999.0;
                        let z_goal = None;
                        let _ = obj;
                        let _ = flight_terrain;
                        if !self
                            .apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)?
                        {
                            break 'unit;
                        }
                        flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            grid: &self.pathfinding_system.grid,
                            terrain: self.terrain.as_ref(),
                        };
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                        // Release both the object and borrowed terrain view before original Body callbacks.
                        let _ = obj;
                        let _ = flight_terrain;
                        self.drive_owned_contact_with_effects(
                            id,
                            crate::game_logic::object::StampContact::Start(ground_y),
                            Object::step_stamp_contact_with_effects,
                            effects,
                        )?;
                        let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            grid: &self.pathfinding_system.grid,
                            terrain: self.terrain.as_ref(),
                        };
                        let Some(mut obj) = self.objects.get_mut(&id) else {
                            break 'unit;
                        };
                        break 'unit;
                    }

                    // Horizontal (XZ) distance — path grid / terrain height use Y separately,
                    // and 3D distance falsely stalls waypoint advance when |ΔY| is large.
                    let horiz = |a: Vec3, b: Vec3| {
                        let dx = a.x - b.x;
                        let dz = a.z - b.z;
                        (dx * dx + dz * dz).sqrt()
                    };
                    let z_motive = matches!(
                        obj.loco_behavior_z,
                        LocomotorBehaviorZ::SurfaceRelativeHeight
                            | LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                            | LocomotorBehaviorZ::AbsoluteHeight
                            | LocomotorBehaviorZ::FixedSurfaceRelativeHeight
                            | LocomotorBehaviorZ::FixedAbsoluteHeight
                            | LocomotorBehaviorZ::RelativeToGroundAndBuildings
                    ) || matches!(
                        obj.loco_appearance,
                        LocomotorAppearance::Hover | LocomotorAppearance::Wings
                    );
                    // C++ moveTowardsPositionClimb latches FLAG_CLIMBING on real
                    // goal Z (host Y). Flattening that Y made dz==0 so CLIMBER
                    // never slowed or reversed (Locomotor.cpp:1711-1739).
                    let keep_goal_y = z_motive
                        || matches!(obj.loco_appearance, LocomotorAppearance::Climber)
                        || obj.host_uses_close_enough_dist_3d();
                    let close_enough = obj.host_close_enough_dist();

                    // C++ advances the waypoint at most once per frame; the
                    // post-integration advance below is suppressed when the
                    // top-of-loop projection advance already consumed
                    // waypoints.
                    let mut advanced_index_this_frame = false;
                    // C++ moveTowardsPositionLegs compares goalPos.z before the
                    // XZ march flattens it (Locomotor.cpp:1596-1598).
                    let mut raw_goal_y: Option<f32> = None;
                    if angle_position_goal.is_none()
                        && !obj.movement.path.is_empty()
                        && obj.movement.path_cursor.current().is_some()
                    {
                        let current_pos = obj.get_position();
                        // C++ Path::computePointOnPath (AIPathfind.cpp:769-860)
                        // advances the closest segment by forward projection —
                        // the lead points past node[i], so gating the index on
                        // a node radius stalled corner-cutting units in
                        // stop-go loops. Advance while the projection is past
                        // node[i]; arrival is a separate final-goal check.
                        let advanced = Self::advance_path_index_by_projection(
                            &obj.movement.path,
                            obj.movement.path_cursor,
                            current_pos,
                        );
                        if advanced != obj.movement.path_cursor {
                            obj.movement.path_cursor = advanced;
                            obj.refresh_follow_path_extra_distance();
                            advanced_index_this_frame = true;
                        }

                        // Arrival is only the final goal node: locomotor
                        // close-enough distance to the last node, with the C++
                        // ground sanity refusing to plant when 2D to it exceeds
                        // 4*PATHFIND_CELL_SIZE (AIStates.cpp:1887-1904).
                        if !obj.movement.has_next_path_node() {
                            let last = *obj.movement.path.last().unwrap();
                            if generals_sim::object::path_progression::evaluate_final_path_arrival(
                                obj.host_locomotor_distance_to_goal(current_pos, last),
                                close_enough,
                                horiz(current_pos, last),
                                z_motive,
                            ) {
                                obj.movement.path_cursor.advance(&obj.movement.path);
                                advanced_index_this_frame = true;
                                obj.note_waypoint_path_arrival();
                                let transport = obj.transport_movement();
                                let do_evac = transport.pending_evacuate;
                                let and_exit = transport.pending_exit;
                                if obj.needs_internal_move_arrival_observation() {
                                    plant_goal = obj.movement.path.last().copied();
                                    obj.finish_locomotor_path_leg(
                                        &mut crate::game_logic::ObjectAudio::queue(
                                            &mut self.queued_audio_events,
                                        ),
                                    );
                                    if obj.holds_air_position_when_idle() {
                                        let surface_y = flight_terrain
                                            .surface_at(obj.get_position(), obj.ground_height);
                                        let _ = obj;
                                        let _ = flight_terrain;
                                        if !self.maintain_owned_locomotor_appearance_with_effects(
                                            id, dt, pose_frame, surface_y, effects,
                                        ) {
                                            break 'unit;
                                        }
                                        flight_terrain = super::flight_terrain::FlightTerrainView {
                                            logical: Some(self.world_services.terrain().as_ref()),
                                            terrain: self.terrain.as_ref(),
                                            grid: &self.pathfinding_system.grid,
                                        };
                                        obj = match self.objects.get_mut(&id) {
                                            Some(object) => object,
                                            None => break 'unit,
                                        };
                                    }
                                } else if obj.holds_air_position_when_idle() {
                                    obj.movement.clear_path();
                                    obj.movement.target_position = None;
                                    obj.maintain_pos_valid = false;
                                    obj.can_path_through_units = false;
                                    obj.ignored_obstacle_id = None;
                                    obj.queue_for_path_frame = 0;
                                    obj.set_precise_z_pos(false);
                                    obj.set_status_moving(false);
                                    if adjusts_destination_now(obj) {
                                        obj.set_locomotor_goal_none();
                                    }
                                    let surface_y = flight_terrain
                                        .surface_at(obj.get_position(), obj.ground_height);
                                    let _ = obj;
                                    let _ = flight_terrain;
                                    if !self.maintain_owned_locomotor_appearance_with_effects(
                                        id, dt, pose_frame, surface_y, effects,
                                    ) {
                                        break 'unit;
                                    }
                                    flight_terrain = super::flight_terrain::FlightTerrainView {
                                        logical: Some(self.world_services.terrain().as_ref()),
                                        terrain: self.terrain.as_ref(),
                                        grid: &self.pathfinding_system.grid,
                                    };
                                    obj = match self.objects.get_mut(&id) {
                                        Some(object) => object,
                                        None => break 'unit,
                                    };
                                } else {
                                    plant_goal = obj.movement.path.last().copied();
                                    if matches!(obj.ai_state(), AIState::AttackMoving) {
                                        obj.movement.clear_path();
                                        obj.movement.target_position = None;
                                        let crate_leg = obj.requested_victim_id.is_some_and(|id| {
                                            self.host_money_crates.get(id).is_some()
                                        });
                                        if crate_leg {
                                            obj.requested_victim_id = None;
                                        }
                                        let resume = if crate_leg {
                                            obj.requested_destination
                                        } else {
                                            None
                                        };
                                        if let Some(dest) = resume {
                                            obj.movement.target_position = Some(dest);
                                            obj.set_status_moving(true);
                                        } else {
                                            obj.set_status_moving(false);
                                            if adjusts_destination_now(obj) {
                                                obj.set_locomotor_goal_none();
                                            }
                                        }
                                    } else {
                                        obj.can_path_through_units = false;
                                        obj.set_precise_z_pos(false);
                                        obj.ignored_obstacle_id = None;
                                        obj.queue_for_path_frame = 0;
                                        idle_after_locomotion |= generals_sim::object::move_completion_enters_idle(
                                            matches!(obj.ai_state(), AIState::Moving | AIState::AttackMoving),
                                            obj.has_temporary_ai_move(),
                                            matches!(
                                                obj.retained_ai_root_state(),
                                                AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
                                            ),
                                        );
                                        obj.stop_moving(
                                            &mut crate::game_logic::ObjectAudio::queue(
                                                &mut self.queued_audio_events,
                                            ),
                                        );
                                        if adjusts_destination_now(obj) {
                                            obj.set_locomotor_goal_none();
                                        }
                                    }
                                }
                                if do_evac {
                                    obj.unit_ai_runtime.update_transport_movement(|movement| {
                                        movement.pending_evacuate = true;
                                        movement.pending_exit = and_exit;
                                    });
                                }
                                let z_goal = None;
                                let _ = obj;
                                let _ = flight_terrain;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Release both the object and borrowed terrain view before original Body callbacks.
                                let _ = obj;
                                let _ = flight_terrain;
                                self.drive_owned_contact_with_effects(
                                    id,
                                    crate::game_logic::object::StampContact::Start(ground_y),
                                    Object::step_stamp_contact_with_effects,
                                    effects,
                                )?;
                                let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                let Some(mut obj) = self.objects.get_mut(&id) else {
                                    break 'unit;
                                };
                                break 'unit;
                            }
                        }

                        // Flight ignores obstacles and heads to the final node.
                        let lead = ground_path_lead
                            .or_else(|| obj.movement.path.last().copied())
                            .unwrap_or(current_pos);
                        let mut target = lead;
                        raw_goal_y = Some(lead.y);
                        // Ground locos keep XZ march; Z-motive / Climber keep lead Y
                        // so preferredHeight can rise and climb can latch on dz.
                        if !keep_goal_y {
                            target.y = current_pos.y;
                        }
                        obj.movement.target_position = Some(target);
                    }

                    if let Some(target_pos) = angle_position_goal
                        .map(|goal| goal.position)
                        .or(obj.movement.target_position)
                    {
                        let current_pos = obj.get_position();
                        // XZ heading only — do not dive to Y=0 path cells. Height is
                        // handleBehaviorZ (preferredHeight + surface), not path Y.
                        let mut flat_target = target_pos;
                        flat_target.y = current_pos.y;
                        if matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
                            let dx = flat_target.x - current_pos.x;
                            let dz = flat_target.z - current_pos.z;
                            if dx * dx + dz * dz < 1.0e-4 {
                                if let Some(node) = obj.movement.current_path_position()
                                {
                                    flat_target.x = node.x;
                                    flat_target.z = node.z;
                                }
                            }
                        }
                        // Keep the precise vertical goal and let the ordinary
                        // hover motor translate independently of fuselage yaw.
                        let departure = if angle_position_goal.is_none() {
                            hover_departure(obj, current_pos, target_pos.y, self.frame)
                        } else {
                            None
                        };
                        if let Some(slide) = departure {
                            flat_target = slide.goal;
                        }
                        let direction = (flat_target - current_pos).normalize_or_zero();

                        if direction.length() > 0.0 {
                            // C++ locoUpdate_moveTowardsPosition clears this first
                            // (Locomotor.cpp:932). Maintain-hover is the zero-delta arm.
                            obj.maintain_pos_valid = false;
                            let mut desired_angle = (-direction.z).atan2(direction.x);
                            // C++ AIUpdate.cpp:2145-2148. FAST_AS_POSSIBLE stays at max.
                            // Climb flags live in moveTowardsPositionClimb, after the blocked return.
                            let mut speed = angle_position_goal
                                .map_or_else(|| obj.effective_max_speed(), |goal| goal.speed);
                            if angle_position_goal.is_none() && obj.desired_speed < speed {
                                speed = obj.desired_speed.max(0.0);
                            }
                            // C++ POSITION_EXPLICIT skips only the bump-speed cap
                            // (AIUpdate.cpp:2197). It still calls locoUpdate with
                            // &blocked ( :2149 ), so the scrub and pivot run.
                            if angle_position_goal.is_none()
                                && obj.locomotor_goal_type != LocoGoalType::PositionExplicit
                            {
                                let speed_decision = obj.decide_do_locomotor_blocked_speed(speed);
                                // AIUpdate.cpp:2208 else. Do not clear when the cap branch ran.
                                if blocked_out && speed_decision.clear_blocked_out_parameter {
                                    blocked_out = false;
                                }
                                speed = speed_decision.speed;
                            }
                            let mut loco_blocked = blocked_out;
                            if loco_blocked {
                                if speed > obj.movement.velocity.length() {
                                    loco_blocked = false;
                                }
                                let air = (obj.locomotor_surfaces
                                    & generals_sim::pathfinding::SURFACE_AIR)
                                    != 0;
                                if air
                                    && obj.height_treats_as_airborne(
                                        current_pos.y - ground_y - deck_drop,
                                    )
                                {
                                    loco_blocked = false;
                                }
                                // AIUpdate.cpp:2270 clamps whenever this frame's
                                // blocked out-param is false, including the
                                // desiredSpeed > velocity clear at Locomotor.cpp:1018.
                                if !loco_blocked {
                                    blocked_out = false;
                                    if obj.num_frames_blocked > 1 {
                                        obj.num_frames_blocked = 1;
                                    }
                                }
                            }
                            if loco_blocked {
                                obj.scrub_velocity_2d(speed);
                                if obj.wander_width_factor == 0.0 {
                                    // C++ Locomotor.cpp:1035: blocked stays set only
                                    // while the pivot yaw is not TURN_NONE. AIUpdate.cpp:2270
                                    // then clamps m_blockedFrames back to 1.
                                    let max_turn = obj.effective_turn_rate() * dt;
                                    let _ = obj;
                                    let _ = flight_terrain;
                                    let Some((turning, _)) = self.rotate_owned_pivot_with_effects(
                                        id,
                                        flat_target,
                                        max_turn,
                                        pose_frame,
                                        effects,
                                    ) else {
                                        break 'unit;
                                    };

                                    flight_terrain = super::flight_terrain::FlightTerrainView {
                                        logical: Some(self.world_services.terrain().as_ref()),
                                        grid: &self.pathfinding_system.grid,
                                        terrain: self.terrain.as_ref(),
                                    };
                                    obj = match self.objects.get_mut(&id) {
                                        Some(object) => object,
                                        None => break 'unit,
                                    };

                                    if turning == crate::game_logic::PhysicsTurningType::TurnNone {
                                        blocked_out = false;
                                        if obj.num_frames_blocked > 1 {
                                            obj.num_frames_blocked = 1;
                                        }
                                    }
                                }

                                let z_goal = angle_position_goal.map(|goal| goal.position.y);
                                let _ = obj;
                                let _ = flight_terrain;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Release both the object and borrowed terrain view before original Body callbacks.
                                let _ = obj;
                                let _ = flight_terrain;
                                self.drive_owned_contact_with_effects(
                                    id,
                                    crate::game_logic::object::StampContact::Start(ground_y),
                                    Object::step_stamp_contact_with_effects,
                                    effects,
                                )?;
                                let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                let Some(mut obj) = self.objects.get_mut(&id) else {
                                    break 'unit;
                                };
                                obj.cur_max_blocked_speed = 999_999.0;
                                break 'unit;
                            }
                            // C++ moveTowardsPositionClimb (Locomotor.cpp:1704-1739) only if the blocked check did not return.
                            if matches!(obj.loco_appearance, LocomotorAppearance::Climber) {
                                // A blocked line-check returns the segment start,
                                // whose Y is the unit. C++ dz uses goalPos.z
                                // (Locomotor.cpp:1710), the path node.
                                let climb_goal = obj.movement.current_path_position().unwrap_or(target_pos);
                                let backwards = obj.update_climber_flags(
                                    current_pos,
                                    climb_goal,
                                    climber_ahead_y,
                                );
                                if backwards {
                                    desired_angle += std::f32::consts::PI;
                                }
                                speed *=
                                    obj.climber_slope_speed_scale(current_pos.y, climber_ahead_y);
                            }

                            let dist = horiz(current_pos, flat_target);
                            // C++ Path::computePointOnPath distAlongPath (AIPathfind.cpp:997)
                            // then locoUpdate_moveTowardsPosition raise (Locomotor.cpp:980-992).
                            // doLocomotor uses flight only when !isDoingGroundMovement
                            // (AIUpdate.cpp:2173-2176). Hover stays on distAlongPath.
                            let airborne =
                                !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(
                                    obj,
                                );
                            let mut on_path_dist = if angle_position_goal.is_some() {
                                99999.0
                            } else if obj.host_uses_close_enough_dist_3d() {
                                // Leftover unused `get_locomotor_distance_to_goal`
                                // FROM_CENTER_3D to last node (AIUpdate.cpp:2448-2456).
                                let dest = obj.movement.path.last().copied().unwrap_or(target_pos);
                                obj.host_locomotor_distance_to_goal(current_pos, dest)
                            } else if obj.movement.path_cursor.previous().or(obj.movement.path_cursor.current()).is_some() {
                                Object::route_distance(
                                    &obj.movement.path,
                                    obj.movement.path_cursor.previous().or(obj.movement.path_cursor.current()),
                                    current_pos,
                                    airborne,
                                )
                            } else {
                                dist
                            };
                            // C++ passes onPathDistToGoal + getPathExtraDistance()
                            // into locoUpdate, so the clear and the 2× raise both
                            // see it (AIUpdate.cpp:2219, Locomotor.cpp:941 and :985).
                            if angle_position_goal.is_none() {
                                on_path_dist += obj.path_extra_distance.max(0.0);
                            }
                            if obj.locomotor_goal_type == LocoGoalType::PositionExplicit {
                                // C++ AIUpdate.cpp:2150. Explicit goals pass 0, not the path.
                                on_path_dist = departure.map_or(0., |_| dist);
                            }
                            // C++ reads OBJECT_STATUS_BRAKING before setStatus.
                            // Far-clear and the 2× raise update the locomotor flag
                            // only; the pose cheat must keep this earlier value.
                            let was_braking = obj.is_braking;
                            // C++ Locomotor.cpp:941-946 — far-from-goal IS_BRAKING
                            // clear is unconditional (NO_SLOW_DOWN only skips the
                            // appearance approach-brake, not this un-latch).
                            if generals_sim::object::locomotor_motion::evaluate_far_braking_clear(
                                on_path_dist,
                                obj.effective_max_speed(),
                                obj.braking,
                            ) {
                                obj.is_braking = false;
                                obj.braking_factor = 1.0;
                            }
                            on_path_dist = obj.raise_on_path_dist_to_goal(dist, on_path_dist);
                            // C++ Locomotor.cpp:1047-1049 is after the :989 2× latch.
                            // Wings clear wins, including when the unit is close.
                            // was_braking already sampled the pose bit.
                            if matches!(obj.loco_appearance, LocomotorAppearance::Wings) {
                                obj.is_braking = false;
                            }
                            // C++ moveTowardsPositionLegs returns without scrubbing
                            // velocity. Wheels, treads, and other do not check this.
                            let goal_y = raw_goal_y.unwrap_or(target_pos.y);
                            if matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo)
                                && obj.downhill_only_blocks_goal(current_pos.y, goal_y)
                            {
                                let z_goal = angle_position_goal.map(|goal| goal.position.y);
                                let _ = obj;
                                let _ = flight_terrain;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Release both the object and borrowed terrain view before original Body callbacks.
                                let _ = obj;
                                let _ = flight_terrain;
                                self.drive_owned_contact_with_effects(
                                    id,
                                    crate::game_logic::object::StampContact::Start(ground_y),
                                    Object::step_stamp_contact_with_effects,
                                    effects,
                                )?;
                                let mut flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                let Some(mut obj) = self.objects.get_mut(&id) else {
                                    break 'unit;
                                };
                                break 'unit;
                            }
                            // C++ locoUpdate_moveTowardsPosition LOCO_THRUST
                            // → moveTowardsPositionThrust (Locomotor.cpp:1104-1107).
                            // Live `move_towards_thrust` already ports the 3D mover
                            // (hq-sw06m); production march must dispatch it (hq-zx7lx).
                            if matches!(obj.loco_appearance, LocomotorAppearance::Thrust) {
                                let surface_y = flight_terrain
                                    .surface_at(obj.get_position(), obj.ground_height);
                                let _ = obj;
                                let _ = flight_terrain;
                                if !self.move_owned_thrust_with_effects(
                                    id,
                                    target_pos,
                                    on_path_dist,
                                    speed,
                                    pose_frame,
                                    was_braking,
                                    surface_y,
                                    effects,
                                ) {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    terrain: self.terrain.as_ref(),
                                    grid: &self.pathfinding_system.grid,
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                let z_goal = angle_position_goal.map(|goal| goal.position.y);
                                let _ = obj;
                                let _ = flight_terrain;
                                if !self.apply_owned_locomotor_z_with_effects(
                                    id, z_goal, pose_frame, effects,
                                )? {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                // Source AIUpdate stamps targeting here; landing/body
                                // callbacks occur later in actual PhysicsBehavior.
                                obj.stamp_airborne_target_from_locomotor();
                                let locomotor_distance =
                                    obj.host_locomotor_distance_to_goal(current_pos, target_pos);
                                let mut reached_target = angle_position_goal.is_none()
                                    && locomotor_distance < close_enough;
                                if reached_target {
                                    let finishing = !obj.movement.has_next_path_node();
                                    if finishing {
                                        if let Some(last) = obj.movement.path.last().copied() {
                                            reached_target = generals_sim::object::path_progression::evaluate_final_path_arrival(
                                                locomotor_distance,
                                                close_enough,
                                                horiz(current_pos, last),
                                                z_motive,
                                            );
                                        }
                                    }
                                }
                                if reached_target {
                                    if !obj.movement.has_next_path_node()
                                    {
                                        obj.note_waypoint_path_arrival();
                                        if obj.needs_internal_move_arrival_observation() {
                                            obj.finish_locomotor_path_leg(
                                                &mut crate::game_logic::ObjectAudio::queue(
                                                    &mut self.queued_audio_events,
                                                ),
                                            );
                                            if obj.holds_air_position_when_idle() {
                                                let surface_y = flight_terrain.surface_at(
                                                    obj.get_position(),
                                                    obj.ground_height,
                                                );
                                                let _ = obj;
                                                let _ = flight_terrain;
                                                if !self.maintain_owned_locomotor_appearance_with_effects(id,dt,pose_frame,surface_y,effects) { break 'unit; }
                                                flight_terrain =
                                                    super::flight_terrain::FlightTerrainView {
                                                        logical: Some(
                                                            self.world_services.terrain().as_ref(),
                                                        ),
                                                        terrain: self.terrain.as_ref(),
                                                        grid: &self.pathfinding_system.grid,
                                                    };
                                                obj = match self.objects.get_mut(&id) {
                                                    Some(object) => object,
                                                    None => break 'unit,
                                                };
                                            }
                                        } else if obj.holds_air_position_when_idle() {
                                            obj.movement.clear_path();
                                            obj.movement.target_position = None;
                                            obj.maintain_pos_valid = false;
                                            obj.can_path_through_units = false;
                                            obj.ignored_obstacle_id = None;
                                            obj.queue_for_path_frame = 0;
                                            obj.set_precise_z_pos(false);
                                            obj.set_status_moving(false);
                                            if adjusts_destination_now(obj) {
                                                obj.set_locomotor_goal_none();
                                            }
                                            let surface_y = flight_terrain
                                                .surface_at(obj.get_position(), obj.ground_height);
                                            let _ = obj;
                                            let _ = flight_terrain;
                                            if !self
                                                .maintain_owned_locomotor_appearance_with_effects(
                                                    id, dt, pose_frame, surface_y, effects,
                                                )
                                            {
                                                break 'unit;
                                            }
                                            flight_terrain =
                                                super::flight_terrain::FlightTerrainView {
                                                    logical: Some(
                                                        self.world_services.terrain().as_ref(),
                                                    ),
                                                    terrain: self.terrain.as_ref(),
                                                    grid: &self.pathfinding_system.grid,
                                                };
                                            obj = match self.objects.get_mut(&id) {
                                                Some(object) => object,
                                                None => break 'unit,
                                            };
                                        } else {
                                            plant_goal = obj.movement.path.last().copied();
                                            if matches!(obj.ai_state(), AIState::AttackMoving) {
                                                obj.movement.clear_path();
                                                obj.movement.target_position = None;
                                                let crate_leg =
                                                    obj.requested_victim_id.is_some_and(|id| {
                                                        self.host_money_crates.get(id).is_some()
                                                    });
                                                if crate_leg {
                                                    obj.requested_victim_id = None;
                                                }
                                                let resume = if crate_leg {
                                                    obj.requested_destination
                                                } else {
                                                    None
                                                };
                                                if let Some(dest) = resume {
                                                    obj.movement.target_position = Some(dest);
                                                    obj.set_status_moving(true);
                                                } else {
                                                    obj.set_status_moving(false);
                                                    if adjusts_destination_now(obj) {
                                                        obj.set_locomotor_goal_none();
                                                    }
                                                }
                                            } else {
                                                obj.can_path_through_units = false;
                                                obj.set_precise_z_pos(false);
                                                obj.ignored_obstacle_id = None;
                                                obj.queue_for_path_frame = 0;
                                                idle_after_locomotion |= generals_sim::object::move_completion_enters_idle(
                                                    matches!(obj.ai_state(), AIState::Moving | AIState::AttackMoving),
                                                    obj.has_temporary_ai_move(),
                                                    matches!(
                                                        obj.retained_ai_root_state(),
                                                        AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
                                                    ),
                                                );
                                                obj.stop_moving(
                                                    &mut crate::game_logic::ObjectAudio::queue(
                                                        &mut self.queued_audio_events,
                                                    ),
                                                );
                                                if adjusts_destination_now(obj) {
                                                    obj.set_locomotor_goal_none();
                                                }
                                            }
                                        }
                                    } else {
                                        obj.movement.path_cursor.advance(&obj.movement.path);
                                        obj.refresh_follow_path_extra_distance();
                                        let mut next = obj.movement.current_path_position().expect("next path node");
                                        if !keep_goal_y {
                                            next.y = obj.get_position().y;
                                        }
                                        obj.movement.target_position = Some(next);
                                    }
                                }
                                break 'unit;
                            }
                            // C++ Legs keeps its signed component-product speed
                            // from before wander/rotation for the later force
                            // (Locomotor.cpp:1612,1660). Other appearances retain
                            // their existing force sampling below.
                            let legs_forward_speed = (allow_2d_motive
                                && matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo))
                            .then(|| obj.forward_speed_2d());
                            // C++ moveTowardsPositionLegs (Locomotor.cpp:1596-1633):
                            // wander runs only for admitted two-leg motive movement,
                            // after the blocked, airborne and downhill gates. Preserve
                            // phase on skipped frames, including its direction flag.
                            if allow_2d_motive
                                && matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo)
                                && obj.wander_width_factor != 0.0
                            {
                                // The original signed component-product speed is in
                                // distance/frame. This host helper returns distance/sec;
                                // adapt the scalar, without changing its other callers.
                                let actual = obj.forward_speed_2d()
                                    * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
                                desired_angle += obj.tick_wander_angle_offset(actual);
                            }
                            let current_angle = obj.get_orientation();
                            let mut delta = desired_angle - current_angle;
                            while delta > std::f32::consts::PI {
                                delta -= std::f32::consts::TAU;
                            }
                            while delta < -std::f32::consts::PI {
                                delta += std::f32::consts::TAU;
                            }
                            // In the ambient shell, back a tracked hull into a nearby
                            // rear goal instead of turning around twice to adjust its post.
                            // A short lead can be an intermediate route sample. Only
                            // the local drive direction changes, never the route.
                            // Playable orders retain Locomotor.cpp's forward-only treads.
                            let back_into_post = self.game_mode == GameMode::Shell
                                && obj.loco_appearance == LocomotorAppearance::Treads
                                && obj.turn_pivot_offset == 0.0
                                && !obj.ultra_accurate
                                && dist <= 2.0 * obj.geometry_info().major_radius
                                // Start in reverse only from rest. A vehicle driving forward
                                // must not switch gears just because it crosses the threshold.
                                && if obj.movement.velocity.x.hypot(obj.movement.velocity.z) < 0.01 {
                                    delta.abs() > 2.0 * std::f32::consts::FRAC_PI_3
                                } else {
                                    obj.forward_speed_2d() < 0.0
                                        && delta.abs() > std::f32::consts::FRAC_PI_2
                                };
                            if back_into_post {
                                delta -= std::f32::consts::PI.copysign(delta);
                                desired_angle = current_angle + delta;
                            }
                            // C++ moveTowardsPositionTreads rotates the pivot FIRST
                            // (Locomotor.cpp:1164): relAngle is measured from the turn
                            // pivot and the tight-turn dx/dy are sampled from the
                            // POST-rotation center. Legs and climbers keep center-based
                            // pre-rotation facts (Locomotor.cpp:1612-1631, 1753-1767).
                            // Zero TurnPivotOffset (or braking) never moves the center
                            // and measures from the center, so those units keep the
                            // existing facts bit-for-bit.
                            let pivot_moves_center =
                                matches!(obj.loco_appearance, LocomotorAppearance::Treads)
                                    && obj.turn_pivot_offset != 0.0
                                    && !obj.is_braking;
                            let (scaled_delta, scaled_dist) = if pivot_moves_center {
                                let max_turn = obj.effective_turn_rate() * dt;
                                let (rel_angle, post_center) =
                                    obj.plan_treads_rotate_first_facts(flat_target, max_turn);
                                let dx = post_center.x - flat_target.x;
                                let dz = post_center.y - flat_target.z;
                                (rel_angle, (dx * dx + dz * dz).sqrt())
                            } else {
                                (delta, dist)
                            };
                            // C++ moveTowardsPositionTreads/Legs/Climb angleCoeff
                            // (Locomotor.cpp:1170-1180, 1638-1646, 1760-1767).
                            speed = generals_sim::object::locomotor_motion::evaluate_turn_scaled_speed(
                                obj.loco_appearance,
                                speed,
                                scaled_delta,
                                scaled_dist,
                                if back_into_post { -obj.forward_speed_2d() } else { obj.forward_speed_2d() },
                            );
                            let wheeled = matches!(
                                obj.loco_appearance,
                                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
                            );
                            // Climber descent already set obj.moving_backwards
                            // (update_climber_flags). Leftover dir_sign=-1: face
                            // away and drive reverse toward the goal.
                            let mut reverse_aim: Option<Vec3> = None;
                            let mut move_backwards =
                                matches!(obj.loco_appearance, LocomotorAppearance::Climber)
                                    && obj.moving_backwards;
                            if wheeled {
                                // C++ Locomotor.cpp:1292-1323 reverse / 3pt + turn-speed cap.
                                let actual_stopped = obj.movement.velocity.x.abs() < 1e-4
                                    && obj.movement.velocity.z.abs() < 1e-4;
                                let major = if (*obj.geometry_info()).authored {
                                    (*obj.geometry_info()).major_radius
                                } else {
                                    obj.selection_radius.max(1.0)
                                };
                                let reverse = generals_sim::object::locomotor_motion::evaluate_wheeled_reverse(
                                    generals_sim::object::locomotor_motion::WheeledReverseFacts {
                                        current_angle,
                                        desired_angle,
                                        angle_delta: delta,
                                        on_path_dist,
                                        major_radius: major,
                                        can_move_backward: obj.can_move_backward(),
                                        actual_stopped,
                                        moving_backwards: obj.moving_backwards,
                                        doing_three_point_turn: obj.doing_three_point_turn,
                                    },
                                );
                                obj.moving_backwards = reverse.moving_backwards;
                                obj.doing_three_point_turn = reverse.doing_three_point_turn;
                                move_backwards = reverse.move_backwards;
                                desired_angle = reverse.desired_angle;
                                delta = reverse.angle_delta;
                                if reverse.use_reverse_aim {
                                    // Speed cap uses center heading + pi
                                    // (Locomotor.cpp:1277, :1309). The reflected
                                    // point is only the later pivot rotate.
                                    reverse_aim = Some(Vec3::new(
                                        current_pos.x - (flat_target.x - current_pos.x),
                                        current_pos.y,
                                        current_pos.z - (flat_target.z - current_pos.z),
                                    ));
                                }
                                // C++ Locomotor.cpp:1316-1323 SMALL_TURN cap on
                                // desiredSpeed BEFORE approach-brake (:1393-1430).
                                // Once IS_BRAKING latches, goalSpeed is actual-braking
                                // and must not recap to turnSpeed (hq-7soel).
                                let turn_speed = obj.wheeled_turn_speed_floor();
                                speed = generals_sim::object::locomotor_motion::evaluate_wheeled_turn_speed_cap(
                                    speed,
                                    turn_speed,
                                    delta,
                                );
                                // C++ Locomotor.cpp:1340-1389 — 15° half-second
                                // validMovementTerrain probe. Rotate-only + zero
                                // motive when the projected arc is impassable.
                                let frames =
                                    game_engine::common::game_common::LOGICFRAMES_PER_SECOND as f32;
                                let mut actual = obj.forward_speed_2d();
                                if move_backwards {
                                    actual = -actual;
                                }
                                let loco_pos =
                                    Vec3::new(current_pos.x, -current_pos.z, current_pos.y);
                                let surfaces = if obj.locomotor_surfaces != 0 {
                                    obj.locomotor_surfaces
                                } else {
                                    generals_sim::pathfinding::SURFACE_GROUND
                                };
                                let grid = &self.pathfinding_system.grid;
                                if generals_sim::object::locomotor_motion::wheels_look_ahead_blocked(
                                    loco_pos,
                                    current_angle,
                                    delta,
                                    speed / frames,
                                    actual / frames,
                                    turn_speed / frames,
                                    obj.effective_turn_rate() / frames,
                                    |pos| {
                                        let host = Vec3::new(pos.x, pos.z, -pos.y);
                                        valid_movement_terrain_at(
                                            grid,
                                            surfaces,
                                            host,
                                            obj.pathfind_layer,
                                        )
                                    },
                                ) {
                                    // C++ rotateTowardsPosition (full maxTurnRate,
                                    // no wheeled turnFactor) + applyMotiveForce(0).
                                    let max_turn = obj.effective_turn_rate() * dt;
                                    let _ = obj;
                                    let _ = flight_terrain;
                                    if self
                                        .rotate_owned_pivot_with_effects(
                                            id,
                                            flat_target,
                                            max_turn,
                                            pose_frame,
                                            effects,
                                        )
                                        .is_none()
                                    {
                                        break 'unit;
                                    }

                                    flight_terrain = super::flight_terrain::FlightTerrainView {
                                        logical: Some(self.world_services.terrain().as_ref()),
                                        grid: &self.pathfinding_system.grid,
                                        terrain: self.terrain.as_ref(),
                                    };
                                    obj = match self.objects.get_mut(&id) {
                                        Some(object) => object,
                                        None => break 'unit,
                                    };

                                    let z_goal = angle_position_goal.map(|goal| goal.position.y);
                                    let _ = obj;
                                    let _ = flight_terrain;
                                    if !self.apply_owned_locomotor_z_with_effects(
                                        id, z_goal, pose_frame, effects,
                                    )? {
                                        break 'unit;
                                    }
                                    flight_terrain = super::flight_terrain::FlightTerrainView {
                                        logical: Some(self.world_services.terrain().as_ref()),
                                        grid: &self.pathfinding_system.grid,
                                        terrain: self.terrain.as_ref(),
                                    };
                                    obj = match self.objects.get_mut(&id) {
                                        Some(object) => object,
                                        None => break 'unit,
                                    };
                                    // Release both the object and borrowed terrain view before original Body callbacks.
                                    let _ = obj;
                                    let _ = flight_terrain;
                                    self.drive_owned_contact_with_effects(
                                        id,
                                        crate::game_logic::object::StampContact::Start(ground_y),
                                        Object::step_stamp_contact_with_effects,
                                        effects,
                                    )?;
                                    let mut flight_terrain =
                                        super::flight_terrain::FlightTerrainView {
                                            logical: Some(self.world_services.terrain().as_ref()),
                                            grid: &self.pathfinding_system.grid,
                                            terrain: self.terrain.as_ref(),
                                        };
                                    let Some(mut obj) = self.objects.get_mut(&id) else {
                                        break 'unit;
                                    };
                                    break 'unit;
                                }
                            }
                            // C++ moveTowardsPositionOther tests the slide against
                            // desiredSpeed before calcSlowDownDist lowers goalSpeed.
                            if let Some(slide) = departure {
                                // Ease into cross-flight after pad clearance. Cap
                                // the last few meters so short hops stay local.
                                speed = (speed * slide.speed_fraction).min(dist * 1.5);
                            }
                            let slide_goal_speed = speed;
                            // Appearance braking shares the original 2D-motive gate.
                            // NoSlowDown gates new choices inside the phase, not
                            // inherited braking, local clears or wheel timers.
                            if allow_2d_motive {
                                // C++ getForwardSpeed2D stays signed. Wheels and climber
                                // negate it when MOVING_BACKWARDS (Locomotor.cpp:1326, :1771).
                                let mut actual_speed = obj.forward_speed_2d();
                                if move_backwards || back_into_post {
                                    actual_speed = -actual_speed;
                                }
                                speed = obj.apply_cpp_approach_brake(
                                    on_path_dist,
                                    actual_speed,
                                    speed,
                                    self.frame,
                                );
                            }
                            // C++ Locomotor.cpp:2344-2361 ULTRA_ACCURATE slide-into-place.
                            // Appearance 2D (rotate + motive Euler) is skipped when
                            // treatAsAirborne && !AllowAirborneMotiveForce (hq-hq4t8).
                            let march_from = obj.get_position();
                            let mut new_position = march_from;
                            // C++ Locomotor.cpp:1054, before the airborne-motive gate at :1055.
                            obj.physics_turning = crate::game_logic::PhysicsTurningType::TurnNone;
                            if allow_2d_motive {
                                // Leftover Other/Hover (move_ground.rs:511-531):
                                // threshold = per-frame goalSpeed * parse_duration_real.
                                // Sim keeps the C++ ground plane in XY; Main's
                                // horizontal plane is XZ, so swizzle at the boundary.
                                let slide_current =
                                    Vec3::new(current_pos.x, current_pos.z, current_pos.y);
                                let slide_target =
                                    Vec3::new(flat_target.x, flat_target.z, flat_target.y);
                                let sliding = departure.is_some() || generals_sim::object::locomotor_motion::evaluate_ultra_accurate_slide(
                                    obj.loco_appearance,
                                    obj.ultra_accurate,
                                    obj.ultra_accurate_slide_factor(),
                                    slide_goal_speed,
                                    slide_current,
                                    slide_target,
                                );
                                // C++ Other caches its force direction before rotation
                                // (Locomotor.cpp:2346), except the close slide override.
                                // The close slide retains its existing scalar sampling.
                                let other_force_direction = (!sliding
                                    && matches!(obj.loco_appearance, LocomotorAppearance::Other))
                                .then(|| {
                                    let entry = obj.unit_direction_vector_2d();
                                    glam::Vec3::new(entry.x, 0.0, entry.y)
                                });
                                // Normal Other retains signed entry speed (C++ :2337).
                                // The preceding approach phase changes goal speed only.
                                let other_forward_speed =
                                    other_force_direction.map(|_| obj.forward_speed_2d());
                                let new_angle = if sliding {
                                    current_angle
                                } else {
                                    // Wheels pivot around flat_target, or the reflected
                                    // point on a nearby reverse (Locomotor.cpp:1447-1454).
                                    // Legs and climbers keep a far point on the biased
                                    // heading so wander and the climb π flip survive.
                                    let rotate_goal = if wheeled {
                                        reverse_aim.unwrap_or(flat_target)
                                    } else {
                                        glam::Vec3::new(
                                            current_pos.x + desired_angle.cos() * 1000.0,
                                            current_pos.y,
                                            current_pos.z + (-desired_angle.sin()) * 1000.0,
                                        )
                                    };
                                    // When a path solver alternates leads inside the hull,
                                    // limit the speed of the nose to the distance available.
                                    // This damps close corrections without delaying route travel.
                                    let turn_dt = if self.game_mode == GameMode::Shell
                                        && obj.loco_appearance == LocomotorAppearance::Treads
                                        && obj.movement.has_next_path_node()
                                        && obj.turn_pivot_offset == 0.
                                    {
                                        let reach = obj.geometry_info().major_radius.max(1.);
                                        dt * (dist / reach).clamp(0.25, 1.)
                                    } else {
                                        dt
                                    };
                                    let _ = obj;
                                    let _ = flight_terrain;
                                    if self
                                        .rotate_owned_towards_position_with_effects(
                                            id,
                                            rotate_goal,
                                            turn_dt,
                                            pose_frame,
                                            effects,
                                        )
                                        .is_none()
                                    {
                                        break 'unit;
                                    }

                                    flight_terrain = super::flight_terrain::FlightTerrainView {
                                        logical: Some(self.world_services.terrain().as_ref()),
                                        grid: &self.pathfinding_system.grid,
                                        terrain: self.terrain.as_ref(),
                                    };
                                    obj = match self.objects.get_mut(&id) {
                                        Some(object) => object,
                                        None => break 'unit,
                                    };

                                    obj.get_orientation()
                                };

                                let signed_speed = if move_backwards { -speed } else { speed };
                                let heading = if sliding {
                                    glam::Vec3::new(direction.x, 0.0, direction.z)
                                } else {
                                    glam::Vec3::new(new_angle.cos(), 0.0, -new_angle.sin())
                                };
                                // Resolve acceleration and braking along travel, keeping
                                // the hull and its turret frame facing forwards.
                                let heading = if back_into_post { -heading } else { heading };
                                let force_direction = other_force_direction.unwrap_or(heading);
                                let accel = obj.effective_acceleration();
                                // Host speed is dist/sec. C++ speedDelta is dist/frame
                                // and m_vel += m_accel has no extra dt, so one host
                                // frame adds min(A*dt, gap) along the force direction.
                                let forward = legs_forward_speed
                                    .or(other_forward_speed)
                                    .unwrap_or_else(|| obj.movement.velocity.dot(heading));
                                let applied = generals_sim::object::locomotor_motion::evaluate_locomotor_force_step(
                                    generals_sim::object::locomotor_motion::LocomotorForceFacts {
                                        appearance: obj.loco_appearance,
                                        signed_goal_speed: signed_speed,
                                        forward_speed: forward,
                                        acceleration: accel,
                                        braking: obj.braking,
                                        braking_factor: obj.braking_factor,
                                        move_backwards,
                                        dt,
                                    },
                                );
                                if applied != 0.0 {
                                    obj.movement.velocity += force_direction * applied;
                                }
                                obj.invalidate_velocity_magnitude();

                                // Keep the rotated pose. Physics integrates once,
                                // after the cheat and the projectile force-on.
                                new_position = obj.get_position();
                            }
                            let locomotor_distance =
                                obj.host_locomotor_distance_to_goal(current_pos, target_pos);
                            let mut reached_target = angle_position_goal.is_none()
                                && locomotor_distance < close_enough;
                            if reached_target {
                                let finishing = !obj.movement.has_next_path_node();
                                if finishing {
                                    if let Some(last) = obj.movement.path.last().copied() {
                                        reached_target = generals_sim::object::path_progression::evaluate_final_path_arrival(
                                            locomotor_distance,
                                            close_enough,
                                            horiz(current_pos, last),
                                            z_motive,
                                        );
                                    }
                                }
                            }

                            let trigger_position = self.host_trigger_world.lock()
                                .unwrap_or_else(|error| error.into_inner())
                                .object_integer_position(id.0);
                            let reaction = obj.prepare_owned_position_tree_reaction(
                                new_position,
                                pose_frame,
                                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                                trigger_position,
                            );
                            let _ = obj;
                            let _ = flight_terrain;
                            if !self.complete_owned_position_reaction(id, reaction, effects) {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            let z_goal = angle_position_goal.map(|goal| goal.position.y);
                            let _ = obj;
                            let _ = flight_terrain;
                            if !self.apply_owned_locomotor_z_with_effects(
                                id, z_goal, pose_frame, effects,
                            )? {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            if was_braking {
                                // C++ :981 dx/dy/dz are not recomputed. :1096 reads
                                // the post-handleBehaviorZ position and adds that
                                // same entry delta (Locomotor.cpp:1102-1135).
                                let posed = obj.get_position();
                                let entry_target = posed + (target_pos - current_pos);
                                let cheated = obj.braking_cheat_step(posed, entry_target, dt);
                                let _ = obj;
                                let _ = flight_terrain;
                                let cheated = self.sweep_locomotor_step(id, cheated, true, &mut travel_pass);
                                obj = self.objects.get_mut(&id).expect("swept mover");
                                let trigger_position = self.host_trigger_world.lock()
                                    .unwrap_or_else(|error| error.into_inner())
                                    .object_integer_position(id.0);
                                let reaction = obj.prepare_owned_position_tree_reaction(
                                    cheated,
                                    pose_frame,
                                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                                    trigger_position,
                                );
                                let _ = obj;
                                if !self.complete_owned_position_reaction(id, reaction, effects) {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                                if obj.is_kind_of(KindOf::Projectile)
                                    || obj.object_type == crate::game_logic::ObjectType::Projectile
                                {
                                    obj.is_braking = true;
                                }
                            }
                            // Steering needs traction, inertia does not. The contact
                            // pass owns Y and deliberately skips XZ for path followers.
                            let rolling = obj.rolling_chassis();
                            if allow_2d_motive || rolling {
                                // C++ PhysicsUpdate.cpp:649 after setStatus. One step.
                                let posed = obj.get_position();
                                // Existing horizontal marching remains here;
                                // vertical velocity is integrated only by the
                                // actual Physics contact owner below.
                                let mut stepped = posed;
                                if !obj.is_braking || !allow_2d_motive {
                                    obj.horizontal_stepped_frame = Some(pose_frame);
                                    let v = obj.movement.velocity;
                                    let travel = Vec3::new(v.x * dt, 0., v.z * dt);
                                    stepped += travel;
                                    if obj.pathfind_layer == PathfindLayerEnum::Ground as u8 && !obj.allow_invalid_position
                                        && pose_frame >= obj.ignore_collisions_until_frame
                                        && matches!(obj.loco_appearance, LocomotorAppearance::LegsTwo
                                            | LocomotorAppearance::Motorcycle | LocomotorAppearance::WheelsFour
                                            | LocomotorAppearance::Treads)
                                        && let Some((stop, along)) = flight_terrain.grid.ground_contact(obj, posed, stepped, !allow_2d_motive)
                                    {
                                        stepped = stop;
                                        obj.movement.velocity.x = along.x;
                                        obj.movement.velocity.z = along.z;
                                        obj.is_blocked = true;
                                        obj.invalidate_velocity_magnitude();
                                    } else if rolling && obj.pathfind_layer == PathfindLayerEnum::Ground as u8
                                        && (posed.y - ground_y).abs() < 0.05 && v.y <= 0.0
                                        && travel.length_squared() > 0.01
                                    {
                                        let rear = posed - travel;
                                        let height = |p: Vec3| flight_terrain.terrain_height_if_present(p.x, p.z);
                                        if let (Some(back), Some(front)) = (height(rear), height(stepped)) {
                                            let lift = crest_velocity(back, ground_y, front, travel.length(), obj.jump_gravity());
                                            if lift > 0.0 {
                                                obj.movement.velocity.y = lift;
                                                obj.invalidate_velocity_magnitude();
                                            }
                                        }
                                    }
                                }
                                let _ = obj;
                                let _ = flight_terrain;
                                stepped = self.sweep_locomotor_step(id, stepped, false, &mut travel_pass);
                                obj = self.objects.get_mut(&id).expect("swept mover");
                                let trigger_position = self.host_trigger_world.lock()
                                    .unwrap_or_else(|error| error.into_inner())
                                    .object_integer_position(id.0);
                                let reaction = obj.prepare_owned_position_tree_reaction(
                                    stepped,
                                    pose_frame,
                                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                                    trigger_position,
                                );
                                let _ = obj;
                                if !self.complete_owned_position_reaction(id, reaction, effects) {
                                    break 'unit;
                                }
                                flight_terrain = super::flight_terrain::FlightTerrainView {
                                    logical: Some(self.world_services.terrain().as_ref()),
                                    grid: &self.pathfinding_system.grid,
                                    terrain: self.terrain.as_ref(),
                                };
                                obj = match self.objects.get_mut(&id) {
                                    Some(object) => object,
                                    None => break 'unit,
                                };
                            }
                            if matches!(obj.loco_appearance, LocomotorAppearance::Hover) {
                                // C++ moveTowardsPositionHover checks water after the
                                // 2D step (Locomotor.cpp:1869), not the pre-move cell.
                                let p = obj.get_position();
                                let terrain = self
                                    .world_services
                                    .terrain()
                                    .read()
                                    .unwrap_or_else(|e| e.into_inner());
                                let height_map = terrain.height_map();
                                let under = match terrain.regions().water_column_at(p.x, p.z, height_map) {
                                    Some(column) => column.submerged_height().is_some(),
                                    None => !height_map.has_height_map()
                                        && self.terrain
                                            .as_ref()
                                            .is_some_and(|t| t.is_underwater_at_world(p)),
                                };
                                obj.apply_hover_over_water(under);
                            }
                            if reached_target {
                                // Only stop when there is no further path waypoint.
                                // Mid-path "reached" is handled by index advance above.
                                if !obj.movement.has_next_path_node()
                                {
                                    obj.note_waypoint_path_arrival();
                                    if obj.needs_internal_move_arrival_observation() {
                                        plant_goal = obj.movement.path.last().copied();
                                        obj.finish_locomotor_path_leg(
                                            &mut crate::game_logic::ObjectAudio::queue(
                                                &mut self.queued_audio_events,
                                            ),
                                        );
                                        if obj.holds_air_position_when_idle() {
                                            let surface_y = flight_terrain
                                                .surface_at(obj.get_position(), obj.ground_height);
                                            let _ = obj;
                                            let _ = flight_terrain;
                                            if !self
                                                .maintain_owned_locomotor_appearance_with_effects(
                                                    id, dt, pose_frame, surface_y, effects,
                                                )
                                            {
                                                break 'unit;
                                            }
                                            flight_terrain =
                                                super::flight_terrain::FlightTerrainView {
                                                    logical: Some(
                                                        self.world_services.terrain().as_ref(),
                                                    ),
                                                    terrain: self.terrain.as_ref(),
                                                    grid: &self.pathfinding_system.grid,
                                                };
                                            obj = match self.objects.get_mut(&id) {
                                                Some(object) => object,
                                                None => break 'unit,
                                            };
                                        }
                                    } else if obj.holds_air_position_when_idle() {
                                        obj.end_temporary_move_overlay(
                                            &mut crate::game_logic::ObjectAudio::queue(
                                                &mut self.queued_audio_events,
                                            ),
                                        );
                                        // C++ AIUpdate.cpp:1018-1045 — movementComplete
                                        // consumption clears path, queue-for-path,
                                        // MOVING, and the ignored obstacle for any
                                        // appearance.
                                        obj.maintain_pos_valid = false;
                                        obj.movement.clear_path();
                                        obj.movement.target_position = None;
                                        obj.waiting_for_path = false;
                                        obj.pending_quick_path_goal = false;
                                        obj.queue_for_path_frame = 0;
                                        obj.set_status_moving(false);
                                        obj.can_path_through_units = false;
                                        obj.ignored_obstacle_id = None;
                                        obj.set_precise_z_pos(false);
                                        obj.set_locomotor_goal_none();
                                        let surface_y = flight_terrain
                                            .surface_at(obj.get_position(), obj.ground_height);
                                        let _ = obj;
                                        let _ = flight_terrain;
                                        if !self.maintain_owned_locomotor_appearance_with_effects(
                                            id, dt, pose_frame, surface_y, effects,
                                        ) {
                                            break 'unit;
                                        }
                                        flight_terrain = super::flight_terrain::FlightTerrainView {
                                            logical: Some(self.world_services.terrain().as_ref()),
                                            terrain: self.terrain.as_ref(),
                                            grid: &self.pathfinding_system.grid,
                                        };
                                        obj = match self.objects.get_mut(&id) {
                                            Some(object) => object,
                                            None => break 'unit,
                                        };
                                    } else if obj.has_temporary_ai_move()
                                        && !matches!(obj.ai_state(), AIState::Moving)
                                    {
                                        plant_goal = Some(obj.get_position());
                                        obj.end_temporary_move_overlay(
                                            &mut crate::game_logic::ObjectAudio::queue(
                                                &mut self.queued_audio_events,
                                            ),
                                        );
                                        obj.ignored_obstacle_id = None;
                                        obj.set_locomotor_goal_none();
                                    } else {
                                        plant_goal = obj.movement.path.last().copied();
                                        if matches!(obj.ai_state(), AIState::AttackMoving) {
                                            obj.movement.clear_path();
                                            obj.movement.target_position = None;
                                            let crate_leg =
                                                obj.requested_victim_id.is_some_and(|id| {
                                                    self.host_money_crates.get(id).is_some()
                                                });
                                            if crate_leg {
                                                obj.requested_victim_id = None;
                                            }
                                            let resume = if crate_leg {
                                                obj.requested_destination
                                            } else {
                                                None
                                            };
                                            if let Some(dest) = resume {
                                                obj.movement.target_position = Some(dest);
                                                obj.set_status_moving(true);
                                            } else {
                                                obj.set_status_moving(false);
                                                if adjusts_destination_now(obj) {
                                                    obj.set_locomotor_goal_none();
                                                }
                                            }
                                        } else {
                                            obj.can_path_through_units = false;
                                            obj.set_precise_z_pos(false);
                                            obj.ignored_obstacle_id = None;
                                            obj.queue_for_path_frame = 0;
                                            idle_after_locomotion |= generals_sim::object::move_completion_enters_idle(
                                                matches!(obj.ai_state(), AIState::Moving | AIState::AttackMoving),
                                                obj.has_temporary_ai_move(),
                                                matches!(
                                                    obj.retained_ai_root_state(),
                                                    AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
                                                ),
                                            );
                                            obj.stop_moving(
                                                &mut crate::game_logic::ObjectAudio::queue(
                                                    &mut self.queued_audio_events,
                                                ),
                                            );
                                            if adjusts_destination_now(obj) {
                                                obj.set_locomotor_goal_none();
                                            }
                                        }
                                    }
                                } else if !advanced_index_this_frame {
                                    // Same projection advance as the
                                    // top-of-loop; reaching the lead's vicinity
                                    // counts as at least the current node.
                                    let reached_pos = obj.get_position();
                                    let before = obj.movement.path_cursor;
                                    obj.movement.path_cursor = generals_sim::object::path_progression::advance_path_cursor_after_lead_reach(
                                        &obj.movement.path,
                                        before,
                                        reached_pos,
                                    );
                                    obj.refresh_follow_path_extra_distance();
                                    let mut next = obj.movement.current_path_position().expect("next path node");
                                    if !keep_goal_y {
                                        next.y = obj.get_position().y;
                                    }
                                    obj.movement.target_position = Some(next);
                                }
                            }
                        } else {
                            // Position goals still drive altitude when XZ is coincident.
                            // C++ moveTowardsPosition invalidates maintainPos and
                            // applies handleBehaviorZ(goal) once after appearance.
                            let position_goal = angle_position_goal.is_some()
                                || matches!(
                                    obj.locomotor_goal_type,
                                    LocoGoalType::PositionOnPath | LocoGoalType::PositionExplicit
                                );
                            if position_goal {
                                obj.maintain_pos_valid = false;
                            }
                            let surface_y =
                                flight_terrain.surface_at(obj.get_position(), obj.ground_height);
                            let _ = obj;
                            let _ = flight_terrain;
                            if !self.maintain_owned_locomotor_appearance_with_effects(
                                id, dt, pose_frame, surface_y, effects,
                            ) {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                terrain: self.terrain.as_ref(),
                                grid: &self.pathfinding_system.grid,
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            let sy = if matches!(obj.loco_appearance, LocomotorAppearance::Wings) {
                                if matches!(
                                    obj.loco_behavior_z,
                                    LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                                ) {
                                    flight_terrain.highest_surface(obj)
                                } else {
                                    surface_y
                                }
                            } else {
                                surface_y
                            };
                            let goal_y = if position_goal {
                                Some(target_pos.y)
                            } else {
                                obj.maintain_pos.map(|p| p.y)
                            };
                            let z_goal = goal_y;
                            let _ = obj;
                            let _ = flight_terrain;
                            if !self.apply_owned_locomotor_z_with_effects(
                                id, z_goal, pose_frame, effects,
                            )? {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                            // C++ friend_endingMove only runs from the move state.
                            // Idle maintain (goal still coincident) must not clear
                            // the queue or the ignored obstacle.
                            if generals_sim::object::friend_ending_move_ordered(
                                generals_sim::object::MovementCompletionFacts {
                                    angle_position_goal: angle_position_goal.is_some(),
                                    explicit_position_goal: obj.locomotor_goal_type
                                        == LocoGoalType::PositionExplicit,
                                    move_state: matches!(obj.ai_state(), AIState::Moving),
                                    attack_move_state: matches!(obj.ai_state(), AIState::AttackMoving),
                                    temporary_move: obj.has_temporary_ai_move(),
                                    has_next_path_node: obj.movement.has_next_path_node(),
                                },
                            )
                            {
                                obj.note_waypoint_path_arrival();
                                if obj.holds_air_position_when_idle() {
                                    obj.end_temporary_move_overlay(
                                        &mut crate::game_logic::ObjectAudio::queue(
                                            &mut self.queued_audio_events,
                                        ),
                                    );
                                    // C++ AIUpdateInterface::update consumes
                                    // m_movementComplete appearance-agnostically:
                                    // setQueueForPathTime(0), destroyPath()
                                    // (m_path NULL + m_waitingForPath FALSE +
                                    // setLocomotorGoalNone), MOVING clear, and
                                    // ignoreObstacle(NULL) (AIUpdate.cpp:1018-1045).
                                    obj.movement.clear_path();
                                    obj.movement.target_position = None;
                                    obj.waiting_for_path = false;
                                    obj.pending_quick_path_goal = false;
                                    obj.queue_for_path_frame = 0;
                                    obj.set_status_moving(false);
                                    obj.can_path_through_units = false;
                                    obj.ignored_obstacle_id = None;
                                    obj.set_precise_z_pos(false);
                                    obj.set_locomotor_goal_none();
                                } else if obj.has_temporary_ai_move()
                                    && !matches!(obj.ai_state(), AIState::Moving)
                                {
                                    plant_goal = Some(obj.get_position());
                                    obj.end_temporary_move_overlay(
                                        &mut crate::game_logic::ObjectAudio::queue(
                                            &mut self.queued_audio_events,
                                        ),
                                    );
                                    obj.ignored_obstacle_id = None;
                                    obj.set_locomotor_goal_none();
                                } else {
                                    plant_goal = obj.movement.path.last().copied();
                                    if matches!(obj.ai_state(), AIState::AttackMoving) {
                                        obj.movement.clear_path();
                                        obj.movement.target_position = None;
                                        let crate_leg = obj.requested_victim_id.is_some_and(|id| {
                                            self.host_money_crates.get(id).is_some()
                                        });
                                        if crate_leg {
                                            obj.requested_victim_id = None;
                                        }
                                        let resume = if crate_leg {
                                            obj.requested_destination
                                        } else {
                                            None
                                        };
                                        if let Some(dest) = resume {
                                            obj.movement.target_position = Some(dest);
                                            obj.set_status_moving(true);
                                        } else {
                                            obj.set_status_moving(false);
                                            if adjusts_destination_now(obj) {
                                                obj.set_locomotor_goal_none();
                                            }
                                        }
                                    } else {
                                        obj.can_path_through_units = false;
                                        obj.set_precise_z_pos(false);
                                        obj.ignored_obstacle_id = None;
                                        obj.queue_for_path_frame = 0;
                                        idle_after_locomotion |= generals_sim::object::move_completion_enters_idle(
                                            matches!(obj.ai_state(), AIState::Moving | AIState::AttackMoving),
                                            obj.has_temporary_ai_move(),
                                            matches!(
                                                obj.retained_ai_root_state(),
                                                AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
                                            ),
                                        );
                                        obj.stop_moving(
                                            &mut crate::game_logic::ObjectAudio::queue(
                                                &mut self.queued_audio_events,
                                            ),
                                        );
                                        if adjusts_destination_now(obj) {
                                            obj.set_locomotor_goal_none();
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        let current = obj.get_position();
                        let on_ground = !obj.is_above_terrain() && obj.pathfind_layer == PathfindLayerEnum::Ground as u8;
                        let ground_height = obj.ground_height;
                        let settled = obj.final_position.advance(current, on_ground, |position| {
                            flight_terrain.raw_ground(position, ground_height)
                        });
                        if let Some(position) = settled {
                            let _ = obj;
                            let _ = flight_terrain;
                            let position = self.sweep_locomotor_step(id, position, true, &mut travel_pass);
                            obj = self.objects.get_mut(&id).expect("swept mover");
                            let trigger_position = self.host_trigger_world.lock()
                                .unwrap_or_else(|error| error.into_inner())
                                .object_integer_position(id.0);
                            let reaction = obj.prepare_owned_position_tree_reaction(
                                position,
                                pose_frame,
                                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                                trigger_position,
                            );
                            let _ = obj;
                            if !self.complete_owned_position_reaction(id, reaction, effects) {
                                break 'unit;
                            }
                            flight_terrain = super::flight_terrain::FlightTerrainView {
                                logical: Some(self.world_services.terrain().as_ref()),
                                grid: &self.pathfinding_system.grid,
                                terrain: self.terrain.as_ref(),
                            };
                            obj = match self.objects.get_mut(&id) {
                                Some(object) => object,
                                None => break 'unit,
                            };
                        }
                        // C++ maintainCurrentPosition: appearance, then one Z update.
                        let surface_y =
                            flight_terrain.surface_at(obj.get_position(), obj.ground_height);
                        let _ = obj;
                        let _ = flight_terrain;
                        if !self.maintain_owned_locomotor_appearance_with_effects(
                            id, dt, pose_frame, surface_y, effects,
                        ) {
                            break 'unit;
                        }
                        flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            terrain: self.terrain.as_ref(),
                            grid: &self.pathfinding_system.grid,
                        };
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                        let sy = if matches!(obj.loco_appearance, LocomotorAppearance::Wings) {
                            if matches!(
                                obj.loco_behavior_z,
                                LocomotorBehaviorZ::SmoothRelativeToHighestLayer
                            ) {
                                flight_terrain.highest_surface(obj)
                            } else {
                                surface_y
                            }
                        } else {
                            surface_y
                        };
                        let z_goal = obj.maintain_pos.map(|p| p.y);
                        let _ = obj;
                        let _ = flight_terrain;
                        if !self
                            .apply_owned_locomotor_z_with_effects(id, z_goal, pose_frame, effects)?
                        {
                            break 'unit;
                        }
                        flight_terrain = super::flight_terrain::FlightTerrainView {
                            logical: Some(self.world_services.terrain().as_ref()),
                            grid: &self.pathfinding_system.grid,
                            terrain: self.terrain.as_ref(),
                        };
                        obj = match self.objects.get_mut(&id) {
                            Some(object) => object,
                            None => break 'unit,
                        };
                    }
                    // C++ AIUpdate.cpp:2270. Clamp from this frame's locomotor
                    // `blocked` local, not the collision flag cleared at :2125.
                    if !blocked_out && obj.num_frames_blocked > 1 {
                        obj.num_frames_blocked = 1;
                    }
                    // C++ AIUpdate.cpp:2281. The cap is only for this frame's collision.
                    obj.cur_max_blocked_speed = 999_999.0;
                    restamp_after_move = true;
                }
            }
            self.admit_host_radar_disabled_edges(id);
            if restamp_after_move {
                // C++ PhysicsUpdate.cpp:739-743 samples getLayerHeight on the
                // post-integrate position and adds the carrier deck.
                let sample = self.objects.get(&id).map(|obj| {
                    (
                        obj.get_position(),
                        obj.ground_height,
                        obj.has_object_status_bit("DECK_HEIGHT_OFFSET"),
                        obj.producer_id,
                    )
                });
                if let Some((pos, fallback, deck, producer)) = sample {
                    let mut gy = self.terrain_height_at(pos).unwrap_or(fallback);
                    if deck {
                        if let Some(pid) = producer {
                            if let Some(extra) = self.objects.get(&pid).and_then(|carrier| {
                                carrier
                                    .thing()
                                    .template
                                    .parking_place
                                    .as_ref()
                                    .map(|pp| pp.landing_deck_height_offset)
                            }) {
                                gy += extra;
                            }
                        }
                    }
                    self.drive_owned_contact_with_effects(
                        id,
                        crate::game_logic::object::StampContact::Start(gy),
                        Object::step_stamp_contact_with_effects,
                        effects,
                    )?;
                }
            }
            self.admit_host_radar_disabled_edges(id);
            if let Some(goal) = plant_goal {
                if self.objects.get(&id).is_none_or(|unit| !unit.has_active_selected_follow_path()) {
                    self.apply_arrival_goal_snap(id, Some(goal));
                }
            }
            self.finish_transport_return_phase_with_effects(id, effects)?;
            if idle_after_locomotion && self.objects.contains_key(&id) {
                let nested = self
                    .objects
                    .get(&id)
                    .is_some_and(|object| object.unit_ai_runtime.parent_state().is_some());
                if nested {
                    self.enter_ai_idle_child_owned(id);
                } else {
                    self.enter_base_ai_idle_owned(id, effects)?;
                }
            }
        }

        self.drain_pending_transport_exits_with_effects(effects)?;
        Ok(())
    }

    /// Closest-segment projection on the host XZ polyline — the same loop as
    /// `PathfindingSystem::compute_point_on_path_for`
    /// (pathfinding/system_routes.rs; C++ AIPathfind.cpp:769-851). Returns the
    /// closest segment's start-node index and clamped projection parameter so
    /// the waypoint advance and the lead-point computation agree.
    fn closest_segment_projection(pos: Vec3, path: &crate::game_logic::pathfinding::PathRoute, start: Option<usize>) -> (Option<usize>, f32) {
        generals_sim::object::path_progression::closest_segment_projection(pos, path, start)
    }

    /// C++ tracks the path by closest segment with forward projection
    /// (AIPathfind.cpp:769-860): intermediate nodes have no arrival radius —
    /// only the final goal uses closeEnoughDist (AIStates.cpp:1885-1904).
    fn advance_path_index_by_projection(path: &crate::game_logic::pathfinding::PathRoute, cursor: crate::game_logic::pathfinding::PathCursor, pos: Vec3) -> crate::game_logic::pathfinding::PathCursor {
        generals_sim::object::path_progression::advance_path_cursor_by_projection(path, cursor, pos)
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
            let terrain = terrain.read().unwrap_or_else(|error| error.into_inner());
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
            let target_layer =
                generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32);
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
            ai.flight_status
                == generals_sim::chinook::ChinookFlightStatus::Landed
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
            let ground_loan = ground_owner
                .read()
                .unwrap_or_else(|error| error.into_inner());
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
        let final_pos = if beyond_one_cell {
            ({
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

    /// C++ `applyMotiveForce(0)` at locoUpdate_moveTowardsPosition entry.
    /// Host collide/friction need the motive window even when GW owns pose.
    pub(in super::super) fn arm_march_motive_flags(&mut self, object_ids: &[ObjectId]) {
        for &id in object_ids {
            let Some(mut obj) = self.objects.get_mut(&id) else {
                continue;
            };
            if obj.is_disabled() || obj.host_skip_dead_locomotor() || obj.is_shock_stunned() {
                continue;
            }
            if obj.waiting_for_path {
                continue;
            }
            let has_move_goal =
                obj.movement.target_position.is_some() || !obj.movement.path.is_empty();
            if has_move_goal {
                obj.apply_motive_force(glam::Vec3::ZERO, self.frame);
            }
        }
    }

    /// C++ `AIUpdate.cpp:2276-2279` after movement for the frame.
    pub(in super::super) fn stamp_airborne_targets_from_locomotor(
        &mut self,
        object_ids: &[ObjectId],
    ) {
        self.stamp_airborne_targets_from_locomotor_with_effects(object_ids, &mut Default::default())
            .expect("receiving airborne stamp callback failed")
    }

    pub(in super::super) fn stamp_airborne_targets_from_locomotor_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for &id in object_ids {
            let Some((pos, fallback)) = self.objects.get(&id).and_then(|obj| {
                (!(obj.is_disabled() && !obj.status.disabled_freefall))
                    .then_some((obj.get_position(), obj.ground_height))
            }) else {
                continue;
            };
            let ground_y = self.terrain_height_at(pos).unwrap_or(fallback);
            self.drive_owned_contact_with_effects(
                id,
                crate::game_logic::object::StampContact::Start(ground_y),
                Object::step_stamp_contact_with_effects,
                effects,
            )?;
            self.admit_host_radar_disabled_edges(id);
        }
        Ok(())
    }

    /// C++ AIExitState::update polls isExitBusy / getAiFreeToExit every frame
    /// with no hull-stop requirement. move-to-and-evacuate still waits for
    /// the first unload at its destination.
    pub(in super::super) fn drain_pending_transport_exits(&mut self) -> generals_sim::GameLogicResult<()> {
        self.drain_pending_transport_exits_with_effects(&mut Default::default())
    }

    pub(in super::super) fn drain_pending_transport_exits_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut evac_now: Vec<(ObjectId, bool, bool)> = Vec::new();
        for (id, obj) in self.objects.registered() {
            let transport = obj.transport_movement();
            if !transport.pending_evacuate {
                continue;
            }
            if matches!(
                transport.state,
                Some(
                    generals_sim::object::ai::TransportReturnState::TemporaryMove { .. }
                )
            ) {
                continue;
            }
            // C++ ChinookAIUpdate::isIdle rejects a saved pending command.
            // A takeoff transition may be idle for one callback before replay;
            // generic exit polling must not auto-land it at the old origin.
            if obj
                .chinook_ai
                .as_ref()
                .is_some_and(|ai| ai.pending_command.is_some())
            {
                continue;
            }
            let stopped = obj.movement.path.is_empty() && !obj.status.moving;
            let stream = transport.pending_stream
                && !(obj.transport_delay_exit_in_air() && obj.is_above_terrain_for_exit());
            if stopped || stream {
                evac_now.push((*id, transport.pending_exit, transport.activate_team_on_evacuate));
            }
        }
        for (id, and_exit, activate_team) in evac_now {
            let evacuated = self.evacuate_container_now_with_effects(id, and_exit, effects);
            if activate_team {
                // AIMoveAndEvacuateState::update activates the team after its
                // aiEvacuate call issues the rider-exit orders; the exits
                // themselves still complete asynchronously.
                self.activate_leftover_team_for_host_object_with_effects(id, effects);
                if let Some(object) = self.objects.get_mut(&id) {
                    object.unit_ai_runtime.update_transport_movement(|movement| {
                        movement.activate_team_on_evacuate = false;
                    });
                }
            }
            evacuated?;
        }
        Ok(())
    }
    /// Update AI behavior for all objects
    /// Enhanced with AI decision system for intelligent behavior

    /// Drain this world's accepted shots into its CombatSystem (fire-spawn authority apply).
    pub(crate) fn drain_pending_projectiles_into_combat(&mut self) {
        self.drain_pending_projectiles_into_combat_with_effects(&mut Default::default())
            .expect("receiving projectile admission failed")
    }

    pub(crate) fn drain_pending_projectiles_into_combat_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.materialize_owned_queued_projectiles_with_effects(effects)?;
        self.update_projectile_weapon_bonus_upgrades(None);
        self.apply_owned_projectileless_delayed_damage_with_effects(effects)?;
        self.execute_pending_weapon_fire_ocls_with_effects(effects)?;
        Ok(())
    }

    /// Complete projectile contacts without advancing their flight positions.
    pub(crate) fn resolve_projectiles_hits_only(&mut self) -> Vec<ObjectId> {
        self.resolve_projectiles_hits_only_with_effects(&mut Default::default())
            .expect("receiving projectile impact failed")
    }

    pub(crate) fn resolve_projectiles_hits_only_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.combat_system.refresh_homing_aims(self.objects.read());
        // Use the same installed receiving-owner completion as the ordinary
        // projectile step; zero dt preserves this hit-only admission boundary.
        let hits = self.update_owned_projectile_impacts_with_effects(0.0, effects)?;
        self.flush_projectile_impact_fx_with_effects(effects)?;
        Ok(hits)
    }
}

pub(super) fn adjusts_destination_now(obj: &crate::game_logic::Object) -> bool {
    if obj.is_parachuting() {
        return false;
    }
    let landed_chinook = obj.chinook_ai.as_ref().is_some_and(|ai| {
        ai.flight_status == generals_sim::chinook::ChinookFlightStatus::Landed
    });
    !landed_chinook
        && !(obj.chinook_ai.is_some() && obj.allow_invalid_position)
        && obj.adjust_destinations()
}

/// C++ `Pathfinder::validMovementTerrain` (AIPathfind.cpp:4763-4783).
/// Obstacle/Impassable are terrain-present (true). Else locomotor surfaces
/// must intersect the cell's surface mask. Out-of-grid is false (NULL cell).
pub(super) fn valid_movement_terrain_at(
    grid: &crate::game_logic::PathfindingGrid,
    surfaces: u32,
    world_pos: Vec3,
    layer: u8,
) -> bool {
    use crate::game_logic::locomotor_bootstrap::valid_locomotor_surfaces_for_cell_type;
    use generals_sim::pathfinding::PathfindCellType;
    let cell = grid.world_to_grid(world_pos);
    if !grid.is_valid_pos(cell) {
        return false;
    }
    // PathfindLayer::getCell returns NULL for CELL_IMPASSABLE
    // (AIPathfind.cpp:3636-3637); Pathfinder::getCell then uses the ground map.
    // BridgeImpassable stays on the layer and is not the early-true case.
    let ty = grid.locomotor_cell_type(world_pos, layer);
    if matches!(
        ty,
        PathfindCellType::Obstacle | PathfindCellType::Impassable
    ) {
        return true;
    }
    (surfaces & valid_locomotor_surfaces_for_cell_type(ty)) != 0
}

/// C++ `Locomotor::fixInvalidPosition` (Locomotor.cpp:1500-1562).
/// Dozer exempt, 3×3 vote, skip if already leaving (dot > 0.25), extra push
/// when velocity-dot < 0.
fn try_fix_invalid_position_3x3(
    obj: &mut crate::game_logic::Object,
    grid: &crate::game_logic::PathfindingGrid,
    surfaces: u32,
    frame: u32,
) -> bool {
    let layer = obj.pathfind_layer;
    obj.fix_invalid_position_with(frame, |check| {
        valid_movement_terrain_at(grid, surfaces, check, layer)
    })
}

/// Inherit the approach tangent only when a ballistic step clears the next
/// contact. Reject vertical steps (walls) and sub-suspension chatter.
fn crest_velocity(back: f32, here: f32, front: f32, stride: f32, gravity: f32) -> f32 {
    let rise = here - back;
    if rise <= -gravity || rise > stride || front > here || gravity >= 0.0 {
        return 0.0;
    }
    let lift = rise.min(stride * 0.28);
    // Ignore hops whose predicted apex is below half a world unit.
    if lift * lift > -gravity { lift } else { 0.0 }
}

#[test]
fn crest_velocity_requires_speed_and_a_real_ramp() {
    let gravity = -256. / 900.;
    assert_eq!(crest_velocity(5., 5., 0., 4., gravity), 0.);
    assert_eq!(crest_velocity(4.9, 5., 5., 0.4, gravity), 0.);
    assert_eq!(crest_velocity(0., 5., 5., 4., gravity), 0.);
    assert_eq!(crest_velocity(4., 5., 5., 4., gravity), 1.);
}

#[derive(Clone, Copy)]
struct HoverDeparture {
    goal: Vec3,
    speed_fraction: f32,
}

/// Borrow the pending route without consuming it. A smooth ramp from 15%
/// to 85% of the climb keeps the skids clear and leaves speed for ascent.
fn hover_departure(
    obj: &crate::game_logic::Object,
    pos: Vec3,
    ceiling: f32,
    frame: u32,
) -> Option<HoverDeparture> {
    use generals_sim::chinook::{ChinookAiState, ChinookFlightStatus, ChinookPendingCommand};
    if obj.loco_appearance != LocomotorAppearance::Hover
        || obj.locomotor_goal_type != LocoGoalType::PositionExplicit
    {
        return None;
    }
    let ai = obj.chinook_ai.as_ref()?;
    if ai.flight_status != ChinookFlightStatus::TakingOff || ai.preferred_height <= 0. {
        return None;
    }
    let ([x, z, _], cruise_fraction) = match ai.pending_command {
        Some(ChinookPendingCommand::MoveTo(dest)
            | ChinookPendingCommand::MoveAndEvacuate { dest, .. }) => (dest, 0.45),
        None if ai.state == ChinookAiState::TakeoffAndExit => (ai.original_pos, 0.45),
        // A transport can lift automatically before its return order
        // arrives. Ease back toward its origin while clearing the drop
        // zone, without issuing a return order or moving an idle hover.
        None if ai.contained_count == 0
            && ai.pad_search_applied
            && obj.frame_exit_not_busy != 0
            && frame.saturating_sub(obj.frame_exit_not_busy) < 3 * generals_sim::time::LOGIC_HZ =>
        {
            (ai.original_pos, 0.16)
        }
        _ => return None,
    };
    let goal = Vec3::new(x, pos.y, z);
    let pad = (ceiling - ai.preferred_height).max(obj.ground_height);
    let progress = (pos.y - pad) / ai.preferred_height;
    if progress <= 0.15 || goal.distance_squared(pos) <= generals_sim::chinook::ARRIVAL_DISTANCE_SQUARED {
        return None;
    }
    let t = ((progress - 0.15) / 0.7).min(1.);
    Some(HoverDeparture {
        goal,
        speed_fraction: cruise_fraction * t * t * (3. - 2. * t),
    })
}
