//! Host tick `impl GameLogic` — move, stop, approach, and attack path requests.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;
use super::nearer_bridge_attack_point;
use crate::read_or_recover;

impl GameLogic {
    /// C++ AIUpdateInterface::privateMoveToPosition.
    pub fn private_move_to_position(&mut self, unit_id: ObjectId, pos: glam::Vec3) -> bool {
        let from_player = self.objects.get(&unit_id).is_some_and(|u| {
            u.orders.last_command_source
                == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER
        });
        let pos = if from_player {
            self.clip_player_goal(unit_id, pos)
        } else {
            pos
        };
        let Some(u) = self.objects.get(&unit_id) else {
            return false;
        };
        if u.is_kind_of(crate::game_logic::KindOf::Immobile) || u.is_disabled() || !u.is_alive() {
            return false;
        }
        // Locked setGoalPosition ignores the incoming AI diversion; the
        // temporary state still enters using the retained machine goal.
        let pos = if u.unit_ai_runtime.machine_locked() {
            u.capture_base_ai_continuation().goals.position
        } else {
            pos
        };
        let was_idle = matches!(u.ai_state(), AIState::Idle);
        let frame = self.timing.frame;
        let landed_chinook = u.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status
                == generals_sim::chinook::ChinookFlightStatus::Landed
        });
        let adjusts = !u.is_parachuting()
            && !landed_chinook
            && !(u.aircraft.chinook_ai.is_some() && u.motion.navigation.allow_invalid_position)
            && !u.motion.locomotor.ultra_accurate;
        let surfaces = if u.motion.locomotor.locomotor_surfaces != 0 {
            u.motion.locomotor.locomotor_surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let crusher = u.motion.collision.crusher_level > 0;
        let radius = u.display.selection_radius;
        let player = u.owner_player_id;
        let level = if crusher { u.motion.collision.crusher_level.max(1) } else { 0 };
        let rider = u.has_object_status_bit("STATUS_RIDER8");
        let projectile = u.is_kind_of(crate::game_logic::KindOf::Projectile);
        let try_adjust = adjusts && !rider;
        let goal = if try_adjust && !projectile {
            let cell_size = self.pathfinding_system.grid.grid_size();
            let (_, center) =
                crate::game_logic::PathfindingGrid::radius_and_center(radius, cell_size);
            let mut shifted = pos;
            if !center {
                shifted.x += cell_size * 0.5;
                shifted.z += cell_size * 0.5;
            }
            let cell = self.pathfinding_system.grid.world_to_grid(shifted);
            let layer = ({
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
                    .layer_for_destination(pos, &ground_source)
            });
            if let Some(adjusted) = ({
                let ground_owner = self.services.world_services.terrain();
                let ground_loan = read_or_recover(ground_owner);
                let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                    ground_loan.geometry(),
                    self.scenario.map_load.map_loaded,
                    self.battle.terrain.as_ref(),
                    &self.pathfinding_system.grid,
                );
                self.pathfinding_system.grid.adjust_destination_on_layer(
                    cell,
                    surfaces,
                    crusher,
                    400,
                    player,
                    level,
                    layer,
                    &ground_source,
                )
            }) {
                ({
                    let ground_owner = self.services.world_services.terrain();
                    let ground_loan = read_or_recover(ground_owner);
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.scenario.map_load.map_loaded,
                            self.battle.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system.grid.grid_to_world_on_layer(
                        adjusted,
                        layer,
                        &ground_source,
                    )
                })
            } else {
                ({
                    let ground_owner = self.services.world_services.terrain();
                    let ground_loan = read_or_recover(ground_owner);
                    let ground_source =
                        crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                            ground_loan.geometry(),
                            self.scenario.map_load.map_loaded,
                            self.battle.terrain.as_ref(),
                            &self.pathfinding_system.grid,
                        );
                    self.pathfinding_system.snap_closest_goal_position(
                        pos,
                        surfaces,
                        crusher,
                        radius,
                        &ground_source,
                    )
                })
            }
        } else {
            pos
        };
        let enter_model = if u.is_motive(self.timing.frame) {
            let cell = self.pathfinding_system.grid.world_to_grid(u.get_position());
            let off_map = !self.pathfinding_system.grid.is_valid_pos(cell);
            let ground_cliff = self.pathfinding_system.grid.cell_type(cell)
                == generals_sim::pathfinding::PathfindCellType::Cliff;
            let cliff = if off_map {
                true
            } else if u.motion.pathfind_layer > 1 {
                match self
                    .pathfinding_system
                    .grid
                    .layer_cell_type(u.motion.pathfind_layer, cell)
                {
                    Some(generals_sim::pathfinding::PathfindCellType::Cliff) => true,
                    Some(_) => false,
                    None => ground_cliff,
                }
            } else {
                ground_cliff
            };
            Some(cliff)
        } else if u.is_kind_of(crate::game_logic::KindOf::Dozer)
            && u.is_kind_of(crate::game_logic::KindOf::Harvester)
        {
            Some(false)
        } else {
            None
        };
        let _ = u;
        if try_adjust {
            self.register_path_goal(unit_id, goal);
        }
        let temporary_transport = self.objects.get(&unit_id).is_some_and(|object| {
            !was_idle
                && object.orders.last_command_source
                    == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
                && object.transport_movement().state.is_some()
        });
        if temporary_transport {
            self.suspend_transport_for_temporary_move(unit_id);
        }
        let delayed = if let Some(u) = self.objects.get_mut(&unit_id) {
            u.motion.blocking.is_blocked = false;
            let from_ai = u.orders.last_command_source
                == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            if u.unit_ai_runtime.machine_locked() && (was_idle || !from_ai) {
                u.motion.blocking.num_frames_blocked = 0;
                u.motion.blocking.is_blocked_and_stuck = false;
                return true;
            }

            // AIUpdate.cpp2878 sets the machine goal BEFORE temporary admission.
            // The base internal-move body retains its separate cached goal.
            u.unit_ai_runtime.set_machine_goal_position(pos);
            if !was_idle && from_ai {
                // setTemporaryState exits a prior temporary body before replacement.
                // Restore its base physical goals before taking the new receipt.
                u.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                u.unit_ai_runtime.begin_temporary_move(
                    crate::game_logic::object::TemporaryAiMove {
                        deadline: self.timing.frame.wrapping_add(600),
                        goal,
                        saved_destination: u.motion.navigation.requested_destination,
                        saved_path_goal: u.motion.navigation.path_goal_position,
                    },
                );
            } else {
                u.unit_ai_runtime.enter_normal_move_body(goal);
                u.clear_order_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                u.set_status_attacking(false);
                u.set_ai_state(
                    AIState::Moving,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            u.set_adjust_destinations(!u.motion.locomotor.ultra_accurate);
            u.motion.blocking.try_one_more_repath = true;
            u.start_move_at_frame(self.timing.frame);
            u.set_status_moving(true);
            u.motion.blocking.num_frames_blocked = 0;
            u.motion.blocking.is_blocked_and_stuck = false;
            if let Some(cliff) = enter_model {
                if cliff {
                    let climb =
                        1u128 << crate::game_logic::host_enum_table_residual::climbing_model_bit();
                    let rappel = 1u128
                        << crate::game_logic::host_enum_table_residual::rappelling_model_bit();
                    let moving =
                        1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_MOVING;
                    u.model_condition_bits &= !rappel;
                    u.model_condition_bits |= climb | moving;
                } else {
                    u.stamp_internal_move_cliff_model(false);
                }
            }
            let delayed = !u.begin_request_move_path(goal, frame);
            u.motion.navigation.is_final_goal = adjusts;
            delayed
        } else {
            return false;
        };
        self.resolve_installed_path_layers(unit_id);
        if delayed {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.motion.blocking.is_blocked = false;
                u.motion.blocking.num_frames_blocked = 0;
                u.motion.blocking.is_blocked_and_stuck = false;
                u.motion.navigation.path_extra_distance = 0.0;
                u.motion.locomotor.desired_speed = 999_999.0;
                u.set_status_moving(true);
            }
            self.start_move_sound(unit_id);
            return true;
        }
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.motion.blocking.is_blocked = false;
            u.motion.blocking.num_frames_blocked = 0;
            u.motion.blocking.is_blocked_and_stuck = false;
        }
        // C++ AIUpdateInterface::requestPath: a unit that can fly and is not on
        // the ground takes computeQuickPath (getAircraftPath) immediately and
        // never queues a pathfind; everything else searches.
        let ok = self.try_install_flying_quick_path(unit_id, goal)
            || self.request_object_path(unit_id, goal);
        if ok {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.motion.locomotor.desired_speed = 999_999.0;
            }
            self.start_move_sound(unit_id);
        } else if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_status_moving(false);
            u.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            u.motion.blocking.ignored_obstacle_id = None;
            u.set_locomotor_goal_none();
            if was_idle {
                u.motion.navigation.path_goal_position = None;
                u.motion.navigation.requested_destination = None;
            }
        }
        if !ok && was_idle {
            if !self
                .enter_base_ai_idle_owned(
                    unit_id,
                    &mut crate::game_logic::ScriptPresentationEffects::default(),
                )
                .is_ok_and(|entered| entered)
            {
                return false;
            }
        }
        if !ok {
            self.apply_arrival_goal_snap(unit_id, None);
        }
        ok
    }

    /// C++ AIUpdateInterface::privateStop.
    pub fn private_stop(&mut self, unit_id: ObjectId) -> bool {
        let left_attack = self.objects.get(&unit_id).is_some_and(|unit| {
            matches!(
                unit.ai_state(),
                AIState::Attacking | AIState::AttackMoving | AIState::AttackingGround
            )
        });
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        u.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        u.set_status_attacking(false);
        if !left_attack {
            u.targeting.target = None;
            u.targeting.target_location = None;
        }

        u.set_status_force_attack(false);
        u.motion.blocking.ignored_obstacle_id = None;
        let _ = u;
        if left_attack
            && !self
                .enter_base_ai_idle_owned(
                    unit_id,
                    &mut crate::game_logic::ScriptPresentationEffects::default(),
                )
                .is_ok_and(|entered| entered)
        {
            return false;
        }
        true
    }

    /// C++ AIAttackApproachTargetState::computePath.
    ///
    /// Returns true if approach path is valid/in-progress (stay in approach).
    /// Returns false if should leave approach (no weapon / should pursue).
    pub fn attack_approach_compute_path(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        fixed_pos: Option<glam::Vec3>,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.timing.frame;
        let (mobile, stuck, waiting, path_empty, approach_ts, prev_vic, has_weapon, from) = {
            let Some(u) = self.objects.get(&unit_id) else {
                return Ok(false);
            };
            if !u.can_move() {
                return Ok(false);
            }
            (
                true,
                u.motion.blocking.is_blocked_and_stuck,
                u.motion.navigation.waiting_for_path,
                u.movement.path.is_empty(),
                u.approach_timestamp(),
                u.prev_victim_pos(),
                u.armament.weapon.is_some() || u.armament.secondary_weapon.is_some() || u.armament.tertiary_weapon.is_some(),
                u.get_position(),
            )
        };
        let _ = mobile;

        if waiting {
            return Ok(true);
        }

        let mut force_repath = stuck;
        if !force_repath && path_empty && !waiting {
            force_repath = true;
        }
        if !force_repath
            && frame.wrapping_sub(approach_ts) < crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL
        {
            return Ok(true);
        }

        // AIStates.cpp:2414-2428 advances the timestamp only on a due
        // path check, including when the victim remains at the same position.
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_approach_timestamp(frame);
        }
        if let Some(vid) = victim_id {
            let Some(victim) = self.objects.get(&vid) else {
                return Ok(false);
            };
            if !victim.is_alive() {
                return Ok(false);
            }
            if !has_weapon {
                return Ok(false);
            }
            let raw = victim.get_position();
            if !force_repath
                && prev_vic.is_some_and(|prev| crate::game_logic::is_same_position_residual(from, prev, raw))
            {
                return Ok(true);
            }
            let bridge = victim.is_kind_of(KindOf::Bridge);
            let mut vic_pos = if bridge {
                nearer_bridge_attack_point(from, raw, victim.display.selection_radius)
            } else {
                raw
            };
            let vic_r = (*victim.geometry_info()).bounding_circle_radius();
            let (min_range, max_range, src_r, is_contact, source_orientation, source_above) = self
                .objects
                .get(&unit_id)
                .map(|u| {
                    // C++ computeApproachTarget runs on the firing Weapon after chooseBest.
                    let slot = u.armament.selected_slot();
                    let w = slot.and_then(|s| u.armament.slot(s));
                    let (min_r, max_r) = w
                        .map(|w| {
                            (
                                generals_sim::weapon::minimum_attack_range(w.min_range),
                                u.attack_range_with_solo_set(w.range, &self.rules.combat_rules.solo_weapon_bonus_set),
                            )
                        })
                        .unwrap_or((0.0, 0.0));
                    let raw_range = w.map(|w| w.range).unwrap_or(0.0);
                    // C++ Weapon.cpp:531 isContactWeapon: authored range only.
                    let contact = generals_sim::weapon::is_contact_weapon(raw_range);
                    (
                        min_r,
                        max_r,
                        (*u.geometry_info()).bounding_circle_radius(),
                        contact,
                        u.get_orientation(),
                        u.is_above_terrain(),
                    )
                })
                .unwrap_or((0.0, 0.0, 0.0, false, 0.0, false));
            if is_contact {
                vic_pos = raw;
            }
            let evaluation = generals_sim::weapon::evaluate_weapon_approach(
                generals_sim::weapon::WeaponApproachFacts {
                    source_position:
                        crate::game_logic::weapon_bootstrap::main_weapon_approach_point(from),
                    source_bounding_radius: src_r,
                    source_orientation,
                    source_above_terrain: source_above,
                    target: generals_sim::weapon::WeaponApproachTarget::Object {
                        position:
                            crate::game_logic::weapon_bootstrap::main_weapon_approach_point(
                                vic_pos,
                            ),
                        bounding_radius: vic_r,
                    },
                    attack_range: max_range,
                    minimum_attack_range: min_range,
                    contact_weapon: is_contact,
                    angle_offset: 0.0,
                },
            );
            if evaluation.branch == generals_sim::weapon::WeaponApproachBranch::CloseEnough {
                return Ok(true);
            }
            let mut center = crate::game_logic::weapon_bootstrap::world_pos_from_weapon_approach(
                evaluation.position,
            );
            match evaluation.branch {
                generals_sim::weapon::WeaponApproachBranch::MinimumRangeBackup => {
                    center = self.clip_weapon_backup_to_terrain_extent(center);
                }
                generals_sim::weapon::WeaponApproachBranch::NormalStandoff => {
                    center = self.adjust_aircraft_attack_approach(
                        unit_id, center, vic_pos, max_range, min_range,
                    );
                }
                generals_sim::weapon::WeaponApproachBranch::CloseEnough
                | generals_sim::weapon::WeaponApproachBranch::ContactTarget => {}
            }

            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.set_prev_victim_pos(Some(raw));
                if is_contact {
                    u.set_adjust_destinations(false);
                    u.motion.locomotor.no_slow_down_as_approaching_dest = true;
                } else {
                    // C++ setAdjustsDestination(true) before requestPath(&goal, false).
                    // A deferred request never reaches the path_ok write.
                    u.set_adjust_destinations(true);
                }
                u.motion.navigation.is_final_goal = false;
            }
            let path_ok = self.request_attack_path(unit_id, Some(vid), center)?;
            // C++ AIAttackApproachTargetState::computePath (AIStates.cpp:
            // 2449–2466) returns after admission. The owned doPathfind phase
            // handles contact rejection and ordinary fallback; an old or empty
            // path here is not the result of this newly queued request.
            if path_ok {
                if let Some(u) = self.objects.get_mut(&unit_id) {
                    u.set_adjust_destinations(true);
                }
            }
            Ok(true)
        } else if let Some(pos) = fixed_pos {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                // C++ sets this before the !forceRepath return (AIStates.cpp:2472-2478).
                u.set_adjust_destinations(true);
            }
            if !force_repath {
                return Ok(true); // fixed positions don't move
            }
            let path_ok = self.request_attack_path(unit_id, None, pos)?;
            if path_ok {
                if let Some(u) = self.objects.get_mut(&unit_id) {
                    u.set_adjust_destinations(true);
                }
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// C++ AIUpdateInterface::requestAttackPath.
    ///
    /// Rate-limits repath (<3 frames → queue 2s). On accept, runs findAttackPath.
    pub fn request_attack_path(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        victim_pos: glam::Vec3,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.timing.frame;
        let can_compute = {
            let Some(u) = self.objects.get_mut(&unit_id) else {
                return Ok(false);
            };
            if !u.can_move() || !u.is_alive() {
                return Ok(false);
            }
            u.begin_request_attack_path(victim_id, victim_pos, frame)
        };
        if !can_compute {
            return Ok(false); // deferred
        }
        if self.scenario.map_load.map_loaded {
            // requestAttackPath queues even aircraft. Retain an old installed
            // path and waiting until doPathfind consumes this request.
            return Ok(self.queue_initialized_path_request(unit_id));
        }
        let Some(request) = self.initialized_path_request(unit_id) else {
            return Ok(false);
        };
        self.resolve_initialized_path_request(request)
    }

    /// C++ AIUpdateInterface::privateAttackObject.
    #[cfg(test)]
    pub fn private_attack_object(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        max_shots: i32,
    ) -> generals_sim::GameLogicResult<bool> {
        self.private_attack_object_with_effects(
            unit_id,
            victim_id,
            max_shots,
            &mut Default::default(),
        )
    }

    pub fn private_attack_object_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        max_shots: i32,

        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let victim_pos = match self.objects.get(&victim_id) {
            Some(v) if v.is_alive() => v.get_position(),
            _ => return Ok(false),
        };
        let Some(source_birth) = self
            .objects
            .get(&unit_id)
            .map(|source| std::sync::Arc::downgrade(&source.display.visual_draw_identity_token))
        else {
            return Ok(false);
        };
        // C++ AIAttackState::onEnter residual via nested AttackStateMachine.
        let entered =
            self.attack_state_enter_with_effects(unit_id, victim_id, presentation_effects)?;
        if !self.object_birth_matches(unit_id, &source_birth) {
            return Ok(false);
        }
        // AIUpdate.cpp:3412-3416: install maxShotsToFire *after* setState,
        // because AttackState::onEnter resets it. C++ installs regardless of
        // the entry outcome.
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_max_shots_to_fire(max_shots);
        }
        // STATE_SUCCESS from onEnter (sleep mood) takes the machine's success
        // transition at once; only a continuing attack installs a path.
        if entered != AttackMachineResult::Continue {
            return Ok(false);
        }
        // AIUpdate.cpp:3395-3417 only installs the attack state/goal. The
        // approach state's onEnter succeeds at once, computing no path, when
        // the current weapon is within range with an unblocked view
        // (AIStates.cpp:2570-2580; out_of_weapon_range_object folds in the view
        // check). Only a chase (or a squish) requests one, and an existing path
        // is never cleared here.
        let in_clear_range = !self.out_of_weapon_range_object(unit_id, victim_id)
            && !self.want_to_squish_target(unit_id, victim_id);
        if !in_clear_range {
            self.request_attack_path(unit_id, Some(victim_id), victim_pos)?;
        }
        Ok(true)
    }

    #[cfg(test)]
    pub fn private_attack_object_for_test(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        max_shots: i32,
    ) -> bool {
        self.private_attack_object(unit_id, victim_id, max_shots)
            .expect("valid attack fixture path")
    }

    /// C++ AIUpdateInterface::requestPath.
    ///
    /// Uses host PathfindingSystem A*. A null path leaves the unit halted
    /// (AIStates.cpp:1771-1778) — never install a straight-line through walls.
    pub fn request_object_path(&mut self, id: ObjectId, destination: glam::Vec3) -> bool {
        let Some(obj) = self.objects.get(&id) else {
            return false;
        };
        if obj.status.destroyed || !obj.is_alive() {
            return false;
        }
        let start = obj.get_position();
        let is_aircraft = obj.is_kind_of(KindOf::Aircraft)
            || obj.identity.object_type == crate::game_logic::ObjectType::Aircraft;
        let surfaces = if obj.motion.locomotor.locomotor_surfaces != 0 {
            obj.motion.locomotor.locomotor_surfaces
        } else {
            Object::default_locomotor_surfaces_for_template(&obj.thing().template)
        };
        let is_crusher = obj.motion.collision.crusher_level > 0;
        let unit_radius = obj.display.selection_radius;
        let is_final = obj.motion.navigation.is_final_goal;
        let adjusts = obj.adjust_destinations();
        let projectile = obj.is_kind_of(KindOf::Projectile);
        let loco = if surfaces != 0 {
            surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let mut dest = destination;
        let waypoints = if !is_aircraft
            && self
                .pathfinding_system
                .leftover_should_use_direct_path_for_line_passable_non_final_goal(
                    is_final, start, dest, loco, None,
                ) {
            self.route_for_points(
                crate::game_logic::pathfinding::PathfindingSystem::leftover_compute_quick_path_nodes(
                    start, dest,
                ),
            )
        } else {
            let saved_adjust = self.pathfinding_system.adjusts_goal();
            self.pathfinding_system
                .set_adjust_goal(is_final && adjusts && !projectile);
            let found = match ({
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
                    dest,
                    self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
                    is_aircraft,
                    loco,
                    is_crusher,
                    Some(id),
                    &ground_source,
                )
            }) {
                Some(w) => w,
                None => {
                    // C++ AIUpdateInterface::doPathfind: adjustToPossibleDestination
                    // then computePath (AIUpdate.cpp:434-438).
                    if !({
                        let ground_owner = self.services.world_services.terrain();
                        let ground_loan = read_or_recover(ground_owner);
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.scenario.map_load.map_loaded,
                                self.battle.terrain.as_ref(),
                                &self.pathfinding_system.grid,
                            );
                        self.objects.lookup(&id).is_some_and(|obj| {
                            self.pathfinding_system
                                .adjust_to_possible_destination_for_inputs(
                                    obj,
                                    self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
                                    start,
                                    &mut dest,
                                    loco,
                                    &ground_source,
                                )
                        })
                    }) {
                        self.pathfinding_system.set_adjust_goal(saved_adjust);
                        return false;
                    }
                    // C++ doPathfind: computePath after adjustToPossibleDestination
                    // still goes through validMovementPosition + findPath; when the
                    // pathfinder refuses (no route), the request fails — it never
                    // installs a straight-line march.
                    let Some(w) = ({
                        let ground_owner = self.services.world_services.terrain();
                        let ground_loan = read_or_recover(ground_owner);
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.scenario.map_load.map_loaded,
                                self.battle.terrain.as_ref(),
                                &self.pathfinding_system.grid,
                            );
                        self.pathfinding_system.find_path_ex_surfaces(
                            start,
                            dest,
                            self.objects.read().with_players(&self.roster.players).with_team_factory(&self.team_factory),
                            is_aircraft,
                            loco,
                            is_crusher,
                            Some(id),
                            &ground_source,
                        )
                    }) else {
                        self.pathfinding_system.set_adjust_goal(saved_adjust);
                        return false;
                    };
                    w
                }
            };
            self.pathfinding_system.set_adjust_goal(saved_adjust);
            found
        };
        if waypoints.is_empty() {
            return false;
        }
        let last_node = waypoints.last().copied();
        let ok = if let Some(obj) = self.objects.get_mut(&id) {
            obj.request_path_at_frame(dest, waypoints, self.timing.frame);
            obj.motion.navigation.path_timestamp = self.timing.frame;
            true
        } else {
            false
        };
        if ok && self.objects.get(&id).is_some_and(|obj| obj.motion.navigation.is_final_goal) {
            if let Some(last) = last_node {
                self.register_path_goal(id, last);
            }
        }
        ok
    }
}
