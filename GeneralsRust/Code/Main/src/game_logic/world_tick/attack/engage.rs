//! The one attack routine. Every unit with a target takes one step a tick:
//! check the target, close in, aim, fire. Player orders, hunts, attack-moves
//! and guards all come through here, so they all fight the same way.
//!
//! `AttackSubState` only remembers between ticks what the legs are doing. A gun
//! on a turning turret is laid and fired by its turret (`turret_state.rs`).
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
        // AI command (not player click).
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
                if u.armament.weapon.is_none() && u.armament.secondary_weapon.is_none() && u.armament.tertiary_weapon.is_none()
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
            // C++ AIAttackState::chooseWeapon (PreferMostDamage).
            let t = self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;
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
                u.turrets.turret_ai.turret_mood_target = false;
                u.set_attack_substate(crate::game_logic::AttackSubState::AimAtTarget);
                if u.armament.firing.max_shots_to_fire == 0 {
                    u.armament.firing.max_shots_to_fire = -1;
                }
                u.note_attack_target_with_operation(
                    victim_id,
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                entered_attack = u.unit_ai_runtime.current_leaf_state() != AIState::Attacking;
                if entered_attack {
                    let mut audio =
                        crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events);
                    if u.unit_ai_runtime.can_enter_child() {
                        if !u.set_ai_child_state(AIState::Attacking, self.timing.frame, &mut audio) {
                            return Ok(AttackMachineResult::Failure);
                        }
                    } else {
                        u.set_ai_state(AIState::Attacking, self.timing.frame, &mut audio);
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

    /// C++ AIAttackState::onExit.
    pub fn attack_state_exit(&mut self, unit_id: ObjectId) {
        self.attack_aim_at_target_exit(unit_id);
        self.attack_fire_weapon_exit(unit_id);
        let ignored = self
            .objects
            .get(&unit_id)
            .and_then(|u| u.motion.blocking.ignored_obstacle_id);
        let drop_ignore = ignored.is_some_and(|id| {
            self.objects
                .get(&id)
                .is_none_or(|o| !o.is_alive() || o.status.destroyed)
        });
        if let Some(u) = self.objects.get_mut(&unit_id) {
            if u.attack_substate() == crate::game_logic::AttackSubState::ChaseTarget {
                u.motion.locomotor.desired_speed = 999_999.0;
            }
            u.unit_ai_runtime.clear_attack_original_victim_pos();
            u.release_weapon_lock(WeaponLockType::LockedTemporarily);
            u.set_status_attacking(false);
            u.status.is_aiming_weapon = false;
            u.status.is_firing_weapon = false;
            u.set_attack_substate(crate::game_logic::AttackSubState::AimAtTarget);
            u.sync_weapon_model_conditions_from_status();
            if drop_ignore {
                u.motion.blocking.ignored_obstacle_id = None;
            }
        }
    }

    /// One step of one unit against one target.
    pub(in super::super) fn engage_target(
        &mut self,
        id: ObjectId,
        victim: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let now = self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;
        match self.engage_step(id, victim, now, effects)? {
            AttackMachineResult::Continue => Ok(()),
            AttackMachineResult::Success | AttackMachineResult::Failure => self.leave_attack(id, effects),
        }
    }

    pub(crate) fn engage_step(
        &mut self,
        id: ObjectId,
        victim_id: ObjectId,
        now: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackMachineResult> {
        use crate::game_logic::AttackSubState;
        use AttackMachineResult::{Continue, Failure, Success};

        let Some(unit) = self.objects.get(&id) else {
            return Ok(Failure);
        };
        // A restored retaliation follows its own nemesis, not a stale target.
        let retaliating = unit.ai_state() == AIState::GuardRetaliating;
        if retaliating && unit.guard_retaliate_victim() != Some(victim_id) {
            return Ok(Continue);
        }
        let armed = unit.armament.weapon.is_some() || unit.armament.secondary_weapon.is_some() || unit.armament.tertiary_weapon.is_some();
        if !unit.is_alive() || unit.status.under_construction || !armed || !unit.has_max_shots_remaining() {
            return Ok(Failure);
        }
        // Nothing left to drop: break off, and a jet flies home to rearm.
        if unit.is_out_of_ammo() && !unit.is_kind_of(crate::game_logic::KindOf::Projectile) {
            return Ok(Failure);
        }
        let force = unit.targeting.force_attack;
        let passing = self.rules.motion_rules.enhanced() && unit.fires_in_passing();
        let engaged = retaliating || passing || unit.unit_ai_runtime.current_leaf_state() == AIState::Attacking;

        if !self.objects.get(&victim_id).is_some_and(|victim| victim.is_alive() && !victim.status.destroyed) {
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.notify_jet_victim_is_dead(self.timing.frame);
            }
            return Ok(Success);
        }
        if self.cannot_possibly_attack_object(id, victim_id, force) {
            return Ok(Failure);
        }
        if !engaged {
            let entered = self.attack_state_enter_with_effects(id, victim_id, effects)?;
            if entered != Continue {
                return Ok(entered);
            }
        }
        self.choose_best_weapon_for_target(id, Some(victim_id), now);
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.note_attack_target_with_operation(
                victim_id,
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            unit.set_status_attacking(true);
        }

        let in_reach = !self.out_of_weapon_range_object(id, victim_id);
        if passing {
            // The hull has its orders. Its turret takes what comes past, and
            // looks for something else once that has fallen behind.
            if !in_reach {
                return Ok(Success);
            }
            self.set_turret_target_object(id, Some(victim_id), force);
            return Ok(Continue);
        }

        let legs = self.objects.get(&id).map(Object::attack_substate);
        if legs == Some(AttackSubState::ChaseTarget) {
            if self.update_attack_pursuit_path(id, victim_id, self.timing.frame) {
                return Ok(self.keep_up_with(id, victim_id));
            }
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.motion.locomotor.desired_speed = 999_999.0;
                unit.set_attack_substate(AttackSubState::ApproachTarget);
                unit.set_prev_victim_pos(None);
                unit.set_approach_timestamp(self.timing.frame.wrapping_sub(crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL));
            }
        }
        if !in_reach {
            return self.close_in(id, victim_id);
        }
        if self.want_to_squish_target(id, victim_id) && self.enter_attack_pursuit(id, victim_id, self.timing.frame) {
            return Ok(Continue);
        }
        self.stand_to_fire(id);
        // Unpack first: a gun that only works deployed cannot turn before.
        if !self.ensure_deploy_style_ready_to_fire(id) {
            return Ok(Continue);
        }
        self.aim_and_fire(id, victim_id, now, effects)
    }

    /// Out of reach or behind cover: get to where the shot is clear.
    fn close_in(
        &mut self,
        id: ObjectId,
        victim_id: ObjectId,
    ) -> generals_sim::GameLogicResult<AttackMachineResult> {
        let Some(unit) = self.objects.get_mut(&id) else {
            return Ok(AttackMachineResult::Failure);
        };
        if !unit.can_move() {
            // It cannot come any nearer. Better to look for another target.
            return Ok(AttackMachineResult::Failure);
        }
        unit.status.is_aiming_weapon = false;
        unit.status.is_firing_weapon = false;
        unit.sync_weapon_model_conditions_from_status();
        if !self.enter_attack_pursuit(id, victim_id, self.timing.frame) {
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.set_attack_substate(crate::game_logic::AttackSubState::ApproachTarget);
            }
            self.attack_approach_compute_path(id, Some(victim_id), None)?;
            if let Some(unit) = self.objects.get_mut(&id) {
                unit.set_status_moving(true);
            }
        }
        Ok(AttackMachineResult::Continue)
    }

    /// Match the pace of a fleeing target while the turret fires at it, or go
    /// flat out at one that can be run over (AIStates.cpp:3039-3066).
    fn keep_up_with(&mut self, id: ObjectId, victim_id: ObjectId) -> AttackMachineResult {
        use game_engine::common::game_common::Relationship;
        let (Some(unit), Some(victim)) = (self.objects.get(&id), self.objects.get(&victim_id)) else {
            return AttackMachineResult::Failure;
        };
        let Some((slot, weapon)) = unit
            .armament.selected_slot()
            .and_then(|slot| unit.armament.slot(slot).map(|weapon| (slot, weapon)))
        else {
            return AttackMachineResult::Failure;
        };
        let is_ally = self.object_relationship(unit, victim) == Relationship::Allies;
        let run_over = unit.can_crush_or_squish(victim, is_ally);
        let covered = crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(unit)
            && !victim.is_significantly_above_terrain()
            && self.attack_view_blocked(id, Some(victim_id), victim.get_position());
        let can_shoot = !covered
            && unit.is_within_attack_range_for_slot_with_solo_set(slot, victim, &self.rules.combat_rules.solo_weapon_bonus_set);
        let speed = if can_shoot && !run_over {
            let comfortable = crate::game_logic::weapon_bootstrap::is_goal_pos_within_attack_range(
                unit.get_position(),
                victim.get_position(),
                unit.attack_range_for_slot_with_solo_set(slot, weapon.range, &self.rules.combat_rules.solo_weapon_bonus_set),
                weapon.min_range,
                unit.geometry_info().bounding_circle_radius(),
                victim.geometry_info().bounding_circle_radius(),
            );
            victim.forward_speed_2d() * if comfortable { 0.95 } else { 1.0 }
        } else {
            999_999.0
        };
        let force = unit.targeting.force_attack;
        if can_shoot {
            self.set_turret_target_object(id, Some(victim_id), force);
        }
        if let Some(unit) = self.objects.get_mut(&id) {
            if run_over {
                unit.motion.locomotor.group_speed_factor = 1.0;
                unit.motion.blocking.bump_speed_limit = 999_999.0;
            }
            unit.motion.locomotor.desired_speed = speed;
            unit.set_status_moving(true);
        }
        AttackMachineResult::Continue
    }

    /// In reach with a clear view: stop here and take up the firing position.
    /// An attack-move keeps its route for when the fight is over.
    fn stand_to_fire(&mut self, id: ObjectId) {
        use crate::game_logic::AttackSubState;
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        if !matches!(unit.attack_substate(), AttackSubState::AimAtTarget | AttackSubState::FireWeapon) {
            unit.set_attack_substate(AttackSubState::AimAtTarget);
            unit.set_status_moving(false);
        }
        if unit.ai_state() == AIState::AttackMoving {
            return;
        }
        if unit.airborne_flier() {
            unit.motion.navigation.requested_destination = None;
        }
        if !unit.movement.path.is_empty() || unit.movement.velocity.x != 0.0 || unit.movement.velocity.z != 0.0 {
            unit.movement.clear_path();
            unit.movement.target_position = None;
            unit.scrub_velocity_2d(0.);
            unit.set_status_moving(false);
        }
    }

    /// Bring the gun to bear and fire as soon as it is loaded.
    fn aim_and_fire(
        &mut self,
        id: ObjectId,
        victim_id: ObjectId,
        now: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackMachineResult> {
        use crate::game_logic::AttackSubState;
        if !self.attack_aim_at_target_enter_with_effects(id, effects)? {
            return Ok(AttackMachineResult::Failure);
        }
        match self.attack_aim_at_target_update_with_effects(id, victim_id, HULL_TURN_PER_TICK, effects)? {
            AttackAimResult::Success => {}
            AttackAimResult::Continue => return Ok(AttackMachineResult::Continue),
            AttackAimResult::Failure => return Ok(AttackMachineResult::Failure),
        }
        // C++ looks at the mood again after the approach, before firing.
        if !self.mood_allows_attack(id) {
            return Ok(AttackMachineResult::Failure);
        }
        if !self.trigger_ready(id) {
            return Ok(AttackMachineResult::Continue);
        }
        if self.team_wants_common_attack(id) && self.host_team_common_target(id).is_none() {
            self.set_host_team_common_target(id, Some(victim_id));
        }
        self.attack_fire_weapon_enter(id);
        let next_after_kill = self.follow_on_search(id, victim_id);
        let fired = self.attack_fire_weapon_update_checked_with_effects(id, victim_id, now, effects)?;
        if fired == AttackFireResult::Success
            && let Some(search) = next_after_kill
        {
            self.take_next_target(id, victim_id, search);
        }
        let winding_up = fired == AttackFireResult::Continue;
        if !winding_up {
            self.attack_fire_weapon_exit(id);
        }
        if let Some(unit) = self.objects.get_mut(&id) {
            unit.set_attack_substate(if winding_up { AttackSubState::FireWeapon } else { AttackSubState::AimAtTarget });
        }
        Ok(AttackMachineResult::Continue)
    }

    /// The chosen weapon is loaded and past its delay between shots.
    pub(in super::super) fn trigger_ready(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|unit| {
            unit.armament.selected_slot().is_some_and(|slot| {
                let rate = self.receiving_weapon_bonus_fields_for_slot(unit, slot).2;
                unit.weapon_ready_vs_target_with_owned_rof(slot, self.timing.frame, rate)
            })
        })
    }

    /// ContinueAttackRange: what a shot must remember to find its next victim.
    fn follow_on_search(&self, id: ObjectId, victim_id: ObjectId) -> Option<FollowOnSearch> {
        let unit = self.objects.get(&id)?;
        let victim = self.objects.get(&victim_id)?;
        let slot = unit.armament.selected_slot()?;
        let range = unit.selected_native_weapon_rule(slot).map_or_else(
            || unit.weapon_name_for_slot(slot).map_or(0.0, |name| self.receiving_continue_attack_range(name)),
            |weapon| weapon.continue_attack_range.max(0.0),
        );
        (range > 0.0).then(|| FollowOnSearch {
            range,
            around: unit.unit_ai_runtime.machine().attack_original_victim_pos.unwrap_or(victim.get_position()),
            attacker: std::sync::Arc::downgrade(&unit.display.visual_draw_identity_token),
            victim: std::sync::Arc::downgrade(&victim.display.visual_draw_identity_token),
            epoch: self.view.visual_world_epoch,
        })
    }

    fn take_next_target(&mut self, id: ObjectId, victim_id: ObjectId, search: FollowOnSearch) {
        let same = |birth: &std::sync::Weak<()>, object: &Object| {
            std::sync::Weak::ptr_eq(birth, &std::sync::Arc::downgrade(&object.display.visual_draw_identity_token))
        };
        let shooter_stands = self.view.visual_world_epoch == search.epoch
            && self.objects.get(&id).is_some_and(|unit| same(&search.attacker, unit));
        let victim_done = self.objects.get(&victim_id).is_some_and(|victim| {
            same(&search.victim, victim)
                && (victim.status.destroyed
                    || victim.status.effectively_dead
                    || (victim.is_kind_of(KindOf::Mine) && victim.status.masked))
        });
        if shooter_stands
            && victim_done
            && let Some((next, position)) = self.find_continue_attack_target(id, victim_id, search.around, search.range)
            && let Some(unit) = self.objects.get_mut(&id)
        {
            unit.targeting.target = Some(next);
            unit.unit_ai_runtime.set_machine_goal_object(Some((next, position)));
        }
    }

    /// The fight is over: go back to whatever the unit was doing before it.
    fn leave_attack(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(unit) = self.objects.get(&id) else {
            return Ok(());
        };
        let lost = |what: &str| Err(generals_sim::GameLogicError::Configuration(what.into()));
        let parent = unit.unit_ai_runtime.parent_state();
        if unit.unit_ai_runtime.current_leaf_state() != AIState::Attacking {
            // It fired in passing, and carries on with its order.
            self.stop_attack_decision_aware(id);
            self.set_turret_target_object(id, None, false);
            return Ok(());
        }
        if unit.unit_ai_runtime.root_state() == AIState::AttackMoving && parent == Some(AIState::AttackMoving) {
            self.complete_attack_move_child_attack_owned(id)?;
            return Ok(());
        }
        if matches!(parent, Some(AIState::GuardingArea | AIState::GuardingObject)) {
            // Guard owns its attack child and performs its own return.
            self.end_guard_chase_attack(id);
            return Ok(());
        }
        self.attack_state_exit(id);
        self.stop_attack_decision_aware(id);
        match parent {
            Some(AIState::Hunting) if !self.enter_ai_idle_child_from_result_owned(id) => {
                lost("a finished hunt attack could not return to its Idle child")
            }
            Some(AIState::Hunting) => Ok(()),
            Some(_) if !self.enter_ai_idle_child_owned(id) => {
                lost("a finished attack could not return to its parent's Idle child")
            }
            Some(_) => Ok(()),
            None if !self.set_ai_state_decision_aware_with_effects(id, AIState::Idle, effects)? => {
                lost("a finished attack lost its unit before Idle")
            }
            None => Ok(()),
        }
    }
}

/// A standing hull swings round at up to ten radians a second.
pub(in super::super) const HULL_TURN_PER_TICK: f32 = 0.35;

struct FollowOnSearch {
    range: f32,
    around: Vec3,
    attacker: std::sync::Weak<()>,
    victim: std::sync::Weak<()>,
    epoch: u64,
}
