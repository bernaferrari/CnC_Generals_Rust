impl GameLogic {
    /// Clear a completed Hacker Disable Building channel.  Unlike a generic
    /// `PendingSpecialAbility`, HDB has an authored PackTime, so this is only
    /// called after the packing timer has completed (or when the source itself
    /// is no longer able to pack).  Keep the order, channel and visible
    /// `IS_USING_ABILITY` state in one place so a later command cannot inherit
    /// an old physical channel.
    fn finish_hacker_disable_building_channel(
        &mut self,
        object_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.finish_hacker_disable_building_channel_with_effects(object_id, &mut Default::default())
    }

    fn finish_hacker_disable_building_channel_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.stop_hacker_disable_prep_sound_loop(object_id);
        self.leftover_kill_special_objects_with_effects(object_id, effects);
        self.pending_special_abilities.remove(&object_id);
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
            object.ignored_obstacle_id = None;
            object.hacker_disable_channel = None;
            object.set_status_using_ability(false);
            object.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                &mut self.queued_audio_events,
            ));
        }
        self.set_ai_state_decision_aware_with_effects(object_id, AIState::Idle, effects)?;
        Ok(())
    }

    /// Begin the parsed HDB `PackTime` after an interrupted or completed
    /// channel.  C++ packs on target death, alliance/relation loss, range
    /// abort, and after a non-persistent trigger; it does not instantly turn
    /// the hacker idle in any of those cases.
    fn begin_hacker_disable_building_packing(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        pack_time_ms: u32,
    ) -> generals_sim::GameLogicResult<()> {
        self.begin_hacker_disable_building_packing_with_effects(
            object_id,
            target_id,
            pack_time_ms,
            &mut Default::default(),
        )
    }

    fn begin_hacker_disable_building_packing_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        pack_time_ms: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.stop_hacker_disable_prep_sound_loop(object_id);
        self.leftover_kill_special_objects_with_effects(object_id, effects);
        let mut finish_now = false;
        let pack_time_ms = self
            .objects
            .get(&object_id)
            .and_then(|object| object.thing().template.hacker_disable_building.as_ref())
            .map(|meta| {
                crate::game_logic::thing::vary_pack_unpack_duration_ms(
                    pack_time_ms,
                    meta.pack_unpack_variation_factor,
                    &self.logic_random,
                )
            })
            .unwrap_or(pack_time_ms);
        if let Some(object) = self.objects.get_mut(&object_id) {
            if !object.is_alive() {
                finish_now = true;
            } else {
                object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                object.hacker_disable_channel =
                    Some(crate::game_logic::HackerDisableChannelState::new(
                        target_id,
                        crate::game_logic::HackerDisableChannelPhase::Packing,
                        pack_time_ms,
                    ));
                object.set_status_using_ability(false);
                object.set_ai_state(
                    AIState::SpecialAbility,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
        } else {
            finish_now = true;
        }
        if !finish_now {
            self.queue_hacker_disable_pack_unpack_sound(object_id, true);
        }
        if finish_now || pack_time_ms == 0 {
            self.finish_hacker_disable_building_channel_with_effects(object_id, effects)?;
        }
        Ok(())
    }

    /// Resolve the live ownership relationship for a channel already in
    /// flight.  Exact player ownership is authoritative; the old team path is
    /// retained only for wholly ownerless synthetic worlds so same-faction
    /// different-player objects never become accidental HDB targets.
    fn hacker_disable_building_channel_has_enemy_relation(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
    ) -> bool {
        use game_engine::common::game_common::Relationship;

        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let mut relation = match (source.owner_player_id, target.owner_player_id) {
            (Some(source_owner), Some(target_owner))
                if self.player_owner_for_host_object(source) == Some(source_owner)
                    && self.player_owner_for_host_object(target) == Some(target_owner) =>
            {
                self.player_relationship(source_owner, target_owner)
            }
            (None, None) if self.uses_legacy_team_ownership_fallback() => {
                if source.team == target.team {
                    Relationship::Allies
                } else if source.team == Team::Neutral || target.team == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            }
            _ => Relationship::Neutral,
        };
        // C++ Object::getRelationship (Object.cpp:1548-1568) default
        // hostility: two living players on different non-neutral teams are
        // ENEMIES even when the lobby carries no explicit playerEnemies row.
        // The click-authority gate (can_unit_hacker_disable_building) applies
        // this fallback; the running channel must not be stricter than the
        // click that opened it.
        if relation == Relationship::Neutral
            && source.team != Team::Neutral
            && target.team != Team::Neutral
            && source.team != target.team
        {
            relation = Relationship::Enemies;
        }
        relation == Relationship::Enemies
    }

    /// C++ `SpecialAbilityUpdate::isWithinStartAbilityRange` uses a 2D
    /// bounding-sphere envelope and shaves one quarter of a pathfinding cell
    /// from the approach threshold.  It is deliberately not the old fixed
    /// 150-unit HDB residual.
    fn hacker_disable_building_within_start_range(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
        metadata: &crate::game_logic::HackerDisableBuildingMetadata,
    ) -> bool {
        const PATHFIND_CELL_SIZE_F: f32 = 10.0;

        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let source_position = source.get_position();
        let target_position = target.get_position();
        let dx = source_position.x - target_position.x;
        let dz = source_position.z - target_position.z;
        let edge_distance = ((dx * dx + dz * dz).sqrt()
            - source.selection_radius.max(0.0)
            - target.selection_radius.max(0.0))
        .max(0.0);
        let start_range = (metadata.start_ability_range - PATHFIND_CELL_SIZE_F * 0.25).max(0.0);
        if edge_distance > start_range {
            return false;
        }
        if !metadata.approach_requires_los {
            return true;
        }
        let source_eye = glam::Vec3::new(
            source_position.x,
            source_position.y + source.selection_radius.max(5.0) * 0.5,
            source_position.z,
        );
        let target_eye = glam::Vec3::new(
            target_position.x,
            target_position.y + target.selection_radius.max(5.0) * 0.5,
            target_position.z,
        );
        self.is_clear_line_of_sight_terrain(source_eye, target_eye)
    }

    /// C++ `SpecialAbilityUpdate::isWithinAbilityAbortRange` has no start
    /// range undersize.  The source module default is effectively infinite,
    /// so only a finite authored abort range can interrupt preparation.
    fn hacker_disable_building_within_abort_range(
        &self,
        source_id: ObjectId,
        target_id: ObjectId,
        metadata: &crate::game_logic::HackerDisableBuildingMetadata,
    ) -> bool {
        const DEFAULT_ABILITY_RANGE: f32 = 10_000_000.0;

        if metadata.ability_abort_range >= DEFAULT_ABILITY_RANGE {
            return true;
        }
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        let source_position = source.get_position();
        let target_position = target.get_position();
        let dx = source_position.x - target_position.x;
        let dz = source_position.z - target_position.z;
        let edge_distance = ((dx * dx + dz * dz).sqrt()
            - source.selection_radius.max(0.0)
            - target.selection_radius.max(0.0))
        .max(0.0);
        edge_distance <= metadata.ability_abort_range
    }

    /// Enter HDB preparation and begin the exact parsed SpecialPower reload.
    /// The executor freezes click-time readiness, but this repeats the C++
    fn start_hacker_disable_building_preparation(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        metadata: &crate::game_logic::HackerDisableBuildingMetadata,
    ) -> bool {
        self.start_hacker_disable_building_preparation_with_effects(
            object_id,
            target_id,
            metadata,
            &mut Default::default(),
        )
    }

    fn start_hacker_disable_building_preparation_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        metadata: &crate::game_logic::HackerDisableBuildingMetadata,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.can_unit_hacker_disable_building(object_id, target_id, false)
            || !self.consume_hacker_disable_building_charge(object_id)
        {
            return false;
        }
        if self
            .objects
            .get(&object_id)
            .is_none_or(|object| !object.is_alive())
        {
            return false;
        }
        let prep_frames = crate::game_logic::host_hero_abilities::hero_ms_to_frames(
            metadata
                .preparation_time_ms
                .max(metadata.persistent_prep_time_ms),
        )
        .max(1);
        let _ = self.leftover_spawn_binary_data_stream_with_effects(
            object_id,
            target_id,
            prep_frames,
            crate::game_logic::host_hacker_disable::HACKER_DISABLE_SPECIAL_OBJECT,
            effects,
        );
        self.try_infiltration_event(target_id);
        self.hero_abilities.record_leftover_infiltration();
        // C++ startPreparation: UNPACKING → FIRING_A (hacker typing / microwave).
        self.leftover_sa_set_pack_model(object_id, false, false, true);
        self.queue_hacker_disable_prep_sound_loop(object_id);
        let power = metadata.command_power();
        self.notify_script_engine_special_power_event_with_recipient(
            object_id,
            &power,
            true,
            false,
            effects.script_events,
        );
        let Some(object) = self.objects.get_mut(&object_id) else {
            return false;
        };
        object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        object.hacker_disable_channel = Some(crate::game_logic::HackerDisableChannelState::new(
            target_id,
            crate::game_logic::HackerDisableChannelPhase::Preparing,
            metadata.preparation_time_ms,
        ));
        object.set_status_using_ability(true);
        object.set_ai_state(
            AIState::SpecialAbility,
            self.frame,
            &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
        );
        true
    }

    /// Trigger the HDB effect at the authored preparation boundary.  A target
    /// that is already DISABLED_HACKED remains legal; C++ refreshes its
    /// `EffectDuration` and continues the persistent channel.
    fn trigger_hacker_disable_building(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        metadata: &crate::game_logic::HackerDisableBuildingMetadata,
    ) -> generals_sim::GameLogicResult<()> {
        self.trigger_hacker_disable_building_with_effects(
            object_id,
            target_id,
            metadata,
            &mut Default::default(),
        )
    }

    fn trigger_hacker_disable_building_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        metadata: &crate::game_logic::HackerDisableBuildingMetadata,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let duration_frames =
            ((metadata.effect_duration_ms as u64 * 30 + 999) / 1_000).min(u32::MAX as u64) as u32;
        let until = self.frame.saturating_add(duration_frames);
        if !self.apply_owned_hacked_disabled(target_id, until) {
            self.begin_hacker_disable_building_packing_with_effects(
                object_id,
                target_id,
                metadata.pack_time_ms,
                effects,
            )?;
            return Ok(());
        }
        let do_fx = *self
            .hero_abilities
            .disable_fx_toggle
            .get(&object_id)
            .unwrap_or(&true);
        let new_do_fx = self.leftover_spawn_disable_fx(
            object_id,
            target_id,
            crate::game_logic::host_hacker_disable::HACKER_DISABLE_FX_PARTICLE,
            duration_frames,
            do_fx,
            effects,
        );
        self.hero_abilities
            .disable_fx_toggle
            .insert(object_id, new_do_fx);
        self.hacker_disable_building_count = self.hacker_disable_building_count.saturating_add(1);

        // HDB is an intrinsic persistent SpecialAbilityUpdate. An omitted
        // PersistentPrepTime is the C++ zero default, not a signal to turn it
        // into a one-shot ability; retain it as a zero-duration preparation
        // which may trigger on the following logic update without an in-tick
        // infinite loop.
        // `PersistenceRequiresRecharge` is the only persistent path that
        // starts/gates another reload. Ordinary HDB uses its authored
        // PersistentPrepTime continuously while the target remains legal.
        if metadata.persistence_requires_recharge
            && !self.consume_hacker_disable_building_charge(object_id)
        {
            self.begin_hacker_disable_building_packing_with_effects(
                object_id,
                target_id,
                metadata.pack_time_ms,
                effects,
            )?;
            return Ok(());
        }
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.hacker_disable_channel =
                Some(crate::game_logic::HackerDisableChannelState::new(
                    target_id,
                    crate::game_logic::HackerDisableChannelPhase::Preparing,
                    metadata.persistent_prep_time_ms,
                ));
            object.set_status_using_ability(true);
            object.set_ai_state(
                AIState::SpecialAbility,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
        }
        Ok(())
    }

    /// Dedicated C++ `SpecialAbilityUpdate` HDB state machine.  This lives
    /// ahead of generic PendingSpecialAbility handling so the old fixed range,
    /// instant effect, and "already hacked" rejection cannot accidentally
    /// re-enter the player-facing command path.
    pub(super) fn update_hacker_disable_building_channel(
        &mut self,
        object_id: ObjectId,
        pending_target_id: ObjectId,
        dt: f32,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_hacker_disable_building_channel_with_effects(
            object_id,
            pending_target_id,
            dt,
            &mut Default::default(),
        )
    }

    pub(super) fn update_hacker_disable_building_channel_with_effects(
        &mut self,
        object_id: ObjectId,
        pending_target_id: ObjectId,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        const COMPLETE_EPSILON: f32 = 0.000_1;

        let Some((metadata, channel)) = self.objects.get(&object_id).and_then(|object| {
            object
                .thing()
                .template
                .hacker_disable_building
                .clone()
                .map(|metadata| (metadata, object.hacker_disable_channel))
        }) else {
            self.finish_hacker_disable_building_channel_with_effects(object_id, effects)?;
            return Ok(());
        };
        let Some(channel) = channel else {
            self.finish_hacker_disable_building_channel_with_effects(object_id, effects)?;
            return Ok(());
        };
        if channel.target_id != pending_target_id {
            self.begin_hacker_disable_building_packing_with_effects(
                object_id,
                channel.target_id,
                metadata.pack_time_ms,
                effects,
            )?;
            return Ok(());
        }

        // Packing remains meaningful after its target dies, defects, or
        // leaves visibility.  It is the only phase that intentionally does
        // not ask the live target authority again.
        if channel.phase == crate::game_logic::HackerDisableChannelPhase::Packing {
            let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
            if remaining > COMPLETE_EPSILON {
                if let Some(object) = self.objects.get_mut(&object_id) {
                    object.hacker_disable_channel =
                        Some(crate::game_logic::HackerDisableChannelState {
                            target_id: channel.target_id,
                            phase: crate::game_logic::HackerDisableChannelPhase::Packing,
                            remaining_seconds: remaining,
                        });
                }
            } else {
                self.finish_hacker_disable_building_channel_with_effects(object_id, effects)?;
            }
            return Ok(());
        }

        let source_valid = self.objects.get(&object_id).is_some_and(|source| {
            source.is_alive()
                && !source.is_disabled()
                && metadata.update_module_starts_attack
                && !metadata.scripted_special_power_only
        });
        if !source_valid {
            self.finish_hacker_disable_building_channel_with_effects(object_id, effects)?;
            return Ok(());
        }
        let target_alive = self
            .objects
            .get(&channel.target_id)
            .is_some_and(|target| target.is_alive());
        if !target_alive
            || !self
                .hacker_disable_building_channel_has_enemy_relation(object_id, channel.target_id)
        {
            self.begin_hacker_disable_building_packing_with_effects(
                object_id,
                channel.target_id,
                metadata.pack_time_ms,
                effects,
            )?;
            return Ok(());
        }

        match channel.phase {
            crate::game_logic::HackerDisableChannelPhase::Approaching => {
                // Revalidate typed click authority after physical movement but
                // never re-demand the cooldown that is intentionally spent
                // only once preparation begins.
                if !self.can_unit_hacker_disable_building(object_id, channel.target_id, false) {
                    self.begin_hacker_disable_building_packing_with_effects(
                        object_id,
                        channel.target_id,
                        metadata.pack_time_ms,
                        effects,
                    )?;
                    return Ok(());
                }
                if self.hacker_disable_building_within_start_range(
                    object_id,
                    channel.target_id,
                    &metadata,
                ) {
                    if crate::game_logic::host_hacker_disable::hacker_disable_need_to_face()
                        && self.leftover_sa_unit_can_face(object_id)
                        && (self.leftover_continue_facing_with_effects(
                            object_id,
                            channel.target_id,
                            dt,
                            effects,
                        ) || {
                            self.leftover_start_facing(object_id, channel.target_id);
                            self.leftover_continue_facing_with_effects(
                                object_id,
                                channel.target_id,
                                dt,
                                effects,
                            )
                        })
                    {
                        return Ok(());
                    }
                    if metadata.unpack_time_ms == 0 {
                        if self.start_hacker_disable_building_preparation_with_effects(
                            object_id,
                            channel.target_id,
                            &metadata,
                            effects,
                        ) && metadata.preparation_time_ms == 0
                        {
                            self.trigger_hacker_disable_building_with_effects(
                                object_id,
                                channel.target_id,
                                &metadata,
                                effects,
                            )?;
                        } else if self
                            .objects
                            .get(&object_id)
                            .is_some_and(|object| object.hacker_disable_channel.is_none())
                        {
                            self.begin_hacker_disable_building_packing_with_effects(
                                object_id,
                                channel.target_id,
                                metadata.pack_time_ms,
                                effects,
                            )?;
                        }
                    } else {
                        let unpack_ms = crate::game_logic::thing::vary_pack_unpack_duration_ms(
                            metadata.unpack_time_ms,
                            metadata.pack_unpack_variation_factor,
                            &self.logic_random,
                        );
                        if let Some(object) = self.objects.get_mut(&object_id) {
                            object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ));
                            object.hacker_disable_channel =
                                Some(crate::game_logic::HackerDisableChannelState::new(
                                    channel.target_id,
                                    crate::game_logic::HackerDisableChannelPhase::Unpacking,
                                    unpack_ms,
                                ));
                            object.set_status_using_ability(false);
                            object.set_ai_state(
                                AIState::SpecialAbility,
                                self.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                            let _ = object;
                            self.queue_hacker_disable_pack_unpack_sound(object_id, false);
                        }
                    }
                } else if self.objects.get(&object_id).is_some_and(Object::can_move) {
                    let target_position = self
                        .objects
                        .get(&channel.target_id)
                        .map(Object::get_position)
                        .unwrap_or_default();
                    self.path_approach_with_state_ignoring(
                        object_id,
                        target_position,
                        AIState::SpecialAbility,
                        Some(channel.target_id),
                    );
                    if let Some(object) = self.objects.get_mut(&object_id) {
                        object.ignored_obstacle_id = Some(channel.target_id);
                    }
                } else {
                    self.begin_hacker_disable_building_packing_with_effects(
                        object_id,
                        channel.target_id,
                        metadata.pack_time_ms,
                        effects,
                    )?;
                }
            }
            crate::game_logic::HackerDisableChannelPhase::Unpacking => {
                let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
                if remaining > COMPLETE_EPSILON {
                    if let Some(object) = self.objects.get_mut(&object_id) {
                        object.hacker_disable_channel =
                            Some(crate::game_logic::HackerDisableChannelState {
                                target_id: channel.target_id,
                                phase: crate::game_logic::HackerDisableChannelPhase::Unpacking,
                                remaining_seconds: remaining,
                            });
                    }
                } else if self.start_hacker_disable_building_preparation_with_effects(
                    object_id,
                    channel.target_id,
                    &metadata,
                    effects,
                ) && metadata.preparation_time_ms == 0
                {
                    self.trigger_hacker_disable_building_with_effects(
                        object_id,
                        channel.target_id,
                        &metadata,
                        effects,
                    )?;
                } else if self
                    .objects
                    .get(&object_id)
                    .is_some_and(|object| object.hacker_disable_channel.is_none())
                {
                    self.begin_hacker_disable_building_packing_with_effects(
                        object_id,
                        channel.target_id,
                        metadata.pack_time_ms,
                        effects,
                    )?;
                }
            }
            crate::game_logic::HackerDisableChannelPhase::Preparing => {
                let target_is_pure_stealth = self
                    .objects
                    .get(&channel.target_id)
                    .is_some_and(Object::is_effectively_stealthed);
                if target_is_pure_stealth
                    || !self.hacker_disable_building_within_abort_range(
                        object_id,
                        channel.target_id,
                        &metadata,
                    )
                {
                    self.begin_hacker_disable_building_packing_with_effects(
                        object_id,
                        channel.target_id,
                        metadata.pack_time_ms,
                        effects,
                    )?;
                    return Ok(());
                }
                // Source C++ waits at the persistent preparation boundary
                // only when this exact module opted into recharge gating.
                if metadata.persistence_requires_recharge
                    && !self.is_hacker_disable_building_ready(object_id)
                {
                    return Ok(());
                }
                let remaining = (channel.remaining_seconds - dt.max(0.0)).max(0.0);
                if remaining > COMPLETE_EPSILON {
                    if let Some(object) = self.objects.get_mut(&object_id) {
                        object.hacker_disable_channel =
                            Some(crate::game_logic::HackerDisableChannelState {
                                target_id: channel.target_id,
                                phase: crate::game_logic::HackerDisableChannelPhase::Preparing,
                                remaining_seconds: remaining,
                            });
                    }
                } else {
                    self.trigger_hacker_disable_building_with_effects(
                        object_id,
                        channel.target_id,
                        &metadata,
                        effects,
                    )?;
                }
            }
            crate::game_logic::HackerDisableChannelPhase::Packing => {
                unreachable!("packing is handled before HDB participant validation")
            }
        }
        Ok(())
    }
}
