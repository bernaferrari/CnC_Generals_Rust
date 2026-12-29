//! Host tick `impl GameLogic` — body aim and fire weapon substates.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;

impl GameLogic {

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
                    u.armament.weapon.is_some()
                        || u.armament.secondary_weapon.is_some()
                        || u.armament.tertiary_weapon.is_some(),
                    u.targeting.target,
                )
            };
            if !alive || !has_wpn {
                return Ok(false);
            }
            let mut entered_attack = false;
            if let Some(u) = self.objects.get_mut(&unit_id) {
                u.set_status_aiming_weapon(true);
                u.set_status_attacking(true);
                entered_attack = !(self.rules.motion_rules.enhanced() && u.fires_in_passing()) && !matches!(
                    u.ai_state(),
                    AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
                );
                if entered_attack {
                    u.set_ai_state(
                        AIState::Attacking,
                        self.timing.frame,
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
                let force = self.objects.get(&unit_id).is_some_and(|unit| unit.targeting.force_attack);
                self.set_turret_target_object(unit_id, Some(vid), force);
            }
            true
        })
    }

    /// C++ AIAttackAimAtTargetState::onExit.
    pub fn attack_aim_at_target_exit(&mut self, unit_id: ObjectId) {
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.status.is_aiming_weapon = false;
        }
    }

    /// C++ AIAttackAimAtTargetState::update (body turn, no turret).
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
                v.apply_sneaky_targeting_offset(v.get_position(), self.timing.frame)
            };

            // Ensure turret tracks the same victim (C++ setTurretTargetObject).
            let force = self.objects.get(&unit_id).is_some_and(|unit| unit.targeting.force_attack);
            self.set_turret_target_object(unit_id, Some(victim_id), force);

            // AIStates.cpp:4998-5020: a weapon on a turning turret never succeeds
            // through body AIM. Its ordinary turret update owns rotation and FIRE.
            // Zero-turn/fake turrets and slots outside that turret still fall through.
            let turning_turret = self.objects.get(&unit_id).is_some_and(|u| {
                u.is_alive()
                    && u.armament.selected_slot()
                        .is_some_and(|slot| u.is_weapon_slot_on_turret(slot))
                    && u.turrets.turret_ai.turret_turn_rate_rad != 0.0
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
                if u.armament.weapon.is_none() && u.armament.secondary_weapon.is_none() && u.armament.tertiary_weapon.is_none()
                {
                    return Ok(AttackAimResult::Failure);
                }
                u.set_status_aiming_weapon(true);
                u.note_attack_target_with_operation(
                    victim_id,
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                {}
                let Some(slot) = u.armament.selected_slot() else {
                    return Ok(AttackAimResult::Failure);
                };
                // A gun crew that cannot turn its mount fires from where it stands.
                let body_aimed = !u.hull_can_turn() || u.turn_toward_position_with_operation(
                    victim_pos,
                    slot,
                    max_turn_rad.max(0.05),
                    self.timing.frame,
                    &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                (body_aimed, u.turrets.turret_ai.turret_enabled)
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
                    .is_some_and(|target| target.is_temporarily_preventing_aim_success(self.timing.frame))
                {
                    return Ok(AttackAimResult::Continue);
                }
                return Ok(AttackAimResult::Success);
            }
            // Still turning body or turret.
            if matches!(turret_res, AttackAimResult::Failure) && !body_aimed {
                return Ok(AttackAimResult::Failure);
            }
            AttackAimResult::Continue
        })
    }

    pub fn attack_fire_weapon_enter(&mut self, unit_id: ObjectId) -> bool {
        let enhanced = self.rules.motion_rules.enhanced();
        let Some(unit) = self.objects.get(&unit_id).filter(|unit| unit.is_alive()) else {
            return false;
        };
        let reveal_on_prefire = unit.is_undetected_defector()
            && unit.current_weapon_prefire_due(self.timing.frame, |slot| {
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
        // A turret firing at what it passes is no change of orders. Were the
        // hull to count as attacking, it would stop for the first target.
        let drives_on = enhanced && unit.fires_in_passing();
        if !drives_on && !matches!(
            unit.ai_state(),
            AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
        ) {
            unit.set_ai_state(
                AIState::Attacking,
                self.timing.frame,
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

    pub(super) fn attack_fire_weapon_update_checked_with_effects(
        &mut self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        current_time: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackFireResult> {
        // Snapshot checks without holding mut.
        let (pre_continue, in_range) = {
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
            let pre_continue = atk.armament.firing.pre_attack_target == Some(victim_id)
                && atk.armament.firing.pre_attack_ready_at > current_time + 1e-6;
            let Some(slot) = atk.armament.selected_slot() else {
                return Ok(AttackFireResult::Failure);
            };
            let range_ok = atk.is_within_attack_range_for_slot_with_solo_set(
                slot,
                vic,
                &self.rules.combat_rules.solo_weapon_bonus_set,
            );
            if range_ok && self.screened(atk, vic) {
                return Ok(AttackFireResult::Continue);
            }
            (pre_continue, range_ok)
        };
        if pre_continue {
            return Ok(AttackFireResult::Continue);
        }
        if !in_range && !pre_continue {
            // Still allow fire_at to arm pre-attack if can_fire and target set.
            // Out of range without wind-up => failure.
            let Some(atk) = self.objects.get(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            if atk.armament.firing.pre_attack_ready_at <= 0.0 {
                return Ok(AttackFireResult::Failure);
            }
        }

        // A unit that has to unpack does so once it is in range, not on the way.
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
                &mut self.events.attack_events,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
            );
            // Enhanced: a hull under orders drives on while its turret fires.
            let under_way = self.rules.motion_rules.enhanced() && u.fires_in_passing();
            let entered_attack = !under_way && !matches!(
                u.ai_state(),
                AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
            );
            if entered_attack {
                u.set_ai_state(
                    AIState::Attacking,
                    self.timing.frame,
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
        let enhanced = self.rules.motion_rules.enhanced();
        let prepared = {
            let Some(u) = self.objects.get_mut(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            let drives_on = enhanced && u.fires_in_passing();
            u.prepare_autonomous_weapon_shot_with_operation_and_solo_set(
                victim_id,
                current_time,
                victim_infantry,
                self.timing.frame,
                &mut self.weapons.combat_system.fire_sound_loop_events,
                &mut self.events.attack_events,
                self.rules.combat_rules.weapon_definitions
                    .as_ref()
                    .map(|_| &self.rules.combat_rules.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.timing.frame,
                &mut presentation_effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                &self.rules.combat_rules.solo_weapon_bonus_set,
                rates,
                bonuses,
                &self.timing.logic_random,
                projectile_team_id,
                drives_on,
            )
        };

        if let Some((slot, shot)) = prepared {
            self.deliver_and_commit_authored_shot(unit_id, slot, shot, presentation_effects)?;
            self.queue_authored_shot_sound(unit_id, slot);
            // AssaultTransportAIUpdate.cpp:150-260: the troops get out at the victim.
            if self.objects.get(&unit_id).is_some_and(|unit| {
                unit.thing().template.authors_behavior_module("AssaultTransportAIUpdate")
            }) {
                self.apply_troop_crawler_assault_deploy_with_effects(unit_id, victim_id, presentation_effects);
            }
            // max_shots_to_fire is decremented inside the accepted Object
            // shot (C++ Weapon::m_maxShotCount).
            Ok(AttackFireResult::Success)
        } else {
            // fire_at false: either pre-attack armed or cannot fire.
            let Some(u) = self.objects.get(&unit_id) else {
                return Ok(AttackFireResult::Failure);
            };
            if u.armament.firing.pre_attack_ready_at > current_time + 1e-6 {
                Ok(AttackFireResult::Continue)
            } else {
                Ok(AttackFireResult::Failure)
            }
        }
    }

}
