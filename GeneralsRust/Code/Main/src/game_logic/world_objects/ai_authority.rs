//! Host objects `impl GameLogic` — `ai_authority`.
//! AI behavior, stop_attack, health authority write. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    #[cfg(test)]
    /// Process AI behavior for a single object
    /// Enhanced with proper enemy detection, attack decisions, and movement
    pub(in super::super) fn process_ai_behavior(
        &mut self,
        object_id: ObjectId,
        ai_state: AIState,
        target_id: Option<ObjectId>,
        position: Vec3,
        team: Team,
        can_attack: bool,
        frame: u32,
        dt: f32,
    ) -> Option<AICommand> {
        self.process_ai_behavior_with_effects(
            object_id,
            ai_state,
            target_id,
            position,
            team,
            can_attack,
            frame,
            dt,
            &mut Default::default(),
        )
    }
    pub(in super::super) fn process_ai_behavior_with_effects(
        &mut self,
        object_id: ObjectId,
        ai_state: AIState,
        target_id: Option<ObjectId>,
        position: Vec3,
        team: Team,
        can_attack: bool,
        frame: u32,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<AICommand> {
        let should_scan =
            |interval: u32| -> bool { interval > 0 && frame.is_multiple_of(interval) };
        let ai_auto_engage_paused = self.skirmish_ai_auto_engage_paused(object_id);

        if matches!(ai_state, AIState::AttackMoving) {
            if self
                .objects
                .get(&object_id)
                .is_some_and(|o| o.is_out_of_special_reload_ammo(frame))
            {
                if let Some(o) = self.objects.get_mut(&object_id) {
                    o.aircraft.flights.return_to_base_requested = true;
                    o.motion.navigation.is_attack_path = false;
                }
                return Some(AICommand::SetAIState {
                    object_id,
                    state: AIState::Idle,
                });
            }
            // A held victim skips the parent move. Do not clear the locomotor
            // goal here: movement already ran, and nothing reinstalls a chase
            // goal before the next locomotor. The acquire path clears it once.
            if target_id.is_some() {
                return None;
            }
            if self.try_idle_crate_pickup(object_id) {
                return None;
            }
            // C++ AIAttackMoveToState uses getNextMoodTarget, not a 200wu nearest scan.
            let force_mood = self
                .objects
                .get(&object_id)
                .is_some_and(|o| o.orders.next_mood_check_time == 0);
            // Stagger the outer poll across the formation. The unit's own
            // mood deadline still gates the scan. Preserve immediate first
            // contact and the original clock for classic games.
            let poll = if self.rules.motion_rules.enhanced() {
                frame % 6 == object_id.0 % 6
            } else {
                should_scan(20)
            };
            if can_attack && !ai_auto_engage_paused && (poll || force_mood) {
                if let Some(enemy_id) = self.get_next_mood_target(object_id, true, false) {
                    // C++ AIAttackMoveToState::update: friend_endingMove +
                    // setGoalObject + AI_ATTACK_OBJECT. No Hold / FindNewTarget
                    // second opinion.
                    return Some(AICommand::AttackTarget {
                        object_id,
                        target_id: enemy_id,
                    });
                }
            }
            return self.tick_attack_move_blocked_progress(object_id, frame);
        }

        if self.tick_persisted_face_with_effects(object_id, target_id, dt, frame, effects) {
            if matches!(ai_state, AIState::FacingObject | AIState::FacingPosition) {
                // C++ AIFaceState SUCCESS → AI_IDLE. Entry owns the immediate
                // Idle onEnter effects at this same transition point.
                self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)
                    .expect("Face completion retains its driving actor");
                return None;
            }
        } else if matches!(ai_state, AIState::FacingObject | AIState::FacingPosition) {
            return None;
        }

        // C++ AIAttackState / AIIdleState never auto-retreat on low HP.
        // Mood targeting (getNextMoodTarget) only issues aiAttackObject.

        match ai_state {
            AIState::Idle => {
                // C++ AIIdleState::update: mood acquire only (`try_mood_auto_acquire`).
                // Do not invent a 200-radius scan that bypasses Sleep/Passive/AutoAcquire.
                let _ = (can_attack, ai_auto_engage_paused, should_scan);
                None
            }

            AIState::GuardRetaliating | AIState::Attacking => {
                use crate::ai_decisions::{AIDecisionSystem, AttackDecision};

                let Some(current_target_id) = target_id else {
                    return Some(AICommand::StopAttack { object_id });
                };

                // Paused skirmish AI: do not chase new targets; drop combat.
                if ai_auto_engage_paused {
                    return Some(AICommand::StopAttack { object_id });
                }

                // AIStates.cpp:5554: AIAttackState owns victim completion and
                // ContinueAttackRange. Only retaliating guards use this scan.
                if ai_state == AIState::Attacking {
                    return None;
                }

                match AIDecisionSystem::should_attack(self, object_id, current_target_id) {
                    AttackDecision::Attack | AttackDecision::Hold | AttackDecision::Retreat => None,
                    AttackDecision::FindNewTarget => {
                        if !can_attack {
                            return Some(AICommand::StopAttack { object_id });
                        }
                        AIDecisionSystem::find_best_target(
                            self, object_id, position, team, 200.0, true, true, false,
                        )
                        .map(|target_id| AICommand::AttackTarget {
                            object_id,
                            target_id,
                        })
                        .or(Some(AICommand::StopAttack { object_id }))
                    }
                }
            }

            AIState::AttackMoving => None,

            AIState::Moving => None,

            // Native AI_PANIC owns its waypoint continuation in the
            // pre-locomotor phase; this autonomous command chooser must not
            // synthesize a competing command.
            AIState::Panic
            | AIState::Exiting
            | AIState::Uninitialized
            | AIState::Dead
            | AIState::JetReturningForLanding
            | AIState::JetReturnToDeadAirfield
            | AIState::JetCirclingDeadAirfield => None,

            AIState::Patrolling | AIState::Hunting => {
                // C++ AIHuntState::update — map-wide seek-and-destroy.
                // Leftover hunt.rs:257-259 / C++ AIHuntState::update: empty
                // clip (Raptor/MiG ReturnToBase) is STATE_FAILURE → RTB.
                if self.objects.get(&object_id).is_some_and(|o| {
                    o.is_out_of_ammo() && !o.is_kind_of(crate::game_logic::KindOf::Projectile)
                }) {
                    if let Some(o) = self.objects.get_mut(&object_id) {
                        // C++ JetAIUpdate intercepts hunt STATE_FAILURE.
                        if o.is_out_of_special_reload_ammo(frame)
                            || o.is_kind_of(crate::game_logic::KindOf::Aircraft)
                        {
                            o.aircraft.flights.return_to_base_requested = true;
                            o.motion.navigation.is_attack_path = false;
                        }
                        o.set_hunting(false);
                        o.release_weapon_lock(crate::game_logic::WeaponLockType::LockedTemporarily);
                    }
                    self.clear_unit_hunt_scan(object_id);
                    return Some(AICommand::SetAIState {
                        object_id,
                        state: AIState::Idle,
                    });
                }

                // C++ AIHuntState::update scans with no isAbleToAttack gate.
                // Scan clock is per-unit jitter, not global frame%30.
                #[cfg(test)]
                if std::env::var("HQ_DEBUG").is_ok() {
                    eprintln!(
                        "HQ_DEBUG patrolling id={:?} out_of_ammo={:?} paused={}",
                        object_id,
                        self.objects.get(&object_id).map(|o| o.is_out_of_ammo()),
                        ai_auto_engage_paused
                    );
                }
                if !ai_auto_engage_paused && self.hunt_acquire_scan_due(object_id, frame) {
                    let units_should_hunt = self.object_units_should_hunt(object_id);
                    #[cfg(test)]
                    if std::env::var("HQ_DEBUG").is_ok() {
                        eprintln!(
                            "HQ_DEBUG scan id={:?} should_hunt={} has_priority={} team_victim={:?} scanned={:?} hunting={:?}",
                            object_id,
                            self.object_units_should_hunt(object_id),
                            self.attack_priority_info_for(object_id).is_some(),
                            self.host_team_common_target(object_id),
                            self.find_closest_enemy(
                                object_id,
                                9999.9,
                                crate::game_logic::find_enemy_flags::CAN_ATTACK
                            ),
                            self.objects.get(&object_id).map(|o| o.is_hunting())
                        );
                    }
                    let has_priority = self.attack_priority_info_for(object_id).is_some();
                    let team_victim = self.host_team_common_target(object_id);
                    let victim = if team_victim.is_some() && !has_priority {
                        team_victim
                    } else {
                        let mut scanned = self.find_closest_enemy(
                            object_id,
                            9999.9,
                            crate::game_logic::find_enemy_flags::CAN_ATTACK,
                        );
                        if scanned.is_none() && units_should_hunt {
                            scanned = self.find_closest_enemy_ignoring_priority(
                                object_id,
                                9999.9,
                                crate::game_logic::find_enemy_flags::CAN_ATTACK,
                            );
                        }
                        if let (Some(team_id), Some(scanned_id)) = (team_victim, scanned) {
                            if has_priority {
                                let team_pri = self
                                    .objects
                                    .get(&team_id)
                                    .and_then(|t| {
                                        self.attack_priority_info_for(object_id)
                                            .map(|info| self.attack_priority_for_target(info, t))
                                    })
                                    .unwrap_or(0);
                                let scan_pri = self
                                    .objects
                                    .get(&scanned_id)
                                    .and_then(|t| {
                                        self.attack_priority_info_for(object_id)
                                            .map(|info| self.attack_priority_for_target(info, t))
                                    })
                                    .unwrap_or(0);
                                if team_pri >= scan_pri {
                                    Some(team_id)
                                } else {
                                    Some(scanned_id)
                                }
                            } else {
                                scanned
                            }
                        } else if scanned.is_none() {
                            team_victim
                        } else {
                            scanned
                        }
                    };
                    if team_victim.is_none() || has_priority {
                        // C++ writes setTeamTargetObject every hunt scan when
                        // attackCommonTarget (refresh or clear).
                        if self.team_wants_common_attack(object_id) {
                            self.set_host_team_common_target(object_id, victim);
                        }
                    }
                    // C++ AIHuntState::update: setGoalObject + AI_ATTACK_OBJECT.
                    // No Hold / should_attack wrap. Attack-object paths
                    // to the map-wide victim the same way attack-move does.
                    if let Some(enemy_id) = victim {
                        return Some(AICommand::AttackTarget {
                            object_id,
                            target_id: enemy_id,
                        });
                    }
                    let hunt_child = self.objects.get_mut(&object_id).and_then(|unit| {
                        if unit.retained_ai_root_state() != AIState::Hunting {
                            return None;
                        }
                        let child = unit.unit_ai_runtime.current_leaf_state();
                        if !unit.unit_ai_runtime.machine_locked() {
                            unit.unit_ai_runtime.set_machine_goal_object(None);
                            if child == AIState::Attacking {
                                // AIAttackState reports a missing goal before returning success.
                                unit.notify_jet_victim_is_dead(self.timing.frame);
                                unit.targeting.target = None;
                            }
                        }
                        Some(child)
                    });
                    if !units_should_hunt
                        && (hunt_child.is_some() || target_id.is_none())
                        && hunt_child.is_none_or(|child| {
                            matches!(child, AIState::Idle | AIState::Patrolling)
                        })
                    {
                        if let Some(o) = self.objects.get_mut(&object_id) {
                            o.set_hunting(false);
                            o.release_weapon_lock(
                                crate::game_logic::WeaponLockType::LockedTemporarily,
                            );
                        }
                        self.clear_unit_hunt_scan(object_id);
                        return Some(AICommand::SetAIState {
                            object_id,
                            state: AIState::Idle,
                        });
                    }
                }
                None
            }

            AIState::GuardingArea | AIState::GuardingObject => {
                // Guarding states are resolved in update_support_states() where guard anchors/radii
                // and target legality checks are available.
                None
            }

            AIState::Gathering => {
                // Resource gathering behavior: move to supply pile, collect, return to refinery.
                // This autonomous behavior just monitors state — actual resource accumulation
                // happens in the update loop via a separate phase.
                let gather_target_id = target_id;

                if let Some(source_id) = gather_target_id {
                    if let Some(source_obj) = self.objects.get(&source_id) {
                        let dist_to_source = position.distance(source_obj.get_position());
                        // The support states drive a collector to his dock.
                        let driven = self.objects.get(&object_id)
                            .is_some_and(|object| object.thing().template.docking.supply_truck_metadata.is_some());
                        if dist_to_source > 15.0 && !driven {
                            // Still moving toward the resource — keep going
                            return Some(AICommand::MoveTo {
                                object_id,
                                position: source_obj.get_position(),
                            });
                        }
                        // Close enough — the update loop handles accumulation.
                        // Check if full (stored_resources checked in update phase).
                        None
                    } else {
                        // Resource source no longer exists — go idle
                        Some(AICommand::SetAIState {
                            object_id,
                            state: AIState::Idle,
                        })
                    }
                } else {
                    Some(AICommand::SetAIState {
                        object_id,
                        state: AIState::Idle,
                    })
                }
            }

            AIState::Constructing | AIState::Repairing => {
                // Building or repairing - continue current task
                None
            }

            AIState::Docked | AIState::Garrisoned => {
                // Unit is inside another structure - no autonomous behavior
                None
            }

            AIState::AttackingGround => {
                // Artillery-style ground attack
                // Continue until command is cancelled
                None
            }

            AIState::SpecialAbility => {
                // Unit is using special ability
                // Continue until ability completes
                None
            }

            AIState::SeekingRepair => {
                // Unit is looking for repair facility
                // Would pathfind to nearest repair bay
                None
            }

            AIState::SeekingHealing => {
                // Legacy save ordinal only. GetHealed now uses AI_ENTER/HealContain;
                // no autonomous proximity-heal behavior is attached to this state.
                None
            }

            AIState::Entering => {
                // Unit is entering a transport or garrison
                None
            }

            AIState::Docking => {
                // Unit is docking with a structure (harvester to refinery, etc)
                None
            }

            AIState::ReturningResources => {
                // Under way, the support states drive: they claim the depot's
                // dock and set the course to it. A second course from here
                // restarted the first on every tick, and trucks never moved.
                let owner_player_id = self
                    .objects
                    .get(&object_id)
                    .and_then(|object| self.player_owner_for_host_object(object));
                if let Some(center_id) = self.preferred_supply_center_or_nearest(
                    object_id,
                    team,
                    owner_player_id,
                    position,
                ) {
                    let driven = self.objects.get(&object_id)
                        .is_some_and(|object| object.thing().template.docking.supply_truck_metadata.is_some());
                    if let Some(dest) = self.objects.get(&center_id).filter(|_| !driven).map(|c| c.get_position()) {
                        if position.distance(dest)
                            > crate::game_logic::host_repair::DOZER_MIN_ACTION_TOLERANCE
                        {
                            self.path_approach_with_state(
                                object_id,
                                dest,
                                AIState::ReturningResources,
                            );
                        }
                    }
                } else {
                    // No reachable friendly center — C++ WantingState returns
                    // STATE_FAILURE and the truck regroups; go idle.
                    return Some(AICommand::SetAIState {
                        object_id,
                        state: AIState::Idle,
                    });
                }
                None
            }

            AIState::Capturing => {
                // Unit is capturing enemy structure
                // Continue until capture completes
                None
            }

            AIState::FacingObject | AIState::FacingPosition => None,
        }
    }

    /// Leftover `AIFaceState::update` + ANGLE `locoUpdate_moveTowardsAngle`.
    /// Returns true when Face just succeeded or the goal vanished.
    fn tick_persisted_face_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: Option<ObjectId>,
        _dt: f32,
        _frame: u32,
        _effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let (active, facing_object, face_pos, ai) = match self.objects.get(&object_id) {
            Some(o) => (
                o.face_active(),
                matches!(o.ai_state(), AIState::FacingObject),
                o.face_goal_pos(),
                o.ai_state().clone(),
            ),
            None => return false,
        };
        if !active && !matches!(ai, AIState::FacingObject | AIState::FacingPosition) {
            return false;
        }
        let target_pos = if facing_object || (active && face_pos.is_none()) {
            let Some(tid) = target_id else {
                if let Some(u) = self.objects.get_mut(&object_id) {
                    u.set_face_active(false);
                    u.set_locomotor_goal_none();
                }
                return true;
            };
            match self.objects.get(&tid).map(|o| o.get_position()) {
                Some(p) => p,
                None => {
                    if let Some(u) = self.objects.get_mut(&object_id) {
                        u.set_face_active(false);
                        u.set_locomotor_goal_none();
                    }
                    return true;
                }
            }
        } else if let Some(p) = face_pos {
            p
        } else {
            if let Some(u) = self.objects.get_mut(&object_id) {
                u.set_face_active(false);
                u.set_locomotor_goal_none();
            }
            return true;
        };
        let Some(u) = self.objects.get_mut(&object_id) else {
            return false;
        };
        !u.arm_face_locomotor_goal(target_pos)
    }

    fn object_units_should_hunt(&self, object_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&object_id) else {
            return false;
        };
        obj.owner_player_id
            .and_then(|pid| self.roster.players.get(&pid))
            .map(|p| p.units_should_hunt)
            .unwrap_or(false)
    }

    fn find_closest_enemy_ignoring_priority(
        &mut self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
    ) -> Option<ObjectId> {
        let saved = self
            .objects
            .get_mut(&unit_id)
            .and_then(|o| o.orders.attack_priority_set.take());
        let found = self.find_closest_enemy(unit_id, range, qualifiers);
        if let Some(o) = self.objects.get_mut(&unit_id) {
            o.orders.attack_priority_set = saved;
        }
        found
    }

    pub(in super::super) fn stop_attack_decision_aware(&mut self, unit_id: ObjectId) {
        // Clear host combat engagement immediately; the AI machine's own
        // update result or owning command performs any state transition.
        self.drop_jet_targeters_on_attack_exit(unit_id);
        if let Some(obj) = self.objects.get_mut(&unit_id) {
            obj.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.unit_ai_runtime.set_machine_goal_object(None);
        }
    }

    /// Clear engagement target, honoring AI decision authority (StopAttack channel).
    ///
    /// Prefer this over raw `set_target(None)` when the target is combat engagement
    /// (not harvest/heal/construction non-combat associations that stay host-owned).
    pub(in super::super) fn clear_target_decision_aware(&mut self, unit_id: ObjectId) {
        // Combat engagement clear is host-immediate; non-combat associations should
        // call set_target(None) directly without this helper.
        self.remove_self_as_jet_targeter_from_current_victim(unit_id);
        if let Some(obj) = self.objects.get_mut(&unit_id) {
            obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
    }

    #[cfg(test)]
    /// Commit absolute HP on the existing owner; the health channel observes it.
    pub(crate) fn set_health_absolute_authority_aware(&mut self, object_id: ObjectId, health: f32) {
        let hp = health.max(0.0);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.internal_change_health(hp - obj.active_body_ledger.health.current);
            self.feedback.health_events
                .record_applied_heal(object_id, obj.active_body_ledger.health.current);
        }
    }

    /// Absolute HP write while holding `&mut Object` (avoid re-borrow).
    pub(in super::super) fn write_object_health_authority_aware(
        obj: &mut crate::game_logic::Object,
        health: f32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        let hp = health.max(0.0);
        obj.internal_change_health(hp - obj.active_body_ledger.health.current);
        health_events.record_applied_heal(obj.id, obj.active_body_ledger.health.current);
    }

    /// Consume/suicide destroy: zero HP and mark destroyed for `process_destroy_list`.
    pub(in super::super) fn mark_destroyed_authority_aware(
        &mut self,
        object_id: ObjectId,
        source: Option<ObjectId>,
    ) {
        if let Some(obj) = self.objects.get_mut(&object_id) {
            if obj.active_body_ledger.health.current > 0.0 {
                obj.internal_change_health(-obj.active_body_ledger.health.current);
            }
            obj.status.destroyed = true;
        }
    }

    /// Same as mark_destroyed_authority_aware while holding `&mut Object`.
    pub(in super::super) fn mark_object_destroyed_authority_aware(
        obj: &mut crate::game_logic::Object,
        source: Option<ObjectId>,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        if obj.active_body_ledger.health.current > 0.0 {
            obj.internal_change_health(-obj.active_body_ledger.health.current);
        }
        obj.status.destroyed = true;
    }

    #[cfg(test)]
    /// Remaining defensive direct-hit adapter.
    /// Strategy-center splash, Patriot assistance and deployed/slave defenses
    /// still need their own authored weapon lifecycle migration. Contained
    /// passengers use `fire_owned_passive_weapon` and never reach this path.
    pub(in super::super) fn auto_fire_apply_damage(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        damage: f32,
        shooter_pos: glam::Vec3,
        weapon: Option<&crate::game_logic::Weapon>,
        slot: u8,
    ) -> generals_sim::GameLogicResult<(bool, f32)> {
        self.auto_fire_apply_damage_with_effects(
            attacker_id,
            target_id,
            damage,
            shooter_pos,
            weapon,
            slot,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn auto_fire_apply_damage_with_effects(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        damage: f32,
        shooter_pos: glam::Vec3,
        weapon: Option<&crate::game_logic::Weapon>,
        slot: u8,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(bool, f32)> {
        // Passive fire observes the canonical target without entering a new
        // AI state. Garrisoned units and transport passengers remain contained
        // while their weapon fires (GarrisonContain.cpp / TransportContain.cpp).
        if let Some(source) = self.objects.get_mut(&attacker_id) {
            source.note_attack_target_with_operation(
                target_id,
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
        }

        let mut destroyed = false;
        let mut kill_xp = 0.0;
        if let Some(target) = self.objects.get_mut(&target_id) {
            // Source-attributed residual: BodyModule last_damage_source + damage log.
            let receiving_damage_id = target.id;
            destroyed = self.apply_settled_damage_owned_with_effects(
                receiving_damage_id,
                damage,
                Some(attacker_id),
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                    crate::game_logic::combat::DamageType::Unresistable,
                ),
                None,
                effects,
            )?;
            let target = self
                .objects
                .get_mut(&receiving_damage_id)
                .expect("bounded residual victim remains installed");
            if destroyed {
                kill_xp = target.kill_experience_value();
            }
        }
        Ok((destroyed, kill_xp))
    }

    #[cfg(test)]
    pub fn stop_attack_decision_aware_for_test(&mut self, unit_id: ObjectId) {
        self.stop_attack_decision_aware(unit_id);
    }

    pub(crate) fn set_ai_state_decision_aware_with_effects(
        &mut self,
        unit_id: ObjectId,
        state: AIState,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(unit) = self.objects.get(&unit_id) else {
            return Ok(false);
        };
        let current_leaf = unit.unit_ai_runtime.current_leaf_state();
        if state == AIState::Idle
            && current_leaf == AIState::Idle
            && unit.unit_ai_runtime.root_state() != AIState::AttackMoving
        {
            return Ok(true);
        }
        if state == AIState::Idle {
            if unit.unit_ai_runtime.parent_state().is_some()
                && unit.unit_ai_runtime.root_state() != AIState::AttackMoving
            {
                return Ok(self.enter_ai_idle_child_owned(unit_id));
            }
            return self.enter_base_ai_idle_owned(unit_id, effects);
        }
        let entering_attack_move = state == AIState::AttackMoving
            && unit.unit_ai_runtime.root_state() != AIState::AttackMoving;
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_ai_state(
                state.clone(),
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        if entering_attack_move && !self.enter_attack_move_idle_child_owned(unit_id) {
            return Err(generals_sim::GameLogicError::Configuration(
                "AttackMove could not enter its child Idle body".into(),
            ));
        }
        Ok(true)
    }

    #[cfg(test)]
    pub fn set_ai_state_decision_aware_for_test(&mut self, unit_id: ObjectId, state: AIState) {
        self.set_ai_state_decision_aware_with_effects(
            unit_id,
            state,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("checked AI state transition");
    }

    /// C++ `AIAttackMoveToState::update` retry / 3s-sleep / close-enough
    /// (AIStates.cpp:3631-3656). Mood engage already ran this frame.
    fn tick_attack_move_blocked_progress(
        &mut self,
        object_id: ObjectId,
        frame: u32,
    ) -> Option<AICommand> {
        // C++ ATTACK_RETRY_COUNT=5, ATTACK_CLOSE_ENOUGH_CELLS=8,
        // PATHFIND_CELL_SIZE_F=10, 3*LOGICFRAMES_PER_SECOND=90.
        const CLOSE_ENOUGH: f32 = 8.0 * 10.0;
        const SLEEP_FRAMES: u32 = 90;

        let Some(obj) = self.objects.get(&object_id) else {
            return None;
        };
        let sleep_until = obj.motion.navigation.attack_move_sleep_until;
        let walker = self.rules.motion_rules.enhanced() && obj.is_kind_of(KindOf::Infantry);
        // An approach path may still name the last victim. Resume the
        // commanded march, never its discarded child goal.
        let dest = obj.motion.navigation.requested_destination;
        let path_goal = if walker {
            dest.or(obj.motion.navigation.path_goal_position)
        } else {
            obj.motion.navigation.path_goal_position.or(dest)
        };
        let arrival = if walker {
            obj.host_close_enough_dist().max(10.)
        } else {
            CLOSE_ENOUGH
        };
        let pos = obj.get_position();
        let retry = obj.motion.navigation.attack_move_retry_count;
        let waiting = obj.motion.navigation.waiting_for_path;
        let has_move_goal = obj.movement.target_position.is_some();

        // A queued path can be delivered during the retry delay. Consume
        // the receipt instead of freezing the body until a timer expires.
        if walker && (waiting || has_move_goal) {
            if sleep_until != 0 && let Some(o) = self.objects.get_mut(&object_id) {
                o.motion.navigation.attack_move_sleep_until = 0;
            }
            return None;
        }
        if sleep_until > frame {
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.set_physical_velocity(Vec3::ZERO);
                o.set_status_moving(false);
            }
            return None;
        }

        let mut moving = waiting || has_move_goal;
        // Combat can span the exact deadline. Consume a due retry once.
        if sleep_until == frame || (walker && sleep_until != 0 && sleep_until < frame) {
            if let Some(goal) = dest {
                if let Some(o) = self.objects.get_mut(&object_id) {
                    if walker {
                        o.motion.navigation.attack_move_sleep_until = 0;
                    }
                    let landed_chinook = o.aircraft.chinook_ai.as_ref().is_some_and(|ai| {
                        ai.flight_status
                            == generals_sim::chinook::ChinookFlightStatus::Landed
                    });
                    o.motion.navigation.is_final_goal = !o.is_parachuting()
                        && !landed_chinook
                        && !(o.aircraft.chinook_ai.is_some() && o.motion.navigation.allow_invalid_position)
                        && o.adjust_destinations();
                    o.motion.blocking.num_frames_blocked = 0;
                    o.motion.blocking.is_blocked_and_stuck = false;
                    o.set_status_moving(true);
                }
                moving = self.assign_unit_path(object_id, goal, &[]);
            }
        }

        if moving {
            return None;
        }
        let Some(goal) = path_goal else {
            return None;
        };
        let dx = pos.x - goal.x;
        let dz = pos.z - goal.z;
        let dist_sqr = dx * dx + dz * dz;
        if dist_sqr < arrival * arrival || retry < 1 {
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.motion.navigation.is_attack_path = false;
            }
            return Some(AICommand::SetAIState {
                object_id,
                state: AIState::Idle,
            });
        }
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.motion.navigation.attack_move_retry_count = retry - 1;
            // A short stagger lets a squad clear a choke point without
            // submitting every path again together. Back off persistent misses.
            let delay = if walker {
                let attempt = (5 - retry).clamp(0, 4);
                ((6 << attempt) + object_id.0 % 6).min(SLEEP_FRAMES)
            } else {
                SLEEP_FRAMES
            };
            o.motion.navigation.attack_move_sleep_until = frame.saturating_add(delay);
            o.set_physical_velocity(Vec3::ZERO);
            o.movement.target_position = None;
            o.set_status_moving(false);
        }
        None
    }

    /// C++ AIAttackApproachTargetState: computer players do not chase an
    /// airborne aircraft unless the parent state is AI_HUNT.
    pub(crate) fn computer_refuses_non_hunt_airborne_chase(
        &self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        let Some(unit) = self.objects.get(&unit_id) else {
            return false;
        };
        if unit.is_hunting() {
            return false;
        }
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        if !target.is_kind_of(KindOf::Aircraft) || !target.status.airborne_target {
            return false;
        }
        unit.owner_player_id
            .and_then(|pid| self.roster.players.get(&pid))
            .map(|p| !self.is_local_player(p.id))
            .unwrap_or(false)
    }

    pub(in super::super) fn apply_engagement_decision_aware(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        // C++ AIAttackState / AIGuard do not make an arbitrary visible object
        // a goal.  They validate the concrete WeaponSet first.  This is the
        // final authority boundary for all host AI engagement producers,
        // including guards and skirmish decisions.
        if !matches!(
            self.get_able_to_attack_specific_object(
                unit_id,
                target_id,
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            return false;
        }
        if self.computer_refuses_non_hunt_airborne_chase(unit_id, target_id) {
            return false;
        }
        self.admit_ai_engagement_with_effects(unit_id, target_id, &mut Default::default())
    }

    /// Admit an already-validated target into the receiving actor's machine.
    pub(in super::super) fn admit_ai_engagement_with_effects(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        let Some(goal_position) = self
            .objects
            .get(&target_id)
            .map(|target| target.get_position())
        else {
            return false;
        };
        if let Some(u) = self.objects.get_mut(&unit_id) {
            // `set_order_target`, not `set_target`: the raw setter
            // re-publishes AIState::Attacking as a side effect, which would
            // peel the parent state. C++ Hunt stays in AI_HUNT and Attack-Move
            // stays in AI_ATTACK_MOVE_TO while the nested attack machine runs.
            // Combat already fires from both parent states, and this block
            // owns the Attacking transition for every other parent.
            u.set_order_target_with_operation(
                Some(target_id),
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            let parent = u.retained_ai_root_state();
            if u.unit_ai_runtime.can_enter_child() {
                if !u.set_ai_child_state(
                    AIState::Attacking,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                ) {
                    return false;
                }
            } else {
                u.set_ai_state(
                    AIState::Attacking,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            u.unit_ai_runtime
                .set_machine_goal_object(Some((target_id, goal_position)));
            u.set_status_attacking(true);
            if matches!(parent, AIState::AttackMoving) {
                // C++ friend_endingMove. Dest/path stay. The nested attack
                // must not keep the move state's locomotor goal.
                u.set_physical_velocity(Vec3::ZERO);
                u.set_status_moving(false);
                u.set_locomotor_goal_none();
                if u.orders.attack_move_command_src.is_none() {
                    u.orders.attack_move_command_src = Some(u.orders.last_command_source);
                }
                u.orders.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            }
        }
        true
    }

    #[cfg(test)]
    pub fn apply_engagement_decision_aware_for_test(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) {
        let _ = self.apply_engagement_decision_aware(unit_id, target_id);
    }

    /// AI / skirmish manager entry: host-immediate engagement + decision log.
    pub fn apply_engagement_decision_aware_for_ai(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        self.apply_engagement_decision_aware(unit_id, target_id)
    }

    /// AI / skirmish manager entry: host-immediate AI state + decision log.
    pub fn set_ai_state_decision_aware_for_ai(
        &mut self,
        unit_id: ObjectId,
        state: AIState,
    ) -> generals_sim::GameLogicResult<bool> {
        self.set_ai_state_decision_aware_with_effects(
            unit_id,
            state,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn engage_target_decision_aware(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        if !matches!(
            self.get_able_to_attack_specific_object(
                unit_id,
                target_id,
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            return false;
        }
        // Full host attack_target (weapon arming / force-attack clear).
        if let Some(obj) = self.objects.get_mut(&unit_id) {
            obj.set_force_attack(false);
            obj.attack_target_with_operation(
                target_id,
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
        }
        true
    }

    #[cfg(test)]
    pub fn engage_target_decision_aware_for_test(
        &mut self,
        unit_id: ObjectId,
        target_id: ObjectId,
    ) {
        let _ = self.engage_target_decision_aware(unit_id, target_id);
    }

    pub(in super::super) fn apply_ai_command_with_effects(
        &mut self,
        command: AICommand,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        match command {
            AICommand::AttackTarget {
                object_id,
                target_id,
            } => {
                let hunt_child = self.objects.get(&object_id).and_then(|unit| {
                    (unit.retained_ai_root_state() == AIState::Hunting)
                        .then(|| unit.unit_ai_runtime.current_leaf_state())
                });
                if hunt_child
                    .is_some_and(|state| !matches!(state, AIState::Idle | AIState::Patrolling))
                {
                    // A hunt scan changes the child machine's goal even when
                    // that child is already running. AIAttackState observes a
                    // changed goal on update; it is not re-entered.
                    if let Some(position) = self
                        .objects
                        .get(&target_id)
                        .map(|target| target.get_position())
                    {
                        if let Some(unit) = self.objects.get_mut(&object_id) {
                            if !unit.unit_ai_runtime.machine_locked() {
                                unit.unit_ai_runtime
                                    .set_machine_goal_object(Some((target_id, position)));
                                if hunt_child == Some(AIState::Attacking)
                                    && unit.targeting.target != Some(target_id)
                                {
                                    unit.note_attack_target_with_operation(
                                        target_id,
                                        &mut self.events.attack_events,
                                        &mut crate::game_logic::ObjectAudio::queue(
                                            &mut self.queued_audio_events,
                                        ),
                                        self.timing.frame,
                                        &mut effects
                                            .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                                    );
                                }
                            }
                        }
                    }
                } else if hunt_child.is_some() {
                    // AIHuntState selects AI_ATTACK_OBJECT on its child machine;
                    // entering that state also initializes its attack machine.
                    if matches!(
                        self.get_able_to_attack_specific_object(
                            object_id,
                            target_id,
                            AbleToAttackType::NewTarget,
                            false,
                        ),
                        CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                    ) && !self.computer_refuses_non_hunt_airborne_chase(object_id, target_id)
                    {
                        let _ =
                            self.attack_state_enter_with_effects(object_id, target_id, effects)?;
                    }
                } else {
                    let _ = self.apply_engagement_decision_aware(object_id, target_id);
                }
            }
            AICommand::StopAttack { object_id } => {
                self.stop_attack_decision_aware(object_id);
            }
            AICommand::MoveTo {
                object_id,
                position,
            } => {
                // C++ AIUpdateInterface::privateMoveToPosition sets the goal
                // position and enters the move; the void call has no result.
                let _ = self.private_move_to_position(object_id, position);
            }
            AICommand::SetAIState { object_id, state } => {
                // Player Hunt (`hunting`) must survive transient Idle so the
                // parent Hunt machine can rescan. Stop/Guard clear the flag.
                self.set_ai_state_decision_aware_with_effects(object_id, state, effects)?;
            }
        }
        Ok(())
    }

    /// C++ AIHuntState `m_nextEnemyScanTime`. First visit matches onEnter
    /// `now + GameLogicRandomValue(0, ENEMY_SCAN_RATE)`; later scans add 30.
    fn hunt_acquire_scan_due(&mut self, object_id: ObjectId, now: u32) -> bool {
        let random = &self.timing.logic_random;
        self.objects.get_mut(&object_id).is_some_and(|object| {
            object
                .unit_ai_runtime
                .hunt_scan_due(now, |rate| random.next_int(0, rate as i32).max(0) as u32)
        })
    }

    #[cfg(test)]
    pub fn apply_ai_command_for_test(&mut self, command: AICommand) {
        self.apply_ai_command_with_effects(
            command,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("checked AI command");
    }
}

#[cfg(test)]
mod health_owner_tests;

#[cfg(test)]
mod hq_m6gcj_tests;
