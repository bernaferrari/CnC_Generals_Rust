//! Direct-combat discharge of an authored WeaponTemplate.
//!
//! Mirrors C++ `Object::fireCurrentWeapon` -> `Weapon::fireWeapon` ->
//! `Weapon::privateFireWeapon` / `WeaponTemplate::fireWeaponTemplate`
//! (GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Weapon.cpp:889-1100 and
//! 2617-2669) and `FiringTracker::shotFired` (FiringTracker.cpp:60-160):
//!
//! 1. FireFX, then FireOCL, at the source (`deliver_owned_weapon_shot`).
//! 2. Delivery from the frozen WeaponTemplate: a ProjectileObject launch, a
//!    WeaponSpeed-delayed damage, or instant `dealDamageInternal` with the
//!    authored primary/secondary radii, DamageType, DeathType and status.
//! 3. Ammo, reload timers, shot count and FiringTracker commit after the
//!    template has fired (`commit_deferred_weapon_fire_after_effects`).
//!
//! No unit, template or weapon name selects behavior here: everything comes
//! from the receiving session's WeaponTemplate selected for the slot. This is
//! the same shot operation the nested AttackStateMachine and passive weapons
//! use, so every attacker shares one authored delivery path.
use super::*;

impl GameLogic {
    /// True when `slot` of `attacker_id` fires an admitted WeaponTemplate.
    pub(super) fn slot_fires_authored_weapon(&self, attacker_id: ObjectId, slot: u8) -> bool {
        self.objects
            .get(&attacker_id)
            .is_some_and(|attacker| attacker.selected_native_weapon_rule(slot).is_some())
    }

    /// Fire `slot`'s authored weapon at `target_id` through the shared shot
    /// operation. Returns `NoShot` when the weapon declines to fire (not
    /// ready, pre-attack wind-up, jammed); otherwise the shot is fully
    /// delivered and committed, so the caller must not commit it again.
    pub(super) fn fire_authored_object_shot_with_effects(
        &mut self,
        input: CombatAttackInput,
        target_id: ObjectId,
        slot: u8,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> CombatShotResult {
        let attacker_id = input.attacker_id;
        let victim_infantry = self
            .objects
            .get(&target_id)
            .is_some_and(|victim| victim.is_kind_of(KindOf::Infantry));
        let projectile_team_id = self
            .objects
            .get(&attacker_id)
            .and_then(|object| object.owner_player_id)
            .and_then(|player_id| self.host_default_team_id(player_id));
        let Some((rates, bonus, origin)) = self.objects.get(&attacker_id).map(|attacker| {
            let rates = self.receiving_weapon_rates_of_fire(attacker);
            let bonus = self.receiving_weapon_bonus_fields_for_slot(attacker, slot);
            (rates, bonus, attacker.get_position())
        }) else {
            return CombatShotResult::NoShot;
        };
        let prepared = {
            let Some(attacker) = self.objects.get_mut(&attacker_id) else {
                return CombatShotResult::NoShot;
            };
            attacker.prepare_passive_weapon_shot_with_operation_and_solo_set(
                slot,
                target_id,
                input.current_time,
                victim_infantry,
                self.frame,
                origin,
                &mut self.combat_system.fire_sound_loop_events,
                &mut self.attack_events,
                self.weapon_definitions
                    .as_ref()
                    .map(|_| &self.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                &self.solo_weapon_bonus_set,
                bonus.0,
                bonus.3,
                rates,
                &self.logic_random,
                projectile_team_id,
                false,
            )
        };
        let Some((fired_slot, shot)) = prepared else {
            return CombatShotResult::NoShot;
        };
        if let Err(error) = self.deliver_and_commit_authored_shot(attacker_id, fired_slot, shot, effects) {
            return CombatShotResult::Failed(error);
        }
        self.queue_authored_shot_sound(attacker_id, fired_slot);
        // C++ AssaultTransportAIUpdate (AssaultTransportAIUpdate.cpp:150-260)
        // sends the transport's passengers at the victim while it attacks.
        // Keyed on the authored module, never the transport's name.
        if self.objects.get(&attacker_id).is_some_and(|attacker| {
            attacker
                .thing()
                .template
                .authors_behavior_module("AssaultTransportAIUpdate")
        }) {
            let _ = self.apply_troop_crawler_assault_deploy_with_effects(
                attacker_id,
                target_id,
                effects,
            );
        }
        CombatShotResult::Delivered
    }

    /// Fire `slot`'s authored weapon at a ground position (force-attack ground,
    /// C++ `Weapon::fireWeapon(source, pos)`) through the shared operation.
    pub(super) fn fire_authored_ground_shot_with_effects(
        &mut self,
        input: CombatAttackInput,
        target_location: Vec3,
        slot: u8,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> CombatShotResult {
        let attacker_id = input.attacker_id;
        let projectile_team_id = self
            .objects
            .get(&attacker_id)
            .and_then(|object| object.owner_player_id)
            .and_then(|player_id| self.host_default_team_id(player_id));
        let Some((rates, bonus, origin)) = self.objects.get(&attacker_id).map(|attacker| {
            let rates = self.receiving_weapon_rates_of_fire(attacker);
            let bonus = self.receiving_weapon_bonus_fields_for_slot(attacker, slot);
            (rates, bonus, attacker.get_position())
        }) else {
            return CombatShotResult::NoShot;
        };
        let prepared = {
            let Some(attacker) = self.objects.get_mut(&attacker_id) else {
                return CombatShotResult::NoShot;
            };
            attacker.prepare_passive_position_shot_with_operation_and_solo_set(
                slot,
                target_location,
                input.current_time,
                false,
                self.frame,
                origin,
                &mut self.combat_system.fire_sound_loop_events,
                &mut self.attack_events,
                self.weapon_definitions
                    .as_ref()
                    .map(|_| &self.projectile_definitions),
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                self.frame,
                &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                &self.solo_weapon_bonus_set,
                bonus.0,
                bonus.3,
                rates,
                &self.logic_random,
                projectile_team_id,
            )
        };
        let Some((fired_slot, shot)) = prepared else {
            return CombatShotResult::NoShot;
        };
        if let Err(error) = self.deliver_and_commit_authored_shot(attacker_id, fired_slot, shot, effects) {
            return CombatShotResult::Failed(error);
        }
        self.queue_authored_shot_sound(attacker_id, fired_slot);
        // AIAttackState: a ground command whose MaxShotsToFire are spent ends.
        let spent = if let Some(attacker) = self.objects.get_mut(&attacker_id) {
            let spent = attacker.max_shots_to_fire == 0;
            if spent {
                attacker.target_location = None;
                attacker.set_force_attack(false);
                attacker.set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            spent
        } else {
            false
        };
        if spent {
            self.set_turret_target_position(attacker_id, None);
        }
        CombatShotResult::Delivered
    }

    /// FireFX -> FireOCL -> delivery, then the post-fire ammo/timer commit
    /// (Weapon.cpp:889-949, 2617-2669) for a prepared authored shot.
    pub(in crate::game_logic) fn deliver_and_commit_authored_shot(
        &mut self,
        attacker_id: ObjectId,
        slot: u8,
        shot: crate::game_logic::combat::PendingProjectile,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.deliver_and_commit_prepared_shot(attacker_id, slot, shot, effects, true)
    }

    pub(in crate::game_logic) fn deliver_and_commit_prepared_shot(
        &mut self,
        attacker_id: ObjectId,
        slot: u8,
        shot: crate::game_logic::combat::PendingProjectile,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        blow_defector_cover: bool,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(attacker) = self.objects.get_mut(&attacker_id) else { return Ok(()); };
        let birth = attacker.visual_draw_identity_token.clone();
        let capture = attacker.take_pending_weapon_visual_capture();
        let commit = attacker.pending_weapon_fire_commit.take();
        let rule = commit.as_ref().and_then(|commit| commit.rule.clone());
        let is_disarm = matches!(shot.damage_type, crate::game_logic::combat::DamageType::Disarm);
        let delivered = self.deliver_owned_weapon_shot_with_rule_and_effects(
            slot, shot, capture, rule, effects,
        )?;

        let Some(commit) = commit else { return Ok(()); };
        let Some(attacker) = self.objects.get(&attacker_id).filter(|attacker| {
            std::sync::Arc::ptr_eq(&birth, &attacker.visual_draw_identity_token)
                && attacker.weapon_instance_revision(slot) == Some(commit.weapon_revision)
        }) else { return Ok(()); };
        // reloadAmmo recomputes bonuses after fireWeaponTemplate callbacks.
        let rates = self.receiving_weapon_rates_of_fire(attacker);
        let Some(attacker) = self.objects.get_mut(&attacker_id) else { return Ok(()); };
        if !delivered && blow_defector_cover && !is_disarm {
            attacker.advance_weapon_barrel_after_shot(slot);
        }
        let committed = attacker.commit_prepared_weapon_fire_after_effects(
            *commit,
            &mut self.combat_system.fire_sound_loop_events,
            Some(&self.solo_weapon_bonus_set),
            Some(&self.logic_random),
            Some(&rates),
        );
        if let Some((slot, target, name)) = committed {
            self.vary_cadence(attacker_id, slot);
            self.record_owned_weapon_shot(attacker_id, slot, target, name.as_deref());
            if blow_defector_cover
                && let Some(attacker) = self.objects.get_mut(&attacker_id).filter(|attacker| {
                    std::sync::Arc::ptr_eq(&birth, &attacker.visual_draw_identity_token)
                })
            {
                attacker.blow_defector_cover();
            }
        }
        Ok(())
    }

    /// FiringTracker.cpp:66-160: condition callbacks precede the coast stamp,
    /// then speedUp/coolDown emit each changed bit in original source order.
    fn record_owned_weapon_shot(&mut self, id: ObjectId, slot: u8, target: Option<ObjectId>, name: Option<&str>) {
        let faerie = target.and_then(|id| self.objects.get(&id)).is_some_and(Object::is_faerie_fire);
        let Some(object) = self.objects.get_mut(&id) else { return };
        if object.weapon_bonus_target_faerie_fire != faerie {
            object.weapon_bonus_target_faerie_fire = faerie;
            self.notify_owned_weapon_bonus_change(id);
        }
        let Some(object) = self.objects.get_mut(&id) else { return };
        let rule = object.selected_native_weapon_rule(slot);
        let Some(rule) = rule else {
            let next = object.possible_next_shot_frame_for_slot_with_solo_set(
                slot, self.frame, &self.solo_weapon_bonus_set,
            );
            object.record_shot_at_target_with_optional_solo_set(
                target, self.frame, next, Some(&self.solo_weapon_bonus_set), None, None,
            );
            object.stamp_fire_sound_loop_after_shot(
                self.frame, name, &mut self.combat_system.fire_sound_loop_events,
            );
            object.stamp_auto_reload_when_idle_from_slot(slot, self.frame);
            return;
        };
        // C++ has exactly one FiringTracker::shotFired notification per
        // accepted shot (Object.cpp:1457-1467, FiringTracker.cpp:60-160).
        // Structure gattling's specialized lane applies that notification in
        // advance_gattling_building_continuous_fire after this shared shot
        // operation returns. Running the generic derivation here as well
        // double-counted the shot and alternately promoted/demoted the same
        // tracker; leave victim/count/coast/level to that lane.
        let specialized_structure_gattling =
            crate::game_logic::host_base_defense::is_authored_gattling_building(
                object.weapon_name_for_slot(0),
            );
        object.pre_attack_ready_at = 0.0;
        object.stamp_auto_reload_when_idle_from_slot(slot, self.frame);
        if !specialized_structure_gattling {
            if object.consecutive_shot_target == target || self.frame < object.continuous_fire_coast_until_frame {
                object.consecutive_shots_at_target = object.consecutive_shots_at_target.saturating_add(1);
            } else {
                object.consecutive_shots_at_target = 1;
            }
            object.consecutive_shot_target = target;
            let next = object.weapon_slot(slot).map_or(self.frame, |weapon| weapon.next_fire_frame);
            object.continuous_fire_coast_until_frame = if rule.continuous_fire_coast_frames == 0 {
                0
            } else { next.wrapping_add(rule.continuous_fire_coast_frames) };
            let count = i64::from(object.consecutive_shots_at_target);
            let one = i64::from(rule.continuous_fire_one_shots_needed);
            let two = i64::from(rule.continuous_fire_two_shots_needed);
            let level = object.continuous_fire_level;
            let cool = (level == 1 && count < one) || (level == 2 && count < two);
            let speed = (level == 0 && count > one) || (level == 1 && count > two);
            if cool {
                self.cool_down_owned_firing_tracker(id);
            } else if speed {
                if level == 1 {
                    // FAST set while MEAN is still present, then MEAN cleared.
                    if let Some(object) = self.objects.get_mut(&id) {
                        object.continuous_fire_level = 3;
                    }
                    self.notify_owned_weapon_bonus_change(id);
                    if let Some(object) = self.objects.get_mut(&id) {
                        object.continuous_fire_level = 2;
                    }
                    self.notify_owned_weapon_bonus_change(id);
                } else {
                    if let Some(object) = self.objects.get_mut(&id) {
                        object.continuous_fire_level = 1;
                    }
                    self.notify_owned_weapon_bonus_change(id);
                }
            }
        }
        let Some(object) = self.objects.get_mut(&id) else { return };
        object.stamp_fire_sound_loop_after_shot(
            self.frame, Some(&rule.name), &mut self.combat_system.fire_sound_loop_events,
        );
        object.refresh_weapon_fire_status_at_frame(self.frame, &[1.0; 3]);
    }

    fn cool_down_owned_firing_tracker(&mut self, id: ObjectId) {
        let Some(object) = self.objects.get(&id) else { return };
        let level = object.continuous_fire_level;
        if level & 2 != 0 {
            if let Some(object) = self.objects.get_mut(&id) {
                object.continuous_fire_level &= !2;
            }
            self.notify_owned_weapon_bonus_change(id);
        }
        if level & 1 != 0 {
            if let Some(object) = self.objects.get_mut(&id) {
                object.continuous_fire_level &= !1;
            }
            self.notify_owned_weapon_bonus_change(id);
        }
        let Some(object) = self.objects.get_mut(&id) else { return };
        if level == 0 {
            object.continuous_fire_coast_until_frame = 0;
        }
        object.consecutive_shots_at_target = 0;
        object.consecutive_shot_target = None;
    }

    pub(in crate::game_logic) fn tick_owned_firing_tracker_coast(&mut self, id: ObjectId) {
        let Some(object) = self.objects.get(&id) else { return };
        let until = object.continuous_fire_coast_until_frame;
        if until == 0 || self.frame <= until { return; }
        if !(0..3).any(|slot| object.borrow_selected_native_weapon_rule(slot).is_some()) { return; }
        let Some(object) = self.objects.get_mut(&id) else { return };
        object.continuous_fire_coast_until_frame = self.frame.wrapping_add(30);
        self.cool_down_owned_firing_tracker(id);
    }

    /// FiringTracker::shotFired FireSound for a shot already delivered and
    /// committed (FiringTracker.cpp:144-155). The WeaponTemplate LaserName
    /// beam is emitted by the materializer before Body damage instead.
    fn queue_authored_shot_sound(&mut self, attacker_id: ObjectId, slot: u8) {
        let Some(rule) = self
            .objects
            .get(&attacker_id)
            .and_then(|attacker| attacker.selected_native_weapon_rule(slot))
        else {
            return;
        };
        // C++ FiringTracker.cpp:138-155: shotFired is mutually exclusive —
        // when getFireSoundLoopTime() != 0, stamp_fire_sound_loop_after_shot
        // owns the looping FireSound and no one-shot FireSound is queued.
        if rule.fire_sound_loop_time != 0 {
            return;
        }
        let muzzle_pos = self
            .objects
            .get(&attacker_id)
            .map_or(Vec3::ZERO, Object::get_position);
        let fire_sound = rule.fire_sound.name();
        if !fire_sound.is_empty() {
            self.queue_audio_event(
                AudioEventRequest::new(fire_sound)
                    .with_object(attacker_id)
                    .with_position(muzzle_pos)
                    .with_priority(160),
            );
        }
    }
}

#[cfg(test)]
#[path = "authored_shot_tests.rs"]
mod authored_shot_tests;
