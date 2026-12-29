//! Deferred damage, death effects and post-callback object identity.
use super::*;
use crate::assets::LiveDrawPlaybackIdentity;
use crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxEvent;

enum DamageFx {
    Transition,
    Death { killer: Option<ObjectId> },
}

impl GameLogic {
    pub(super) fn deliver_actor_damage(
        &mut self,
        object_id: ObjectId,
        work: DamageWork,
        death: DeathStep,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let effects_due = !work.is_empty() || death == DeathStep::Destroy;
        if death == DeathStep::Destroy
            && !self.finish_death_weapon(object_id, presentation_effects)?
        {
            return Ok(false);
        }
        if work.helicopter {
            self.sync_helicopter_attach_particle(object_id);
        }
        if work.topple {
            self.update_owned_structure_topple_with_effects(object_id, presentation_effects)
                .map_err(generals_sim::GameLogicError::Configuration)?;
        }
        // Reactions ran in the Body callback. Only continuous weapons tick here.
        if work.weapon
            || self.objects.get(&object_id).is_some_and(|object| {
                !object
                    .abilities
                    .powers
                    .temporary_weapon_runtime
                    .damaged
                    .is_empty()
            })
        {
            let done = self
                .execute_temporary_weapon_continuous_with_effects(object_id, presentation_effects);
            self.carry_on("execute_temporary_weapon_continuous_with_effects", done)?;
        }
        if effects_due {
            self.apply_damage_transitions(object_id, presentation_effects)
        } else {
            Ok(true)
        }
    }

    fn finish_damage_callbacks(
        &mut self,
        object_id: ObjectId,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        // C++ BoneFXUpdate::update: bounded borrow -> effect -> timer -> next slot.
        if self
            .objects
            .get(&object_id)
            .is_some_and(|object| object.condition.damage.bone_fx_damage.is_some())
        {
            let done = self.update_owned_bone_fx_with_effects(object_id, presentation_effects);
            self.carry_on("update_owned_bone_fx_with_effects", done)?;
        }
        // C++ CreateObjectDie (spawn after death FX).

        if self
            .objects
            .get(&object_id)
            .is_some_and(has_pending_creation)
        {
            let done =
                self.apply_pending_create_object_die_with_effects(object_id, presentation_effects);
            self.carry_on("apply_pending_create_object_die_with_effects", done)?;
        }
        // C++ AIUpdateInterface::update transitions a marked AI to AI_DEAD
        // only after the die callbacks and provider update have run. The
        // transition locks AI commands but does not skip locomotor/physics.
        if self
            .objects
            .get(&object_id)
            .is_some_and(|object| object.ai_death_pending() && object.ai_state() != AIState::Dead)
        {
            return match self.enter_base_ai_dead_owned(object_id, presentation_effects) {
                Ok(entered) => Ok(entered),
                Err(error) if self.work.faults.absorb("enter_base_ai_dead", &error) => Ok(true),
                Err(error) => Err(error),
            };
        }
        Ok(false)
    }

    pub(super) fn finish_actor_update(
        &mut self,
        object_id: ObjectId,
        pass: AiPass,
        after: AfterDamage,
        death: DeathStep,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let AfterDamage {
            lifetime_kill,
            poison_kill,
            missile_idle_audio,
            disguise_halfpoint,
        } = after;

        let ai_dead_entered_this_tick =
            self.finish_damage_callbacks(object_id, presentation_effects)?;
        if lifetime_kill {
            // The receiving kill driver already delivered onDie/retention.
            // Never turn a retained corpse into a second forced destroy.
            return Ok(());
        }
        if let Some(LauncherAudio { play, stop, pos }) = missile_idle_audio {
            let request = |name: &str| {
                AudioEventRequest::new(name)
                    .with_object(object_id)
                    .with_position(pos)
                    .with_priority(160)
            };
            if let Some(name) = play.filter(|name| !name.is_empty()) {
                self.queue_audio_event(request(&name).looping());
            }
            if let Some(name) = stop.filter(|name| !name.is_empty()) {
                self.queue_audio_event(request(&name).stopping());
            }
        }
        if let Some((pos, gaining, has_victim)) = disguise_halfpoint {
            self.present_disguise_transition(
                object_id,
                pos,
                gaining,
                has_victim,
                presentation_effects,
            );
        }

        if poison_kill || death == DeathStep::Kill {
            self.mark_object_for_destruction_with_effects(object_id, None, presentation_effects)?;
            return Ok(());
        }
        if death == DeathStep::Destroy {
            // CPP SlowDeath/JetSlowDeath/HelicopterSlowDeath finish with
            // destroyObject; they must not re-enter the onDie latch.
            // Preserve the team admitted at lethal for DestructionEvent.killer
            // (scoreTheKill already ran; destroy_list fallback still needs credit).
            let credit = self
                .objects
                .get(&object_id)
                .and_then(|object| object.life.demise.deferred_destruction_credit);
            self.request_object_destruction_with_effects(object_id, credit, presentation_effects)?;
            return Ok(());
        }
        self.dispatch_surviving_ai(
            object_id,
            pass,
            ai_dead_entered_this_tick,
            presentation_effects,
        )
    }

    fn present_disguise_transition(
        &mut self,
        object_id: ObjectId,
        pos: glam::Vec3,
        gaining: bool,
        has_victim: bool,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::host_bomb_truck_disguise::{
            BOMB_TRUCK_DISGUISE_REVEALED_FAILURE_AUDIO, BOMB_TRUCK_DISGUISE_REVEALED_SUCCESS_AUDIO,
            BOMB_TRUCK_DISGUISE_STARTED_AUDIO,
        };
        let sound = if gaining {
            BOMB_TRUCK_DISGUISE_STARTED_AUDIO
        } else if has_victim {
            BOMB_TRUCK_DISGUISE_REVEALED_SUCCESS_AUDIO
        } else {
            BOMB_TRUCK_DISGUISE_REVEALED_FAILURE_AUDIO
        };
        self.queue_audio_event(
            crate::game_logic::AudioEventRequest::new(sound)
                .with_object(object_id)
                .with_position(pos)
                .with_priority(160),
        );
        let fx = self
            .objects
            .get(&object_id)
            .and_then(|object| {
                let template = &object.thing().template;
                if gaining {
                    template.stealth.stealth_disguise_fx.as_ref()
                } else {
                    template.stealth.stealth_disguise_reveal_fx.as_ref()
                }
            })
            .cloned();
        if let Some(fx) = fx {
            self.dispatch_fx_list_at_host_position_with_effects(&fx, pos, presentation_effects);
        }
    }

    fn dispatch_damage_fx(
        &mut self,
        object_id: ObjectId,
        position: Vec3,
        fx: &str,
        kind: DamageFx,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let (killer, priority) = match kind {
            DamageFx::Transition => (None, 130),
            DamageFx::Death { killer } => (killer, 190),
        };
        if self.dispatch_fx_list_at_host_object_with_effects(fx, object_id, killer, effects) {
            return;
        }
        #[cfg(feature = "game_client")]
        let mut sounds = self.fx_list_sound_names(fx);
        #[cfg(not(feature = "game_client"))]
        let mut sounds = crate::game_logic::sound_names_for_fx_list(fx);
        if sounds.is_empty() && matches!(kind, DamageFx::Death { .. }) {
            sounds = heli_fx_fallback_sounds(fx);
        }
        for sound in sounds {
            self.queue_audio_event(
                AudioEventRequest::new(&sound)
                    .with_object(object_id)
                    .with_position(position)
                    .with_priority(priority),
            );
        }
    }

    /// SlowDeathBehavior::doPhaseStuff(FINAL) delivers FX before the weapon.
    /// Both callbacks can replace the actor. Stop if either invalidates it.
    fn finish_death_weapon(
        &mut self,
        object_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        use crate::game_logic::host_temporary_weapon_behavior::{
            FireWeaponWhenDeadEphemeralWeaponSpec, TemporaryWeaponSlot,
        };
        let Some(obj) = self.objects.get_mut(&object_id) else {
            return Ok(true);
        };
        if !obj
            .life
            .slow_death
            .as_ref()
            .is_some_and(|slow| slow.weapon_final.is_some())
        {
            return Ok(true);
        }
        let birth = obj.display.visual_draw_identity_token.clone();
        let epoch = self.view.visual_world_epoch;
        let current = |world: &Self| {
            world.view.visual_world_epoch == epoch
                && world.objects.get(&object_id).is_some_and(|obj| {
                    std::sync::Arc::ptr_eq(&birth, &obj.display.visual_draw_identity_token)
                })
        };
        if let Some(fx) = obj.life.death_effects.pending_death_fx.take() {
            let pos = obj.get_position();
            self.dispatch_damage_fx(
                object_id,
                pos,
                &fx,
                DamageFx::Death { killer: None },
                effects,
            );
            if !current(self) {
                return Ok(false);
            }
        }
        // Take before firing so synchronous callbacks cannot fire it twice.
        let Some(weapon) = self
            .objects
            .get_mut(&object_id)
            .and_then(|obj| obj.life.slow_death.as_mut())
            .and_then(|slow| slow.weapon_final.take())
        else {
            return Ok(true);
        };
        let spec = FireWeaponWhenDeadEphemeralWeaponSpec {
            module_source_index: 0,
            weapon_template_name: weapon,
            weapon_slot: TemporaryWeaponSlot::Primary,
        };
        if !self
            .rules
            .combat_rules
            .weapon_definitions
            .as_ref()
            .is_some_and(|weapons| {
                weapons.contains_key(&spec.weapon_template_name.to_ascii_lowercase())
            })
            || self
                .create_and_fire_temp_weapon_with_effects(object_id, &spec, effects)?
                .is_none()
        {
            log::error!(
                "SlowDeath FINAL weapon '{}' is not available in the receiving world",
                spec.weapon_template_name
            );
        }
        Ok(current(self))
    }

    /// Effects can synchronously replace the object under the same numeric ID.
    fn apply_damage_transitions(
        &mut self,
        object_id: ObjectId,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        // C++ TransitionDamageFX + FXListDie → FXList::doFXObj / doFXPos.
        let Some(object) = self.objects.get_mut(&object_id) else {
            return Ok(false);
        };
        let transition_evs = object.take_pending_transition_damage_fx();
        let (death_fx, death_audio) = object.take_pending_death_fx_audio();
        let death_audio_stop = object.take_pending_death_audio_stop();
        let death_killer = object.condition.damage.last_damage_source;
        if transition_evs.is_empty() && death_fx.is_none() && death_audio.is_none() {
            return Ok(true);
        }
        // Draining the fields above changes neither pose nor Draw state.
        // Capture both before the first synchronous effect can change
        // the Object or replace its allocation under the same ID.

        let pos = object.get_position();
        let identity = Self::live_draw_playback_identity_in_world(
            &self.view.live_draw_playback_world,
            self.view.visual_world_epoch,
            object,
        );
        for event in transition_evs {
            if !self.apply_damage_transition(
                object_id,
                pos,
                &identity,
                event,
                presentation_effects,
            )? {
                return Ok(false);
            }
        }
        if !self.transition_owner_is_current(object_id, &identity) {
            return Ok(false);
        }
        if let Some(a) = death_audio {
            let mut req = AudioEventRequest::new(&a)
                .with_object(object_id)
                .with_position(pos)
                .with_priority(200);
            if death_audio_stop {
                req = req.stopping();
            } else if a.contains("DamagedLoop") || a.contains("DeathLoop") {
                req = req.looping();
            }
            self.queue_audio_event(req);
        }
        if let Some(fx) = death_fx {
            self.dispatch_damage_fx(
                object_id,
                pos,
                &fx,
                DamageFx::Death {
                    killer: death_killer,
                },
                presentation_effects,
            );
        }
        Ok(true)
    }

    fn transition_owner_is_current(
        &self,
        id: ObjectId,
        expected: &LiveDrawPlaybackIdentity,
    ) -> bool {
        self.objects.get(&id).is_some_and(|obj| {
            expected.matches_birth(
                &self.view.live_draw_playback_world,
                &obj.display.visual_draw_identity_token,
                self.view.visual_world_epoch,
                crate::assets::NativeDrawOwnerId::Actor(obj.id.0),
                obj.display.visual_object_generation,
            )
        })
    }

    fn apply_damage_transition(
        &mut self,
        object_id: ObjectId,
        pos: Vec3,
        identity: &LiveDrawPlaybackIdentity,
        ev: HostTransitionDamageFxEvent,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        if let Some(audio) = ev.audio_name {
            self.queue_audio_event(
                AudioEventRequest::new(&audio)
                    .with_object(object_id)
                    .with_position(pos)
                    .with_priority(140),
            );
        }
        if let Some(fx) = ev.fx_name {
            self.dispatch_damage_fx(
                object_id,
                pos,
                &fx,
                DamageFx::Transition,
                presentation_effects,
            );
        }
        for fx in ev.extra_fx_names {
            self.dispatch_fx_list_at_host_object_with_effects(
                &fx,
                object_id,
                None,
                presentation_effects,
            );
        }
        if !ev.ocl_names.is_empty() {
            let ocl = HostTransitionDamageFxEvent {
                ocl_names: ev.ocl_names,
                ocl_locs: ev.ocl_locs,
                ..Default::default()
            };
            self.execute_receiving_transition_damage_fx(
                object_id,
                identity,
                ocl,
                None,
                self.timing.frame,
                self.local_player_id(),
                presentation_effects,
            )?;
        }

        // Reentrant creation can replace the source before particle retirement.
        if !self.transition_owner_is_current(object_id, identity) {
            return Ok(false);
        }
        self.update_transition_particles(
            object_id,
            ev.clear_old_state,
            ev.new_state,
            &ev.particles,
            presentation_effects,
        );
        Ok(true)
    }

    fn update_transition_particles(
        &mut self,
        object_id: ObjectId,
        clear_old_state: Option<u8>,
        new_state: u8,
        particles: &[crate::game_logic::host_transition_damage_fx::HostTransitionParticle],
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) {
        if let Some(old) = clear_old_state
            && let Some(cfg) = self
                .objects
                .get_mut(&object_id)
                .and_then(|o| o.condition.damage.transition_damage_fx.as_mut())
        {
            for id in cfg.take_attached_ids(old) {
                self.weapons
                    .combat_particles
                    .deactivate(id, presentation_effects);
            }
        }
        if !particles.is_empty() {
            let ids =
                self.spawn_queued_transition_particles(object_id, particles, presentation_effects);
            if let Some(cfg) = self
                .objects
                .get_mut(&object_id)
                .and_then(|o| o.condition.damage.transition_damage_fx.as_mut())
            {
                cfg.store_attached_ids(new_state, ids);
            }
        }
    }

    /// C++ HelicopterSlowDeath beginSlowDeath attachParticle + follow object.
    fn sync_helicopter_attach_particle(&mut self, id: ObjectId) {
        let Some(obj) = self.objects.get_mut(&id) else {
            return;
        };
        let pos = obj.get_position();
        let Some(h) = obj.life.demise.helicopter_slow_death.as_mut() else {
            return;
        };
        if h.pending_attach {
            h.spawn_attach_particle(
                &mut self.weapons.combat_particles,
                pos,
                self.timing.frame,
                id,
            );
        } else if h.is_active() || h.attach_system_id.is_some() {
            h.sync_attach_particle_position(&mut self.weapons.combat_particles, pos);
        }
    }
}

/// Retail FXList.ini Sound nuggets when the FX store is not loaded.
fn heli_fx_fallback_sounds(fx: &str) -> Vec<String> {
    match fx {
        "FX_HelicopterHitGround" => vec!["ComancheCrash".into()],
        "FX_GroundedHelicopterBlowUp" | "FX_HelixHelicopterBlowUpBig" => {
            vec!["CarDie".into()]
        }
        "FX_HelicopterBladeExplosion" => vec!["ComancheSpinExplosion".into()],
        _ => Vec::new(),
    }
}
