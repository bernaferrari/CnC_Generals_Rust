//! Host objects `impl GameLogic` — `ai_authority`.
//! AI behavior, stop_attack, health authority write. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    /// Owner-bound policy for host AI-decision writes. The authority bit comes
    /// from this exact GameLogic; shadow/coupling remain frame-local gates.
    #[inline]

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
                    o.return_to_base_requested = true;
                    o.is_attack_path = false;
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
                .is_some_and(|o| o.next_mood_check_time == 0);
            // Stagger the outer poll across the formation. The unit's own
            // mood deadline still gates the scan. Preserve immediate first
            // contact and the original clock for classic games.
            let poll = if self.motion_rules.enhanced() {
                frame % 6 == object_id.0 % 6
            } else {
                should_scan(20)
            };
            if can_attack && !ai_auto_engage_paused && (poll || force_mood) {
                if let Some(enemy_id) = self.get_next_mood_target(object_id, true, false) {
                    // C++ AIAttackMoveToState::update: friend_endingMove +
                    // setGoalObject + AI_ATTACK_OBJECT. No Hold / FindNewTarget
                    // second opinion (hq-6p7c2).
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

                match AIDecisionSystem::should_attack(self, object_id, current_target_id) {
                    AttackDecision::Attack | AttackDecision::Hold | AttackDecision::Retreat => None,
                    AttackDecision::FindNewTarget => {
                        // The attack state owns victim completion and its
                        // ContinueAttackRange transition; do not replace it
                        // with an unrelated generic nearest-enemy scan.
                        if ai_state == AIState::Attacking {
                            return None;
                        }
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
                            o.return_to_base_requested = true;
                            o.is_attack_path = false;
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
                    // No Hold / should_attack wrap (hq-q7xo1). Attack-object paths
                    // to the map-wide victim the same way attack-move does (hq-6p7c2).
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
                                unit.notify_jet_victim_is_dead(self.frame);
                                unit.target = None;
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
                        if dist_to_source > 15.0 {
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
                // C++ SupplyTruckWantsToPickUpOrDeliverBoxesState::update
                // (SupplyTruckAIUpdate.cpp:487-530): a loaded truck does NOT
                // issue a raw aiMoveToPosition at the center.  It resolves the
                // depot through ResourceGatheringManager::findBestSupplyCenter
                // — m_preferredDock wins when remotely okay (computeRelativeCost
                // != FLT_MAX), otherwise nearest — then enters AIDock, whose
                // DockUpdate drives the approach.  Mirror that here:
                // resolve the depot (persisted dock first) and steer toward its
                // exact position; the support-states deposit arm owns claim +
                // deposit once within range.  The old raw MoveTo{center} from
                // this layer preempted that arm every tick and snapped the goal
                // off the exact center position (hq-mik7s).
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
                    if let Some(dest) = self.objects.get(&center_id).map(|c| c.get_position()) {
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
    fn tick_persisted_face(
        &mut self,
        object_id: ObjectId,
        target_id: Option<ObjectId>,
        dt: f32,
        frame: u32,
    ) -> bool {
        self.tick_persisted_face_with_effects(
            object_id,
            target_id,
            dt,
            frame,
            &mut Default::default(),
        )
    }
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

    /// Apply AI command to the game state
    /// Engage a target, honoring AI decision authority (log-only when GameWorld applies).
    ///
    /// Player command paths should call [`Object::attack_target`] directly so orders
    /// apply same-frame without waiting for shadow writeback.
    /// Clear engagement, honoring AI decision authority (log-only when GameWorld applies).
    ///
    /// Player `command_stop` should call [`Object::stop_attack`] directly for same-frame UX.
    fn object_units_should_hunt(&self, object_id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&object_id) else {
            return false;
        };
        obj.owner_player_id
            .and_then(|pid| self.players.get(&pid))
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
            .and_then(|o| o.attack_priority_set.take());
        let found = self.find_closest_enemy(unit_id, range, qualifiers);
        if let Some(o) = self.objects.get_mut(&unit_id) {
            o.attack_priority_set = saved;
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
        {}
    }

    /// Commit absolute HP on the existing owner; the health channel observes it.
    pub(crate) fn set_health_absolute_authority_aware(&mut self, object_id: ObjectId, health: f32) {
        let hp = health.max(0.0);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.internal_change_health(hp - obj.health.current);
            self.health_events
                .record_applied_heal(object_id, obj.health.current);
        } else {
        }
    }

    /// Absolute HP write while holding `&mut Object` (avoid re-borrow).
    pub(in super::super) fn write_object_health_authority_aware(
        obj: &mut crate::game_logic::Object,
        health: f32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) {
        let hp = health.max(0.0);
        obj.internal_change_health(hp - obj.health.current);
        health_events.record_applied_heal(obj.id, obj.health.current);
    }

    /// Consume/suicide destroy residual: log lethal HP under damage authority.
    /// Destroy flag stays host for process_destroy_list bookkeeping.
    pub(in super::super) fn mark_destroyed_authority_aware(
        &mut self,
        object_id: ObjectId,
        source: Option<ObjectId>,
    ) {
        if let Some(obj) = self.objects.get_mut(&object_id) {
            if obj.health.current > 0.0 {
                obj.internal_change_health(-obj.health.current);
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
        if obj.health.current > 0.0 {
            obj.internal_change_health(-obj.health.current);
        }
        obj.status.destroyed = true;
    }

    /// Remaining defensive direct-hit adapter (hq-ls4mk).
    /// Strategy-center splash, Patriot assistance and deployed/slave defenses
    /// still need their own authored weapon lifecycle migration. Contained
    /// passengers use `fire_owned_passive_weapon` and never reach this path.
    pub(in super::super) fn residual_auto_fire_apply_damage(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        damage: f32,
        shooter_pos: glam::Vec3,
        weapon: Option<&crate::game_logic::Weapon>,
        slot: u8,
    ) -> generals_sim::GameLogicResult<(bool, f32)> {
        self.residual_auto_fire_apply_damage_with_effects(
            attacker_id,
            target_id,
            damage,
            shooter_pos,
            weapon,
            slot,
            &mut Default::default(),
        )
    }

    pub(in super::super) fn residual_auto_fire_apply_damage_with_effects(
        &mut self,
        attacker_id: ObjectId,
        target_id: ObjectId,
        damage: f32,
        shooter_pos: glam::Vec3,
        weapon: Option<&crate::game_logic::Weapon>,
        slot: u8,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(bool, f32)> {
        use crate::game_logic::combat::{self, DamageType, PendingProjectile};
        use crate::game_logic::host_usa_pilot::HostDeathType;

        // Passive fire observes the canonical target without entering a new
        // AI state. Garrisoned units and transport passengers remain contained
        // while their weapon fires (GarrisonContain.cpp / TransportContain.cpp).
        if let Some(source) = self.objects.get_mut(&attacker_id) {
            source.note_attack_target_with_operation(
                target_id,
                &mut self.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
        }

        let mut destroyed = false;
        let mut kill_xp = 0.0;
        if let Some(target) = self.objects.get_mut(&target_id) {
            // Source-attributed residual: BodyModule last_damage_source + damage log.
            let receiving_damage_id = target.id;
            destroyed = self.apply_residual_damage_owned_with_effects(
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

    /// Set engagement (target + Attacking), honoring AI decision authority.
    ///
    /// Residual fire paths should use this instead of raw `target = Some` so
    /// GameWorld apply/writeback is last-writer when authority is on. Does not
    /// invoke full [`Object::attack_target`] (avoids takeoff/force-attack side effects).
    /// Set AI state, honoring AI decision authority (log-only when GameWorld applies).
    pub(crate) fn set_ai_state_decision_aware_with_effects(
        &mut self,
        unit_id: ObjectId,
        state: AIState,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        // Host applies immediately so residual FSM/combat sees the new state
        // same-frame. Decision authority still logs for GameWorld last-write.
        let ordinal = state.to_ordinal();
        let _ = ordinal;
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
                self.frame,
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
        let sleep_until = obj.attack_move_sleep_until;
        let walker = self.motion_rules.enhanced() && obj.is_kind_of(KindOf::Infantry);
        // An approach path may still name the last victim. Resume the
        // commanded march, never its discarded child goal.
        let dest = obj.requested_destination;
        let path_goal = if walker {
            dest.or(obj.path_goal_position)
        } else {
            obj.path_goal_position.or(dest)
        };
        let arrival = if walker {
            obj.host_close_enough_dist().max(10.)
        } else {
            CLOSE_ENOUGH
        };
        let pos = obj.get_position();
        let retry = obj.attack_move_retry_count;
        let waiting = obj.waiting_for_path;
        let has_move_goal = obj.movement.target_position.is_some();

        // A queued path can be delivered during the retry delay. Consume
        // the receipt instead of freezing the body until a timer expires.
        if walker && (waiting || has_move_goal) {
            if sleep_until != 0 && let Some(o) = self.objects.get_mut(&object_id) {
                o.attack_move_sleep_until = 0;
            }
            return None;
        }
        if sleep_until > frame {
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.movement.velocity = Vec3::ZERO;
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
                        o.attack_move_sleep_until = 0;
                    }
                    let landed_chinook = o.chinook_ai.as_ref().is_some_and(|ai| {
                        ai.flight_status
                            == generals_sim::chinook::ChinookFlightStatus::Landed
                    });
                    o.is_final_goal = !o.is_parachuting()
                        && !landed_chinook
                        && !(o.chinook_ai.is_some() && o.allow_invalid_position)
                        && o.adjust_destinations();
                    o.num_frames_blocked = 0;
                    o.is_blocked_and_stuck = false;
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
                o.is_attack_path = false;
            }
            return Some(AICommand::SetAIState {
                object_id,
                state: AIState::Idle,
            });
        }
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.attack_move_retry_count = retry - 1;
            // A short stagger lets a squad clear a choke point without
            // submitting every path again together. Back off persistent misses.
            let delay = if walker {
                let attempt = (5 - retry).clamp(0, 4);
                ((6 << attempt) + object_id.0 % 6).min(SLEEP_FRAMES)
            } else {
                SLEEP_FRAMES
            };
            o.attack_move_sleep_until = frame.saturating_add(delay);
            o.movement.velocity = Vec3::ZERO;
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
            .and_then(|pid| self.players.get(&pid))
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
        // Host engagement is same-frame so residual auto-fire / continue-after-kill
        // can shoot without waiting for shadow writeback.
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
                &mut self.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            let parent = u.retained_ai_root_state();
            if u.unit_ai_runtime.can_enter_child() {
                if !u.set_ai_child_state(
                    AIState::Attacking,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                ) {
                    return false;
                }
            } else {
                u.set_ai_state(
                    AIState::Attacking,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            u.unit_ai_runtime
                .set_machine_goal_object(Some((target_id, goal_position)));
            u.set_status_attacking(true);
            if matches!(parent, AIState::AttackMoving) {
                // C++ friend_endingMove. Dest/path stay. The nested attack
                // must not keep the move state's locomotor goal.
                u.movement.velocity = Vec3::ZERO;
                u.set_status_moving(false);
                u.set_locomotor_goal_none();
                if u.attack_move_command_src.is_none() {
                    u.attack_move_command_src = Some(u.last_command_source);
                }
                u.last_command_source =
                    crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI;
            }
        }
        {}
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
        // Full host attack_target residual (weapon arming / force-attack clear).
        if let Some(obj) = self.objects.get_mut(&unit_id) {
            obj.set_force_attack(false);
            obj.attack_target_with_operation(
                target_id,
                &mut self.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
        }
        {}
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
        // Host applies immediately so AI aggression/combat is same-frame.
        // Decision authority still logs every command for GameWorld last-write.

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
                                    && unit.target != Some(target_id)
                                {
                                    unit.note_attack_target_with_operation(
                                        target_id,
                                        &mut self.attack_events,
                                        &mut crate::game_logic::ObjectAudio::queue(
                                            &mut self.queued_audio_events,
                                        ),
                                        self.frame,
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
                // stop_attack_decision_aware clears host + logs.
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
        let random = &self.logic_random;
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
mod health_owner_tests {
    use super::*;

    #[test]
    fn absolute_writes_commit_existing_owner_and_preserve_creation_cap() {
        let mut logic = GameLogic::new();

        let id = ObjectId(1);
        let mut template = ThingTemplate::new("AbsoluteOwnerBody");
        template.set_health(100.0);
        let mut object = Object::new(template, id, Team::USA);
        object.health.current = 40.0;
        logic.objects.insert(id, object);

        {
            logic
                .with_host_logic_step(|owner| {
                    owner.set_health_absolute_authority_aware(id, 70.0);
                    assert_eq!(owner.host_authoritative_health(id), Some(70.0));
                    let (object, health_events) = owner.host_object_and_health_events_mut(id).unwrap();
                    // Projectile/upgraded-body setup resolves the new cap before
                    // its absolute write. The setter must use that held object.
                    object.health.maximum = 250.0;
                    object.max_health = 250.0;
                    GameLogic::write_object_health_authority_aware(object, 225.0, health_events);
                    assert_eq!(object.health.current, 225.0);
                    assert_eq!(object.health.maximum, 250.0);
                    assert!(!object.status.destroyed);
                    assert_eq!(owner.host_authoritative_health(id), Some(225.0));
                })
                .unwrap();
        };
        let events = logic.health_events.drain_heal();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].health, 70.0);
        assert_eq!(events[1].health, 225.0);
    }

    #[test]
    fn absolute_health_write_to_absent_actor_has_no_effect() {
        let mut logic = GameLogic::new();
        logic.set_health_absolute_authority_aware(ObjectId(99), 125.0);
        assert!(!logic.objects.contains_key(&ObjectId(99)));
        let events = logic.health_events.drain_heal();
        assert!(
            events.is_empty(),
            "an absent object has no body operation to observe"
        );
    }
}

#[cfg(test)]
mod hq_m6gcj_tests {
    use super::*;

    /// C++ `AIIdleState::update` (AIStates.cpp) never transitions to `AI_HUNT`.
    /// Pre-fix: `frame % 300 == object_id % 300` flipped Idle → Patrolling.
    #[test]
    fn idle_units_hold_position_without_hunt_flip() {
        let mut logic = GameLogic::new();
        let object_id = ObjectId(300);
        let command = logic.process_ai_behavior(
            object_id,
            AIState::Idle,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            300,
            1.0 / 30.0,
        );
        assert!(
            !matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Patrolling,
                    ..
                })
            ),
            "AIIdleState must not flip Idle to Patrolling/hunt; got {command:?}"
        );
        assert!(
            command.is_none(),
            "idle with no mood target holds position; got {command:?}"
        );
    }

    /// C++ `AIAttackState` never auto-retreats at 30% HP.
    #[test]
    fn attacking_does_not_auto_retreat_without_target_change() {
        let mut logic = GameLogic::new();
        let object_id = ObjectId(1);
        let target_id = ObjectId(2);
        let command = logic.process_ai_behavior(
            object_id,
            AIState::Attacking,
            Some(target_id),
            Vec3::ZERO,
            Team::USA,
            true,
            0,
            1.0 / 30.0,
        );
        assert!(
            !matches!(command, Some(AICommand::MoveTo { .. })),
            "AIAttackState must not emit retreat MoveTo; got {command:?}"
        );
    }

    #[test]
    fn hunt_without_victim_exits_when_units_should_hunt_false() {
        let mut logic = GameLogic::new();
        let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
        hunter.set_hunting(true);
        hunter.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        logic.add_object(hunter);
        logic
            .unit_ai_runtime_mut(ObjectId(1))
            .expect("unit")
            .set_hunt_scan_deadline(Some(30));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::Patrolling,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            30,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Idle,
                    ..
                })
            ),
            "regular Hunt exits to Idle after map-clear; got {command:?}"
        );
    }

    #[test]
    fn hunt_initial_scan_jitter_uses_the_receiving_world_rng() {
        let id = ObjectId(77);
        let seed = 0xA1_5CA7;
        let mut owner = GameLogic::new();
        let mut peer = GameLogic::new();
        for world in [&mut owner, &mut peer] {
            let mut hunter = Object::new(ThingTemplate::new("Hunter"), id, Team::USA);
            hunter.set_hunting(true);
            world.add_object(hunter);
            world.set_logic_random_seed(seed);
        }

        let peer_before = peer.logic_random.seed_words();
        let owner_due = owner.hunt_acquire_scan_due(id, 0);
        assert_eq!(peer.logic_random.seed_words(), peer_before);
        let peer_due = peer.hunt_acquire_scan_due(id, 0);
        assert_eq!(owner_due, peer_due);

        let expected = game_engine::common::random_value::SessionRandom::default();
        expected.seed_random(seed);
        let first_jitter = expected.next_int(0, 30).max(0) as u32;
        assert_eq!(owner_due, first_jitter == 0);
        assert_eq!(owner.logic_random.seed_words(), expected.seed_words());
        assert_eq!(peer.logic_random.seed_words(), expected.seed_words());
    }

    #[test]
    fn weaponless_hunt_still_scans_and_exits() {
        // C++ AIHuntState::update has no isAbleToAttack gate (hq-grlpr).
        let mut logic = GameLogic::new();
        let mut worker = Object::new(ThingTemplate::new("Worker"), ObjectId(1), Team::USA);
        worker.set_hunting(true);
        worker.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        logic.objects.insert(worker.id, worker);
        logic
            .unit_ai_runtime_mut(ObjectId(1))
            .expect("unit")
            .set_hunt_scan_deadline(Some(30));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::Patrolling,
            None,
            Vec3::ZERO,
            Team::USA,
            false,
            30,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Idle,
                    ..
                })
            ),
            "weaponless Hunt must still scan and exit to Idle; got {command:?}"
        );
    }

    #[test]
    fn hunt_without_victim_stays_when_units_should_hunt() {
        let mut logic = GameLogic::new();
        let mut player = Player::new(1, Team::USA, "USA AI", false);
        player.units_should_hunt = true;
        logic.players.insert(1, player);
        let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
        hunter.owner_player_id = Some(1);
        hunter.set_hunting(true);
        hunter.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        logic.objects.insert(hunter.id, hunter);
        logic
            .unit_ai_runtime_mut(ObjectId(1))
            .expect("unit")
            .set_hunt_scan_deadline(Some(30));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::Patrolling,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            30,
            1.0 / 30.0,
        );
        assert!(
            !matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Idle,
                    ..
                })
            ),
            "PLAYER_HUNT stays in hunt with no victims; got {command:?}"
        );
    }

    #[test]
    fn attack_moving_jet_out_of_special_reload_ammo_returns_to_base() {
        let mut logic = GameLogic::new();
        let mut jet = Object::new(
            ThingTemplate::new("AmericaJetRaptor"),
            ObjectId(7),
            Team::USA,
        );
        crate::fixture_content::arm_with_stats_and_fields(
            &mut jet,
            Weapon {
                ammo: Some(0),
                clip_size: 4,
                ..Weapon::default()
            },
            &["AutoReloadsClip = RETURN_TO_BASE"],
        );
        jet.set_ai_state(
            AIState::AttackMoving,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        jet.is_attack_path = true;
        logic.objects.insert(jet.id, jet);
        let command = logic.process_ai_behavior(
            ObjectId(7),
            AIState::AttackMoving,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            0,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Idle,
                    ..
                })
            ),
            "empty-clip jet must leave attack-move; got {command:?}"
        );
        let jet = logic.objects.get(&ObjectId(7)).expect("jet");
        assert!(jet.return_to_base_requested);
        assert!(!jet.is_attack_path);
    }

    #[test]
    fn idle_auto_acquire_requires_yes_bit() {
        use crate::game_logic::AbleToAttackType;
        let mut logic = GameLogic::new();
        let mut idle = Object::new(ThingTemplate::new("IdleScout"), ObjectId(1), Team::USA);
        idle.auto_acquire_idle_bits = 0;
        idle.set_auto_acquire_when_idle(false);
        idle.set_ai_state(
            AIState::Idle,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        crate::fixture_content::arm_with_stats(&mut idle, Weapon {
            range: 200.0,
            damage: 10.0,
            ..Weapon::default()
        });
        let mut enemy = Object::new(ThingTemplate::new("Enemy"), ObjectId(2), Team::GLA);
        enemy.set_position(Vec3::new(50.0, 0.0, 0.0));
        logic.objects.insert(idle.id, idle);
        logic.objects.insert(enemy.id, enemy);
        assert!(
            logic
                .get_next_mood_target(ObjectId(1), true, true)
                .is_none()
        );
        if let Some(o) = logic.objects.get_mut(&ObjectId(1)) {
            o.auto_acquire_idle_bits =
                game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
            o.set_auto_acquire_when_idle(true);
        }
        let _ = AbleToAttackType::NewTarget;
        let _ = logic.get_next_mood_target(ObjectId(1), true, true);
    }

    #[test]
    fn attack_move_with_victim_does_not_rescan() {
        let mut logic = GameLogic::new();
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::AttackMoving,
            Some(ObjectId(2)),
            Vec3::ZERO,
            Team::USA,
            true,
            20,
            1.0 / 30.0,
        );
        assert!(
            command.is_none(),
            "nested attack-move must not re-issue AttackTarget; got {command:?}"
        );
    }

    #[test]
    fn attack_move_stop_attack_keeps_parent_and_dest() {
        let dest = Vec3::new(120.0, 0.0, 80.0);
        let mut unit = Object::new(ThingTemplate::new("Crusader"), ObjectId(1), Team::USA);
        unit.set_ai_state(
            AIState::AttackMoving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.is_attack_path = true;
        unit.requested_destination = Some(dest);
        unit.movement.target_position = Some(dest);
        unit.target = Some(ObjectId(2));
        unit.status.attacking = true;
        unit.stop_attack(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        assert_eq!(unit.ai_state(), AIState::AttackMoving);
        assert!(unit.target.is_none());
        assert_eq!(unit.requested_destination, Some(dest));
        assert_eq!(unit.movement.target_position, Some(dest));
        assert!(unit.is_attack_path);
    }

    #[test]
    fn attack_move_engagement_does_not_peel_parent() {
        let dest = Vec3::new(200.0, 0.0, 0.0);
        let mut logic = GameLogic::new();
        let mut tank = Object::new(ThingTemplate::new("Crusader"), ObjectId(1), Team::USA);
        crate::fixture_content::arm_with_stats(&mut tank, Weapon {
            range: 150.0,
            damage: 10.0,
            ..Weapon::default()
        });
        tank.set_ai_state(
            AIState::AttackMoving,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        tank.is_attack_path = true;
        tank.requested_destination = Some(dest);
        tank.movement.target_position = Some(dest);
        tank.movement.velocity = Vec3::new(10.0, 0.0, 0.0);
        let mut enemy = Object::new(ThingTemplate::new("Enemy"), ObjectId(2), Team::GLA);
        enemy.set_position(Vec3::new(20.0, 0.0, 0.0));
        logic.objects.insert(tank.id, tank);
        logic.objects.insert(enemy.id, enemy);
        let engaged = logic.apply_engagement_decision_aware(ObjectId(1), ObjectId(2));
        let tank = logic.objects.get(&ObjectId(1)).expect("tank");
        if engaged {
            assert_eq!(tank.ai_state(), AIState::AttackMoving);
            assert_eq!(tank.target, Some(ObjectId(2)));
            assert_eq!(tank.movement.target_position, Some(dest));
            assert_eq!(tank.requested_destination, Some(dest));
            assert_eq!(tank.movement.velocity, Vec3::ZERO);
            assert!(!tank.status.moving);
        } else {
            assert_eq!(tank.ai_state(), AIState::AttackMoving);
            assert_eq!(tank.movement.target_position, Some(dest));
        }
    }

    // C++ AI.cpp:783–810 requires an AIUpdate interface and authored AIData;
    // its constructor leaves guard factors at zero. These scenarios exercise
    // an active computer controller's attack-move, not an unadmitted template.
    fn attack_move_world() -> GameLogic {
        let mut logic = GameLogic::new();
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            guard_outer_modifier_ai: 2.2,
            ..Default::default()
        });
        let mut attacker = Player::new(1, Team::USA, "AttackMoveAI", false);
        attacker.set_map_relationship(2, game_engine::common::game_common::Relationship::Enemies);
        let mut enemy = Player::new(2, Team::GLA, "AttackMoveEnemy", false);
        enemy.set_map_relationship(1, game_engine::common::game_common::Relationship::Enemies);
        logic.add_player(attacker);
        logic.add_player(enemy);
        logic
            .ai_manager
            .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
        logic.set_ai_active(1, true);
        logic
    }

    fn attack_move_unit(id: u32, dest: Vec3) -> Object {
        let mut tmpl = ThingTemplate::new("AtkMv");
        tmpl.add_kind_of(KindOf::Infantry);
        tmpl.add_kind_of(KindOf::Attackable);
        tmpl.set_authored_ai_update_interface(Some(true));
        let mut unit = Object::new(tmpl, ObjectId(id), Team::USA);
        unit.owner_player_id = Some(1);
        unit.set_position(Vec3::ZERO);
        unit.set_ai_state(
            AIState::AttackMoving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        unit.is_attack_path = true;
        unit.requested_destination = Some(dest);
        unit.attack_move_retry_count = 5;
        unit.attack_move_sleep_until = 0;
        unit.ai_attitude = 0;
        unit.vision_range = 200.0;
        unit.next_mood_check_time = 0;
        crate::fixture_content::arm_with_stats(&mut unit, Weapon {
            range: 50.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        });
        unit
    }

    fn attack_move_enemy(id: u32, pos: Vec3) -> Object {
        let mut tmpl = ThingTemplate::new("AtkMvEnemy");
        tmpl.add_kind_of(KindOf::Infantry);
        tmpl.add_kind_of(KindOf::Attackable);
        let mut enemy = Object::new(tmpl, ObjectId(id), Team::GLA);
        enemy.owner_player_id = Some(2);
        enemy.set_position(pos);
        enemy
    }

    /// hq-6p7c2: mood victim is engaged even when should_attack would Hold
    /// (distance > weapon.range * 1.5).
    #[test]
    fn attack_move_mood_target_skips_should_attack_hold() {
        let mut logic = attack_move_world();
        logic
            .objects
            .insert(ObjectId(1), attack_move_unit(1, Vec3::new(400.0, 0.0, 0.0)));
        logic
            .objects
            .insert(ObjectId(2), attack_move_enemy(2, Vec3::new(90.0, 0.0, 0.0)));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::AttackMoving,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            20,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::AttackTarget {
                    object_id: ObjectId(1),
                    target_id: ObjectId(2),
                })
            ),
            "attack-move must engage the mood victim without Hold wrap; got {command:?}"
        );
    }

    /// hq-65aus: blocked / unfinished dest sleeps 3s and decrements retry.
    #[test]
    fn attack_move_blocked_path_sleeps_three_seconds() {
        let dest = Vec3::new(200.0, 0.0, 0.0);
        let mut logic = attack_move_world();
        logic.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        logic.objects.insert(ObjectId(1), attack_move_unit(1, dest));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::AttackMoving,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            21,
            1.0 / 30.0,
        );
        assert!(
            command.is_none(),
            "sleep start is CONTINUE; got {command:?}"
        );
        let unit = logic.objects.get(&ObjectId(1)).expect("unit");
        assert_eq!(unit.attack_move_retry_count, 4);
        assert_eq!(unit.attack_move_sleep_until, 111);
        assert_eq!(unit.ai_state(), AIState::AttackMoving);
        assert!(unit.movement.target_position.is_none());
        assert_eq!(unit.requested_destination, Some(dest));
    }

    /// hq-65aus: after ATTACK_RETRY_COUNT sleeps, still-far dest gives up.
    #[test]
    fn attack_move_blocked_path_gives_up_after_five_retries() {
        let mut logic = attack_move_world();
        let mut unit = attack_move_unit(1, Vec3::new(200.0, 0.0, 0.0));
        unit.attack_move_retry_count = 0;
        logic.objects.insert(ObjectId(1), unit);
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::AttackMoving,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            21,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Idle,
                    ..
                })
            ),
            "exhausted retries must leave attack-move; got {command:?}"
        );
    }

    #[test]
    fn attack_move_infantry_retries_short_leg_and_accepts_early_path() {
        let mut logic = attack_move_world();
        logic.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let id = ObjectId(1);
        let goal = Vec3::X * 50.;
        let mut unit = attack_move_unit(id.0, goal);
        unit.path_goal_position = Some(Vec3::ZERO);
        logic.objects.insert(id, unit);
        assert!(logic.tick_attack_move_blocked_progress(id, 21).is_none());
        assert_eq!(logic.objects[&id].attack_move_sleep_until, 28);
        let unit = logic.objects.get_mut(&id).unwrap();
        unit.movement.target_position = Some(goal);
        unit.movement.velocity = Vec3::X * 12.;
        assert!(logic.tick_attack_move_blocked_progress(id, 22).is_none());
        assert_eq!(logic.objects[&id].attack_move_sleep_until, 0);
        assert_eq!(logic.objects[&id].movement.velocity.x, 12.);
        assert_eq!(logic.objects[&id].attack_move_retry_count, 4);
    }

    /// hq-65aus: within 8 pathfind cells, accept the move result.
    #[test]
    fn attack_move_close_enough_does_not_retry() {
        let mut logic = attack_move_world();
        logic.motion_rules = generals_sim::world_rules::MotionRules::Classic;
        logic
            .objects
            .insert(ObjectId(1), attack_move_unit(1, Vec3::new(50.0, 0.0, 0.0)));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::AttackMoving,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            21,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::SetAIState {
                    state: AIState::Idle,
                    ..
                })
            ),
            "close-enough dest must not sleep/retry; got {command:?}"
        );
    }

    /// hq-65aus: during the 3s sleep the unit can still mood-attack.
    #[test]
    fn attack_move_sleep_still_mood_attacks() {
        let mut logic = attack_move_world();
        let mut unit = attack_move_unit(1, Vec3::new(400.0, 0.0, 0.0));
        unit.attack_move_sleep_until = 200;
        unit.attack_move_retry_count = 3;
        logic.objects.insert(ObjectId(1), unit);
        logic
            .objects
            .insert(ObjectId(2), attack_move_enemy(2, Vec3::new(40.0, 0.0, 0.0)));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::AttackMoving,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            20,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::AttackTarget {
                    object_id: ObjectId(1),
                    target_id: ObjectId(2),
                })
            ),
            "sleep must not block mood engage; got {command:?}"
        );
        let unit = logic.objects.get(&ObjectId(1)).expect("unit");
        assert_eq!(unit.attack_move_retry_count, 3);
        assert_eq!(unit.attack_move_sleep_until, 200);
    }

    #[test]
    fn hunt_scan_prefers_higher_priority_over_team_victim() {
        let mut logic = GameLogic::new();
        let mut info = AttackPriorityInfo::named("HuntPrio");
        info.default_priority = 1;
        info.set_priority("Dozer", 5);
        info.set_priority("Tank", 80);
        logic.register_attack_priority_set(info);

        // 2026-09-07 re-pin: the team-common-target surface is
        // PLAYER_COMPUTER-only (`set_host_team_common_target` clears for
        // local/human owners) and `object_units_should_hunt` reads the
        // owning player's flag, so the hunter needs a non-local AI owner
        // with units_should_hunt armed.
        let mut player = Player::new(1, Team::USA, "USA AI", false);
        player.units_should_hunt = true;
        logic.players.insert(1, player);
        logic
            .ai_manager
            .add_ai_player(1, Team::USA, crate::ai::AIDifficulty::Medium);
        logic.set_ai_active(1, true);

        let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
        hunter.owner_player_id = Some(1);
        hunter.attack_priority_set = Some("HuntPrio".into());
        crate::fixture_content::arm_with_stats(&mut hunter, Weapon {
            range: 150.0,
            damage: 10.0,
            ..Weapon::default()
        });
        hunter.set_hunting(true);
        hunter.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        hunter.set_position(Vec3::ZERO);

        let mut dozer_t = ThingTemplate::new("Dozer");
        dozer_t.add_kind_of(KindOf::Attackable);
        let mut dozer = Object::new(dozer_t, ObjectId(2), Team::GLA);
        dozer.set_position(Vec3::new(10.0, 0.0, 0.0));
        let mut tank_t = ThingTemplate::new("Tank");
        tank_t.add_kind_of(KindOf::Attackable);
        let mut tank = Object::new(tank_t, ObjectId(3), Team::GLA);
        tank.set_position(Vec3::new(40.0, 0.0, 0.0));
        logic.objects.insert(hunter.id, hunter);
        logic.objects.insert(dozer.id, dozer);
        logic.objects.insert(tank.id, tank);
        // Hunt touches the team victim only for an AttackCommonTarget team
        // prototype (AIStates.cpp:7154-7193).
        logic.bind_common_target_fixture(ObjectId(1), "teamUSA");
        logic.set_host_team_common_target(ObjectId(1), Some(ObjectId(2)));
        logic
            .unit_ai_runtime_mut(ObjectId(1))
            .expect("unit")
            .set_hunt_scan_deadline(Some(30));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::Patrolling,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            30,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::AttackTarget {
                    target_id: ObjectId(3),
                    ..
                })
            ),
            "hunt must retarget higher-priority tank; got {command:?}"
        );
        assert_eq!(
            logic.host_team_common_target(ObjectId(1)),
            Some(ObjectId(3))
        );
    }

    /// hq-q7xo1: hunt engages the map-wide victim even when should_attack
    /// would Hold (distance > weapon.range * 1.5).
    #[test]
    fn hunt_map_wide_victim_skips_should_attack_hold() {
        let mut logic = GameLogic::new();
        let mut hunter = Object::new(ThingTemplate::new("Hunter"), ObjectId(1), Team::USA);
        hunter.set_hunting(true);
        hunter.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        hunter.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(&mut hunter, Weapon {
            range: 50.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        });
        logic.objects.insert(hunter.id, hunter);
        logic
            .objects
            .insert(ObjectId(2), attack_move_enemy(2, Vec3::new(90.0, 0.0, 0.0)));
        logic
            .unit_ai_runtime_mut(ObjectId(1))
            .expect("unit")
            .set_hunt_scan_deadline(Some(30));
        let command = logic.process_ai_behavior(
            ObjectId(1),
            AIState::Patrolling,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            30,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                command,
                Some(AICommand::AttackTarget {
                    object_id: ObjectId(1),
                    target_id: ObjectId(2),
                })
            ),
            "hunt must chase the map-wide victim without Hold wrap; got {command:?}"
        );
    }

    /// hq-qqw8d: Hunt scan is per-unit m_nextEnemyScanTime, not frame%30.
    #[test]
    fn hunt_scan_uses_per_unit_clock_not_frame_mod_30() {
        let mut logic = GameLogic::new();
        let mut due = Object::new(ThingTemplate::new("DueHunter"), ObjectId(1), Team::USA);
        due.set_hunting(true);
        due.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        due.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(&mut due, Weapon {
            range: 50.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        });
        let mut waiting = Object::new(ThingTemplate::new("WaitHunter"), ObjectId(2), Team::USA);
        waiting.set_hunting(true);
        waiting.set_ai_state(
            AIState::Patrolling,
            logic.frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        waiting.set_position(Vec3::new(5.0, 0.0, 0.0));
        crate::fixture_content::arm_with_stats(&mut waiting, Weapon {
            range: 50.0,
            damage: 10.0,
            can_target_ground: true,
            ..Weapon::default()
        });
        logic.objects.insert(due.id, due);
        logic.objects.insert(waiting.id, waiting);
        logic
            .objects
            .insert(ObjectId(3), attack_move_enemy(3, Vec3::new(80.0, 0.0, 0.0)));
        // Frame 31 is not a multiple of 30. Old lockstep would skip both.
        logic
            .unit_ai_runtime_mut(ObjectId(1))
            .expect("unit")
            .set_hunt_scan_deadline(Some(31));
        logic
            .unit_ai_runtime_mut(ObjectId(2))
            .expect("unit")
            .set_hunt_scan_deadline(Some(50));
        let due_cmd = logic.process_ai_behavior(
            ObjectId(1),
            AIState::Patrolling,
            None,
            Vec3::ZERO,
            Team::USA,
            true,
            31,
            1.0 / 30.0,
        );
        let wait_cmd = logic.process_ai_behavior(
            ObjectId(2),
            AIState::Patrolling,
            None,
            Vec3::new(5.0, 0.0, 0.0),
            Team::USA,
            true,
            31,
            1.0 / 30.0,
        );
        assert!(
            matches!(
                due_cmd,
                Some(AICommand::AttackTarget {
                    object_id: ObjectId(1),
                    target_id: ObjectId(3),
                })
            ),
            "due hunter must scan off the global 30-boundary; got {due_cmd:?}"
        );
        assert!(
            wait_cmd.is_none(),
            "waiting hunter must keep its own clock; got {wait_cmd:?}"
        );
        assert_eq!(
            logic
                .unit_ai_runtime(ObjectId(1))
                .and_then(|runtime| runtime.hunt_scan_deadline()),
            Some(61),
            "after a scan, next time is now + ENEMY_SCAN_RATE"
        );
    }
}
