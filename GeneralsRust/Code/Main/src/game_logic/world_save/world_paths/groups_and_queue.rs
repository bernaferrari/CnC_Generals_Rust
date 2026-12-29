//! Shared group/formation paths, pending move retries, pathfind queue draining, and waited-path callbacks.
use super::*;
use crate::game_logic::pathfinding::{PathQuery, Traversal};
use generals_game_domain::math::PortableMath as _;

/// A vehicle can still own a move order while pinned in the same lane for
/// over a second. Count it for retry costs until it starts rolling again.
fn blocks_retry_lane(unit: &Object) -> bool {
    use glam::Vec3Swizzles;
    if !unit.is_alive()
        || !unit.is_kind_of(KindOf::Vehicle)
        || unit.is_kind_of(KindOf::Aircraft)
        || unit.transit.contained_by.is_some()
    {
        return false;
    }
    match unit.ai_state() {
        AIState::Idle | AIState::Attacking => true,
        // A pending search must not pay a penalty for its own footprint.
        AIState::Moving => {
            !unit.motion.navigation.waiting_for_path
                && unit.motion.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                && unit.motion.blocking.standstill.1 >= Object::IMPATIENT
                && unit.physical_velocity().xz().length_squared() <= 4.
        }
        _ => false,
    }
}

impl GameLogic {
    /// C++ `AIGroup::friend_computeGroundPath` + per-member slot:
    /// one A* from the nearest member to `destination`, then each unit
    /// follows that spine with last waypoint = its formation/column goal.
    /// C++ `friend_moveInfantryToPos` / `friend_moveVehicleToPos` per-node
    /// column residual (AIGroup.cpp:897-1008): members march the spine in
    /// laterally offset lanes (lane from the packed column index, corner
    /// normals, alternating ±half-cell rank stagger, `farEnoughSqr` node
    /// thinning) instead of one single-file line.
    /// C++ `TAiData` group-column thresholds (`AI.cpp:165-167`, `:906-908`)
    /// owned by this world.
    pub(crate) fn group_column_config(&self) -> generals_sim::pathfinding::group::GroupColumnConfig {
        let data = self.definitions.map_definitions.ai_definitions.data();
        generals_sim::pathfinding::group::GroupColumnConfig {
            min_infantry_for_group: data.min_infantry_for_group,
            min_vehicles_for_group: data.min_vehicles_for_group,
            min_distance_for_group: if data.min_distance_for_group > 0.0 {
                data.min_distance_for_group
            } else {
                generals_sim::pathfinding::group::DEFAULT_MIN_GROUP_PATH_DISTANCE
            },
        }
    }

    pub fn assign_shared_group_paths(
        &mut self,
        goals: &[(ObjectId, Vec3)],
        destination: Vec3,
    ) -> bool {
        self.assign_shared_group_paths_with_source(goals, destination, true, false)
            .is_ok()
    }

    pub(crate) fn assign_shared_group_paths_for_script(
        &mut self,
        goals: &[(ObjectId, Vec3)],
        destination: Vec3,
    ) -> bool {
        self.assign_shared_group_paths_with_source(goals, destination, false, false)
            .is_ok()
    }

    pub(crate) fn assign_shared_formation_paths_for_script(
        &mut self,
        goals: &[(ObjectId, Vec3)],
        destination: Vec3,
    ) -> Result<(), Vec3> {
        self.assign_shared_group_paths_with_source(goals, destination, false, true)
    }

    fn assign_shared_group_paths_with_source(
        &mut self,
        goals: &[(ObjectId, Vec3)],
        destination: Vec3,
        from_player: bool,
        formation: bool,
    ) -> Result<(), Vec3> {
        if goals.is_empty() {
            return Err(destination);
        }
        for &(id, _) in goals {
            self.remove_registered_path_goal(id);
        }
        let mut cx = 0.0f32;
        let mut cz = 0.0f32;
        let mut count = 0.0f32;
        for &(id, _) in goals {
            if let Some(o) = self.objects.lookup(&id) {
                if o.status.disabled.held || !(o.is_mobile() || o.can_attack()) {
                    continue;
                }
                let p = o.get_position();
                cx += p.x;
                cz += p.z;
                count += 1.0;
            }
        }
        if count <= 0.0 {
            return Err(destination);
        }
        cx /= count;
        cz /= count;
        let leader = goals
            .iter()
            .filter_map(|(id, _)| {
                self.objects.lookup(id).and_then(|o| {
                    let aircraft = o.is_kind_of(crate::game_logic::KindOf::Aircraft)
                        || o.identity.object_type == crate::game_logic::ObjectType::Aircraft;
                    let infantry = o.is_kind_of(crate::game_logic::KindOf::Infantry);
                    let vehicle = o.is_kind_of(crate::game_logic::KindOf::Vehicle);
                    if o.status.disabled.held || !(o.is_mobile() || o.can_attack()) {
                        return None;
                    }
                    if !(infantry || (vehicle && !aircraft)) {
                        return None;
                    }
                    let p = o.get_position();
                    let d = (p.x - cx).p_hypot(p.z - cz);
                    Some((*id, p, d))
                })
            })
            .min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((_, start, _)) = leader else {
            return Err(destination);
        };
        if !self.scenario.map_load.map_loaded {
            return Err(destination);
        }
        // C++ AIGroup::friend_computeGroundPath uses a fixed ground, non-crusher
        // group search. A member's individual locomotor and footprint do not
        // choose the spine or mutate that member during search admission.
        let Some(spine) = ({
            let ground_owner = self.services.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.find_group_ground_path(
                start,
                destination,
                self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory),
                &ground_source,
            )
        }) else {
            return Err(destination);
        };
        if formation {
            return self.assign_shared_formation_spine_paths(goals, &spine, destination);
        }
        // C++ group march direction = spine start → destination; the lateral
        // lanes live on its normal (AIGroup.cpp:708-716 startVectorNormal).
        let mut dir_vec = Vec3::new(destination.x - start.x, 0.0, destination.z - start.z);
        let dir_len = dir_vec.length();
        let dir = if dir_len > 1e-3 {
            dir_vec /= dir_len;
            dir_vec
        } else {
            Vec3::ZERO
        };
        let facts: Vec<generals_sim::object::group_movement::GroupMovementFacts> = goals
            .iter()
            .filter_map(|&(id, _)| {
                self.objects.lookup(&id).map(|obj| {
                    let aircraft = obj.is_kind_of(crate::game_logic::KindOf::Aircraft)
                        || obj.identity.object_type == crate::game_logic::ObjectType::Aircraft;
                    generals_sim::object::group_movement::GroupMovementFacts {
                        id,
                        position: obj.get_position(),
                        bounding_radius: 1.0,
                        formation_id: obj.motion.navigation.formation_id,
                        formation_offset: obj.motion.navigation.formation_offset,
                        alive: obj.is_alive(),
                        held_or_contained: obj.status.disabled.held || obj.transit.contained_by.is_some(),
                        disabled_held: obj.status.disabled.held,
                        immobile: obj.is_kind_of(crate::game_logic::KindOf::Immobile),
                        structure: obj.is_kind_of(crate::game_logic::KindOf::Structure),
                        has_ai: obj.is_mobile() || obj.can_attack(),
                        can_move: obj.can_move(),
                        infantry: obj.is_kind_of(crate::game_logic::KindOf::Infantry),
                        vehicle: obj.is_kind_of(crate::game_logic::KindOf::Vehicle),
                        aircraft,
                        airborne_target: obj.status.airborne_target,
                        produced_at_helipad: obj
                            .is_kind_of(crate::game_logic::KindOf::ProducedAtHelipad),
                        mob_nexus: obj.is_kind_of(crate::game_logic::KindOf::MobNexus),
                        doing_ground_movement:
                            crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj),
                        cliff_jumper: obj.is_kind_of(crate::game_logic::KindOf::CliffJumper),
                        max_speed: obj.movement.max_speed.max(0.0),
                        effective_max_speed: obj.effective_max_speed().max(0.0),
                        movement_penalty_or_worse: matches!(
                            obj.active_body_ledger.body_damage_state,
                            generals_sim::object::BodyDamageType::ReallyDamaged
                                | generals_sim::object::BodyDamageType::Rubble
                        ),
                        move_priority: obj
                            .motion
                            .locomotor
                            .selected_locomotor_definition
                            .as_deref()
                            .map(|loco| loco.move_priority),
                    }
                })
            })
            .collect();
        let lanes = if dir == Vec3::ZERO {
            std::collections::HashMap::new()
        } else {
            generals_sim::object::group_movement::plan_group_march_lanes_with_config(
                &facts,
                goals,
                destination,
                glam::Vec2::new(dir.x, dir.z),
                self.group_column_config(),
            )
        };
        let mob_column_blocked = goals.iter().any(|(id, _)| {
            self.objects
                .lookup(id)
                .is_some_and(|o| o.is_kind_of(crate::game_logic::KindOf::MobNexus))
        });
        let (world_min, world_max) = self.world_bounds();
        let cell_size = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
        let mut any = false;
        for &(unit_id, goal) in goals {
            if mob_column_blocked
                && self
                    .objects
                    .lookup(&unit_id)
                    .is_some_and(|o| o.is_kind_of(crate::game_logic::KindOf::Infantry))
            {
                continue;
            }
            if self.objects.lookup(&unit_id).is_some_and(|o| {
                o.status.disabled.held
                    || !(o.is_mobile() || o.can_attack())
                    || o.is_kind_of(crate::game_logic::KindOf::MobNexus)
                    || o.refuses_ai_orders()
            }) {
                continue;
            }
            let airborne_aircraft = self.objects.lookup(&unit_id).is_some_and(|o| {
                let aircraft = o.is_kind_of(crate::game_logic::KindOf::Aircraft)
                    || o.identity.object_type == crate::game_logic::ObjectType::Aircraft;
                o.is_kind_of(crate::game_logic::KindOf::Vehicle)
                    && aircraft
                    && !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(o)
            });
            if airborne_aircraft {
                let moved = if from_player {
                    self.unit_command_move_free(unit_id, goal, destination)
                } else {
                    self.unit_command_script_move_to(unit_id, goal)
                };
                if moved {
                    any = true;
                }
                continue;
            }
            let ground_member = self.objects.lookup(&unit_id).is_some_and(|o| {
                o.is_kind_of(crate::game_logic::KindOf::Infantry)
                    || o.is_kind_of(crate::game_logic::KindOf::Vehicle)
            });
            if !ground_member {
                continue;
            }
            let Some(unit_start) = self.objects.lookup(&unit_id).map(|o| o.get_position()) else {
                continue;
            };
            let legacy_spine = || {
                let mut path = spine.clone();
                if let Some(last) = path.last_mut() {
                    *last = goal;
                } else {
                    path.push(goal);
                }
                path
            };
            let path = match lanes.get(&unit_id) {
                Some(&(column_delta, factor, infantry)) => {
                    generals_sim::object::group_movement::plan_column_march_path(
                        &spine,
                        unit_start,
                        goal,
                        column_delta,
                        factor,
                        infantry,
                        glam::Vec2::new(dir.x, dir.z),
                        cell_size,
                        glam::Vec2::new(world_min.x, world_min.z),
                        glam::Vec2::new(world_max.x, world_max.z),
                    )
                    .unwrap_or_else(legacy_spine)
                }
                None => legacy_spine(),
            };
            if let Some(unit) = self.objects.get_mut(&unit_id) {
                unit.orders.last_command_source = if from_player {
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
                } else {
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
                };
            }
            let _ = self.note_move_to_request_path(unit_id);
            let path = self.route_for_points(path);
            if self.apply_computed_unit_path(unit_id, unit_start, goal, path, false) {
                any = true;
            }
        }
        if any {
            Ok(())
        } else {
            Err(destination)
        }
    }

    /// C++ AIGroup::friend_moveFormationToPos over the path created by
    /// friend_computeGroundPath. Trim the shared spine at the same lead and
    /// tail distances, offset every retained node by the existing formation
    /// offset, and install one route per member through this world owner.
    fn assign_shared_formation_spine_paths(
        &mut self,
        goals: &[(ObjectId, Vec3)],
        spine: &[Vec3],
        destination: Vec3,
    ) -> Result<(), Vec3> {
        let Some(end_point) = spine.last().copied() else {
            return Err(destination);
        };
        let Some((start_index, end_index)) =
            generals_sim::object::group_movement::plan_formation_spine_slice(
                spine,
                crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL,
            )
        else {
            return Err(end_point);
        };

        let mut any = false;
        for &(id, _) in goals {
            let Some(unit) = self.objects.lookup(&id) else {
                continue;
            };
            if unit.status.disabled.held
                || !unit.has_ai_update_interface()
                || unit.refuses_ai_orders()
            {
                continue;
            }
            let mut path: Vec<Vec3> = spine[start_index..=end_index].to_vec();
            let endpoint = end_point;
            // C++ keeps the trimmed endNode in the route, then appends the
            // separately adjusted endPoint + formation offset as final goal.
            // The receiving follow-path installer owns per-unit destination
            // adjustment, matching Pathfinder::adjustDestination.
            path.push(endpoint);
            self.host_script_issue_group_follow_path(id, &path);
            any = true;
        }
        if any {
            Ok(())
        } else {
            Err(end_point)
        }
    }

    /// Units that received a move while they could not path retry here.
    /// The stored point is not a locomotor goal. Deployed units are included
    /// even though `can_move` is false: only `assign_unit_path` starts the
    /// pack and clears that bit. A queued path clears the order before A*
    /// runs, so a later wall refusal does not retry every frame.
    pub(crate) fn reissue_pending_moves(&mut self) -> generals_sim::GameLogicResult<()> {
        let ready: Vec<(ObjectId, Vec3, AIState, Option<ObjectId>, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, unit)| {
                if !Self::pending_move_ready(unit) {
                    return None;
                }
                let dest = unit.motion.navigation.pending_move?;
                let ignore = match unit.ai_state() {
                    AIState::Constructing => unit.work.dozer_tasks.requests[0].target.or(unit.targeting.target),
                    AIState::Repairing => unit.work.dozer_tasks.requests[1].target.or(unit.targeting.target),
                    AIState::Capturing | AIState::Attacking | AIState::AttackMoving => unit.targeting.target,
                    AIState::Entering => unit.motion.blocking.ignored_obstacle_id.or(unit.targeting.target),
                    AIState::SpecialAbility => unit
                        .abilities.interactions.hacker_disable_channel
                        .as_ref()
                        .map(|channel| channel.target_id)
                        .or(unit.targeting.target),
                    _ => None,
                };
                Some((
                    *id,
                    dest,
                    unit.ai_state(),
                    ignore,
                    unit.motion.navigation.is_approach_path,
                ))
            })
            .collect();
        for (id, dest, task, ignore, approach_path) in ready {
            if matches!(
                task,
                AIState::Moving | AIState::AttackMoving | AIState::Panic | AIState::Idle
            ) && let Some(unit) = self.objects.get_mut(&id)
            {
                unit.motion.navigation.is_final_goal = allows_final_adjustment(unit);
            }
            let ok = if approach_path && ignore.is_none() {
                self.assign_unit_approach_path(id, dest)
            } else if approach_path {
                self.assign_unit_path_ignoring_kind(
                    id,
                    dest,
                    &[],
                    ignore,
                    PathRequestKind::Approach,
                )
            } else if ignore.is_some() {
                self.assign_unit_path_ignoring(id, dest, &[], ignore)
            } else {
                self.assign_unit_path(id, dest, &[])
            };
            if ok {
                let set_state = matches!(
                    task,
                    AIState::Constructing
                        | AIState::Gathering
                        | AIState::ReturningResources
                        | AIState::Repairing
                        | AIState::Capturing
                        | AIState::Attacking
                        | AIState::AttackMoving
                        | AIState::SpecialAbility
                        | AIState::Entering
                );
                if let Some(unit) = self.objects.get_mut(&id) {
                    unit.motion.navigation.pending_move = None;
                    if let Some(ignore_id) = ignore {
                        unit.motion.blocking.ignored_obstacle_id = Some(ignore_id);
                    }
                }
                if set_state {
                    let already = self
                        .objects
                        .lookup(&id)
                        .is_some_and(|unit| unit.ai_state() == task);
                    if !already {
                        self.set_ai_state_decision_aware_for_ai(id, task)?;
                    }
                    if let Some(unit) = self.objects.get_mut(&id)
                        && !unit.movement.path.is_empty()
                    {
                        unit.set_status_moving(true);
                    }
                }
            }
        }
        Ok(())
    }
    fn pending_move_ready(unit: &crate::game_logic::Object) -> bool {
        if unit.motion.navigation.pending_move.is_none()
            || !unit.is_alive()
            || !unit.is_mobile()
            || unit.is_disabled()
        {
            return false;
        }
        if unit.motion.shock.stun_frames > 15 {
            return false;
        }
        if !unit.is_parked_at_airfield()
            && matches!(
                unit.ai_state(),
                crate::game_logic::AIState::Docked | crate::game_logic::AIState::Garrisoned
            )
        {
            return false;
        }
        true
    }

    /// The closest-path search does not set how wide the unit is. Without this
    /// it smooths a man's route as if he were the last tank that asked.
    pub(in crate::game_logic) fn use_path_width_of(&mut self, id: ObjectId, is_crusher: bool) {
        let Some(unit) = self.objects.get(&id) else { return };
        let grid = &mut self.pathfinding_system.grid;
        let width = crate::game_logic::PathfindingGrid::path_diameter_for_unit(
            unit.geometry_info().bounding_circle_radius(),
            grid.grid_size(),
            unit.is_kind_of(KindOf::Vehicle),
        );
        grid.set_query_footprint(width, is_crusher);
    }

    /// Tell the pathfinder where the standing hulls are.
    pub(crate) fn mark_parked_hulls(&mut self) {
        self.pathfinding_system.grid.mark_parked(self.logistics.parked_hulls.iter().map(|h| (h[0], h[1], h[2])));
    }

    fn survey_parked_hulls(&mut self) {
        use glam::{Vec2, Vec3Swizzles};
        self.logistics.parked_hulls.clear();
        self.logistics.parked_hulls.extend(
            self.objects
                .registered_values()
                .filter(|unit| blocks_retry_lane(unit))
                .map(|unit| {
                    let turn = unit.get_orientation();
                    let shape = unit.geometry_info();
                    [
                        unit.get_position().xz(),
                        Vec2::new(turn.p_cos(), -turn.p_sin()),
                        Vec2::new(shape.major_radius, shape.minor_radius),
                    ]
                }),
        );
        self.mark_parked_hulls();
    }

    /// C++ Pathfinder::processPathfindQueue (AI.cpp:332-339).
    pub(crate) fn process_pathfind_queue(&mut self) -> generals_sim::GameLogicResult<()> {
        // C++ AIPathfind.cpp:5881-5884: a due zone recalculation consumes
        // this frame's queue.
        if self.pathfinding_system.calculate_zones_if_due() {
            return Ok(());
        }
        // C++ queue5887-5897 refreshes the driving terrain's active boundary.
        let extent = read_or_recover(self.services.world_services.terrain()).get_extent();
        self.pathfinding_system.grid.admit_logical_extent(
            Vec3::new(extent.lo.x, extent.lo.z, extent.lo.y),
            Vec3::new(extent.hi.x, extent.hi.z, extent.hi.y),
        );
        self.pathfinding_system.begin_pathfind_queue_frame();
        if self.rules.motion_rules.enhanced() && self.pathfinding_system.pending_path_count() > 0 {
            self.survey_parked_hulls();
        }
        use crate::game_logic::pathfinding::rank_routes::FormationRoutes;
        let mut formations = FormationRoutes::default();
        while self.pathfinding_system.pathfind_budget_remaining() && formations.has_budget() {
            let Some(mut queued) = self.pathfinding_system.pop_pending_path() else {
                break;
            };
            let unit = queued.unit_id;
            // C++ doPathfind returns without touching the actor when its
            // waiting flag was cleared by a later order. Consume the stale
            // queue entry, but do not resurrect its FollowPath continuation.
            if !self
                .objects
                .get(&unit)
                .is_some_and(|actor| actor.is_alive() && actor.motion.navigation.waiting_for_path)
            {
                continue;
            }
            let Some(mut req) = self.initialized_path_request(unit) else {
                continue;
            };
            req.waypoints = std::mem::take(&mut queued.waypoints);
            let appends = std::mem::take(&mut queued.follow_path_appends);
            let actor = &self.objects[&unit];
            if self.rules.motion_rules.enhanced()
                && req.waypoints.is_empty()
                && appends.is_empty()
                && let Some(goal) = actor.motion.navigation.requested_destination
                && self.path_layer_for_point(goal) == actor.motion.pathfind_layer
                && let Some(points) = formations.route(self, actor, goal)
            {
                let start = actor.get_position();
                let path = self.route_for_points(points);
                if self.apply_computed_unit_path(unit, start, goal, path, false) {
                    if let Some(o) = self.objects.get_mut(&unit) { o.motion.blocking.retry_path = false; }
                    self.on_waited_path_arrived(unit);
                    continue;
                }
            }
            let _resolved = self.resolve_initialized_path_request(req)?;
            for goal in appends {
                self.append_unit_waypoint_impl(unit, goal, true);
            }
        }
        Ok(())
    }

    pub(super) fn note_successful_move_path(&mut self, unit_id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return;
        };
        unit.motion.blocking.num_frames_blocked = 0;
        unit.motion.blocking.is_blocked_and_stuck = false;
        unit.motion.locomotor.desired_speed = 999_999.0;
    }

    pub(in super::super::super) fn route_is_already_there(
        start: Vec3,
        destination: Vec3,
        waypoints: &[Vec3],
    ) -> bool {
        let mut prev = start;
        for goal in waypoints
            .iter()
            .copied()
            .chain(std::iter::once(destination))
        {
            let dx = goal.x - prev.x;
            let dz = goal.z - prev.z;
            if (dx * dx + dz * dz).sqrt() >= 0.1 {
                return false;
            }
            prev = goal;
        }
        true
    }

    /// `findClosestPath` once, only when `findPath` returned null and `m_path` is null.
    /// `is_human` is the controlling player. A path that comes back is a ground install,
    /// so allies are still asked to move unless the unit is `NoCollide`.
    pub(in super::super::super) fn try_closest_path_when_none(
        &mut self,
        unit_id: ObjectId,
        start: Vec3,
        destination: Vec3,
        surfaces: u32,
        is_crusher: bool,
    ) -> bool {
        let owner = {
            let Some(unit) = self.objects.get_mut(&unit_id) else {
                return false;
            };
            if !unit.movement.path.is_empty() {
                return false;
            }
            unit.motion.blocking.retry_path = false;
            unit.owner_player_id
        };
        let is_human = owner
            .and_then(|pid| self.get_player(pid))
            .map(|player| player.is_human)
            .unwrap_or(true);
        let loco = if surfaces != 0 {
            surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        self.use_path_width_of(unit_id, is_crusher);
        let found = ({
            let ground_owner = self.services.world_services.terrain();
            let ground_loan = read_or_recover(ground_owner);
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                self.scenario.map_load.map_loaded,
                self.battle.terrain.as_ref(),
                &self.pathfinding_system.grid,
            );
            self.pathfinding_system.find_closest_path(
                start,
                destination,
                Traversal::new(loco, is_crusher),
                is_human,
                0.0,
                PathQuery::new(self.objects
                    .read()
                    .with_players(&self.roster.players)
                    .with_team_factory(&self.team_factory), unit_id, &ground_source),
            )
        });
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.blocking.retry_path = true;
        }
        let Some(path) = found else {
            return false;
        };
        self.apply_computed_unit_path(unit_id, start, destination, path, true)
    }

    /// Bottom of C++ `computePath`: stamp the clock and clear stuck. No snap.
    pub(in super::super) fn clear_compute_path_blocked(&mut self, unit_id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return;
        };
        unit.motion.navigation.path_timestamp = self.timing.frame;
        unit.motion.blocking.num_frames_blocked = 0;
        unit.motion.blocking.is_blocked_and_stuck = false;
        unit.motion.blocking.retry_path = false;
    }

    /// C++ `computePath` when `findPath` returns null (AIUpdate.cpp:1731-1754).
    pub(in super::super::super) fn note_compute_path_failed(&mut self, unit_id: ObjectId) {
        let Some(unit) = self.objects.lookup(&unit_id) else {
            return;
        };
        let stuck_with_path = !unit.movement.path.is_empty() && unit.motion.blocking.is_blocked_and_stuck;
        let (pos, center) = if stuck_with_path {
            let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(
                unit.display.selection_radius,
                self.pathfinding_system.grid.grid_size(),
            );
            (unit.get_position(), center)
        } else {
            (Vec3::ZERO, true)
        };
        let goal_pos = if stuck_with_path {
            ({
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system
                    .grid
                    .snap_position(pos, center, &ground_source)
            })
        } else {
            Vec3::ZERO
        };
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return;
        };
        let closest_attempted = !stuck_with_path && unit.movement.path.is_empty();
        if stuck_with_path {
            unit.movement.path.clear();
            unit.movement.path_cursor = unit.movement.path.cursor_start();
            unit.movement.target_position = None;
            unit.motion.navigation.is_attack_path = false;
            unit.motion.navigation.final_position = FinalPosition::new(goal_pos, false);
            unit.set_locomotor_goal_none();
            unit.motion.navigation.queue_for_path_frame = self.timing.frame.wrapping_add(generals_sim::time::LOGIC_HZ);
            unit.motion.blocking.is_blocked = false;
            unit.motion.navigation.waiting_for_path = true;
        }
        unit.motion.navigation.path_timestamp = self.timing.frame;
        unit.motion.blocking.num_frames_blocked = 0;
        unit.motion.blocking.is_blocked_and_stuck = false;
        unit.motion.blocking.retry_path = closest_attempted;
    }

    pub(crate) fn on_waited_path_failed(
        &mut self,
        unit_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return Ok(());
        };
        unit.motion.navigation.pending_quick_path_goal = false;
        if unit.has_active_selected_follow_path() {
            // The actor consumes this failed leg in its next AI update,
            // rather than replacing its still-active FollowPath with Idle.
            unit.motion.navigation.waiting_for_path = false;
            unit.movement.target_position = None;
            unit.movement.clear_path();
            unit.set_locomotor_goal_none();
            return Ok(());
        }
        let overlay = unit.has_temporary_ai_move() && !matches!(unit.ai_state(), AIState::Moving);
        let completed_move = !overlay
            && matches!(unit.ai_state(), AIState::Moving)
            && !matches!(
                unit.retained_ai_root_state(),
                AIState::JetReturningForLanding | AIState::JetReturnToDeadAirfield
            );
        unit.motion.navigation.waiting_for_path = false;
        if overlay {
            unit.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            unit.motion.blocking.ignored_obstacle_id = None;
            unit.set_locomotor_goal_none();
        } else if unit.ai_state() == AIState::Panic {
            // C++ AIInternalMoveToState reports FAILURE for a missing waited
            // path, but AIPanicState::update deliberately converts failure
            // to CONTINUE and stays on the same waypoint.
            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            unit.motion.blocking.retry_path = true;
        } else if completed_move {
            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        let _ = unit;
        if overlay {
            self.apply_arrival_goal_snap(unit_id, None);
        } else if completed_move && self.objects.contains_key(&unit_id) {
            let nested = self
                .objects
                .get(&unit_id)
                .is_some_and(|object| object.unit_ai_runtime.parent_state().is_some());
            if nested {
                self.enter_ai_idle_child_owned(unit_id);
            } else {
                self.enter_base_ai_idle_owned(unit_id, &mut Default::default())?;
            }
        }
        Ok(())
    }

    /// C++ `AIInternalMoveToState::update` when a waited path arrives
    /// (AIStates.cpp:1782-1786). Adjusting units `updateGoal` the last node.
    /// The others `removeGoal`.
    pub(crate) fn on_waited_path_arrived(&mut self, unit_id: ObjectId) {
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.navigation.pending_quick_path_goal = false;
        }
        let Some(unit) = self.objects.lookup(&unit_id) else {
            return;
        };
        let goal = unit.motion.navigation.requested_destination;
        let adjusts = allows_final_adjustment(unit);
        let last = unit.movement.path.last().copied();
        if adjusts {
            if let Some(last) = last {
                self.register_path_goal(unit_id, last);
            }
        } else {
            self.remove_registered_path_goal(unit_id);
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.navigation.path_goal_position = goal.or(unit.motion.navigation.path_goal_position);
            unit.motion.navigation.waiting_for_path = false;
        }
        self.settle_try_one_more_repath(unit_id);
    }

    /// Pathfinder::removeGoal clears the actor's registered destination.
    pub(in crate::game_logic) fn remove_registered_path_goal(&mut self, unit_id: ObjectId) {
        let Some(unit) = self.objects.get(&unit_id) else {
            return;
        };
        let old = unit.motion.navigation.pathfind_goal_cell;
        let radius = unit.geometry_info().bounding_circle_radius();
        let layer = unit.motion.navigation.pathfind_goal_layer;
        self.pathfinding_system
            .grid
            .clear_path_goal_square(unit_id.0, radius, old, layer);
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.motion.navigation.pathfind_goal_cell = (-1, -1);
            unit.motion.navigation.pending_quick_path_goal = false;
        }
    }

    pub(in super::super) fn settle_try_one_more_repath(&mut self, unit_id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return;
        };
        if !unit.motion.blocking.retry_path {
            unit.motion.blocking.try_one_more_repath = false;
        }
    }
}

#[test]
fn rank_retries_detour_around_a_gridlocked_vehicle_only_while_it_is_stopped() {
    use crate::game_logic::pathfinding::rank_routes::RankRoutes;
    use crate::game_logic::{
        HostGeometryType, LocomotorAppearance, PathfindingGrid, Team, ThingTemplate,
    };

    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(320., 320., 10.);
    let (from, to) = (Vec3::new(35., 0., 155.), Vec3::new(285., 0., 155.));
    let mut template = ThingTemplate::new("CrossingTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    template.geometry.geometry_info.authored = true;
    template.geometry.geometry_info.geom_type = HostGeometryType::Box;
    template.geometry.geometry_info.major_radius = 16.;
    template.geometry.geometry_info.minor_radius = 9.;
    template.geometry.geometry_info.height = 10.;
    let [driver, blocker] = [ObjectId(1), ObjectId(2)];
    for (id, at) in [(driver, from), (blocker, Vec3::new(155., 0., 155.))] {
        let mut tank = Object::new(template.clone(), id, Team::USA);
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        tank.set_position(at);
        tank.set_ai_state(
            AIState::Moving,
            1,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        tank.motion.blocking.standstill = (at, Object::IMPATIENT);
        tank.motion.navigation.waiting_for_path = id == driver;
        world.objects.insert(id, tank);
    }
    let retry = |world: &mut GameLogic| {
        world.survey_parked_hulls();
        RankRoutes::default()
            .route(
                &world.pathfinding_system.grid,
                &world.objects[&driver],
                to,
                true,
            )
            .unwrap()
    };
    assert!(retry(&mut world).len() > 2);
    assert_eq!(
        world.logistics.parked_hulls.len(),
        1,
        "do not route around the requesting tank"
    );

    world.objects.get_mut(&blocker).unwrap().motion.blocking.standstill.1 -= 1;
    assert_eq!(retry(&mut world), [from, to]);
    let tank = world.objects.get_mut(&blocker).unwrap();
    tank.motion.blocking.standstill.1 = Object::IMPATIENT;
    tank.set_physical_velocity(Vec3::X * 15.);
    assert_eq!(retry(&mut world), [from, to]);
    assert!(world.logistics.parked_hulls.is_empty());
}
