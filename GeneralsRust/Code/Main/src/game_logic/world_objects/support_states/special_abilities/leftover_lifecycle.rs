impl GameLogic {
    fn start_sa_preparation_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::SpecialAbilityKind,
        prep_ms: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_hero_abilities::{
            LOTUS_DISABLE_SPECIAL_OBJECT, LOTUS_STEAL_SPECIAL_OBJECT, SpecialAbilityChannel,
            SpecialAbilityKind, SpecialAbilityPhase,
        };
        let target_alive = self
            .objects
            .get(&target_id)
            .is_some_and(|target| target.is_alive() && !target.status.destroyed);
        if !target_alive
            || !self.special_ability_relationship_allows_target(object_id, target_id, kind)
            || self.special_ability_target_stealthed_undetected(target_id)
        {
            return false;
        }
        if !self.special_ability_consume_prep_charge(object_id, kind) {
            return false;
        }
        if let Some(object) = self.objects.get_mut(&object_id) {
            if !object.is_alive() {
                return false;
            }
            object.set_ai_state(
                AIState::SpecialAbility,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            object.set_status_using_ability(true);
        } else {
            return false;
        }
        let laser_name = match kind {
            SpecialAbilityKind::StealCash => Some(LOTUS_STEAL_SPECIAL_OBJECT),
            SpecialAbilityKind::DisableVehicle => Some(LOTUS_DISABLE_SPECIAL_OBJECT),
            _ => None,
        };
        let prep_frames = crate::game_logic::host_hero_abilities::hero_ms_to_frames(prep_ms).max(1);
        let special_object_id = laser_name.and_then(|name| {
            self.spawn_binary_data_stream_with_effects(
                object_id,
                target_id,
                prep_frames,
                name,
                effects,
            )
        });
        if matches!(
            kind,
            SpecialAbilityKind::StealCash | SpecialAbilityKind::DisableVehicle
        ) {
            // C++ startPreparation: tryInfiltrationEvent after createSpecialObject/initLaser.
            self.try_infiltration_event(target_id);
            self.special_ops.unit_abilities.hero_abilities.record_infiltration();
            self.special_ability_set_pack_model(object_id, false, false, true);
        }
        self.special_ability_notify_start_preparation_with_recipient(
            object_id,
            kind,
            effects.script_events,
        );
        let mut channel =
            SpecialAbilityChannel::new(kind, target_id, SpecialAbilityPhase::Preparing, prep_ms);
        channel.special_object_id = special_object_id;
        self.special_ops.unit_abilities.hero_abilities.set_ability_channel(object_id, channel);
        if matches!(
            kind,
            SpecialAbilityKind::StealCash | SpecialAbilityKind::DisableVehicle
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

    pub(crate) fn flee_after_plant(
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
        let dest_guess = crate::game_logic::host_hero_abilities::flee_position(
            pos,
            dir,
            flee_range,
            flip_after_unpack,
            None,
        );
        let mine = self.leftover_nearest_own_mine(dest_guess, team, flee_range);
        let dest = crate::game_logic::host_hero_abilities::flee_position(
            pos,
            dir,
            flee_range,
            flip_after_unpack,
            mine,
        );
        self.special_ops.unit_abilities.hero_abilities.take_ability_channel(object_id);
        self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
        self.special_ability_set_pack_model(object_id, false, false, false);
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.set_status_using_ability(false);
        }
        // C++ requestPath queues; processPathfindQueue later reads
        // getIgnoredObstacleID. Rust snapshots the pathfinder ignore into
        // the queued request, so the structure must be ignored before that
        // copy. The field write still happens after a refused assign.
        self.path_approach_with_state_ignoring(object_id, dest, AIState::Moving, Some(target_id));
        if let Some(obj) = self.objects.get_mut(&object_id) {
            obj.motion.blocking.ignored_obstacle_id = Some(target_id);
        }
    }

    pub(super) fn tick_special_ability_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::SpecialAbilityKind,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<SpecialAbilityTick> {
        use crate::game_logic::host_hero_abilities::{
            SpecialAbilityChannel, SpecialAbilityPhase, should_unstealth_during_unpack,
        };
        const EPS: f32 = 0.000_1;
        let (timings, variation) = self.ability_timings_for(object_id, kind);
        let channel = match self.special_ops.unit_abilities.hero_abilities.ability_channel(object_id).copied() {
            Some(channel) if channel.kind != kind || channel.target_id != target_id => {
                self.abort_special_ability_on_new_order_with_effects(object_id, effects);
                None
            }
            other => other,
        };
        match channel {
            None => {
                if crate::game_logic::host_hero_abilities::special_ability_need_to_face()
                    && self.special_ability_unit_can_face(object_id)
                {
                    self.start_facing(object_id, target_id);
                    self.special_ops.unit_abilities.hero_abilities.set_ability_channel(
                        object_id,
                        SpecialAbilityChannel::new(kind, target_id, SpecialAbilityPhase::Facing, 0),
                    );
                    return Ok(SpecialAbilityTick::Waiting);
                }
                let unpack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                    timings.unpack_ms,
                    variation,
                    &self.timing.logic_random,
                );
                if unpack_ms > 0 {
                    self.begin_unpacking(object_id, target_id, kind, unpack_ms);
                    return Ok(SpecialAbilityTick::Waiting);
                }
                if !self.start_sa_preparation_with_effects(
                    object_id,
                    target_id,
                    kind,
                    timings.prep_ms,
                    effects,
                ) {
                    self.abort_special_ability_on_new_order_with_effects(object_id, effects);
                    self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
                    return Ok(SpecialAbilityTick::Finished);
                }
                if timings.prep_ms == 0 {
                    Ok(SpecialAbilityTick::Trigger)
                } else {
                    Ok(SpecialAbilityTick::Waiting)
                }
            }
            Some(channel) if channel.phase == SpecialAbilityPhase::Facing => {
                if self.continue_facing_with_effects(object_id, target_id, dt, effects) {
                    self.special_ops.unit_abilities.hero_abilities.set_ability_channel(object_id, channel);
                    return Ok(SpecialAbilityTick::Waiting);
                }
                let unpack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                    timings.unpack_ms,
                    variation,
                    &self.timing.logic_random,
                );
                if unpack_ms > 0 {
                    self.begin_unpacking(object_id, target_id, kind, unpack_ms);
                    return Ok(SpecialAbilityTick::Waiting);
                }
                if !self.start_sa_preparation_with_effects(
                    object_id,
                    target_id,
                    kind,
                    timings.prep_ms,
                    effects,
                ) {
                    self.abort_special_ability_on_new_order_with_effects(object_id, effects);
                    self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
                    return Ok(SpecialAbilityTick::Finished);
                }
                if timings.prep_ms == 0 {
                    Ok(SpecialAbilityTick::Trigger)
                } else {
                    Ok(SpecialAbilityTick::Waiting)
                }
            }
            Some(mut channel) if channel.phase == SpecialAbilityPhase::Unpacking => {
                channel.remaining_seconds = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
                if timings.pre_trigger_unstealth_ms > 0
                    && should_unstealth_during_unpack(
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
                    self.special_ops.unit_abilities.hero_abilities.set_ability_channel(object_id, channel);
                    return Ok(SpecialAbilityTick::Waiting);
                }
                self.finish_unpack(object_id, &timings);
                if !self.start_sa_preparation_with_effects(
                    object_id,
                    target_id,
                    kind,
                    timings.prep_ms,
                    effects,
                ) {
                    self.abort_special_ability_on_new_order_with_effects(object_id, effects);
                    self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
                    return Ok(SpecialAbilityTick::Finished);
                }
                if timings.prep_ms == 0 {
                    Ok(SpecialAbilityTick::Trigger)
                } else {
                    Ok(SpecialAbilityTick::Waiting)
                }
            }
            Some(channel) if channel.phase == SpecialAbilityPhase::Preparing => {
                if self.special_ability_should_abort_prep(
                    object_id,
                    target_id,
                    kind,
                    timings.abort_range,
                ) {
                    let pack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                        timings.pack_ms,
                        variation,
                        &self.timing.logic_random,
                    );
                    if pack_ms > 0 {
                        self.begin_packing_with_effects(
                            object_id, target_id, kind, pack_ms, effects,
                        )?;
                        return Ok(SpecialAbilityTick::Waiting);
                    }
                    self.abort_special_ability_on_new_order_with_effects(object_id, effects);
                    self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
                    return Ok(SpecialAbilityTick::Finished);
                }
                if kind == crate::game_logic::host_hero_abilities::SpecialAbilityKind::DisableVehicle {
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
                    self.special_ops.unit_abilities.hero_abilities.set_ability_channel(
                        object_id,
                        SpecialAbilityChannel {
                            remaining_seconds: remaining,
                            ..channel
                        },
                    );
                    Ok(SpecialAbilityTick::Waiting)
                } else {
                    Ok(SpecialAbilityTick::Trigger)
                }
            }
            Some(channel) if channel.phase == SpecialAbilityPhase::Packing => {
                let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
                if remaining > EPS {
                    self.special_ops.unit_abilities.hero_abilities.set_ability_channel(
                        object_id,
                        SpecialAbilityChannel {
                            remaining_seconds: remaining,
                            ..channel
                        },
                    );
                    Ok(SpecialAbilityTick::Waiting)
                } else {
                    self.special_ops.unit_abilities.hero_abilities.take_ability_channel(object_id);
                    self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
                    self.special_ability_set_pack_model(object_id, false, false, false);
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
                    Ok(SpecialAbilityTick::Finished)
                }
            }
            Some(_) => Ok(SpecialAbilityTick::Finished),
        }
    }
    pub(super) fn begin_packing_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        kind: crate::game_logic::host_hero_abilities::SpecialAbilityKind,
        pack_ms: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_hero_abilities::{SpecialAbilityChannel, SpecialAbilityPhase};
        self.stop_lotus_prep_sound_loop(object_id);
        self.kill_special_objects_with_effects(object_id, effects);
        if pack_ms == 0 {
            self.special_ops.unit_abilities.hero_abilities.take_ability_channel(object_id);
            self.special_ops.tactical_powers.pending_special_abilities.remove(&object_id);
            self.special_ability_set_pack_model(object_id, false, false, false);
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
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        self.special_ability_set_pack_model(object_id, false, true, false);
        self.special_ability_queue_pack_unpack_sound(object_id, kind, true);
        use crate::game_logic::audio_dispatch_impl::UnitVoiceSlot;
        use crate::game_logic::host_hero_abilities::SpecialAbilityKind;
        let slot = match kind {
            SpecialAbilityKind::StealCash => UnitVoiceSlot::StealCashComplete,
            SpecialAbilityKind::DisableVehicle => UnitVoiceSlot::DisableVehicleComplete,
            SpecialAbilityKind::PlantTimed
            | SpecialAbilityKind::PlantRemote
            | SpecialAbilityKind::LaserGuided => UnitVoiceSlot::TaskComplete,
        };
        if let Some((request, position)) = self.completion_voice(object_id, slot) {
            self.queue_audio_event(request.with_position(position));
        }
        self.special_ops.unit_abilities.hero_abilities.set_ability_channel(
            object_id,
            SpecialAbilityChannel::new(kind, target_id, SpecialAbilityPhase::Packing, pack_ms),
        );
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn packing_voice_uses_only_the_authored_ability_slot() {
    use crate::game_logic::host_hero_abilities::SpecialAbilityKind;
    use crate::game_logic::{CapturePowerKind, GameMode, ScriptPresentationEffects, Team};

    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "PackingVoice.ini".into(),
            "Object Agent
              KindOf = INFANTRY SELECTABLE
              VoiceTaskComplete = Ordinary
              UnitSpecificSounds
                VoiceStealCashComplete = Cash
                VoiceCaptureBuildingComplete = Building
              End
              Body = ActiveBody Body
                MaxHealth = 100
                InitialHealth = 100
              End
            End"
                .into(),
        )])
        .unwrap();
    world.start_new_game(GameMode::SinglePlayer).unwrap();
    let agent = world.create_object("Agent", Team::USA, Vec3::X).unwrap();
    let target = world.create_object("Agent", Team::USA, Vec3::Y).unwrap();
    world.queued_audio_events.drain_requests();

    for kind in [
        SpecialAbilityKind::DisableVehicle,
        SpecialAbilityKind::StealCash,
        SpecialAbilityKind::PlantRemote,
    ] {
        world
            .begin_packing_with_effects(
                agent,
                target,
                kind,
                500,
                &mut ScriptPresentationEffects::default(),
            )
            .unwrap();
    }
    world.begin_capture_packing_pose(agent, CapturePowerKind::BlackLotus, false);
    world.begin_capture_packing_pose(agent, CapturePowerKind::BlackLotus, true);
    world.begin_capture_packing_pose(agent, CapturePowerKind::Ranger, true);

    // Packing also stops the prep loop and plays the non-voice pack effect.
    let requests: Vec<_> = world
        .queued_audio_events
        .drain_requests()
        .into_iter()
        .filter(|r| !r.stop && r.event_type != "BlackLotusPack")
        .collect();
    let names: Vec<_> = requests.iter().map(|r| r.event_type.as_str()).collect();
    assert_eq!(names, ["Cash", "Ordinary", "Building", "Ordinary"]);
    assert!(requests.iter().all(|r| r.object_id == Some(agent)));
    assert_eq!(requests[0].position, Some(Vec3::X));
    assert_eq!(requests[2].priority, 150);
}
