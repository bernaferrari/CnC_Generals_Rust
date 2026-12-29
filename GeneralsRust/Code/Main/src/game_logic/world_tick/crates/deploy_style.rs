//! DeployStyleAIUpdate pack/unpack timer ticking and fire-readiness gating.
use super::*;

impl GameLogic {
    /// C++ DeployStyleAIUpdate pack/unpack timer.
    pub fn tick_deploy_style_updates(&mut self) {
        let frame = self.timing.frame;
        let ids: Vec<ObjectId> = self
            .objects
            .awake()
            .filter(|(_, o)| o.squad.deploy_style.is_some())
            .map(|(id, _)| *id)
            .collect();

        // Auto-acquisition retains a normal attack target during DEPLOY so it
        // can resume when ReadyToAttack.  If that victim disappears while the
        // unit is AI_BUSY, clear the pending attack here rather than allowing a
        // stale ObjectId to survive until some unrelated future fire pass.
        // Restrict this to actual attack states so capture/repair/etc. targets
        // remain outside DeployStyle's combat authority.
        let stale_pending_attacks: Vec<ObjectId> = ids
            .iter()
            .copied()
            .filter(|id| {
                let Some(obj) = self.objects.get(id) else {
                    return false;
                };
                if obj.ai_state() != AIState::Attacking
                    || !obj
                        .squad.deploy_style
                        .as_ref()
                        .is_some_and(|deploy| deploy.is_busy())
                {
                    return false;
                }
                let Some(target_id) = obj.targeting.target else {
                    return false;
                };
                !self
                    .objects
                    .get(&target_id)
                    .is_some_and(|target| target.is_alive())
            })
            .collect();
        for id in stale_pending_attacks {
            self.stop_attack_decision_aware(id);
        }

        // Complete a timer before evaluating this frame's attack request,
        // matching DeployStyleAIUpdate::update's frame-boundary order.
        for &id in &ids {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(ds) = obj.squad.deploy_style.as_mut() else {
                continue;
            };
            let (ready_atk, ready_mv) = ds.tick(frame);
            if ready_atk {
                obj.set_deployed(
                    true,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            if ready_mv {
                obj.set_deployed(
                    false,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
        }

        // C++ evaluates its pending attack independently of weapon reload:
        // an in-range current victim starts DEPLOY even when the shot itself
        // will not become ready until later.  This keeps player and mood
        // attacks approaching while distant, but starts the authored timer as
        // soon as their selected weapon is actually in range.
        //
        // C++ DeployStyleAIUpdate::update: `isInRange || isInGuardIdleState`.
        // Guard-idle units pre-deploy for fastest response (AIGuardIdleState).
        let in_range_pending_attacks: Vec<ObjectId> = ids
            .iter()
            .copied()
            .filter(|id| {
                let Some(obj) = self.objects.get(id) else {
                    return false;
                };
                if obj.get_template().ai.deploy_style_metadata.is_none() {
                    return false;
                }
                let trying_to_move =
                    obj.motion.navigation.waiting_for_path || !obj.movement.path.is_empty() || obj.status.moving;
                let is_in_guard_idle = matches!(
                    obj.ai_state(),
                    AIState::GuardingArea | AIState::GuardingObject
                ) && !trying_to_move;
                if is_in_guard_idle {
                    return true;
                }
                if !matches!(
                    obj.ai_state(),
                    AIState::Attacking | AIState::AttackingGround
                ) {
                    return false;
                }
                let Some(slot) = obj.armament.selected_slot() else {
                    return false;
                };
                match (obj.targeting.target, obj.targeting.target_location) {
                    (Some(target_id), _) => self.objects.get(&target_id).is_some_and(|target| {
                        target.is_alive()
                            && obj.is_within_attack_range_for_slot_with_solo_set(
                                slot,
                                target,
                                &self.rules.combat_rules.solo_weapon_bonus_set,
                            )
                    }),
                    (None, Some(target_location)) => obj
                        .is_within_attack_range_pos_for_slot_with_solo_set(
                            slot,
                            target_location,
                            &self.rules.combat_rules.solo_weapon_bonus_set,
                        ),
                    (None, None) => false,
                }
            })
            .collect();
        for id in in_range_pending_attacks {
            let started = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                let Some(deploy) = obj.squad.deploy_style.as_mut() else {
                    continue;
                };
                if deploy.begin_deploy(frame) {
                    obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    obj.set_status_moving(false);
                    true
                } else {
                    false
                }
            };
            if started {
                self.behavior.behavior_modules.deploy_style_reg.record_deploy();
                self.queue_resolved_per_unit_sound(
                    id,
                    crate::game_logic::host_deploy_style::DEPLOY_STYLE_DEPLOY_AUDIO,
                    true,
                    false,
                    None,
                    150,
                );
            }
        }
        // C++ ALIGNING_TURRETS + leftover isTurretInNaturalPosition → UNDEPLOY.
        let aligning: Vec<ObjectId> = ids
            .iter()
            .copied()
            .filter(|id| {
                self.objects.get(id).is_some_and(|obj| {
                    obj.squad.deploy_style
                        .as_ref()
                        .is_some_and(|ds| ds.is_aligning_turrets())
                })
            })
            .collect();
        for id in aligning {
            let started_pack = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                let natural = crate::game_logic::host_deploy_style::host_turret_is_in_natural_position(
                    obj.status.under_construction,
                    obj.turrets.turret_ai.turret_angle_deg,
                    obj.turrets.turret_ai.turret_pitch_deg,
                    obj.turrets.turret_ai.turret_natural_angle_deg,
                    obj.turrets.turret_ai.turret_natural_pitch_deg,
                );
                let Some(ds) = obj.squad.deploy_style.as_mut() else {
                    continue;
                };
                if ds.finish_aligning_turrets(frame, natural) {
                    obj.set_deployed(
                        false,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                    obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    obj.set_status_moving(false);
                    true
                } else {
                    false
                }
            };
            if started_pack {
                self.behavior.behavior_modules.deploy_style_reg.record_undeploy();
                self.queue_resolved_per_unit_sound(
                    id,
                    crate::game_logic::host_deploy_style::DEPLOY_STYLE_UNDEPLOY_AUDIO,
                    true,
                    false,
                    None,
                    150,
                );
            }
        }
        // C++ setMyState stamps UNPACKING/PACKING/DEPLOYED on the drawable.
        for &id in &ids {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            let Some(state) = obj.squad.deploy_style.as_ref().map(|d| d.state) else {
                continue;
            };
            crate::game_logic::host_deploy_style::stamp_deploy_style_conditions(
                &mut obj.model_condition_bits,
                state,
            );
            obj.power_gun_for_deployment(state);
        }
    }

    /// Ensure a source-authored DeployStyle unit is unpacking/unpacked before
    /// fire. Callers must establish a live, in-range attack target (or C++
    /// `isInGuardIdleState`) before invoking this; `DeployStyleAIUpdate::update`
    /// enters `DEPLOY` on in-range attack or guard idle.
    ///
    /// Returns false while the exact parsed `DeployStyleAIUpdate` module is
    /// packing or unpacking. A metadata/runtime mismatch is fail-closed rather
    /// than granting an unverified weapon bypass.
    pub fn ensure_deploy_style_ready_to_fire(&mut self, id: ObjectId) -> bool {
        let frame = self.timing.frame;
        let mut started = false;
        let mut blocked = false;
        let ready = {
            let Some(obj) = self.objects.get_mut(&id) else {
                return true;
            };
            // A unit without the parsed module is not a DeployStyle unit. Do
            // not infer this from template names or KindOf flags.
            if obj.get_template().ai.deploy_style_metadata.is_none() {
                // A stale runtime block without source metadata is also an
                // invalid restore. It must not become an implicit name-based
                // deploy policy or a free fire permission.
                if obj.squad.deploy_style.is_some() {
                    blocked = true;
                    obj.set_status_firing_weapon(false);
                    false
                } else {
                    true
                }
            } else {
                let ready_to_attack = obj.squad.deploy_style.as_ref().map(|ds| ds.is_ready_to_attack());
                let ready = match ready_to_attack {
                    Some(true) => true,
                    Some(false) => {
                        let started_now = obj
                            .squad.deploy_style
                            .as_mut()
                            .map(|ds| ds.begin_deploy(frame))
                            .unwrap_or(false);
                        let state = obj.squad.deploy_style.as_ref().map(|ds| ds.state);
                        if started_now {
                            started = true;
                            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ));
                            obj.set_status_moving(false);
                            if let Some(state) = state {
                                crate::game_logic::host_deploy_style::stamp_deploy_style_conditions(
                                    &mut obj.model_condition_bits,
                                    state,
                                );
                            }
                        } else {
                            blocked = true;
                        }
                        false
                    }
                    None => {
                        // Object construction/save restore must install the live
                        // state from the metadata. Missing it may not let a
                        // deploy-only turret fire while packed.
                        blocked = true;
                        false
                    }
                };
                if !ready {
                    // Nested AttackStateMachine may have entered its fire
                    // state already. C++ DeployStyle marks it AI_BUSY, so no
                    // actual firing condition may remain set during the timer.
                    obj.set_status_firing_weapon(false);
                }
                ready
            }
        };
        if started {
            self.behavior.behavior_modules.deploy_style_reg.record_deploy();
            self.queue_resolved_per_unit_sound(
                id,
                crate::game_logic::host_deploy_style::DEPLOY_STYLE_DEPLOY_AUDIO,
                true,
                false,
                None,
                150,
            );
        }
        if blocked {
            self.behavior.behavior_modules.deploy_style_reg.record_blocked_fire();
        }
        ready
    }
}
