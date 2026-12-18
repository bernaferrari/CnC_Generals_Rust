//! Host tick `impl GameLogic` — `attack`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

/// C++ TurretAIAimTurretState REL_THRESH (~2°).
const TURRET_REL_THRESH_RAD: f32 = 0.035;
/// C++ TurretAI::updateTurretAI ENABLE_SWEEP_FRAME_COUNT.
const ENABLE_SWEEP_FRAME_COUNT: u32 = 3;
/// C++ TurretAIData default Min/MaxIdleScanInterval.
const DEFAULT_IDLE_SCAN_INTERVAL: u32 = 9_999_999;

use crate::game_logic::object::turret_runtime::{
    HostTurretExtra, HostTurretTargetKind, seed_host_turret_extra,
};

fn host_template_is_bridge(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("bridge") && !n.contains("tower") && !n.contains("scaffold")
}

fn nearer_bridge_attack_point(from: glam::Vec3, victim_pos: glam::Vec3, span: f32) -> glam::Vec3 {
    let half = span.max(20.0);
    let a = glam::Vec3::new(victim_pos.x - half, victim_pos.y, victim_pos.z);
    let b = glam::Vec3::new(victim_pos.x + half, victim_pos.y, victim_pos.z);
    if from.distance_squared(a) <= from.distance_squared(b) {
        a
    } else {
        b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PursuitPathCheck {
    Exit,
    Wait,
    Unchanged,
    Repath,
}

// AIStates.cpp:2815-2854. Only a due check consumes the ten-frame interval.
fn pursuit_path_check(
    stuck: bool,
    waiting: bool,
    path_empty: bool,
    frame: u32,
    timestamp: u32,
    source: glam::Vec3,
    previous: Option<glam::Vec3>,
    target: glam::Vec3,
) -> PursuitPathCheck {
    if stuck {
        return PursuitPathCheck::Exit;
    }
    if waiting {
        return PursuitPathCheck::Wait;
    }
    if !path_empty {
        if frame.wrapping_sub(timestamp) < crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL {
            return PursuitPathCheck::Wait;
        }
        if previous.is_some_and(|pos| crate::game_logic::is_same_position_residual(source, pos, target)) {
            return PursuitPathCheck::Unchanged;
        }
    }
    PursuitPathCheck::Repath
}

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

    /// C++ canPursue residual for AttackStateMachine CHASE vs APPROACH.

    /// C++ outOfWeaponRangeObject state condition residual.
    ///
    /// True when view is LOS-blocked or target is outside attack range
    /// (unless leech-range is active).
    pub fn out_of_weapon_range_object(&self, unit_id: ObjectId, victim_id: ObjectId) -> bool {
        self.out_of_weapon_range_object_with_optional_solo_set(
            unit_id,
            victim_id,
            Some(&self.solo_weapon_bonus_set),
        )
    }

    pub(crate) fn out_of_weapon_range_object_with_solo_set(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        solo_set: &generals_sim::weapon::WeaponBonusSet,
    ) -> bool {
        self.out_of_weapon_range_object_with_optional_solo_set(unit_id, victim_id, Some(solo_set))
    }

    fn out_of_weapon_range_object_with_optional_solo_set(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        solo_set: Option<&generals_sim::weapon::WeaponBonusSet>,
    ) -> bool {
        let contained = self.objects.get(&unit_id).and_then(|obj| obj.contained_by);
        let container_ground = contained.is_some_and(|id| {
            self.objects.get(&id).is_some_and(|container| {
                container.is_kind_of(crate::game_logic::KindOf::Structure)
                    || !container.status.airborne_target
            })
        });
        let Some(obj) = self.objects.get(&unit_id) else {
            return true;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return true;
        };
        if obj.weapon.is_none() && obj.secondary_weapon.is_none() && obj.tertiary_weapon.is_none() {
            return true;
        }
        // C++ AIAttackState queries the *current* weapon, not whichever
        // weapon happens to have the longest range.  A lock owns that
        // identity, including TERTIARY, and invalid restored slots fail
        // closed instead of becoming PRIMARY.
        let Some(slot) = obj.selected_weapon_slot() else {
            return true;
        };
        let Some(weapon) = obj.weapon_slot(slot) else {
            return true;
        };
        // Leech range residual: temporarily unlimited while engaged, but
        // only for the selected concrete slot.
        if obj.leech_range_active_for_slot(slot) {
            return false;
        }
        // C++ Weapon.cpp:531 isContactWeapon: authored range only.
        let contact = crate::game_logic::weapon_bootstrap::is_contact_effective_range(weapon.range);
        let spawns = spawns_are_the_weapons_forces_on_ground(obj);
        let immobile = obj.is_kind_of(crate::game_logic::KindOf::Immobile);
        // C++ AIStates.cpp:1090 starts true and queries ground movement only
        // when getAI() is non-null. A present AI with no current locomotor
        // returns false (AIUpdate.cpp:2353); an absent AI stays on the ground.
        // Unknown host metadata retains the existing movement fallback.
        let ai_on_ground = match obj.get_template().authored_ai_update_interface() {
            Some(false) => true,
            Some(true) | None => {
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj)
            }
        };
        let on_ground = immobile || spawns || container_ground || ai_on_ground;
        let victim_high = victim.is_significantly_above_terrain();
        if !contact && on_ground && !victim_high {
            let to = victim.get_position();
            if self.attack_view_blocked(unit_id, Some(victim_id), to) {
                return true;
            }
        }
        !solo_set.map_or_else(
            || obj.is_within_attack_range_for_slot(slot, victim),
            |set| obj.is_within_attack_range_for_slot_with_solo_set(slot, victim, set),
        )
    }

    // Shared by wantToSquishTarget and canPursue (AIStates.cpp:1153,2350).
    // Only the former checks containment and DONT_AUTO_CRUSH_INFANTRY.
    fn computer_can_squish(&self, obj: &Object, victim: &Object) -> bool {
        use game_engine::common::game_common::Relationship;
        self.ai_definitions.data().ai_crushes_infantry
            && obj
                .owner_player_id
                .and_then(|pid| self.players.get(&pid))
                .is_some_and(|player| player.is_computer())
            && obj.can_crush_or_squish(
                victim,
                self.object_relationship(obj, victim) == Relationship::Allies,
            )
    }

    /// C++ wantToSquishTarget state condition (AIStates.cpp:1140-1166).
    pub fn want_to_squish_target(&self, unit_id: ObjectId, victim_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&unit_id) else {
            return false;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return false;
        };
        victim.contained_by.is_none()
            && obj
                .selected_weapon_slot()
                .is_some_and(|slot| obj.is_weapon_slot_on_turret(slot))
            && self.computer_can_squish(obj, victim)
            && !obj.get_template().receiving_client_template.as_ref().is_some_and(|template| {
                use game_engine::common::system::kind_of::KindOfMask;
                template.authored_kind_of_bits() & KindOfMask::DONT_AUTO_CRUSH_INFANTRY.bits() != 0
            })
    }

    pub fn should_chase_attack_target(&self, unit_id: ObjectId, victim_id: ObjectId) -> bool {
        let Some(u) = self.objects.get(&unit_id) else {
            return false;
        };
        let Some(v) = self.objects.get(&victim_id) else {
            return false;
        };
        if !u.is_alive() || !v.is_alive() {
            return false;
        }
        // Immobile / projectile residual: never chase.
        if !u.can_move() || u.is_kind_of(crate::game_logic::KindOf::Projectile) {
            return false;
        }
        // Stealthed undetected residual.
        if v.status.stealthed && !v.status.detected && !v.status.disguised {
            return false;
        }
        // AIStates.cpp:2335-2348. Standalone objects use embedded physics;
        // receiving templates must actually supply a PhysicsBehavior.
        if !u
            .selected_weapon_slot()
            .is_some_and(|slot| u.is_weapon_slot_on_turret(slot))
            || (v.get_template().receiving_object_definition.is_some()
                && !v.authors_behavior_module("PhysicsBehavior"))
        {
            return false;
        }
        self.computer_can_squish(u, v) || u.can_pursue_target(v)
    }

    // AIStates.cpp:2945-2996. A fresh pursuit must not inherit the previous
    // approach route's target sample or its recomputation deadline.
    fn enter_attack_pursuit(&mut self, unit_id: ObjectId, victim_id: ObjectId, frame: u32) -> bool {
        let Some(unit) = self.objects.get(&unit_id) else {
            return false;
        };
        if unit.guard_retaliate_victim().is_none()
            && unit.last_command_source == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
            && unit.owner_player_id.and_then(|id| self.players.get(&id)).is_some_and(|p| p.is_human)
        {
            return false;
        }
        if !self.should_chase_attack_target(unit_id, victim_id) {
            return false;
        }
        let force = unit.force_attack;
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_adjust_destinations(false);
            unit.set_prev_victim_pos(Some(glam::Vec3::ZERO));
            unit.set_approach_timestamp(0u32.wrapping_sub(crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL));
        }
        self.set_turret_target_object(unit_id, Some(victim_id), force);
        if !self.update_attack_pursuit_path(unit_id, victim_id, frame) {
            return false;
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_attack_substate(crate::game_logic::AttackSubState::ChaseTarget);
            unit.set_status_moving(true);
        }
        true
    }

    fn update_attack_pursuit_path(&mut self, unit_id: ObjectId, victim_id: ObjectId, frame: u32) -> bool {
        let (Some(unit), Some(victim)) = (self.objects.get(&unit_id), self.objects.get(&victim_id)) else {
            return false;
        };
        // Stealth and loss of a turret end pursuit even while waiting on a path.
        if !unit.can_move()
            || (victim.status.stealthed && !victim.status.detected && !victim.status.disguised)
            || !unit.selected_weapon_slot().is_some_and(|slot| unit.is_weapon_slot_on_turret(slot))
        {
            return false;
        }
        let target = victim.get_position();
        let check = pursuit_path_check(
            unit.is_blocked_and_stuck,
            unit.waiting_for_path,
            unit.movement.path.is_empty(),
            frame,
            unit.approach_timestamp(),
            unit.get_position(),
            unit.prev_victim_pos(),
            target,
        );
        match check {
            PursuitPathCheck::Exit => return false,
            PursuitPathCheck::Wait => return true,
            PursuitPathCheck::Unchanged | PursuitPathCheck::Repath => {
                if let Some(unit) = self.objects.get_mut(&unit_id) {
                    unit.set_approach_timestamp(frame);
                }
            }
        }
        if check == PursuitPathCheck::Unchanged {
            return true;
        }
        if !self.should_chase_attack_target(unit_id, victim_id) {
            return false;
        }
        if let Some(unit) = self.objects.get_mut(&unit_id) {
            unit.set_prev_victim_pos(Some(target));
            unit.set_adjust_destinations(true);
            unit.is_final_goal = false;
            unit.is_attack_path = false;
        }
        self.request_object_path(unit_id, target);
        true
    }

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

    /// C++ `TurretAI::removeSelfAsTargeter` (TurretAI.cpp:528-543).
    fn remove_self_as_jet_targeter(&mut self, unit_id: ObjectId) {
        let Some(prev) = self.objects.get(&unit_id).and_then(|u| u.turret_ai.turret_target_id) else {
            return;
        };
        if let Some(tgt) = self.objects.get_mut(&prev) {
            tgt.add_jet_targeter(unit_id, false, self.frame);
        }
    }

    /// C++ `AIUpdateInterface::setCurrentVictim(NULL)` (AIUpdate.cpp:4169-4186).
    pub(in super::super) fn remove_self_as_jet_targeter_from_current_victim(
        &mut self,
        unit_id: ObjectId,
    ) {
        let Some(prev) = self.objects.get(&unit_id).and_then(|u| u.target) else {
            return;
        };
        if let Some(tgt) = self.objects.get_mut(&prev) {
            tgt.add_jet_targeter(unit_id, false, self.frame);
        }
    }

    /// C++ attack-state exit: `setCurrentVictim(NULL)` + `setTurretTargetObject(NULL)`.
    pub(in super::super) fn drop_jet_targeters_on_attack_exit(&mut self, unit_id: ObjectId) {
        self.remove_self_as_jet_targeter(unit_id);
        self.remove_self_as_jet_targeter_from_current_victim(unit_id);
    }

    /// hq-2qedt.2.3.4: C++ AIStates `getWhichTurretForCurWeapon()` →
    /// `setTurretTarget*(tur, ..)` (AIStates.cpp:2615-2620, AIUpdate.cpp:756-770).
    /// True when the active weapon slot is controlled by TURRET_ALT.
    fn cur_weapon_on_alt_turret(&self, unit_id: ObjectId) -> bool {
        self.objects
            .get(&unit_id)
            .is_some_and(|unit| {
                unit.which_turret_for_weapon_slot(unit.active_weapon_slot)
                    == generals_sim::weapon::TurretType::Secondary
            })
    }

    /// C++ AIUpdateInterface::setTurretTargetObject(getWhichTurretForCurWeapon(), ..):
    /// writes the TurretAI that controls the active weapon slot.
    pub fn set_turret_target_object(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        force_attacking: bool,
    ) {
        if self.cur_weapon_on_alt_turret(unit_id) && self.swap_alt_turret_slot(unit_id) {
            self.set_turret_target_object_on_slot0(unit_id, victim_id, force_attacking);
            self.swap_alt_turret_slot(unit_id);
            return;
        }
        self.set_turret_target_object_on_slot0(unit_id, victim_id, force_attacking);
    }

    fn set_turret_target_object_on_slot0(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        force_attacking: bool,
    ) {
        let initial_team = victim_id.and_then(|id| self.objects.get(&id).map(|victim| victim.team));
        // C++ setTurretTargetObject: nuke victim → removeSelfAsTargeter first.
        let clearing = match victim_id {
            None => true,
            Some(vid) => self
                .objects
                .get(&vid)
                .map(|v| !(v.is_alive() && !v.status.destroyed))
                .unwrap_or(true),
        };
        if clearing {
            self.remove_self_as_jet_targeter(unit_id);
        }

        if let Some(vid) = victim_id {
            let (alive, team) = self
                .objects
                .get(&vid)
                .map(|v| (v.is_alive() && !v.status.destroyed, Some(v.team)))
                .unwrap_or((false, None));
            if !alive {
                if let Some(u) = self.objects.get_mut(&unit_id) {
                    u.set_turret_target_object(None, false);
                    if u.turret_ai.turret_substate == crate::game_logic::object::TurretSubState::Hold {
                        u.turret_ai.turret_hold_until_frame =
                            self.frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                        u.turret_ai.turret_holding = true;
                    }
                }
                {
                    let Some(owner) = self.objects.get_mut(&unit_id) else {
                        return;
                    };
                    (|e: &mut HostTurretExtra| {
                        e.target_pos = None;
                        e.victim_team = None;
                    })(&mut owner.turret_runtime)
                };
                return;
            }
            {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return;
                };
                (|e: &mut HostTurretExtra| {
                    e.target_pos = None;
                    e.victim_team = team;
                })(&mut owner.turret_runtime)
            };
        } else {
            {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return;
                };
                (|e: &mut HostTurretExtra| {
                    e.target_pos = None;
                    e.victim_team = None;
                })(&mut owner.turret_runtime)
            };
        }
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_turret_target_object(victim_id, force_attacking);
            if u.turret_ai.turret_enabled {
                u.turret_runtime.victim_team = initial_team;
            }
            if victim_id.is_none()
                && u.turret_ai.turret_substate == crate::game_logic::object::TurretSubState::Hold
            {
                u.turret_ai.turret_hold_until_frame =
                    self.frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                u.turret_ai.turret_holding = true;
            }
        }
    }

    /// C++ TurretAI::setTurretTargetPosition (TurretAI.cpp:589-626), routed to
    /// the turret controlling the active weapon slot (hq-2qedt.2.3.4).
    pub fn set_turret_target_position(&mut self, unit_id: ObjectId, pos: Option<glam::Vec3>) {
        if self.cur_weapon_on_alt_turret(unit_id) && self.swap_alt_turret_slot(unit_id) {
            self.set_turret_target_position_on_slot0(unit_id, pos);
            self.swap_alt_turret_slot(unit_id);
            return;
        }
        self.set_turret_target_position_on_slot0(unit_id, pos);
    }

    fn set_turret_target_position_on_slot0(&mut self, unit_id: ObjectId, pos: Option<glam::Vec3>) {
        let enabled = self.objects.get(&unit_id).is_some_and(|u| u.turret_ai.turret_enabled);
        if !enabled {
            return;
        }
        // C++ always removeSelfAsTargeter before retargeting a position.
        self.remove_self_as_jet_targeter(unit_id);
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return;
        };
        u.turret_ai.turret_target_id = None;
        u.turret_ai.turret_force_attacking = false;
        u.turret_ai.turret_mood_target = false;
        match pos {
            Some(p) => {
                if !matches!(
                    u.turret_ai.turret_substate,
                    crate::game_logic::object::TurretSubState::Aim
                        | crate::game_logic::object::TurretSubState::Fire
                ) {
                    u.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
                }
                (|e: &mut HostTurretExtra| {
                    e.target_pos = Some(p);
                    e.victim_team = None;
                })(&mut u.turret_runtime);
            }
            None => {
                if matches!(
                    u.turret_ai.turret_substate,
                    crate::game_logic::object::TurretSubState::Aim
                        | crate::game_logic::object::TurretSubState::Fire
                ) {
                    u.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Hold;
                    u.turret_ai.turret_hold_until_frame =
                        self.frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                    u.turret_ai.turret_holding = true;
                }
                (|e: &mut HostTurretExtra| {
                    e.target_pos = None;
                    e.victim_team = None;
                })(&mut u.turret_runtime);
            }
        }
    }

    /// C++ TurretAI::notifyFired → 3-frame sweep window (TurretAI.cpp:697-702).
    pub fn notify_turret_fired(&mut self, unit_id: ObjectId) {
        let now = self.frame;
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.did_fire = true;
                e.enable_sweep_until = now.saturating_add(ENABLE_SWEEP_FRAME_COUNT);
                e.sweep_sound_until = now.saturating_add(ENABLE_SWEEP_FRAME_COUNT);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAIData TurretFireAngleSweep / TurretSweepSpeedModifier.
    pub fn set_turret_fire_angle_sweep(&mut self, unit_id: ObjectId, slot: u8, sweep_rad: f32) {
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.seeded = true;
                e.definition_overridden = true;
                let i = (slot as usize).min(2);
                e.fire_angle_sweep[i] = sweep_rad.max(0.0);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAIData AllowsPitch / FirePitch / MinPhysicalPitch / GroundUnitPitch.
    pub fn set_turret_pitch_params(
        &mut self,
        unit_id: ObjectId,
        allows_pitch: bool,
        fire_pitch_rad: f32,
        min_pitch_rad: f32,
        ground_unit_pitch_rad: f32,
        pitch_rate_rad: f32,
    ) {
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.seeded = true;
                e.definition_overridden = true;
                e.allows_pitch = allows_pitch;
                e.fire_pitch = fire_pitch_rad;
                e.min_pitch = min_pitch_rad;
                e.ground_unit_pitch = ground_unit_pitch_rad;
                e.pitch_rate = pitch_rate_rad.max(0.0);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAIData Min/MaxIdleScanAngle + Interval.
    pub fn set_turret_idle_scan_params(
        &mut self,
        unit_id: ObjectId,
        min_angle_rad: f32,
        max_angle_rad: f32,
        min_interval: u32,
        max_interval: u32,
    ) {
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.seeded = true;
                e.definition_overridden = true;
                e.min_idle_scan_angle = min_angle_rad.max(0.0);
                e.max_idle_scan_angle = max_angle_rad.max(e.min_idle_scan_angle);
                e.min_idle_scan_interval = min_interval;
                e.max_idle_scan_interval = max_interval.max(min_interval);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAI::friend_checkForIdleMoodTarget (TurretAI.cpp:855-876).
    /// Leftover `turret.rs` friend_check_for_idle_mood_target: PreferMostDamage FromAi.
    fn turret_check_for_idle_mood_target(&mut self, unit_id: ObjectId, current_time: f32) {
        let strategy_center = self.objects.get(&unit_id).is_some_and(|u| {
            crate::game_logic::host_strategy_center::is_strategy_center_template(&u.template_name)
                || u.is_kind_of(KindOf::FSStrategyCenter)
        });
        if strategy_center {
            self.acquire_strategy_center_turret_mood_target(unit_id, current_time);
            return;
        }
        use mood_action_adjust::AFFECT_RANGE_IGNORE_ALL;
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Idle);
        if adj & AFFECT_RANGE_IGNORE_ALL != 0 {
            return;
        }
        let Some(enemy) = self.get_next_mood_target(unit_id, true, true) else {
            return;
        };
        // Leftover: choose_best_weapon_for_target PreferMostDamage FromAi, then
        // set idle-mood turret target. AIM/FIRE read selected_weapon_slot.
        let _ = self.choose_best_weapon_for_target_with_source(
            unit_id,
            Some(enemy),
            current_time,
            Some(crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI),
        );
        self.set_turret_target_object(unit_id, Some(enemy), false);
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.turret_ai.turret_mood_target = true;
        }
    }

    fn apply_turret_rotate_fx(
        &mut self,
        unit_id: ObjectId,
        prev_angle_deg: f32,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let (rotating, angle_deg, pitch_sound, pos, occupants, keep_loop) = {
            let Some(u) = self.objects.get(&unit_id) else {
                return;
            };
            let now = self.frame;
            let keep_loop = (|e: &HostTurretExtra| {
                e.fires_while_turning && e.sweep_sound_until != 0 && now < e.sweep_sound_until
            })(&u.turret_runtime);
            (
                u.turret_ai.turret_rotating,
                u.turret_ai.turret_angle_deg,
                (|e: &HostTurretExtra| e.play_pitch_sound)(&u.turret_runtime),
                u.get_position(),
                u.contained_units(),
                keep_loop,
            )
        };
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.play_rot_sound = rotating || keep_loop;
            })(&mut owner.turret_runtime)
        };
        if let Some(u) = self.objects.get_mut(&unit_id) {
            let bit = crate::game_logic::host_enum_table_residual::turret_rotate_model_bit();
            if rotating {
                u.model_condition_bits |= 1u128 << bit;
            } else {
                u.model_condition_bits &= !(1u128 << bit);
            }
        }
        // C++ TurretAI ctor: getPerUnitSound("TurretMoveLoop") — INI value, not slot key.
        let authored = self.objects.get(&unit_id).and_then(|unit| {
            crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
                unit.get_template(),
                "TurretMoveLoop",
            )
        });
        let want_play = rotating || pitch_sound || keep_loop;
        let play = want_play && authored.is_some();
        let (started, stopped) = {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                if play && !e.move_loop_playing {
                    e.move_loop_playing = true;
                    (true, false)
                } else if !play && e.move_loop_playing {
                    e.move_loop_playing = false;
                    (false, true)
                } else {
                    if !play {
                        e.move_loop_playing = false;
                    }
                    (false, false)
                }
            })(&mut owner.turret_runtime)
        };
        if let Some(name) = authored {
            if started {
                self.queue_audio_event(
                    AudioEventRequest::new(&name)
                        .with_object(unit_id)
                        .with_position(pos)
                        .looping(),
                );
            } else if stopped {
                self.queue_audio_event(
                    AudioEventRequest::new(&name)
                        .with_object(unit_id)
                        .with_position(pos)
                        .stopping(),
                );
            }
        }
        // C++ Object::reactToTurretChange → Contain::containReactToTransformChange.
        if (angle_deg - prev_angle_deg).abs() > 0.01 {
            let frame = self.frame;
            for pid in occupants {
                self.set_owned_object_position_with_effects(pid, pos, frame, presentation_effects);
            }
        }
    }

    /// C++ TurretAI state machine residual (AIM/FIRE/HOLD/RECENTER/IDLE/IDLESCAN).
    #[cfg(test)]
    pub fn tick_turret_state_machine(
        &mut self,
        unit_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
    ) -> AttackAimResult {
        self.tick_turret_state_machine_with_effects(
            unit_id,
            current_time,
            logic_frame,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("valid explicit standalone turret fixture")
    }

    pub(crate) fn tick_turret_state_machine_with_effects(
        &mut self,
        unit_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        Ok({
            use crate::game_logic::object::TurretSubState;

            let (enabled, alive, sub, tid, under_construction, tmpl, turn_rate) = {
                let Some(u) = self.objects.get(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                if !u.is_alive() {
                    return Ok(AttackAimResult::Failure);
                }
                (
                    u.turret_ai.turret_enabled,
                    true,
                    u.turret_ai.turret_substate,
                    u.turret_ai.turret_target_id,
                    u.status.under_construction,
                    u.template_name.clone(),
                    u.turret_ai.turret_turn_rate_rad,
                )
            };
            let _ = alive;
            if let Some(owner) = self.objects.get_mut(&unit_id) {
                seed_host_turret_extra(&mut owner.turret_runtime, turn_rate);
            }
            // C++ updateTurretAI: run when enabled OR current state is RECENTER.
            if !enabled && sub != TurretSubState::Recenter {
                return Ok(AttackAimResult::Failure);
            }
            {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                (|e: &mut HostTurretExtra| {
                    e.did_fire = false;
                    if e.enable_sweep_until != 0 && logic_frame >= e.enable_sweep_until {
                        // window expired; keep stored until next notifyFired
                    }
                })(&mut owner.turret_runtime)
            };
            let pos_kind = {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                owner.turret_target_kind()
            };
            let prev_angle = self
                .objects
                .get(&unit_id)
                .map(|u| u.turret_ai.turret_angle_deg)
                .unwrap_or(0.0);

            let result = match sub {
                TurretSubState::Idle => {
                    let strategy_center =
                        crate::game_logic::host_strategy_center::is_strategy_center_template(&tmpl);
                    // Strategy Center idle-scan is owned by
                    // `tick_strategy_center_turret_idle_scan` (Bombardment ACTIVE).
                    // Do not double-step the generic SM.
                    if !strategy_center {
                        let (min_iv, max_iv, scan_authored) = {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| {
                                (
                                    e.min_idle_scan_interval,
                                    e.max_idle_scan_interval,
                                    e.min_idle_scan_angle != 0.0 || e.max_idle_scan_angle != 0.0,
                                )
                            })(&mut owner.turret_runtime)
                        };
                        if scan_authored {
                            {
                                let Some(u) = self.objects.get_mut(&unit_id) else {
                                    return Ok(AttackAimResult::Failure);
                                };
                                if u.turret_ai.turret_idle_scan_next_frame == 0 {
                                    // Leftover TurretAIIdleState::reset_idle_scan:
                                    // GameLogicRandomValue(min, max), not index mix.
                                    let max_iv = if max_iv < min_iv { min_iv } else { max_iv };
                                    let interval =
                                        self.logic_random.next_int(min_iv as i32, max_iv as i32)
                                            as u32;
                                    u.turret_ai.turret_idle_scan_next_frame =
                                        logic_frame.saturating_add(interval);
                                }
                            }
                        }
                    }
                    self.turret_check_for_idle_mood_target(unit_id, current_time);
                    if self
                        .objects
                        .get(&unit_id)
                        .map(|u| u.turret_ai.turret_substate == TurretSubState::Aim)
                        .unwrap_or(false)
                    {
                        return Ok(AttackAimResult::Continue);
                    }
                    let due = !strategy_center
                        && self
                            .objects
                            .get(&unit_id)
                            .map(|u| {
                                u.turret_ai.turret_idle_scan_next_frame != 0
                                    && logic_frame >= u.turret_ai.turret_idle_scan_next_frame
                            })
                            .unwrap_or(false);
                    if due {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::IdleScan;
                            u.turret_ai.turret_idle_scanning = true;
                            u.turret_ai.turret_idle_scan_next_frame = 0;
                        }
                        {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| {
                                e.idle_scan_entered = false;
                            })(&mut owner.turret_runtime)
                        };
                    }
                    AttackAimResult::Continue
                }
                TurretSubState::IdleScan => {
                    if under_construction {
                        return Ok(AttackAimResult::Continue);
                    }
                    let (min_a, max_a, desired) = {
                        let Some(owner) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        (|e: &mut HostTurretExtra| {
                            if !e.idle_scan_entered {
                                e.idle_scan_entered = true;
                                if e.min_idle_scan_angle == 0.0 && e.max_idle_scan_angle == 0.0 {
                                    e.idle_scan_desired_rad = 0.0;
                                    return (0.0, 0.0, None);
                                }
                                // Leftover TurretAIIdleScanState::classic_on_enter:
                                // GameLogicRandomValueReal(0, max-min) + GameLogicRandomValue(0,1) sign.
                                let span = (e.max_idle_scan_angle - e.min_idle_scan_angle).max(0.0);
                                let mut off =
                                    e.min_idle_scan_angle + self.logic_random.next_real(0.0, span);
                                if self.logic_random.next_int(0, 1) == 0 {
                                    off = -off;
                                }
                                e.idle_scan_desired_rad = off;
                            }
                            (
                                e.min_idle_scan_angle,
                                e.max_idle_scan_angle,
                                Some(e.idle_scan_desired_rad),
                            )
                        })(&mut owner.turret_runtime)
                    };
                    if min_a == 0.0 && max_a == 0.0 {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::Hold;
                            u.turret_ai.turret_idle_scanning = false;
                            u.turret_ai.turret_holding = true;
                            u.turret_ai.turret_hold_until_frame =
                                logic_frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                            u.turret_ai.turret_idle_scan_index = u.turret_ai.turret_idle_scan_index.saturating_add(1);
                        }
                        return Ok(AttackAimResult::Continue);
                    }
                    let Some(off) = desired else {
                        return Ok(AttackAimResult::Continue);
                    };
                    let (ang_ok, pitch_ok, from) = {
                        let Some(u) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        u.turret_ai.turret_idle_scan_desired_angle_deg =
                            (u.turret_ai.turret_natural_angle_deg.to_radians() + off).to_degrees();
                        let nat_a = u.turret_ai.turret_natural_angle_deg.to_radians() + off;
                        let nat_p = u.turret_ai.turret_natural_pitch_deg.to_radians();
                        let from = (u.turret_ai.turret_angle_deg, u.turret_ai.turret_pitch_deg);
                        let a = u.turn_turret_towards_angle_rad(nat_a, 0.5, 0.0);
                        let p = u.turn_turret_towards_pitch_rad(nat_p, 0.5);
                        (a, p, from)
                    };
                    if self.admit_turret_turn(unit_id, from) && ang_ok && pitch_ok {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::Hold;
                            u.turret_ai.turret_idle_scanning = false;
                            u.turret_ai.turret_holding = true;
                            u.turret_ai.turret_hold_until_frame =
                                logic_frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                            u.turret_ai.turret_idle_scan_index = u.turret_ai.turret_idle_scan_index.saturating_add(1);
                        }
                    }
                    AttackAimResult::Continue
                }
                TurretSubState::Aim => {
                    let has_pos = pos_kind == HostTurretTargetKind::Position && {
                        let Some(owner) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        (|e: &mut HostTurretExtra| e.target_pos.is_some())(
                            &mut owner.turret_runtime,
                        )
                    };
                    if tid.is_none() && !has_pos {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::Hold;
                            u.turret_ai.turret_hold_until_frame =
                                logic_frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                            u.turret_ai.turret_holding = true;
                        }
                        return Ok(AttackAimResult::Continue);
                    }
                    if let Some(vid) = tid {
                        let alive = self
                            .objects
                            .get(&vid)
                            .map(|v| v.is_alive() && !v.status.destroyed)
                            .unwrap_or(false);
                        if !alive {
                            self.set_turret_target_object(unit_id, None, false);
                            return Ok(AttackAimResult::Continue);
                        }
                        let team_now = self.objects.get(&vid).map(|v| v.team);
                        let team0 = {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| e.victim_team)(&mut owner.turret_runtime)
                        };
                        if team0.is_some() && team_now != team0 {
                            if self
                                .objects
                                .get(&unit_id)
                                .map(|u| u.turret_ai.turret_mood_target)
                                .unwrap_or(false)
                            {
                                self.set_turret_target_object(unit_id, None, false);
                            }
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turret_ai.turret_substate = TurretSubState::Hold;
                                u.turret_ai.turret_hold_until_frame =
                                    logic_frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                                u.turret_ai.turret_holding = true;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        if self.cannot_possibly_attack_object(
                            unit_id,
                            vid,
                            self.objects
                                .get(&unit_id)
                                .map(|u| u.turret_ai.turret_force_attacking)
                                .unwrap_or(false),
                        ) {
                            if self
                                .objects
                                .get(&unit_id)
                                .map(|u| u.turret_ai.turret_mood_target)
                                .unwrap_or(false)
                            {
                                self.set_turret_target_object(unit_id, None, false);
                            }
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turret_ai.turret_substate = TurretSubState::Hold;
                                u.turret_ai.turret_hold_until_frame =
                                    logic_frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                                u.turret_ai.turret_holding = true;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| {
                                e.targeter_adds = e.targeter_adds.saturating_add(1);
                            })(&mut owner.turret_runtime)
                        };
                    }
                    match self.tick_turret_aim_with_effects(unit_id, 1.0, presentation_effects)? {
                        AttackAimResult::Success => {
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turret_ai.turret_substate = TurretSubState::Fire;
                            }
                            let _ = self.attack_fire_weapon_enter(unit_id);
                            AttackAimResult::Success
                        }
                        other => other,
                    }
                }
                TurretSubState::Fire => {
                    let has_pos = pos_kind == HostTurretTargetKind::Position && {
                        let Some(owner) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        (|e: &mut HostTurretExtra| e.target_pos.is_some())(
                            &mut owner.turret_runtime,
                        )
                    };
                    if tid.is_none() && !has_pos {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::Aim;
                        }
                        return Ok(AttackAimResult::Continue);
                    }
                    if let Some(vid) = tid {
                        if self.out_of_weapon_range_object(unit_id, vid) {
                            self.attack_fire_weapon_exit(unit_id);
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turret_ai.turret_substate = TurretSubState::Aim;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        // Explicit attack commands use the same Weapon.cpp
                        // discharge authority as every other object. The
                        // strategy-only manual-damage residual is confined to
                        // its legacy auto-acquire fallback and must not seize
                        // authored explicit attacks merely because mood target
                        // bookkeeping is set.
                        let strategy_mood = self.objects.get(&unit_id).is_some_and(|u| {
                            u.turret_ai.turret_mood_target
                                && (crate::game_logic::host_strategy_center::is_strategy_center_template(
                                    &u.template_name,
                                ) || u.is_kind_of(KindOf::FSStrategyCenter))
                        });
                        let fire = self.attack_fire_weapon_update_checked_with_effects(
                            unit_id,
                            vid,
                            current_time,
                            presentation_effects,
                        )?;
                        match fire {
                            AttackFireResult::Continue => AttackAimResult::Continue,
                            AttackFireResult::Success | AttackFireResult::Failure => {
                                if matches!(fire, AttackFireResult::Success) && !strategy_mood {
                                    // Strategy residual already notifies exactly once.
                                    self.notify_turret_fired(unit_id);
                                }
                                self.attack_fire_weapon_exit(unit_id);
                                if let Some(u) = self.objects.get_mut(&unit_id) {
                                    u.turret_ai.turret_substate = TurretSubState::Aim;
                                }
                                AttackAimResult::Continue
                            }
                        }
                    } else {
                        let pos = {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| e.target_pos)(&mut owner.turret_runtime)
                        };
                        let Some(pos) = pos else {
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turret_ai.turret_substate = TurretSubState::Aim;
                            }
                            return Ok(AttackAimResult::Continue);
                        };
                        let (can, in_range) = {
                            let Some(u) = self.objects.get(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            let Some(slot) = u.selected_weapon_slot() else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (
                                u.can_fire_with_solo_set(current_time, &self.solo_weapon_bonus_set),
                                u.is_within_attack_range_pos_for_slot_with_solo_set(
                                    slot,
                                    pos,
                                    &self.solo_weapon_bonus_set,
                                ),
                            )
                        };
                        if !in_range {
                            self.attack_fire_weapon_exit(unit_id);
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turret_ai.turret_substate = TurretSubState::Aim;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        if can {
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                if let Some(slot) = u.selected_weapon_slot() {
                                    if let Some(w) = u.weapon_slot_mut(slot) {
                                        w.last_fire_time = current_time;
                                    }
                                }
                            }
                            self.notify_turret_fired(unit_id);
                        }
                        self.attack_fire_weapon_exit(unit_id);
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::Aim;
                        }
                        AttackAimResult::Continue
                    }
                }
                TurretSubState::Hold => {
                    self.turret_check_for_idle_mood_target(unit_id, current_time);
                    if self
                        .objects
                        .get(&unit_id)
                        .map(|u| u.turret_ai.turret_substate == TurretSubState::Aim)
                        .unwrap_or(false)
                    {
                        return Ok(AttackAimResult::Continue);
                    }
                    let done = {
                        let Some(u) = self.objects.get(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        logic_frame >= u.turret_ai.turret_hold_until_frame && u.turret_ai.turret_hold_until_frame > 0
                    };
                    if done {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_holding = false;
                            u.turret_ai.turret_hold_until_frame = 0;
                            u.turret_ai.turret_substate = TurretSubState::Recenter;
                            u.turret_ai.turret_idle_recentering = true;
                        }
                    }
                    AttackAimResult::Continue
                }
                TurretSubState::Recenter => {
                    if under_construction {
                        return Ok(AttackAimResult::Continue);
                    }
                    let (ang_ok, pitch_ok, from) = {
                        let Some(u) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        let nat_a = u.turret_ai.turret_natural_angle_deg.to_radians();
                        let nat_p = u.turret_ai.turret_natural_pitch_deg.to_radians();
                        let from = (u.turret_ai.turret_angle_deg, u.turret_ai.turret_pitch_deg);
                        let a = u.turn_turret_towards_angle_rad(nat_a, 0.5, 0.0);
                        let p = u.turn_turret_towards_pitch_rad(nat_p, 0.5);
                        (a, p, from)
                    };
                    if self.admit_turret_turn(unit_id, from) && ang_ok && pitch_ok {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turret_ai.turret_substate = TurretSubState::Idle;
                            u.turret_ai.turret_idle_recentering = false;
                            u.turret_ai.turret_rotating = false;
                            u.turret_ai.turret_idle_scan_next_frame = 0;
                        }
                        AttackAimResult::Success
                    } else {
                        AttackAimResult::Continue
                    }
                }
            };
            self.apply_turret_rotate_fx(unit_id, prev_angle, presentation_effects);
            result
        })
    }

    /// Swap `turret_ai`/`turret_runtime` with the ALT slot so the single-slot
    /// TurretAI body runs against m_turretAI[TURRET_ALT]. Self-inverse; returns
    /// false (no swap) when the object has no ALT turret.
    fn swap_alt_turret_slot(&mut self, unit_id: ObjectId) -> bool {
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        let (Some(ai), Some(rt)) = (u.alt_turret_ai.as_mut(), u.alt_turret_runtime.as_mut())
        else {
            return false;
        };
        std::mem::swap(&mut u.turret_ai, ai);
        std::mem::swap(&mut u.turret_runtime, rt);
        true
    }

    /// C++ TurretAI::updateTurretAI for one turret index (0=TURRET_MAIN,
    /// 1=TURRET_ALT); AIUpdate.cpp AIUpdateInterface::update ticks each
    /// m_turretAI[i] independently.
    pub(crate) fn tick_turret_state_machine_for_index_with_effects(
        &mut self,
        unit_id: ObjectId,
        turret_index: usize,
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        if turret_index == 0 {
            return self.tick_turret_state_machine_with_effects(
                unit_id,
                current_time,
                logic_frame,
                presentation_effects,
            );
        }
        if turret_index != 1 || !self.swap_alt_turret_slot(unit_id) {
            return Ok(AttackAimResult::Failure);
        }
        let result = self.tick_turret_state_machine_with_effects(
            unit_id,
            current_time,
            logic_frame,
            presentation_effects,
        );
        self.swap_alt_turret_slot(unit_id);
        result
    }

    /// TurretAI aim tick for one turret index (0=TURRET_MAIN, 1=TURRET_ALT).
    pub(crate) fn tick_turret_aim_for_index_with_effects(
        &mut self,
        unit_id: ObjectId,
        turret_index: usize,
        max_rate_modifier: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        if turret_index == 0 {
            return self.tick_turret_aim_with_effects(
                unit_id,
                max_rate_modifier,
                presentation_effects,
            );
        }
        if turret_index != 1 || !self.swap_alt_turret_slot(unit_id) {
            return Ok(AttackAimResult::Failure);
        }
        let result =
            self.tick_turret_aim_with_effects(unit_id, max_rate_modifier, presentation_effects);
        self.swap_alt_turret_slot(unit_id);
        result
    }

    /// Drive TurretAI SM for all turret-enabled objects (and disabled Recenter).
    #[cfg(test)]
    pub(crate) fn tick_all_turret_state_machines(
        &mut self,
        object_ids: &[ObjectId],
        current_time: f32,
        logic_frame: u32,
    ) {
        self.tick_all_turret_state_machines_with_effects(
            object_ids,
            current_time,
            logic_frame,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("valid explicit standalone turret fixture")
    }

    pub(crate) fn tick_all_turret_state_machines_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::object::TurretSubState;
        use super::contact_policy::GroundRole;
        for &id in object_ids {
            // AIUpdate.cpp: for each m_turretAI[i] (MAIN, then ALT) updateTurretAI.
            // Check both turret slots in a single roster lookup so non-turret
            // objects exit immediately without a second lookup.
            let (run_main, check_alt) = match self.objects.get_mut(&id) {
                Some(o) => {
                    let main_candidate = o.turret_ai.turret_enabled
                        || o.turret_ai.turret_substate == TurretSubState::Recenter;
                    let alt_candidate = o.alt_turret_runtime.is_some()
                        && o.alt_turret_ai.as_ref().is_some_and(|ai| {
                            ai.turret_enabled || ai.turret_substate == TurretSubState::Recenter
                        });
                    if (!main_candidate && !alt_candidate) || !o.is_alive() {
                        continue;
                    }
                    let disabled = o.status.disabled_paralyzed
                        || o.status.disabled_unmanned
                        || o.status.disabled_emp
                        || o.status.disabled_subdued
                        || o.status.disabled_hacked;
                    if disabled {
                        continue;
                    }
                    let due = |frame: Option<u32>| frame.is_some_and(|f| logic_frame >= f);
                    let primary = main_candidate && due(o.turret_runtime.gun_probe_frame);
                    let alternate = alt_candidate && o.alt_turret_runtime.as_ref()
                        .is_some_and(|rt| due(rt.gun_probe_frame));
                    if (primary || alternate) && self.motion_rules.enhanced()
                        && GroundRole::of(o) == Some(GroundRole::Vehicle)
                        && let Some(assets) = presentation_effects.pristine_bones
                    {
                        use crate::assets::pristine_bones::GunProbe;
                        let draws = o.get_template()
                            .authored_draw_models_for_conditions(o.model_condition_bits);
                        let scale = o.drawable_instance_scale;
                        for (alt, rt) in [
                            (false, primary.then_some(&mut o.turret_runtime)),
                            (true, o.alt_turret_runtime.as_mut().filter(|_| alternate)),
                        ] {
                            let Some(rt) = rt else { continue };
                            let weapons = rt.controlled_weapon_slots;
                            let mut pending = false;
                            let gun = draws.as_ref().and_then(|draws| draws.iter().find_map(|draw| {
                                match assets.barrel_bounds(draw, scale, alt, weapons) {
                                    GunProbe::Ready(shape) => shape,
                                    GunProbe::Pending => { pending = true; None }
                                }
                            }));
                            if let Some(gun) = gun {
                                self.max_gun_reach = self.max_gun_reach.max(gun.sweep_radius());
                            }
                            rt.gun = gun;
                            rt.gun_probe_frame = (pending && gun.is_none())
                                .then(|| logic_frame.saturating_add(15 + id.0 % 15));
                        }
                    }
                    (main_candidate, alt_candidate)
                }
                None => continue,
            };
            if run_main {
                let _ = self.tick_turret_state_machine_for_index_with_effects(
                    id,
                    0,
                    current_time,
                    logic_frame,
                    presentation_effects,
                )?;
            }
            if check_alt {
                let still_should_alt = !run_main
                    || self.objects.get(&id).is_some_and(|o| {
                        let disabled = o.status.disabled_paralyzed
                            || o.status.disabled_unmanned
                            || o.status.disabled_emp
                            || o.status.disabled_subdued
                            || o.status.disabled_hacked;
                        o.is_alive()
                            && !disabled
                            && o.alt_turret_runtime.is_some()
                            && o.alt_turret_ai.as_ref().is_some_and(|ai| {
                                ai.turret_enabled || ai.turret_substate == TurretSubState::Recenter
                            })
                    });
                if still_should_alt {
                    let _ = self.tick_turret_state_machine_for_index_with_effects(
                        id,
                        1,
                        current_time,
                        logic_frame,
                        presentation_effects,
                    )?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn tick_turret_aim(
        &mut self,
        unit_id: ObjectId,
        max_rate_modifier: f32,
    ) -> AttackAimResult {
        self.tick_turret_aim_with_effects(unit_id, max_rate_modifier, &mut Default::default())
            .expect("valid explicit standalone aim fixture")
    }

    pub fn tick_turret_aim_with_effects(
        &mut self,
        unit_id: ObjectId,
        max_rate_modifier: f32,

        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        Ok({
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return Ok(AttackAimResult::Failure);
            };
            seed_host_turret_extra(&mut owner.turret_runtime, owner.turret_ai.turret_turn_rate_rad);
            let (
                victim_pos,
                has_object,
                victim_immobile,
                victim_ground,
                under_construction,
                tmpl,
                turn_rate,
                geom_h,
                unit_pos,
            ) = {
                let Some(u) = self.objects.get(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                if !u.turret_ai.turret_enabled {
                    return Ok(AttackAimResult::Failure);
                }
                let kind = u.turret_target_kind();
                let pos_tgt = u.turret_runtime.target_pos;
                match (u.turret_ai.turret_target_id, kind, pos_tgt) {
                    (Some(tid), _, _) => {
                        let Some(v) = self.objects.get(&tid) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        if !v.is_alive() || v.status.destroyed {
                            return Ok(AttackAimResult::Failure);
                        }
                        let raw = if host_template_is_bridge(&v.template_name)
                            || v.template_name.eq_ignore_ascii_case("Bridge")
                        {
                            nearer_bridge_attack_point(
                                u.get_position(),
                                v.get_position(),
                                v.selection_radius,
                            )
                        } else {
                            v.get_position()
                        };
                        let aim = v.apply_sneaky_targeting_offset(raw, self.frame);

                        (
                            aim,
                            true,
                            v.is_kind_of(KindOf::Immobile) || v.is_kind_of(KindOf::Structure),
                            !v.is_kind_of(KindOf::Aircraft),
                            u.status.under_construction,
                            u.template_name.clone(),
                            u.turret_ai.turret_turn_rate_rad,
                            u.selection_radius.max(10.0),
                            u.get_position(),
                        )
                    }
                    (None, HostTurretTargetKind::Position, Some(p)) => (
                        p,
                        false,
                        true,
                        true,
                        u.status.under_construction,
                        u.template_name.clone(),
                        u.turret_ai.turret_turn_rate_rad,
                        u.selection_radius.max(10.0),
                        u.get_position(),
                    ),
                    _ => return Ok(AttackAimResult::Failure),
                }
            };
            // TurretAI.cpp1028: targeter registration precedes prevention, with
            // canonical receiver loans released across authored Drawable construction.
            let target_id = self.objects.get(&unit_id).and_then(|u| u.turret_ai.turret_target_id);
            let target_preventing = if let Some(target_id) = target_id {
                if !self.admit_current_jet_targeter_with_effects(
                    target_id,
                    unit_id,
                    presentation_effects,
                )? {
                    return Ok(AttackAimResult::Failure);
                }
                self.objects
                    .get(&target_id)
                    .is_some_and(|target| target.is_temporarily_preventing_aim_success(self.frame))
            } else {
                false
            };
            let _ = (under_construction, tmpl, turn_rate);
            let now = self.frame;
            let (
                sweep,
                sweep_mod,
                sweep_on,
                allows_pitch,
                fire_pitch,
                min_pitch,
                ground_pitch,
                pitch_rate,
                preventing,
            ) = {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                let selected_slot = owner.selected_weapon_slot().unwrap_or(0) as usize;
                (|e: &mut HostTurretExtra| {
                    let slot = selected_slot;
                    let i = slot.min(2);
                    let sweep = e.fire_angle_sweep[i];
                    let sweep_on =
                        sweep > 0.0 && e.enable_sweep_until != 0 && now < e.enable_sweep_until;
                    (
                        sweep,
                        e.sweep_speed_mod[i],
                        sweep_on,
                        e.allows_pitch,
                        e.fire_pitch,
                        e.min_pitch,
                        e.ground_unit_pitch,
                        e.pitch_rate,
                        e.preventing_aim,
                    )
                })(&mut owner.turret_runtime)
            };

            let Some(u) = self.objects.get_mut(&unit_id) else {
                return Ok(AttackAimResult::Failure);
            };
            u.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
            // PartitionManager.cpp:3516-3555 uses the signed XY cross product.
            // Swapping Y and Z reverses yaw. Keep body steering in host space,
            // but aim in the same Z-up space as the turret bone and launch pose.
            let rel_world = -u.relative_angle_2d_to(victim_pos);
            let mut aim_angle = rel_world;
            let mut rate_mod = max_rate_modifier.max(0.01);
            if sweep > 0.0 && sweep_on {
                let pos_sweep = (|e: &mut HostTurretExtra| e.positive_sweep)(&mut u.turret_runtime);
                if pos_sweep {
                    aim_angle += sweep;
                } else {
                    aim_angle -= sweep;
                }
                rate_mod *= sweep_mod.max(0.01);
            }
            let from = (u.turret_ai.turret_angle_deg, u.turret_ai.turret_pitch_deg);
            let mut turn_aligned =
                u.turn_turret_towards_angle_rad(aim_angle, rate_mod, TURRET_REL_THRESH_RAD);
            if sweep > 0.0 {
                if turn_aligned {
                    (|e: &mut HostTurretExtra| {
                        e.positive_sweep = !e.positive_sweep;
                    })(&mut u.turret_runtime);
                }
                let turret_rad = u.turret_ai.turret_angle_deg.to_radians();
                let angle_diff = Object::normalize_angle_rad(rel_world - turret_rad);
                turn_aligned = angle_diff.abs() < sweep;
            }

            let mut pitch_aligned = true;
            if allows_pitch {
                let desired = if fire_pitch > 0.0 {
                    fire_pitch
                } else {
                    let mut v = victim_pos - unit_pos;
                    v.y -= geom_h * 0.5;
                    let len = v.length();
                    let actual = if len > 0.0 { (v.y / len).asin() } else { 0.0 };
                    let mut desired = actual.max(min_pitch);
                    if ground_pitch > 0.0 && (!has_object || victim_immobile || victim_ground) {
                        let range = u
                            .selected_weapon_slot()
                            .and_then(|s| {
                                u.weapon_slot(s).map(|w| {
                                    u.attack_range_with_solo_set(w.range, &self.solo_weapon_bonus_set)
                                })
                            })
                            .unwrap_or(1.0)
                            .max(1.0);
                        let dist = v.length();
                        desired = (actual + ground_pitch * (dist / range)).max(min_pitch);
                    }
                    desired
                };
                let pitch_mod = if u.turret_ai.turret_turn_rate_rad > 1e-6 {
                    (pitch_rate / u.turret_ai.turret_turn_rate_rad).max(0.01)
                } else {
                    1.0
                };
                pitch_aligned = u.turn_turret_towards_pitch_rad(desired, pitch_mod);
                (|e: &mut HostTurretExtra| {
                    e.play_pitch_sound = !pitch_aligned;
                })(&mut u.turret_runtime);
            }

            let range_ok = {
                let Some(slot) = u.selected_weapon_slot() else {
                    return Ok(AttackAimResult::Failure);
                };
                u.is_within_attack_range_pos_for_slot_with_solo_set(
                    slot,
                    victim_pos,
                    &self.solo_weapon_bonus_set,
                )
            };

            if self.admit_turret_turn(unit_id, from) && turn_aligned && pitch_aligned && range_ok && !preventing && !target_preventing {
                AttackAimResult::Success
            } else {
                AttackAimResult::Continue
            }
        })
    }

    #[cfg(test)]
    pub fn attack_aim_at_target_enter(&mut self, unit_id: ObjectId) -> bool {
        self.attack_aim_at_target_enter_with_effects(unit_id, &mut Default::default())
            .expect("valid explicit standalone attack fixture")
    }

    pub fn attack_aim_at_target_enter_with_effects(
        &mut self,
        unit_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        Ok({
            let (alive, has_wpn, tid) = {
                let Some(u) = self.objects.get(&unit_id) else {
                    return Ok(false);
                };
                (
                    u.is_alive(),
                    u.weapon.is_some()
                        || u.secondary_weapon.is_some()
                        || u.tertiary_weapon.is_some(),
                    u.target,
                )
            };
            if !alive || !has_wpn {
                return Ok(false);
            }
            let mut entered_attack = false;
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.set_status_aiming_weapon(true);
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
            // C++ AIAttackAimAtTargetState sets turret target when tur != INVALID.
            if let Some(vid) = tid {
                if !self.admit_current_jet_targeter_with_effects(
                    vid,
                    unit_id,
                    presentation_effects,
                )? {
                    return Ok(false);
                }
                self.set_turret_target_object(unit_id, Some(vid), false);
            }
            true
        })
    }

    /// C++ AIAttackAimAtTargetState::onExit residual.
    pub fn attack_aim_at_target_exit(&mut self, unit_id: ObjectId) {
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.status.is_aiming_weapon = false;
        }
    }

    /// C++ AIAttackAimAtTargetState::update residual (body turn, no turret).
    ///
    /// Turns in place toward victim using AcceptableAimDelta; returns Success
    /// when |relAngle| < aimDelta.
    #[cfg(test)]
    pub fn attack_aim_at_target_update(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        max_turn_rad: f32,
    ) -> AttackAimResult {
        self.attack_aim_at_target_update_with_effects(
            unit_id,
            victim_id,
            max_turn_rad,
            &mut Default::default(),
        )
        .expect("valid explicit standalone aim fixture")
    }

    pub fn attack_aim_at_target_update_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        max_turn_rad: f32,

        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        Ok({
            // Snapshot victim position + liveness.
            let victim_pos = {
                let Some(v) = self.objects.get(&victim_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                if !v.is_alive() || v.status.destroyed {
                    return Ok(AttackAimResult::Failure);
                }
                v.get_position()
            };

            // Ensure turret tracks the same victim (C++ setTurretTargetObject).
            self.set_turret_target_object(unit_id, Some(victim_id), false);

            // AIStates.cpp:4998-5020: a weapon on a turning turret never succeeds
            // through body AIM. Its ordinary turret update owns rotation and FIRE.
            // Zero-turn/fake turrets and slots outside that turret still fall through.
            let turning_turret = self.objects.get(&unit_id).is_some_and(|u| {
                u.is_alive()
                    && u.selected_weapon_slot()
                        .is_some_and(|slot| u.is_weapon_slot_on_turret(slot))
                    && u.turret_ai.turret_turn_rate_rad != 0.0
            });
            if turning_turret {
                return Ok(AttackAimResult::Continue);
            }

            let (body_aimed, turret_enabled) = {
                let Some(u) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                if !u.is_alive() {
                    return Ok(AttackAimResult::Failure);
                }
                if u.weapon.is_none() && u.secondary_weapon.is_none() && u.tertiary_weapon.is_none()
                {
                    return Ok(AttackAimResult::Failure);
                }
                u.set_status_aiming_weapon(true);
                u.note_attack_target_with_operation(
                    victim_id,
                    &mut self.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                {}
                let Some(slot) = u.selected_weapon_slot() else {
                    return Ok(AttackAimResult::Failure);
                };
                let body_aimed = u.turn_toward_position_with_operation(
                    victim_pos,
                    slot,
                    max_turn_rad.max(0.05),
                    self.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                (body_aimed, u.turret_ai.turret_enabled)
            };

            // C++ body-aim path: if no turret turn rate, body alignment is enough.
            // When turret enabled, both body (or immobile) and turret must align.
            let turret_res = if turret_enabled {
                self.tick_turret_aim_with_effects(unit_id, 1.0, presentation_effects)?
            } else {
                AttackAimResult::Success
            };

            let turret_ok = matches!(turret_res, AttackAimResult::Success);
            if body_aimed && turret_ok {
                // AIStates.cpp5064 repeats admission after body alignment before
                // observing Jet's temporary aim prevention.
                if !self.admit_current_jet_targeter_with_effects(
                    victim_id,
                    unit_id,
                    presentation_effects,
                )? {
                    return Ok(AttackAimResult::Failure);
                }
                if self
                    .objects
                    .get(&victim_id)
                    .is_some_and(|target| target.is_temporarily_preventing_aim_success(self.frame))
                {
                    return Ok(AttackAimResult::Continue);
                }
                return Ok(AttackAimResult::Success);
            }
            // AIStates.cpp:5076-5105: mobile attackers pursue; held shooters
            // must reacquire if even the target edge is out of reach.
            if let Some(source) = self.objects.get(&unit_id)
                && source.status.disabled_held
                && !source.selected_weapon_slot().is_some_and(|slot| {
                    self.objects.get(&victim_id).is_some_and(|victim| {
                        source.is_within_attack_range_for_slot_with_solo_set(
                            slot,
                            victim,
                            &self.solo_weapon_bonus_set,
                        )
                    })
                })
            {
                return Ok(AttackAimResult::Failure);
            }
            // Still turning body or turret.
            if matches!(turret_res, AttackAimResult::Failure) && !body_aimed {
                return Ok(AttackAimResult::Failure);
            }
            AttackAimResult::Continue
        })
    }

    pub fn attack_fire_weapon_enter(&mut self, unit_id: ObjectId) -> bool {
        let Some(unit) = self.objects.get(&unit_id).filter(|unit| unit.is_alive()) else {
            return false;
        };
        let reveal_on_prefire = unit.is_undetected_defector()
            && unit.current_weapon_prefire_due(self.frame, |slot| {
                self.receiving_weapon_bonus_fields_for_slot(unit, slot).2
            });
        let Some(unit) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        unit.set_status_firing_weapon(true);
        if reveal_on_prefire {
            unit.blow_defector_cover();
        }
        unit.set_status_attacking(true);
        if !matches!(
            unit.ai_state(),
            AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
        ) {
            unit.set_ai_state(
                AIState::Attacking,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        true
    }

    /// C++ AIAttackFireWeaponState::onExit residual — clear IS_FIRING_WEAPON.
    pub fn attack_fire_weapon_exit(&mut self, unit_id: ObjectId) {
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.status.is_firing_weapon = false;
        }
    }

    /// C++ AIAttackFireWeaponState::update residual — fire once at victim.
    ///
    /// Object path only (ground attack uses fire_at with a dummy/position path later).
    pub fn attack_fire_weapon_update(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
    ) -> AttackFireResult {
        self.attack_fire_weapon_update_with_effects(
            unit_id,
            victim_id,
            current_time,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn attack_fire_weapon_update_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> AttackFireResult {
        self.attack_fire_weapon_update_checked_with_effects(unit_id, victim_id, current_time, presentation_effects)
            .expect("receiving projectile admission failed")
    }

    fn attack_fire_weapon_update_checked_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackFireResult> {
        // Snapshot checks without holding mut.
        let (alive, can_fire_now, pre_continue, in_range) = {
            let Some(atk) = self.objects.get(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            if !atk.is_alive() {
                return Ok(AttackFireResult::Failure);
            }
            let Some(vic) = self.objects.get(&victim_id) else {
                return Ok(AttackFireResult::Failure);
            };
            if !vic.is_alive() || vic.status.destroyed {
                return Ok(AttackFireResult::Failure);
            }
            let pre_continue = atk.pre_attack_target == Some(victim_id)
                && atk.pre_attack_ready_at > current_time + 1e-6;
            let can = atk.can_fire_with_solo_set(current_time, &self.solo_weapon_bonus_set);
            let Some(slot) = atk.selected_weapon_slot() else {
                return Ok(AttackFireResult::Failure);
            };
            let range_ok = atk.is_within_attack_range_for_slot_with_solo_set(
                slot,
                vic,
                &self.solo_weapon_bonus_set,
            );
            (true, can, pre_continue, range_ok)
        };
        let _ = alive;
        if pre_continue {
            return Ok(AttackFireResult::Continue);
        }
        if !can_fire_now {
            // Try fire_at anyway — it may arm pre-attack.
        }
        if !in_range && !pre_continue {
            // Still allow fire_at to arm pre-attack if can_fire and target set.
            // Out of range without wind-up => failure.
            let Some(atk) = self.objects.get(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            if atk.pre_attack_ready_at <= 0.0 {
                return Ok(AttackFireResult::Failure);
            }
        }

        // The nested AttackStateMachine is an active weapon path separate
        // from update_combat.  Gate the actual discharge here as well so a
        // DeployStyle unit that reached FIRE before unpacking cannot bypass
        // the parsed DeployStyleAIUpdate state machine.  Do not start an
        // unpack merely for an out-of-range approach.
        if in_range && !self.ensure_deploy_style_ready_to_fire(unit_id) {
            return Ok(AttackFireResult::Continue);
        }

        let victim_infantry = self
            .objects
            .get(&victim_id)
            .is_some_and(|v| v.is_kind_of(KindOf::Infantry));

        let projectile_team_id = self
            .objects
            .get(&unit_id)
            .and_then(|object| object.owner_player_id)
            .and_then(|player_id| self.host_default_team_id(player_id));
        {
            let Some(u) = self.objects.get_mut(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            u.set_status_firing_weapon(true);
            u.note_attack_target_with_operation(
                victim_id,
                &mut self.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            let entered_attack = !matches!(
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
            u.set_status_attacking(true);
            {}
        }
        let Some((rates, bonuses)) = self.objects.get(&unit_id).map(|unit| {
            let bonuses = std::array::from_fn(|slot| {
                self.receiving_weapon_bonus_fields_for_slot(unit, slot as u8)
            });
            (bonuses.map(|fields| fields.2), bonuses)
        }) else {
            return Ok(AttackFireResult::Failure);
        };
        let prepared = {
            let Some(u) = self.objects.get_mut(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            u.prepare_autonomous_weapon_shot_with_operation_and_solo_set(
                victim_id,
                current_time,
                victim_infantry,
                self.frame,
                &mut self.combat_system.fire_sound_loop_events,
                &mut self.attack_events,
                self.weapon_definitions
                    .as_ref()
                    .map(|_| &self.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                &self.solo_weapon_bonus_set,
                rates,
                bonuses,
                &self.logic_random,
                projectile_team_id,
            )
        };

        if let Some((slot, shot)) = prepared {
            self.deliver_and_commit_authored_shot(unit_id, slot, shot, presentation_effects)?;
            // max_shots_to_fire is decremented inside the accepted Object
            // shot (C++ Weapon::m_maxShotCount).
            Ok(AttackFireResult::Success)
        } else {
            // fire_at false: either pre-attack armed or cannot fire.
            let Some(u) = self.objects.get(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            if u.pre_attack_ready_at > current_time + 1e-6 {
                Ok(AttackFireResult::Continue)
            } else {
                Ok(AttackFireResult::Failure)
            }
        }
    }

    pub fn attack_can_fire_at(
        &self,
        attacker_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
        require_los: bool,
    ) -> bool {
        let Some(atk) = self.objects.get(&attacker_id) else {
            return false;
        };
        let Some(vic) = self.objects.get(&victim_id) else {
            return false;
        };
        if !atk.is_alive() || !vic.is_alive() {
            return false;
        }
        if !atk.can_fire_with_solo_set(current_time, &self.solo_weapon_bonus_set) {
            return false;
        }
        if !atk.has_max_shots_remaining() {
            return false;
        }
        // This read-only query cannot begin an unpack transition, but it must
        // still reject a weapon whose exact parsed DeployStyleAIUpdate module
        // is not ReadyToAttack. The mutating fire paths start that transition
        // only after their target/range checks.
        let source_has_deploy_style = atk.get_template().deploy_style_metadata.is_some();
        let runtime_deploy_ready = atk
            .deploy_style
            .as_ref()
            .is_some_and(|deploy| deploy.is_ready_to_attack());
        if (source_has_deploy_style && !runtime_deploy_ready)
            || (!source_has_deploy_style && atk.deploy_style.is_some())
        {
            return false;
        }
        let Some(slot) = atk.selected_weapon_slot() else {
            return false;
        };
        if !atk.is_within_attack_range_for_slot_with_solo_set(
            slot,
            vic,
            &self.solo_weapon_bonus_set,
        ) {
            return false;
        }
        let to = vic.get_position();
        if require_los && self.attack_view_blocked(attacker_id, Some(victim_id), to) {
            return false;
        }
        true
    }

    /// C++ AIUpdateInterface::privateMoveToPosition residual.
    pub fn private_move_to_position(&mut self, unit_id: ObjectId, pos: glam::Vec3) -> bool {
        let from_player = self.objects.get(&unit_id).is_some_and(|u| {
            u.last_command_source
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
        let frame = self.frame;
        let landed_chinook = u.chinook_ai.as_ref().is_some_and(|ai| {
            ai.flight_status
                == generals_sim::chinook::ChinookFlightStatus::Landed
        });
        let adjusts = !u.is_parachuting()
            && !landed_chinook
            && !(u.chinook_ai.is_some() && u.allow_invalid_position)
            && !u.ultra_accurate;
        let surfaces = if u.locomotor_surfaces != 0 {
            u.locomotor_surfaces
        } else {
            generals_sim::pathfinding::SURFACE_GROUND
        };
        let crusher = u.crusher_level > 0;
        let radius = u.selection_radius;
        let player = u.owner_player_id;
        let level = if crusher { u.crusher_level.max(1) } else { 0 };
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
                    .layer_for_destination(pos, &ground_source)
            });
            if let Some(adjusted) = ({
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
                    self.pathfinding_system.grid.grid_to_world_on_layer(
                        adjusted,
                        layer,
                        &ground_source,
                    )
                })
            } else {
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
        let enter_model = if u.is_motive(self.frame) {
            let cell = self.pathfinding_system.grid.world_to_grid(u.get_position());
            let off_map = !self.pathfinding_system.grid.is_valid_pos(cell);
            let ground_cliff = self.pathfinding_system.grid.cell_type(cell)
                == generals_sim::pathfinding::PathfindCellType::Cliff;
            let cliff = if off_map {
                true
            } else if u.pathfind_layer > 1 {
                match self
                    .pathfinding_system
                    .grid
                    .layer_cell_type(u.pathfind_layer, cell)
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
                && object.last_command_source
                    == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI
                && object.transport_movement().state.is_some()
        });
        if temporary_transport {
            self.suspend_transport_for_temporary_move(unit_id);
        }
        let delayed = if let Some(u) = self.objects.get_mut(&unit_id) {
            u.is_blocked = false;
            let from_ai = u.last_command_source
                == crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            if u.unit_ai_runtime.machine_locked() && (was_idle || !from_ai) {
                u.num_frames_blocked = 0;
                u.is_blocked_and_stuck = false;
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
                        deadline: self.frame.wrapping_add(600),
                        goal,
                        saved_destination: u.requested_destination,
                        saved_path_goal: u.path_goal_position,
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
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            u.set_adjust_destinations(!u.ultra_accurate);
            u.try_one_more_repath = true;
            u.start_move_at_frame(self.frame);
            u.set_status_moving(true);
            u.num_frames_blocked = 0;
            u.is_blocked_and_stuck = false;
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
            u.is_final_goal = adjusts;
            delayed
        } else {
            return false;
        };
        self.resolve_installed_path_layers(unit_id);
        if delayed {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.is_blocked = false;
                u.num_frames_blocked = 0;
                u.is_blocked_and_stuck = false;
                u.path_extra_distance = 0.0;
                u.desired_speed = 999_999.0;
                u.set_status_moving(true);
            }
            self.start_move_sound(unit_id);
            return true;
        }
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.is_blocked = false;
            u.num_frames_blocked = 0;
            u.is_blocked_and_stuck = false;
        }
        // C++ AIUpdateInterface::requestPath: a unit that can fly and is not on
        // the ground takes computeQuickPath (getAircraftPath) immediately and
        // never queues a pathfind; everything else searches.
        let ok = self.try_install_flying_quick_path(unit_id, goal)
            || self.request_object_path(unit_id, goal);
        if ok {
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.desired_speed = 999_999.0;
            }
            self.start_move_sound(unit_id);
        } else if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_status_moving(false);
            u.end_temporary_move_overlay(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            u.ignored_obstacle_id = None;
            u.set_locomotor_goal_none();
            if was_idle {
                u.path_goal_position = None;
                u.requested_destination = None;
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

    /// C++ AIUpdateInterface::privateStop residual.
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
            u.target = None;
            u.target_location = None;
        }

        u.set_status_force_attack(false);
        u.ignored_obstacle_id = None;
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

    /// C++ AIAttackApproachTargetState::computePath residual.
    ///
    /// Returns true if approach path is valid/in-progress (stay in approach).
    /// Returns false if should leave approach (no weapon / should pursue).
    pub fn attack_approach_compute_path(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        fixed_pos: Option<glam::Vec3>,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.frame;
        let (mobile, stuck, waiting, path_empty, approach_ts, prev_vic, has_weapon, from) = {
            let Some(u) = self.objects.get(&unit_id) else {
                return Ok(false);
            };
            if !u.can_move() {
                return Ok(false);
            }
            (
                true,
                u.is_blocked_and_stuck,
                u.waiting_for_path,
                u.movement.path.is_empty(),
                u.approach_timestamp(),
                u.prev_victim_pos(),
                u.weapon.is_some() || u.secondary_weapon.is_some() || u.tertiary_weapon.is_some(),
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
                nearer_bridge_attack_point(from, raw, victim.selection_radius)
            } else {
                raw
            };
            let vic_r = (*victim.geometry_info()).bounding_circle_radius();
            let (min_range, max_range, src_r, is_contact, source_orientation, source_above) = self
                .objects
                .get(&unit_id)
                .map(|u| {
                    // C++ computeApproachTarget runs on the firing Weapon after chooseBest.
                    let slot = u.selected_weapon_slot();
                    let w = slot.and_then(|s| u.weapon_slot(s));
                    let (min_r, max_r) = w
                        .map(|w| {
                            (
                                generals_sim::weapon::minimum_attack_range(w.min_range),
                                u.attack_range_with_solo_set(w.range, &self.solo_weapon_bonus_set),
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
                    u.no_slow_down_as_approaching_dest = true;
                } else {
                    // C++ setAdjustsDestination(true) before requestPath(&goal, false).
                    // A deferred request never reaches the path_ok write.
                    u.set_adjust_destinations(true);
                }
                u.is_final_goal = false;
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

    /// C++ AIUpdateInterface::requestAttackPath residual.
    ///
    /// Rate-limits repath (<3 frames → queue 2s). On accept, runs findAttackPath.
    pub fn request_attack_path(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        victim_pos: glam::Vec3,
    ) -> generals_sim::GameLogicResult<bool> {
        let frame = self.frame;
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
        if self.map_loaded {
            // requestAttackPath queues even aircraft. Retain an old installed
            // path and waiting until doPathfind consumes this request.
            return Ok(self.queue_initialized_path_request(unit_id));
        }
        let Some(request) = self.initialized_path_request(unit_id) else {
            return Ok(false);
        };
        self.resolve_initialized_path_request(request)
    }

    /// C++ AIUpdateInterface::privateAttackObject residual.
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
            .map(|source| std::sync::Arc::downgrade(&source.visual_draw_identity_token))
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

    /// C++ AIUpdateInterface::requestPath residual.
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
            || obj.object_type == crate::game_logic::ObjectType::Aircraft;
        let surfaces = if obj.locomotor_surfaces != 0 {
            obj.locomotor_surfaces
        } else {
            Object::default_locomotor_surfaces_for_template(&obj.thing().template)
        };
        let is_crusher = obj.crusher_level > 0;
        let unit_radius = obj.selection_radius;
        let is_final = obj.is_final_goal;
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
                    start,
                    dest,
                    self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                        self.objects.lookup(&id).is_some_and(|obj| {
                            self.pathfinding_system
                                .adjust_to_possible_destination_for_inputs(
                                    obj,
                                    self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
                            start,
                            dest,
                            self.objects.read().with_players(&self.players).with_team_factory(&self.team_factory),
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
            obj.request_path_at_frame(dest, waypoints, self.frame);
            obj.path_timestamp = self.frame;
            true
        } else {
            false
        };
        if ok && self.objects.get(&id).is_some_and(|obj| obj.is_final_goal) {
            if let Some(last) = last_node {
                self.register_path_goal(id, last);
            }
        }
        ok
    }
}

impl GameLogic {
    pub(crate) fn resolve_owned_turret_targets_after_load(
        &mut self,
    ) -> crate::save_load::SaveLoadResult<()> {
        // Scalar TRAI/OXOB tails run after component decoding. Validate their
        // final combined goal before deriving any team or admitting the candidate.
        for owner in self.objects.registered_values() {
            if owner.turret_ai.turret_target_id.is_some() && owner.turret_runtime.target_pos.is_some() {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "object {} has both turret object and position goals",
                    owner.id.0
                )));
            }
        }
        let teams: Vec<_> = self
            .objects
            .registered()
            .map(|(id, owner)| {
                (
                    *id,
                    owner
                        .turret_ai.turret_target_id
                        .and_then(|target| self.objects.get(&target).map(|v| v.team)),
                )
            })
            .collect();
        for (id, team) in teams {
            if let Some(owner) = self.objects.get_mut(&id) {
                owner.turret_runtime.victim_team = team;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "turret_owner_tests.rs"]
mod turret_owner_tests;

/// C++ AIStates.cpp:1096-1100 outOfWeaponRangeObject: an object that is
/// KINDOF_SPAWNS_ARE_THE_WEAPONS is treated as on the ground (view-block check).
fn spawns_are_the_weapons_forces_on_ground(obj: &Object) -> bool {
    obj.is_kind_of(crate::game_logic::KindOf::SpawnsAreTheWeapons)
}

#[cfg(test)]
mod spawns_are_the_weapons_on_ground_tests {
    use super::spawns_are_the_weapons_forces_on_ground;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn out_of_range_on_ground_uses_spawns_are_the_weapons_kindof_not_name() {
        let mut kind_t = ThingTemplate::new("GLAHiveSite");
        kind_t.add_kind_of(KindOf::SpawnsAreTheWeapons);
        let kind_obj = Object::new(kind_t, ObjectId(1), Team::GLA);
        assert!(
            spawns_are_the_weapons_forces_on_ground(&kind_obj),
            "KINDOF_SPAWNS_ARE_THE_WEAPONS forces onGround (AIStates.cpp:1096)"
        );
        let name_t = ThingTemplate::new("GLAStingerSiteLookalike");
        let name_obj = Object::new(name_t, ObjectId(2), Team::GLA);
        assert!(
            !spawns_are_the_weapons_forces_on_ground(&name_obj),
            "a Stinger-named object without the kindof must not be forced onGround"
        );
    }
}
