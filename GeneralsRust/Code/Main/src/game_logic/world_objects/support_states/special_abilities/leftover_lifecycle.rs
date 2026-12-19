impl GameLogic {
    fn leftover_start_sa_preparation(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        prep_ms: u32,
    ) -> bool {
        self.leftover_start_sa_preparation_with_effects(
            object_id,
            target_id,
            kind,
            prep_ms,
            &mut Default::default(),
        )
    }

    fn leftover_start_sa_preparation_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        prep_ms: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_hero_abilities::{
            LOTUS_DISABLE_SPECIAL_OBJECT, LOTUS_STEAL_SPECIAL_OBJECT, LeftoverSaChannel,
            LeftoverSaKind, LeftoverSaPhase,
        };
        let target_alive = self
            .objects
            .get(&target_id)
            .is_some_and(|target| target.is_alive() && !target.status.destroyed);
        if !target_alive
            || self.leftover_sa_target_is_ally(object_id, target_id)
            || self.leftover_sa_target_stealthed_undetected(target_id)
        {
            return false;
        }
        if !self.leftover_sa_consume_prep_charge(object_id, kind) {
            return false;
        }
        if let Some(object) = self.objects.get_mut(&object_id) {
            if !object.is_alive() {
                return false;
            }
            object.set_ai_state(
                AIState::SpecialAbility,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            object.set_status_using_ability(true);
        } else {
            return false;
        }
        let laser_name = match kind {
            LeftoverSaKind::StealCash => Some(LOTUS_STEAL_SPECIAL_OBJECT),
            LeftoverSaKind::DisableVehicle => Some(LOTUS_DISABLE_SPECIAL_OBJECT),
            _ => None,
        };
        let prep_frames = crate::game_logic::host_hero_abilities::hero_ms_to_frames(prep_ms).max(1);
        let special_object_id = laser_name.and_then(|name| {
            self.leftover_spawn_binary_data_stream_with_effects(
                object_id,
                target_id,
                prep_frames,
                name,
                effects,
            )
        });
        if matches!(
            kind,
            LeftoverSaKind::StealCash | LeftoverSaKind::DisableVehicle
        ) {
            // C++ startPreparation: tryInfiltrationEvent after createSpecialObject/initLaser.
            self.try_infiltration_event(target_id);
            self.hero_abilities.record_leftover_infiltration();
            self.leftover_sa_set_pack_model(object_id, false, false, true);
        }
        self.leftover_sa_notify_start_preparation_with_recipient(
            object_id,
            kind,
            effects.script_events,
        );
        let mut channel =
            LeftoverSaChannel::new(kind, target_id, LeftoverSaPhase::Preparing, prep_ms);
        channel.special_object_id = special_object_id;
        self.hero_abilities.set_leftover_channel(object_id, channel);
        if matches!(
            kind,
            LeftoverSaKind::StealCash | LeftoverSaKind::DisableVehicle
        ) {
            self.queue_object_named_audio(
                object_id,
                crate::game_logic::host_hero_abilities::LOTUS_PREP_SOUND_LOOP,
                140,
                true,
                false,
            );
        }
        true
    }

    pub(crate) fn leftover_flee_after_plant(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        team: crate::game_logic::Team,
        flee_range: f32,
        flip_after_unpack: bool,
    ) {
        let (pos, dir) = match self.objects.get(&object_id) {
            Some(obj) => (obj.get_position(), obj.unit_direction_xz()),
            None => return,
        };
        let dest_guess = crate::game_logic::host_hero_abilities::leftover_flee_position(
            pos,
            dir,
            flee_range,
            flip_after_unpack,
            None,
        );
        let mine = self.leftover_nearest_own_mine(dest_guess, team, flee_range);
        let dest = crate::game_logic::host_hero_abilities::leftover_flee_position(
            pos,
            dir,
            flee_range,
            flip_after_unpack,
            mine,
        );
        self.hero_abilities.take_leftover_channel(object_id);
        self.pending_special_abilities.remove(&object_id);
        self.leftover_sa_set_pack_model(object_id, false, false, false);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.set_status_using_ability(false);
        }
        // C++ requestPath queues; processPathfindQueue later reads
        // getIgnoredObstacleID. Rust snapshots the pathfinder ignore into
        // the queued request, so the structure must be ignored before that
        // copy. The field write still happens after a refused assign.
        self.path_approach_with_state_ignoring(object_id, dest, AIState::Moving, Some(target_id));
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.ignored_obstacle_id = Some(target_id);
        }
    }

    pub(super) fn tick_leftover_special_ability(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        dt: f32,
    ) -> generals_sim::GameLogicResult<LeftoverSaTick> {
        self.tick_leftover_special_ability_with_effects(
            object_id,
            target_id,
            kind,
            dt,
            &mut Default::default(),
        )
    }

    pub(super) fn tick_leftover_special_ability_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<LeftoverSaTick> {
        use crate::game_logic::host_hero_abilities::{
            LeftoverSaChannel, LeftoverSaPhase, leftover_should_unstealth_during_unpack,
        };
        const EPS: f32 = 0.000_1;
        let (timings, variation) = self.leftover_timings_for(object_id, kind);
        let channel = match self.hero_abilities.leftover_channel(object_id).copied() {
            Some(channel) if channel.kind != kind || channel.target_id != target_id => {
                self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, effects);
                None
            }
            other => other,
        };
        match channel {
            None => {
                if crate::game_logic::host_hero_abilities::leftover_sa_need_to_face()
                    && self.leftover_sa_unit_can_face(object_id)
                {
                    self.leftover_start_facing(object_id, target_id);
                    self.hero_abilities.set_leftover_channel(
                        object_id,
                        LeftoverSaChannel::new(kind, target_id, LeftoverSaPhase::Facing, 0),
                    );
                    return Ok(LeftoverSaTick::Waiting);
                }
                let unpack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                    timings.unpack_ms,
                    variation,
                    &self.logic_random,
                );
                if unpack_ms > 0 {
                    self.leftover_begin_unpacking(object_id, target_id, kind, unpack_ms);
                    return Ok(LeftoverSaTick::Waiting);
                }
                if !self.leftover_start_sa_preparation_with_effects(
                    object_id,
                    target_id,
                    kind,
                    timings.prep_ms,
                    effects,
                ) {
                    self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, effects);
                    self.pending_special_abilities.remove(&object_id);
                    return Ok(LeftoverSaTick::Finished);
                }
                if timings.prep_ms == 0 {
                    Ok(LeftoverSaTick::Trigger)
                } else {
                    Ok(LeftoverSaTick::Waiting)
                }
            }
            Some(channel) if channel.phase == LeftoverSaPhase::Facing => {
                if self.leftover_continue_facing_with_effects(object_id, target_id, dt, effects) {
                    self.hero_abilities.set_leftover_channel(object_id, channel);
                    return Ok(LeftoverSaTick::Waiting);
                }
                let unpack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                    timings.unpack_ms,
                    variation,
                    &self.logic_random,
                );
                if unpack_ms > 0 {
                    self.leftover_begin_unpacking(object_id, target_id, kind, unpack_ms);
                    return Ok(LeftoverSaTick::Waiting);
                }
                if !self.leftover_start_sa_preparation_with_effects(
                    object_id,
                    target_id,
                    kind,
                    timings.prep_ms,
                    effects,
                ) {
                    self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, effects);
                    self.pending_special_abilities.remove(&object_id);
                    return Ok(LeftoverSaTick::Finished);
                }
                if timings.prep_ms == 0 {
                    Ok(LeftoverSaTick::Trigger)
                } else {
                    Ok(LeftoverSaTick::Waiting)
                }
            }
            Some(mut channel) if channel.phase == LeftoverSaPhase::Unpacking => {
                channel.remaining_seconds = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
                if timings.pre_trigger_unstealth_ms > 0
                    && leftover_should_unstealth_during_unpack(
                        channel.remaining_seconds,
                        timings.pre_trigger_unstealth_ms,
                    )
                    && !channel.unstealthed
                {
                    if let Some(obj) = self.objects.get_mut(&object_id) {
                        obj.set_status_detected(true);
                    }
                    channel.unstealthed = true;
                }
                if channel.remaining_seconds > EPS {
                    self.hero_abilities.set_leftover_channel(object_id, channel);
                    return Ok(LeftoverSaTick::Waiting);
                }
                self.leftover_finish_unpack(object_id, &timings);
                if !self.leftover_start_sa_preparation_with_effects(
                    object_id,
                    target_id,
                    kind,
                    timings.prep_ms,
                    effects,
                ) {
                    self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, effects);
                    self.pending_special_abilities.remove(&object_id);
                    return Ok(LeftoverSaTick::Finished);
                }
                if timings.prep_ms == 0 {
                    Ok(LeftoverSaTick::Trigger)
                } else {
                    Ok(LeftoverSaTick::Waiting)
                }
            }
            Some(channel) if channel.phase == LeftoverSaPhase::Preparing => {
                if self.leftover_sa_should_abort_prep(
                    object_id,
                    target_id,
                    kind,
                    timings.abort_range,
                ) {
                    let pack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                        timings.pack_ms,
                        variation,
                        &self.logic_random,
                    );
                    if pack_ms > 0 {
                        self.leftover_begin_packing_with_effects(
                            object_id, target_id, kind, pack_ms, effects,
                        )?;
                        return Ok(LeftoverSaTick::Waiting);
                    }
                    self.abort_leftover_sa_channel_on_new_order_with_effects(object_id, effects);
                    self.pending_special_abilities.remove(&object_id);
                    return Ok(LeftoverSaTick::Finished);
                }
                if kind == crate::game_logic::host_hero_abilities::LeftoverSaKind::DisableVehicle {
                    // C++ continuePreparation re-initLaser each prep frame.
                    let _ = self.reinit_special_ability_laser_with_effects(
                        object_id,
                        target_id,
                        channel.special_object_id,
                        effects,
                    );
                }
                let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);

                if remaining > EPS {
                    self.hero_abilities.set_leftover_channel(
                        object_id,
                        LeftoverSaChannel {
                            remaining_seconds: remaining,
                            ..channel
                        },
                    );
                    Ok(LeftoverSaTick::Waiting)
                } else {
                    Ok(LeftoverSaTick::Trigger)
                }
            }
            Some(channel) if channel.phase == LeftoverSaPhase::Packing => {
                let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
                if remaining > EPS {
                    self.hero_abilities.set_leftover_channel(
                        object_id,
                        LeftoverSaChannel {
                            remaining_seconds: remaining,
                            ..channel
                        },
                    );
                    Ok(LeftoverSaTick::Waiting)
                } else {
                    self.hero_abilities.take_leftover_channel(object_id);
                    self.pending_special_abilities.remove(&object_id);
                    self.leftover_sa_set_pack_model(object_id, false, false, false);
                    if let Some(obj) = self.objects.get_mut(&object_id) {
                        obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                        obj.set_status_using_ability(false);
                        obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                    }
                    self.set_ai_state_decision_aware_with_effects(
                        object_id,
                        AIState::Idle,
                        effects,
                    )?;
                    Ok(LeftoverSaTick::Finished)
                }
            }
            Some(_) => Ok(LeftoverSaTick::Finished),
        }
    }
    pub(super) fn leftover_begin_packing(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        pack_ms: u32,
    ) -> generals_sim::GameLogicResult<()> {
        self.leftover_begin_packing_with_effects(
            object_id,
            target_id,
            kind,
            pack_ms,
            &mut Default::default(),
        )
    }

    pub(super) fn leftover_begin_packing_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::LeftoverSaKind,
        pack_ms: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_hero_abilities::{LeftoverSaChannel, LeftoverSaPhase};
        self.stop_lotus_prep_sound_loop(object_id);
        self.leftover_kill_special_objects_with_effects(object_id, effects);
        if pack_ms == 0 {
            self.hero_abilities.take_leftover_channel(object_id);
            self.pending_special_abilities.remove(&object_id);
            self.leftover_sa_set_pack_model(object_id, false, false, false);
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                obj.set_status_using_ability(false);
                obj.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
            }
            self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
            return Ok(());
        }
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            obj.set_status_using_ability(false);
            obj.set_ai_state(
                AIState::SpecialAbility,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        self.leftover_sa_set_pack_model(object_id, false, true, false);
        self.leftover_sa_queue_pack_unpack_sound(object_id, kind, true);
        // C++ SpecialAbilityUpdate.cpp:742-764 — startPacking(success) plays
        // the task-complete voice family as the unit begins packing away:
        // per-unit VoiceStealCashComplete / VoiceDisableVehicleComplete, else
        // the template VoiceTaskComplete slot. No local gate (device filters).
        if let Some(obj) = self.objects.get(&object_id) {
            let per_unit_key = match kind {
                crate::game_logic::host_hero_abilities::LeftoverSaKind::StealCash => {
                    Some("VoiceStealCashComplete")
                }
                crate::game_logic::host_hero_abilities::LeftoverSaKind::DisableVehicle => {
                    Some("VoiceDisableVehicleComplete")
                }
                crate::game_logic::host_hero_abilities::LeftoverSaKind::PlantTimed
                | crate::game_logic::host_hero_abilities::LeftoverSaKind::PlantRemote
                | crate::game_logic::host_hero_abilities::LeftoverSaKind::LaserGuided => None,
            };
            let complete_event = per_unit_key
                .and_then(|key| {
                    crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
                        obj.get_template(),
                        key,
                    )
                })
                .or_else(|| {
                    crate::game_logic::audio_dispatch_impl::resolve_receiving_unit_voice(
                        obj.get_template(),
                        crate::game_logic::audio_dispatch_impl::UnitVoiceSlot::TaskComplete,
                    )
                });
            if let Some(event) = complete_event {
                let pos = obj.get_position();
                self.queue_audio_event(
                    crate::game_logic::game_logic::AudioEventRequest::new(&event)
                        .with_object(object_id)
                        .with_position(pos),
                );
            }
        }
        self.hero_abilities.set_leftover_channel(
            object_id,
            LeftoverSaChannel::new(kind, target_id, LeftoverSaPhase::Packing, pack_ms),
        );
        Ok(())
    }
}
