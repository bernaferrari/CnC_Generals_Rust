//! Installed-actor StateMachine::clear and base Idle admission.
use super::*;
use crate::game_logic::{AIState, GameLogic, GuardChasePhase, ObjectId};
use generals_sim::{GameLogicError, GameLogicResult};
use glam::Vec3;

#[derive(PartialEq, Eq)]
enum ChildIdleOrigin {
    External,
    StateResult,
}

impl GameLogic {
    pub(crate) fn clear_base_ai_machine_owned(
        &mut self,
        id: ObjectId,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some(unit) = self.objects.get(&id) else {
            return Ok(false);
        };
        if unit.unit_ai_runtime.machine_locked() {
            return Ok(false);
        }
        let birth = std::sync::Arc::clone(&unit.display.visual_draw_identity_token);
        let control = unit.capture_base_ai_continuation();
        // A Guard Return is a real nested internal-move state, not another root.
        let guard_return = control.parent_state().is_none()
            && matches!(
                unit.unit_ai_runtime.guard_phase(),
                Some(generals_sim::object::ai::GuardPhase::Return { .. })
            );
        let mut states = vec![control.ai_state];
        if let Some(parent) = control.parent_state() {
            states.push(parent);
        }
        for state in states {
            let retaliate_phase = (state == AIState::GuardRetaliating)
                .then(|| self.objects.get(&id).map(|unit| unit.guard_chase_phase()))
                .flatten();
            let retaliate_attack = retaliate_phase.is_some_and(|phase| {
                matches!(
                    phase,
                    GuardChasePhase::Inner
                        | GuardChasePhase::Outer
                        | GuardChasePhase::RetaliateAggressor
                )
            });
            if matches!(state, AIState::Attacking | AIState::AttackingGround) || retaliate_attack {
                self.drop_jet_targeters_on_attack_exit(id);
            }
            if crate::game_logic::host_supply_gather::is_live_dock_ai_state(&state) {
                self.cancel_dock_reservation(id);
            }
            let attack_move_idle = if state == AIState::AttackMoving {
                Some((
                    self.timing.logic_random.next_int(0, 60) as u16,
                    self.definitions.map_definitions.ai_definitions.data().force_idle_frames_count,
                ))
            } else {
                None
            };
            let unit = self
                .objects
                .get_mut(&id)
                .filter(|u| std::sync::Arc::ptr_eq(&u.display.visual_draw_identity_token, &birth))
                .ok_or_else(|| {
                    GameLogicError::Configuration(
                        "AI clear lost its receiving actor during state exit".into(),
                    )
                })?;
            if state == AIState::Dead {
                // AIDeadState::onExit clears DYING only; it does not restore
                // firing or movement model conditions.
                unit.exit_ai_dead_model_condition();
            }
            if let Some((offset, delay)) = attack_move_idle {
                // AIAttackMoveToState::onExit first resets its child to Idle.
                unit.unit_ai_runtime
                    .record_idle_entry_body(self.timing.frame, offset);
                unit.orders.next_mood_check_time = self.timing.frame.wrapping_add(delay);
                unit.orders.randomly_offset_mood_check = true;
            }
            if state == AIState::Panic {
                unit.exit_base_ai_panic_owned();
            }
            if matches!(
                state,
                AIState::Moving
                    | AIState::Panic
                    | AIState::AttackMoving
                    | AIState::JetReturningForLanding
                    | AIState::JetReturnToDeadAirfield
            ) || (state == AIState::Patrolling
                && control.parent_state() != Some(AIState::Hunting))
                || (guard_return
                    && matches!(
                        state,
                        AIState::GuardingArea | AIState::GuardingObject | AIState::GuardRetaliating
                    ))
            {
                let goal = if guard_return {
                    match unit.unit_ai_runtime.guard_phase() {
                        Some(generals_sim::object::ai::GuardPhase::Return {
                            goal,
                        }) => Some(goal),
                        _ => control.normal_move_goal,
                    }
                } else {
                    control.normal_move_goal
                };
                unit.exit_base_ai_move_at_goal_owned(
                    goal,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                if state == AIState::Moving {
                    // AIFollowWaypointPathExactState::onExit publishes its admitted
                    // start when clear() leaves the path; ordinary Follow drops it.
                    unit.clear_pending_waypoint_labels();
                }
            }
            if matches!(state, AIState::Attacking | AIState::AttackingGround) || retaliate_attack {
                unit.exit_base_ai_attack_owned();
            }
            if matches!(state, AIState::GuardingArea | AIState::GuardingObject) {
                unit.exit_base_ai_guard_owned();
            }
            if state == AIState::GuardRetaliating {
                unit.set_guard_retaliate_victim(None);
                unit.set_guard_retaliate_anchor(None);
                unit.clear_guard_chase();
            }
            if state == AIState::Hunting {
                unit.unit_ai_runtime.clear_hunt();
                unit.release_weapon_lock(
                    crate::game_logic::object::WeaponLockType::LockedTemporarily,
                );
            }
            if crate::game_logic::host_supply_gather::is_live_dock_ai_state(&state) {
                unit.motion.collision.can_path_through_units = false;
                unit.motion.blocking.ignored_obstacle_id = None;
            }
            // Inner and AttackAggressor clear the Team target after the child exits.
            if retaliate_phase.is_some_and(|phase| {
                matches!(
                    phase,
                    GuardChasePhase::Inner | GuardChasePhase::RetaliateAggressor
                )
            }) {
                self.set_host_team_common_target(id, None);
            }
            if state == AIState::GuardRetaliating {
                self.objects
                    .get_mut(&id)
                    .filter(|u| std::sync::Arc::ptr_eq(&u.display.visual_draw_identity_token, &birth))
                    .ok_or_else(|| {
                        GameLogicError::Configuration(
                            "AI clear lost its receiving actor after retaliation exit".into(),
                        )
                    })?
                    .exit_base_ai_guard_owned();
            }
            // AIFaceState::onExit is empty. Do not clear independent locomotor state.
        }
        let unit = self
            .objects
            .get_mut(&id)
            .filter(|u| std::sync::Arc::ptr_eq(&u.display.visual_draw_identity_token, &birth))
            .ok_or_else(|| {
                GameLogicError::Configuration(
                    "AI clear lost its receiving actor before commit".into(),
                )
            })?;
        unit.clear_base_ai_control_after_exit();
        Ok(true)
    }
    /// C++ AIUpdateInterface::update observes m_isAiDead after the provider's
    /// update, clears the retained machine, enters AI_DEAD, and locks it.
    /// The caller runs this after the receiving object's death callbacks.
    pub(crate) fn enter_base_ai_dead_owned(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some((pending, current, birth)) = self.objects.get(&id).map(|unit| {
            (
                unit.ai_death_pending(),
                unit.unit_ai_runtime.current_leaf_state(),
                std::sync::Arc::clone(&unit.display.visual_draw_identity_token),
            )
        }) else {
            return Ok(false);
        };
        if !pending || current == AIState::Dead {
            return Ok(false);
        }
        if !self.clear_base_ai_machine_owned(id, effects)? {
            return Ok(false);
        }
        let unit = self
            .objects
            .get_mut(&id)
            .filter(|unit| std::sync::Arc::ptr_eq(&unit.display.visual_draw_identity_token, &birth))
            .ok_or_else(|| {
                GameLogicError::Configuration(
                    "AI_DEAD lost its receiving actor before commit".into(),
                )
            })?;
        // AttackMove's onExit has already consumed its authored child Idle RNG
        // draw during clear; the dead root has no deferred Idle initialization.
        unit.unit_ai_runtime.consume_idle_initialization();
        unit.set_ai_state(
            AIState::Dead,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        unit.unit_ai_runtime.lock_machine();
        unit.refresh_model_condition_bits();
        self.notify_script_object_count_changed(effects.script_interpreter())?;
        Ok(true)
    }

    /// C++ AIDeadState::update runs on frames after state entry. Its onEnter
    /// deliberately leaves velocity unchanged for the current locomotor pass.
    pub(crate) fn update_base_ai_dead_owned(&mut self, id: ObjectId) {
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        unit.set_locomotor_goal_none();
        unit.status.effectively_dead = true;
        if unit.is_kind_of(crate::game_logic::KindOf::Infantry) {
            let velocity = unit.velocity_magnitude();
            unit.scrub_velocity_2d(velocity * 0.8);
        }
    }

    pub(crate) fn enter_base_ai_idle_owned(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if !self.clear_base_ai_machine_owned(id, effects)? {
            return Ok(false);
        }
        if !self.commit_base_ai_idle_entry_owned(id) {
            return Err(GameLogicError::Configuration(
                "Idle entry lost its receiving actor".into(),
            ));
        }
        Ok(true)
    }

    /// C++ `AIUpdateInterface::onObjectCreated` initializes the selected
    /// provider's default state machine after Object has an ID and team
    /// defaults, but before later create callbacks can observe it.  The
    /// receiving template chooses the first authored AI provider by ordinal;
    /// do not infer this from kind, object name, or a synthesized fallback.
    pub(crate) fn initialize_base_ai_on_object_created_owned(
        &mut self,
        id: ObjectId,
    ) -> GameLogicResult<bool> {
        let Some((provider, can_update_ai, current, initialized)) =
            self.objects.get(&id).map(|unit| {
                (
                    unit.thing()
                        .template
                        .draw.receiving_client_template
                        .as_ref()
                        .and_then(|template| template.receiving_ai_identity()),
                    unit.has_ai_update_interface(),
                    unit.unit_ai_runtime.current_leaf_state(),
                    unit.unit_ai_runtime.machine().idle_initialized,
                )
            })
        else {
            return Ok(false);
        };
        let Some(provider) = provider.filter(|_| can_update_ai) else {
            return Ok(false);
        };

        // AIUpdateInterface::makeStateMachine()->initDefaultState() enters
        // AI_IDLE for the base machine. Specialized providers also retain
        // this default base state; their derived phases live in their own
        // module continuation. Do not consume RNG or overwrite a machine
        // already initialized by an earlier admitted provider.
        if current != AIState::Idle || initialized {
            return Ok(false);
        }

        let offset = self.timing.logic_random.next_int(0, 60) as u16;
        let mood_delay = self.definitions.map_definitions.ai_definitions.data().force_idle_frames_count;
        let frame = self.timing.frame;
        let Some(unit) = self.objects.get_mut(&id) else {
            return Ok(false);
        };
        let still_selected = unit
            .thing()
            .template
            .draw.receiving_client_template
            .as_ref()
            .and_then(|template| template.receiving_ai_identity())
            .as_ref()
            == Some(&provider);
        if !still_selected || !unit.has_ai_update_interface() {
            return Err(GameLogicError::Configuration(
                "selected AI provider changed during Object creation".into(),
            ));
        }
        unit.enter_base_ai_idle_control(frame, offset);
        if unit.work.dozer_tasks.primary.control.initialized {
            // DozerPrimaryIdleState::onEnter arms mine clearing as the
            // receiving derived machine enters its initial Idle state.
            unit.set_weapon_condition_at_frame(8, true, frame);
        }
        unit.orders.next_mood_check_time = frame.wrapping_add(mood_delay);
        unit.orders.randomly_offset_mood_check = true;
        Ok(true)
    }
    fn commit_base_ai_idle_entry_owned(&mut self, id: ObjectId) -> bool {
        if !self.objects.contains_key(&id) {
            return false;
        }
        let offset = self.timing.logic_random.next_int(0, 60) as u16;
        let mood_delay = self.definitions.map_definitions.ai_definitions.data().force_idle_frames_count;
        let unit = self
            .objects
            .get_mut(&id)
            .expect("no callbacks during Idle entry");
        unit.enter_base_ai_idle_control(self.timing.frame, offset);
        unit.orders.next_mood_check_time = self.timing.frame.wrapping_add(mood_delay);
        unit.orders.randomly_offset_mood_check = true;
        true
    }

    /// Enter a nested machine's child Idle body while retaining its parent and
    /// parent goals. C++ child `setState(AI_IDLE)` is synchronous and does not
    /// clear or re-enter the containing machine.
    pub(crate) fn enter_ai_idle_child_owned(&mut self, id: ObjectId) -> bool {
        self.enter_ai_idle_child_with_origin(id, ChildIdleOrigin::External)
    }

    /// A child machine's result does not pass through the outer lock.
    pub(crate) fn enter_ai_idle_child_from_result_owned(&mut self, id: ObjectId) -> bool {
        self.enter_ai_idle_child_with_origin(id, ChildIdleOrigin::StateResult)
    }

    fn enter_ai_idle_child_with_origin(&mut self, id: ObjectId, origin: ChildIdleOrigin) -> bool {
        let Some(unit) = self.objects.get(&id) else {
            return false;
        };
        if (origin == ChildIdleOrigin::External && unit.unit_ai_runtime.machine_locked())
            || unit.unit_ai_runtime.parent_state().is_none()
        {
            return false;
        }
        let birth = std::sync::Arc::clone(&unit.display.visual_draw_identity_token);
        let offset = self.timing.logic_random.next_int(0, 60) as u16;
        let delay = self.definitions.map_definitions.ai_definitions.data().force_idle_frames_count;
        let Some(unit) = self
            .objects
            .get_mut(&id)
            .filter(|unit| std::sync::Arc::ptr_eq(&unit.display.visual_draw_identity_token, &birth))
        else {
            return false;
        };
        if !unit.unit_ai_runtime.set_current_child_state(AIState::Idle) {
            return false;
        }
        unit.unit_ai_runtime
            .record_idle_entry_body(self.timing.frame, offset);
        unit.orders.next_mood_check_time = self.timing.frame.wrapping_add(delay);
        unit.orders.randomly_offset_mood_check = true;
        true
    }

    pub(crate) fn enter_attack_move_idle_child_owned(&mut self, id: ObjectId) -> bool {
        let Some(unit) = self.objects.get(&id) else {
            return false;
        };
        if unit.unit_ai_runtime.machine_locked()
            || unit.unit_ai_runtime.root_state() != AIState::AttackMoving
        {
            return false;
        }
        let needs_parent = unit.unit_ai_runtime.parent_state().is_none();
        if needs_parent {
            let Some(unit) = self.objects.get_mut(&id) else {
                return false;
            };
            if !unit.unit_ai_runtime.enter_child(AIState::Idle) {
                return false;
            }
        }
        self.enter_ai_idle_child_owned(id)
    }

    /// Complete an AttackMove child attack at the child machine's observation
    /// point. The AttackMove root, authored move goal, and path body survive;
    /// C++ returns the nested machine to Idle and immediately resumes its move.
    pub(crate) fn complete_attack_move_child_attack_owned(
        &mut self,
        id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(unit) = self.objects.get(&id) else {
            return Ok(false);
        };
        if unit.unit_ai_runtime.root_state() != AIState::AttackMoving
            || unit.unit_ai_runtime.parent_state() != Some(AIState::AttackMoving)
            || unit.unit_ai_runtime.current_leaf_state() != AIState::Attacking
        {
            return Ok(false);
        }
        let birth = std::sync::Arc::clone(&unit.display.visual_draw_identity_token);
        let move_goal = unit.unit_ai_runtime.attack_move_goal();
        let target = unit.targeting.target;
        self.attack_state_exit(id);
        if let Some(target) = target {
            self.remove_self_as_jet_targeter_from_current_victim(id);
            let _ = target;
        }
        let command_source = self
            .objects
            .get(&id)
            .and_then(|unit| unit.orders.attack_move_command_src);
        let Some(unit) = self
            .objects
            .get_mut(&id)
            .filter(|unit| std::sync::Arc::ptr_eq(&unit.display.visual_draw_identity_token, &birth))
        else {
            return Err(generals_sim::GameLogicError::Configuration(
                "AttackMove child exit lost its receiving actor".into(),
            ));
        };
        unit.targeting.target = None;
        unit.targeting.target_location = None;
        unit.set_turret_target_object(None, false);
        unit.unit_ai_runtime.set_machine_goal_object(None);
        unit.set_physical_velocity(Vec3::ZERO);
        unit.set_status_moving(false);
        unit.set_locomotor_goal_none();
        if !self.enter_ai_idle_child_from_result_owned(id) {
            return Err(generals_sim::GameLogicError::Configuration(
                "AttackMove child could not re-enter Idle".into(),
            ));
        }
        if let (Some(source), Some(unit)) = (command_source, self.objects.get_mut(&id)) {
            if std::sync::Arc::ptr_eq(&unit.display.visual_draw_identity_token, &birth) {
                unit.orders.last_command_source = source;
            }
        }
        if let Some(goal) = move_goal {
            let _ = self.assign_unit_path(id, goal, &[]);
        }
        if !self
            .objects
            .get(&id)
            .is_some_and(|unit| std::sync::Arc::ptr_eq(&unit.display.visual_draw_identity_token, &birth))
        {
            return Err(generals_sim::GameLogicError::Configuration(
                "AttackMove child resume lost its receiving actor".into(),
            ));
        }
        Ok(true)
    }
    pub(crate) fn enter_base_ai_idle_after_dead_return_owned(&mut self, id: ObjectId) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        unit.exit_base_ai_move_owned(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.clear_base_ai_control_after_exit();
        unit.aircraft.jet_ai.circling_airfield_search = Default::default();
        self.commit_base_ai_idle_entry_owned(id)
    }

    pub(crate) fn enter_jet_dead_airfield_return_owned(&mut self, id: ObjectId) -> bool {
        let Some(unit) = self.objects.get_mut(&id) else {
            return false;
        };
        // Failed resolution already clears a missing PP; a full live PP
        // retains its producer exactly as ReturningForLanding::onEnter.
        unit.capture_jet_producer_location(None);
        let goal = unit
            .jet_producer_location_vec()
            .expect("producer location captured above");
        unit.enter_jet_return_control(
            true,
            Some(goal),
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        self.assign_unit_path(id, goal, &[])
    }

    pub(crate) fn clear_base_ai_for_jet_return_owned(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if !self.clear_base_ai_machine_owned(id, effects)? {
            return Ok(false);
        }
        let unit = self.objects.get_mut(&id).ok_or_else(|| {
            GameLogicError::Configuration("Jet return lost its receiving actor".into())
        })?;
        unit.orders.last_command_source = crate::game_logic::HUNT_CMD_FROM_AI;
        let birth = std::sync::Arc::clone(&unit.display.visual_draw_identity_token);
        unit.aircraft.flights.return_to_base_requested = true;
        unit.enter_jet_return_control(
            false,
            None,
            self.timing.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        if !self.try_return_to_base_rearm_with_effects(id, effects) {
            // State::friend_checkForTransitions consumes onEnter failure NOW.
            if !self.enter_jet_dead_airfield_return_owned(id) {
                return Err(GameLogicError::Configuration(
                    "Jet dead-airfield return could not enter its source move".into(),
                ));
            }
        }
        if !self
            .objects
            .get(&id)
            .is_some_and(|u| std::sync::Arc::ptr_eq(&u.display.visual_draw_identity_token, &birth))
        {
            return Err(GameLogicError::Configuration(
                "Jet return lost its receiving actor during landing entry".into(),
            ));
        }
        Ok(true)
    }
}
