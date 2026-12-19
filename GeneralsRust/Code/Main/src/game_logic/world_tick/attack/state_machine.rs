//! Host tick `impl GameLogic` — attack state machine lifecycle and nested ticks.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;

impl GameLogic {
    pub fn cannot_possibly_attack_object(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        force_attacking: bool,
    ) -> bool {
        let Some(obj) = self.objects.get(&unit_id) else {
            return true;
        };
        // C++ callers check isAbleToAttack before getAbleToAttackSpecificObject.
        if !obj.can_attack() {
            return true;
        }
        let attack_type = if force_attacking {
            AbleToAttackType::ContinuedTargetForced
        } else {
            AbleToAttackType::ContinuedTarget
        };
        // AI command residual (not player click).
        let result =
            self.get_able_to_attack_specific_object(unit_id, victim_id, attack_type, false);
        !matches!(
            result,
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        )
    }

    #[cfg(test)]
    pub fn attack_state_enter(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
    ) -> AttackMachineResult {
        self.attack_state_enter_with_effects(unit_id, victim_id, &mut Default::default())
            .expect("valid explicit standalone attack fixture")
    }

    pub fn attack_state_enter_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackMachineResult> {
        Ok({
            {
                let Some(u) = self.objects.get(&unit_id) else {
                    return Ok(AttackMachineResult::Failure);
                };
                // C++ AIAttackState::onEnter (AIStates.cpp:5477-5479): a mood
                // without MAA_Action_Ok (sleep) "will not attack" and the
                // state succeeds at once, before any other entry check.
                if !self.mood_allows_attack(unit_id) {
                    return Ok(AttackMachineResult::Success);
                }
                if !u.is_alive() || u.status.under_construction {
                    return Ok(AttackMachineResult::Failure);
                }
                if u.weapon.is_none() && u.secondary_weapon.is_none() && u.tertiary_weapon.is_none()
                {
                    return Ok(AttackMachineResult::Failure);
                }
                if u.is_kind_of(crate::game_logic::KindOf::Projectile) {
                    return Ok(AttackMachineResult::Failure);
                }
            }
            {
                let Some(v) = self.objects.get(&victim_id) else {
                    return Ok(AttackMachineResult::Failure);
                };
                if !v.is_alive() || v.status.destroyed {
                    return Ok(AttackMachineResult::Failure);
                }
            }
            // C++ cannotPossiblyAttackObject residual on enter.
            if self.cannot_possibly_attack_object(unit_id, victim_id, false) {
                return Ok(AttackMachineResult::Failure);
            }
            // C++ AIAttackState::chooseWeapon residual (PreferMostDamage).
            let t = self.frame as f32 * LOGIC_FRAME_TIMESTEP;
            if !self.choose_best_weapon_for_target(unit_id, Some(victim_id), t) {
                return Ok(AttackMachineResult::Failure);
            }

            let Some(goal_position) = self
                .objects
                .get(&victim_id)
                .map(|target| target.get_position())
            else {
                return Ok(AttackMachineResult::Failure);
            };
            let mut entered_attack = false;
            {
                let Some(u) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackMachineResult::Failure);
                };
                if u.unit_ai_runtime.machine_locked() {
                    return Ok(AttackMachineResult::Failure);
                }
                // Host-immediate: aim enter on the next line reads `target` this frame.
                // The decision log below is in addition to these writes, not instead of them.
                // A real body attack takes ownership from independent turret mood,
                // even when the command keeps the same goal (TurretAI.cpp:565-566).
                u.turret_ai.turret_mood_target = false;
                u.set_attack_substate(crate::game_logic::AttackSubState::AimAtTarget);
                if u.max_shots_to_fire == 0 {
                    u.max_shots_to_fire = -1;
                }
                u.note_attack_target_with_operation(
                    victim_id,
                    &mut self.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                entered_attack = u.unit_ai_runtime.current_leaf_state() != AIState::Attacking;
                if entered_attack {
                    let mut audio =
                        crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
                    if u.unit_ai_runtime.can_enter_child() {
                        if !u.set_ai_child_state(AIState::Attacking, self.frame, &mut audio) {
                            return Ok(AttackMachineResult::Failure);
                        }
                    } else {
                        u.set_ai_state(AIState::Attacking, self.frame, &mut audio);
                    }
                }
                // Parent goals were captured by child admission before this target.
                u.unit_ai_runtime
                    .set_machine_goal_object(Some((victim_id, goal_position)));
                u.unit_ai_runtime
                    .set_attack_original_victim_pos(goal_position);
            }
            {}
            let _ = self.attack_aim_at_target_enter_with_effects(unit_id, presentation_effects)?;
            AttackMachineResult::Continue
        })
    }

    /// C++ AIAttackState::onExit residual.
    pub fn attack_state_exit(&mut self, unit_id: ObjectId) {
        self.attack_aim_at_target_exit(unit_id);
        self.attack_fire_weapon_exit(unit_id);
        let ignored = self
            .objects
            .get(&unit_id)
            .and_then(|u| u.ignored_obstacle_id);
        let drop_ignore = ignored.is_some_and(|id| {
            self.objects
                .get(&id)
                .is_none_or(|o| !o.is_alive() || o.status.destroyed)
        });
        if let Some(u) = self.objects.get_mut(&unit_id) {
            if u.attack_substate() == crate::game_logic::AttackSubState::ChaseTarget {
                u.desired_speed = 999_999.0;
            }
            u.unit_ai_runtime.clear_attack_original_victim_pos();
            u.release_weapon_lock(WeaponLockType::LockedTemporarily);
            u.set_status_attacking(false);
            u.status.is_aiming_weapon = false;
            u.status.is_firing_weapon = false;
            u.set_attack_substate(crate::game_logic::AttackSubState::AimAtTarget);
            u.sync_weapon_model_conditions_from_status();
            if drop_ignore {
                u.ignored_obstacle_id = None;
            }
        }
    }

    /// Drive nested AttackStateMachine for units that entered via attack_state_enter.
    ///
    /// Units owned by the SM have is_aiming_weapon / is_firing_weapon or a non-Aim
    /// substate after approach. Legacy update_combat still owns plain Attacking units.
    #[cfg(test)]
    pub(crate) fn tick_nested_attack_machines(
        &mut self,
        object_ids: &[ObjectId],
        current_time: f32,
        logic_frame: u32,
    ) {
        self.tick_nested_attack_machines_with_effects(
            object_ids,
            current_time,
            logic_frame,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("valid nested attack fixture");
    }

    pub(crate) fn tick_nested_attack_machines_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let mut stop: Vec<ObjectId> = Vec::new();
        for &id in object_ids {
            let (drive, victim) = {
                let Some(u) = self.objects.get(&id) else {
                    continue;
                };
                if u.unit_ai_runtime.current_leaf_state() != AIState::Attacking {
                    continue;
                }
                // Strategy's host Attacking/firing bits also describe its
                // independent mood turret. They do not admit a body attack
                // machine; an actual attack_state_enter clears this flag.
                if u.turret_ai.turret_mood_target
                    && (crate::game_logic::host_strategy_center::is_strategy_center_template(
                        &u.template_name,
                    ) || u.is_kind_of(KindOf::FSStrategyCenter))
                {
                    continue;
                }
                let sm_owned = u.status.is_aiming_weapon
                    || u.status.is_firing_weapon
                    || !matches!(
                        u.attack_substate(),
                        crate::game_logic::AttackSubState::AimAtTarget
                    );
                if !sm_owned {
                    continue;
                }
                let Some(vid) = u.target else {
                    stop.push(id);
                    continue;
                };
                (true, vid)
            };
            if !drive {
                continue;
            }
            match self.tick_attack_state_machine_with_effects(
                id,
                victim,
                current_time,
                logic_frame,
                0.35,
                presentation_effects,
            )? {
                AttackMachineResult::Continue => {}
                AttackMachineResult::Success | AttackMachineResult::Failure => {
                    stop.push(id);
                }
            }
        }
        for id in stop {
            let (attack_move_child, parent) = self.objects.get(&id).map_or((false, None), |unit| {
                (
                    unit.unit_ai_runtime.root_state() == AIState::AttackMoving
                        && unit.unit_ai_runtime.parent_state() == Some(AIState::AttackMoving),
                    unit.unit_ai_runtime.parent_state(),
                )
            });
            if attack_move_child {
                self.complete_attack_move_child_attack_owned(id)?;
            } else if matches!(
                parent,
                Some(AIState::GuardingArea | AIState::GuardingObject)
            ) {
                // Guard owns its attack child and performs its own exit/return
                // handling; generic child Idle is an AI_IDLE state, not Guard.
                self.end_guard_chase_attack(id);
            } else {
                self.attack_state_exit(id);
                self.stop_attack_decision_aware(id);
                if let Some(parent) = parent {
                    let entered = if parent == AIState::Hunting {
                        self.enter_ai_idle_child_from_result_owned(id)
                    } else {
                        self.enter_ai_idle_child_owned(id)
                    };
                    if !entered {
                        return Err(generals_sim::GameLogicError::Configuration(
                            "nested attack could not return to its parent Idle child".into(),
                        ));
                    }
                } else if !self.set_ai_state_decision_aware_with_effects(
                    id,
                    AIState::Idle,
                    presentation_effects,
                )? {
                    return Err(generals_sim::GameLogicError::Configuration(
                        "completed attack lost its receiving actor before Idle entry".into(),
                    ));
                }
            }
        }
        Ok(())
    }

    /// C++ AttackStateMachine + AIAttackState::update residual (object attack).

    #[cfg(test)]
    pub fn tick_attack_state_machine(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
        max_turn_rad: f32,
    ) -> AttackMachineResult {
        self.tick_attack_state_machine_with_effects(
            unit_id,
            victim_id,
            current_time,
            logic_frame,
            max_turn_rad,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("valid attack machine fixture")
    }

    pub(crate) fn tick_attack_state_machine_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
        max_turn_rad: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackMachineResult> {
        {
            let Some(u) = self.objects.get(&unit_id) else {
                return Ok(AttackMachineResult::Failure);
            };
            if !u.is_alive() || u.status.under_construction {
                return Ok(AttackMachineResult::Failure);
            }
            if u.weapon.is_none() && u.secondary_weapon.is_none() && u.tertiary_weapon.is_none() {
                return Ok(AttackMachineResult::Failure);
            }
            if u.max_shots_to_fire == 0 {
                return Ok(AttackMachineResult::Failure);
            }
        }
        {
            let Some(v) = self.objects.get(&victim_id) else {
                return Ok(AttackMachineResult::Success);
            };
            if !v.is_alive() || v.status.destroyed {
                return Ok(AttackMachineResult::Success);
            }
        }
        // C++ cannotPossiblyAttackObject condition → EXIT_MACHINE_WITH_FAILURE.
        if self.cannot_possibly_attack_object(unit_id, victim_id, false) {
            return Ok(AttackMachineResult::Failure);
        }
        // Re-evaluate weapon choice every frame (C++ AIAttackState::update).
        let _ = self.choose_best_weapon_for_target(unit_id, Some(victim_id), current_time);

        let retargeted = self.objects.get(&unit_id)
            .is_some_and(|unit| unit.target.is_some_and(|id| id != victim_id));
        let mut entered_attack = false;
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.note_attack_target_with_operation(
                victim_id,
                &mut self.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            u.set_status_attacking(true);
            entered_attack = !matches!(
                u.ai_state(),
                AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
            );
            if entered_attack {
                u.set_ai_state(
                    AIState::Attacking,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
        }
        {}

        let in_range = {
            let Some(u) = self.objects.get(&unit_id) else {
                return Ok(AttackMachineResult::Failure);
            };
            let Some(v) = self.objects.get(&victim_id) else {
                return Ok(AttackMachineResult::Success);
            };
            u.selected_weapon_slot().is_some_and(|slot| {
                u.is_within_attack_range_for_slot_with_solo_set(
                    slot,
                    v,
                    &self.solo_weapon_bonus_set,
                )
            })
        };
        // C++ outOfWeaponRangeObject condition (range + LOS, leech-aware).
        let out_of_wr = self.out_of_weapon_range_object(unit_id, victim_id);

        let sub = self
            .objects
            .get(&unit_id)
            .map(|u| u.attack_substate())
            .unwrap_or(crate::game_logic::AttackSubState::AimAtTarget);

        use crate::game_logic::AttackSubState;
        Ok(match sub {
            AttackSubState::AimAtTarget => {
                // C++ AIM conditions: outOfWeaponRangeObject OR wantToSquishTarget → CHASE.
                if out_of_wr || self.want_to_squish_target(unit_id, victim_id) {
                    if let Some(u) = self.objects.get_mut(&unit_id) {
                        u.status.is_aiming_weapon = false;
                        u.sync_weapon_model_conditions_from_status();
                    }
                    if !self.enter_attack_pursuit(unit_id, victim_id, logic_frame) {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.set_attack_substate(AttackSubState::ApproachTarget);
                        }
                        self.attack_approach_compute_path(unit_id, Some(victim_id), None)?;
                    }
                    return Ok(AttackMachineResult::Continue);
                }
                match self.attack_aim_at_target_update_with_effects(
                    unit_id,
                    victim_id,
                    max_turn_rad,
                    presentation_effects,
                )? {
                    AttackAimResult::Success => {
                        // C++ rechecks the mood after approaching, before firing.
                        if !self.mood_allows_attack(unit_id) {
                            return Ok(AttackMachineResult::Failure);
                        }
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.set_attack_substate(AttackSubState::FireWeapon);
                            u.status.is_aiming_weapon = false;
                        }
                        // C++ AIAttackFireWeaponState::onEnter: publish only at
                        // the firing transition, and keep an existing valid target.
                        if self.team_wants_common_attack(unit_id)
                            && self.host_team_common_target(unit_id).is_none()
                        {
                            self.set_host_team_common_target(unit_id, Some(victim_id));
                        }
                        let _ = self.attack_fire_weapon_enter(unit_id);
                    }
                    AttackAimResult::Continue => {}
                    AttackAimResult::Failure => return Ok(AttackMachineResult::Failure),
                }
                AttackMachineResult::Continue
            }
            AttackSubState::FireWeapon => {
                // C++ FIRE conditions: outOfWeaponRangeObject OR wantToSquishTarget → CHASE.
                if out_of_wr || self.want_to_squish_target(unit_id, victim_id) {
                    if let Some(u) = self.objects.get_mut(&unit_id) {
                        u.status.is_firing_weapon = false;
                        u.sync_weapon_model_conditions_from_status();
                    }
                    if !self.enter_attack_pursuit(unit_id, victim_id, logic_frame) {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.set_attack_substate(AttackSubState::ApproachTarget);
                        }
                        self.attack_approach_compute_path(unit_id, Some(victim_id), None)?;
                    }
                    return Ok(AttackMachineResult::Continue);
                }
                let continuation = self.objects.get(&unit_id).and_then(|attacker| {
                    let victim = self.objects.get(&victim_id)?;
                    let position = attacker
                        .unit_ai_runtime
                        .machine()
                        .attack_original_victim_pos?;
                    let slot = attacker.selected_weapon_slot()?;
                    let range = attacker.selected_native_weapon_rule(slot).map_or_else(
                        || {
                            attacker
                                .weapon_name_for_slot(slot)
                                .map_or(0.0, |name| self.receiving_continue_attack_range(name))
                        },
                        |weapon| weapon.continue_attack_range.max(0.0),
                    );
                    Some((
                        position,
                        range,
                        std::sync::Arc::downgrade(&attacker.visual_draw_identity_token),
                        std::sync::Arc::downgrade(&victim.visual_draw_identity_token),
                        self.visual_world_epoch,
                    ))
                });
                let fire = self.attack_fire_weapon_update_checked_with_effects(
                    unit_id,
                    victim_id,
                    current_time,
                    presentation_effects,
                )?;
                if matches!(fire, AttackFireResult::Success) {
                    if let Some((position, range, attacker_birth, victim_birth, epoch)) =
                        continuation
                    {
                        let original_attacker = self.visual_world_epoch == epoch
                            && self.objects.get(&unit_id).is_some_and(|object| {
                                std::sync::Weak::ptr_eq(
                                    &attacker_birth,
                                    &std::sync::Arc::downgrade(&object.visual_draw_identity_token),
                                )
                            });
                        let ended_victim = self.objects.get(&victim_id).is_some_and(|object| {
                            std::sync::Weak::ptr_eq(
                                &victim_birth,
                                &std::sync::Arc::downgrade(&object.visual_draw_identity_token),
                            ) && (object.status.destroyed
                                || object.status.effectively_dead
                                || (object.is_kind_of(KindOf::Mine) && object.status.masked))
                        });
                        if original_attacker && ended_victim && range > 0.0 {
                            if let Some((next_id, next_pos)) = self
                                .find_continue_attack_target(unit_id, victim_id, position, range)
                            {
                                if let Some(attacker) = self.objects.get_mut(&unit_id) {
                                    attacker.target = Some(next_id);
                                    attacker
                                        .unit_ai_runtime
                                        .set_machine_goal_object(Some((next_id, next_pos)));
                                }
                            }
                        }
                    }
                }
                match fire {
                    AttackFireResult::Continue => {
                        // PRE_ATTACK wind-up — stay in FIRE.
                    }
                    AttackFireResult::Success | AttackFireResult::Failure => {
                        // C++ both edges return to AIM_AT_TARGET.
                        self.attack_fire_weapon_exit(unit_id);
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.set_attack_substate(AttackSubState::AimAtTarget);
                        }
                        let _ = self.attack_aim_at_target_enter_with_effects(
                            unit_id,
                            presentation_effects,
                        )?;
                    }
                }
                AttackMachineResult::Continue
            }
            AttackSubState::ApproachTarget => {
                // AIStates.cpp:2670-2686. Entering aim behind cover would
                // reject the same shot next tick and restart the turn.
                if in_range && !out_of_wr {
                    if let Some(u) = self.objects.get_mut(&unit_id) {
                        u.set_attack_substate(AttackSubState::AimAtTarget);
                        u.set_status_moving(false);
                    }
                    let _ = self
                        .attack_aim_at_target_enter_with_effects(unit_id, presentation_effects)?;
                    return Ok(AttackMachineResult::Continue);
                }
                if self.enter_attack_pursuit(unit_id, victim_id, logic_frame) {
                    return Ok(AttackMachineResult::Continue);
                }
                self.attack_approach_compute_path(unit_id, Some(victim_id), None)?;
                if let Some(u) = self.objects.get_mut(&unit_id) {
                    // computePath owns the timer. A throttled tick must not restart it.
                    u.set_status_moving(true);
                }
                AttackMachineResult::Continue
            }
            AttackSubState::ChaseTarget => {
                let pursuing = if retargeted {
                    self.enter_attack_pursuit(unit_id, victim_id, logic_frame)
                } else {
                    self.update_attack_pursuit_path(unit_id, victim_id, logic_frame)
                };
                // Both pursue exits enter approach (AIStates.cpp:333-344).
                if !pursuing {
                    if let Some(u) = self.objects.get_mut(&unit_id) {
                        u.desired_speed = 999_999.0;
                    }
                    if in_range && !out_of_wr {
                        // Approach::onEnter succeeds immediately with a clear shot.
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.set_attack_substate(AttackSubState::AimAtTarget);
                            u.set_status_moving(false);
                        }
                        self.attack_aim_at_target_enter_with_effects(unit_id, presentation_effects)?;
                        return Ok(AttackMachineResult::Continue);
                    }
                    if let Some(u) = self.objects.get_mut(&unit_id) {
                        u.set_attack_substate(AttackSubState::ApproachTarget);
                        u.set_prev_victim_pos(None);
                        u.set_approach_timestamp(
                            self.frame.wrapping_sub(crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL),
                        );
                    }
                    self.attack_approach_compute_path(unit_id, Some(victim_id), None)?;
                    return Ok(AttackMachineResult::Continue);
                }
                // AIStates.cpp:3039-3066. The turret aims independently while
                // the locomotor follows the target at the requested speed.
                let (can_crush, aim, force_attack, desired_speed) = {
                    use game_engine::common::game_common::Relationship;
                    let Some(victim) = self.objects.get(&victim_id) else {
                        return Ok(AttackMachineResult::Success);
                    };
                    let Some(attacker) = self.objects.get(&unit_id) else {
                        return Ok(AttackMachineResult::Failure);
                    };
                    let is_ally =
                        self.object_relationship(attacker, victim) == Relationship::Allies;
                    let can_crush = attacker.can_crush_or_squish(victim, is_ally);
                    let blocked = crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(attacker)
                        && !victim.is_significantly_above_terrain()
                        && self.attack_view_blocked(unit_id, Some(victim_id), victim.get_position());
                    let aim = in_range && !blocked;
                    let speed = if aim && !can_crush {
                        let Some((slot, weapon)) = attacker.selected_weapon_slot()
                            .and_then(|slot| attacker.weapon_slot(slot).map(|weapon| (slot, weapon)))
                        else {
                            return Ok(AttackMachineResult::Failure);
                        };
                        let range = attacker.attack_range_for_slot_with_solo_set(
                            slot, weapon.range, &self.solo_weapon_bonus_set,
                        );
                        let inside_goal = crate::game_logic::weapon_bootstrap::is_goal_pos_within_attack_range(
                            attacker.get_position(),
                            victim.get_position(),
                            range,
                            weapon.min_range,
                            attacker.geometry_info().bounding_circle_radius(),
                            victim.geometry_info().bounding_circle_radius(),
                        );
                        victim.forward_speed_2d() * if inside_goal { 0.95 } else { 1.0 }
                    } else {
                        999_999.0
                    };
                    (can_crush, aim, attacker.force_attack, speed)
                };
                if aim {
                    self.set_turret_target_object(unit_id, Some(victim_id), force_attack);
                }
                // C++ AIStates.cpp:3058-3060: canCrushOrSquish → FAST_AS_POSSIBLE
                // so tanks run over fleeing infantry instead of pacing at victim*0.95.
                if can_crush {
                    if let Some(attacker) = self.objects.get_mut(&unit_id) {
                        attacker.group_speed_factor = 1.0;
                        attacker.bump_speed_limit = 999_999.0;
                    }
                }
                if let Some(u) = self.objects.get_mut(&unit_id) {
                    u.desired_speed = desired_speed;
                    u.set_status_moving(true);
                }
                AttackMachineResult::Continue
            }
        })
    }
}
